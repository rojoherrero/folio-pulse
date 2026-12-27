use crate::sync_runtime::mdns::device_id_prefix;
use crate::ui::theme;
use crate::ui::views::sync_modal::SyncModalAction;
use crate::ui::views::sync_modal::state::{
    SyncModalState, format_rfc3339_local, short_fingerprint,
};
use egui::{RichText, Ui};
use folio_pulse_core::infra::sqlite::sync_repo::SyncPeerRecord;

pub(super) fn render_peers_section(
    ui: &mut Ui,
    state: &mut SyncModalState,
    action: &mut SyncModalAction,
) {
    let active_peers: Vec<SyncPeerRecord> = state
        .snapshot
        .peers
        .iter()
        .filter(|p| !p.revoked)
        .cloned()
        .collect();
    let revoked_peers: Vec<SyncPeerRecord> = state
        .snapshot
        .peers
        .iter()
        .filter(|p| p.revoked)
        .cloned()
        .collect();

    ui.label(
        RichText::new(format!("Paired Devices ({})", active_peers.len()))
            .size(14.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
    ui.add_space(4.0);

    if active_peers.is_empty() {
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new(
                    "No paired devices yet. Switch to the \"Pair Device\" tab to generate a one-time LAN QR code.",
                )
                .size(12.5)
                .color(theme::TEXT_SECONDARY),
            );
        });
    } else {
        for peer in &active_peers {
            render_active_peer_row(ui, state, peer, action);
            ui.add_space(6.0);
        }
    }

    if !revoked_peers.is_empty() {
        ui.add_space(6.0);
        render_revoked_peers(ui, &revoked_peers, action);
    }
}

fn render_revoked_peers(
    ui: &mut Ui,
    revoked_peers: &[SyncPeerRecord],
    action: &mut SyncModalAction,
) {
    egui::CollapsingHeader::new(
        RichText::new(format!("Revoked Devices ({})", revoked_peers.len()))
            .size(12.5)
            .color(theme::TEXT_MUTED),
    )
    .default_open(false)
    .show(ui, |ui| {
        for peer in revoked_peers {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&peer.peer_name)
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.label(
                    RichText::new(format!("({})", short_fingerprint(&peer.cert_sha256)))
                        .size(11.0)
                        .monospace()
                        .color(theme::TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Forget").clicked() {
                        *action = SyncModalAction::DeletePeer(peer.peer_device_id.clone());
                    }
                });
            });
        }
    });
}

fn render_active_peer_row(
    ui: &mut Ui,
    state: &mut SyncModalState,
    peer: &SyncPeerRecord,
    action: &mut SyncModalAction,
) {
    let id_prefix = device_id_prefix(&peer.peer_device_id);
    let mdns_match = state.snapshot.discovered_peers.get(&id_prefix).cloned();
    let is_syncing = state
        .syncing_peers
        .get(&peer.peer_device_id)
        .copied()
        .unwrap_or(false);

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&peer.peer_name)
                            .size(13.5)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    if let Some(ref m) = mdns_match {
                        ui.label(
                            RichText::new(format!("● Online ({}:{})", m.ip, m.port))
                                .size(11.5)
                                .color(theme::POSITIVE_GREEN),
                        );
                    } else if let Some(ref ip) = peer.last_known_ip {
                        let port_txt = peer
                            .last_known_port
                            .map(|p| format!(":{p}"))
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!("Last LAN: {ip}{port_txt}"))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                });
                ui.label(
                    RichText::new(format!(
                        "Last sync: {} · Paired: {}",
                        format_rfc3339_local(peer.last_sync_at.as_deref()),
                        format_rfc3339_local(Some(&peer.paired_at)),
                    ))
                    .size(11.5)
                    .color(theme::TEXT_SECONDARY),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirming = state.pending_revoke_peer_id.as_deref()
                    == Some(peer.peer_device_id.as_str());
                if confirming {
                    if ui.small_button("Cancel").clicked() {
                        state.pending_revoke_peer_id = None;
                    }
                    if ui
                        .small_button(RichText::new("Confirm Revoke").color(theme::NEGATIVE_RED))
                        .clicked()
                    {
                        state.pending_revoke_peer_id = None;
                        *action = SyncModalAction::RevokePeer(peer.peer_device_id.clone());
                    }
                } else if ui
                    .small_button(RichText::new("Revoke").color(theme::NEGATIVE_RED))
                    .clicked()
                {
                    state.pending_revoke_peer_id = Some(peer.peer_device_id.clone());
                }

                if ui
                    .small_button("IP…")
                    .on_hover_text("Enter manual LAN IP & port override")
                    .clicked()
                {
                    state.manual_endpoint_peer_id = Some(peer.peer_device_id.clone());
                    state.manual_ip_draft = peer.last_known_ip.clone().unwrap_or_default();
                    state.manual_port_draft = peer
                        .last_known_port
                        .unwrap_or(folio_pulse_core::sync::DEFAULT_SYNC_PORT)
                        .to_string();
                }

                let sync_label = if is_syncing { "Syncing…" } else { "Sync Now" };
                if ui
                    .add_enabled(!is_syncing, egui::Button::new(sync_label).small())
                    .clicked()
                {
                    if let Some(ref m) = mdns_match {
                        *action = SyncModalAction::SyncWithPeer {
                            peer_device_id: peer.peer_device_id.clone(),
                            ip_str: m.ip.to_string(),
                            port: m.port,
                        };
                    } else if let (Some(ip), Some(port)) =
                        (peer.last_known_ip.clone(), peer.last_known_port)
                    {
                        *action = SyncModalAction::SyncWithPeer {
                            peer_device_id: peer.peer_device_id.clone(),
                            ip_str: ip,
                            port,
                        };
                    } else {
                        state.manual_endpoint_peer_id = Some(peer.peer_device_id.clone());
                        state.manual_ip_draft = peer.last_known_ip.clone().unwrap_or_default();
                        state.manual_port_draft = peer
                            .last_known_port
                            .unwrap_or(folio_pulse_core::sync::DEFAULT_SYNC_PORT)
                            .to_string();
                    }
                }
            });
        });

        if state.manual_endpoint_peer_id.as_deref() == Some(peer.peer_device_id.as_str()) {
            render_manual_endpoint_bar(ui, state, &peer.peer_device_id, action);
        }
    });
}

fn render_manual_endpoint_bar(
    ui: &mut Ui,
    state: &mut SyncModalState,
    peer_device_id: &str,
    action: &mut SyncModalAction,
) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Manual LAN IP:").size(11.5));
        ui.add(
            egui::TextEdit::singleline(&mut state.manual_ip_draft)
                .desired_width(130.0)
                .hint_text("192.168.1.50"),
        );
        ui.label(RichText::new("Port:").size(11.5));
        ui.add(egui::TextEdit::singleline(&mut state.manual_port_draft).desired_width(60.0));
        if ui.small_button("Connect").clicked() {
            if let Ok(port) = state.manual_port_draft.trim().parse::<u16>()
                && port > 0
            {
                *action = SyncModalAction::SyncWithPeer {
                    peer_device_id: peer_device_id.to_string(),
                    ip_str: state.manual_ip_draft.trim().to_string(),
                    port,
                };
                state.manual_endpoint_peer_id = None;
            } else {
                state.feedback = Some(("Invalid manual port.".into(), true));
            }
        }
        if ui.small_button("Close").clicked() {
            state.manual_endpoint_peer_id = None;
        }
    });
}
