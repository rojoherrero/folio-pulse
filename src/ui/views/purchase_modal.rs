use crate::domain::asset::{Asset, AssetType, CryptoCandidate, IsinResolution};
use crate::domain::money::{format_eur, format_quantity, is_valid_isin_format};
use crate::domain::quote::PricePoint;
use crate::domain::transaction::{PurchaseInputMode, TransactionKind};
use crate::infra::providers::coingecko::default_crypto_candidates;
use crate::services::portfolio_service::RecordTransactionRequest;
use crate::ui::theme;
use chrono::{Datelike, Duration, NaiveDate, Utc};
use egui::{Context, CornerRadius, Margin, RichText, Stroke, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetSourceTab {
    EuropeanEtfEtc,
    Crypto,
}

pub struct PurchaseModalState {
    pub open: bool,
    pub source_tab: AssetSourceTab,
    pub selected_existing_id: Option<String>,
    pub edit_existing_metadata: bool,
    pub keep_open_after_save: bool,
    pub saved_in_session: usize,

    // ETF / ETC fields
    pub isin_input: String,
    pub ticker_input: String,
    pub exchange_input: String,
    pub name_input: String,
    pub asset_type: AssetType,
    pub category_input: String,
    pub ter_pct: Option<f64>,

    // Crypto fields
    pub crypto_query: String,
    pub crypto_symbol: String,
    pub crypto_name: String,
    pub coingecko_id: String,
    pub crypto_results: Vec<CryptoCandidate>,

    // Transaction fields
    pub kind: TransactionKind,
    pub date_input: String,
    pub input_mode: PurchaseInputMode,
    pub amount_input: String,
    pub unit_price_input: String,
    pub fee_input: String,
    pub notes_input: String,

    // Async status
    pub looking_up_isin: bool,
    pub searching_crypto: bool,
    pub looking_up_price: bool,
    pub info_message: Option<String>,
    pub error_message: Option<String>,
}

impl Default for PurchaseModalState {
    fn default() -> Self {
        Self {
            open: false,
            source_tab: AssetSourceTab::EuropeanEtfEtc,
            selected_existing_id: None,
            edit_existing_metadata: false,
            keep_open_after_save: false,
            saved_in_session: 0,
            isin_input: String::new(),
            ticker_input: String::new(),
            exchange_input: "XETRA".into(),
            name_input: String::new(),
            asset_type: AssetType::Etf,
            category_input: "Global Equity".into(),
            ter_pct: None,
            crypto_query: String::new(),
            crypto_symbol: "BTC".into(),
            crypto_name: "Bitcoin".into(),
            coingecko_id: "bitcoin".into(),
            crypto_results: default_crypto_candidates(),
            kind: TransactionKind::Buy,
            date_input: Utc::now().date_naive().format("%Y-%m-%d").to_string(),
            input_mode: PurchaseInputMode::ByEurAmount,
            amount_input: String::new(),
            unit_price_input: String::new(),
            fee_input: "0".into(),
            notes_input: String::new(),
            looking_up_isin: false,
            searching_crypto: false,
            looking_up_price: false,
            info_message: None,
            error_message: None,
        }
    }
}

impl PurchaseModalState {
    pub fn open_fresh(&mut self) {
        *self = Self {
            open: true,
            ..Self::default()
        };
    }

    pub fn open_for_asset(&mut self, asset: &Asset) {
        *self = Self {
            open: true,
            ..Self::default()
        };
        self.apply_existing_asset(asset);
    }

    pub fn prepare_for_next_entry(&mut self) {
        self.saved_in_session += 1;
        self.amount_input.clear();
        self.unit_price_input.clear();
        self.notes_input.clear();
        self.error_message = None;
        self.info_message = Some(format!(
            "Saved ({} added in this session). Ready for the next purchase.",
            self.saved_in_session
        ));
        // If this was a newly created asset, lock it into compact selected mode for the next entry.
        if self.selected_existing_id.is_none()
            && let Ok(asset) = self.build_asset()
        {
            self.selected_existing_id = Some(asset.id);
            self.edit_existing_metadata = false;
        }
    }

    pub fn apply_existing_asset(&mut self, asset: &Asset) {
        self.selected_existing_id = Some(asset.id.clone());
        self.edit_existing_metadata = false;
        self.error_message = None;
        self.info_message = None;
        self.unit_price_input.clear();

        if asset.asset_type.is_crypto() {
            self.source_tab = AssetSourceTab::Crypto;
            self.crypto_symbol = asset.ticker.clone();
            self.crypto_name = asset.name.clone();
            self.coingecko_id = asset
                .coingecko_id
                .clone()
                .unwrap_or_else(|| asset.ticker.to_ascii_lowercase());
            self.category_input = asset.category.clone();
        } else {
            self.source_tab = AssetSourceTab::EuropeanEtfEtc;
            self.isin_input = asset.isin.clone().unwrap_or_else(|| asset.id.clone());
            self.ticker_input = asset.ticker.clone();
            self.exchange_input = asset.exchange.clone();
            self.name_input = asset.name.clone();
            self.asset_type = asset.asset_type;
            self.category_input = asset.category.clone();
            self.ter_pct = asset.ter_pct;
        }
    }

    pub fn apply_isin_resolution(&mut self, res: Result<IsinResolution, String>) {
        self.looking_up_isin = false;
        match res {
            Ok(r) => {
                self.isin_input = r.isin;
                self.name_input = r.name;
                self.ticker_input = r.ticker;
                self.exchange_input = r.exchange;
                self.asset_type = r.asset_type;
                self.category_input = r.category;
                self.ter_pct = r.ter_pct;
                self.error_message = None;
                self.info_message =
                    Some("ISIN resolved automatically (fields remain editable).".into());
            }
            Err(err) => {
                self.error_message = Some(format!(
                    "ISIN lookup failed ({err}). You can still fill in the name & ticker manually."
                ));
            }
        }
    }

    pub fn apply_crypto_results(&mut self, res: Result<Vec<CryptoCandidate>, String>) {
        self.searching_crypto = false;
        match res {
            Ok(list) => {
                self.crypto_results = list;
                self.error_message = None;
            }
            Err(err) => {
                self.error_message = Some(format!("CoinGecko search failed: {err}"));
            }
        }
    }

    pub fn apply_historical_price(
        &mut self,
        requested_date: NaiveDate,
        res: Result<PricePoint, String>,
    ) {
        self.looking_up_price = false;
        match res {
            Ok(pt) => {
                self.unit_price_input = format!("{:.4}", pt.price_eur);
                self.error_message = None;
                if pt.date == requested_date {
                    self.info_message = Some(format!(
                        "Historical EUR price on {}: {}",
                        pt.date.format("%Y-%m-%d"),
                        format_eur(pt.price_eur)
                    ));
                } else {
                    self.info_message = Some(format!(
                        "Using nearest trading day {} (requested {}): {}",
                        pt.date.format("%Y-%m-%d"),
                        requested_date.format("%Y-%m-%d"),
                        format_eur(pt.price_eur)
                    ));
                }
            }
            Err(err) => {
                self.error_message = Some(format!(
                    "Could not fetch EUR price ({err}). You can enter the unit price manually."
                ));
            }
        }
    }

    pub fn build_asset(&self) -> Result<Asset, String> {
        match self.source_tab {
            AssetSourceTab::EuropeanEtfEtc => {
                let isin = self.isin_input.trim().to_ascii_uppercase();
                if isin.is_empty() {
                    return Err("Please enter an ISIN (e.g. IE00B4L5Y983).".into());
                }
                let ticker = if self.ticker_input.trim().is_empty() {
                    isin.clone()
                } else {
                    self.ticker_input.trim().to_ascii_uppercase()
                };
                let name = if self.name_input.trim().is_empty() {
                    ticker.clone()
                } else {
                    self.name_input.trim().to_string()
                };
                let exchange = if self.exchange_input.trim().is_empty() {
                    "Europe".into()
                } else {
                    self.exchange_input.trim().to_string()
                };
                let category = if self.category_input.trim().is_empty() {
                    "European ETF".into()
                } else {
                    self.category_input.trim().to_string()
                };
                let asset_type = if self.asset_type == AssetType::Etc {
                    AssetType::Etc
                } else {
                    AssetType::Etf
                };
                Ok(Asset {
                    id: isin.clone(),
                    name,
                    isin: Some(isin),
                    ticker,
                    exchange,
                    coingecko_id: None,
                    asset_type,
                    category,
                    ter_pct: self.ter_pct,
                })
            }
            AssetSourceTab::Crypto => {
                let sym = self.crypto_symbol.trim().to_ascii_uppercase();
                if sym.is_empty() {
                    return Err("Please select or enter a cryptocurrency symbol (e.g. BTC).".into());
                }
                let name = if self.crypto_name.trim().is_empty() {
                    sym.clone()
                } else {
                    self.crypto_name.trim().to_string()
                };
                let cg_id = if self.coingecko_id.trim().is_empty() {
                    sym.to_ascii_lowercase()
                } else {
                    self.coingecko_id.trim().to_ascii_lowercase()
                };
                Ok(Asset {
                    id: sym.clone(),
                    name,
                    isin: None,
                    ticker: sym,
                    exchange: "CoinGecko".into(),
                    coingecko_id: Some(cg_id),
                    asset_type: AssetType::Crypto,
                    category: "Crypto".into(),
                    ter_pct: None,
                })
            }
        }
    }

    pub fn parse_date(&self) -> Result<NaiveDate, String> {
        NaiveDate::parse_from_str(self.date_input.trim(), "%Y-%m-%d")
            .map_err(|_| "Date must use YYYY-MM-DD format (e.g. 2026-03-15).".into())
    }
}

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
            // Quick-select bar for already tracked assets + "+ New Asset" toggle.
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
                    if ui
                        .selectable_label(creating_new, "+ New Asset")
                        .clicked()
                        && !creating_new
                    {
                        state.selected_existing_id = None;
                        state.edit_existing_metadata = false;
                        state.isin_input.clear();
                        state.ticker_input.clear();
                        state.name_input.clear();
                        state.unit_price_input.clear();
                    }
                });
                ui.add_space(4.0);
            }

            let show_compact_existing =
                state.selected_existing_id.is_some() && !state.edit_existing_metadata;

            if show_compact_existing {
                // Compact selected asset card — hides metadata clutter during repeat purchases.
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
                                    AssetSourceTab::Crypto => (
                                        state.crypto_symbol.clone(),
                                        state.crypto_name.clone(),
                                        format!("Crypto · CoinGecko ({})", state.coingecko_id),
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Edit details").clicked() {
                                        state.edit_existing_metadata = true;
                                    }
                                },
                            );
                        });
                    });
            } else {
                // Full asset setup / metadata form (for new assets or when editing details).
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
                                state.source_tab == AssetSourceTab::Crypto,
                                "Cryptocurrency (CoinGecko)",
                            )
                            .clicked()
                        {
                            state.source_tab = AssetSourceTab::Crypto;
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
                                    let can_lookup = is_valid_isin_format(&state.isin_input)
                                        && !state.looking_up_isin;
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
                    }
                    AssetSourceTab::Crypto => {
                        ui.horizontal(|ui| {
                            ui.label("Search:");
                            ui.add(
                                egui::TextEdit::singleline(&mut state.crypto_query)
                                    .desired_width(190.0)
                                    .hint_text("bitcoin, eth, sol…"),
                            );
                            if ui
                                .add_enabled(
                                    !state.searching_crypto,
                                    egui::Button::new(if state.searching_crypto {
                                        "Searching…"
                                    } else {
                                        "Search CoinGecko"
                                    }),
                                )
                                .clicked()
                            {
                                state.searching_crypto = true;
                                action =
                                    PurchaseModalAction::SearchCrypto(state.crypto_query.clone());
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            for cand in &state.crypto_results {
                                let selected = state.coingecko_id == cand.coingecko_id;
                                if ui
                                    .selectable_label(
                                        selected,
                                        format!("{} ({})", cand.symbol, cand.name),
                                    )
                                    .clicked()
                                {
                                    state.crypto_symbol = cand.symbol.clone();
                                    state.crypto_name = cand.name.clone();
                                    state.coingecko_id = cand.coingecko_id.clone();
                                }
                            }
                        });

                        egui::Grid::new("crypto_asset_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Symbol / Name:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.crypto_symbol)
                                            .desired_width(80.0),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.crypto_name)
                                            .desired_width(160.0),
                                    );
                                });
                                ui.end_row();

                                ui.label("CoinGecko ID:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.coingecko_id)
                                        .desired_width(180.0)
                                        .hint_text("bitcoin"),
                                );
                                ui.end_row();
                            });
                    }
                }
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Transaction details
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
                            state.date_input =
                                Utc::now().date_naive().format("%Y-%m-%d").to_string();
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

            // Live calculation preview if both amount and unit price are parsed.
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
                ui.label(
                    RichText::new(preview)
                        .size(12.5)
                        .color(theme::ACCENT_CYAN),
                );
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
                    close_requested = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Save & Close").strong())
                        .clicked()
                    {
                        match build_request(state) {
                            Ok(request) => {
                                state.error_message = None;
                                action = PurchaseModalAction::Submit {
                                    request,
                                    add_another: false,
                                };
                            }
                            Err(e) => {
                                state.error_message = Some(e);
                            }
                        }
                    }

                    if ui
                        .button(RichText::new("Save & Add Another").color(theme::ACCENT_CYAN))
                        .on_hover_text(
                            "Saves this purchase and keeps the same asset selected for your next entry",
                        )
                        .clicked()
                    {
                        match build_request(state) {
                            Ok(request) => {
                                state.error_message = None;
                                action = PurchaseModalAction::Submit {
                                    request,
                                    add_another: true,
                                };
                            }
                            Err(e) => {
                                state.error_message = Some(e);
                            }
                        }
                    }
                });
            });
        });

    state.open = keep_open && !close_requested;
    action
}

