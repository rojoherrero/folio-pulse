use super::{AssetSourceTab, PurchaseModalAction, PurchaseModalState};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::money::is_valid_isin_format;
use crate::ui::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Ui};

pub(super) fn render_asset_picker(
    ui: &mut Ui,
    state: &mut PurchaseModalState,
    existing_assets: &[Asset],
) -> PurchaseModalAction {
    let mut action = PurchaseModalAction::None;

    if !existing_assets.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Asset:")
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            for a in existing_assets {
                let selected = state.selected_existing_id.as_deref() == Some(a.id.as_str());
                if ui
                    .selectable_label(selected, format!("{} ({})", a.display_code(), a.asset_type))
                    .clicked()
                {
                    state.apply_existing_asset(a);
                }
            }
            let creating_new = state.selected_existing_id.is_none();
            if ui.selectable_label(creating_new, "+ New Asset").clicked() && !creating_new {
                state.selected_existing_id = None;
                state.edit_existing_metadata = false;
                state.isin_input.clear();
                state.ticker_input.clear();
                state.name_input.clear();
                state.bitcoin_name = "Bitcoin".into();
                state.bitcoin_category = "Bitcoin".into();
                state.unit_price_input.clear();
            }
        });
        ui.add_space(4.0);
    }

    if state.selected_existing_id.is_some() && !state.edit_existing_metadata {
        render_compact_selected_card(ui, state);
        return action;
    }

    if state.selected_existing_id.is_none() {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    state.source_tab == AssetSourceTab::EuropeanEtfEtc,
                    "European ETF / ETC (ISIN)",
                )
                .clicked()
            {
                state.source_tab = AssetSourceTab::EuropeanEtfEtc;
            }
            if ui
                .selectable_label(
                    state.source_tab == AssetSourceTab::Bitcoin,
                    "Bitcoin (BTC)",
                )
                .clicked()
            {
                state.source_tab = AssetSourceTab::Bitcoin;
            }
        });
        ui.add_space(6.0);
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Editing asset metadata")
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Done editing").clicked() {
                    state.edit_existing_metadata = false;
                }
            });
        });
    }

    match state.source_tab {
        AssetSourceTab::EuropeanEtfEtc => {
            action = render_etf_fields(ui, state);
        }
        AssetSourceTab::Bitcoin => {
            render_bitcoin_fields(ui, state);
        }
    }

    action
}

fn render_compact_selected_card(ui: &mut Ui, state: &mut PurchaseModalState) {
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let (code, name, sub) = match state.source_tab {
                        AssetSourceTab::EuropeanEtfEtc => (
                            if state.ticker_input.is_empty() {
                                state.isin_input.clone()
                            } else {
                                state.ticker_input.clone()
                            },
                            state.name_input.clone(),
                            format!(
                                "{} · {} · {}",
                                state.isin_input, state.exchange_input, state.category_input
                            ),
                        ),
                        AssetSourceTab::Bitcoin => (
                            "BTC".to_string(),
                            if state.bitcoin_name.trim().is_empty() {
                                "Bitcoin".to_string()
                            } else {
                                state.bitcoin_name.clone()
                            },
                            "Bitcoin · CoinGecko (EUR)".to_string(),
                        ),
                    };
                    ui.label(
                        RichText::new(format!("{code} — {name}"))
                            .strong()
                            .size(13.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(RichText::new(sub).size(11.5).color(theme::TEXT_MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Edit details").clicked() {
                        state.edit_existing_metadata = true;
                    }
                });
            });
        });
}

fn render_etf_fields(ui: &mut Ui, state: &mut PurchaseModalState) -> PurchaseModalAction {
    let mut action = PurchaseModalAction::None;
    egui::Grid::new("etf_asset_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("ISIN:");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.isin_input)
                        .desired_width(180.0)
                        .hint_text("e.g. IE00B4L5Y983"),
                );
                let can_lookup =
                    is_valid_isin_format(&state.isin_input) && !state.looking_up_isin;
                if ui
                    .add_enabled(
                        can_lookup,
                        egui::Button::new(if state.looking_up_isin {
                            "Looking up…"
                        } else {
                            "Lookup ISIN"
                        }),
                    )
                    .clicked()
                {
                    state.looking_up_isin = true;
                    state.error_message = None;
                    action = PurchaseModalAction::ResolveIsin(
                        state.isin_input.trim().to_ascii_uppercase(),
                    );
                }
            });
            ui.end_row();

            ui.label("Name:");
            ui.add(
                egui::TextEdit::singleline(&mut state.name_input)
                    .desired_width(340.0)
                    .hint_text("Auto-filled by ISIN lookup or enter manually"),
            );
            ui.end_row();

            ui.label("Ticker / Exchange:");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.ticker_input)
                        .desired_width(110.0)
                        .hint_text("Ticker"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.exchange_input)
                        .desired_width(140.0)
                        .hint_text("XETRA / Euronext"),
                );
                ui.selectable_value(&mut state.asset_type, AssetType::Etf, "ETF");
                ui.selectable_value(&mut state.asset_type, AssetType::Etc, "ETC");
            });
            ui.end_row();

            ui.label("Category:");
            ui.add(
                egui::TextEdit::singleline(&mut state.category_input)
                    .desired_width(220.0)
                    .hint_text("Global Equity / Money Market / Gold"),
            );
            ui.end_row();
        });
    action
}

fn render_bitcoin_fields(ui: &mut Ui, state: &mut PurchaseModalState) {
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("BTC")
                        .strong()
                        .size(13.5)
                        .color(egui::Color32::from_rgb(247, 147, 26)),
                );
                ui.label(
                    RichText::new("· Bitcoin · CoinGecko (EUR)")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        });

    ui.add_space(6.0);
    egui::Grid::new("bitcoin_asset_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Display Name:");
            ui.add(
                egui::TextEdit::singleline(&mut state.bitcoin_name)
                    .desired_width(220.0)
                    .hint_text("Bitcoin"),
            );
            ui.end_row();

            ui.label("Category:");
            ui.add(
                egui::TextEdit::singleline(&mut state.bitcoin_category)
                    .desired_width(220.0)
                    .hint_text("Bitcoin"),
            );
            ui.end_row();
        });
}
