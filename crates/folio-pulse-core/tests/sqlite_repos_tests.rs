use chrono::{NaiveDate, Utc};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::{PricePoint, Quote};
use folio_pulse_core::domain::transaction::{NewTransaction, TransactionKind};
use folio_pulse_core::infra::sqlite::asset_repo::SqliteAssetRepo;
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;
use folio_pulse_core::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::infra::sqlite::settings_repo::SqliteSettingsRepo;
use folio_pulse_core::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use folio_pulse_core::ports::repository::{
    AppSettings, AssetRepository, DcaPlanRepository, PriceCacheRepository, SettingsRepository,
    TransactionRepository,
};

#[test]
fn sqlite_repositories_roundtrip() {
    let db = SqliteDatabase::open_in_memory().unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let tx_repo = SqliteTransactionRepo::new(db.clone());
    let cache_repo = SqlitePriceCacheRepo::new(db.clone());
    let settings_repo = SqliteSettingsRepo::new(db.clone());
    let db_for_raw = db;

    let asset = Asset {
        id: "IE00B4L5Y983".into(),
        name: "iShares Core MSCI World UCITS ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    };
    asset_repo.upsert_asset(&asset).unwrap();
    assert_eq!(
        asset_repo.get_asset("IE00B4L5Y983").unwrap(),
        Some(asset.clone())
    );

    let date = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
    let saved_tx = tx_repo
        .insert_transaction(&NewTransaction {
            asset_id: asset.id.clone(),
            kind: TransactionKind::Buy,
            date,
            quantity: 5.0,
            unit_price_eur: 100.0,
            fee_eur: 1.5,
            notes: "Initial buy".into(),
        })
        .unwrap();
    assert_eq!(tx_repo.list_transactions().unwrap().len(), 1);
    assert_eq!(saved_tx.asset_id, "IE00B4L5Y983");

    cache_repo
        .upsert_quote(&Quote {
            asset_id: asset.id.clone(),
            price_eur: 105.0,
            prev_close_eur: Some(104.0),
            change_24h_pct: None,
            fetched_at: Utc::now(),
        })
        .unwrap();
    assert!(cache_repo.get_quote(&asset.id).unwrap().is_some());

    cache_repo
        .upsert_history(
            &asset.id,
            &[PricePoint {
                date,
                price_eur: 100.0,
            }],
        )
        .unwrap();
    assert_eq!(cache_repo.get_history(&asset.id).unwrap().len(), 1);

    let settings = AppSettings {
        eulerpool_api_key: "ep_test_123".into(),
        coingecko_api_key: "cg_test_456".into(),
        cache_ttl_minutes: 240,
        lan_sync_enabled: false,
        lan_sync_port: 49123,
        lan_sync_bind_ip: "192.168.1.42".into(),
    };
    settings_repo.save_settings(&settings).unwrap();
    assert_eq!(settings_repo.load_settings().unwrap(), settings);

    // Port 0 falls back cleanly to DEFAULT_SYNC_PORT when saved.
    let zero_port = AppSettings {
        lan_sync_port: 0,
        ..settings
    };
    settings_repo.save_settings(&zero_port).unwrap();
    assert_eq!(
        settings_repo.load_settings().unwrap().lan_sync_port,
        folio_pulse_core::sync::DEFAULT_SYNC_PORT
    );

    // Raw invalid port "0" in SQLite is ignored on load and preserves default port.
    {
        let conn = db_for_raw.lock().unwrap();
        conn.execute(
            "UPDATE settings SET value = '0' WHERE key = 'lan_sync_port'",
            [],
        )
        .unwrap();
    }
    assert_eq!(
        settings_repo.load_settings().unwrap().lan_sync_port,
        folio_pulse_core::sync::DEFAULT_SYNC_PORT
    );
}

#[test]
fn sqlite_dca_plan_repo_crud_roundtrip() {
    let db = SqliteDatabase::open_in_memory().unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let dca_repo = SqliteDcaPlanRepo::new(db.clone());

    asset_repo.upsert_asset(&Asset::bitcoin()).unwrap();

    // Verify legacy DB row with asset_type='Crypto' loads cleanly as AssetType::Bitcoin.
    {
        let conn = db.lock().unwrap();
        conn.execute(
            "UPDATE assets SET asset_type = 'Crypto' WHERE id = 'BTC'",
            [],
        )
        .unwrap();
    }
    assert_eq!(
        asset_repo.get_asset("BTC").unwrap().unwrap().asset_type,
        AssetType::Bitcoin
    );

    let plan = DcaPlan {
        asset_id: "BTC".into(),
        enabled: true,
        frequency: DcaFrequency::Weekly,
        day_of_month: 1,
        weekday: 0,
        anchor_date: NaiveDate::from_ymd_opt(2026, 3, 2).unwrap(),
        amount_eur: Some(150.0),
        roll_to_next_business_day: true,
    };
    dca_repo.upsert_dca_plan(&plan).unwrap();

    let listed = dca_repo.list_dca_plans().unwrap();
    assert_eq!(listed, vec![plan]);

    dca_repo.delete_dca_plan("BTC").unwrap();
    assert!(dca_repo.list_dca_plans().unwrap().is_empty());
}
