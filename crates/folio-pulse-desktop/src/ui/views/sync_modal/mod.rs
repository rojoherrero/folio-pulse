mod devices_tab;
mod pair_tab;
mod peers_list;
pub mod qr_render;
pub mod state;

use crate::ui::theme;
use crate::ui::views::sync_modal::devices_tab::render_devices_tab;
use crate::ui::views::sync_modal::pair_tab::render_pair_tab;
pub use crate::ui::views::sync_modal::state::{SyncModalState, SyncModalTab};
use egui::{Context, RichText, Window};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncModalAction {
    None,
    RetryListener,
    SaveNetworkConfig {
        enabled: bool,
        bind_ip: String,
        port: u16,
    },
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

pub fn render_sync_modal(ctx: &Context, state: &mut SyncModalState) -> SyncModalAction {
    if !state.open {
        return SyncModalAction::None;
    }

    let mut action = SyncModalAction::None;
    let mut keep_open = state.open;

    Window::new("LAN Sync & Devices")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_width(600.0)
        .min_width(540.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        state.active_tab == SyncModalTab::Devices,
                        RichText::new("Devices & Status").size(13.5),
                    )
                    .clicked()
                    && state.switch_tab(SyncModalTab::Devices)
                {
                    action = SyncModalAction::DisarmPairing;
                }
                if ui
                    .selectable_label(
                        state.active_tab == SyncModalTab::Pair,
                        RichText::new("Pair Device").size(13.5),
                    )
                    .clicked()
                    && state.switch_tab(SyncModalTab::Pair)
                {
                    action = SyncModalAction::DisarmPairing;
                }
            });
            ui.separator();
            ui.add_space(6.0);

            if matches!(action, SyncModalAction::None) {
                egui::ScrollArea::vertical()
                    .max_height(520.0)
                    .show(ui, |ui| match state.active_tab {
                        SyncModalTab::Devices => {
                            action = render_devices_tab(ui, state);
                        }
                        SyncModalTab::Pair => {
                            action = render_pair_tab(ui, state);
                        }
                    });
            }

            if let Some((msg, is_err)) = &state.feedback {
                ui.add_space(8.0);
                let color = if *is_err {
                    theme::WARNING_AMBER
                } else {
                    theme::POSITIVE_GREEN
                };
                ui.label(RichText::new(msg).size(12.0).color(color));
            }
        });

    if !keep_open && state.close() {
        return SyncModalAction::DisarmPairing;
    }

    action
}
