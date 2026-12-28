use chrono::{NaiveDate, Utc};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::{PricePoint, Quote};
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::ports::repository::PriceCacheRepository;
use folio_pulse_uniffi::FolioPulseCore;
use folio_pulse_uniffi::dto::{
    FfiAllocationMode, FfiAppSettings, FfiPurchaseInputMode, FfiRecordPurchaseInput, FfiTimeframe,
};
use folio_pulse_uniffi::error::FolioPulseError;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_test_dir(prefix: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "folio-pulse-uniffi-{prefix}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn sample_etf() -> Asset {
    Asset {
        id: "IE00B4L5Y983".into(),
        name: "iShares Core MSCI World UCITS ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "IWDA".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    }
}

#[test]
fn open_creates_directories_and_rejects_empty_db_path() {
    assert!(matches!(
        FolioPulseCore::open(String::new(), String::new()),
        Err(FolioPulseError::Validation { .. })
    ));

    let root = temp_test_dir("open");
    let db_path = root.join("nested/db/folio_pulse.db");
    let key_dir = root.join("nested/keys");

    let core = FolioPulseCore::open(
        db_path.to_string_lossy().into_owned(),
        key_dir.to_string_lossy().into_owned(),
    )
    .expect("open FolioPulseCore");

    assert!(db_path.exists());
    assert!(key_dir.exists());

    let status = core.get_sync_status().expect("sync status");
    assert!(!status.local_device_id.is_empty());
    assert_eq!(status.local_cert_sha256.len(), 64);
    assert!(status.peers.is_empty());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn facade_portfolio_queries_quick_purchase_dca_and_settings_flow() {
    let root = temp_test_dir("portfolio");
    let db_path = root.join("folio_pulse.db");
    let key_dir = root.join("keys");

    let core = FolioPulseCore::open(
        db_path.to_string_lossy().into_owned(),
        key_dir.to_string_lossy().into_owned(),
    )
    .expect("open core");

    let etf = sample_etf();
    let btc = Asset::bitcoin();
    let portfolio = core.portfolio_service_for_tests();
    portfolio.update_asset(etf.clone()).expect("seed etf");
    portfolio.update_asset(btc.clone()).expect("seed btc");

    let today = Utc::now().date_naive();
    let buy_date = today - chrono::Duration::days(10);
    let dca_date = today;

    // Seed local price cache so price lookups & non-forced refresh need zero network access.
    let cache_repo = SqlitePriceCacheRepo::new(core.sync_store_for_tests().db().clone());
    cache_repo
        .upsert_history(
            &etf.id,
            &[
                PricePoint {
                    date: buy_date,
                    price_eur: 100.0,
                },
                PricePoint {
                    date: dca_date,
                    price_eur: 125.0,
                },
            ],
        )
        .expect("seed history");
    cache_repo
        .upsert_quote(&Quote {
            asset_id: etf.id.clone(),
            price_eur: 125.0,
            prev_close_eur: Some(120.0),
            change_24h_pct: Some(4.16),
            fetched_at: Utc::now(),
        })
        .expect("seed quote");

    // Seed a DCA plan due today.
    portfolio
        .save_dca_plan(DcaPlan {
            asset_id: etf.id.clone(),
            enabled: true,
            frequency: DcaFrequency::Weekly,
            day_of_month: 1,
            weekday: chrono::Datelike::weekday(&today).num_days_from_monday() as u8,
            anchor_date: today,
            amount_eur: Some(250.0),
            roll_to_next_business_day: false,
        })
        .expect("seed dca");

    // Lookup cached historical EUR price via FFI.
    let looked_up = core
        .lookup_price_on_date(etf.id.clone(), buy_date.format("%Y-%m-%d").to_string())
        .expect("lookup cached price");
    assert!((looked_up.price_eur - 100.0).abs() < 1e-9);

    // Unknown asset lookup returns NotFound.
    assert!(matches!(
        core.lookup_price_on_date("UNKNOWN".into(), "2026-12-28".into()),
        Err(FolioPulseError::NotFound { .. })
    ));

    // Quick Purchase by EUR amount using cached historical price.
    let snap1 = core
        .record_purchase(
            FfiRecordPurchaseInput {
                asset_id: etf.id.clone(),
                date_iso: buy_date.format("%Y-%m-%d").to_string(),
                input_mode: FfiPurchaseInputMode::ByEurAmount,
                amount_or_quantity: 500.0,
                manual_unit_price_eur: None,
                fee_eur: 1.0,
                notes: "Initial mobile buy".into(),
            },
            FfiTimeframe::All,
            FfiAllocationMode::Asset,
        )
        .expect("record purchase by EUR");
    assert_eq!(snap1.holdings.len(), 1);
    assert!((snap1.holdings[0].quantity - 5.0).abs() < 1e-9);
    assert!((snap1.total_value_eur - 625.0).abs() < 1e-6);

    // Quick Purchase by quantity with manual offline price for Bitcoin.
    let _snap2 = core
        .record_purchase(
            FfiRecordPurchaseInput {
                asset_id: btc.id.clone(),
                date_iso: buy_date.format("%Y-%m-%d").to_string(),
                input_mode: FfiPurchaseInputMode::ByQuantity,
                amount_or_quantity: 0.01,
                manual_unit_price_eur: Some(80_000.0),
                fee_eur: 0.0,
                notes: "Offline BTC buy".into(),
            },
            FfiTimeframe::All,
            FfiAllocationMode::AssetType,
        )
        .expect("record purchase by quantity");

    // Filtered & unfiltered transaction listing.
    let all_txs = core.list_transactions(None).expect("list all txs");
    assert_eq!(all_txs.len(), 2);
    let btc_txs = core
        .list_transactions(Some("BTC".into()))
        .expect("list BTC txs");
    assert_eq!(btc_txs.len(), 1);
    assert_eq!(btc_txs[0].asset_display_code, "BTC");

    // 1-click DCA occurrence execution.
    let snap_after_dca = core
        .log_dca_occurrence(
            etf.id.clone(),
            dca_date.format("%Y-%m-%d").to_string(),
            250.0,
            FfiTimeframe::M1,
            FfiAllocationMode::Category,
        )
        .expect("log DCA occurrence");
    let etf_holding = snap_after_dca
        .holdings
        .iter()
        .find(|h| h.asset.id == etf.id)
        .expect("etf holding present");
    assert!((etf_holding.quantity - 7.0).abs() < 1e-9);
    assert!(!snap_after_dca.dca_schedule[0].is_due_or_overdue);

    // Save settings and verify persistence.
    let saved_settings = core
        .save_settings(FfiAppSettings {
            eulerpool_api_key: "ep_demo_123".into(),
            coingecko_api_key: "cg_demo_456".into(),
            has_eulerpool_api_key: false,
            has_coingecko_api_key: false,
            cache_ttl_minutes: 360,
            lan_sync_enabled: true,
            lan_sync_port: 47832,
            lan_sync_bind_ip: "192.168.1.42".into(),
        })
        .expect("save settings");
    assert!(saved_settings.has_eulerpool_api_key);
    assert!(saved_settings.has_coingecko_api_key);
    assert_eq!(saved_settings.cache_ttl_minutes, 360);

    // Cache BTC quote too, then verify non-forced refresh skips cached assets cleanly.
    cache_repo
        .upsert_quote(&Quote {
            asset_id: btc.id.clone(),
            price_eur: 80_000.0,
            prev_close_eur: Some(79_000.0),
            change_24h_pct: Some(1.26),
            fetched_at: Utc::now(),
        })
        .expect("seed btc quote");
    let refresh = core
        .refresh_market_data(false, FfiTimeframe::Ytd, FfiAllocationMode::Asset)
        .expect("cached refresh");
    assert_eq!(refresh.skipped_cached_count, 2);
    assert_eq!(refresh.refreshed_count, 0);

    // Input validation checks.
    assert!(matches!(
        core.record_purchase(
            FfiRecordPurchaseInput {
                asset_id: "MISSING".into(),
                date_iso: NaiveDate::from_ymd_opt(2026, 12, 28)
                    .unwrap()
                    .format("%Y-%m-%d")
                    .to_string(),
                input_mode: FfiPurchaseInputMode::ByEurAmount,
                amount_or_quantity: 100.0,
                manual_unit_price_eur: Some(100.0),
                fee_eur: 0.0,
                notes: String::new(),
            },
            FfiTimeframe::All,
            FfiAllocationMode::Asset,
        ),
        Err(FolioPulseError::NotFound { .. })
    ));

    let _ = std::fs::remove_dir_all(&root);
}
