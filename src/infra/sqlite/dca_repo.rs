use crate::domain::dca::{DcaFrequency, DcaPlan};
use crate::infra::sqlite::db::SqliteDatabase;
use crate::ports::repository::{DcaPlanRepository, RepoError};
use chrono::NaiveDate;
use rusqlite::params;

#[derive(Clone)]
pub struct SqliteDcaPlanRepo {
    db: SqliteDatabase,
}

impl SqliteDcaPlanRepo {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }
}

impl DcaPlanRepository for SqliteDcaPlanRepo {
    fn list_dca_plans(&self) -> Result<Vec<DcaPlan>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT asset_id, enabled, frequency, day_of_month, weekday, anchor_date, amount_eur, roll_to_next_business_day
                 FROM dca_plans
                 ORDER BY asset_id ASC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                let enabled_int: i64 = row.get(1)?;
                let freq_str: String = row.get(2)?;
                let dom_int: i64 = row.get(3)?;
                let wd_int: i64 = row.get(4)?;
                let anchor_str: String = row.get(5)?;
                let roll_int: i64 = row.get(7)?;
                let anchor_date =
                    NaiveDate::parse_from_str(&anchor_str, "%Y-%m-%d").map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            5,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                    })?;

                Ok(DcaPlan {
                    asset_id: row.get(0)?,
                    enabled: enabled_int != 0,
                    frequency: DcaFrequency::from_db_str(&freq_str),
                    day_of_month: dom_int.clamp(1, 31) as u8,
                    weekday: wd_int.clamp(0, 6) as u8,
                    anchor_date,
                    amount_eur: row.get(6)?,
                    roll_to_next_business_day: roll_int != 0,
                })
            })
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut plans = Vec::new();
        for row in rows {
            plans.push(row.map_err(|e| RepoError::Storage(e.to_string()))?);
        }
        Ok(plans)
    }

    fn upsert_dca_plan(&self, plan: &DcaPlan) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO dca_plans (asset_id, enabled, frequency, day_of_month, weekday, anchor_date, amount_eur, roll_to_next_business_day)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(asset_id) DO UPDATE SET
                 enabled = excluded.enabled,
                 frequency = excluded.frequency,
                 day_of_month = excluded.day_of_month,
                 weekday = excluded.weekday,
                 anchor_date = excluded.anchor_date,
                 amount_eur = excluded.amount_eur,
                 roll_to_next_business_day = excluded.roll_to_next_business_day",
            params![
                plan.asset_id,
                if plan.enabled { 1_i64 } else { 0_i64 },
                plan.frequency.as_db_str(),
                plan.day_of_month as i64,
                plan.weekday as i64,
                plan.anchor_date.format("%Y-%m-%d").to_string(),
                plan.amount_eur,
                if plan.roll_to_next_business_day {
                    1_i64
                } else {
                    0_i64
                },
            ],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_dca_plan(&self, asset_id: &str) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM dca_plans WHERE asset_id = ?1", params![asset_id])
            .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset::{Asset, AssetType};
    use crate::infra::sqlite::asset_repo::SqliteAssetRepo;
    use crate::ports::repository::AssetRepository;

    #[test]
    fn sqlite_dca_plan_repo_crud_roundtrip() {
        let db = SqliteDatabase::open_in_memory().unwrap();
        let asset_repo = SqliteAssetRepo::new(db.clone());
        let dca_repo = SqliteDcaPlanRepo::new(db);

        asset_repo
            .upsert_asset(&Asset {
                id: "BTC".into(),
                name: "Bitcoin".into(),
                isin: None,
                ticker: "BTC".into(),
                exchange: "CoinGecko".into(),
                coingecko_id: Some("bitcoin".into()),
                asset_type: AssetType::Crypto,
                category: "Crypto".into(),
                ter_pct: None,
            })
            .unwrap();

        let plan = DcaPlan {
            asset_id: "BTC".into(),
            enabled: true,
            frequency: DcaFrequency::Weekly,
            day_of_month: 1,
            weekday: 0,
            anchor_date: NaiveDate::from_ymd_opt(2026, 3, 2).unwrap(),
            amount_eur: Some(150.0),
            roll_to_next_business_day: true,
        };
        dca_repo.upsert_dca_plan(&plan).unwrap();

        let listed = dca_repo.list_dca_plans().unwrap();
        assert_eq!(listed, vec![plan]);

        dca_repo.delete_dca_plan("BTC").unwrap();
        assert!(dca_repo.list_dca_plans().unwrap().is_empty());
    }
}
