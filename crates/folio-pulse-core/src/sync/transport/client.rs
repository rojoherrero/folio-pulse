use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::sync::lan_guard::{LanEndpoint, LanPolicy, verify_lan_ip};
use crate::sync::pairing::parse_pairing_uri;
use crate::sync::protocol::{SyncFrame, read_frame, write_frame};
use crate::sync::tls::{build_pinned_client_config, pinned_server_name};
use crate::sync::transport::{
    DEFAULT_IO_TIMEOUT, PairOutcome, SyncReport, receive_delta_batches, send_delta_batches,
};
use crate::sync::{PROTOCOL_VERSION, SyncError};
use rustls::{ClientConnection, StreamOwned};
use std::net::TcpStream;

/// Pairs this device with a Desktop peer by scanning/parsing its one-time LAN QR URI.
/// Enforces `LanGuard` on all candidate IPs and pins the Desktop certificate fingerprint
/// from the QR code before transmitting the pairing token over mTLS 1.3.
pub fn pair_with_qr_uri(
    qr_uri: &str,
    store: &SqliteSyncStore,
    policy: LanPolicy,
) -> Result<PairOutcome, SyncError> {
    let qr = parse_pairing_uri(qr_uri, policy)?;
    let endpoints = qr.endpoints(policy)?;
    let (identity, _) = store.load_identity()?;
    let tls_cfg = build_pinned_client_config(&identity, &qr.cert_sha256)?;

    let (mut stream, connected_endpoint) = connect_first_endpoint(&endpoints, tls_cfg)?;

    write_frame(
        &mut stream,
        &SyncFrame::PairRequest {
            protocol_version: PROTOCOL_VERSION,
            pairing_token: qr.pairing_token.clone(),
            device_id: identity.device_id.clone(),
            device_name: identity.device_name.clone(),
            cert_sha256: identity.cert_sha256.clone(),
        },
    )?;

    match read_frame(&mut stream)? {
        SyncFrame::PairResponse {
            protocol_version,
            device_id,
            device_name,
            cert_sha256,
            optional_api_keys,
        } => {
            if protocol_version != PROTOCOL_VERSION {
                return Err(SyncError::Protocol(format!(
                    "unsupported peer version {protocol_version}"
                )));
            }
            if cert_sha256.to_ascii_lowercase() != qr.cert_sha256 {
                return Err(SyncError::Pairing(
                    "server cert fingerprint mismatch in PairResponse".into(),
                ));
            }
            store.upsert_peer(
                &device_id,
                &device_name,
                &cert_sha256,
                Some(&connected_endpoint.ip().to_string()),
                Some(connected_endpoint.port()),
            )?;

            let imported_api_keys = if let Some(keys) = optional_api_keys {
                store.import_api_keys_from_pairing(&keys)?;
                true
            } else {
                false
            };

            Ok(PairOutcome {
                peer_device_id: device_id,
                peer_name: device_name,
                imported_api_keys,
            })
        }
        SyncFrame::Error { message, .. } => Err(SyncError::Pairing(message)),
        other => Err(SyncError::Protocol(format!(
            "unexpected frame during pairing: {other:?}"
        ))),
    }
}

