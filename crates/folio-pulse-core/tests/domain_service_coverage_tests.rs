use chrono::NaiveDate;
use folio_pulse_core::bootstrap::build_sqlite_portfolio_service;
use folio_pulse_core::domain::asset::{
    Asset, AssetType, BITCOIN_ASSET_ID, BITCOIN_COINGECKO_ID, is_bitcoin_symbol,
};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::{PricePoint, Quote};
use folio_pulse_core::domain::transaction::{PurchaseInputMode, Transaction, TransactionKind};
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::ports::repository::{AppSettings, PriceCacheRepository};
use folio_pulse_core::services::portfolio_service::RecordTransactionRequest;

#[test]
fn asset_transaction_and_dca_plan_formatting_helpers() {
    let mut asset = Asset {
        id: "IE00B4L5Y983".into(),
        name: "MSCI World".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Equity".into(),
        ter_pct: Some(0.2),
    };
    assert_eq!(asset.display_code(), "EUNL");
    assert_eq!(AssetType::Etf.to_string(), "ETF");
    assert_eq!(AssetType::Etc.to_string(), "ETC");
    assert_eq!(AssetType::Bitcoin.to_string(), "Bitcoin");
    assert_eq!(AssetType::from_db_str("etc"), AssetType::Etc);
    assert_eq!(AssetType::from_db_str("crypto"), AssetType::Bitcoin);
    assert_eq!(AssetType::from_db_str("bitcoin"), AssetType::Bitcoin);
    assert_eq!(AssetType::from_db_str("btc"), AssetType::Bitcoin);
    assert_eq!(AssetType::from_db_str("etf"), AssetType::Etf);
    assert!(AssetType::Bitcoin.is_bitcoin());
    assert!(!AssetType::Etf.is_bitcoin());
    assert!(!AssetType::Etc.is_bitcoin());

    // Serde roundtrip + legacy "Crypto" alias
    assert_eq!(
        serde_json::from_str::<AssetType>("\"Crypto\"").unwrap(),
        AssetType::Bitcoin
    );
    assert_eq!(
        serde_json::from_str::<AssetType>("\"Bitcoin\"").unwrap(),
        AssetType::Bitcoin
    );
    assert_eq!(
        serde_json::to_string(&AssetType::Bitcoin).unwrap(),
        "\"Bitcoin\""
    );

    // Bitcoin canonical constructor & symbol helper
    let btc = Asset::bitcoin();
    assert_eq!(btc.id, BITCOIN_ASSET_ID);
    assert_eq!(btc.name, "Bitcoin");
    assert_eq!(btc.isin, None);
    assert_eq!(btc.ticker, BITCOIN_ASSET_ID);
    assert_eq!(btc.exchange, "CoinGecko");
    assert_eq!(btc.coingecko_id.as_deref(), Some(BITCOIN_COINGECKO_ID));
    assert_eq!(btc.asset_type, AssetType::Bitcoin);
    assert_eq!(btc.category, "Bitcoin");
    assert_eq!(btc.ter_pct, None);

    assert!(is_bitcoin_symbol("BTC"));
    assert!(is_bitcoin_symbol("btc"));
    assert!(is_bitcoin_symbol(" XBT "));
    assert!(is_bitcoin_symbol("Bitcoin"));
    assert!(!is_bitcoin_symbol("ETH"));
    assert!(!is_bitcoin_symbol("SOL"));
    assert!(!is_bitcoin_symbol(""));
    assert!(!is_bitcoin_symbol("IE00B4L5Y983"));

    asset.ticker.clear();
    assert_eq!(asset.display_code(), "IE00B4L5Y983");

    let buy = Transaction {
        id: 1,
        asset_id: "BTC".into(),
        kind: TransactionKind::Buy,
        date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
        quantity: 2.0,
        unit_price_eur: 100.0,
        fee_eur: 2.5,
        notes: String::new(),
    };
    assert!((buy.net_cash_flow_eur() - 202.5).abs() < 1e-6);
    assert_eq!(TransactionKind::Buy.to_string(), "Buy");
    assert_eq!(TransactionKind::Sell.to_string(), "Sell");

    let sell = Transaction {
        kind: TransactionKind::Sell,
        ..buy
    };
    assert!((sell.net_cash_flow_eur() - 197.5).abs() < 1e-6);

    let d = NaiveDate::from_ymd_opt(2026, 3, 21).unwrap();
    let mut plan = DcaPlan::default_for_asset("BTC".into(), d);
    assert_eq!(plan.short_label(), "Monthly · 21st");
    assert_eq!(DcaFrequency::Monthly.to_string(), "Monthly");
    assert_eq!(DcaFrequency::from_db_str("BIWEEKLY"), DcaFrequency::Biweekly);
    assert_eq!(DcaFrequency::from_db_str("WEEKLY"), DcaFrequency::Weekly);

    plan.day_of_month = 2;
    assert_eq!(plan.short_label(), "Monthly · 2nd");
    plan.day_of_month = 3;
    assert_eq!(plan.short_label(), "Monthly · 3rd");
    plan.day_of_month = 11;
    assert_eq!(plan.short_label(), "Monthly · 11th");
    plan.day_of_month = 31;
    assert_eq!(plan.short_label(), "Monthly · End");

    plan.frequency = DcaFrequency::Weekly;
    plan.weekday = 2;
    assert_eq!(plan.short_label(), "Weekly · Wed");
    assert_eq!(plan.chrono_weekday(), chrono::Weekday::Wed);
    let (_, next_eff) = plan.next_occurrence_after(d);
    assert!(next_eff > d);

    plan.frequency = DcaFrequency::Biweekly;
    plan.weekday = 4;
    assert_eq!(plan.short_label(), "Biweekly · Fri");
    plan.roll_to_next_business_day = false;
    assert_eq!(plan.effective_date(d), d);
}

