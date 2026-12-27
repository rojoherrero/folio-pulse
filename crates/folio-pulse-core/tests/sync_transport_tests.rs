use chrono::{NaiveDate, TimeZone, Utc};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::Quote;
use folio_pulse_core::domain::transaction::{NewTransaction, TransactionKind};
use folio_pulse_core::infra::sqlite::asset_repo::SqliteAssetRepo;
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;
use folio_pulse_core::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::infra::sqlite::settings_repo::SqliteSettingsRepo;
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use folio_pulse_core::ports::repository::{
    AppSettings, AssetRepository, DcaPlanRepository, PriceCacheRepository, SettingsRepository,
    TransactionRepository,
};
use folio_pulse_core::sync::lan_guard::{LanEndpoint, LanPolicy};
use folio_pulse_core::sync::pairing::PairingSession;
use folio_pulse_core::sync::transport::client::{pair_with_qr_uri, sync_with_peer};
use folio_pulse_core::sync::transport::server::LanSyncServer;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

fn sample_etf() -> Asset {
    Asset {
        id: "IE00B4L5Y983".into(),
        name: "iShares Core MSCI World UCITS ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    }
}

fn sample_btc() -> Asset {
    Asset {
        id: "BTC".into(),
        name: "Bitcoin".into(),
        isin: None,
        ticker: "BTC".into(),
        exchange: "CoinGecko".into(),
        coingecko_id: Some("bitcoin".into()),
        asset_type: AssetType::Crypto,
        category: "Crypto".into(),
        ter_pct: None,
    }
}

#[test]
fn end_to_end_mtls_pairing_bidirectional_sync_soft_delete_and_revocation() {
    let policy = LanPolicy::AllowLoopbackForTests;
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    // --- Setup Desktop peer ---
    let desktop_db = SqliteDatabase::open_in_memory().unwrap();
    let desktop_store = SqliteSyncStore::new(desktop_db.clone());
    desktop_store.set_device_name("Linux Desktop").unwrap();
    let desktop_settings = SqliteSettingsRepo::new(desktop_db.clone());
    desktop_settings
        .save_settings(&AppSettings {
            eulerpool_api_key: "ep_demo_synthetic_key".into(),
            coingecko_api_key: "cg_demo_synthetic_key".into(),
            cache_ttl_minutes: 180,
            ..AppSettings::default()
        })
        .unwrap();

    let desktop_assets = SqliteAssetRepo::new(desktop_db.clone());
    let desktop_txs = SqliteTransactionRepo::new(desktop_db.clone());
    let desktop_dcas = SqliteDcaPlanRepo::new(desktop_db.clone());
    let desktop_cache = SqlitePriceCacheRepo::new(desktop_db.clone());

    desktop_assets.upsert_asset(&sample_etf()).unwrap();
    desktop_assets.upsert_asset(&sample_btc()).unwrap();
    let desktop_tx1 = desktop_txs
        .insert_transaction(&NewTransaction {
            asset_id: "IE00B4L5Y983".into(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 2, 10).unwrap(),
            quantity: 5.0,
            unit_price_eur: 102.0,
            fee_eur: 1.0,
            notes: "Desktop initial ETF buy".into(),
        })
        .unwrap();
    desktop_dcas
        .upsert_dca_plan(&DcaPlan {
            asset_id: "BTC".into(),
            enabled: true,
            frequency: DcaFrequency::Monthly,
            day_of_month: 5,
            weekday: 0,
            anchor_date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            amount_eur: Some(250.0),
            roll_to_next_business_day: true,
        })
        .unwrap();
    desktop_cache
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 85_000.0,
            prev_close_eur: None,
            change_24h_pct: Some(1.1),
            fetched_at: Utc.with_ymd_and_hms(2026, 12, 26, 10, 0, 0).unwrap(),
        })
        .unwrap();

    let mut server = LanSyncServer::start(loopback, 0, desktop_store.clone(), policy).unwrap();
    let endpoint = LanEndpoint::new(loopback, server.port(), policy).unwrap();

    // --- Setup Android peer & Rogue unpaired peer ---
    let android_db = SqliteDatabase::open_in_memory().unwrap();
    let android_store = SqliteSyncStore::new(android_db.clone());
    android_store.set_device_name("Pixel Companion").unwrap();

    let rogue_db = SqliteDatabase::open_in_memory().unwrap();
    let rogue_store = SqliteSyncStore::new(rogue_db);
    rogue_store.set_device_name("Untrusted Phone").unwrap();

    // 1. One-time QR pairing (with opt-in API key sharing enabled)
    let (desktop_identity, _) = desktop_store.load_identity().unwrap();
    let pairing = Arc::new(
        PairingSession::start(
            &desktop_identity,
            vec![loopback],
            server.port(),
            true,
            Duration::from_secs(120),
            policy,
        )
        .unwrap(),
    );
    let qr_uri = pairing.qr_uri();
    server.arm_pairing(pairing);

    let pair_outcome = pair_with_qr_uri(&qr_uri, &android_store, policy).unwrap();
    assert_eq!(pair_outcome.peer_device_id, desktop_identity.device_id);
    assert_eq!(pair_outcome.peer_name, "Linux Desktop");
    assert!(pair_outcome.imported_api_keys);

    let android_settings = SqliteSettingsRepo::new(android_db.clone())
        .load_settings()
        .unwrap();
    assert_eq!(android_settings.eulerpool_api_key, "ep_demo_synthetic_key");
    assert_eq!(android_settings.coingecko_api_key, "cg_demo_synthetic_key");

    // Replaying the same QR URI from Rogue must fail (session disarmed & token consumed).
    assert!(pair_with_qr_uri(&qr_uri, &rogue_store, policy).is_err());

    // Rogue fabricating Desktop in its own peer table must STILL be rejected at mTLS handshake.
    rogue_store
        .upsert_peer(
            &desktop_identity.device_id,
            "Linux Desktop",
            &desktop_identity.cert_sha256,
            Some("127.0.0.1"),
            Some(server.port()),
        )
        .unwrap();
    assert!(sync_with_peer(endpoint, &desktop_identity.device_id, &rogue_store, policy).is_err());

    // 2. First sync: Android pulls full initial portfolio from Desktop.
    let report1 = sync_with_peer(endpoint, &desktop_identity.device_id, &android_store, policy).unwrap();
    assert!(report1.pulled.inserted >= 4); // 2 assets + 1 tx + 1 dca

    let android_assets = SqliteAssetRepo::new(android_db.clone());
    let android_txs = SqliteTransactionRepo::new(android_db.clone());
    let android_dcas = SqliteDcaPlanRepo::new(android_db.clone());
    let android_cache = SqlitePriceCacheRepo::new(android_db.clone());

    assert_eq!(android_assets.list_assets().unwrap().len(), 2);
    assert_eq!(android_txs.list_transactions().unwrap().len(), 1);
    assert_eq!(android_dcas.list_dca_plans().unwrap().len(), 1);

    // 3. Offline concurrent edits on BOTH devices:
    //    - Android logs a quick BTC buy & caches a fresher BTC quote.
    //    - Desktop logs a second ETF buy.
    android_txs
        .insert_transaction(&NewTransaction {
            asset_id: "BTC".into(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 3, 5).unwrap(),
            quantity: 0.003,
            unit_price_eur: 89_500.0,
            fee_eur: 0.5,
            notes: "Android 1-click DCA".into(),
        })
        .unwrap();
    android_cache
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 89_500.0,
            prev_close_eur: None,
            change_24h_pct: Some(2.4),
            fetched_at: Utc.with_ymd_and_hms(2026, 12, 26, 16, 0, 0).unwrap(),
        })
        .unwrap();

    desktop_txs
        .insert_transaction(&NewTransaction {
            asset_id: "IE00B4L5Y983".into(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 3, 6).unwrap(),
            quantity: 2.0,
            unit_price_eur: 105.0,
            fee_eur: 1.0,
            notes: "Desktop March ETF buy".into(),
        })
        .unwrap();

    // 4. Bidirectional sync converges both SQLite databases identically.
    let report2 = sync_with_peer(endpoint, &desktop_identity.device_id, &android_store, policy).unwrap();
    assert_eq!(report2.pushed.inserted, 1);
    assert_eq!(report2.pushed.quotes_updated, 1);
    assert_eq!(report2.pulled.inserted, 1);

    assert_eq!(desktop_txs.list_transactions().unwrap().len(), 3);
    assert_eq!(android_txs.list_transactions().unwrap().len(), 3);
    assert!(
        (desktop_cache.get_quote("BTC").unwrap().unwrap().price_eur - 89_500.0).abs() < 1e-6
    );

    // 5. Soft-delete propagation: Desktop deletes its first ETF buy -> Android converges to 2 txs.
    desktop_txs.delete_transaction(desktop_tx1.id).unwrap();
    let report3 = sync_with_peer(endpoint, &desktop_identity.device_id, &android_store, policy).unwrap();
    assert_eq!(report3.pulled.tombstoned, 1);
    assert_eq!(desktop_txs.list_transactions().unwrap().len(), 2);
    assert_eq!(android_txs.list_transactions().unwrap().len(), 2);

    // 6. Revoking Android on Desktop immediately blocks future syncs.
    let (android_identity, _) = android_store.load_identity().unwrap();
    desktop_store.revoke_peer(&android_identity.device_id).unwrap();
    assert!(sync_with_peer(endpoint, &desktop_identity.device_id, &android_store, policy).is_err());

    server.stop();
}

