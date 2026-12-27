use crate::sync_runtime::client_ops::{ClientOpContext, spawn_manual_sync, spawn_pair_with_uri};
use crate::sync_runtime::listener::ListenerSlot;
use crate::sync_runtime::mdns::{DiscoveredLanPeer, MdnsPeerEvent, device_id_prefix};
use crate::sync_runtime::network::default_desktop_device_name;
use crate::sync_runtime::{DesktopSyncCommand, DesktopSyncEvent, SyncOverviewSnapshot};
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::sync::transport::SyncServerEvent;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

pub(super) enum InternalMsg {
    Command(DesktopSyncCommand),
    ServerEvent(SyncServerEvent),
    MdnsEvent(MdnsPeerEvent),
}

struct Coordinator {
    store: SqliteSyncStore,
    evt_tx: Sender<DesktopSyncEvent>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    internal_tx: Sender<InternalMsg>,
    listener: ListenerSlot,
    discovered_peers: HashMap<String, DiscoveredLanPeer>,
}

pub(super) fn run_coordinator(
    store: SqliteSyncStore,
    cmd_rx: Receiver<DesktopSyncCommand>,
    evt_tx: Sender<DesktopSyncEvent>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    let (internal_tx, internal_rx) = std::sync::mpsc::channel::<InternalMsg>();

    let cmd_forward_tx = internal_tx.clone();
    thread::spawn(move || {
        while let Ok(cmd) = cmd_rx.recv() {
            if cmd_forward_tx.send(InternalMsg::Command(cmd)).is_err() {
                break;
            }
        }
    });

    // Seed Desktop hostname once if device_name is still on the generic migration default.
    if let Ok((identity, _)) = store.load_identity()
        && identity.device_name == "Folio Pulse"
    {
        let _ = store.set_device_name(&default_desktop_device_name());
    }

    let mut coord = Coordinator {
        store,
        evt_tx,
        repaint_ctx,
        internal_tx,
        listener: ListenerSlot::new(),
        discovered_peers: HashMap::new(),
    };

    while let Ok(msg) = internal_rx.recv() {
        match msg {
            InternalMsg::Command(cmd) => coord.handle_command(cmd),
            InternalMsg::ServerEvent(evt) => coord.handle_server_event(evt),
            InternalMsg::MdnsEvent(evt) => coord.handle_mdns_event(evt),
        }
    }
}

impl Coordinator {
    fn emit(&self, event: DesktopSyncEvent) {
        let _ = self.evt_tx.send(event);
        if let Ok(guard) = self.repaint_ctx.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    }

    fn emit_snapshot(&self) {
        let Ok((identity, _)) = self.store.load_identity() else {
            return;
        };
        let peers = self.store.list_peers().unwrap_or_default();
        let snapshot = SyncOverviewSnapshot {
            device_id: identity.device_id,
            device_name: identity.device_name,
            cert_sha256: identity.cert_sha256,
            listener_state: self.listener.state.clone(),
            mdns_active: self.listener.mdns_active,
            mdns_warning: self.listener.mdns_warning.clone(),
            lan_interfaces: self.listener.lan_interfaces.clone(),
            peers,
            discovered_peers: self.discovered_peers.clone(),
        };
        self.emit(DesktopSyncEvent::SnapshotUpdated(snapshot));
    }

