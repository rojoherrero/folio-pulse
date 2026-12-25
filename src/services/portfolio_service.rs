use crate::domain::asset::{Asset, AssetType, CryptoCandidate, IsinResolution};
use crate::domain::csv_import::placeholder_asset;
use crate::domain::money::is_valid_isin_format;
use crate::domain::portfolio::{PortfolioSummary, PortfolioValuationEngine};
use crate::domain::quote::PricePoint;
use crate::domain::transaction::{NewTransaction, PurchaseInputMode, Transaction, TransactionKind};
use crate::ports::market_data::{
    CryptoSearchProvider, IsinResolver, MarketDataProvider, ProviderError,
};
use crate::ports::repository::{
    AppSettings, AssetRepository, PriceCacheRepository, RepoError, SettingsRepository,
    TransactionRepository,
};
use chrono::{Duration, NaiveDate, Utc};
use std::collections::HashMap;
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
    assets: Arc<dyn AssetRepository>,
    transactions: Arc<dyn TransactionRepository>,
    cache: Arc<dyn PriceCacheRepository>,
    settings: Arc<dyn SettingsRepository>,
    market: Arc<dyn MarketDataProvider>,
    isin_resolver: Arc<dyn IsinResolver>,
    crypto_search: Arc<dyn CryptoSearchProvider>,
    on_settings_updated: Option<SettingsUpdatedCallback>,
}

