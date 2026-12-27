use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::sync::SyncError;
use crate::sync::cert::cert_sha256_hex;
use crate::sync::lan_guard::{LanPolicy, verify_lan_ip};
use crate::sync::pairing::PairingSession;
use crate::sync::protocol::{SyncErrorCode, SyncFrame, read_frame};
use crate::sync::tls::{build_pairing_server_config, build_sync_server_config};
use crate::sync::transport::server_handlers::{handle_pair_request, handle_sync_session, send_err};
use crate::sync::transport::{DEFAULT_IO_TIMEOUT, SyncEventCallback, SyncServerEvent};
use rustls::{ServerConnection, StreamOwned};
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Strictly LAN-only mTLS 1.3 sync & pairing listener.
pub struct LanSyncServer {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    active_pairing: Arc<Mutex<Option<Arc<PairingSession>>>>,
    join_handle: Option<JoinHandle<()>>,
}

impl LanSyncServer {
    /// Binds to `bind_ip:port` (`port = 0` allocates an ephemeral free port) after enforcing `LanGuard`.
    pub fn start(
        bind_ip: IpAddr,
        port: u16,
        store: SqliteSyncStore,
        policy: LanPolicy,
    ) -> Result<Self, SyncError> {
        Self::start_with_observer(bind_ip, port, store, policy, None)
    }

    /// Binds to `bind_ip:port` and invokes `observer` whenever pairing, sync, or rejection events occur.
    pub fn start_with_observer(
        bind_ip: IpAddr,
        port: u16,
        store: SqliteSyncStore,
        policy: LanPolicy,
        observer: Option<SyncEventCallback>,
    ) -> Result<Self, SyncError> {
        verify_lan_ip(bind_ip, policy)?;
        let listener = TcpListener::bind(SocketAddr::new(bind_ip, port))?;
        listener.set_nonblocking(true)?;
        let local_addr = listener.local_addr()?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let active_pairing: Arc<Mutex<Option<Arc<PairingSession>>>> = Arc::new(Mutex::new(None));

        let shutdown_bg = shutdown.clone();
        let pairing_bg = active_pairing.clone();

        let join_handle = thread::spawn(move || {
            run_accept_loop(listener, store, policy, shutdown_bg, pairing_bg, observer);
        });

        Ok(Self {
            local_addr,
            shutdown,
            active_pairing,
            join_handle: Some(join_handle),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn port(&self) -> u16 {
        self.local_addr.port()
    }

    /// Arms a short-lived one-time pairing session (while Desktop's Pair modal is open).
    pub fn arm_pairing(&self, session: Arc<PairingSession>) {
        if let Ok(mut guard) = self.active_pairing.lock() {
            *guard = Some(session);
        }
    }

    /// Disarms any active pairing session immediately.
    pub fn disarm_pairing(&self) {
        if let Ok(mut guard) = self.active_pairing.lock() {
            *guard = None;
        }
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LanSyncServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_accept_loop(
    listener: TcpListener,
    store: SqliteSyncStore,
    policy: LanPolicy,
    shutdown: Arc<AtomicBool>,
    active_pairing: Arc<Mutex<Option<Arc<PairingSession>>>>,
    observer: Option<SyncEventCallback>,
) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((tcp, peer_addr)) => {
                // Pre-handshake LAN-only enforcement: immediately drop non-LAN peers.
                if let Err(err) = verify_lan_ip(peer_addr.ip(), policy) {
                    if let Some(obs) = &observer {
                        obs(SyncServerEvent::ConnectionRejected {
                            peer_ip: peer_addr.ip().to_string(),
                            reason: err.to_string(),
                        });
                    }
                    drop(tcp);
                    continue;
                }
                let store_c = store.clone();
                let pairing_c = active_pairing.clone();
                let observer_c = observer.clone();
                thread::spawn(move || {
                    match handle_connection(tcp, peer_addr, &store_c, &pairing_c) {
                        Ok(event) => {
                            if let Some(obs) = &observer_c {
                                obs(event);
                            }
                        }
                        Err(err) => {
                            if let Some(obs) = &observer_c {
                                obs(SyncServerEvent::ConnectionRejected {
                                    peer_ip: peer_addr.ip().to_string(),
                                    reason: err.to_string(),
                                });
                            }
                        }
                    }
                });
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn handle_connection(
    tcp: TcpStream,
    peer_addr: SocketAddr,
    store: &SqliteSyncStore,
    active_pairing: &Arc<Mutex<Option<Arc<PairingSession>>>>,
) -> Result<SyncServerEvent, SyncError> {
    tcp.set_nonblocking(false)?;
    tcp.set_read_timeout(Some(DEFAULT_IO_TIMEOUT))?;
    tcp.set_write_timeout(Some(DEFAULT_IO_TIMEOUT))?;

    let (identity, _) = store.load_identity()?;
    let pairing_snapshot = active_pairing
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|s| s.is_active());

    let tls_cfg = if pairing_snapshot.is_some() {
        build_pairing_server_config(&identity)?
    } else {
        let allowed = store.active_peer_fingerprints()?;
        build_sync_server_config(&identity, allowed)?
    };

    let conn = ServerConnection::new(tls_cfg)
        .map_err(|e| SyncError::Tls(format!("create TLS server: {e}")))?;
    let mut stream = StreamOwned::new(conn, tcp);
    stream
        .conn
        .complete_io(&mut stream.sock)
        .map_err(|e| SyncError::Tls(format!("mTLS server handshake failed: {e}")))?;

    let client_cert_sha256 = stream
        .conn
        .peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| cert_sha256_hex(c.as_ref()))
        .ok_or_else(|| SyncError::UnauthorizedPeer("missing client certificate".into()))?;

    match read_frame(&mut stream)? {
        SyncFrame::PairRequest {
            protocol_version,
            pairing_token,
            device_id,
            device_name,
            cert_sha256,
        } => handle_pair_request(
            &mut stream,
            peer_addr,
            store,
            active_pairing,
            pairing_snapshot,
            &client_cert_sha256,
            protocol_version,
            &pairing_token,
            &device_id,
            &device_name,
            &cert_sha256,
        ),
        SyncFrame::Hello {
            protocol_version,
            device_id,
            known_remote_hlc,
            known_remote_price_fetched_at,
            local_max_hlc,
            ..
        } => handle_sync_session(
            &mut stream,
            peer_addr,
            store,
            &client_cert_sha256,
            protocol_version,
            &device_id,
            &known_remote_hlc,
            known_remote_price_fetched_at.as_deref(),
            &local_max_hlc,
        ),
        _ => {
            let _ = send_err(
                &mut stream,
                SyncErrorCode::ProtocolError,
                "expected PairRequest or Hello",
            );
            Err(SyncError::Protocol("unexpected initial frame".into()))
        }
    }
}
