use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::ports::repository::RepoError;
use crate::sync::merge::effective_hlc;
use crate::sync::protocol::{
    DEFAULT_BATCH_LIMIT, DeltaBatchPayload, SyncAsset, SyncDcaPlan, SyncPricePoint, SyncQuote,
    SyncTransaction,
};
use rusqlite::{Connection, params};

impl SqliteSyncStore {
    /// Extracts local changes newer than `since_hlc` (and quotes/history fetched after
    /// `since_price_fetched_at`) into FK-safe, chunked `DeltaBatchPayload` frames.
    pub fn extract_delta_batches(
        &self,
        since_hlc: &str,
        since_price_fetched_at: Option<&str>,
    ) -> Result<Vec<DeltaBatchPayload>, RepoError> {
        let conn = self.db.lock()?;
        let assets = query_asset_deltas(&conn, since_hlc)?;
        let transactions = query_tx_deltas(&conn, since_hlc)?;
        let dca_plans = query_dca_deltas(&conn, since_hlc)?;
        let price_history = query_price_history_deltas(&conn, since_price_fetched_at)?;
        let quote_cache = query_quote_deltas(&conn)?;

        Ok(pack_into_batches(
            assets,
            transactions,
            dca_plans,
            price_history,
            quote_cache,
            DEFAULT_BATCH_LIMIT,
        ))
    }
}

fn query_asset_deltas(conn: &Connection, since_hlc: &str) -> Result<Vec<SyncAsset>, RepoError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, isin, ticker, exchange, coingecko_id, asset_type, category, ter_pct,
                    updated_hlc, deleted_hlc, origin_device_id
             FROM assets
             WHERE updated_hlc > ?1 OR (deleted_hlc IS NOT NULL AND deleted_hlc > ?1)
             ORDER BY updated_hlc ASC",
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map(params![since_hlc], |row| {
            Ok(SyncAsset {
                id: row.get(0)?,
                name: row.get(1)?,
                isin: row.get(2)?,
                ticker: row.get(3)?,
                exchange: row.get(4)?,
                coingecko_id: row.get(5)?,
                asset_type: row.get(6)?,
                category: row.get(7)?,
                ter_pct: row.get(8)?,
                updated_hlc: row.get(9)?,
                deleted_hlc: row.get(10)?,
                origin_device_id: row.get(11)?,
            })
        })
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| RepoError::Storage(e.to_string()))
}

fn query_tx_deltas(conn: &Connection, since_hlc: &str) -> Result<Vec<SyncTransaction>, RepoError> {
    let mut stmt = conn
        .prepare(
            "SELECT sync_id, asset_id, kind, date, quantity, unit_price_eur, fee_eur, notes,
                    updated_hlc, deleted_hlc, origin_device_id
             FROM transactions
             WHERE sync_id IS NOT NULL
               AND (updated_hlc > ?1 OR (deleted_hlc IS NOT NULL AND deleted_hlc > ?1))
             ORDER BY updated_hlc ASC",
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map(params![since_hlc], |row| {
            Ok(SyncTransaction {
                sync_id: row.get(0)?,
                asset_id: row.get(1)?,
                kind: row.get(2)?,
                date: row.get(3)?,
                quantity: row.get(4)?,
                unit_price_eur: row.get(5)?,
                fee_eur: row.get(6)?,
                notes: row.get(7)?,
                updated_hlc: row.get(8)?,
                deleted_hlc: row.get(9)?,
                origin_device_id: row.get(10)?,
            })
        })
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| RepoError::Storage(e.to_string()))
}

fn query_dca_deltas(conn: &Connection, since_hlc: &str) -> Result<Vec<SyncDcaPlan>, RepoError> {
    let mut stmt = conn
        .prepare(
            "SELECT asset_id, enabled, frequency, day_of_month, weekday, anchor_date, amount_eur,
                    roll_to_next_business_day, updated_hlc, deleted_hlc, origin_device_id
             FROM dca_plans
             WHERE updated_hlc > ?1 OR (deleted_hlc IS NOT NULL AND deleted_hlc > ?1)
             ORDER BY updated_hlc ASC",
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map(params![since_hlc], |row| {
            let enabled_i: i64 = row.get(1)?;
            let dom_i: i64 = row.get(3)?;
            let wd_i: i64 = row.get(4)?;
            let roll_i: i64 = row.get(7)?;
            Ok(SyncDcaPlan {
                asset_id: row.get(0)?,
                enabled: enabled_i != 0,
                frequency: row.get(2)?,
                day_of_month: dom_i.clamp(1, 31) as u8,
                weekday: wd_i.clamp(0, 6) as u8,
                anchor_date: row.get(5)?,
                amount_eur: row.get(6)?,
                roll_to_next_business_day: roll_i != 0,
                updated_hlc: row.get(8)?,
                deleted_hlc: row.get(9)?,
                origin_device_id: row.get(10)?,
            })
        })
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| RepoError::Storage(e.to_string()))
}

