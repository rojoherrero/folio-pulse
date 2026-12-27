use super::{ActiveView, FolioPulseApp};
use crate::sync_runtime::{DesktopSyncCommand, ListenerState};
use crate::ui::theme;
use crate::worker::WorkerCommand;
use chrono::Local;
use egui::{Color32, Margin, RichText};

impl FolioPulseApp {
    pub(super) fn render_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_nav")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(18, 10))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Folio Pulse")
                            .size(18.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("EUR")
                            .size(11.0)
                            .strong()
                            .color(theme::ACCENT_CYAN),
                    );

                    ui.add_space(20.0);
                    if ui
                        .selectable_label(
                            self.active_view == ActiveView::Dashboard,
                            RichText::new("Overview").size(13.5),
                        )
                        .clicked()
                    {
                        self.active_view = ActiveView::Dashboard;
                    }
                    if ui
                        .selectable_label(
                            self.active_view == ActiveView::Transactions,
                            RichText::new("Transactions").size(13.5),
                        )
                        .clicked()
                    {
                        self.active_view = ActiveView::Transactions;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_modal.open_with(&self.settings);
                        }

                        let (dot_color, sync_label) = self.lan_sync_pill_style();
                        let sync_btn = ui.button(
                            RichText::new(format!("● {sync_label}")).color(dot_color),
                        );
                        if sync_btn.clicked() {
                            self.sync_modal.open_with(&self.settings);
                            self.sync.send(DesktopSyncCommand::RefreshSnapshot);
                        }

                        let refresh_label = if self.is_refreshing {
                            "Refreshing…"
                        } else {
                            "Refresh Prices"
                        };
                        if ui
                            .add_enabled(!self.is_refreshing, egui::Button::new(refresh_label))
                            .clicked()
                        {
                            self.is_refreshing = true;
                            self.worker
                                .send(WorkerCommand::RefreshMarketData { force: true });
                        }

                        if ui.button(RichText::new("+ Add Purchase").strong()).clicked() {
                            self.purchase_modal.open_fresh();
                        }

                        if ui.button("Import CSV").clicked() {
                            self.open_csv_picker(ctx);
                        }

                        if let Some(updated) = self.summary.last_updated {
                            let local = updated.with_timezone(&Local);
                            ui.label(
                                RichText::new(format!("Updated {}", local.format("%H:%M")))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                });
            });
    }

    pub(super) fn render_footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(18, 6))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, color)) = &self.status_banner {
                        ui.label(RichText::new(msg).size(11.5).color(*color));
                        if ui.small_button("×").clicked() {
                            self.status_banner = None;
                        }
                    } else {
                        ui.label(
                            RichText::new("Local SQLite · EUR Portfolio")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Data: Eulerpool · CoinGecko · OpenFIGI")
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
            });
    }

    pub(super) fn render_drop_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("csv_drop_overlay"),
            ));
            painter.rect_filled(
                screen,
                egui::CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(13, 17, 23, 200),
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop CSV file to preview & import transactions",
                egui::FontId::proportional(22.0),
                theme::ACCENT_CYAN,
            );
        }
    }

    fn lan_sync_pill_style(&self) -> (Color32, String) {
        let count = self.sync_modal.active_peer_count();
        match &self.sync_modal.snapshot.listener_state {
            ListenerState::Listening { .. } => {
                let label = if count > 0 {
                    format!("LAN Sync ({count})")
                } else {
                    "LAN Sync".to_string()
                };
                (theme::POSITIVE_GREEN, label)
            }
            ListenerState::Offline(_) => (theme::WARNING_AMBER, "LAN Offline".to_string()),
            ListenerState::Paused => (theme::TEXT_MUTED, "LAN Sync Off".to_string()),
        }
    }
}
