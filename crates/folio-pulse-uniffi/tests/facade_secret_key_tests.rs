use folio_pulse_core::sync::secret_cipher::{SECRET_KEY_LEN, SecretCipher};
use folio_pulse_uniffi::FolioPulseCore;
use folio_pulse_uniffi::dto::{FfiAllocationMode, FfiAppSettings, FfiTimeframe};
use folio_pulse_uniffi::error::FolioPulseError;
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

fn unique_test_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "folio_pulse_ffi_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn open_with_secret_key_seals_identity_and_settings_and_fails_closed_on_wrong_key() {
    let tmp_dir = unique_test_dir("sealed_core");
    let db_path = tmp_dir.join("android_sealed.db");
    let key_dir = tmp_dir.join("keys");
    let key_a = vec![0x42u8; SECRET_KEY_LEN];
    let key_b = vec![0x24u8; SECRET_KEY_LEN];

    // Invalid key length must return FolioPulseError::Validation.
    let err = FolioPulseCore::open_with_secret_key(
        db_path.to_string_lossy().into_owned(),
        key_dir.to_string_lossy().into_owned(),
        vec![1, 2, 3],
    )
    .err()
    .expect("short key must fail");
    assert!(matches!(err, FolioPulseError::Validation { .. }));

    let device_id = {
        let core = FolioPulseCore::open_with_secret_key(
            db_path.to_string_lossy().into_owned(),
            key_dir.to_string_lossy().into_owned(),
            key_a.clone(),
        )
        .expect("open sealed core");

        let status = core.get_sync_status().expect("sync status");
        assert!(!status.local_device_id.is_empty());

        let saved = core
            .save_settings(FfiAppSettings {
                eulerpool_api_key: "ep_ffi_sealed_demo".into(),
                coingecko_api_key: "cg_ffi_sealed_demo".into(),
                has_eulerpool_api_key: true,
                has_coingecko_api_key: true,
                cache_ttl_minutes: 30,
                lan_sync_enabled: true,
                lan_sync_port: 47832,
                lan_sync_bind_ip: String::new(),
            })
            .expect("save settings");
        assert!(saved.has_eulerpool_api_key);
        assert!(saved.has_coingecko_api_key);
        status.local_device_id
    };

    // Inspect raw SQLite bytes to verify ciphertext at rest.
    {
        let raw_conn = Connection::open(&db_path).expect("raw sqlite");
        let raw_key: Vec<u8> = raw_conn
            .query_row("SELECT key_pkcs8_der FROM sync_identity WHERE id = 1", [], |r| r.get(0))
            .expect("raw key");
        assert!(SecretCipher::is_sealed_bytes(&raw_key));

        let raw_ep: String = raw_conn
            .query_row("SELECT value FROM settings WHERE key = 'eulerpool_api_key'", [], |r| r.get(0))
            .expect("raw ep");
        assert!(SecretCipher::is_sealed_text(&raw_ep));
        assert!(!raw_ep.contains("ep_ffi_sealed_demo"));
    }

    // Wrong key fails closed on open.
    assert!(
        FolioPulseCore::open_with_secret_key(
            db_path.to_string_lossy().into_owned(),
            key_dir.to_string_lossy().into_owned(),
            key_b,
        )
        .is_err()
    );

    // Unsealed open() also fails closed because identity key is sealed.
    assert!(
        FolioPulseCore::open(
            db_path.to_string_lossy().into_owned(),
            key_dir.to_string_lossy().into_owned(),
        )
        .is_err()
    );

    // Correct key re-opens cleanly and returns the same identity & decrypted settings.
    let reopened = FolioPulseCore::open_with_secret_key(
        db_path.to_string_lossy().into_owned(),
        key_dir.to_string_lossy().into_owned(),
        key_a,
    )
    .expect("reopen with matching key");
    assert_eq!(reopened.get_sync_status().expect("status").local_device_id, device_id);
    let snap = reopened
        .get_dashboard_snapshot(FfiTimeframe::All, FfiAllocationMode::Asset)
        .expect("snapshot");
    assert_eq!(snap.settings.eulerpool_api_key, "ep_ffi_sealed_demo");
    assert_eq!(snap.settings.coingecko_api_key, "cg_ffi_sealed_demo");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
