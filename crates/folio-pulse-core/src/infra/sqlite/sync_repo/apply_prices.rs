use crate::ports::repository::RepoError;
use crate::sync::merge::should_accept_price_timestamp;
use crate::sync::protocol::{ApplyCounts, SyncPricePoint, SyncQuote};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) fn apply_price_point(
    conn: &Connection,
    remote: &SyncPricePoint,
    counts: &mut ApplyCounts,
) -> Result<(), RepoError> {
    if !asset_row_exists(conn, &remote.asset_id)? {
        counts.ignored += 1;
        return Ok(());
    }

    let local_fetched: Option<String> = conn
        .query_row(
            "SELECT fetched_at FROM price_history WHERE asset_id = ?1 AND date = ?2",
            params![&remote.asset_id, &remote.date],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    if !should_accept_price_timestamp(local_fetched.as_deref(), &remote.fetched_at) {
        counts.ignored += 1;
        return Ok(());
    }

    conn.execute(
        "INSERT INTO price_history (asset_id, date, price_eur, fetched_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(asset_id, date) DO UPDATE SET
             price_eur = excluded.price_eur,
             fetched_at = excluded.fetched_at",
        params![
            &remote.asset_id,
            &remote.date,
            remote.price_eur,
            &remote.fetched_at,
        ],
    )
    .map_err(|e| RepoError::Storage(e.to_string()))?;
    counts.history_updated += 1;
    Ok(())
}

pub(super) fn apply_quote(
    conn: &Connection,
    remote: &SyncQuote,
    counts: &mut ApplyCounts,
) -> Result<(), RepoError> {
    if !asset_row_exists(conn, &remote.asset_id)? {
        counts.ignored += 1;
        return Ok(());
    }

    let local_fetched: Option<String> = conn
        .query_row(
            "SELECT fetched_at FROM quote_cache WHERE asset_id = ?1",
            params![&remote.asset_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?;

    if !should_accept_price_timestamp(local_fetched.as_deref(), &remote.fetched_at) {
        counts.ignored += 1;
        return Ok(());
    }

    conn.execute(
        "INSERT INTO quote_cache (asset_id, price_eur, prev_close_eur, change_24h_pct, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(asset_id) DO UPDATE SET
             price_eur = excluded.price_eur,
             prev_close_eur = excluded.prev_close_eur,
             change_24h_pct = excluded.change_24h_pct,
             fetched_at = excluded.fetched_at",
        params![
            &remote.asset_id,
            remote.price_eur,
            remote.prev_close_eur,
            remote.change_24h_pct,
            &remote.fetched_at,
        ],
    )
    .map_err(|e| RepoError::Storage(e.to_string()))?;
    counts.quotes_updated += 1;
    Ok(())
}

fn asset_row_exists(conn: &Connection, asset_id: &str) -> Result<bool, RepoError> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM assets WHERE id = ?1",
            params![asset_id],
            |_| Ok(true),
        )
        .optional()
        .map_err(|e| RepoError::Storage(e.to_string()))?
        .unwrap_or(false))
}
