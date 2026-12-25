use crate::domain::asset::{Asset, AssetType};
use crate::infra::sqlite::db::SqliteDatabase;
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
             WHERE id = ?1",
            params![id],
            row_to_asset,
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))
    }

    fn upsert_asset(&self, asset: &Asset) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO assets (id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 isin = excluded.isin,
                 ticker = excluded.ticker,
                 exchange = excluded.exchange,
                 coingecko_id = excluded.coingecko_id,
                 asset_type = excluded.asset_type,
                 category = excluded.category,
                 ter_pct = excluded.ter_pct",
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
            ],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_asset(&self, id: &str) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM assets WHERE id = ?1", params![id])
            .map_err(|e| RepoError::Storage(e.to_string()))?;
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