impl PortfolioService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        assets: Arc<dyn AssetRepository>,
        transactions: Arc<dyn TransactionRepository>,
        cache: Arc<dyn PriceCacheRepository>,
        settings: Arc<dyn SettingsRepository>,
        market: Arc<dyn MarketDataProvider>,
        isin_resolver: Arc<dyn IsinResolver>,
        crypto_search: Arc<dyn CryptoSearchProvider>,
        on_settings_updated: Option<SettingsUpdatedCallback>,
    ) -> Self {
        Self {
            assets,
            transactions,
            cache,
            settings,
            market,
            isin_resolver,
            crypto_search,
            on_settings_updated,
        }
    }

    pub fn load_dashboard(&self) -> Result<DashboardData, ServiceError> {
        let assets = self.assets.list_assets()?;
        let transactions = self.transactions.list_transactions()?;
        let quotes = self.cache.get_all_quotes()?;
        let histories = self.cache.get_all_histories()?;
        let settings = self.settings.load_settings()?;
        let today = Utc::now().date_naive();

        let summary =
            PortfolioValuationEngine::compute(&assets, &transactions, &quotes, &histories, today);

        Ok(DashboardData {
            summary,
            assets,
            transactions,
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

    pub fn search_crypto(&self, query: &str) -> Result<Vec<CryptoCandidate>, ServiceError> {
        Ok(self.crypto_search.search_crypto(query)?)
    }

    pub fn lookup_price_on_date(
        &self,
        asset: &Asset,
        date: NaiveDate,
    ) -> Result<PricePoint, ServiceError> {
        if let Ok(history) = self.cache.get_history(&asset.id)
            && let Some(exact) = history.iter().find(|p| p.date == date)
        {
            return Ok(*exact);
        }
        let point = self.market.fetch_price_on_date(asset, date)?;
        if self.assets.get_asset(&asset.id)?.is_some() {
            let _ = self.cache.upsert_history(&asset.id, &[point]);
        }
        Ok(point)
    }

    pub fn record_transaction(
        &self,
        req: RecordTransactionRequest,
    ) -> Result<DashboardData, ServiceError> {
        if req.asset.id.trim().is_empty() {
            return Err(ServiceError::Validation("Asset identifier is required".into()));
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

        // Seed history cache with the recorded execution price so the chart works immediately.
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

    pub fn save_settings(&self, settings: AppSettings) -> Result<AppSettings, ServiceError> {
        self.settings.save_settings(&settings)?;
        let loaded = self.settings.load_settings()?;
        if let Some(cb) = &self.on_settings_updated {
            cb(&loaded);
        }
        Ok(loaded)
    }

    /// Resolves unknown ISINs (via OpenFIGI/Eulerpool) and crypto symbols (via CoinGecko),
    /// always falling back to a clean placeholder asset when offline or unconfigured.
    pub fn resolve_csv_assets(&self, asset_ids: &[String]) -> HashMap<String, Asset> {
        let mut resolved = HashMap::new();
        for raw_id in asset_ids {
            let id = raw_id.trim().to_ascii_uppercase();
            if id.is_empty() || resolved.contains_key(&id) {
                continue;
            }
            if let Ok(Some(existing)) = self.assets.get_asset(&id) {
                resolved.insert(id, existing);
                continue;
            }

            let asset = if is_valid_isin_format(&id) {
                match self.isin_resolver.resolve_isin(&id) {
                    Ok(info) => Asset {
                        id: info.isin.clone(),
                        name: info.name,
                        isin: Some(info.isin),
                        ticker: info.ticker,
                        exchange: info.exchange,
                        coingecko_id: None,
                        asset_type: info.asset_type,
                        category: info.category,
                        ter_pct: info.ter_pct,
                    },
                    Err(_) => placeholder_asset(&id),
                }
            } else {
                let fallback = placeholder_asset(&id);
                match self.crypto_search.search_crypto(&id) {
                    Ok(candidates) => candidates
                        .into_iter()
                        .find(|c| c.symbol.eq_ignore_ascii_case(&id))
                        .map(|c| Asset {
                            id: id.clone(),
                            name: c.name,
                            isin: None,
                            ticker: c.symbol,
                            exchange: "CoinGecko".into(),
                            coingecko_id: Some(c.coingecko_id),
                            asset_type: AssetType::Crypto,
                            category: "Crypto".into(),
                            ter_pct: None,
                        })
                        .unwrap_or(fallback),
                    Err(_) => fallback,
                }
            };

            resolved.insert(id, asset);
        }
        resolved
    }

    /// Persists a batch of CSV-imported assets and transactions into SQLite.
    pub fn import_csv_transactions(
        &self,
        assets: Vec<Asset>,
        transactions: Vec<NewTransaction>,
    ) -> Result<CsvImportReport, ServiceError> {
        if transactions.is_empty() {
            return Err(ServiceError::Validation(
                "No transactions selected for import.".into(),
            ));
        }

        let mut new_assets_count = 0usize;
        for asset in &assets {
            if self.assets.get_asset(&asset.id)?.is_none() {
                self.assets.upsert_asset(asset)?;
                new_assets_count += 1;
            }
        }

        for tx in &transactions {
            // Ensure asset exists even if caller didn't pass it in `assets`.
            if self.assets.get_asset(&tx.asset_id)?.is_none() {
                self.assets.upsert_asset(&placeholder_asset(&tx.asset_id))?;
                new_assets_count += 1;
            }
            self.transactions.insert_transaction(tx)?;
            let _ = self.cache.upsert_history(
                &tx.asset_id,
                &[PricePoint {
                    date: tx.date,
                    price_eur: tx.unit_price_eur,
                }],
            );
        }

        let imported_count = transactions.len();
        let data = self.load_dashboard()?;
        Ok(CsvImportReport {
            data,
            imported_count,
            new_assets_count,
        })
    }

    pub fn refresh_market_data(&self, force: bool) -> Result<RefreshReport, ServiceError> {
        let settings = self.settings.load_settings()?;
        let assets = self.assets.list_assets()?;
        let transactions = self.transactions.list_transactions()?;
        let cached_quotes = self.cache.get_all_quotes()?;
        let cached_histories = self.cache.get_all_histories()?;

        let mut earliest_tx_date: HashMap<&str, NaiveDate> = HashMap::new();
        for tx in &transactions {
            earliest_tx_date
                .entry(tx.asset_id.as_str())
                .and_modify(|d| {
                    if tx.date < *d {
                        *d = tx.date;
                    }
                })
                .or_insert(tx.date);
        }

        let now = Utc::now();
        let today = now.date_naive();
        let ttl = Duration::minutes(settings.cache_ttl_minutes as i64);

        let mut refreshed_count = 0usize;
        let mut skipped_cached_count = 0usize;
        let mut warnings = Vec::new();

        for asset in &assets {
            let Some(&first_date) = earliest_tx_date.get(asset.id.as_str()) else {
                continue;
            };

            if !force
                && let Some(q) = cached_quotes.get(&asset.id)
                && now.signed_duration_since(q.fetched_at) < ttl
            {
                skipped_cached_count += 1;
                continue;
            }

            let mut asset_ok = false;
            match self.market.fetch_latest_quote(asset) {
                Ok(quote) => {
                    self.cache.upsert_quote(&quote)?;
                    asset_ok = true;
                }
                Err(err) => {
                    warnings.push(format!("{} quote: {err}", asset.display_code()));
                }
            }

            let history_from = cached_histories
                .get(&asset.id)
                .and_then(|pts| pts.last().map(|p| p.date - Duration::days(5)))
                .map(|recent| recent.max(first_date))
                .unwrap_or(first_date);

            match self.market.fetch_price_history(asset, history_from, today) {
                Ok(points) => {
                    self.cache.upsert_history(&asset.id, &points)?;
                    asset_ok = true;
                }
                Err(err) => {
                    warnings.push(format!("{} history: {err}", asset.display_code()));
                }
            }

            if asset_ok {
                refreshed_count += 1;
            }
        }

        let data = self.load_dashboard()?;
        Ok(RefreshReport {
            data,
            refreshed_count,
            skipped_cached_count,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset::AssetType;
    use crate::domain::quote::Quote;
    use crate::infra::sqlite::asset_repo::SqliteAssetRepo;
    use crate::infra::sqlite::db::SqliteDatabase;
    use crate::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
    use crate::infra::sqlite::settings_repo::SqliteSettingsRepo;
    use crate::infra::sqlite::transaction_repo::SqliteTransactionRepo;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeMarket {
        price_eur: f64,
        quote_calls: AtomicUsize,
    }

    impl FakeMarket {
        fn new(price_eur: f64) -> Self {
            Self {
                price_eur,
                quote_calls: AtomicUsize::new(0),
            }
        }
    }

    impl MarketDataProvider for FakeMarket {
        fn fetch_latest_quote(&self, asset: &Asset) -> Result<Quote, ProviderError> {
            self.quote_calls.fetch_add(1, Ordering::SeqCst);
            Ok(Quote {
                asset_id: asset.id.clone(),
                price_eur: self.price_eur,
                prev_close_eur: Some(self.price_eur - 2.0),
                change_24h_pct: None,
                fetched_at: Utc::now(),
            })
        }

        fn fetch_price_history(
            &self,
            _asset: &Asset,
            from: NaiveDate,
            _to: NaiveDate,
        ) -> Result<Vec<PricePoint>, ProviderError> {
            Ok(vec![PricePoint {
                date: from,
                price_eur: self.price_eur,
            }])
        }

        fn fetch_price_on_date(
            &self,
            _asset: &Asset,
            date: NaiveDate,
        ) -> Result<PricePoint, ProviderError> {
            Ok(PricePoint {
                date,
                price_eur: 100.0,
            })
        }
    }

    impl IsinResolver for FakeMarket {
        fn resolve_isin(&self, isin: &str) -> Result<IsinResolution, ProviderError> {
            Ok(IsinResolution {
                isin: isin.into(),
                name: "Test UCITS ETF".into(),
                ticker: "TEST".into(),
                exchange: "XETRA".into(),
                asset_type: AssetType::Etf,
                category: "Global Equity".into(),
                ter_pct: Some(0.2),
            })
        }
    }

    impl CryptoSearchProvider for FakeMarket {
        fn search_crypto(&self, _query: &str) -> Result<Vec<CryptoCandidate>, ProviderError> {
            Ok(vec![])
        }
    }

    #[test]
    fn records_purchase_by_eur_amount_and_respects_cache_ttl() {
        let db = SqliteDatabase::open_in_memory().unwrap();
        let fake = Arc::new(FakeMarket::new(110.0));

        let service = PortfolioService::new(
            Arc::new(SqliteAssetRepo::new(db.clone())),
            Arc::new(SqliteTransactionRepo::new(db.clone())),
            Arc::new(SqlitePriceCacheRepo::new(db.clone())),
            Arc::new(SqliteSettingsRepo::new(db)),
            fake.clone(),
            fake.clone(),
            fake.clone(),
            None,
        );

        let asset = Asset {
            id: "IE00B4L5Y983".into(),
            name: "iShares Core MSCI World UCITS ETF".into(),
            isin: Some("IE00B4L5Y983".into()),
            ticker: "EUNL".into(),
            exchange: "XETRA".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "Global Equity".into(),
            ter_pct: Some(0.2),
        };

        let dashboard = service
            .record_transaction(RecordTransactionRequest {
                asset,
                kind: TransactionKind::Buy,
                date: NaiveDate::from_ymd_opt(2026, 5, 10).unwrap(),
                input_mode: PurchaseInputMode::ByEurAmount,
                amount_or_quantity: 500.0,
                manual_unit_price_eur: None,
                fee_eur: 0.0,
                notes: "Monthly DCA".into(),
            })
            .unwrap();

        // 500 EUR / 100 EUR per share = 5 shares.
        assert_eq!(dashboard.transactions.len(), 1);
        assert!((dashboard.transactions[0].quantity - 5.0).abs() < 1e-6);

        // First refresh fetches live quote (110 EUR -> 550 EUR total).
        let report1 = service.refresh_market_data(false).unwrap();
        assert_eq!(report1.refreshed_count, 1);
        assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 1);
        assert!((report1.data.summary.total_value_eur - 550.0).abs() < 1e-6);

        // Second non-forced refresh skips due to cache TTL.
        let report2 = service.refresh_market_data(false).unwrap();
        assert_eq!(report2.refreshed_count, 0);
        assert_eq!(report2.skipped_cached_count, 1);
        assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 1);

        // Forced refresh hits provider again.
        let report3 = service.refresh_market_data(true).unwrap();
        assert_eq!(report3.refreshed_count, 1);
        assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn resolves_and_imports_csv_transactions_batch() {
        let db = SqliteDatabase::open_in_memory().unwrap();
        let fake = Arc::new(FakeMarket::new(115.0));

        let service = PortfolioService::new(
            Arc::new(SqliteAssetRepo::new(db.clone())),
            Arc::new(SqliteTransactionRepo::new(db.clone())),
            Arc::new(SqlitePriceCacheRepo::new(db.clone())),
            Arc::new(SqliteSettingsRepo::new(db)),
            fake.clone(),
            fake.clone(),
            fake,
            None,
        );

        let resolved = service.resolve_csv_assets(&["IE00B4L5Y983".into(), "BTC".into()]);
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved["IE00B4L5Y983"].name, "Test UCITS ETF");
        assert_eq!(resolved["BTC"].name, "Bitcoin");

        let report = service
            .import_csv_transactions(
                resolved.into_values().collect(),
                vec![
                    NewTransaction {
                        asset_id: "IE00B4L5Y983".into(),
                        kind: TransactionKind::Buy,
                        date: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
                        quantity: 4.0,
                        unit_price_eur: 100.0,
                        fee_eur: 0.0,
                        notes: "CSV row 1".into(),
                    },
                    NewTransaction {
                        asset_id: "BTC".into(),
                        kind: TransactionKind::Buy,
                        date: NaiveDate::from_ymd_opt(2026, 2, 2).unwrap(),
                        quantity: 0.01,
                        unit_price_eur: 80_000.0,
                        fee_eur: 1.0,
                        notes: "CSV row 2".into(),
                    },
                ],
            )
            .unwrap();

        assert_eq!(report.imported_count, 2);
        assert_eq!(report.new_assets_count, 2);
        assert_eq!(report.data.transactions.len(), 2);
        assert_eq!(report.data.assets.len(), 2);
    }
}
