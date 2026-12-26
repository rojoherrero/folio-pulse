use super::validation::{parse_decimal, shift_months};
use super::{PurchaseModalAction, PurchaseModalState};
use folio_pulse_core::domain::money::{format_eur, format_quantity};
use folio_pulse_core::domain::transaction::{PurchaseInputMode, TransactionKind};
use crate::ui::theme;
use chrono::Utc;
use egui::{RichText, Ui};

pub(super) fn render_tx_form(
    ui: &mut Ui,
    state: &mut PurchaseModalState,
    close_requested: &mut bool,
) -> PurchaseModalAction {
    let mut action = PurchaseModalAction::None;

    egui::Grid::new("tx_details_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Type:");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.kind, TransactionKind::Buy, "Buy");
                ui.selectable_value(&mut state.kind, TransactionKind::Sell, "Sell");
            });
            ui.end_row();

            ui.label("Date (YYYY-MM-DD):");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.date_input)
                        .desired_width(110.0)
                        .hint_text("2026-03-15"),
                );
                if ui.small_button("Today").clicked() {
                    state.date_input = Utc::now().date_naive().format("%Y-%m-%d").to_string();
                }
                if ui
                    .small_button("-1m")
                    .on_hover_text("Step date back 1 month (great for monthly buys)")
                    .clicked()
                    && let Ok(d) = state.parse_date()
                {
                    state.date_input = shift_months(d, -1).format("%Y-%m-%d").to_string();
                }
                if ui
                    .small_button("+1m")
                    .on_hover_text("Step date forward 1 month")
                    .clicked()
                    && let Ok(d) = state.parse_date()
                {
                    state.date_input = shift_months(d, 1).format("%Y-%m-%d").to_string();
                }
                if ui
                    .add_enabled(
                        !state.looking_up_price,
                        egui::Button::new(if state.looking_up_price {
                            "Fetching…"
                        } else {
                            "Fetch EUR Price"
                        }),
                    )
                    .clicked()
                {
                    match (state.build_asset(), state.parse_date()) {
                        (Ok(asset), Ok(date)) => {
                            state.looking_up_price = true;
                            state.error_message = None;
                            action = PurchaseModalAction::LookupPrice { asset, date };
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            state.error_message = Some(e);
                        }
                    }
                }
            });
            ui.end_row();

            ui.label("Input Mode:");
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut state.input_mode,
                    PurchaseInputMode::ByEurAmount,
                    "EUR Amount (€)",
                );
                ui.selectable_value(
                    &mut state.input_mode,
                    PurchaseInputMode::ByQuantity,
                    "Quantity (Units)",
                );
            });
            ui.end_row();

            let amount_label = match state.input_mode {
                PurchaseInputMode::ByEurAmount => "Invested Amount (€):",
                PurchaseInputMode::ByQuantity => "Quantity (Units):",
            };
            ui.label(amount_label);
            ui.add(
                egui::TextEdit::singleline(&mut state.amount_input)
                    .desired_width(160.0)
                    .hint_text(match state.input_mode {
                        PurchaseInputMode::ByEurAmount => "e.g. 500.00",
                        PurchaseInputMode::ByQuantity => "e.g. 5.0",
                    }),
            );
            ui.end_row();

            ui.label("Unit Price (€):");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.unit_price_input)
                        .desired_width(150.0)
                        .hint_text("Auto-fetched on date"),
                );
                ui.label(
                    RichText::new("(blank = auto-fetch on save)")
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
            });
            ui.end_row();

            ui.label("Fee (€):");
            ui.add(
                egui::TextEdit::singleline(&mut state.fee_input)
                    .desired_width(100.0)
                    .hint_text("0.00"),
            );
            ui.end_row();

            ui.label("Notes:");
            ui.add(
                egui::TextEdit::singleline(&mut state.notes_input)
                    .desired_width(300.0)
                    .hint_text("Optional note (e.g. monthly DCA)"),
            );
            ui.end_row();
        });

    if let (Ok(amt), Ok(price)) = (
        parse_decimal(&state.amount_input),
        parse_decimal(&state.unit_price_input),
    ) && amt > 0.0
        && price > 0.0
    {
        ui.add_space(4.0);
        let preview = match state.input_mode {
            PurchaseInputMode::ByEurAmount => format!(
                "Calculated quantity: {} units @ {}",
                format_quantity(amt / price),
                format_eur(price)
            ),
            PurchaseInputMode::ByQuantity => {
                format!(
                    "Gross total: {} @ {}",
                    format_eur(amt * price),
                    format_eur(price)
                )
            }
        };
        ui.label(RichText::new(preview).size(12.5).color(theme::ACCENT_CYAN));
    }

    if let Some(info) = &state.info_message {
        ui.add_space(4.0);
        ui.label(RichText::new(info).size(12.0).color(theme::POSITIVE_GREEN));
    }
    if let Some(err) = &state.error_message {
        ui.add_space(4.0);
        ui.label(RichText::new(err).size(12.0).color(theme::NEGATIVE_RED));
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.button("Close").clicked() {
            *close_requested = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(RichText::new("Save & Close").strong()).clicked() {
                match state.build_request() {
                    Ok(request) => {
                        state.error_message = None;
                        action = PurchaseModalAction::Submit {
                            request,
                            add_another: false,
                        };
                    }
                    Err(e) => state.error_message = Some(e),
                }
            }

            if ui
                .button(RichText::new("Save & Add Another").color(theme::ACCENT_CYAN))
                .on_hover_text(
                    "Saves this purchase and keeps the same asset selected for your next entry",
                )
                .clicked()
            {
                match state.build_request() {
                    Ok(request) => {
                        state.error_message = None;
                        action = PurchaseModalAction::Submit {
                            request,
                            add_another: true,
                        };
                    }
                    Err(e) => state.error_message = Some(e),
                }
            }
        });
    });

    action
}