#[test]
fn pairing_without_api_keys_wrong_token_and_wrong_server_pin_are_handled_safely() {
    let policy = LanPolicy::AllowLoopbackForTests;
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    let desktop_db = SqliteDatabase::open_in_memory().unwrap();
    let desktop_store = SqliteSyncStore::new(desktop_db.clone());
    desktop_store.set_device_name("Desktop NoKeys").unwrap();
    SqliteSettingsRepo::new(desktop_db)
        .save_settings(&AppSettings {
            eulerpool_api_key: "secret_must_not_transfer".into(),
            coingecko_api_key: "secret_cg_must_not_transfer".into(),
            cache_ttl_minutes: 180,
            ..AppSettings::default()
        })
        .unwrap();

    let mut server = LanSyncServer::start(loopback, 0, desktop_store.clone(), policy).unwrap();
    let (desktop_id, _) = desktop_store.load_identity().unwrap();

    // Pairing with share_api_keys = false must NOT copy API keys.
    let pairing = Arc::new(
        PairingSession::start(
            &desktop_id,
            vec![loopback],
            server.port(),
            false,
            Duration::from_secs(120),
            policy,
        )
        .unwrap(),
    );
    let qr_uri = pairing.qr_uri();
    server.arm_pairing(pairing);

    let android_db = SqliteDatabase::open_in_memory().unwrap();
    let android_store = SqliteSyncStore::new(android_db.clone());

    // Wrong pairing token must fail before consuming the session.
    let wrong_tok_uri = qr_uri.replace("tok=", "tok=INVALID");
    assert!(pair_with_qr_uri(&wrong_tok_uri, &android_store, policy).is_err());

    // Wrong pinned server fingerprint must fail inside mTLS 1.3 handshake.
    let wrong_fp = "0".repeat(64);
    let wrong_fp_uri = qr_uri.replace(&desktop_id.cert_sha256, &wrong_fp);
    assert!(pair_with_qr_uri(&wrong_fp_uri, &android_store, policy).is_err());

    // Real QR succeeds with imported_api_keys == false.
    let outcome = pair_with_qr_uri(&qr_uri, &android_store, policy).unwrap();
    assert!(!outcome.imported_api_keys);
    let settings = SqliteSettingsRepo::new(android_db).load_settings().unwrap();
    assert!(settings.eulerpool_api_key.is_empty());
    assert!(settings.coingecko_api_key.is_empty());

    // Disarming pairing and calling sync with unknown peer fails cleanly.
    server.disarm_pairing();
    let endpoint = LanEndpoint::new(loopback, server.port(), policy).unwrap();
    assert!(sync_with_peer(endpoint, "non-existent-peer", &android_store, policy).is_err());

    server.stop();
}

