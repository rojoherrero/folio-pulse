mod csv_ops;
mod dca_ops;
mod market_refresh;
#[cfg(test)]
mod tests;

use crate::domain::asset::{Asset, IsinResolution};
use crate::domain::dca::{
    BuyChartMarker, DcaPlan, DcaScheduleItem, build_buy_markers, evaluate_dca_schedules,
};
use crate::domain::portfolio::{PortfolioSummary, PortfolioValuationEngine};
use crate::domain::quote::PricePoint;
use crate::domain::transaction::{NewTransaction, PurchaseInputMode, Transaction, TransactionKind};
use crate::ports::market_data::{IsinResolver, MarketDataProvider, ProviderError};
use crate::ports::repository::{
    AppSettings, AssetRepository, DcaPlanRepository, PriceCacheRepository, RepoError,
    SettingsRepository, TransactionRepository,
};
use chrono::{NaiveDate, Utc};
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error(transparent)]
    Repo(#[from] RepoError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error("validation error: {0}")]
    Validation(String),
}

#[derive(Debug, Clone)]
pub struct DashboardData {
    pub summary: PortfolioSummary,
    pub assets: Vec<Asset>,
    pub transactions: Vec<Transaction>,
    pub dca_plans: Vec<DcaPlan>,
    pub dca_schedule: Vec<DcaScheduleItem>,
    pub buy_markers: Vec<BuyChartMarker>,
    pub settings: AppSettings,
}

#[derive(Debug, Clone)]
pub struct RecordTransactionRequest {
    pub asset: Asset,
    pub kind: TransactionKind,
    pub date: NaiveDate,
    pub input_mode: PurchaseInputMode,
    pub amount_or_quantity: f64,
    pub manual_unit_price_eur: Option<f64>,
    pub fee_eur: f64,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct RefreshReport {
    pub data: DashboardData,
    pub refreshed_count: usize,
    pub skipped_cached_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CsvImportReport {
    pub data: DashboardData,
    pub imported_count: usize,
    pub new_assets_count: usize,
}

pub type SettingsUpdatedCallback = Arc<dyn Fn(&AppSettings) + Send + Sync>;

pub struct PortfolioService {
    pub(super) assets: Arc<dyn AssetRepository>,
    pub(super) transactions: Arc<dyn TransactionRepository>,
    pub(super) cache: Arc<dyn PriceCacheRepository>,
    pub(super) dca_plans: Arc<dyn DcaPlanRepository>,
    pub(super) settings: Arc<dyn SettingsRepository>,
    pub(super) market: Arc<dyn MarketDataProvider>,
    pub(super) isin_resolver: Arc<dyn IsinResolver>,
    pub(super) on_settings_updated: Option<SettingsUpdatedCallback>,
}

impl PortfolioService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        assets: Arc<dyn AssetRepository>,
        transactions: Arc<dyn TransactionRepository>,
        cache: Arc<dyn PriceCacheRepository>,
        dca_plans: Arc<dyn DcaPlanRepository>,
        settings: Arc<dyn SettingsRepository>,
        market: Arc<dyn MarketDataProvider>,
        isin_resolver: Arc<dyn IsinResolver>,
        on_settings_updated: Option<SettingsUpdatedCallback>,
    ) -> Self {
        Self {
            assets,
            transactions,
            cache,
            dca_plans,
            settings,
            market,
            isin_resolver,
            on_settings_updated,
        }
    }

    pub fn load_dashboard(&self) -> Result<DashboardData, ServiceError> {
        let assets = self.assets.list_assets()?;
        let transactions = self.transactions.list_transactions()?;
        let quotes = self.cache.get_all_quotes()?;
        let histories = self.cache.get_all_histories()?;
        let dca_plans = self.dca_plans.list_dca_plans()?;
        let settings = self.settings.load_settings()?;
        let today = Utc::now().date_naive();

        let summary =
            PortfolioValuationEngine::compute(&assets, &transactions, &quotes, &histories, today);
        let dca_schedule = evaluate_dca_schedules(&dca_plans, &assets, &transactions, today);
        let buy_markers = build_buy_markers(&transactions, &assets, &summary.history);

        Ok(DashboardData {
            summary,
            assets,
            transactions,
            dca_plans,
            dca_schedule,
            buy_markers,
            settings,
        })
    }

