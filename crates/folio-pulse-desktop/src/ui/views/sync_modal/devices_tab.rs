use crate::sync_runtime::ListenerState;
use crate::ui::theme;
use crate::ui::views::sync_modal::SyncModalAction;
use crate::ui::views::sync_modal::peers_list::render_peers_section;
use crate::ui::views::sync_modal::state::{SyncModalState, short_fingerprint};
use egui::{ComboBox, RichText, Ui};

pub(super) fn render_devices_tab(ui: &mut Ui, state: &mut SyncModalState) -> SyncModalAction {
    let mut action = render_status_and_network_card(ui, state);
    if !matches!(action, SyncModalAction::None) {
        return action;
    }

    ui.add_space(10.0);
    render_peers_section(ui, state, &mut action);
    action
}

fn render_status_and_network_card(ui: &mut Ui, state: &mut SyncModalState) -> SyncModalAction {
    let mut action = SyncModalAction::None;

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            let (dot_color, status_text) = match &state.snapshot.listener_state {
                ListenerState::Listening { ip, port } => (
                    theme::POSITIVE_GREEN,
                    format!("Listening on {ip}:{port} (mTLS 1.3 · LAN Only)"),
                ),
                ListenerState::Paused => (theme::TEXT_MUTED, "LAN Sync Paused".to_string()),
                ListenerState::Offline(reason) => {
                    (theme::WARNING_AMBER, format!("LAN Offline — {reason}"))
                }
            };

            ui.label(RichText::new("●").color(dot_color).size(14.0));
            ui.label(
                RichText::new(status_text)
                    .size(13.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Retry / Refresh").clicked() {
                    action = SyncModalAction::RetryListener;
                }
                let mut enabled = state.lan_sync_enabled_draft;
                if ui.checkbox(&mut enabled, "Enable LAN Sync").changed() {
                    state.lan_sync_enabled_draft = enabled;
                    let port = state
                        .port_draft
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|&p| p > 0)
                        .unwrap_or(folio_pulse_core::sync::DEFAULT_SYNC_PORT);
                    action = SyncModalAction::SaveNetworkConfig {
                        enabled,
                        bind_ip: state.bind_ip_draft.clone(),
                        port,
                    };
                }
            });
        });

        ui.add_space(4.0);
        if state.snapshot.mdns_active {
            ui.label(
                RichText::new("mDNS active: advertising & browsing _foliopulse._tcp.local.")
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
        } else if let Some(warn) = &state.snapshot.mdns_warning {
            ui.label(RichText::new(warn).size(11.5).color(theme::WARNING_AMBER));
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        egui::Grid::new("sync_identity_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Device Name:");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.device_name_draft)
                            .desired_width(240.0),
                    );
                    if ui.small_button("Save Name").clicked()
                        && !state.device_name_draft.trim().is_empty()
                    {
                        action = SyncModalAction::UpdateDeviceName(
                            state.device_name_draft.trim().to_string(),
                        );
                    }
                });
                ui.end_row();

                ui.label("Cert Fingerprint:");
                ui.horizontal(|ui| {
                    let short = short_fingerprint(&state.snapshot.cert_sha256);
                    let hover = format!(
                        "Device ID: {}\nSHA-256: {}",
                        state.snapshot.device_id, state.snapshot.cert_sha256
                    );
                    ui.label(RichText::new(short).monospace().color(theme::ACCENT_CYAN))
                        .on_hover_text(hover);
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(state.snapshot.cert_sha256.clone());
                        state.feedback = Some(("Certificate SHA-256 copied.".into(), false));
                    }
                });
                ui.end_row();

                ui.label("LAN Interface:");
                let selected_label = if state.bind_ip_draft.trim().is_empty() {
                    let auto_ip = state
                        .snapshot
                        .lan_interfaces
                        .iter()
                        .find(|c| !c.is_virtual)
                        .or_else(|| state.snapshot.lan_interfaces.first())
                        .map(|c| c.ip.to_string())
                        .unwrap_or_else(|| "none".into());
                    format!("Auto ({auto_ip})")
                } else {
                    state
                        .snapshot
                        .lan_interfaces
                        .iter()
                        .find(|c| c.ip.to_string() == state.bind_ip_draft)
                        .map(|c| c.display_label())
                        .unwrap_or_else(|| state.bind_ip_draft.clone())
                };
                ComboBox::from_id_salt("lan_iface_combo")
                    .selected_text(selected_label)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut state.bind_ip_draft,
                            String::new(),
                            "Auto (primary physical LAN)",
                        );
                        for cand in &state.snapshot.lan_interfaces {
                            ui.selectable_value(
                                &mut state.bind_ip_draft,
                                cand.ip.to_string(),
                                cand.display_label(),
                            );
                        }
                    });
                ui.end_row();

                ui.label("Preferred Port:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut state.port_draft).desired_width(80.0));
                    if ui.small_button("Apply Network").clicked() {
                        match state.port_draft.trim().parse::<u16>() {
                            Ok(port) if port > 0 => {
                                state.network_error = None;
                                action = SyncModalAction::SaveNetworkConfig {
                                    enabled: state.lan_sync_enabled_draft,
                                    bind_ip: state.bind_ip_draft.clone(),
                                    port,
                                };
                            }
                            _ => {
                                state.network_error =
                                    Some("Port must be a number between 1 and 65535.".into());
                            }
                        }
                    }
                    ui.label(
                        RichText::new("(falls back to free port if busy)")
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
                ui.end_row();
            });

        if let Some(err) = &state.network_error {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(11.5).color(theme::NEGATIVE_RED));
        }
    });

    action
}
