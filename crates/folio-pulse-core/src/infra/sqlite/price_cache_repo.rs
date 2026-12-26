use crate::domain::quote::{PricePoint, Quote};
use crate::infra::sqlite::db::SqliteDatabase;
use crate::ports::repository::{PriceCacheRepository, RepoError};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;

#[derive(Clone)]
pub struct SqlitePriceCacheRepo {
    db: SqliteDatabase,
}

impl SqlitePriceCacheRepo {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }
}

impl PriceCacheRepository for SqlitePriceCacheRepo {
    fn get_all_quotes(&self) -> Result<HashMap<String, Quote>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT asset_id, price_eur, prev_close_eur, change_24h_pct, fetched_at
                 FROM quote_cache",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], row_to_quote)
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut map = HashMap::new();
        for row in rows {
            let quote = row.map_err(|e| RepoError::Storage(e.to_string()))?;
            map.insert(quote.asset_id.clone(), quote);
        }
        Ok(map)
    }

    fn get_quote(&self, asset_id: &str) -> Result<Option<Quote>, RepoError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT asset_id, price_eur, prev_close_eur, change_24h_pct, fetched_at
             FROM quote_cache
             WHERE asset_id = ?1",
            params![asset_id],
            row_to_quote,
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))
    }

    fn upsert_quote(&self, quote: &Quote) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO quote_cache (asset_id, price_eur, prev_close_eur, change_24h_pct, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(asset_id) DO UPDATE SET
                 price_eur = excluded.price_eur,
                 prev_close_eur = excluded.prev_close_eur,
                 change_24h_pct = excluded.change_24h_pct,
                 fetched_at = excluded.fetched_at",
            params![
                quote.asset_id,
                quote.price_eur,
                quote.prev_close_eur,
                quote.change_24h_pct,
                quote.fetched_at.to_rfc3339(),
            ],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }

    fn get_all_histories(&self) -> Result<HashMap<String, Vec<PricePoint>>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT asset_id, date, price_eur
                 FROM price_history
                 ORDER BY asset_id ASC, date ASC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                let asset_id: String = row.get(0)?;
                let date_str: String = row.get(1)?;
                let price_eur: f64 = row.get(2)?;
                let date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d").map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                Ok((asset_id, PricePoint { date, price_eur }))
            })
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut map: HashMap<String, Vec<PricePoint>> = HashMap::new();
        for row in rows {
            let (asset_id, point) = row.map_err(|e| RepoError::Storage(e.to_string()))?;
            map.entry(asset_id).or_default().push(point);
        }
        Ok(map)
    }

    fn get_history(&self, asset_id: &str) -> Result<Vec<PricePoint>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT date, price_eur
                 FROM price_history
                 WHERE asset_id = ?1
                 ORDER BY date ASC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![asset_id], |row| {
                let date_str: String = row.get(0)?;
                let price_eur: f64 = row.get(1)?;
                let date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d").map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                Ok(PricePoint { date, price_eur })
            })
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut points = Vec::new();
        for row in rows {
            points.push(row.map_err(|e| RepoError::Storage(e.to_string()))?);
        }
        Ok(points)
    }

    fn upsert_history(&self, asset_id: &str, points: &[PricePoint]) -> Result<(), RepoError> {
        if points.is_empty() {
            return Ok(());
        }
        let mut conn = self.db.lock()?;
        let tx = conn
            .transaction()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        let now = Utc::now().to_rfc3339();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO price_history (asset_id, date, price_eur, fetched_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(asset_id, date) DO UPDATE SET
                         price_eur = excluded.price_eur,
                         fetched_at = excluded.fetched_at",
                )
                .map_err(|e| RepoError::Storage(e.to_string()))?;
            for p in points {
                stmt.execute(params![
                    asset_id,
                    p.date.format("%Y-%m-%d").to_string(),
                    p.price_eur,
                    &now,
                ])
                .map_err(|e| RepoError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn row_to_quote(row: &rusqlite::Row<'_>) -> rusqlite::Result<Quote> {
    let fetched_str: String = row.get(4)?;
    let fetched_at = DateTime::parse_from_rfc3339(&fetched_str)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    Ok(Quote {
        asset_id: row.get(0)?,
        price_eur: row.get(1)?,
        prev_close_eur: row.get(2)?,
        change_24h_pct: row.get(3)?,
        fetched_at,
    })
}