fn shift_months(date: NaiveDate, delta_months: i32) -> NaiveDate {
    let total_months = date.year() * 12 + (date.month() as i32 - 1) + delta_months;
    let target_year = total_months.div_euclid(12);
    let target_month = (total_months.rem_euclid(12) + 1) as u32;
    let mut day = date.day();
    while day >= 1 {
        if let Some(d) = NaiveDate::from_ymd_opt(target_year, target_month, day) {
            return d;
        }
        day -= 1;
    }
    date + Duration::days(30 * delta_months as i64)
}

fn parse_decimal(input: &str) -> Result<f64, String> {
    let cleaned = input.trim().replace(',', ".");
    cleaned
        .parse::<f64>()
        .map_err(|_| format!("Invalid number: '{input}'"))
}

fn build_request(state: &PurchaseModalState) -> Result<RecordTransactionRequest, String> {
    let asset = state.build_asset()?;
    let date = state.parse_date()?;
    let amount_or_quantity = parse_decimal(&state.amount_input)
        .map_err(|_| "Enter a valid positive amount or quantity.".to_string())?;
    if amount_or_quantity <= 0.0 {
        return Err("Amount or quantity must be greater than zero.".into());
    }

    let manual_unit_price_eur = if state.unit_price_input.trim().is_empty() {
        None
    } else {
        let p = parse_decimal(&state.unit_price_input)
            .map_err(|_| "Unit price must be a valid number.".to_string())?;
        if p <= 0.0 {
            return Err("Unit price must be greater than zero.".into());
        }
        Some(p)
    };

    let fee_eur = if state.fee_input.trim().is_empty() {
        0.0
    } else {
        parse_decimal(&state.fee_input).map_err(|_| "Fee must be a valid number.".to_string())?
    };

    Ok(RecordTransactionRequest {
        asset,
        kind: state.kind,
        date,
        input_mode: state.input_mode,
        amount_or_quantity,
        manual_unit_price_eur,
        fee_eur,
        notes: state.notes_input.clone(),
    })
}
