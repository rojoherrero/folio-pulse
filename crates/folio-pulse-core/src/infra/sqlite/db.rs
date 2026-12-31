use crate::infra::sqlite::migrations::apply_sync_migrations;
use crate::ports::repository::RepoError;
use crate::sync::hlc::{current_unix_ms, tick_hlc};
use crate::sync::secret_cipher::SecretCipher;
use rusqlite::{Connection, params};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub struct SqliteDatabase {
    conn: Arc<Mutex<Connection>>,
    secret_cipher: Option<Arc<SecretCipher>>,
}

impl SqliteDatabase {
    pub fn open(path: &Path) -> Result<Self, RepoError> {
        Self::open_with_secret_cipher(path, None)
    }

    pub fn open_with_secret_cipher(
        path: &Path,
        secret_cipher: Option<Arc<SecretCipher>>,
    ) -> Result<Self, RepoError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RepoError::Storage(format!("create db dir: {e}")))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| RepoError::Storage(format!("open sqlite db: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            secret_cipher,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, RepoError> {
        Self::open_in_memory_with_secret_cipher(None)
    }

    pub fn open_in_memory_with_secret_cipher(
        secret_cipher: Option<Arc<SecretCipher>>,
    ) -> Result<Self, RepoError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| RepoError::Storage(format!("open in-memory sqlite: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            secret_cipher,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn secret_cipher(&self) -> Option<&Arc<SecretCipher>> {
        self.secret_cipher.as_ref()
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Connection>, RepoError> {
        self.conn
            .lock()
            .map_err(|_| RepoError::Storage("sqlite mutex poisoned".into()))
    }

    fn init_schema(&self) -> Result<(), RepoError> {
        let mut conn = self.lock()?;
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            PRAGMA journal_mode = WAL;

            CREATE TABLE IF NOT EXISTS assets (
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

            CREATE TABLE IF NOT EXISTS transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                date TEXT NOT NULL,
                quantity REAL NOT NULL,
                unit_price_eur REAL NOT NULL,
                fee_eur REAL NOT NULL DEFAULT 0.0,
                notes TEXT NOT NULL DEFAULT ''
            );

            CREATE INDEX IF NOT EXISTS idx_transactions_date
                ON transactions(date, id);

            CREATE TABLE IF NOT EXISTS price_history (
                asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
                date TEXT NOT NULL,
                price_eur REAL NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (asset_id, date)
            );

            CREATE TABLE IF NOT EXISTS quote_cache (
                asset_id TEXT PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
                price_eur REAL NOT NULL,
                prev_close_eur REAL,
                change_24h_pct REAL,
                fetched_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS dca_plans (
                asset_id TEXT PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
                enabled INTEGER NOT NULL DEFAULT 1,
                frequency TEXT NOT NULL DEFAULT 'MONTHLY',
                day_of_month INTEGER NOT NULL DEFAULT 1,
                weekday INTEGER NOT NULL DEFAULT 0,
                anchor_date TEXT NOT NULL,
                amount_eur REAL,
                roll_to_next_business_day INTEGER NOT NULL DEFAULT 1
            );
            ",
        )
        .map_err(|e| RepoError::Storage(format!("init schema: {e}")))?;

        apply_sync_migrations(&mut conn, self.secret_cipher.as_deref())
    }
}

/// Advances and persists the local HLC on an already-locked SQLite connection,
/// returning `(local_device_id, new_hlc)`.
pub fn next_hlc_locked(conn: &Connection) -> Result<(String, String), RepoError> {
    let (device_id, last_hlc): (String, String) = conn
        .query_row(
            "SELECT device_id, last_hlc FROM sync_identity WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| RepoError::Storage(format!("load sync_identity for HLC tick: {e}")))?;

    let new_hlc = tick_hlc(&last_hlc, &device_id, current_unix_ms())
        .map_err(|e| RepoError::Storage(format!("tick HLC: {e}")))?;

    conn.execute(
        "UPDATE sync_identity SET last_hlc = ?1 WHERE id = 1",
        params![&new_hlc],
    )
    .map_err(|e| RepoError::Storage(format!("persist HLC: {e}")))?;

    Ok((device_id, new_hlc))
}
