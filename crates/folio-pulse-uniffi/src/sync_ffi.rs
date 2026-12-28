use crate::dto::{
    FfiLanListenerInfo, FfiPairOutcome, FfiSyncEventListener, FfiSyncReport, FfiSyncStatus,
};
use crate::error::FolioPulseError;
use crate::mappers::{
    to_ffi_pair_outcome, to_ffi_peer, to_ffi_sync_report, to_ffi_sync_server_event,
};
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::services::portfolio_service::PortfolioService;
use folio_pulse_core::sync::lan_guard::{LanEndpoint, LanPolicy};
use folio_pulse_core::sync::transport::client::{pair_with_qr_uri, sync_with_peer};
use folio_pulse_core::sync::transport::server::LanSyncServer;
use folio_pulse_core::sync::transport::SyncEventCallback;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// Encapsulates all LAN sync operations behind a fixed `LanPolicy`
/// (`LanPolicy::StrictLanOnly` in production FFI builds).
pub struct SyncBridge {
    store: SqliteSyncStore,
    policy: LanPolicy,
    listener: Mutex<Option<LanSyncServer>>,
}

impl SyncBridge {
    pub fn new(store: SqliteSyncStore, policy: LanPolicy) -> Self {
        Self {
            store,
            policy,
            listener: Mutex::new(None),
        }
    }

    pub fn store(&self) -> &SqliteSyncStore {
        &self.store
    }

    pub fn policy(&self) -> LanPolicy {
        self.policy
    }

    pub fn get_sync_status(&self) -> Result<FfiSyncStatus, FolioPulseError> {
        let (identity, _) = self.store.load_identity()?;
        let peers = self.store.list_peers()?;

        let mut ffi_peers = Vec::with_capacity(peers.len());
        let mut max_pending: u64 = 0;

        for peer in &peers {
            let pending = if peer.revoked {
                0
            } else {
                let count = count_pending_local_changes(&self.store, &peer.last_pushed_hlc)?;
                if count > max_pending {
                    max_pending = count;
                }
                count
            };
            ffi_peers.push(to_ffi_peer(peer, pending));
        }

        let listener = self
            .listener
            .lock()
            .map_err(|_| lock_poisoned("LAN listener"))?
            .as_ref()
            .map(|srv| FfiLanListenerInfo {
                bind_ip: srv.local_addr().ip().to_string(),
                port: srv.port(),
            });

        Ok(FfiSyncStatus {
            local_device_id: identity.device_id,
            local_device_name: identity.device_name,
            local_cert_sha256: identity.cert_sha256,
            listener,
            peers: ffi_peers,
            total_pending_local_changes: max_pending,
        })
    }

    pub fn set_device_name(&self, name: &str) -> Result<FfiSyncStatus, FolioPulseError> {
        if name.trim().is_empty() {
            return Err(FolioPulseError::Validation {
                message: "device name cannot be empty".into(),
            });
        }
        self.store.set_device_name(name)?;
        self.get_sync_status()
    }

    pub fn pair_with_qr_payload(
        &self,
        qr_uri: &str,
        local_device_name: &str,
        portfolio: &PortfolioService,
    ) -> Result<FfiPairOutcome, FolioPulseError> {
        if !local_device_name.trim().is_empty() {
            self.store.set_device_name(local_device_name)?;
        }
        let outcome = pair_with_qr_uri(qr_uri, &self.store, self.policy)?;
        if outcome.imported_api_keys {
            // Propagate newly imported market-data API keys to live providers immediately.
            let _ = portfolio.reload_settings_and_refresh_providers();
        }
        Ok(to_ffi_pair_outcome(outcome))
    }

    pub fn sync_with_peer(
        &self,
        peer_id: &str,
        lan_host: &str,
        port: u16,
    ) -> Result<FfiSyncReport, FolioPulseError> {
        let peer_id_trimmed = peer_id.trim();
        if peer_id_trimmed.is_empty() {
            return Err(FolioPulseError::Validation {
                message: "peer_id is required".into(),
            });
        }
        if port == 0 {
            return Err(FolioPulseError::Validation {
                message: "LAN sync port must be greater than zero".into(),
            });
        }
        let ip = parse_strict_ip(lan_host)?;
        let endpoint = LanEndpoint::new(ip, port, self.policy)?;
        let report = sync_with_peer(endpoint, peer_id_trimmed, &self.store, self.policy)?;
        Ok(to_ffi_sync_report(report))
    }

    pub fn start_lan_listener(
        &self,
        bind_lan_ip: &str,
        port: u16,
        listener_cb: Option<Box<dyn FfiSyncEventListener>>,
    ) -> Result<FfiLanListenerInfo, FolioPulseError> {
        let ip = parse_strict_ip(bind_lan_ip)?;
        let observer: Option<SyncEventCallback> = listener_cb.map(|cb| {
            let shared: Arc<dyn FfiSyncEventListener> = Arc::from(cb);
            let cb_fn: SyncEventCallback = Arc::new(move |event| {
                shared.on_event(to_ffi_sync_server_event(event));
            });
            cb_fn
        });

        let mut guard = self
            .listener
            .lock()
            .map_err(|_| lock_poisoned("LAN listener"))?;

        // Stop any previously running listener cleanly before rebinding.
        if let Some(mut existing) = guard.take() {
            existing.stop();
        }

        let server = LanSyncServer::start_with_observer(
            ip,
            port,
            self.store.clone(),
            self.policy,
            observer,
        )?;
        let info = FfiLanListenerInfo {
            bind_ip: server.local_addr().ip().to_string(),
            port: server.port(),
        };
        *guard = Some(server);
        Ok(info)
    }

    pub fn stop_lan_listener(&self) -> Result<(), FolioPulseError> {
        let mut guard = self
            .listener
            .lock()
            .map_err(|_| lock_poisoned("LAN listener"))?;
        if let Some(mut server) = guard.take() {
            server.stop();
        }
        Ok(())
    }

    pub fn revoke_peer(&self, peer_id: &str) -> Result<FfiSyncStatus, FolioPulseError> {
        let trimmed = peer_id.trim();
        if trimmed.is_empty() {
            return Err(FolioPulseError::Validation {
                message: "peer_id is required".into(),
            });
        }
        self.store.revoke_peer(trimmed)?;
        self.get_sync_status()
    }

    pub fn delete_peer(&self, peer_id: &str) -> Result<FfiSyncStatus, FolioPulseError> {
        let trimmed = peer_id.trim();
        if trimmed.is_empty() {
            return Err(FolioPulseError::Validation {
                message: "peer_id is required".into(),
            });
        }
        self.store.delete_peer(trimmed)?;
        self.get_sync_status()
    }
}

fn parse_strict_ip(raw: &str) -> Result<IpAddr, FolioPulseError> {
    let trimmed = raw.trim();
    trimmed.parse::<IpAddr>().map_err(|_| FolioPulseError::Validation {
        message: format!(
            "invalid IP address '{raw}' (DNS hostnames are forbidden for LAN-only sync)"
        ),
    })
}

fn count_pending_local_changes(
    store: &SqliteSyncStore,
    last_pushed_hlc: &str,
) -> Result<u64, FolioPulseError> {
    let batches = store.extract_delta_batches(last_pushed_hlc, None)?;
    let total: usize = batches
        .iter()
        .map(|b| b.assets.len() + b.transactions.len() + b.dca_plans.len())
        .sum();
    Ok(total as u64)
}

fn lock_poisoned(resource: &str) -> FolioPulseError {
    FolioPulseError::Internal {
        message: format!("{resource} lock poisoned"),
    }
}
