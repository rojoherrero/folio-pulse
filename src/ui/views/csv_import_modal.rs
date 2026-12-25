use crate::domain::asset::Asset;
use crate::domain::csv_import::{
    ColumnMapping, CsvRowStatus, ParsedCsvRow, RawCsvTable, evaluate_csv_rows, parse_raw_csv,
    placeholder_asset,
};
use crate::domain::money::{format_eur, format_quantity};
use crate::domain::transaction::{NewTransaction, Transaction, TransactionKind};
use crate::ui::theme;
use egui::{Color32, ComboBox, Context, CornerRadius, Margin, RichText, Window};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct CsvImportModalState {
    pub open: bool,
    pub filename: String,
    pub raw_table: Option<RawCsvTable>,
    pub mapping: ColumnMapping,
    pub show_mapping: bool,
    pub rows: Vec<ParsedCsvRow>,
    pub resolved_assets: HashMap<String, Asset>,
    pub resolving_assets: bool,
    pub importing: bool,
    pub error_message: Option<String>,
}

impl CsvImportModalState {
    /// Parses a loaded CSV file and returns the list of unknown asset IDs needing resolution.
    pub fn load_csv(
        &mut self,
        filename: String,
        content: &str,
        existing_assets: &[Asset],
        existing_txs: &[Transaction],
    ) -> Result<Vec<String>, String> {
        let table = parse_raw_csv(content)?;
        let mapping = ColumnMapping::auto_detect(&table.headers);
        let show_mapping = !mapping.has_required_columns();
        let rows = evaluate_csv_rows(&table, &mapping, existing_assets, existing_txs);

        let unknown_ids = collect_unknown_ids(&rows, &HashMap::new());

        self.open = true;
        self.filename = filename;
        self.raw_table = Some(table);
        self.mapping = mapping;
        self.show_mapping = show_mapping;
        self.rows = rows;
        self.resolved_assets.clear();
        self.resolving_assets = !unknown_ids.is_empty();
        self.importing = false;
        self.error_message = None;

        Ok(unknown_ids)
    }

    pub fn reevaluate(
        &mut self,
        existing_assets: &[Asset],
        existing_txs: &[Transaction],
    ) -> Vec<String> {
        let Some(table) = &self.raw_table else {
            return Vec::new();
        };
        self.rows = evaluate_csv_rows(table, &self.mapping, existing_assets, existing_txs);
        let unknown_ids = collect_unknown_ids(&self.rows, &self.resolved_assets);
        if !unknown_ids.is_empty() {
            self.resolving_assets = true;
        }
        unknown_ids
    }

    pub fn apply_resolved_assets(&mut self, map: HashMap<String, Asset>) {
        self.resolving_assets = false;
        for (k, v) in map {
            self.resolved_assets.insert(k, v);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.importing = false;
        self.resolving_assets = false;
    }
}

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
                        RichText::new(format!("{} rows · delimiter: {delim_name}", state.rows.len()))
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

            // Optional / custom column mapping controls
            if state.show_mapping {
                ui.add_space(6.0);
                if let Some(headers) = state.raw_table.as_ref().map(|t| t.headers.clone()) {
                    let prev_mapping = state.mapping.clone();
                    egui::Frame::new()
                        .fill(theme::BG_ELEVATED)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Map your CSV columns to Folio Pulse fields (* required)")
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            egui::Grid::new("csv_mapping_grid")
                                .num_columns(6)
                                .spacing([10.0, 6.0])
                                .show(ui, |ui| {
                                    column_picker(ui, "Date *", "csv_col_date", &mut state.mapping.date_col, &headers);
                                    column_picker(ui, "Asset *", "csv_col_asset", &mut state.mapping.asset_col, &headers);
                                    column_picker(ui, "Kind", "csv_col_kind", &mut state.mapping.kind_col, &headers);
                                    ui.end_row();
                                    column_picker(ui, "Quantity *", "csv_col_qty", &mut state.mapping.quantity_col, &headers);
                                    column_picker(ui, "Unit Price € *", "csv_col_price", &mut state.mapping.unit_price_col, &headers);
                                    column_picker(ui, "Fee €", "csv_col_fee", &mut state.mapping.fee_col, &headers);
                                    ui.end_row();
                                    column_picker(ui, "Notes", "csv_col_notes", &mut state.mapping.notes_col, &headers);
                                    ui.end_row();
                                });
                        });

                    if state.mapping != prev_mapping {
                        let unknown = state.reevaluate(existing_assets, existing_txs);
                        if !unknown.is_empty() {
                            action = CsvImportModalAction::ResolveAssets(unknown);
                        }
                    }
                }
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Preview table
            let table_h = (ui.available_height() - 62.0).max(180.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), table_h), |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(28.0).at_least(26.0)) // Checkbox
                    .column(Column::initial(36.0).at_least(32.0)) // #
                    .column(Column::initial(96.0).at_least(80.0)) // Status
                    .column(Column::initial(88.0).at_least(80.0)) // Date
                    .column(Column::initial(54.0).at_least(48.0)) // Kind
                    .column(Column::remainder().at_least(170.0)) // Asset
                    .column(Column::initial(78.0).at_least(64.0)) // Qty
                    .column(Column::initial(90.0).at_least(76.0)) // Price
                    .column(Column::initial(64.0).at_least(54.0)) // Fee
                    .column(Column::initial(92.0).at_least(78.0)) // Total
                    .column(Column::initial(120.0).at_least(80.0)) // Notes / Error
                    .header(24.0, |mut header| {
                        for title in [
                            "", "#", "Status", "Date", "Kind", "Asset", "Qty", "Unit €", "Fee",
                            "Total €", "Notes / Details",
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
                                    ui.label(
                                        RichText::new(display)
                                            .size(12.0)
                                            .color(theme::TEXT_PRIMARY),
                                    );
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
                                        ui.label(
                                            RichText::new(msg)
                                                .size(11.5)
                                                .color(theme::NEGATIVE_RED),
                                        );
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
                        .add_enabled(can_import, egui::Button::new(RichText::new(btn_label).strong()))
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

fn column_picker(
    ui: &mut egui::Ui,
    label: &str,
    id_salt: &str,
    selected: &mut Option<usize>,
    headers: &[String],
) {
    ui.label(RichText::new(label).size(12.0).color(theme::TEXT_SECONDARY));
    let current_text = selected
        .and_then(|i| headers.get(i))
        .cloned()
        .unwrap_or_else(|| "— None —".into());

    ComboBox::from_id_salt(id_salt)
        .selected_text(current_text)
        .width(120.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, "— None —");
            for (idx, h) in headers.iter().enumerate() {
                ui.selectable_value(selected, Some(idx), h);
            }
        });
}

fn collect_unknown_ids(
    rows: &[ParsedCsvRow],
    already_resolved: &HashMap<String, Asset>,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in rows {
        if r.is_new_asset
            && !r.asset_id.is_empty()
            && !already_resolved.contains_key(&r.asset_id)
            && seen.insert(r.asset_id.clone())
        {
            out.push(r.asset_id.clone());
        }
    }
    out
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
