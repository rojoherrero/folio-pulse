use chrono::NaiveDate;
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::transaction::{PurchaseInputMode, TransactionKind};
use folio_pulse_core::ports::repository::AppSettings;
use folio_pulse_core::services::portfolio_service::RecordTransactionRequest;
use folio_pulse_core::sync::lan_guard::{LanEndpoint, LanPolicy};
use folio_pulse_core::sync::pairing::{DEFAULT_PAIRING_TTL_SECS, PairingSession};
use folio_pulse_core::sync::transport::client::sync_with_peer as core_sync_with_peer;
use folio_pulse_core::sync::transport::server::LanSyncServer;
use folio_pulse_uniffi::FolioPulseCore;
use folio_pulse_uniffi::dto::{
    FfiAllocationMode, FfiPurchaseInputMode, FfiRecordPurchaseInput, FfiSyncEventListener,
    FfiSyncServerEvent, FfiTimeframe,
};
use folio_pulse_uniffi::error::FolioPulseError;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static SYNC_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_sync_dir(prefix: &str) -> PathBuf {
    let n = SYNC_TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "folio-pulse-uniffi-sync-{prefix}-{}-{n}",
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

struct RecordingListener {
    events: Arc<Mutex<Vec<FfiSyncServerEvent>>>,
}

impl FfiSyncEventListener for RecordingListener {
    fn on_event(&self, event: FfiSyncServerEvent) {
        self.events.lock().unwrap().push(event);
    }
}

#[test]
fn production_open_strictly_enforces_lan_only_policy() {
    let root = temp_sync_dir("strict");
    let core = FolioPulseCore::open(
        root.join("mobile.db").to_string_lossy().into_owned(),
        root.join("keys").to_string_lossy().into_owned(),
    )
    .expect("open production core");

    // Public IP and loopback are both rejected by StrictLanOnly.
    assert!(matches!(
        core.start_lan_listener("8.8.8.8".into(), 0, None),
        Err(FolioPulseError::LanPolicy { .. })
    ));
    assert!(matches!(
        core.start_lan_listener("127.0.0.1".into(), 0, None),
        Err(FolioPulseError::LanPolicy { .. })
    ));

    // DNS hostnames are strictly rejected (no DNS resolution).
    assert!(matches!(
        core.start_lan_listener("localhost".into(), 0, None),
        Err(FolioPulseError::Validation { .. })
    ));
    assert!(matches!(
        core.sync_with_peer("peer-1".into(), "desktop.local".into(), 47832),
        Err(FolioPulseError::Validation { .. })
    ));
    assert!(matches!(
        core.sync_with_peer("peer-1".into(), "192.168.1.42".into(), 0),
        Err(FolioPulseError::Validation { .. })
    ));
    assert!(matches!(
        core.sync_with_peer("peer-1".into(), "1.1.1.1".into(), 47832),
        Err(FolioPulseError::LanPolicy { .. })
    ));

    // Pairing URI carrying public IP is rejected before any network socket is opened.
    let fp = "a".repeat(64);
    let tok = "b".repeat(43);
    let public_uri =
        format!("foliopulse://pair?v=1&id=desk-1&fp={fp}&tok={tok}&port=47832&ips=8.8.8.8&name=D");
    assert!(matches!(
        core.pair_with_qr_payload(public_uri, "Android".into()),
        Err(FolioPulseError::LanPolicy { .. })
    ));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn end_to_end_qr_pairing_bidirectional_sync_listener_and_revocation() {
    let root = temp_sync_dir("e2e");
    let desktop = FolioPulseCore::open_with_policy_for_tests(
        &root.join("desktop.db"),
        &root.join("desktop_keys"),
        LanPolicy::AllowLoopbackForTests,
    )
    .expect("open desktop");
    let mobile = FolioPulseCore::open_with_policy_for_tests(
        &root.join("mobile.db"),
        &root.join("mobile_keys"),
        LanPolicy::AllowLoopbackForTests,
    )
    .expect("open mobile");

    // Seed Desktop with API keys + an ETF holding.
    desktop
        .portfolio_service_for_tests()
        .save_settings(AppSettings {
            eulerpool_api_key: "ep_shared_secret".into(),
            coingecko_api_key: "cg_shared_secret".into(),
            ..Default::default()
        })
        .expect("save desktop keys");
    desktop
        .portfolio_service_for_tests()
        .record_transaction(RecordTransactionRequest {
            asset: sample_etf(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            input_mode: PurchaseInputMode::ByQuantity,
            amount_or_quantity: 10.0,
            manual_unit_price_eur: Some(100.0),
            fee_eur: 0.0,
            notes: "Desktop seed buy".into(),
        })
        .expect("seed desktop buy");

    // Start Desktop LAN server and arm a pairing session with API key sharing.
    let desktop_store = desktop.sync_store_for_tests().clone();
    let (desktop_identity, _) = desktop_store.load_identity().expect("desktop identity");
    let mut desktop_server = LanSyncServer::start(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        0,
        desktop_store.clone(),
        LanPolicy::AllowLoopbackForTests,
    )
    .expect("start desktop server");
    let pairing_session = Arc::new(
        PairingSession::start(
            &desktop_identity,
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            desktop_server.port(),
            true,
            Duration::from_secs(DEFAULT_PAIRING_TTL_SECS),
            LanPolicy::AllowLoopbackForTests,
        )
        .expect("start pairing session"),
    );
    desktop_server.arm_pairing(pairing_session.clone());

    // Mobile pairs via QR URI through the UniFFI facade.
    let pair_outcome = mobile
        .pair_with_qr_payload(pairing_session.qr_uri(), "Pixel 9".into())
        .expect("pair mobile with desktop");
    assert_eq!(pair_outcome.peer_device_id, desktop_identity.device_id);
    assert!(pair_outcome.imported_api_keys);

    let mobile_status = mobile.get_sync_status().expect("mobile status");
    assert_eq!(mobile_status.local_device_name, "Pixel 9");
    assert_eq!(mobile_status.peers.len(), 1);

    // Mobile dashboard settings now contain the transferred API keys.
    let snap_before_sync = mobile
        .get_dashboard_snapshot(FfiTimeframe::All, FfiAllocationMode::Asset)
        .expect("mobile snapshot before sync");
    assert!(snap_before_sync.settings.has_eulerpool_api_key);
    assert!(snap_before_sync.settings.has_coingecko_api_key);
    assert!(snap_before_sync.holdings.is_empty());

    // Mobile syncs with Desktop -> pulls Desktop's ETF + Buy.
    let sync_report = mobile
        .sync_with_peer(
            desktop_identity.device_id.clone(),
            "127.0.0.1".into(),
            desktop_server.port(),
        )
        .expect("mobile sync with desktop");
    assert!(sync_report.pulled.inserted >= 2);

    let snap_after_pull = mobile
        .get_dashboard_snapshot(FfiTimeframe::All, FfiAllocationMode::Asset)
        .expect("mobile snapshot after pull");
    assert_eq!(snap_after_pull.holdings.len(), 1);
    assert!((snap_after_pull.holdings[0].quantity - 10.0).abs() < 1e-9);

    // Mobile logs a new buy + DCA plan offline -> pending count is 4
    // (1 asset + 2 transactions including the pulled Desktop seed buy + 1 DCA plan).
    mobile
        .record_purchase(
            FfiRecordPurchaseInput {
                asset_id: "IE00B4L5Y983".into(),
                date_iso: "2026-12-15".into(),
                input_mode: FfiPurchaseInputMode::ByQuantity,
                amount_or_quantity: 5.0,
                manual_unit_price_eur: Some(105.0),
                fee_eur: 0.0,
                notes: "Mobile offline buy".into(),
            },
            FfiTimeframe::All,
            FfiAllocationMode::Asset,
        )
        .expect("mobile offline purchase");
    mobile
        .portfolio_service_for_tests()
        .save_dca_plan(DcaPlan {
            asset_id: "IE00B4L5Y983".into(),
            enabled: true,
            frequency: DcaFrequency::Monthly,
            day_of_month: 15,
            weekday: 0,
            anchor_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            amount_eur: Some(250.0),
            roll_to_next_business_day: true,
        })
        .expect("mobile offline dca plan");

    let status_with_pending = mobile.get_sync_status().expect("status with pending");
    assert_eq!(status_with_pending.total_pending_local_changes, 4);
    assert_eq!(status_with_pending.peers[0].pending_push_count, 4);

    // Mobile starts foreground LAN listener with callback; Desktop initiates sync toward Mobile.
    let recorded_events = Arc::new(Mutex::new(Vec::new()));
    let listener_info = mobile
        .start_lan_listener(
            "127.0.0.1".into(),
            0,
            Some(Box::new(RecordingListener {
                events: recorded_events.clone(),
            })),
        )
        .expect("start mobile listener");
    assert!(listener_info.port > 0);
    assert_eq!(
        mobile.get_sync_status().unwrap().listener,
        Some(listener_info.clone())
    );

    let (mobile_identity, _) = mobile.sync_store_for_tests().load_identity().unwrap();
    let desktop_ep = LanEndpoint::new(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        listener_info.port,
        LanPolicy::AllowLoopbackForTests,
    )
    .unwrap();
    let reverse_report = core_sync_with_peer(
        desktop_ep,
        &mobile_identity.device_id,
        &desktop_store,
        LanPolicy::AllowLoopbackForTests,
    )
    .expect("desktop syncs from mobile listener");
    assert!(reverse_report.pulled.inserted >= 1);

    // Wait briefly for server handler thread to emit SyncCompleted callback.
    let mut saw_sync_completed = false;
    for _ in 0..40 {
        if recorded_events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, FfiSyncServerEvent::SyncCompleted { .. }))
        {
            saw_sync_completed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(saw_sync_completed, "expected SyncCompleted callback event");

    // Verify Desktop converged to 15.0 total units.
    let desktop_snap = desktop
        .get_dashboard_snapshot(FfiTimeframe::All, FfiAllocationMode::Asset)
        .expect("desktop snapshot after convergence");
    assert!((desktop_snap.holdings[0].quantity - 15.0).abs() < 1e-9);

    // Stop Mobile listener, then revoke and delete Desktop peer.
    mobile.stop_lan_listener().expect("stop listener");
    assert!(mobile.get_sync_status().unwrap().listener.is_none());

    let after_revoke = mobile
        .revoke_peer(desktop_identity.device_id.clone())
        .expect("revoke peer");
    assert!(after_revoke.peers[0].revoked);
    assert!(matches!(
        mobile.sync_with_peer(
            desktop_identity.device_id.clone(),
            "127.0.0.1".into(),
            desktop_server.port(),
        ),
        Err(FolioPulseError::UnauthorizedPeer { .. })
    ));

    let after_delete = mobile
        .delete_peer(desktop_identity.device_id.clone())
        .expect("delete peer");
    assert!(after_delete.peers.is_empty());

    desktop_server.stop();
    let _ = std::fs::remove_dir_all(&root);
}
