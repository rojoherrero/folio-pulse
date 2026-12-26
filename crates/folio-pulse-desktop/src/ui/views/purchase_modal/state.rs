use folio_pulse_core::domain::asset::{Asset, AssetType, CryptoCandidate, IsinResolution};
use folio_pulse_core::domain::money::format_eur;
use folio_pulse_core::domain::quote::PricePoint;
use folio_pulse_core::domain::transaction::{PurchaseInputMode, TransactionKind};
use folio_pulse_core::infra::providers::coingecko::default_crypto_candidates;
use chrono::{NaiveDate, Utc};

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

    pub isin_input: String,
    pub ticker_input: String,
    pub exchange_input: String,
    pub name_input: String,
    pub asset_type: AssetType,
    pub category_input: String,
    pub ter_pct: Option<f64>,

    pub crypto_query: String,
    pub crypto_symbol: String,
    pub crypto_name: String,
    pub coingecko_id: String,
    pub crypto_results: Vec<CryptoCandidate>,

    pub kind: TransactionKind,
    pub date_input: String,
    pub input_mode: PurchaseInputMode,
    pub amount_input: String,
    pub unit_price_input: String,
    pub fee_input: String,
    pub notes_input: String,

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

    pub fn open_for_dca(
        &mut self,
        asset: &Asset,
        scheduled_date: NaiveDate,
        default_amount: Option<f64>,
    ) {
        self.open_for_asset(asset);
        self.date_input = scheduled_date.format("%Y-%m-%d").to_string();
        self.input_mode = PurchaseInputMode::ByEurAmount;
        if let Some(amt) = default_amount {
            self.amount_input = format!("{amt:.2}");
        }
        self.notes_input = "Scheduled DCA".into();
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
}