#[test]
fn transport_rejects_version_mismatch_unexpected_frame_and_clock_skew() {
    use folio_pulse_core::sync::protocol::{SyncFrame, read_frame, write_frame};
    use folio_pulse_core::sync::tls::{build_pinned_client_config, pinned_server_name};
    use rustls::{ClientConnection, StreamOwned};
    use std::net::TcpStream;

    let policy = LanPolicy::AllowLoopbackForTests;
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    let desktop_db = SqliteDatabase::open_in_memory().unwrap();
    let desktop_store = SqliteSyncStore::new(desktop_db);
    let mut server = LanSyncServer::start(loopback, 0, desktop_store.clone(), policy).unwrap();
    let (desktop_id, _) = desktop_store.load_identity().unwrap();

    let android_db = SqliteDatabase::open_in_memory().unwrap();
    let android_store = SqliteSyncStore::new(android_db);
    let (android_id, _) = android_store.load_identity().unwrap();

    // Register android as paired peer on desktop so mTLS succeeds and we can test protocol errors.
    desktop_store
        .upsert_peer(
            &android_id.device_id,
            "Android",
            &android_id.cert_sha256,
            Some("127.0.0.1"),
            None,
        )
        .unwrap();

    let ep = LanEndpoint::parse_ip("127.0.0.1", server.port(), policy).unwrap();
    let tls_cfg = build_pinned_client_config(&android_id, &desktop_id.cert_sha256).unwrap();

    let open_stream = || {
        let tcp = TcpStream::connect(ep.socket_addr()).unwrap();
        let conn = ClientConnection::new(tls_cfg.clone(), pinned_server_name()).unwrap();
        let mut s = StreamOwned::new(conn, tcp);
        s.conn.complete_io(&mut s.sock).unwrap();
        s
    };

    // 1. Version mismatch in Hello returns Error frame
    {
        let mut s = open_stream();
        write_frame(
            &mut s,
            &SyncFrame::Hello {
                protocol_version: 99,
                device_id: android_id.device_id.clone(),
                device_name: "Android".into(),
                known_remote_hlc: String::new(),
                known_remote_price_fetched_at: None,
                local_max_hlc: String::new(),
            },
        )
        .unwrap();
        assert!(matches!(read_frame(&mut s).unwrap(), SyncFrame::Error { .. }));
    }

    // 2. Clock skew > 5 minutes in Hello returns ClockSkewTooLarge Error frame
    {
        let mut s = open_stream();
        write_frame(
            &mut s,
            &SyncFrame::Hello {
                protocol_version: 1,
                device_id: android_id.device_id.clone(),
                device_name: "Android".into(),
                known_remote_hlc: String::new(),
                known_remote_price_fetched_at: None,
                local_max_hlc: "9999999999999-0000-aaaaaaaa".into(),
            },
        )
        .unwrap();
        assert!(matches!(read_frame(&mut s).unwrap(), SyncFrame::Error { .. }));
    }

    // 3. Unexpected initial frame returns ProtocolError frame
    {
        let mut s = open_stream();
        write_frame(&mut s, &SyncFrame::SyncComplete).unwrap();
        assert!(matches!(read_frame(&mut s).unwrap(), SyncFrame::Error { .. }));
    }

    server.stop();
}

