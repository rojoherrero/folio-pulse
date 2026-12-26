use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::infra::sqlite::sync_repo::apply_prices::{apply_price_point, apply_quote};
use crate::ports::repository::RepoError;
use crate::sync::merge::{MergeDecision, decide_lww, should_resurrect_asset_for_live_tx};
use crate::sync::protocol::{
    ApplyCounts, DeltaBatchPayload, SyncAsset, SyncDcaPlan, SyncTransaction,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

impl SqliteSyncStore {
    /// Applies an incoming `DeltaBatchPayload` inside a single SQLite `BEGIN IMMEDIATE` transaction
    /// using deterministic HLC LWW, purchase-preserving asset resurrection, and freshest-quote merge.
    pub fn apply_delta_batch(&self, batch: &DeltaBatchPayload) -> Result<ApplyCounts, RepoError> {
        let mut conn = self.db.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| RepoError::Storage(format!("begin apply delta tx: {e}")))?;

        let mut counts = ApplyCounts::default();

        for asset in &batch.assets {
            apply_asset(&tx, asset, &mut counts)?;
        }
        for record in &batch.transactions {
            apply_transaction(&tx, record, &mut counts)?;
        }
        for plan in &batch.dca_plans {
            apply_dca_plan(&tx, plan, &mut counts)?;
        }
        for point in &batch.price_history {
            apply_price_point(&tx, point, &mut counts)?;
        }
        for quote in &batch.quote_cache {
            apply_quote(&tx, quote, &mut counts)?;
        }

        tx.commit()
            .map_err(|e| RepoError::Storage(format!("commit apply delta tx: {e}")))?;
        Ok(counts)
    }
}

