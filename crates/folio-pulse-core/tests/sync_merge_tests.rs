use chrono::{NaiveDate, TimeZone, Utc};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::Quote;
use folio_pulse_core::domain::transaction::{NewTransaction, TransactionKind};
use folio_pulse_core::infra::sqlite::asset_repo::SqliteAssetRepo;
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;
use folio_pulse_core::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use folio_pulse_core::ports::repository::{
    AssetRepository, DcaPlanRepository, PriceCacheRepository, TransactionRepository,
};
use folio_pulse_core::sync::hlc::new_uuid_v7;
use folio_pulse_core::sync::protocol::{DeltaBatchPayload, SyncQuote, SyncTransaction};
use rusqlite::Connection;

fn temp_db_path(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "folio-pulse-test-{label}-{}",
        new_uuid_v7(1_766_770_800_000)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("folio_pulse.db")
}

#[test]
fn legacy_pre_sync_sqlite_db_migrates_additively_without_data_loss() {
    let db_path = temp_db_path("legacy-migration");

    // 1. Seed a legacy pre-Milestone-2 SQLite file (without sync_id, HLC, or sync_* tables).
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            CREATE TABLE assets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                isin TEXT,
                ticker TEXT NOT NULL,
                exchange TEXT NOT NULL,
                coingecko_id TEXT,
                asset_type TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT '',
                ter_pct REAL
            );
            CREATE TABLE transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                date TEXT NOT NULL,
                quantity REAL NOT NULL,
                unit_price_eur REAL NOT NULL,
                fee_eur REAL NOT NULL DEFAULT 0.0,
                notes TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE price_history (
                asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
                date TEXT NOT NULL,
                price_eur REAL NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (asset_id, date)
            );
            CREATE TABLE quote_cache (
                asset_id TEXT PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
                price_eur REAL NOT NULL,
                prev_close_eur REAL,
                change_24h_pct REAL,
                fetched_at TEXT NOT NULL
            );
            CREATE TABLE settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE dca_plans (
                asset_id TEXT PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
                enabled INTEGER NOT NULL DEFAULT 1,
                frequency TEXT NOT NULL DEFAULT 'MONTHLY',
                day_of_month INTEGER NOT NULL DEFAULT 1,
                weekday INTEGER NOT NULL DEFAULT 0,
                anchor_date TEXT NOT NULL,
                amount_eur REAL,
                roll_to_next_business_day INTEGER NOT NULL DEFAULT 1
            );

            INSERT INTO assets (id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct)
            VALUES ('IE00B4L5Y983', 'MSCI World UCITS ETF', 'IE00B4L5Y983', 'EUNL', 'XETRA', NULL, 'ETF', 'Global Equity', 0.20);

            INSERT INTO transactions (asset_id, kind, date, quantity, unit_price_eur, fee_eur, notes)
            VALUES ('IE00B4L5Y983', 'BUY', '2026-01-15', 10.0, 100.0, 1.5, 'Legacy buy');

            INSERT INTO dca_plans (asset_id, enabled, frequency, day_of_month, weekday, anchor_date, amount_eur, roll_to_next_business_day)
            VALUES ('IE00B4L5Y983', 1, 'MONTHLY', 5, 0, '2026-01-05', 500.0, 1);
            ",
        )
        .unwrap();
    }

    // 2. Open with new SqliteDatabase (triggers additive migration + backfill).
    let db = SqliteDatabase::open(&db_path).unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let tx_repo = SqliteTransactionRepo::new(db.clone());
    let dca_repo = SqliteDcaPlanRepo::new(db.clone());
    let sync_store = SqliteSyncStore::new(db.clone());

    assert_eq!(asset_repo.list_assets().unwrap().len(), 1);
    let txs = tx_repo.list_transactions().unwrap();
    assert_eq!(txs.len(), 1);
    assert_eq!(txs[0].notes, "Legacy buy");
    assert_eq!(dca_repo.list_dca_plans().unwrap().len(), 1);

    let (identity_first, last_hlc) = sync_store.load_identity().unwrap();
    assert!(!last_hlc.is_empty());

    let batches = sync_store.extract_delta_batches("", None).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].assets.len(), 1);
    assert_eq!(batches[0].transactions.len(), 1);
    assert_eq!(batches[0].dca_plans.len(), 1);
    let backfilled_sync_id = batches[0].transactions[0].sync_id.clone();
    assert_eq!(backfilled_sync_id.len(), 36);

    // 3. Re-opening the migrated DB must be 100% idempotent.
    drop(db);
    let db_reopened = SqliteDatabase::open(&db_path).unwrap();
    let sync_store_2 = SqliteSyncStore::new(db_reopened);
    let (identity_second, _) = sync_store_2.load_identity().unwrap();
    assert_eq!(identity_first.device_id, identity_second.device_id);
    assert_eq!(identity_first.cert_sha256, identity_second.cert_sha256);
    let batches_2 = sync_store_2.extract_delta_batches("", None).unwrap();
    assert_eq!(batches_2[0].transactions[0].sync_id, backfilled_sync_id);

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn live_remote_purchase_resurrects_older_tombstoned_asset_and_freshest_quote_wins() {
    let db = SqliteDatabase::open_in_memory().unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let tx_repo = SqliteTransactionRepo::new(db.clone());
    let dca_repo = SqliteDcaPlanRepo::new(db.clone());
    let cache_repo = SqlitePriceCacheRepo::new(db.clone());
    let sync_store = SqliteSyncStore::new(db);

    let btc = Asset {
        id: "BTC".into(),
        name: "Bitcoin".into(),
        isin: None,
        ticker: "BTC".into(),
        exchange: "CoinGecko".into(),
        coingecko_id: Some("bitcoin".into()),
        asset_type: AssetType::Crypto,
        category: "Crypto".into(),
        ter_pct: None,
    };
    asset_repo.upsert_asset(&btc).unwrap();
    dca_repo
        .upsert_dca_plan(&DcaPlan {
            asset_id: "BTC".into(),
            enabled: true,
            frequency: DcaFrequency::Weekly,
            day_of_month: 1,
            weekday: 0,
            anchor_date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            amount_eur: Some(100.0),
            roll_to_next_business_day: false,
        })
        .unwrap();
    tx_repo
        .insert_transaction(&NewTransaction {
            asset_id: "BTC".into(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            quantity: 0.01,
            unit_price_eur: 80_000.0,
            fee_eur: 0.0,
            notes: "Old buy".into(),
        })
        .unwrap();

    // Desktop deletes BTC (creating tombstones).
    asset_repo.delete_asset("BTC").unwrap();
    assert!(asset_repo.list_assets().unwrap().is_empty());
    assert!(tx_repo.list_transactions().unwrap().is_empty());

    // Meanwhile, Android logged a newer live buy for BTC with HLC strictly greater than delete HLC.
    let newer_hlc = "9999999999999-0001-bbbbbbbb".to_string();
    let batch = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        max_hlc_in_batch: newer_hlc.clone(),
        transactions: vec![SyncTransaction {
            sync_id: new_uuid_v7(1_766_770_900_000),
            asset_id: "BTC".into(),
            kind: "BUY".into(),
            date: "2026-03-01".into(),
            quantity: 0.005,
            unit_price_eur: 88_000.0,
            fee_eur: 1.0,
            notes: "Android offline buy".into(),
            updated_hlc: newer_hlc,
            deleted_hlc: None,
            origin_device_id: "android-peer".into(),
        }],
        ..Default::default()
    };

    let counts = sync_store.apply_delta_batch(&batch).unwrap();
    assert_eq!(counts.resurrected_assets, 1);
    assert_eq!(counts.inserted, 1);
    assert_eq!(asset_repo.list_assets().unwrap().len(), 1);
    let live_txs = tx_repo.list_transactions().unwrap();
    assert_eq!(live_txs.len(), 1);
    assert_eq!(live_txs[0].notes, "Android offline buy");

    // Freshest quote timestamp wins; stale quote must never overwrite newer local quote.
    let t_newer = Utc.with_ymd_and_hms(2026, 12, 26, 18, 0, 0).unwrap();
    let t_older = Utc.with_ymd_and_hms(2026, 12, 26, 12, 0, 0).unwrap();
    let t_newest = Utc.with_ymd_and_hms(2026, 12, 26, 19, 30, 0).unwrap();

    cache_repo
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 89_000.0,
            prev_close_eur: None,
            change_24h_pct: Some(1.5),
            fetched_at: t_newer,
        })
        .unwrap();

    let stale_batch = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        quote_cache: vec![SyncQuote {
            asset_id: "BTC".into(),
            price_eur: 82_000.0,
            prev_close_eur: None,
            change_24h_pct: Some(-2.0),
            fetched_at: t_older.to_rfc3339(),
        }],
        ..Default::default()
    };
    let stale_counts = sync_store.apply_delta_batch(&stale_batch).unwrap();
    assert_eq!(stale_counts.quotes_updated, 0);
    assert_eq!(stale_counts.ignored, 1);
    assert!((cache_repo.get_quote("BTC").unwrap().unwrap().price_eur - 89_000.0).abs() < 1e-6);

    let fresh_batch = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        quote_cache: vec![SyncQuote {
            asset_id: "BTC".into(),
            price_eur: 91_250.0,
            prev_close_eur: None,
            change_24h_pct: Some(3.2),
            fetched_at: t_newest.to_rfc3339(),
        }],
        ..Default::default()
    };
    let fresh_counts = sync_store.apply_delta_batch(&fresh_batch).unwrap();
    assert_eq!(fresh_counts.quotes_updated, 1);
    assert!((cache_repo.get_quote("BTC").unwrap().unwrap().price_eur - 91_250.0).abs() < 1e-6);
}

