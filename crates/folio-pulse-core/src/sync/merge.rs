use chrono::DateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeDecision {
    AcceptRemote,
    KeepLocal,
}

/// Computes the effective causal timestamp for a record with optional tombstone.
pub fn effective_hlc<'a>(updated_hlc: &'a str, deleted_hlc: Option<&'a str>) -> &'a str {
    match deleted_hlc {
        Some(del) if del > updated_hlc => del,
        _ => updated_hlc,
    }
}

/// Deterministic Last-Write-Wins (LWW) decision using fixed-width sortable HLC strings.
pub fn decide_lww(
    local_updated_hlc: Option<&str>,
    local_deleted_hlc: Option<&str>,
    remote_updated_hlc: &str,
    remote_deleted_hlc: Option<&str>,
) -> MergeDecision {
    let Some(local_upd) = local_updated_hlc else {
        return MergeDecision::AcceptRemote;
    };
    let local_eff = effective_hlc(local_upd, local_deleted_hlc);
    let remote_eff = effective_hlc(remote_updated_hlc, remote_deleted_hlc);
    if remote_eff > local_eff {
        MergeDecision::AcceptRemote
    } else {
        MergeDecision::KeepLocal
    }
}

/// Purchase-preserving asset resurrection rule:
/// If a peer recorded a live transaction (`deleted_hlc` is `None`) with an HLC newer than
/// a local asset's tombstone `deleted_hlc`, the parent asset must be resurrected so a real
/// recorded purchase is never silently dropped or orphaned.
pub fn should_resurrect_asset_for_live_tx(
    asset_deleted_hlc: Option<&str>,
    tx_updated_hlc: &str,
    tx_deleted_hlc: Option<&str>,
) -> bool {
    if tx_deleted_hlc.is_some() {
        return false;
    }
    match asset_deleted_hlc {
        Some(del_hlc) => tx_updated_hlc > del_hlc,
        None => false,
    }
}

/// Price cache & history merge policy: strictly newer RFC 3339 `fetched_at` wins.
pub fn should_accept_price_timestamp(
    local_fetched_at: Option<&str>,
    remote_fetched_at: &str,
) -> bool {
    let Some(local_raw) = local_fetched_at else {
        return true;
    };
    match (
        DateTime::parse_from_rfc3339(local_raw),
        DateTime::parse_from_rfc3339(remote_fetched_at),
    ) {
        (Ok(local_dt), Ok(remote_dt)) => remote_dt > local_dt,
        _ => remote_fetched_at > local_raw,
    }
}
