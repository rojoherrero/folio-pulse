mod asset_picker;
mod state;
mod tx_form;
mod validation;

pub use state::{AssetSourceTab, PurchaseModalState};

use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::services::portfolio_service::RecordTransactionRequest;
use chrono::NaiveDate;
use egui::{Context, Window};

pub enum PurchaseModalAction {
    None,
    ResolveIsin(String),
    SearchCrypto(String),
    LookupPrice { asset: Asset, date: NaiveDate },
    Submit {
        request: RecordTransactionRequest,
        add_another: bool,
    },
}

pub fn render_purchase_modal(
    ctx: &Context,
    state: &mut PurchaseModalState,
    existing_assets: &[Asset],
) -> PurchaseModalAction {
    if !state.open {
        return PurchaseModalAction::None;
    }

    let mut action = PurchaseModalAction::None;
    let mut keep_open = state.open;
    let mut close_requested = false;

    Window::new("Add Purchase / Sale")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            let asset_act = asset_picker::render_asset_picker(ui, state, existing_assets);
            if !matches!(asset_act, PurchaseModalAction::None) {
                action = asset_act;
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            let tx_act = tx_form::render_tx_form(ui, state, &mut close_requested);
            if !matches!(tx_act, PurchaseModalAction::None) {
                action = tx_act;
            }
        });

    state.open = keep_open && !close_requested;
    action
}