#[test]
fn multi_batch_chunking_price_history_dca_tombstone_and_lww_conflicts() {
    use folio_pulse_core::domain::quote::PricePoint;
    use folio_pulse_core::sync::protocol::{SyncAsset, SyncDcaPlan, SyncPricePoint};

    let db = SqliteDatabase::open_in_memory().unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let tx_repo = SqliteTransactionRepo::new(db.clone());
    let dca_repo = SqliteDcaPlanRepo::new(db.clone());
    let cache_repo = SqlitePriceCacheRepo::new(db.clone());
    let sync_store = SqliteSyncStore::new(db);

    let etf = Asset {
        id: "IE00B4L5Y983".into(),
        name: "MSCI World".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Equity".into(),
        ter_pct: Some(0.20),
    };
    asset_repo.upsert_asset(&etf).unwrap();

    // Insert > 200 transactions + price_history points to exercise multi-batch chunking.
    let base_date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    for i in 0..210 {
        tx_repo
            .insert_transaction(&NewTransaction {
                asset_id: etf.id.clone(),
                kind: TransactionKind::Buy,
                date: base_date + chrono::Duration::days(i % 28),
                quantity: 1.0,
                unit_price_eur: 100.0 + (i as f64 * 0.1),
                fee_eur: 0.0,
                notes: format!("Batch tx {i}"),
            })
            .unwrap();
    }
    cache_repo
        .upsert_history(
            &etf.id,
            &[
                PricePoint {
                    date: base_date,
                    price_eur: 100.0,
                },
                PricePoint {
                    date: base_date + chrono::Duration::days(1),
                    price_eur: 101.5,
                },
            ],
        )
        .unwrap();

    let batches = sync_store.extract_delta_batches("", None).unwrap();
    assert!(batches.len() >= 2, "expected multiple chunked batches");
    assert!(!batches[0].is_final);
    assert!(batches.last().unwrap().is_final);

    // Apply all extracted batches onto a fresh target DB and verify exact convergence.
    let target_db = SqliteDatabase::open_in_memory().unwrap();
    let target_store = SqliteSyncStore::new(target_db.clone());
    for batch in &batches {
        target_store.apply_delta_batch(batch).unwrap();
    }
    assert_eq!(
        SqliteTransactionRepo::new(target_db.clone())
            .list_transactions()
            .unwrap()
            .len(),
        210
    );
    assert_eq!(
        SqlitePriceCacheRepo::new(target_db.clone())
            .get_history(&etf.id)
            .unwrap()
            .len(),
        2
    );

    // LWW asset update + stale asset update ignored + DCA plan upsert/tombstone + price_history merge
    let stale_asset_batch = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        assets: vec![SyncAsset {
            id: etf.id.clone(),
            name: "Stale Name".into(),
            isin: Some(etf.id.clone()),
            ticker: "OLD".into(),
            exchange: "XETRA".into(),
            coingecko_id: None,
            asset_type: "ETF".into(),
            category: "Equity".into(),
            ter_pct: Some(0.2),
            updated_hlc: "0000000000001-0000-aaaaaaaa".into(),
            deleted_hlc: None,
            origin_device_id: "old".into(),
        }],
        dca_plans: vec![SyncDcaPlan {
            asset_id: etf.id.clone(),
            enabled: true,
            frequency: "MONTHLY".into(),
            day_of_month: 10,
            weekday: 0,
            anchor_date: "2026-01-10".into(),
            amount_eur: Some(300.0),
            roll_to_next_business_day: true,
            updated_hlc: "9000000000000-0001-aaaaaaaa".into(),
            deleted_hlc: None,
            origin_device_id: "peer".into(),
        }],
        price_history: vec![
            SyncPricePoint {
                asset_id: etf.id.clone(),
                date: "2026-01-01".into(),
                price_eur: 105.0,
                fetched_at: "2099-01-01T00:00:00Z".into(),
            },
            SyncPricePoint {
                asset_id: "MISSING_ASSET".into(),
                date: "2026-01-01".into(),
                price_eur: 10.0,
                fetched_at: "2099-01-01T00:00:00Z".into(),
            },
        ],
        ..Default::default()
    };
    let counts = target_store.apply_delta_batch(&stale_asset_batch).unwrap();
    assert_eq!(counts.ignored, 2); // stale asset + missing-parent price point
    assert_eq!(counts.inserted, 1); // dca plan
    assert_eq!(counts.history_updated, 1);
    assert_eq!(
        SqliteAssetRepo::new(target_db.clone())
            .get_asset(&etf.id)
            .unwrap()
            .unwrap()
            .name,
        "MSCI World"
    );

    // Tombstone DCA plan with newer HLC
    let del_dca_batch = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        dca_plans: vec![SyncDcaPlan {
            asset_id: etf.id.clone(),
            enabled: true,
            frequency: "MONTHLY".into(),
            day_of_month: 10,
            weekday: 0,
            anchor_date: "2026-01-10".into(),
            amount_eur: Some(300.0),
            roll_to_next_business_day: true,
            updated_hlc: "9000000000001-0001-aaaaaaaa".into(),
            deleted_hlc: Some("9000000000001-0001-aaaaaaaa".into()),
            origin_device_id: "peer".into(),
        }],
        ..Default::default()
    };
    let del_counts = target_store.apply_delta_batch(&del_dca_batch).unwrap();
    assert_eq!(del_counts.tombstoned, 1);
    assert!(SqliteDcaPlanRepo::new(target_db).list_dca_plans().unwrap().is_empty());
    assert!(dca_repo.list_dca_plans().unwrap().is_empty());
}

