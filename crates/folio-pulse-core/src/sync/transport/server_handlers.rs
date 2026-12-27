use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::sync::pairing::PairingSession;
use crate::sync::protocol::{SyncErrorCode, SyncFrame, read_frame, write_frame};
use crate::sync::transport::{
    SyncReport, SyncServerEvent, receive_delta_batches, send_delta_batches,
};
use crate::sync::{PROTOCOL_VERSION, SyncError};
use rustls::{ServerConnection, StreamOwned};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_pair_request(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    peer_addr: SocketAddr,
    store: &SqliteSyncStore,
    active_pairing: &Arc<Mutex<Option<Arc<PairingSession>>>>,
    pairing_snapshot: Option<Arc<PairingSession>>,
    tls_client_cert_sha256: &str,
    protocol_version: u16,
    pairing_token: &str,
    client_device_id: &str,
    client_device_name: &str,
    claimed_cert_sha256: &str,
) -> Result<SyncServerEvent, SyncError> {
    if protocol_version != PROTOCOL_VERSION {
        let _ = send_err(
            stream,
            SyncErrorCode::VersionMismatch,
            "protocol version mismatch",
        );
        return Err(SyncError::Protocol("version mismatch".into()));
    }
    let Some(session) = pairing_snapshot else {
        let _ = send_err(
            stream,
            SyncErrorCode::InvalidPairingToken,
            "pairing mode is not active",
        );
        return Err(SyncError::Pairing("pairing mode inactive".into()));
    };
    if claimed_cert_sha256.to_ascii_lowercase() != tls_client_cert_sha256 {
        let _ = send_err(
            stream,
            SyncErrorCode::AuthFailed,
            "client certificate fingerprint mismatch",
        );
        return Err(SyncError::Pairing("client cert mismatch".into()));
    }

    let share_api_keys = match session.verify_and_consume(pairing_token) {
        Ok(flag) => flag,
        Err(e) => {
            let _ = send_err(stream, SyncErrorCode::InvalidPairingToken, &e.to_string());
            return Err(e);
        }
    };

    if let Ok(mut guard) = active_pairing.lock() {
        *guard = None;
    }

    store.upsert_peer(
        client_device_id,
        client_device_name,
        tls_client_cert_sha256,
        Some(&peer_addr.ip().to_string()),
        None,
    )?;

    let (identity, _) = store.load_identity()?;
    let optional_api_keys = if share_api_keys {
        Some(store.export_api_keys_for_pairing()?)
    } else {
        None
    };

    write_frame(
        stream,
        &SyncFrame::PairResponse {
            protocol_version: PROTOCOL_VERSION,
            device_id: identity.device_id,
            device_name: identity.device_name,
            cert_sha256: identity.cert_sha256,
            optional_api_keys,
        },
    )?;
    Ok(SyncServerEvent::PeerPaired {
        peer_device_id: client_device_id.to_string(),
        peer_name: client_device_name.to_string(),
        peer_ip: peer_addr.ip().to_string(),
        shared_api_keys: share_api_keys,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_sync_session(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    peer_addr: SocketAddr,
    store: &SqliteSyncStore,
    tls_client_cert_sha256: &str,
    protocol_version: u16,
    client_device_id: &str,
    client_known_remote_hlc: &str,
    client_known_price_fetched_at: Option<&str>,
    client_max_hlc: &str,
) -> Result<SyncServerEvent, SyncError> {
    if protocol_version != PROTOCOL_VERSION {
        let _ = send_err(
            stream,
            SyncErrorCode::VersionMismatch,
            "protocol version mismatch",
        );
        return Err(SyncError::Protocol("version mismatch".into()));
    }

    let peer = match store.get_peer_by_fingerprint(tls_client_cert_sha256)? {
        Some(p) if !p.revoked && p.peer_device_id == client_device_id => p,
        _ => {
            let _ = send_err(stream, SyncErrorCode::AuthFailed, "unauthorized or revoked peer");
            return Err(SyncError::UnauthorizedPeer(client_device_id.to_string()));
        }
    };

    if !client_max_hlc.is_empty()
        && let Err(e) = store.advance_hlc_from_remote(client_max_hlc)
    {
        let _ = send_err(stream, SyncErrorCode::ClockSkewTooLarge, &e.to_string());
        return Err(e);
    }

    let (identity, local_max_hlc) = store.load_identity()?;
    write_frame(
        stream,
        &SyncFrame::HelloAck {
            protocol_version: PROTOCOL_VERSION,
            device_id: identity.device_id,
            device_name: identity.device_name,
            known_remote_hlc: peer.last_pulled_hlc.clone(),
            known_remote_price_fetched_at: (!peer.last_pulled_price_at.is_empty())
                .then(|| peer.last_pulled_price_at.clone()),
            local_max_hlc,
        },
    )?;

    let (pulled, highest_pulled_hlc, highest_pulled_price) =
        receive_delta_batches(stream, store)?;
    let (pushed, highest_pushed_hlc) =
        send_delta_batches(stream, store, client_known_remote_hlc, client_known_price_fetched_at)?;

    let final_pulled = if highest_pulled_hlc.as_str() > client_max_hlc {
        highest_pulled_hlc
    } else {
        client_max_hlc.to_string()
    };
    store.update_peer_cursors(
        client_device_id,
        &final_pulled,
        &highest_pushed_hlc,
        highest_pulled_price.as_deref(),
        Some(&peer_addr.ip().to_string()),
        None,
    )?;

    write_frame(stream, &SyncFrame::SyncComplete)?;
    match read_frame(stream)? {
        SyncFrame::SyncComplete => {}
        other => {
            return Err(SyncError::Protocol(format!(
                "expected SyncComplete from client, got {other:?}"
            )));
        }
    }
    Ok(SyncServerEvent::SyncCompleted(SyncReport {
        peer_device_id: client_device_id.to_string(),
        peer_name: peer.peer_name,
        pushed,
        pulled,
    }))
}

pub(super) fn send_err(
    stream: &mut StreamOwned<ServerConnection, TcpStream>,
    code: SyncErrorCode,
    message: &str,
) -> Result<(), SyncError> {
    write_frame(
        stream,
        &SyncFrame::Error {
            code,
            message: message.to_string(),
        },
    )
}
