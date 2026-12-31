use folio_pulse_core::bootstrap::{open_sqlite_runtime, open_sqlite_runtime_with_secret_key};
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;
use folio_pulse_core::infra::sqlite::settings_repo::SqliteSettingsRepo;
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::ports::repository::{AppSettings, SettingsRepository};
use folio_pulse_core::sync::secret_cipher::{
    AAD_SETTINGS_EULERPOOL_KEY, AAD_SYNC_IDENTITY_KEY, SECRET_KEY_LEN, SecretCipher,
};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn unique_test_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "folio_pulse_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn secret_cipher_round_trips_bytes_and_rejects_wrong_key_aad_or_tampering() {
    let key_a = [0x11u8; SECRET_KEY_LEN];
    let key_b = [0x22u8; SECRET_KEY_LEN];
    let cipher_a = SecretCipher::from_bytes(&key_a).expect("valid 32-byte key");
    let cipher_b = SecretCipher::from_bytes(&key_b).expect("valid 32-byte key");

    assert!(SecretCipher::from_bytes(&[0u8; 16]).is_err());

    let sealed_1 = cipher_a
        .seal_bytes(AAD_SYNC_IDENTITY_KEY, b"super-secret-pkcs8-key")
        .expect("seal");
    let sealed_2 = cipher_a
        .seal_bytes(AAD_SYNC_IDENTITY_KEY, b"super-secret-pkcs8-key")
        .expect("seal second");

    assert!(SecretCipher::is_sealed_bytes(&sealed_1));
    assert!(!SecretCipher::is_sealed_bytes(b"raw-der"));
    // Random 12-byte nonces must produce distinct ciphertexts.
    assert_ne!(sealed_1, sealed_2);

    let unsealed = cipher_a
        .unseal_bytes(AAD_SYNC_IDENTITY_KEY, &sealed_1)
        .expect("unseal");
    assert_eq!(unsealed, b"super-secret-pkcs8-key");

    // Empty byte slice round-trip exercises exact NONCE_LEN + TAG_LEN lower bound.
    let sealed_empty = cipher_a.seal_bytes(AAD_SYNC_IDENTITY_KEY, b"").expect("seal empty");
    assert_eq!(
        cipher_a.unseal_bytes(AAD_SYNC_IDENTITY_KEY, &sealed_empty).expect("unseal empty"),
        b""
    );

    // Wrong key fails closed.
    assert!(cipher_b.unseal_bytes(AAD_SYNC_IDENTITY_KEY, &sealed_1).is_err());
    // Wrong AAD fails closed.
    assert!(cipher_a.unseal_bytes(AAD_SETTINGS_EULERPOOL_KEY, &sealed_1).is_err());
    // Tampered ciphertext fails closed.
    let mut tampered = sealed_1.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    assert!(cipher_a.unseal_bytes(AAD_SYNC_IDENTITY_KEY, &tampered).is_err());
    // Truncated & missing magic fail closed.
    assert!(cipher_a.unseal_bytes(AAD_SYNC_IDENTITY_KEY, b"FPENC1short").is_err());
    assert!(cipher_a.unseal_bytes(AAD_SYNC_IDENTITY_KEY, b"NOTENC123456789012345678901234567890").is_err());
}

#[test]
fn secret_cipher_round_trips_text_and_handles_empty_and_malformed_inputs() {
    let cipher = SecretCipher::from_bytes(&[0x33u8; SECRET_KEY_LEN]).expect("cipher");
    assert_eq!(
        cipher.seal_text(AAD_SETTINGS_EULERPOOL_KEY, "").expect("empty"),
        ""
    );

    let sealed = cipher
        .seal_text(AAD_SETTINGS_EULERPOOL_KEY, "ep_demo_synthetic_key_123")
        .expect("seal text");
    assert!(SecretCipher::is_sealed_text(&sealed));
    assert!(!SecretCipher::is_sealed_text("ep_demo_synthetic_key_123"));
    assert!(!sealed.contains("ep_demo_synthetic_key_123"));

    let unsealed = cipher
        .unseal_text(AAD_SETTINGS_EULERPOOL_KEY, &sealed)
        .expect("unseal text");
    assert_eq!(unsealed, "ep_demo_synthetic_key_123");

    assert!(cipher.unseal_text(AAD_SETTINGS_EULERPOOL_KEY, "plain").is_err());
    assert!(cipher.unseal_text(AAD_SETTINGS_EULERPOOL_KEY, "fpenc1:!!!invalid!!!").is_err());

    // Non-UTF-8 bytes inside a sealed text blob must be rejected cleanly.
    let non_utf8_blob = cipher
        .seal_bytes(AAD_SETTINGS_EULERPOOL_KEY, &[0xFF, 0xFE, 0xFD])
        .expect("seal bytes");
    let encoded = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        &non_utf8_blob[6..],
    );
    assert!(
        cipher
            .unseal_text(AAD_SETTINGS_EULERPOOL_KEY, &format!("fpenc1:{encoded}"))
            .is_err()
    );
}