    fn handle_command(&mut self, cmd: DesktopSyncCommand) {
        match cmd {
            DesktopSyncCommand::ApplyConfig {
                enabled,
                preferred_bind_ip,
                preferred_port,
            } => {
                let port = if preferred_port == 0 {
                    folio_pulse_core::sync::DEFAULT_SYNC_PORT
                } else {
                    preferred_port
                };
                self.discovered_peers.clear();
                self.listener.restart(
                    enabled,
                    &preferred_bind_ip,
                    port,
                    &self.store,
                    &self.internal_tx,
                );
                self.emit(DesktopSyncEvent::PairingDisarmed);
                self.emit_snapshot();
            }
            DesktopSyncCommand::RefreshSnapshot => {
                self.listener.refresh_interfaces();
                self.emit_snapshot();
            }
            DesktopSyncCommand::UpdateDeviceName(name) => match self.store.set_device_name(&name) {
                Ok(()) => {
                    self.listener
                        .restart_mdns_if_listening(&self.store, &self.internal_tx);
                    self.emit_snapshot();
                }
                Err(e) => {
                    self.emit(DesktopSyncEvent::Warning(format!(
                        "Could not update device name: {e}"
                    )));
                }
            },
            DesktopSyncCommand::ArmPairing { share_api_keys } => {
                match self.listener.arm_pairing(&self.store, share_api_keys) {
                    Ok(evt) => self.emit(evt),
                    Err(msg) => self.emit(DesktopSyncEvent::Warning(msg)),
                }
            }
            DesktopSyncCommand::DisarmPairing => {
                self.listener.disarm_pairing();
                self.emit(DesktopSyncEvent::PairingDisarmed);
            }
            DesktopSyncCommand::RevokePeer(peer_id) => {
                if let Err(e) = self.store.revoke_peer(&peer_id) {
                    self.emit(DesktopSyncEvent::Warning(format!(
                        "Failed to revoke peer: {e}"
                    )));
                }
                self.emit_snapshot();
            }
            DesktopSyncCommand::DeletePeer(peer_id) => {
                if let Err(e) = self.store.delete_peer(&peer_id) {
                    self.emit(DesktopSyncEvent::Warning(format!(
                        "Failed to forget peer: {e}"
                    )));
                }
                self.emit_snapshot();
            }
            DesktopSyncCommand::SyncWithPeer {
                peer_device_id,
                ip_str,
                port,
            } => {
                let discovered = self
                    .discovered_peers
                    .get(&device_id_prefix(&peer_device_id))
                    .cloned();
                spawn_manual_sync(
                    self.client_ctx(),
                    peer_device_id,
                    ip_str,
                    port,
                    discovered,
                );
            }
            DesktopSyncCommand::PairWithUri(uri) => {
                spawn_pair_with_uri(self.client_ctx(), uri);
            }
        }
    }

    fn client_ctx(&self) -> ClientOpContext {
        ClientOpContext {
            store: self.store.clone(),
            evt_tx: self.evt_tx.clone(),
            repaint: self.repaint_ctx.clone(),
            internal_tx: self.internal_tx.clone(),
        }
    }

    fn handle_server_event(&mut self, evt: SyncServerEvent) {
        match evt {
            SyncServerEvent::PeerPaired {
                peer_name,
                peer_ip,
                shared_api_keys,
                ..
            } => {
                self.emit(DesktopSyncEvent::PairingDisarmed);
                self.emit(DesktopSyncEvent::PeerPaired {
                    peer_name,
                    peer_ip,
                    shared_api_keys,
                });
                self.emit_snapshot();
            }
            SyncServerEvent::SyncCompleted(report) => {
                self.emit(DesktopSyncEvent::IncomingSyncCompleted(report));
                self.emit_snapshot();
            }
            SyncServerEvent::ConnectionRejected { peer_ip, reason } => {
                self.emit(DesktopSyncEvent::Warning(format!(
                    "Rejected LAN sync from {peer_ip}: {reason}"
                )));
            }
        }
    }

    fn handle_mdns_event(&mut self, evt: MdnsPeerEvent) {
        match evt {
            MdnsPeerEvent::Resolved(peer) => {
                self.discovered_peers.insert(peer.id_prefix.clone(), peer);
                self.emit_snapshot();
            }
            MdnsPeerEvent::Removed { fullname } => {
                let lower = fullname.to_ascii_lowercase();
                let before = self.discovered_peers.len();
                self.discovered_peers
                    .retain(|prefix, _| !lower.contains(&format!("foliopulse-{prefix}")));
                if self.discovered_peers.len() != before {
                    self.emit_snapshot();
                }
            }
        }
    }
}