#[test]
fn extract_preserves_max_hlc_max_fetched_dca_booleans_and_apply_counts_accuracy() {
    use folio_pulse_core::sync::protocol::{SyncDcaPlan, SyncPricePoint};

    let db = SqliteDatabase::open_in_memory().unwrap();
    let asset_repo = SqliteAssetRepo::new(db.clone());
    let dca_repo = SqliteDcaPlanRepo::new(db.clone());
    let cache_repo = SqlitePriceCacheRepo::new(db.clone());
    let store = SqliteSyncStore::new(db.clone());

    let asset = Asset {
        id: "BTC".into(),
        name: "Bitcoin".into(),
        isin: None,
        ticker: "BTC".into(),
        exchange: "CoinGecko".into(),
        coingecko_id: Some("bitcoin".into()),
        asset_type: AssetType::Crypto,
        category: "Crypto".into(),
        ter_pct: None,
    };
    asset_repo.upsert_asset(&asset).unwrap();
    // Explicitly false booleans to catch `!= 0` -> `== 0` mutants in query_dca_deltas!
    dca_repo
        .upsert_dca_plan(&DcaPlan {
            asset_id: "BTC".into(),
            enabled: false,
            frequency: DcaFrequency::Weekly,
            day_of_month: 1,
            weekday: 2,
            anchor_date: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            amount_eur: Some(50.0),
            roll_to_next_business_day: false,
        })
        .unwrap();

    // Insert 2 price_history rows with distinct fetched_at timestamps + a quote
    let conn = db.lock().unwrap();
    conn.execute(
        "INSERT INTO price_history (asset_id, date, price_eur, fetched_at)
         VALUES ('BTC', '2026-01-01', 80000.0, '2026-06-01T10:00:00Z'),
                ('BTC', '2026-01-02', 81000.0, '2026-06-02T15:00:00Z')",
        [],
    )
    .unwrap();
    drop(conn);
    cache_repo
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 82_000.0,
            prev_close_eur: None,
            change_24h_pct: None,
            fetched_at: Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap(),
        })
        .unwrap();

    let batches = store.extract_delta_batches("", None).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].batch_seq, 0);
    assert!(batches[0].is_final);
    assert!(!batches[0].max_hlc_in_batch.is_empty());
    assert_eq!(
        batches[0].max_hlc_in_batch,
        batches[0].dca_plans[0].updated_hlc
    );
    assert_eq!(
        batches[0].max_price_fetched_at.as_deref(),
        Some("2026-06-02T15:00:00Z")
    );
    assert!(!batches[0].dca_plans[0].enabled);
    assert!(!batches[0].dca_plans[0].roll_to_next_business_day);

    // Apply edge cases: missing parent tx, stale tx, updated tx, missing/stale DCA, missing/stale quote & history
    let sync_id = new_uuid_v7(1_766_770_800_000);
    let b_insert = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        transactions: vec![
            SyncTransaction {
                sync_id: sync_id.clone(),
                asset_id: "BTC".into(),
                kind: "BUY".into(),
                date: "2026-03-01".into(),
                quantity: 0.1,
                unit_price_eur: 80_000.0,
                fee_eur: 0.0,
                notes: "v1".into(),
                updated_hlc: "5000000000000-0001-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
            SyncTransaction {
                sync_id: new_uuid_v7(1_766_770_800_001),
                asset_id: "NO_SUCH_ASSET".into(),
                kind: "BUY".into(),
                date: "2026-03-01".into(),
                quantity: 1.0,
                unit_price_eur: 10.0,
                fee_eur: 0.0,
                notes: "orphan".into(),
                updated_hlc: "5000000000000-0002-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
        ],
        ..Default::default()
    };
    let c_ins = store.apply_delta_batch(&b_insert).unwrap();
    assert_eq!(c_ins.inserted, 1);
    assert_eq!(c_ins.ignored, 1);

    // Update existing tx (updated == 1) + stale tx ignored (ignored == 1) + stale DCA ignored + orphan quote/history ignored
    let b_upd = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        transactions: vec![
            SyncTransaction {
                sync_id: sync_id.clone(),
                asset_id: "BTC".into(),
                kind: "BUY".into(),
                date: "2026-03-01".into(),
                quantity: 0.2,
                unit_price_eur: 81_000.0,
                fee_eur: 0.0,
                notes: "v2".into(),
                updated_hlc: "6000000000000-0001-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
            SyncTransaction {
                sync_id,
                asset_id: "BTC".into(),
                kind: "BUY".into(),
                date: "2026-03-01".into(),
                quantity: 0.1,
                unit_price_eur: 79_000.0,
                fee_eur: 0.0,
                notes: "stale".into(),
                updated_hlc: "4000000000000-0001-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
        ],
        dca_plans: vec![
            SyncDcaPlan {
                asset_id: "BTC".into(),
                enabled: true,
                frequency: "MONTHLY".into(),
                day_of_month: 5,
                weekday: 0,
                anchor_date: "2026-01-05".into(),
                amount_eur: Some(100.0),
                roll_to_next_business_day: true,
                updated_hlc: "0000000000001-0000-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
            SyncDcaPlan {
                asset_id: "NO_SUCH_ASSET".into(),
                enabled: true,
                frequency: "MONTHLY".into(),
                day_of_month: 5,
                weekday: 0,
                anchor_date: "2026-01-05".into(),
                amount_eur: None,
                roll_to_next_business_day: true,
                updated_hlc: "9000000000000-0000-aaaaaaaa".into(),
                deleted_hlc: None,
                origin_device_id: "peer".into(),
            },
        ],
        price_history: vec![SyncPricePoint {
            asset_id: "BTC".into(),
            date: "2026-01-02".into(),
            price_eur: 1.0,
            fetched_at: "2020-01-01T00:00:00Z".into(),
        }],
        quote_cache: vec![SyncQuote {
            asset_id: "NO_SUCH_ASSET".into(),
            price_eur: 1.0,
            prev_close_eur: None,
            change_24h_pct: None,
            fetched_at: "2099-01-01T00:00:00Z".into(),
        }],
        ..Default::default()
    };
    let c_upd = store.apply_delta_batch(&b_upd).unwrap();
    assert_eq!(c_upd.updated, 1);
    assert_eq!(c_upd.ignored, 5); // stale tx + stale dca + orphan dca + stale history + orphan quote

    // DCA plan for tombstoned asset must be ignored
    asset_repo.delete_asset("BTC").unwrap();
    let b_dead_dca = DeltaBatchPayload {
        batch_seq: 0,
        is_final: true,
        dca_plans: vec![SyncDcaPlan {
            asset_id: "BTC".into(),
            enabled: true,
            frequency: "MONTHLY".into(),
            day_of_month: 1,
            weekday: 0,
            anchor_date: "2026-01-01".into(),
            amount_eur: None,
            roll_to_next_business_day: true,
            updated_hlc: "9999999999999-0000-aaaaaaaa".into(),
            deleted_hlc: None,
            origin_device_id: "peer".into(),
        }],
        ..Default::default()
    };
    let c_dead = store.apply_delta_batch(&b_dead_dca).unwrap();
    assert_eq!(c_dead.ignored, 1);
}