fn apply_asset(
    conn: &Connection,
    remote: &SyncAsset,
    counts: &mut ApplyCounts,
) -> Result<(), RepoError> {
    let local: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT updated_hlc, deleted_hlc FROM assets WHERE id = ?1",
            params![&remote.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    let decision = decide_lww(
        local.as_ref().map(|(u, _)| u.as_str()),
        local.as_ref().and_then(|(_, d)| d.as_deref()),
        &remote.updated_hlc,
        remote.deleted_hlc.as_deref(),
    );
    if decision == MergeDecision::KeepLocal {
        counts.ignored += 1;
        return Ok(());
    }

    conn.execute(
        "INSERT INTO assets (
             id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct,
             updated_hlc, deleted_hlc, origin_device_id
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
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
             deleted_hlc = excluded.deleted_hlc,
             origin_device_id = excluded.origin_device_id",
        params![
            &remote.id,
            &remote.name,
            &remote.isin,
            &remote.ticker,
            &remote.exchange,
            &remote.coingecko_id,
            &remote.asset_type,
            &remote.category,
            remote.ter_pct,
            &remote.updated_hlc,
            &remote.deleted_hlc,
            &remote.origin_device_id,
        ],
    )
    .map_err(|e| RepoError::Storage(e.to_string()))?;

    record_apply_stat(local.is_none(), remote.deleted_hlc.is_some(), counts);
    Ok(())
}

fn apply_transaction(
    conn: &Connection,
    remote: &SyncTransaction,
    counts: &mut ApplyCounts,
) -> Result<(), RepoError> {
    let parent_asset: Option<Option<String>> = conn
        .query_row(
            "SELECT deleted_hlc FROM assets WHERE id = ?1",
            params![&remote.asset_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    let Some(asset_deleted_hlc) = parent_asset else {
        counts.ignored += 1;
        return Ok(());
    };

    if should_resurrect_asset_for_live_tx(
        asset_deleted_hlc.as_deref(),
        &remote.updated_hlc,
        remote.deleted_hlc.as_deref(),
    ) {
        conn.execute(
            "UPDATE assets SET deleted_hlc = NULL, updated_hlc = ?1 WHERE id = ?2",
            params![&remote.updated_hlc, &remote.asset_id],
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
        counts.resurrected_assets += 1;
    }

    let local: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT updated_hlc, deleted_hlc FROM transactions WHERE sync_id = ?1",
            params![&remote.sync_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    let decision = decide_lww(
        local.as_ref().map(|(u, _)| u.as_str()),
        local.as_ref().and_then(|(_, d)| d.as_deref()),
        &remote.updated_hlc,
        remote.deleted_hlc.as_deref(),
    );
    if decision == MergeDecision::KeepLocal {
        counts.ignored += 1;
        return Ok(());
    }

    conn.execute(
        "INSERT INTO transactions (
             asset_id, kind, date, quantity, unit_price_eur, fee_eur, notes,
             sync_id, updated_hlc, deleted_hlc, origin_device_id
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(sync_id) DO UPDATE SET
             asset_id = excluded.asset_id,
             kind = excluded.kind,
             date = excluded.date,
             quantity = excluded.quantity,
             unit_price_eur = excluded.unit_price_eur,
             fee_eur = excluded.fee_eur,
             notes = excluded.notes,
             updated_hlc = excluded.updated_hlc,
             deleted_hlc = excluded.deleted_hlc,
             origin_device_id = excluded.origin_device_id",
        params![
            &remote.asset_id,
            &remote.kind,
            &remote.date,
            remote.quantity,
            remote.unit_price_eur,
            remote.fee_eur,
            &remote.notes,
            &remote.sync_id,
            &remote.updated_hlc,
            &remote.deleted_hlc,
            &remote.origin_device_id,
        ],
    )
    .map_err(|e| RepoError::Storage(e.to_string()))?;

    record_apply_stat(local.is_none(), remote.deleted_hlc.is_some(), counts);
    Ok(())
}

fn apply_dca_plan(
    conn: &Connection,
    remote: &SyncDcaPlan,
    counts: &mut ApplyCounts,
) -> Result<(), RepoError> {
    let parent_alive: Option<bool> = conn
        .query_row(
            "SELECT deleted_hlc IS NULL FROM assets WHERE id = ?1",
            params![&remote.asset_id],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    if parent_alive.is_none() || (!parent_alive.unwrap_or(false) && remote.deleted_hlc.is_none()) {
        counts.ignored += 1;
        return Ok(());
    }

    let local: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT updated_hlc, deleted_hlc FROM dca_plans WHERE asset_id = ?1",
            params![&remote.asset_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    let decision = decide_lww(
        local.as_ref().map(|(u, _)| u.as_str()),
        local.as_ref().and_then(|(_, d)| d.as_deref()),
        &remote.updated_hlc,
        remote.deleted_hlc.as_deref(),
    );
    if decision == MergeDecision::KeepLocal {
        counts.ignored += 1;
        return Ok(());
    }

    conn.execute(
        "INSERT INTO dca_plans (
             asset_id, enabled, frequency, day_of_month, weekday, anchor_date, amount_eur,
             roll_to_next_business_day, updated_hlc, deleted_hlc, origin_device_id
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(asset_id) DO UPDATE SET
             enabled = excluded.enabled,
             frequency = excluded.frequency,
             day_of_month = excluded.day_of_month,
             weekday = excluded.weekday,
             anchor_date = excluded.anchor_date,
             amount_eur = excluded.amount_eur,
             roll_to_next_business_day = excluded.roll_to_next_business_day,
             updated_hlc = excluded.updated_hlc,
             deleted_hlc = excluded.deleted_hlc,
             origin_device_id = excluded.origin_device_id",
        params![
            &remote.asset_id,
            if remote.enabled { 1_i64 } else { 0_i64 },
            &remote.frequency,
            i64::from(remote.day_of_month),
            i64::from(remote.weekday),
            &remote.anchor_date,
            remote.amount_eur,
            if remote.roll_to_next_business_day {
                1_i64
            } else {
                0_i64
            },
            &remote.updated_hlc,
            &remote.deleted_hlc,
            &remote.origin_device_id,
        ],
    )
    .map_err(|e| RepoError::Storage(e.to_string()))?;

    record_apply_stat(local.is_none(), remote.deleted_hlc.is_some(), counts);
    Ok(())
}

fn record_apply_stat(is_new: bool, is_tombstone: bool, counts: &mut ApplyCounts) {
    if is_tombstone {
        counts.tombstoned += 1;
    } else if is_new {
        counts.inserted += 1;
    } else {
        counts.updated += 1;
    }
}