    pub fn resolve_isin(&self, isin: &str) -> Result<IsinResolution, ServiceError> {
        let trimmed = isin.trim().to_ascii_uppercase();
        if trimmed.len() != 12 {
            return Err(ServiceError::Validation(
                "ISIN must be 12 characters (e.g. IE00B4L5Y983)".into(),
            ));
        }
        Ok(self.isin_resolver.resolve_isin(&trimmed)?)
    }

    pub fn record_transaction(
        &self,
        req: RecordTransactionRequest,
    ) -> Result<DashboardData, ServiceError> {
        if req.asset.id.trim().is_empty() {
            return Err(ServiceError::Validation(
                "Asset identifier is required".into(),
            ));
        }
        if req.amount_or_quantity <= 0.0 || !req.amount_or_quantity.is_finite() {
            return Err(ServiceError::Validation(
                "Amount or quantity must be greater than zero".into(),
            ));
        }
        if req.fee_eur < 0.0 || !req.fee_eur.is_finite() {
            return Err(ServiceError::Validation("Fee cannot be negative".into()));
        }

        let unit_price_eur = match req.manual_unit_price_eur {
            Some(p) if p > 0.0 && p.is_finite() => p,
            _ => self.lookup_price_on_date(&req.asset, req.date)?.price_eur,
        };

        let quantity = match req.input_mode {
            PurchaseInputMode::ByEurAmount => req.amount_or_quantity / unit_price_eur,
            PurchaseInputMode::ByQuantity => req.amount_or_quantity,
        };

        self.assets.upsert_asset(&req.asset)?;
        self.transactions.insert_transaction(&NewTransaction {
            asset_id: req.asset.id.clone(),
            kind: req.kind,
            date: req.date,
            quantity,
            unit_price_eur,
            fee_eur: req.fee_eur,
            notes: req.notes.trim().to_string(),
        })?;

        let _ = self.cache.upsert_history(
            &req.asset.id,
            &[PricePoint {
                date: req.date,
                price_eur: unit_price_eur,
            }],
        );

        self.load_dashboard()
    }

    pub fn delete_transaction(&self, id: i64) -> Result<DashboardData, ServiceError> {
        self.transactions.delete_transaction(id)?;
        self.load_dashboard()
    }

    pub fn update_asset(&self, asset: Asset) -> Result<DashboardData, ServiceError> {
        self.assets.upsert_asset(&asset)?;
        self.load_dashboard()
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Option<Asset>, ServiceError> {
        Ok(self.assets.get_asset(asset_id)?)
    }

    pub fn list_transactions(
        &self,
        asset_id_filter: Option<&str>,
    ) -> Result<Vec<Transaction>, ServiceError> {
        let mut txs = self.transactions.list_transactions()?;
        if let Some(asset_id) = asset_id_filter.map(str::trim).filter(|s| !s.is_empty()) {
            txs.retain(|tx| tx.asset_id == asset_id);
        }
        Ok(txs)
    }

    pub fn save_settings(&self, settings: AppSettings) -> Result<AppSettings, ServiceError> {
        self.settings.save_settings(&settings)?;
        self.reload_settings_and_refresh_providers()
    }

    pub fn reload_settings_and_refresh_providers(&self) -> Result<AppSettings, ServiceError> {
        let loaded = self.settings.load_settings()?;
        if let Some(cb) = &self.on_settings_updated {
            cb(&loaded);
        }
        Ok(loaded)
    }
}
