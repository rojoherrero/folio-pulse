use super::CsvImportModalState;
use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::transaction::Transaction;
use crate::ui::theme;
use egui::{ComboBox, CornerRadius, Margin, RichText, Ui};

/// Renders column-mapping dropdowns; returns newly discovered unknown asset IDs if mapping changed.
pub(super) fn render_mapping_bar(
    ui: &mut Ui,
    state: &mut CsvImportModalState,
    existing_assets: &[Asset],
    existing_txs: &[Transaction],
) -> Option<Vec<String>> {
    let headers = state.raw_table.as_ref()?.headers.clone();
    let prev_mapping = state.mapping.clone();

    ui.add_space(6.0);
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
                    column_picker(
                        ui,
                        "Date *",
                        "csv_col_date",
                        &mut state.mapping.date_col,
                        &headers,
                    );
                    column_picker(
                        ui,
                        "Asset *",
                        "csv_col_asset",
                        &mut state.mapping.asset_col,
                        &headers,
                    );
                    column_picker(
                        ui,
                        "Kind",
                        "csv_col_kind",
                        &mut state.mapping.kind_col,
                        &headers,
                    );
                    ui.end_row();
                    column_picker(
                        ui,
                        "Quantity *",
                        "csv_col_qty",
                        &mut state.mapping.quantity_col,
                        &headers,
                    );
                    column_picker(
                        ui,
                        "Unit Price € *",
                        "csv_col_price",
                        &mut state.mapping.unit_price_col,
                        &headers,
                    );
                    column_picker(
                        ui,
                        "Fee €",
                        "csv_col_fee",
                        &mut state.mapping.fee_col,
                        &headers,
                    );
                    ui.end_row();
                    column_picker(
                        ui,
                        "Notes",
                        "csv_col_notes",
                        &mut state.mapping.notes_col,
                        &headers,
                    );
                    ui.end_row();
                });
        });

    if state.mapping != prev_mapping {
        let unknown = state.reevaluate(existing_assets, existing_txs);
        if !unknown.is_empty() {
            return Some(unknown);
        }
    }
    None
}

fn column_picker(
    ui: &mut Ui,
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