#[test]
fn sqlite_envelope_sealing_protects_identity_and_api_keys_at_rest_and_migrates_legacy_rows() {
    let tmp_dir = unique_test_dir("secret_cipher");
    let db_path = tmp_dir.join("folio_pulse.db");
    let key_a = [0xA5u8; SECRET_KEY_LEN];
    let key_b = [0x5Au8; SECRET_KEY_LEN];

    // 1. Seed a legacy plaintext database (Desktop style).
    let (original_device_id, original_key_der) = {
        let rt = open_sqlite_runtime(&db_path).expect("open plaintext runtime");
        let (ident, _) = rt.sync_store.load_identity().expect("load plaintext identity");
        let settings = AppSettings {
            eulerpool_api_key: "ep_synthetic_legacy".into(),
            coingecko_api_key: "cg_synthetic_legacy".into(),
            ..AppSettings::default()
        };
        rt.portfolio.save_settings(settings).expect("save plaintext settings");
        (ident.device_id, ident.key_pkcs8_der)
    };

    // 2. Re-open with secret key_a -> legacy identity & API keys are migrated and sealed in place.
    {
        let rt = open_sqlite_runtime_with_secret_key(&db_path, &key_a).expect("open sealed");
        let (ident, _) = rt.sync_store.load_identity().expect("load unsealed identity");
        assert_eq!(ident.device_id, original_device_id);
        assert_eq!(ident.key_pkcs8_der, original_key_der);

        let loaded = SqliteSettingsRepo::new(rt.sync_store.db().clone())
            .load_settings()
            .expect("load settings");
        assert_eq!(loaded.eulerpool_api_key, "ep_synthetic_legacy");
        assert_eq!(loaded.coingecko_api_key, "cg_synthetic_legacy");

        // Saving updated API keys writes sealed ciphertext to disk.
        rt.portfolio
            .save_settings(AppSettings {
                eulerpool_api_key: "ep_synthetic_updated".into(),
                coingecko_api_key: String::new(),
                ..loaded
            })
            .expect("save updated settings");
    }

    // 3. Raw SQLite inspection confirms zero plaintext key material remains on disk.
    {
        let raw_conn = Connection::open(&db_path).expect("raw sqlite open");
        let stored_key: Vec<u8> = raw_conn
            .query_row("SELECT key_pkcs8_der FROM sync_identity WHERE id = 1", [], |r| r.get(0))
            .expect("raw key_pkcs8_der");
        assert!(SecretCipher::is_sealed_bytes(&stored_key));
        assert_ne!(stored_key, original_key_der);

        let stored_ep: String = raw_conn
            .query_row("SELECT value FROM settings WHERE key = 'eulerpool_api_key'", [], |r| r.get(0))
            .expect("raw ep");
        assert!(SecretCipher::is_sealed_text(&stored_ep));
        assert!(!stored_ep.contains("ep_synthetic_updated"));

        let stored_cg: String = raw_conn
            .query_row("SELECT value FROM settings WHERE key = 'coingecko_api_key'", [], |r| r.get(0))
            .expect("raw cg");
        assert_eq!(stored_cg, "");
    }

    // 4. Opening without a key or with wrong key fails closed on both identity and settings.
    {
        let rt_no_key = open_sqlite_runtime(&db_path).expect("open db");
        assert!(rt_no_key.sync_store.load_identity().is_err());

        let db_no_key = SqliteDatabase::open(&db_path).expect("db");
        let settings_no_key = SqliteSettingsRepo::new(db_no_key);
        assert!(settings_no_key.load_settings().is_err());
    }
    assert!(open_sqlite_runtime_with_secret_key(&db_path, &key_b).is_err());

    // 5. Fresh in-memory DB opened with cipher seals newly generated identity immediately.
    let cipher_a = Arc::new(SecretCipher::from_bytes(&key_a).expect("cipher"));
    let mem_db = SqliteDatabase::open_in_memory_with_secret_cipher(Some(cipher_a)).expect("mem");
    let raw_mem_key: Vec<u8> = mem_db
        .lock()
        .expect("lock")
        .query_row("SELECT key_pkcs8_der FROM sync_identity WHERE id = 1", [], |r| r.get(0))
        .expect("raw mem key");
    assert!(SecretCipher::is_sealed_bytes(&raw_mem_key));
    let (mem_ident, _) = SqliteSyncStore::new(mem_db).load_identity().expect("unseal mem");
    assert!(!mem_ident.key_pkcs8_der.is_empty());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
