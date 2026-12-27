use crate::sync_runtime::coordinator::InternalMsg;
use crate::sync_runtime::mdns::DiscoveredLanPeer;
use crate::sync_runtime::{DesktopSyncCommand, DesktopSyncEvent};
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::sync::lan_guard::{LanEndpoint, LanPolicy};
use folio_pulse_core::sync::transport::client::{pair_with_qr_uri, sync_with_peer};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

pub(super) struct ClientOpContext {
    pub store: SqliteSyncStore,
    pub evt_tx: Sender<DesktopSyncEvent>,
    pub repaint: Arc<Mutex<Option<egui::Context>>>,
    pub internal_tx: Sender<InternalMsg>,
}

pub(super) fn spawn_manual_sync(
    ctx: ClientOpContext,
    peer_device_id: String,
    ip_str: String,
    port: u16,
    discovered: Option<DiscoveredLanPeer>,
) {
    thread::spawn(move || {
        let endpoint_res = if !ip_str.trim().is_empty() {
            LanEndpoint::parse_ip(&ip_str, port, LanPolicy::StrictLanOnly)
        } else if let Some(m) = discovered {
            LanEndpoint::new(m.ip, m.port, LanPolicy::StrictLanOnly)
        } else {
            Err(folio_pulse_core::sync::SyncError::InvalidPayload(
                "Peer not discovered via mDNS — enter its LAN IP and port.".into(),
            ))
        };

        let result = endpoint_res
            .and_then(|ep| {
                sync_with_peer(ep, &peer_device_id, &ctx.store, LanPolicy::StrictLanOnly)
            })
            .map_err(|e| e.to_string());

        let _ = ctx.evt_tx.send(DesktopSyncEvent::ManualSyncFinished {
            peer_device_id,
            result,
        });
        let _ = ctx
            .internal_tx
            .send(InternalMsg::Command(DesktopSyncCommand::RefreshSnapshot));
        wake_ui(&ctx.repaint);
    });
}

pub(super) fn spawn_pair_with_uri(ctx: ClientOpContext, uri: String) {
    thread::spawn(move || {
        let result = pair_with_qr_uri(&uri, &ctx.store, LanPolicy::StrictLanOnly)
            .map_err(|e| e.to_string());

        // Immediately trigger first bidirectional sync after successful pairing.
        let initial_sync = if let Ok(ref outcome) = result
            && let Ok(Some(peer)) = ctx.store.get_peer(&outcome.peer_device_id)
            && let (Some(ip_str), Some(port)) = (peer.last_known_ip, peer.last_known_port)
            && let Ok(ep) = LanEndpoint::parse_ip(&ip_str, port, LanPolicy::StrictLanOnly)
        {
            Some(
                sync_with_peer(
                    ep,
                    &outcome.peer_device_id,
                    &ctx.store,
                    LanPolicy::StrictLanOnly,
                )
                .map_err(|e| e.to_string()),
            )
        } else {
            None
        };

        let _ = ctx.evt_tx.send(DesktopSyncEvent::PairClientFinished {
            outcome: result,
            initial_sync,
        });
        let _ = ctx
            .internal_tx
            .send(InternalMsg::Command(DesktopSyncCommand::RefreshSnapshot));
        wake_ui(&ctx.repaint);
    });
}

fn wake_ui(repaint: &Arc<Mutex<Option<egui::Context>>>) {
    if let Ok(guard) = repaint.lock()
        && let Some(ctx) = guard.as_ref()
    {
        ctx.request_repaint();
    }
}
