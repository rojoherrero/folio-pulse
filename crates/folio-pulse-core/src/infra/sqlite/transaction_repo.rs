use crate::domain::transaction::{NewTransaction, Transaction, TransactionKind};
use crate::infra::sqlite::db::{SqliteDatabase, next_hlc_locked};
use crate::ports::repository::{RepoError, TransactionRepository};
use crate::sync::hlc::{current_unix_ms, new_uuid_v7};
use chrono::NaiveDate;
use rusqlite::params;

#[derive(Clone)]
pub struct SqliteTransactionRepo {
    db: SqliteDatabase,
}

impl SqliteTransactionRepo {
    pub fn new(db: SqliteDatabase) -> Self {
        Self { db }
    }
}

impl TransactionRepository for SqliteTransactionRepo {
    fn list_transactions(&self) -> Result<Vec<Transaction>, RepoError> {
        let conn = self.db.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, asset_id, kind, date, quantity, unit_price_eur, fee_eur, notes
                 FROM transactions
                 WHERE deleted_hlc IS NULL
                 ORDER BY date DESC, id DESC",
            )
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                let kind_str: String = row.get(2)?;
                let date_str: String = row.get(3)?;
                let date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d").map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                Ok(Transaction {
                    id: row.get(0)?,
                    asset_id: row.get(1)?,
                    kind: TransactionKind::from_db_str(&kind_str),
                    date,
                    quantity: row.get(4)?,
                    unit_price_eur: row.get(5)?,
                    fee_eur: row.get(6)?,
                    notes: row.get(7)?,
                })
            })
            .map_err(|e| RepoError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| RepoError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    fn insert_transaction(&self, tx: &NewTransaction) -> Result<Transaction, RepoError> {
        let conn = self.db.lock()?;
        let (device_id, hlc) = next_hlc_locked(&conn)?;
        let sync_id = new_uuid_v7(current_unix_ms());
        let date_str = tx.date.format("%Y-%m-%d").to_string();
        conn.execute(
            "INSERT INTO transactions (
                 asset_id, kind, date, quantity, unit_price_eur, fee_eur, notes,
                 sync_id, updated_hlc, deleted_hlc, origin_device_id
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10)",
            params![
                tx.asset_id,
                tx.kind.as_str(),
                date_str,
                tx.quantity,
                tx.unit_price_eur,
                tx.fee_eur,
                tx.notes,
                sync_id,
                hlc,
                device_id,
            ],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;

        let id = conn.last_insert_rowid();
        Ok(Transaction {
            id,
            asset_id: tx.asset_id.clone(),
            kind: tx.kind,
            date: tx.date,
            quantity: tx.quantity,
            unit_price_eur: tx.unit_price_eur,
            fee_eur: tx.fee_eur,
            notes: tx.notes.clone(),
        })
    }

    fn delete_transaction(&self, id: i64) -> Result<(), RepoError> {
        let conn = self.db.lock()?;
        let (device_id, hlc) = next_hlc_locked(&conn)?;
        conn.execute(
            "UPDATE transactions
             SET deleted_hlc = ?1, updated_hlc = ?1, origin_device_id = ?2
             WHERE id = ?3 AND deleted_hlc IS NULL",
            params![hlc, device_id, id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        Ok(())
    }
}