/// Runs a symmetrical bidirectional delta sync session against a paired LAN peer over mTLS 1.3.
pub fn sync_with_peer(
    endpoint: LanEndpoint,
    peer_device_id: &str,
    store: &SqliteSyncStore,
    policy: LanPolicy,
) -> Result<SyncReport, SyncError> {
    verify_lan_ip(endpoint.ip(), policy)?;

    let peer = store
        .get_peer(peer_device_id)?
        .ok_or_else(|| SyncError::UnauthorizedPeer(format!("unknown peer {peer_device_id}")))?;
    if peer.revoked {
        return Err(SyncError::UnauthorizedPeer(format!(
            "peer {peer_device_id} is revoked"
        )));
    }

    let (identity, local_max_hlc) = store.load_identity()?;
    let tls_cfg = build_pinned_client_config(&identity, &peer.cert_sha256)?;
    let mut stream = connect_tls(endpoint, tls_cfg)?;

    write_frame(
        &mut stream,
        &SyncFrame::Hello {
            protocol_version: PROTOCOL_VERSION,
            device_id: identity.device_id.clone(),
            device_name: identity.device_name.clone(),
            known_remote_hlc: peer.last_pulled_hlc.clone(),
            known_remote_price_fetched_at: (!peer.last_pulled_price_at.is_empty())
                .then(|| peer.last_pulled_price_at.clone()),
            local_max_hlc,
        },
    )?;

    let (remote_name, remote_known_hlc, remote_known_price, remote_max_hlc) =
        match read_frame(&mut stream)? {
            SyncFrame::HelloAck {
                protocol_version,
                device_id,
                device_name,
                known_remote_hlc,
                known_remote_price_fetched_at,
                local_max_hlc: remote_max,
            } => {
                if protocol_version != PROTOCOL_VERSION {
                    return Err(SyncError::Protocol(format!(
                        "protocol version mismatch: {protocol_version}"
                    )));
                }
                if device_id != peer_device_id {
                    return Err(SyncError::UnauthorizedPeer(format!(
                        "peer ID mismatch: expected {peer_device_id}, got {device_id}"
                    )));
                }
                (
                    device_name,
                    known_remote_hlc,
                    known_remote_price_fetched_at,
                    remote_max,
                )
            }
            SyncFrame::Error { message, .. } => return Err(SyncError::Protocol(message)),
            other => {
                return Err(SyncError::Protocol(format!(
                    "expected HelloAck, received {other:?}"
                )));
            }
        };

    if !remote_max_hlc.is_empty() {
        store.advance_hlc_from_remote(&remote_max_hlc)?;
    }

    // Phase A: push local deltas to peer
    let (pushed, highest_pushed_hlc) = send_delta_batches(
        &mut stream,
        store,
        &remote_known_hlc,
        remote_known_price.as_deref(),
    )?;

    // Phase B: pull remote deltas from peer
    let (pulled, highest_pulled_hlc, highest_pulled_price) =
        receive_delta_batches(&mut stream, store)?;

    match read_frame(&mut stream)? {
        SyncFrame::SyncComplete => {}
        SyncFrame::Error { message, .. } => return Err(SyncError::Protocol(message)),
        other => {
            return Err(SyncError::Protocol(format!(
                "expected SyncComplete, received {other:?}"
            )));
        }
    }
    write_frame(&mut stream, &SyncFrame::SyncComplete)?;

    let final_pulled = if highest_pulled_hlc.as_str() > remote_max_hlc.as_str() {
        highest_pulled_hlc
    } else {
        remote_max_hlc
    };
    store.update_peer_cursors(
        peer_device_id,
        &final_pulled,
        &highest_pushed_hlc,
        highest_pulled_price.as_deref(),
        Some(&endpoint.ip().to_string()),
        Some(endpoint.port()),
    )?;

    Ok(SyncReport {
        peer_device_id: peer_device_id.to_string(),
        peer_name: remote_name,
        pushed,
        pulled,
    })
}

fn connect_first_endpoint(
    endpoints: &[LanEndpoint],
    tls_cfg: std::sync::Arc<rustls::ClientConfig>,
) -> Result<(StreamOwned<ClientConnection, TcpStream>, LanEndpoint), SyncError> {
    let mut last_err: Option<SyncError> = None;
    for &ep in endpoints {
        match connect_tls(ep, tls_cfg.clone()) {
            Ok(stream) => return Ok((stream, ep)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| SyncError::Protocol("no reachable LAN endpoints".into())))
}

fn connect_tls(
    endpoint: LanEndpoint,
    tls_cfg: std::sync::Arc<rustls::ClientConfig>,
) -> Result<StreamOwned<ClientConnection, TcpStream>, SyncError> {
    let tcp = TcpStream::connect_timeout(&endpoint.socket_addr(), DEFAULT_IO_TIMEOUT)?;
    tcp.set_read_timeout(Some(DEFAULT_IO_TIMEOUT))?;
    tcp.set_write_timeout(Some(DEFAULT_IO_TIMEOUT))?;

    let conn = ClientConnection::new(tls_cfg, pinned_server_name())
        .map_err(|e| SyncError::Tls(format!("create TLS client: {e}")))?;
    let mut stream = StreamOwned::new(conn, tcp);
    // Complete TLS 1.3 handshake eagerly so certificate pinning errors surface immediately.
    stream
        .conn
        .complete_io(&mut stream.sock)
        .map_err(|e| SyncError::Tls(format!("mTLS handshake failed: {e}")))?;
    Ok(stream)
}
