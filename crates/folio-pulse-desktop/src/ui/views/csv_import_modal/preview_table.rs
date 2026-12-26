use super::CsvImportModalState;
use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::csv_import::CsvRowStatus;
use folio_pulse_core::domain::money::{format_eur, format_quantity};
use folio_pulse_core::domain::transaction::TransactionKind;
use crate::ui::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;

pub(super) fn render_preview_table(
    ui: &mut Ui,
    state: &mut CsvImportModalState,
    existing_map: &HashMap<&str, &Asset>,
) {
    let table_h = (ui.available_height() - 62.0).max(180.0);
    ui.allocate_ui(egui::vec2(ui.available_width(), table_h), |ui| {
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(28.0).at_least(26.0))
            .column(Column::initial(36.0).at_least(32.0))
            .column(Column::initial(96.0).at_least(80.0))
            .column(Column::initial(88.0).at_least(80.0))
            .column(Column::initial(54.0).at_least(48.0))
            .column(Column::remainder().at_least(170.0))
            .column(Column::initial(78.0).at_least(64.0))
            .column(Column::initial(90.0).at_least(76.0))
            .column(Column::initial(64.0).at_least(54.0))
            .column(Column::initial(92.0).at_least(78.0))
            .column(Column::initial(120.0).at_least(80.0))
            .header(24.0, |mut header| {
                for title in [
                    "",
                    "#",
                    "Status",
                    "Date",
                    "Kind",
                    "Asset",
                    "Qty",
                    "Unit €",
                    "Fee",
                    "Total €",
                    "Notes / Details",
                ] {
                    header.col(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(11.5)
                                .strong()
                                .color(theme::TEXT_MUTED),
                        );
                    });
                }
            })
            .body(|mut body| {
                for row in &mut state.rows {
                    let is_err = row.status.is_error();
                    body.row(30.0, |mut ui_row| {
                        ui_row.col(|ui| {
                            ui.add_enabled(!is_err, egui::Checkbox::without_text(&mut row.selected));
                        });

                        ui_row.col(|ui| {
                            ui.label(
                                RichText::new(row.row_number.to_string())
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        ui_row.col(|ui| {
                            let (label, bg, fg) = match &row.status {
                                CsvRowStatus::Ready => (
                                    "Ready",
                                    Color32::from_rgba_unmultiplied(34, 197, 94, 40),
                                    theme::POSITIVE_GREEN,
                                ),
                                CsvRowStatus::Duplicate => (
                                    "Duplicate",
                                    Color32::from_rgba_unmultiplied(245, 158, 11, 45),
                                    theme::WARNING_AMBER,
                                ),
                                CsvRowStatus::Error(_) => (
                                    "Error",
                                    Color32::from_rgba_unmultiplied(239, 68, 68, 45),
                                    theme::NEGATIVE_RED,
                                ),
                            };
                            egui::Frame::new()
                                .fill(bg)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(label).size(11.0).strong().color(fg));
                                });
                        });

                        ui_row.col(|ui| {
                            let txt = row
                                .date
                                .map(|d| d.format("%Y-%m-%d").to_string())
                                .unwrap_or_else(|| "—".into());
                            ui.label(RichText::new(txt).size(12.0).color(theme::TEXT_PRIMARY));
                        });

                        ui_row.col(|ui| {
                            let c = match row.kind {
                                TransactionKind::Buy => theme::POSITIVE_GREEN,
                                TransactionKind::Sell => theme::NEGATIVE_RED,
                            };
                            ui.label(RichText::new(row.kind.to_string()).size(12.0).color(c));
                        });

                        ui_row.col(|ui| {
                            let resolved = existing_map
                                .get(row.asset_id.as_str())
                                .copied()
                                .or_else(|| state.resolved_assets.get(&row.asset_id));

                            let display = match resolved {
                                Some(a) if a.name != a.id => {
                                    format!("{} · {}", a.display_code(), truncate(&a.name, 24))
                                }
                                _ if row.asset_id.is_empty() => "—".into(),
                                _ => row.asset_id.clone(),
                            };
                            ui.label(RichText::new(display).size(12.0).color(theme::TEXT_PRIMARY));
                            if row.is_new_asset {
                                ui.label(
                                    RichText::new("NEW")
                                        .size(10.0)
                                        .strong()
                                        .color(theme::ACCENT_CYAN),
                                );
                            }
                        });

                        ui_row.col(|ui| {
                            let txt = row
                                .quantity
                                .map(format_quantity)
                                .unwrap_or_else(|| "—".into());
                            ui.label(RichText::new(txt).size(12.0).color(theme::TEXT_PRIMARY));
                        });

                        ui_row.col(|ui| {
                            let txt = row
                                .unit_price_eur
                                .map(format_eur)
                                .unwrap_or_else(|| "—".into());
                            ui.label(RichText::new(txt).size(12.0).color(theme::TEXT_SECONDARY));
                        });

                        ui_row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(row.fee_eur))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        ui_row.col(|ui| {
                            let txt = row
                                .total_eur()
                                .map(format_eur)
                                .unwrap_or_else(|| "—".into());
                            ui.label(
                                RichText::new(txt)
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        ui_row.col(|ui| match &row.status {
                            CsvRowStatus::Error(msg) => {
                                ui.label(RichText::new(msg).size(11.5).color(theme::NEGATIVE_RED));
                            }
                            CsvRowStatus::Duplicate => {
                                ui.label(
                                    RichText::new("Already in SQLite (unchecked)")
                                        .size(11.5)
                                        .color(theme::WARNING_AMBER),
                                );
                            }
                            CsvRowStatus::Ready => {
                                ui.label(
                                    RichText::new(&row.notes)
                                        .size(11.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            }
                        });
                    });
                }
            });
    });
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
