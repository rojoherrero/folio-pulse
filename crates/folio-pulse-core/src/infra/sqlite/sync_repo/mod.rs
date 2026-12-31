pub mod apply;
mod apply_prices;
pub mod extract;

use crate::infra::sqlite::db::SqliteDatabase;
use crate::infra::sqlite::settings_repo::SqliteSettingsRepo;
use crate::ports::repository::{AppSettings, RepoError, SettingsRepository};
use crate::sync::SyncError;
use crate::sync::cert::{DeviceIdentity, sanitize_device_name};
use crate::sync::hlc::{current_unix_ms, receive_hlc};
use crate::sync::protocol::OptionalApiKeys;
use crate::sync::secret_cipher::{AAD_SYNC_IDENTITY_KEY, SecretCipher};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPeerRecord {
    pub peer_device_id: String,
    pub peer_name: String,
    pub cert_sha256: String,
    pub paired_at: String,
    pub last_sync_at: Option<String>,
    pub last_pulled_hlc: String,
    pub last_pushed_hlc: String,
    pub last_pulled_price_at: String,
    pub last_known_ip: Option<String>,
    pub last_known_port: Option<u16>,
    pub revoked: bool,
}

#[derive(Clone)]
pub struct SqliteSyncStore {
    db: SqliteDatabase,
}

