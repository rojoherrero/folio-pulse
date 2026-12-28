use super::{format_iso_date, timeframe_start_date};
use crate::dto::{
    FfiAllocationMode, FfiAllocationSlice, FfiAppSettings, FfiAsset, FfiAssetType, FfiBuyMarker,
    FfiDashboardSnapshot, FfiDcaFrequency, FfiDcaScheduleItem, FfiDcaStatus, FfiHistoryPoint,
    FfiHoldingSnapshot, FfiPurchaseInputMode, FfiRefreshReport, FfiTimeframe, FfiTransaction,
    FfiTransactionKind,
};
use chrono::NaiveDate;
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{BuyChartMarker, DcaFrequency, DcaScheduleItem, DcaStatus};
use folio_pulse_core::domain::portfolio::{
    AllocationSlice, HoldingSnapshot, PortfolioHistoryPoint,
};
use folio_pulse_core::domain::transaction::{PurchaseInputMode, Transaction, TransactionKind};
use folio_pulse_core::ports::repository::AppSettings;
use folio_pulse_core::services::portfolio_service::{DashboardData, RefreshReport};
use std::collections::HashMap;

pub fn to_core_purchase_input_mode(mode: FfiPurchaseInputMode) -> PurchaseInputMode {
    match mode {
        FfiPurchaseInputMode::ByEurAmount => PurchaseInputMode::ByEurAmount,
        FfiPurchaseInputMode::ByQuantity => PurchaseInputMode::ByQuantity,
    }
}

pub fn to_ffi_asset_type(asset_type: AssetType) -> FfiAssetType {
    match asset_type {
        AssetType::Etf => FfiAssetType::Etf,
        AssetType::Etc => FfiAssetType::Etc,
        AssetType::Bitcoin => FfiAssetType::Bitcoin,
    }
}

pub fn to_ffi_asset(asset: &Asset) -> FfiAsset {
    FfiAsset {
        id: asset.id.clone(),
        name: asset.name.clone(),
        isin: asset.isin.clone(),
        ticker: asset.ticker.clone(),
        display_code: asset.display_code(),
        exchange: asset.exchange.clone(),
        coingecko_id: asset.coingecko_id.clone(),
        asset_type: to_ffi_asset_type(asset.asset_type),
        category: asset.category.clone(),
        ter_pct: asset.ter_pct,
    }
}

pub fn to_ffi_transaction_kind(kind: TransactionKind) -> FfiTransactionKind {
    match kind {
        TransactionKind::Buy => FfiTransactionKind::Buy,
        TransactionKind::Sell => FfiTransactionKind::Sell,
    }
}

pub fn to_ffi_transaction(tx: &Transaction, asset_lookup: &HashMap<&str, &Asset>) -> FfiTransaction {
    let (asset_display_code, asset_name) = asset_lookup
        .get(tx.asset_id.as_str())
        .map(|a| (a.display_code(), a.name.clone()))
        .unwrap_or_else(|| (tx.asset_id.clone(), tx.asset_id.clone()));

    FfiTransaction {
        id: tx.id,
        asset_id: tx.asset_id.clone(),
        asset_display_code,
        asset_name,
        kind: to_ffi_transaction_kind(tx.kind),
        date_iso: format_iso_date(tx.date),
        quantity: tx.quantity,
        unit_price_eur: tx.unit_price_eur,
        fee_eur: tx.fee_eur,
        gross_eur: tx.gross_eur(),
        net_cash_flow_eur: tx.net_cash_flow_eur(),
        notes: tx.notes.clone(),
    }
}

pub fn to_ffi_dca_frequency(freq: DcaFrequency) -> FfiDcaFrequency {
    match freq {
        DcaFrequency::Monthly => FfiDcaFrequency::Monthly,
        DcaFrequency::Biweekly => FfiDcaFrequency::Biweekly,
        DcaFrequency::Weekly => FfiDcaFrequency::Weekly,
    }
}

pub fn to_ffi_dca_status(status: DcaStatus) -> FfiDcaStatus {
    match status {
        DcaStatus::DueToday => FfiDcaStatus::DueToday,
        DcaStatus::Overdue { days } => FfiDcaStatus::Overdue { days },
        DcaStatus::Upcoming { days } => FfiDcaStatus::Upcoming { days },
    }
}

pub fn to_ffi_dca_schedule_item(item: &DcaScheduleItem) -> FfiDcaScheduleItem {
    FfiDcaScheduleItem {
        asset: to_ffi_asset(&item.asset),
        frequency: to_ffi_dca_frequency(item.plan.frequency),
        short_label: item.plan.short_label(),
        default_amount_eur: item.plan.amount_eur,
        nominal_date_iso: format_iso_date(item.nominal_date),
        scheduled_date_iso: format_iso_date(item.scheduled_date),
        was_rolled: item.was_rolled(),
        is_due_or_overdue: item.is_due_or_overdue(),
        status: to_ffi_dca_status(item.status),
    }
}

pub fn to_ffi_settings(settings: &AppSettings) -> FfiAppSettings {
    FfiAppSettings {
        eulerpool_api_key: settings.eulerpool_api_key.clone(),
        coingecko_api_key: settings.coingecko_api_key.clone(),
        has_eulerpool_api_key: !settings.eulerpool_api_key.trim().is_empty(),
        has_coingecko_api_key: !settings.coingecko_api_key.trim().is_empty(),
        cache_ttl_minutes: settings.cache_ttl_minutes,
        lan_sync_enabled: settings.lan_sync_enabled,
        lan_sync_port: settings.lan_sync_port,
        lan_sync_bind_ip: settings.lan_sync_bind_ip.clone(),
    }
}