#[test]
fn portfolio_service_crud_settings_and_price_cache_all_queries() {
    let db = SqliteDatabase::open_in_memory().unwrap();
    let service = build_sqlite_portfolio_service(db.clone());
    let cache = SqlitePriceCacheRepo::new(db);

    let asset = Asset::bitcoin();

    let d1 = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
    let dash = service
        .record_transaction(RecordTransactionRequest {
            asset: asset.clone(),
            kind: TransactionKind::Buy,
            date: d1,
            input_mode: PurchaseInputMode::ByQuantity,
            amount_or_quantity: 0.5,
            manual_unit_price_eur: Some(80_000.0),
            fee_eur: 10.0,
            notes: "Manual qty buy".into(),
        })
        .unwrap();
    assert_eq!(dash.transactions.len(), 1);

    // Update asset metadata & verify
    let mut renamed = asset.clone();
    renamed.name = "Bitcoin Spot".into();
    let dash = service.update_asset(renamed).unwrap();
    assert_eq!(dash.assets[0].name, "Bitcoin Spot");

    // Save & delete DCA plan
    let plan = DcaPlan::default_for_asset("BTC".into(), d1);
    let dash = service.save_dca_plan(plan).unwrap();
    assert_eq!(dash.dca_plans.len(), 1);
    let dash = service.delete_dca_plan("BTC").unwrap();
    assert!(dash.dca_plans.is_empty());

    // Delete transaction
    let tx_id = dash.transactions[0].id;
    let dash = service.delete_transaction(tx_id).unwrap();
    assert!(dash.transactions.is_empty());

    // Settings callback path
    let saved = service
        .save_settings(AppSettings {
            eulerpool_api_key: "ep_local".into(),
            coingecko_api_key: "cg_local".into(),
            cache_ttl_minutes: 90,
            ..AppSettings::default()
        })
        .unwrap();
    assert_eq!(saved.cache_ttl_minutes, 90);

    // Price cache bulk queries & empty upsert no-op
    cache.upsert_history("BTC", &[]).unwrap();
    cache
        .upsert_history(
            "BTC",
            &[PricePoint {
                date: d1,
                price_eur: 80_000.0,
            }],
        )
        .unwrap();
    cache
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 85_000.0,
            prev_close_eur: Some(84_000.0),
            change_24h_pct: Some(1.19),
            fetched_at: chrono::Utc::now(),
        })
        .unwrap();
    assert_eq!(cache.get_all_quotes().unwrap().len(), 1);
    assert_eq!(cache.get_all_histories().unwrap().len(), 1);

    // Validation error paths
    assert!(
        service
            .record_transaction(RecordTransactionRequest {
                asset,
                kind: TransactionKind::Buy,
                date: d1,
                input_mode: PurchaseInputMode::ByEurAmount,
                amount_or_quantity: -10.0,
                manual_unit_price_eur: Some(80_000.0),
                fee_eur: 0.0,
                notes: String::new(),
            })
            .is_err()
    );
}