impl SqliteSyncStore {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }

    pub fn db(&self) -> &SqliteDatabase {
        &self.db
    }

    pub fn load_identity(&self) -> Result<(DeviceIdentity, String), RepoError> {
        let conn = self.db.lock()?;
        let (device_id, device_name, cert_der, stored_key, cert_sha256, last_hlc): (
            String,
            String,
            Vec<u8>,
            Vec<u8>,
            String,
            String,
        ) = conn
            .query_row(
                "SELECT device_id, device_name, cert_der, key_pkcs8_der, cert_sha256, last_hlc
                 FROM sync_identity
                 WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .map_err(|e| RepoError::Storage(format!("load sync_identity: {e}")))?;

        let key_pkcs8_der = if SecretCipher::is_sealed_bytes(&stored_key) {
            let cipher = self.db.secret_cipher().ok_or_else(|| {
                RepoError::Storage(
                    "sync_identity private key is sealed and requires a secret key".into(),
                )
            })?;
            cipher.unseal_bytes(AAD_SYNC_IDENTITY_KEY, &stored_key)?
        } else {
            stored_key
        };

        Ok((
            DeviceIdentity {
                device_id,
                device_name,
                cert_der,
                key_pkcs8_der,
                cert_sha256,
            },
            last_hlc,
        ))
    }

    pub fn set_device_name(&self, name: &str) -> Result<(), RepoError> {
        let clean = sanitize_device_name(name);
        let conn = self.db.lock()?;
        conn.execute(
            "UPDATE sync_identity SET device_name = ?1 WHERE id = 1",
            params![clean],
        )
        .map_err(|e| RepoError::Storage(format!("update device_name: {e}")))?;
        Ok(())
    }

    pub fn advance_hlc_from_remote(&self, remote_hlc: &str) -> Result<String, SyncError> {
        if remote_hlc.is_empty() {
            return Ok(self.load_identity()?.1);
        }
        let conn = self.db.lock()?;
        let (device_id, last_hlc): (String, String) = conn
            .query_row(
                "SELECT device_id, last_hlc FROM sync_identity WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let merged = receive_hlc(&last_hlc, remote_hlc, &device_id, current_unix_ms())?;
        conn.execute(
            "UPDATE sync_identity SET last_hlc = ?1 WHERE id = 1",
            params![&merged],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(merged)
    }

    pub fn upsert_peer(
        &self,
        peer_device_id: &str,
        peer_name: &str,
        cert_sha256: &str,
        last_known_ip: Option<&str>,
        last_known_port: Option<u16>,
    ) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO sync_peers (
                 peer_device_id, peer_name, cert_sha256, paired_at,
                 last_known_ip, last_known_port, revoked
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
             ON CONFLICT(peer_device_id) DO UPDATE SET
                 peer_name = excluded.peer_name,
                 cert_sha256 = excluded.cert_sha256,
                 last_known_ip = COALESCE(excluded.last_known_ip, sync_peers.last_known_ip),
                 last_known_port = COALESCE(excluded.last_known_port, sync_peers.last_known_port),
                 revoked = 0",
            params![
                peer_device_id,
                sanitize_device_name(peer_name),
                cert_sha256.to_ascii_lowercase(),
                now,
                last_known_ip,
                last_known_port.map(i64::from),
            ],
        )
        .map_err(|e| RepoError::Storage(format!("upsert sync_peer: {e}")))?;
        Ok(())
    }

    pub fn get_peer(&self, peer_device_id: &str) -> Result<Option<SyncPeerRecord>, RepoError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT peer_device_id, peer_name, cert_sha256, paired_at, last_sync_at,
                    last_pulled_hlc, last_pushed_hlc, last_pulled_price_at, last_known_ip,
                    last_known_port, revoked
             FROM sync_peers
             WHERE peer_device_id = ?1",
            params![peer_device_id],
            row_to_peer,
        )
        .optional()
        .map_err(|e| RepoError::Storage(format!("get sync_peer: {e}")))
    }

    pub fn get_peer_by_fingerprint(
        &self,
        cert_sha256: &str,
    ) -> Result<Option<SyncPeerRecord>, RepoError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT peer_device_id, peer_name, cert_sha256, paired_at, last_sync_at,
                    last_pulled_hlc, last_pushed_hlc, last_pulled_price_at, last_known_ip,
                    last_known_port, revoked
             FROM sync_peers
             WHERE cert_sha256 = ?1",
            params![cert_sha256.to_ascii_lowercase()],
            row_to_peer,
        )
        .optional()
        .map_err(|e| RepoError::Storage(format!("get sync_peer by fp: {e}")))
    }

    pub fn list_peers(&self) -> Result<Vec<SyncPeerRecord>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT peer_device_id, peer_name, cert_sha256, paired_at, last_sync_at,
                        last_pulled_hlc, last_pushed_hlc, last_pulled_price_at, last_known_ip,
                        last_known_port, revoked
                 FROM sync_peers
                 ORDER BY paired_at DESC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], row_to_peer)
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| RepoError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn active_peer_fingerprints(&self) -> Result<HashSet<String>, RepoError> {
        let peers = self.list_peers()?;
        Ok(peers
            .into_iter()
            .filter(|p| !p.revoked)
            .map(|p| p.cert_sha256)
            .collect())
    }

    pub fn revoke_peer(&self, peer_device_id: &str) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute(
            "UPDATE sync_peers SET revoked = 1 WHERE peer_device_id = ?1",
            params![peer_device_id],
        )
        .map_err(|e| RepoError::Storage(format!("revoke peer: {e}")))?;
        Ok(())
    }

    pub fn delete_peer(&self, peer_device_id: &str) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute(
            "DELETE FROM sync_peers WHERE peer_device_id = ?1",
            params![peer_device_id],
        )
        .map_err(|e| RepoError::Storage(format!("delete peer: {e}")))?;
        Ok(())
    }

    pub fn update_peer_cursors(
        &self,
        peer_device_id: &str,
        last_pulled_hlc: &str,
        last_pushed_hlc: &str,
        last_pulled_price_at: Option<&str>,
        last_known_ip: Option<&str>,
        last_known_port: Option<u16>,
    ) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        let now = Utc::now().to_rfc3339();
        let price_cursor = last_pulled_price_at.unwrap_or("");
        conn.execute(
            "UPDATE sync_peers
             SET last_sync_at = ?1,
                 last_pulled_hlc = CASE WHEN ?2 > last_pulled_hlc THEN ?2 ELSE last_pulled_hlc END,
                 last_pushed_hlc = CASE WHEN ?3 > last_pushed_hlc THEN ?3 ELSE last_pushed_hlc END,
                 last_pulled_price_at = CASE WHEN ?4 > last_pulled_price_at THEN ?4 ELSE last_pulled_price_at END,
                 last_known_ip = COALESCE(?5, last_known_ip),
                 last_known_port = COALESCE(?6, last_known_port)
             WHERE peer_device_id = ?7",
            params![
                now,
                last_pulled_hlc,
                last_pushed_hlc,
                price_cursor,
                last_known_ip,
                last_known_port.map(i64::from),
                peer_device_id,
            ],
        )
        .map_err(|e| RepoError::Storage(format!("update peer cursors: {e}")))?;
        Ok(())
    }

    pub fn export_api_keys_for_pairing(&self) -> Result<OptionalApiKeys, RepoError> {
        let settings = SqliteSettingsRepo::new(self.db.clone()).load_settings()?;
        Ok(OptionalApiKeys {
            eulerpool_api_key: settings.eulerpool_api_key,
            coingecko_api_key: settings.coingecko_api_key,
        })
    }

    pub fn import_api_keys_from_pairing(&self, keys: &OptionalApiKeys) -> Result<(), RepoError> {
        let repo = SqliteSettingsRepo::new(self.db.clone());
        let mut settings: AppSettings = repo.load_settings().unwrap_or_default();
        if !keys.eulerpool_api_key.trim().is_empty() {
            settings.eulerpool_api_key = keys.eulerpool_api_key.clone();
        }
        if !keys.coingecko_api_key.trim().is_empty() {
            settings.coingecko_api_key = keys.coingecko_api_key.clone();
        }
        repo.save_settings(&settings)
    }
}

fn row_to_peer(row: &rusqlite::Row<'_>) -> rusqlite::Result<SyncPeerRecord> {
    let port_i64: Option<i64> = row.get(9)?;
    let revoked_i64: i64 = row.get(10)?;
    Ok(SyncPeerRecord {
        peer_device_id: row.get(0)?,
        peer_name: row.get(1)?,
        cert_sha256: row.get(2)?,
        paired_at: row.get(3)?,
        last_sync_at: row.get(4)?,
        last_pulled_hlc: row.get(5)?,
        last_pushed_hlc: row.get(6)?,
        last_pulled_price_at: row.get(7)?,
        last_known_ip: row.get(8)?,
        last_known_port: port_i64.and_then(|p| u16::try_from(p).ok()),
        revoked: revoked_i64 != 0,
    })
}
