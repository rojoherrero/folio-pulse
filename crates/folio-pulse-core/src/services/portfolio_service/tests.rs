use super::*;
use crate::domain::asset::{Asset, AssetType, IsinResolution};
use crate::domain::dca::{DcaFrequency, DcaPlan};
use crate::domain::quote::{PricePoint, Quote};
use crate::infra::sqlite::asset_repo::SqliteAssetRepo;
use crate::infra::sqlite::db::SqliteDatabase;
use crate::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use crate::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use crate::infra::sqlite::settings_repo::SqliteSettingsRepo;
use crate::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use chrono::{Datelike, NaiveDate, Utc};
use std::sync::atomic::{AtomicUsize, Ordering};

struct FakeMarket {
    price_eur: f64,
    quote_calls: AtomicUsize,
    isin_calls: AtomicUsize,
}

impl FakeMarket {
    fn new(price_eur: f64) -> Self {
        Self {
            price_eur,
            quote_calls: AtomicUsize::new(0),
            isin_calls: AtomicUsize::new(0),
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
        self.isin_calls.fetch_add(1, Ordering::SeqCst);
        if isin == "DE0000000000" {
            return Err(ProviderError::NotFound(isin.into()));
        }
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

fn make_service(price: f64) -> (PortfolioService, Arc<SqliteAssetRepo>, Arc<FakeMarket>) {
    let db = SqliteDatabase::open_in_memory().unwrap();
    let fake = Arc::new(FakeMarket::new(price));
    let asset_repo = Arc::new(SqliteAssetRepo::new(db.clone()));
    let service = PortfolioService::new(
        asset_repo.clone(),
        Arc::new(SqliteTransactionRepo::new(db.clone())),
        Arc::new(SqlitePriceCacheRepo::new(db.clone())),
        Arc::new(SqliteDcaPlanRepo::new(db.clone())),
        Arc::new(SqliteSettingsRepo::new(db)),
        fake.clone(),
        fake.clone(),
        None,
    );
    (service, asset_repo, fake)
}

#[test]
fn records_purchase_by_eur_amount_and_respects_cache_ttl() {
    let (service, _, fake) = make_service(110.0);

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

    assert_eq!(dashboard.transactions.len(), 1);
    assert!((dashboard.transactions[0].quantity - 5.0).abs() < 1e-6);

    let report1 = service.refresh_market_data(false).unwrap();
    assert_eq!(report1.refreshed_count, 1);
    assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 1);
    assert!((report1.data.summary.total_value_eur - 550.0).abs() < 1e-6);

    let report2 = service.refresh_market_data(false).unwrap();
    assert_eq!(report2.refreshed_count, 0);
    assert_eq!(report2.skipped_cached_count, 1);
    assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 1);

    let report3 = service.refresh_market_data(true).unwrap();
    assert_eq!(report3.refreshed_count, 1);
    assert_eq!(fake.quote_calls.load(Ordering::SeqCst), 2);
}

#[test]
fn resolves_and_imports_csv_transactions_batch() {
    let (service, asset_repo, fake) = make_service(115.0);

    // BTC/XBT resolve offline without ISIN calls; altcoins are ignored; failed ISIN falls back to placeholder.
    let resolved = service.resolve_csv_assets(&[
        "  ".into(),
        "IE00B4L5Y983".into(),
        "DE0000000000".into(),
        "XBT".into(),
        "BTC".into(),
        "ETH".into(),
        "SOL".into(),
    ]);
    assert_eq!(resolved.len(), 3);
    assert_eq!(resolved["IE00B4L5Y983"].name, "Test UCITS ETF");
    assert_eq!(resolved["DE0000000000"].id, "DE0000000000");
    assert_eq!(resolved["DE0000000000"].asset_type, AssetType::Etf);
    assert_eq!(resolved["BTC"], Asset::bitcoin());
    assert!(!resolved.contains_key("XBT"));
    assert!(!resolved.contains_key("ETH"));
    assert!(!resolved.contains_key("SOL"));
    assert_eq!(fake.isin_calls.load(Ordering::SeqCst), 2);

    let report = service
        .import_csv_transactions(
            vec![resolved["IE00B4L5Y983"].clone(), resolved["BTC"].clone()],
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

    // Existing DB asset is returned without hitting ISIN resolver
    let mut custom_btc = Asset::bitcoin();
    custom_btc.name = "Cold Storage BTC".into();
    asset_repo.upsert_asset(&custom_btc).unwrap();
    let again = service.resolve_csv_assets(&["xbt".into(), "IE00B4L5Y983".into()]);
    assert_eq!(again["BTC"].name, "Cold Storage BTC");
    assert_eq!(again["IE00B4L5Y983"].name, "Test UCITS ETF");
    assert_eq!(fake.isin_calls.load(Ordering::SeqCst), 2);

    // Importing a transaction whose asset wasn't pre-supplied auto-creates placeholder asset
    let fallback_report = service
        .import_csv_transactions(
            vec![],
            vec![NewTransaction {
                asset_id: "LU0290358497".into(),
                kind: TransactionKind::Buy,
                date: NaiveDate::from_ymd_opt(2026, 2, 3).unwrap(),
                quantity: 1.0,
                unit_price_eur: 140.0,
                fee_eur: 0.0,
                notes: "Auto placeholder".into(),
            }],
        )
        .unwrap();
    assert_eq!(fallback_report.imported_count, 1);
    assert_eq!(fallback_report.new_assets_count, 1);
}

#[test]
fn saves_dca_plan_and_logs_one_click_dca_occurrence() {
    let (service, asset_repo, _) = make_service(110.0);

    asset_repo
        .upsert_asset(&Asset {
            id: "IE00B4L5Y983".into(),
            name: "Test World ETF".into(),
            isin: Some("IE00B4L5Y983".into()),
            ticker: "EUNL".into(),
            exchange: "XETRA".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "Global Equity".into(),
            ter_pct: Some(0.20),
        })
        .unwrap();

    let today = Utc::now().date_naive();
    let plan = DcaPlan {
        asset_id: "IE00B4L5Y983".into(),
        enabled: true,
        frequency: DcaFrequency::Monthly,
        day_of_month: today.day().min(28) as u8,
        weekday: 0,
        anchor_date: today,
        amount_eur: Some(300.0),
        roll_to_next_business_day: true,
    };
    let dash1 = service.save_dca_plan(plan).unwrap();
    assert_eq!(dash1.dca_plans.len(), 1);
    assert_eq!(dash1.dca_schedule.len(), 1);

    let dash2 = service
        .log_dca_occurrence("IE00B4L5Y983", today, 300.0)
        .unwrap();
    assert_eq!(dash2.transactions.len(), 1);
    assert!((dash2.transactions[0].quantity - 3.0).abs() < 1e-6);
    assert_eq!(dash2.buy_markers.len(), 1);
}

#[test]
fn get_asset_list_transactions_and_reload_settings_helpers_work() {
    let (service, asset_repo, _) = make_service(100.0);
    let etf = Asset {
        id: "IE00B4L5Y983".into(),
        name: "Test World ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    };
    let btc = Asset::bitcoin();
    asset_repo.upsert_asset(&etf).unwrap();
    asset_repo.upsert_asset(&btc).unwrap();

    assert_eq!(service.get_asset("IE00B4L5Y983").unwrap(), Some(etf.clone()));
    assert_eq!(service.get_asset("MISSING").unwrap(), None);

    let today = Utc::now().date_naive();
    service
        .record_transaction(RecordTransactionRequest {
            asset: etf,
            kind: TransactionKind::Buy,
            date: today,
            input_mode: PurchaseInputMode::ByQuantity,
            amount_or_quantity: 2.0,
            manual_unit_price_eur: Some(100.0),
            fee_eur: 0.0,
            notes: String::new(),
        })
        .unwrap();
    service
        .record_transaction(RecordTransactionRequest {
            asset: btc,
            kind: TransactionKind::Buy,
            date: today,
            input_mode: PurchaseInputMode::ByQuantity,
            amount_or_quantity: 0.01,
            manual_unit_price_eur: Some(80_000.0),
            fee_eur: 0.0,
            notes: String::new(),
        })
        .unwrap();

    assert_eq!(service.list_transactions(None).unwrap().len(), 2);
    assert_eq!(service.list_transactions(Some("  ")).unwrap().len(), 2);
    let btc_only = service.list_transactions(Some("BTC")).unwrap();
    assert_eq!(btc_only.len(), 1);
    assert_eq!(btc_only[0].asset_id, "BTC");

    let reloaded = service.reload_settings_and_refresh_providers().unwrap();
    assert_eq!(reloaded.cache_ttl_minutes, AppSettings::default().cache_ttl_minutes);
}