fn query_price_history_deltas(
    conn: &Connection,
    since_fetched_at: Option<&str>,
) -> Result<Vec<SyncPricePoint>, RepoError> {
    let since = since_fetched_at.unwrap_or("");
    let mut stmt = conn
        .prepare(
            "SELECT asset_id, date, price_eur, fetched_at
             FROM price_history
             WHERE fetched_at > ?1
             ORDER BY fetched_at ASC",
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map(params![since], |row| {
            Ok(SyncPricePoint {
                asset_id: row.get(0)?,
                date: row.get(1)?,
                price_eur: row.get(2)?,
                fetched_at: row.get(3)?,
            })
        })
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| RepoError::Storage(e.to_string()))
}

fn query_quote_deltas(conn: &Connection) -> Result<Vec<SyncQuote>, RepoError> {
    let mut stmt = conn
        .prepare(
            "SELECT asset_id, price_eur, prev_close_eur, change_24h_pct, fetched_at
             FROM quote_cache
             ORDER BY asset_id ASC",
        )
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SyncQuote {
                asset_id: row.get(0)?,
                price_eur: row.get(1)?,
                prev_close_eur: row.get(2)?,
                change_24h_pct: row.get(3)?,
                fetched_at: row.get(4)?,
            })
        })
        .map_err(|e| RepoError::Storage(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| RepoError::Storage(e.to_string()))
}

fn pack_into_batches(
    assets: Vec<SyncAsset>,
    transactions: Vec<SyncTransaction>,
    dca_plans: Vec<SyncDcaPlan>,
    price_history: Vec<SyncPricePoint>,
    quote_cache: Vec<SyncQuote>,
    limit: usize,
) -> Vec<DeltaBatchPayload> {
    let limit = limit.max(1);
    let mut batches: Vec<DeltaBatchPayload> = Vec::new();
    let mut current = DeltaBatchPayload::default();

    let flush = |batches: &mut Vec<DeltaBatchPayload>, current: &mut DeltaBatchPayload| {
        if current.record_count() > 0 {
            let mut finished = std::mem::take(current);
            finished.batch_seq = batches.len() as u32;
            batches.push(finished);
        }
    };

    for a in assets {
        if current.record_count() >= limit {
            flush(&mut batches, &mut current);
        }
        update_max_hlc(
            &mut current.max_hlc_in_batch,
            effective_hlc(&a.updated_hlc, a.deleted_hlc.as_deref()),
        );
        current.assets.push(a);
    }
    for t in transactions {
        if current.record_count() >= limit {
            flush(&mut batches, &mut current);
        }
        update_max_hlc(
            &mut current.max_hlc_in_batch,
            effective_hlc(&t.updated_hlc, t.deleted_hlc.as_deref()),
        );
        current.transactions.push(t);
    }
    for d in dca_plans {
        if current.record_count() >= limit {
            flush(&mut batches, &mut current);
        }
        update_max_hlc(
            &mut current.max_hlc_in_batch,
            effective_hlc(&d.updated_hlc, d.deleted_hlc.as_deref()),
        );
        current.dca_plans.push(d);
    }
    for p in price_history {
        if current.record_count() >= limit {
            flush(&mut batches, &mut current);
        }
        update_max_fetched(&mut current.max_price_fetched_at, &p.fetched_at);
        current.price_history.push(p);
    }
    for q in quote_cache {
        if current.record_count() >= limit {
            flush(&mut batches, &mut current);
        }
        update_max_fetched(&mut current.max_price_fetched_at, &q.fetched_at);
        current.quote_cache.push(q);
    }

    flush(&mut batches, &mut current);
    if batches.is_empty() {
        batches.push(DeltaBatchPayload {
            batch_seq: 0,
            is_final: true,
            ..Default::default()
        });
    } else if let Some(last) = batches.last_mut() {
        last.is_final = true;
    }
    batches
}

fn update_max_hlc(slot: &mut String, candidate: &str) {
    if candidate > slot.as_str() {
        slot.clear();
        slot.push_str(candidate);
    }
}

fn update_max_fetched(slot: &mut Option<String>, candidate: &str) {
    match slot {
        Some(existing) if existing.as_str() >= candidate => {}
        _ => *slot = Some(candidate.to_string()),
    }
}