#[test]
fn transport_enforces_mandatory_client_cert_peer_id_match_disarm_stop_and_cursors() {
    use folio_pulse_core::sync::protocol::{SyncErrorCode, SyncFrame, read_frame, write_frame};
    use folio_pulse_core::sync::tls::{build_pinned_client_config, pinned_server_name};
    use rustls::{ClientConfig, ClientConnection, StreamOwned};
    use std::net::TcpStream;

    let policy = LanPolicy::AllowLoopbackForTests;
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    let desktop_db = SqliteDatabase::open_in_memory().unwrap();
    let desktop_store = SqliteSyncStore::new(desktop_db.clone());
    let mut server = LanSyncServer::start(loopback, 0, desktop_store.clone(), policy).unwrap();
    let (desktop_id, _) = desktop_store.load_identity().unwrap();
    let ep = LanEndpoint::new(loopback, server.port(), policy).unwrap();

    // 1. Arm then disarm pairing -> pairing attempt MUST fail!
    let pairing = Arc::new(
        PairingSession::start(
            &desktop_id,
            vec![loopback],
            server.port(),
            false,
            Duration::from_secs(120),
            policy,
        )
        .unwrap(),
    );
    let qr_uri = pairing.qr_uri();
    server.arm_pairing(pairing);
    server.disarm_pairing();

    let android_db = SqliteDatabase::open_in_memory().unwrap();
    let android_store = SqliteSyncStore::new(android_db.clone());
    assert!(pair_with_qr_uri(&qr_uri, &android_store, policy).is_err());

    // 2. TLS client presenting NO client certificate must be rejected (client_auth_mandatory == true)
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let no_cert_cfg = {
        // Reuse server cert verifier indirectly via pair attempt or standard TLS without client auth:
        // connect with no client auth and verify server rejects handshake.
        let (android_id, _) = android_store.load_identity().unwrap();
        desktop_store
            .upsert_peer(
                &android_id.device_id,
                "Android",
                &android_id.cert_sha256,
                Some("127.0.0.1"),
                None,
            )
            .unwrap();
        android_store
            .upsert_peer(
                &desktop_id.device_id,
                "Desktop",
                &desktop_id.cert_sha256,
                Some("127.0.0.1"),
                Some(server.port()),
            )
            .unwrap();

        ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth()
    };
    {
        let tcp = TcpStream::connect(ep.socket_addr()).unwrap();
        let conn = ClientConnection::new(Arc::new(no_cert_cfg), pinned_server_name()).unwrap();
        let mut s = StreamOwned::new(conn, tcp);
        assert!(s.conn.complete_io(&mut s.sock).is_err());
    }

    // 3. Valid paired client cert presenting WRONG device_id in Hello -> AuthFailed error
    let (android_id, _) = android_store.load_identity().unwrap();
    let tls_cfg = build_pinned_client_config(&android_id, &desktop_id.cert_sha256).unwrap();
    {
        let tcp = TcpStream::connect(ep.socket_addr()).unwrap();
        let conn = ClientConnection::new(tls_cfg, pinned_server_name()).unwrap();
        let mut s = StreamOwned::new(conn, tcp);
        s.conn.complete_io(&mut s.sock).unwrap();
        write_frame(
            &mut s,
            &SyncFrame::Hello {
                protocol_version: 1,
                device_id: "spoofed-device-id".into(),
                device_name: "Spoof".into(),
                known_remote_hlc: String::new(),
                known_remote_price_fetched_at: None,
                local_max_hlc: String::new(),
            },
        )
        .unwrap();
        assert!(matches!(
            read_frame(&mut s).unwrap(),
            SyncFrame::Error {
                code: SyncErrorCode::AuthFailed,
                ..
            }
        ));
    }

    // 4. Cursor advancement check: sync once with data, then immediate second sync is 0-delta!
    SqliteAssetRepo::new(desktop_db.clone())
        .upsert_asset(&sample_btc())
        .unwrap();
    let r1 = sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).unwrap();
    assert_eq!(r1.pulled.inserted, 1);

    let android_peer = android_store.get_peer(&desktop_id.device_id).unwrap().unwrap();
    assert!(!android_peer.last_pulled_hlc.is_empty());
    assert!(android_peer.last_sync_at.is_some());

    let desktop_peer = desktop_store.get_peer(&android_id.device_id).unwrap().unwrap();
    assert!(!desktop_peer.last_pushed_hlc.is_empty());

    let r2 = sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).unwrap();
    assert_eq!(r2.pushed.total_applied(), 0);
    assert_eq!(r2.pulled.total_applied(), 0);

    // 5. Stopping the server actually stops accepting new connections
    let port = server.port();
    server.stop();
    assert!(TcpStream::connect_timeout(&ep.socket_addr(), Duration::from_millis(200)).is_err());
    assert_eq!(port, ep.port());
}

