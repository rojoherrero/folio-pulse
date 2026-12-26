mod mapping_bar;
mod preview_table;
mod state;

pub use state::CsvImportModalState;

use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::csv_import::{CsvRowStatus, placeholder_asset};
use folio_pulse_core::domain::transaction::{NewTransaction, Transaction};
use crate::ui::theme;
use egui::{Context, RichText, Window};
use std::collections::{HashMap, HashSet};

pub enum CsvImportModalAction {
    None,
    ResolveAssets(Vec<String>),
    Import {
        assets: Vec<Asset>,
        transactions: Vec<NewTransaction>,
    },
}

pub fn render_csv_import_modal(
    ctx: &Context,
    state: &mut CsvImportModalState,
    existing_assets: &[Asset],
    existing_txs: &[Transaction],
) -> CsvImportModalAction {
    if !state.open {
        return CsvImportModalAction::None;
    }

    let mut action = CsvImportModalAction::None;
    let mut keep_open = state.open;
    let mut close_requested = false;

    let existing_map: HashMap<&str, &Asset> = existing_assets
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();

    Window::new(format!("Import CSV — {}", state.filename))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_width(920.0)
        .default_height(560.0)
        .show(ctx, |ui| {
            let ready_count = state
                .rows
                .iter()
                .filter(|r| matches!(r.status, CsvRowStatus::Ready))
                .count();
            let dup_count = state
                .rows
                .iter()
                .filter(|r| matches!(r.status, CsvRowStatus::Duplicate))
                .count();
            let err_count = state.rows.iter().filter(|r| r.status.is_error()).count();
            let selected_count = state.rows.iter().filter(|r| r.selected).count();

            // Summary strip
            ui.horizontal_wrapped(|ui| {
                if let Some(table) = &state.raw_table {
                    let delim_name = if table.delimiter == b';' {
                        "semicolon (;)"
                    } else {
                        "comma (,)"
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} rows · delimiter: {delim_name}",
                            state.rows.len()
                        ))
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                    );
                }
                ui.separator();
                ui.label(
                    RichText::new(format!("{ready_count} ready"))
                        .size(12.5)
                        .strong()
                        .color(theme::POSITIVE_GREEN),
                );
                if dup_count > 0 {
                    ui.label(
                        RichText::new(format!("{dup_count} duplicate(s)"))
                            .size(12.5)
                            .color(theme::WARNING_AMBER),
                    );
                }
                if err_count > 0 {
                    ui.label(
                        RichText::new(format!("{err_count} error(s)"))
                            .size(12.5)
                            .color(theme::NEGATIVE_RED),
                    );
                }
                if state.resolving_assets {
                    ui.label(
                        RichText::new("Resolving new ISINs / crypto…")
                            .size(12.0)
                            .color(theme::ACCENT_CYAN),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if state.show_mapping {
                        "Hide Column Mapping"
                    } else {
                        "Column Mapping"
                    };
                    if ui.small_button(label).clicked() {
                        state.show_mapping = !state.show_mapping;
                    }
                });
            });

            if state.show_mapping
                && let Some(unknown) =
                    mapping_bar::render_mapping_bar(ui, state, existing_assets, existing_txs)
            {
                action = CsvImportModalAction::ResolveAssets(unknown);
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            preview_table::render_preview_table(ui, state, &existing_map);

            if let Some(err) = &state.error_message {
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(12.0).color(theme::NEGATIVE_RED));
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.small_button("Select Ready").clicked() {
                    for r in &mut state.rows {
                        r.selected = matches!(r.status, CsvRowStatus::Ready);
                    }
                }
                if ui.small_button("Select All Valid").clicked() {
                    for r in &mut state.rows {
                        r.selected = !r.status.is_error();
                    }
                }
                if ui.small_button("Clear").clicked() {
                    for r in &mut state.rows {
                        r.selected = false;
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_import = selected_count > 0 && !state.importing;
                    let btn_label = if state.importing {
                        "Importing…".to_string()
                    } else {
                        format!("Import {selected_count} Transaction(s)")
                    };
                    if ui
                        .add_enabled(
                            can_import,
                            egui::Button::new(RichText::new(btn_label).strong()),
                        )
                        .clicked()
                    {
                        let mut txs = Vec::new();
                        let mut asset_ids_needed = HashSet::new();
                        for r in &state.rows {
                            if r.selected
                                && let Some(tx) = r.to_new_transaction()
                            {
                                asset_ids_needed.insert(tx.asset_id.clone());
                                txs.push(tx);
                            }
                        }

                        let assets: Vec<Asset> = asset_ids_needed
                            .into_iter()
                            .filter(|id| !existing_map.contains_key(id.as_str()))
                            .map(|id| {
                                state
                                    .resolved_assets
                                    .get(&id)
                                    .cloned()
                                    .unwrap_or_else(|| placeholder_asset(&id))
                            })
                            .collect();

                        state.importing = true;
                        action = CsvImportModalAction::Import {
                            assets,
                            transactions: txs,
                        };
                    }

                    if ui.button("Cancel").clicked() {
                        close_requested = true;
                    }
                });
            });
        });

    state.open = keep_open && !close_requested;
    action
}
