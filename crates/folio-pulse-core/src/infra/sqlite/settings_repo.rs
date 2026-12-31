use crate::infra::sqlite::db::SqliteDatabase;
use crate::ports::repository::{AppSettings, RepoError, SettingsRepository};
use crate::sync::secret_cipher::{
    AAD_SETTINGS_COINGECKO_KEY, AAD_SETTINGS_EULERPOOL_KEY, SecretCipher,
};
use rusqlite::params;
use std::collections::HashMap;

const KEY_EULERPOOL: &str = "eulerpool_api_key";
const KEY_COINGECKO: &str = "coingecko_api_key";
const KEY_CACHE_TTL: &str = "cache_ttl_minutes";
const KEY_LAN_SYNC_ENABLED: &str = "lan_sync_enabled";
const KEY_LAN_SYNC_PORT: &str = "lan_sync_port";
const KEY_LAN_SYNC_BIND_IP: &str = "lan_sync_bind_ip";

#[derive(Clone)]
pub struct SqliteSettingsRepo {
    db: SqliteDatabase,
}

impl SqliteSettingsRepo {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }
}

impl SettingsRepository for SqliteSettingsRepo {
    fn load_settings(&self) -> Result<AppSettings, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings")
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut kv = HashMap::new();
        for row in rows {
            let (k, v) = row.map_err(|e| RepoError::Storage(e.to_string()))?;
            kv.insert(k, v);
        }

        let mut settings = AppSettings::default();
        if let Some(v) = kv.get(KEY_EULERPOOL).filter(|v| !v.trim().is_empty()) {
            settings.eulerpool_api_key = self.decode_secret_setting(v, AAD_SETTINGS_EULERPOOL_KEY)?;
        } else if let Ok(env_val) = std::env::var("EULERPOOL_API_KEY") {
            settings.eulerpool_api_key = env_val;
        }

        if let Some(v) = kv.get(KEY_COINGECKO).filter(|v| !v.trim().is_empty()) {
            settings.coingecko_api_key = self.decode_secret_setting(v, AAD_SETTINGS_COINGECKO_KEY)?;
        } else if let Ok(env_val) = std::env::var("COINGECKO_API_KEY") {
            settings.coingecko_api_key = env_val;
        }

        if let Some(ttl_str) = kv.get(KEY_CACHE_TTL)
            && let Ok(ttl) = ttl_str.parse::<u64>()
        {
            settings.cache_ttl_minutes = ttl.max(1);
        }

        if let Some(enabled_str) = kv.get(KEY_LAN_SYNC_ENABLED) {
            settings.lan_sync_enabled = !matches!(
                enabled_str.trim().to_ascii_lowercase().as_str(),
                "false" | "0" | "no"
            );
        }

        if let Some(port_str) = kv.get(KEY_LAN_SYNC_PORT)
            && let Ok(port) = port_str.trim().parse::<u16>()
            && port > 0
        {
            settings.lan_sync_port = port;
        }

        if let Some(bind_ip) = kv.get(KEY_LAN_SYNC_BIND_IP) {
            settings.lan_sync_bind_ip = bind_ip.trim().to_string();
        }

        Ok(settings)
    }

    fn save_settings(&self, settings: &AppSettings) -> Result<(), RepoError> {
        let mut conn = self.db.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let port = if settings.lan_sync_port == 0 {
            crate::sync::DEFAULT_SYNC_PORT
        } else {
            settings.lan_sync_port
        };
        let eulerpool_stored = self.encode_secret_setting(
            settings.eulerpool_api_key.trim(),
            AAD_SETTINGS_EULERPOOL_KEY,
        )?;
        let coingecko_stored = self.encode_secret_setting(
            settings.coingecko_api_key.trim(),
            AAD_SETTINGS_COINGECKO_KEY,
        )?;
        let entries = [
            (KEY_EULERPOOL, eulerpool_stored),
            (KEY_COINGECKO, coingecko_stored),
            (KEY_CACHE_TTL, settings.cache_ttl_minutes.max(1).to_string()),
            (KEY_LAN_SYNC_ENABLED, settings.lan_sync_enabled.to_string()),
            (KEY_LAN_SYNC_PORT, port.to_string()),
            (
                KEY_LAN_SYNC_BIND_IP,
                settings.lan_sync_bind_ip.trim().to_string(),
            ),
        ];
        for (k, v) in entries {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        }
        tx.commit()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }
}

impl SqliteSettingsRepo {
    fn encode_secret_setting(&self, value: &str, aad: &[u8]) -> Result<String, RepoError> {
        if value.is_empty() {
            return Ok(String::new());
        }
        match self.db.secret_cipher() {
            Some(cipher) => cipher.seal_text(aad, value),
            None => Ok(value.to_string()),
        }
    }

    fn decode_secret_setting(&self, stored: &str, aad: &[u8]) -> Result<String, RepoError> {
        if SecretCipher::is_sealed_text(stored) {
            let cipher = self.db.secret_cipher().ok_or_else(|| {
                RepoError::Storage(
                    "encrypted API key in settings requires a secret key".into(),
                )
            })?;
            cipher.unseal_text(aad, stored)
        } else {
            Ok(stored.to_string())
        }
    }
}