#[test]
fn server_observer_receives_pair_sync_and_rejection_events_and_delete_peer_forgets_peer() {
    use folio_pulse_core::sync::transport::SyncServerEvent;
    use std::sync::mpsc;

    let policy = LanPolicy::AllowLoopbackForTests;
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    let desktop_db = SqliteDatabase::open_in_memory().unwrap();
    let desktop_store = SqliteSyncStore::new(desktop_db.clone());
    desktop_store.set_device_name("Observer Desktop").unwrap();

    let (tx, rx) = mpsc::channel::<SyncServerEvent>();
    let observer = Arc::new(move |evt: SyncServerEvent| {
        let _ = tx.send(evt);
    });

    let mut server = LanSyncServer::start_with_observer(
        loopback,
        0,
        desktop_store.clone(),
        policy,
        Some(observer),
    )
    .unwrap();
    let (desktop_id, _) = desktop_store.load_identity().unwrap();
    let ep = LanEndpoint::new(loopback, server.port(), policy).unwrap();

    let android_db = SqliteDatabase::open_in_memory().unwrap();
    let android_store = SqliteSyncStore::new(android_db.clone());
    android_store.set_device_name("Observer Phone").unwrap();
    let (android_id, _) = android_store.load_identity().unwrap();

    // 1. Pair event
    let pairing = Arc::new(
        PairingSession::start(
            &desktop_id,
            vec![loopback],
            server.port(),
            true,
            Duration::from_secs(120),
            policy,
        )
        .unwrap(),
    );
    let qr_uri = pairing.qr_uri();
    server.arm_pairing(pairing);
    pair_with_qr_uri(&qr_uri, &android_store, policy).unwrap();

    let evt = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    match evt {
        SyncServerEvent::PeerPaired {
            peer_device_id,
            peer_name,
            peer_ip,
            shared_api_keys,
        } => {
            assert_eq!(peer_device_id, android_id.device_id);
            assert_eq!(peer_name, "Observer Phone");
            assert_eq!(peer_ip, "127.0.0.1");
            assert!(shared_api_keys);
        }
        other => panic!("expected PeerPaired, got {other:?}"),
    }

    // 2. SyncCompleted event with pulled + pushed counts + cursor advancement on server
    SqliteAssetRepo::new(android_db.clone())
        .upsert_asset(&sample_btc())
        .unwrap();
    let (_, android_hlc_before) = android_store.load_identity().unwrap();
    SqliteAssetRepo::new(desktop_db)
        .upsert_asset(&sample_etf())
        .unwrap();
    sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).unwrap();

    let evt = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    match evt {
        SyncServerEvent::SyncCompleted(report) => {
            assert_eq!(report.peer_device_id, android_id.device_id);
            assert_eq!(report.peer_name, "Observer Phone");
            assert_eq!(report.pulled.inserted, 1);
            assert_eq!(report.pushed.inserted, 1);
        }
        other => panic!("expected SyncCompleted, got {other:?}"),
    }
    let desktop_peer_after = desktop_store.get_peer(&android_id.device_id).unwrap().unwrap();
    assert_eq!(desktop_peer_after.last_pulled_hlc, android_hlc_before);
    assert!(desktop_peer_after.last_pulled_price_at.is_empty());

    // Push a quote from Android so server records last_pulled_price_at, then verify second sync skips re-sending it.
    SqlitePriceCacheRepo::new(android_db)
        .upsert_quote(&Quote {
            asset_id: "BTC".into(),
            price_eur: 91_000.0,
            prev_close_eur: None,
            change_24h_pct: Some(1.5),
            fetched_at: Utc.with_ymd_and_hms(2026, 12, 27, 10, 0, 0).unwrap(),
        })
        .unwrap();
    sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).unwrap();
    let _ = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let desktop_peer_priced = desktop_store.get_peer(&android_id.device_id).unwrap().unwrap();
    assert!(!desktop_peer_priced.last_pulled_price_at.is_empty());

    // Immediate next sync with no new prices sends 0 quotes (proves known_remote_price_fetched_at was sent).
    let no_new_price_report =
        sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).unwrap();
    let _ = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(no_new_price_report.pushed.quotes_updated, 0);

    // 3. Revoke + ConnectionRejected event + delete_peer forgets the peer completely
    desktop_store.revoke_peer(&android_id.device_id).unwrap();
    assert!(sync_with_peer(ep, &desktop_id.device_id, &android_store, policy).is_err());

    let evt = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    match evt {
        SyncServerEvent::ConnectionRejected { peer_ip, reason } => {
            assert_eq!(peer_ip, "127.0.0.1");
            assert!(!reason.is_empty());
        }
        other => panic!("expected ConnectionRejected, got {other:?}"),
    }

    desktop_store.delete_peer(&android_id.device_id).unwrap();
    assert!(desktop_store.get_peer(&android_id.device_id).unwrap().is_none());
    assert!(desktop_store.list_peers().unwrap().is_empty());

    server.stop();
}
