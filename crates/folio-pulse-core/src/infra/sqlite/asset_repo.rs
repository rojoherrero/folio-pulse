use crate::domain::asset::{Asset, AssetType};
use crate::infra::sqlite::db::{SqliteDatabase, next_hlc_locked};
use crate::ports::repository::{AssetRepository, RepoError};
use rusqlite::{OptionalExtension, params};

#[derive(Clone)]
pub struct SqliteAssetRepo {
    db: SqliteDatabase,
}

impl SqliteAssetRepo {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }
}

impl AssetRepository for SqliteAssetRepo {
    fn list_assets(&self) -> Result<Vec<Asset>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct
                 FROM assets
                 WHERE deleted_hlc IS NULL
                 ORDER BY name COLLATE NOCASE ASC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], row_to_asset)
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut assets = Vec::new();
        for row in rows {
            assets.push(row.map_err(|e| RepoError::Storage(e.to_string()))?);
        }
        Ok(assets)
    }

    fn get_asset(&self, id: &str) -> Result<Option<Asset>, RepoError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct
             FROM assets
             WHERE id = ?1 AND deleted_hlc IS NULL",
            params![id],
            row_to_asset,
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))
    }

    fn upsert_asset(&self, asset: &Asset) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        let (device_id, hlc) = next_hlc_locked(&conn)?;
        conn.execute(
            "INSERT INTO assets (
                 id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct,
                 updated_hlc, deleted_hlc, origin_device_id
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 isin = excluded.isin,
                 ticker = excluded.ticker,
                 exchange = excluded.exchange,
                 coingecko_id = excluded.coingecko_id,
                 asset_type = excluded.asset_type,
                 category = excluded.category,
                 ter_pct = excluded.ter_pct,
                 updated_hlc = excluded.updated_hlc,
                 deleted_hlc = NULL,
                 origin_device_id = excluded.origin_device_id",
            params![
                asset.id,
                asset.name,
                asset.isin,
                asset.ticker,
                asset.exchange,
                asset.coingecko_id,
                asset.asset_type.as_str(),
                asset.category,
                asset.ter_pct,
                hlc,
                device_id,
            ],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_asset(&self, id: &str) -> Result<(), RepoError> {
        let mut conn = self.db.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let (device_id, hlc) = next_hlc_locked(&tx)?;

        tx.execute(
            "UPDATE assets
             SET deleted_hlc = ?1, updated_hlc = ?1, origin_device_id = ?2
             WHERE id = ?3 AND deleted_hlc IS NULL",
            params![&hlc, &device_id, id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;

        // Propagate soft-deletes to child transactions and DCA plans so peers converge cleanly.
        tx.execute(
            "UPDATE transactions
             SET deleted_hlc = ?1, updated_hlc = ?1, origin_device_id = ?2
             WHERE asset_id = ?3 AND deleted_hlc IS NULL",
            params![&hlc, &device_id, id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;

        tx.execute(
            "UPDATE dca_plans
             SET deleted_hlc = ?1, updated_hlc = ?1, origin_device_id = ?2
             WHERE asset_id = ?3 AND deleted_hlc IS NULL",
            params![&hlc, &device_id, id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;

        tx.commit().map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn row_to_asset(row: &rusqlite::Row<'_>) -> rusqlite::Result<Asset> {
    let type_str: String = row.get(6)?;
    Ok(Asset {
        id: row.get(0)?,
        name: row.get(1)?,
        isin: row.get(2)?,
        ticker: row.get(3)?,
        exchange: row.get(4)?,
        coingecko_id: row.get(5)?,
        asset_type: AssetType::from_db_str(&type_str),
        category: row.get(7)?,
        ter_pct: row.get(8)?,
    })
}
