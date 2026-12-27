use crate::sync_runtime::coordinator::InternalMsg;
use crate::sync_runtime::mdns::{MdnsHandle, MdnsPeerEvent};
use crate::sync_runtime::network::{
    LanInterfaceCandidate, discover_lan_interfaces, select_bind_ip,
};
use crate::sync_runtime::{DesktopSyncEvent, ListenerState};
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::sync::lan_guard::LanPolicy;
use folio_pulse_core::sync::pairing::{DEFAULT_PAIRING_TTL_SECS, PairingSession};
use folio_pulse_core::sync::transport::SyncServerEvent;
use folio_pulse_core::sync::transport::server::LanSyncServer;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Owns the active `LanSyncServer` and `MdnsHandle` lifecycle for the desktop coordinator.
pub(super) struct ListenerSlot {
    server: Option<LanSyncServer>,
    mdns: Option<MdnsHandle>,
    pub state: ListenerState,
    pub mdns_active: bool,
    pub mdns_warning: Option<String>,
    pub lan_interfaces: Vec<LanInterfaceCandidate>,
}

impl ListenerSlot {
    pub fn new() -> Self {
        Self {
            server: None,
            mdns: None,
            state: ListenerState::Paused,
            mdns_active: false,
            mdns_warning: None,
            lan_interfaces: Vec::new(),
        }
    }

    pub fn refresh_interfaces(&mut self) {
        self.lan_interfaces = discover_lan_interfaces();
    }

    pub fn disarm_pairing(&self) {
        if let Some(server) = &self.server {
            server.disarm_pairing();
        }
    }

    pub fn restart(
        &mut self,
        enabled: bool,
        preferred_bind_ip: &str,
        preferred_port: u16,
        store: &SqliteSyncStore,
        internal_tx: &Sender<InternalMsg>,
    ) {
        self.mdns = None;
        self.mdns_active = false;
        self.mdns_warning = None;
        if let Some(mut srv) = self.server.take() {
            srv.disarm_pairing();
            srv.stop();
        }

        self.lan_interfaces = discover_lan_interfaces();
        if !enabled {
            self.state = ListenerState::Paused;
            return;
        }

        let Some(bind_ip) = select_bind_ip(&self.lan_interfaces, preferred_bind_ip) else {
            self.state = ListenerState::Offline(
                "No private LAN interface (RFC 1918 / ULA / link-local) detected.".into(),
            );
            return;
        };

        let tx_obs = internal_tx.clone();
        let observer = Arc::new(move |evt: SyncServerEvent| {
            let _ = tx_obs.send(InternalMsg::ServerEvent(evt));
        });

        let started = LanSyncServer::start_with_observer(
            bind_ip,
            preferred_port,
            store.clone(),
            LanPolicy::StrictLanOnly,
            Some(observer.clone()),
        )
        .or_else(|err| match &err {
            folio_pulse_core::sync::SyncError::Io(io_err)
                if io_err.kind() == ErrorKind::AddrInUse =>
            {
                LanSyncServer::start_with_observer(
                    bind_ip,
                    0,
                    store.clone(),
                    LanPolicy::StrictLanOnly,
                    Some(observer),
                )
            }
            _ => Err(err),
        });

        match started {
            Ok(server) => {
                let bound_port = server.port();
                self.server = Some(server);
                self.state = ListenerState::Listening {
                    ip: bind_ip,
                    port: bound_port,
                };
                self.restart_mdns(bind_ip, bound_port, store, internal_tx);
            }
            Err(err) => {
                self.state = ListenerState::Offline(format!("Could not bind {bind_ip}: {err}"));
            }
        }
    }

    pub fn restart_mdns_if_listening(
        &mut self,
        store: &SqliteSyncStore,
        internal_tx: &Sender<InternalMsg>,
    ) {
        if let ListenerState::Listening { ip, port } = self.state {
            self.restart_mdns(ip, port, store, internal_tx);
        }
    }

    fn restart_mdns(
        &mut self,
        bind_ip: IpAddr,
        port: u16,
        store: &SqliteSyncStore,
        internal_tx: &Sender<InternalMsg>,
    ) {
        self.mdns = None;
        self.mdns_active = false;
        self.mdns_warning = None;
        let Ok((identity, _)) = store.load_identity() else {
            return;
        };
        let tx_mdns = internal_tx.clone();
        let cb = Arc::new(move |evt: MdnsPeerEvent| {
            let _ = tx_mdns.send(InternalMsg::MdnsEvent(evt));
        });
        match MdnsHandle::start(&identity.device_id, &identity.device_name, bind_ip, port, cb) {
            Ok(handle) => {
                self.mdns = Some(handle);
                self.mdns_active = true;
            }
            Err(err) => {
                self.mdns_warning = Some(format!("mDNS unavailable (manual IP still works): {err}"));
            }
        }
    }

    pub fn arm_pairing(
        &self,
        store: &SqliteSyncStore,
        share_api_keys: bool,
    ) -> Result<DesktopSyncEvent, String> {
        let ListenerState::Listening { ip, port } = self.state else {
            return Err(
                "Enable LAN Sync and ensure a LAN interface is connected before pairing.".into(),
            );
        };
        let Some(server) = &self.server else {
            return Err("LAN sync listener is not active.".into());
        };
        let (identity, _) = store
            .load_identity()
            .map_err(|e| format!("Could not load local sync identity: {e}"))?;

        let ttl = Duration::from_secs(DEFAULT_PAIRING_TTL_SECS);
        let session = PairingSession::start(
            &identity,
            vec![ip],
            port,
            share_api_keys,
            ttl,
            LanPolicy::StrictLanOnly,
        )
        .map_err(|e| format!("Failed to start pairing session: {e}"))?;

        let qr_uri = session.qr_uri();
        let expires_at = Instant::now() + ttl;
        server.arm_pairing(Arc::new(session));

        Ok(DesktopSyncEvent::PairingArmed {
            qr_uri,
            expires_at,
            share_api_keys,
            lan_ip: ip,
            port,
        })
    }
}
