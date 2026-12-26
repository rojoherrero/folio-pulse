use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::money::{format_eur, format_quantity};
use folio_pulse_core::domain::transaction::{Transaction, TransactionKind};
use crate::ui::theme;
use egui::{Color32, CornerRadius, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;

pub enum TransactionsAction {
    None,
    OpenAddPurchase,
    ImportCsv,
    ExportCsv,
    DownloadTemplate,
    DeleteTransaction(i64),
}

pub fn render_transactions(
    ui: &mut Ui,
    assets: &[Asset],
    transactions: &[Transaction],
) -> TransactionsAction {
    let mut action = TransactionsAction::None;
    let asset_map: HashMap<&str, &Asset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Transaction Ledger")
                    .size(16.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(format!("({} entries)", transactions.len()))
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(RichText::new("+ Add Purchase").strong()).clicked() {
                    action = TransactionsAction::OpenAddPurchase;
                }
                if ui.button("Import CSV…").clicked() {
                    action = TransactionsAction::ImportCsv;
                }
                if ui
                    .add_enabled(!transactions.is_empty(), egui::Button::new("Export CSV…"))
                    .clicked()
                {
                    action = TransactionsAction::ExportCsv;
                }
                if ui
                    .button("CSV Template")
                    .on_hover_text("Save a starter Folio Pulse CSV template file")
                    .clicked()
                {
                    action = TransactionsAction::DownloadTemplate;
                }
            });
        });

        ui.add_space(10.0);

        if transactions.is_empty() {
            ui.label(
                RichText::new("No transactions recorded yet.")
                    .color(theme::TEXT_MUTED)
                    .size(13.0),
            );
            return;
        }

        let min_table_width = ui.available_width().max(960.0);
        egui::ScrollArea::horizontal()
            .id_salt("transactions_horizontal_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_min_width(min_table_width);
                let table = TableBuilder::new(ui)
                    .vscroll(false)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(96.0).at_least(86.0)) // Date
                    .column(Column::initial(64.0).at_least(56.0)) // Kind
                    .column(Column::remainder().at_least(180.0)) // Asset
                    .column(Column::initial(92.0).at_least(72.0)) // Qty
                    .column(Column::initial(98.0).at_least(82.0)) // Unit Price
                    .column(Column::initial(76.0).at_least(64.0)) // Fee
                    .column(Column::initial(106.0).at_least(86.0)) // Total EUR
                    .column(Column::initial(140.0).at_least(80.0)) // Notes
                    .column(Column::initial(68.0).at_least(60.0)); // Action

                table
                    .header(26.0, |mut header| {
                for col in [
                    "Date",
                    "Kind",
                    "Asset",
                    "Quantity",
                    "Unit Price",
                    "Fee",
                    "Total EUR",
                    "Notes",
                    "",
                ] {
                    header.col(|ui| {
                        ui.label(
                            RichText::new(col)
                                .size(11.5)
                                .strong()
                                .color(theme::TEXT_MUTED),
                        );
                    });
                }
            })
            .body(|mut body| {
                for tx in transactions {
                    let asset = asset_map.get(tx.asset_id.as_str()).copied();
                    body.row(36.0, |mut row| {
                        row.col(|ui| {
                            ui.label(
                                RichText::new(tx.date.format("%Y-%m-%d").to_string())
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            let (bg, fg) = match tx.kind {
                                TransactionKind::Buy => (
                                    Color32::from_rgba_unmultiplied(34, 197, 94, 40),
                                    theme::POSITIVE_GREEN,
                                ),
                                TransactionKind::Sell => (
                                    Color32::from_rgba_unmultiplied(239, 68, 68, 40),
                                    theme::NEGATIVE_RED,
                                ),
                            };
                            egui::Frame::new()
                                .fill(bg)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(tx.kind.to_string()).size(11.5).strong().color(fg));
                                });
                        });

                        row.col(|ui| {
                            let label = match asset {
                                Some(a) => format!("{} — {}", a.display_code(), a.name),
                                None => tx.asset_id.clone(),
                            };
                            ui.label(
                                RichText::new(label)
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_quantity(tx.quantity))
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(tx.unit_price_eur))
                                    .size(12.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(tx.fee_eur))
                                    .size(12.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(tx.net_cash_flow_eur()))
                                    .size(12.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(&tx.notes)
                                    .size(12.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        });

                        row.col(|ui| {
                            if ui
                                .small_button(RichText::new("Delete").color(theme::NEGATIVE_RED))
                                .clicked()
                            {
                                action = TransactionsAction::DeleteTransaction(tx.id);
                            }
                        });
                    });
                }
            });
            });
    });

    action
}
