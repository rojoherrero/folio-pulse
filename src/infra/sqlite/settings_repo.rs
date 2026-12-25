use crate::infra::sqlite::db::SqliteDatabase;
use crate::ports::repository::{AppSettings, RepoError, SettingsRepository};
use rusqlite::params;
use std::collections::HashMap;

const KEY_EULERPOOL: &str = "eulerpool_api_key";
const KEY_COINGECKO: &str = "coingecko_api_key";
const KEY_CACHE_TTL: &str = "cache_ttl_minutes";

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
            settings.eulerpool_api_key = v.clone();
        } else if let Ok(env_val) = std::env::var("EULERPOOL_API_KEY") {
            settings.eulerpool_api_key = env_val;
        }

        if let Some(v) = kv.get(KEY_COINGECKO).filter(|v| !v.trim().is_empty()) {
            settings.coingecko_api_key = v.clone();
        } else if let Ok(env_val) = std::env::var("COINGECKO_API_KEY") {
            settings.coingecko_api_key = env_val;
        }

        if let Some(ttl_str) = kv.get(KEY_CACHE_TTL)
            && let Ok(ttl) = ttl_str.parse::<u64>()
        {
            settings.cache_ttl_minutes = ttl.max(1);
        }

        Ok(settings)
    }

    fn save_settings(&self, settings: &AppSettings) -> Result<(), RepoError> {
        let mut conn = self.db.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let entries = [
            (KEY_EULERPOOL, settings.eulerpool_api_key.trim().to_string()),
            (KEY_COINGECKO, settings.coingecko_api_key.trim().to_string()),
            (KEY_CACHE_TTL, settings.cache_ttl_minutes.max(1).to_string()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset::{Asset, AssetType};
    use crate::domain::quote::{PricePoint, Quote};
    use crate::domain::transaction::{NewTransaction, TransactionKind};
    use crate::infra::sqlite::asset_repo::SqliteAssetRepo;
    use crate::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
    use crate::infra::sqlite::transaction_repo::SqliteTransactionRepo;
    use crate::ports::repository::{AssetRepository, PriceCacheRepository, TransactionRepository};
    use chrono::{NaiveDate, Utc};

    #[test]
    fn sqlite_repositories_roundtrip() {
        let db = SqliteDatabase::open_in_memory().unwrap();
        let asset_repo = SqliteAssetRepo::new(db.clone());
        let tx_repo = SqliteTransactionRepo::new(db.clone());
        let cache_repo = SqlitePriceCacheRepo::new(db.clone());
        let settings_repo = SqliteSettingsRepo::new(db);

        let asset = Asset {
            id: "IE00B4L5Y983".into(),
            name: "iShares Core MSCI World UCITS ETF".into(),
            isin: Some("IE00B4L5Y983".into()),
            ticker: "EUNL".into(),
            exchange: "XETRA".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "Global Equity".into(),
            ter_pct: Some(0.20),
        };
        asset_repo.upsert_asset(&asset).unwrap();
        assert_eq!(asset_repo.get_asset("IE00B4L5Y983").unwrap(), Some(asset.clone()));

        let date = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let saved_tx = tx_repo
            .insert_transaction(&NewTransaction {
                asset_id: asset.id.clone(),
                kind: TransactionKind::Buy,
                date,
                quantity: 5.0,
                unit_price_eur: 100.0,
                fee_eur: 1.5,
                notes: "Initial buy".into(),
            })
            .unwrap();
        assert_eq!(tx_repo.list_transactions().unwrap().len(), 1);
        assert_eq!(saved_tx.asset_id, "IE00B4L5Y983");

        cache_repo
            .upsert_quote(&Quote {
                asset_id: asset.id.clone(),
                price_eur: 105.0,
                prev_close_eur: Some(104.0),
                change_24h_pct: None,
                fetched_at: Utc::now(),
            })
            .unwrap();
        assert!(cache_repo.get_quote(&asset.id).unwrap().is_some());

        cache_repo
            .upsert_history(
                &asset.id,
                &[PricePoint {
                    date,
                    price_eur: 100.0,
                }],
            )
            .unwrap();
        assert_eq!(cache_repo.get_history(&asset.id).unwrap().len(), 1);

        let settings = AppSettings {
            eulerpool_api_key: "ep_test_123".into(),
            coingecko_api_key: "cg_test_456".into(),
            cache_ttl_minutes: 240,
        };
        settings_repo.save_settings(&settings).unwrap();
        assert_eq!(settings_repo.load_settings().unwrap(), settings);
    }
}
