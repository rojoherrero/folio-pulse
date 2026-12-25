use crate::ports::repository::RepoError;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub struct SqliteDatabase {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteDatabase {
    pub fn open(path: &Path) -> Result<Self, RepoError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RepoError::Storage(format!("create db dir: {e}")))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| RepoError::Storage(format!("open sqlite db: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, RepoError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| RepoError::Storage(format!("open in-memory sqlite: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Connection>, RepoError> {
        self.conn
            .lock()
            .map_err(|_| RepoError::Storage("sqlite mutex poisoned".into()))
    }

    fn init_schema(&self) -> Result<(), RepoError> {
        let conn = self.lock()?;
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
        .map_err(|e| RepoError::Storage(format!("init schema: {e}")))
    }
}

pub fn default_db_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("folio-pulse")
        .join("folio_pulse.db")
}