pub fn to_core_settings(settings: &FfiAppSettings) -> AppSettings {
    AppSettings {
        eulerpool_api_key: settings.eulerpool_api_key.clone(),
        coingecko_api_key: settings.coingecko_api_key.clone(),
        cache_ttl_minutes: settings.cache_ttl_minutes,
        lan_sync_enabled: settings.lan_sync_enabled,
        lan_sync_port: settings.lan_sync_port,
        lan_sync_bind_ip: settings.lan_sync_bind_ip.clone(),
    }
}

pub fn to_ffi_dashboard_snapshot(
    data: &DashboardData,
    timeframe: FfiTimeframe,
    allocation_mode: FfiAllocationMode,
    today: NaiveDate,
) -> FfiDashboardSnapshot {
    let dca_labels: HashMap<&str, String> = data
        .dca_plans
        .iter()
        .filter(|p| p.enabled)
        .map(|p| (p.asset_id.as_str(), p.short_label()))
        .collect();

    let holdings = data
        .summary
        .holdings
        .iter()
        .map(|h| to_ffi_holding(h, dca_labels.get(h.asset.id.as_str()).cloned()))
        .collect();

    let tracked_assets = data.assets.iter().map(to_ffi_asset).collect();

    let raw_slices = match allocation_mode {
        FfiAllocationMode::Asset => &data.summary.allocation_by_asset,
        FfiAllocationMode::AssetType => &data.summary.allocation_by_type,
        FfiAllocationMode::Category => &data.summary.allocation_by_category,
    };
    let allocation_slices = raw_slices.iter().map(to_ffi_allocation_slice).collect();

    let cutoff = timeframe_start_date(timeframe, today);
    let history = filter_history(&data.summary.history, cutoff);
    let buy_markers = filter_buy_markers(&data.buy_markers, cutoff);
    let dca_schedule = data
        .dca_schedule
        .iter()
        .map(to_ffi_dca_schedule_item)
        .collect();

    FfiDashboardSnapshot {
        total_value_eur: data.summary.total_value_eur,
        total_invested_eur: data.summary.total_invested_eur,
        total_pnl_eur: data.summary.total_pnl_eur,
        total_pnl_pct: data.summary.total_pnl_pct,
        daily_change_eur: data.summary.daily_change_eur,
        daily_change_pct: data.summary.daily_change_pct,
        last_updated_rfc3339: data.summary.last_updated.map(|dt| dt.to_rfc3339()),
        timeframe,
        allocation_mode,
        holdings,
        tracked_assets,
        allocation_slices,
        history,
        buy_markers,
        dca_schedule,
        settings: to_ffi_settings(&data.settings),
    }
}

pub fn to_ffi_refresh_report(
    report: &RefreshReport,
    timeframe: FfiTimeframe,
    allocation_mode: FfiAllocationMode,
    today: NaiveDate,
) -> FfiRefreshReport {
    FfiRefreshReport {
        snapshot: to_ffi_dashboard_snapshot(&report.data, timeframe, allocation_mode, today),
        refreshed_count: report.refreshed_count as u64,
        skipped_cached_count: report.skipped_cached_count as u64,
        warnings: report.warnings.clone(),
    }
}

fn to_ffi_holding(h: &HoldingSnapshot, dca_short_label: Option<String>) -> FfiHoldingSnapshot {
    FfiHoldingSnapshot {
        asset: to_ffi_asset(&h.asset),
        quantity: h.quantity,
        avg_cost_eur: h.avg_cost_eur,
        cost_basis_eur: h.cost_basis_eur,
        current_price_eur: h.current_price_eur,
        market_value_eur: h.market_value_eur,
        unrealized_pnl_eur: h.unrealized_pnl_eur,
        unrealized_pnl_pct: h.unrealized_pnl_pct,
        daily_change_eur: h.daily_change_eur,
        daily_change_pct: h.daily_change_pct,
        weight_pct: h.weight_pct,
        has_live_quote: h.has_live_quote,
        dca_short_label,
    }
}

fn to_ffi_allocation_slice(s: &AllocationSlice) -> FfiAllocationSlice {
    FfiAllocationSlice {
        label: s.label.clone(),
        value_eur: s.value_eur,
        weight_pct: s.weight_pct,
    }
}

fn filter_history(
    history: &[PortfolioHistoryPoint],
    cutoff: Option<NaiveDate>,
) -> Vec<FfiHistoryPoint> {
    let filtered: Vec<&PortfolioHistoryPoint> = match cutoff {
        Some(start) => history.iter().filter(|p| p.date >= start).collect(),
        None => history.iter().collect(),
    };
    if filtered.is_empty() && !history.is_empty() {
        let last = &history[history.len() - 1];
        return vec![FfiHistoryPoint {
            date_iso: format_iso_date(last.date),
            market_value_eur: last.market_value_eur,
            cost_basis_eur: last.cost_basis_eur,
        }];
    }
    filtered
        .iter()
        .map(|p| FfiHistoryPoint {
            date_iso: format_iso_date(p.date),
            market_value_eur: p.market_value_eur,
            cost_basis_eur: p.cost_basis_eur,
        })
        .collect()
}

fn filter_buy_markers(
    markers: &[BuyChartMarker],
    cutoff: Option<NaiveDate>,
) -> Vec<FfiBuyMarker> {
    markers
        .iter()
        .filter(|m| cutoff.is_none_or(|start| m.date >= start))
        .map(|m| FfiBuyMarker {
            date_iso: format_iso_date(m.date),
            portfolio_value_eur: m.portfolio_value_eur,
            total_bought_eur: m.total_bought_eur,
            summary_label: m.summary_label.clone(),
        })
        .collect()
}
