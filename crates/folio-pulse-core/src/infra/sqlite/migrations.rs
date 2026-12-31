use crate::ports::repository::RepoError;
use crate::sync::cert::generate_device_identity;
use crate::sync::hlc::{current_unix_ms, new_uuid_v7, tick_hlc};
use crate::sync::secret_cipher::{
    AAD_SETTINGS_COINGECKO_KEY, AAD_SETTINGS_EULERPOOL_KEY, AAD_SYNC_IDENTITY_KEY, SecretCipher,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

/// Applies strictly additive, non-destructive SQLite schema migrations required for
/// LAN-only bidirectional sync and backfills legacy desktop rows with UUIDv7 + HLCs.
pub fn apply_sync_migrations(
    conn: &mut Connection,
    secret_cipher: Option<&SecretCipher>,
) -> Result<(), RepoError> {
    ensure_column(conn, "assets", "updated_hlc", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "assets", "deleted_hlc", "TEXT")?;
    ensure_column(conn, "assets", "origin_device_id", "TEXT NOT NULL DEFAULT ''")?;

    ensure_column(conn, "transactions", "sync_id", "TEXT")?;
    ensure_column(conn, "transactions", "updated_hlc", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "transactions", "deleted_hlc", "TEXT")?;
    ensure_column(
        conn,
        "transactions",
        "origin_device_id",
        "TEXT NOT NULL DEFAULT ''",
    )?;

    ensure_column(conn, "dca_plans", "updated_hlc", "TEXT NOT NULL DEFAULT ''")?;
    ensure_column(conn, "dca_plans", "deleted_hlc", "TEXT")?;
    ensure_column(
        conn,
        "dca_plans",
        "origin_device_id",
        "TEXT NOT NULL DEFAULT ''",
    )?;

    conn.execute_batch(
        "
        CREATE UNIQUE INDEX IF NOT EXISTS idx_transactions_sync_id
            ON transactions(sync_id);
        CREATE INDEX IF NOT EXISTS idx_assets_hlc
            ON assets(updated_hlc);
        CREATE INDEX IF NOT EXISTS idx_transactions_hlc
            ON transactions(updated_hlc);
        CREATE INDEX IF NOT EXISTS idx_dca_plans_hlc
            ON dca_plans(updated_hlc);

        CREATE TABLE IF NOT EXISTS sync_identity (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            device_id TEXT NOT NULL,
            device_name TEXT NOT NULL,
            cert_der BLOB NOT NULL,
            key_pkcs8_der BLOB NOT NULL,
            cert_sha256 TEXT NOT NULL,
            last_hlc TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS sync_peers (
            peer_device_id TEXT PRIMARY KEY,
            peer_name TEXT NOT NULL,
            cert_sha256 TEXT NOT NULL UNIQUE,
            paired_at TEXT NOT NULL,
            last_sync_at TEXT,
            last_pulled_hlc TEXT NOT NULL DEFAULT '',
            last_pushed_hlc TEXT NOT NULL DEFAULT '',
            last_pulled_price_at TEXT NOT NULL DEFAULT '',
            last_known_ip TEXT,
            last_known_port INTEGER,
            revoked INTEGER NOT NULL DEFAULT 0
        );
        ",
    )
    .map_err(|e| RepoError::Storage(format!("create sync tables/indexes: {e}")))?;

    ensure_column(
        conn,
        "sync_peers",
        "last_pulled_price_at",
        "TEXT NOT NULL DEFAULT ''",
    )?;

    let (device_id, mut last_hlc) = ensure_local_identity(conn, secret_cipher)?;
    if let Some(cipher) = secret_cipher {
        seal_legacy_plaintext_settings(conn, cipher)?;
    }
    backfill_legacy_rows(conn, &device_id, &mut last_hlc)?;
    Ok(())
}

fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), RepoError> {
    let existing = table_columns(conn, table)?;
    if !existing.contains(column) {
        let sql = format!("ALTER TABLE {table} ADD COLUMN {column} {definition}");
        conn.execute(&sql, [])
            .map_err(|e| RepoError::Storage(format!("alter {table} add {column}: {e}")))?;
    }
    Ok(())
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>, RepoError> {
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::Storage(format!("pragma table_info({table}): {e}")))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    let mut cols = HashSet::new();
    for r in rows {
        cols.insert(r.map_err(|e| RepoError::Storage(e.to_string()))?);
    }
    Ok(cols)
}

fn ensure_local_identity(
    conn: &Connection,
    secret_cipher: Option<&SecretCipher>,
) -> Result<(String, String), RepoError> {
    let existing: Option<(String, String, Vec<u8>)> = conn
        .query_row(
            "SELECT device_id, last_hlc, key_pkcs8_der FROM sync_identity WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| RepoError::Storage(format!("read sync_identity: {e}")))?;

    if let Some((device_id, last_hlc, key_blob)) = existing {
        if let Some(cipher) = secret_cipher
            && !SecretCipher::is_sealed_bytes(&key_blob)
        {
            let sealed = cipher.seal_bytes(AAD_SYNC_IDENTITY_KEY, &key_blob)?;
            conn.execute(
                "UPDATE sync_identity SET key_pkcs8_der = ?1 WHERE id = 1",
                params![sealed],
            )
            .map_err(|e| RepoError::Storage(format!("seal existing sync_identity key: {e}")))?;
        }
        return Ok((device_id, last_hlc));
    }

    let identity = generate_device_identity("Folio Pulse")
        .map_err(|e| RepoError::Storage(format!("generate device identity: {e}")))?;
    let stored_key = match secret_cipher {
        Some(cipher) => cipher.seal_bytes(AAD_SYNC_IDENTITY_KEY, &identity.key_pkcs8_der)?,
        None => identity.key_pkcs8_der,
    };
    conn.execute(
        "INSERT INTO sync_identity (id, device_id, device_name, cert_der, key_pkcs8_der, cert_sha256, last_hlc)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, '')",
        params![
            identity.device_id,
            identity.device_name,
            identity.cert_der,
            stored_key,
            identity.cert_sha256,
        ],
    )
    .map_err(|e| RepoError::Storage(format!("insert sync_identity: {e}")))?;

    Ok((identity.device_id, String::new()))
}

fn seal_legacy_plaintext_settings(
    conn: &Connection,
    cipher: &SecretCipher,
) -> Result<(), RepoError> {
    let secret_keys = [
        ("eulerpool_api_key", AAD_SETTINGS_EULERPOOL_KEY),
        ("coingecko_api_key", AAD_SETTINGS_COINGECKO_KEY),
    ];
    for (key, aad) in secret_keys {
        let existing: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| RepoError::Storage(format!("read setting {key}: {e}")))?;
        if let Some(raw) = existing
            && !raw.trim().is_empty()
            && !SecretCipher::is_sealed_text(&raw)
        {
            let sealed = cipher.seal_text(aad, raw.trim())?;
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = ?2",
                params![sealed, key],
            )
            .map_err(|e| RepoError::Storage(format!("seal existing setting {key}: {e}")))?;
        }
    }
    Ok(())
}

