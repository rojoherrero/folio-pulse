mod client_ops;
mod coordinator;
mod listener;
pub mod mdns;
pub mod network;

use folio_pulse_core::infra::sqlite::sync_repo::{SqliteSyncStore, SyncPeerRecord};
use folio_pulse_core::sync::transport::{PairOutcome, SyncReport};
use mdns::DiscoveredLanPeer;
use network::LanInterfaceCandidate;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenerState {
    Paused,
    Listening { ip: IpAddr, port: u16 },
    Offline(String),
}

#[derive(Debug, Clone)]
pub struct SyncOverviewSnapshot {
    pub device_id: String,
    pub device_name: String,
    pub cert_sha256: String,
    pub listener_state: ListenerState,
    pub mdns_active: bool,
    pub mdns_warning: Option<String>,
    pub lan_interfaces: Vec<LanInterfaceCandidate>,
    pub peers: Vec<SyncPeerRecord>,
    pub discovered_peers: HashMap<String, DiscoveredLanPeer>,
}

impl Default for SyncOverviewSnapshot {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            device_name: "Folio Pulse Desktop".into(),
            cert_sha256: String::new(),
            listener_state: ListenerState::Paused,
            mdns_active: false,
            mdns_warning: None,
            lan_interfaces: Vec::new(),
            peers: Vec::new(),
            discovered_peers: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub enum DesktopSyncCommand {
    ApplyConfig {
        enabled: bool,
        preferred_bind_ip: String,
        preferred_port: u16,
    },
    RefreshSnapshot,
    UpdateDeviceName(String),
    ArmPairing {
        share_api_keys: bool,
    },
    DisarmPairing,
    RevokePeer(String),
    DeletePeer(String),
    SyncWithPeer {
        peer_device_id: String,
        ip_str: String,
        port: u16,
    },
    PairWithUri(String),
}

#[derive(Debug)]
pub enum DesktopSyncEvent {
    SnapshotUpdated(SyncOverviewSnapshot),
    PairingArmed {
        qr_uri: String,
        expires_at: Instant,
        share_api_keys: bool,
        lan_ip: IpAddr,
        port: u16,
    },
    PairingDisarmed,
    PeerPaired {
        peer_name: String,
        peer_ip: String,
        shared_api_keys: bool,
    },
    IncomingSyncCompleted(SyncReport),
    ManualSyncFinished {
        peer_device_id: String,
        result: Result<SyncReport, String>,
    },
    PairClientFinished {
        outcome: Result<PairOutcome, String>,
        initial_sync: Option<Result<SyncReport, String>>,
    },
    Warning(String),
}

pub struct DesktopSyncHandle {
    tx: Sender<DesktopSyncCommand>,
    rx: Receiver<DesktopSyncEvent>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl DesktopSyncHandle {
    pub fn spawn(store: SqliteSyncStore) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let repaint_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let repaint_clone = repaint_ctx.clone();

        thread::spawn(move || {
            coordinator::run_coordinator(store, cmd_rx, evt_tx, repaint_clone);
        });

        Self {
            tx: cmd_tx,
            rx: evt_rx,
            repaint_ctx,
        }
    }

    pub fn bind_egui_context(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn send(&self, cmd: DesktopSyncCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn poll_events(&self) -> Vec<DesktopSyncEvent> {
        let mut out = Vec::new();
        while let Ok(evt) = self.rx.try_recv() {
            out.push(evt);
        }
        out
    }
}