fn backfill_legacy_rows(
    conn: &mut Connection,
    device_id: &str,
    last_hlc: &mut String,
) -> Result<(), RepoError> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| RepoError::Storage(format!("begin backfill tx: {e}")))?;

    let mut changed = false;
    let now_ms = current_unix_ms();

    // 1. Backfill assets
    let asset_ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT id FROM assets WHERE updated_hlc = ''")
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        stmt.query_map([], |row| row.get(0))
            .map_err(|e| RepoError::Storage(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RepoError::Storage(e.to_string()))?
    };
    for asset_id in asset_ids {
        let hlc = next_tick(last_hlc, device_id, now_ms)?;
        tx.execute(
            "UPDATE assets SET updated_hlc = ?1, origin_device_id = ?2 WHERE id = ?3",
            params![hlc, device_id, asset_id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        changed = true;
    }

    // 2. Backfill transactions (assign UUIDv7 sync_id + monotonic HLC)
    let tx_rows: Vec<(i64, Option<String>)> = {
        let mut stmt = tx
            .prepare("SELECT id, sync_id FROM transactions WHERE updated_hlc = '' OR sync_id IS NULL")
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| RepoError::Storage(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RepoError::Storage(e.to_string()))?
    };
    for (row_id, existing_sync_id) in tx_rows {
        let hlc = next_tick(last_hlc, device_id, now_ms)?;
        let sync_id = existing_sync_id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| new_uuid_v7(now_ms));
        tx.execute(
            "UPDATE transactions
             SET sync_id = ?1, updated_hlc = ?2, origin_device_id = ?3
             WHERE id = ?4",
            params![sync_id, hlc, device_id, row_id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        changed = true;
    }

    // 3. Backfill DCA plans
    let dca_ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT asset_id FROM dca_plans WHERE updated_hlc = ''")
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        stmt.query_map([], |row| row.get(0))
            .map_err(|e| RepoError::Storage(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RepoError::Storage(e.to_string()))?
    };
    for asset_id in dca_ids {
        let hlc = next_tick(last_hlc, device_id, now_ms)?;
        tx.execute(
            "UPDATE dca_plans SET updated_hlc = ?1, origin_device_id = ?2 WHERE asset_id = ?3",
            params![hlc, device_id, asset_id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        changed = true;
    }

    if changed {
        tx.execute(
            "UPDATE sync_identity SET last_hlc = ?1 WHERE id = 1",
            params![last_hlc.as_str()],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    }

    tx.commit()
        .map_err(|e| RepoError::Storage(format!("commit backfill tx: {e}")))?;
    Ok(())
}

fn next_tick(last_hlc: &mut String, device_id: &str, now_ms: u64) -> Result<String, RepoError> {
    let next = tick_hlc(last_hlc, device_id, now_ms)
        .map_err(|e| RepoError::Storage(format!("hlc tick: {e}")))?;
    *last_hlc = next.clone();
    Ok(next)
}
