#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTimeframe {
    M1,
    M3,
    M6,
    Ytd,
    Y1,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAllocationMode {
    Asset,
    AssetType,
    Category,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAssetType {
    Etf,
    Etc,
    Bitcoin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTransactionKind {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPurchaseInputMode {
    ByEurAmount,
    ByQuantity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDcaFrequency {
    Monthly,
    Biweekly,
    Weekly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDcaStatus {
    DueToday,
    Overdue { days: i64 },
    Upcoming { days: i64 },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiAsset {
    pub id: String,
    pub name: String,
    pub isin: Option<String>,
    pub ticker: String,
    pub display_code: String,
    pub exchange: String,
    pub coingecko_id: Option<String>,
    pub asset_type: FfiAssetType,
    pub category: String,
    pub ter_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiHoldingSnapshot {
    pub asset: FfiAsset,
    pub quantity: f64,
    pub avg_cost_eur: f64,
    pub cost_basis_eur: f64,
    pub current_price_eur: f64,
    pub market_value_eur: f64,
    pub unrealized_pnl_eur: f64,
    pub unrealized_pnl_pct: f64,
    pub daily_change_eur: f64,
    pub daily_change_pct: f64,
    pub weight_pct: f64,
    pub has_live_quote: bool,
    pub dca_short_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiAllocationSlice {
    pub label: String,
    pub value_eur: f64,
    pub weight_pct: f64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiHistoryPoint {
    pub date_iso: String,
    pub market_value_eur: f64,
    pub cost_basis_eur: f64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiBuyMarker {
    pub date_iso: String,
    pub portfolio_value_eur: f64,
    pub total_bought_eur: f64,
    pub summary_label: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiDcaScheduleItem {
    pub asset: FfiAsset,
    pub frequency: FfiDcaFrequency,
    pub short_label: String,
    pub default_amount_eur: Option<f64>,
    pub nominal_date_iso: String,
    pub scheduled_date_iso: String,
    pub was_rolled: bool,
    pub is_due_or_overdue: bool,
    pub status: FfiDcaStatus,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiTransaction {
    pub id: i64,
    pub asset_id: String,
    pub asset_display_code: String,
    pub asset_name: String,
    pub kind: FfiTransactionKind,
    pub date_iso: String,
    pub quantity: f64,
    pub unit_price_eur: f64,
    pub fee_eur: f64,
    pub gross_eur: f64,
    pub net_cash_flow_eur: f64,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppSettings {
    pub eulerpool_api_key: String,
    pub coingecko_api_key: String,
    pub has_eulerpool_api_key: bool,
    pub has_coingecko_api_key: bool,
    pub cache_ttl_minutes: u64,
    pub lan_sync_enabled: bool,
    pub lan_sync_port: u16,
    pub lan_sync_bind_ip: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiDashboardSnapshot {
    pub total_value_eur: f64,
    pub total_invested_eur: f64,
    pub total_pnl_eur: f64,
    pub total_pnl_pct: f64,
    pub daily_change_eur: f64,
    pub daily_change_pct: f64,
    pub last_updated_rfc3339: Option<String>,
    pub timeframe: FfiTimeframe,
    pub allocation_mode: FfiAllocationMode,
    pub holdings: Vec<FfiHoldingSnapshot>,
    pub tracked_assets: Vec<FfiAsset>,
    pub allocation_slices: Vec<FfiAllocationSlice>,
    pub history: Vec<FfiHistoryPoint>,
    pub buy_markers: Vec<FfiBuyMarker>,
    pub dca_schedule: Vec<FfiDcaScheduleItem>,
    pub settings: FfiAppSettings,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiRefreshReport {
    pub snapshot: FfiDashboardSnapshot,
    pub refreshed_count: u64,
    pub skipped_cached_count: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiRecordPurchaseInput {
    pub asset_id: String,
    pub date_iso: String,
    pub input_mode: FfiPurchaseInputMode,
    pub amount_or_quantity: f64,
    pub manual_unit_price_eur: Option<f64>,
    pub fee_eur: f64,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiPricePoint {
    pub date_iso: String,
    pub price_eur: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPeerInfo {
    pub peer_device_id: String,
    pub peer_name: String,
    pub cert_sha256: String,
    pub paired_at_rfc3339: String,
    pub last_sync_at_rfc3339: Option<String>,
    pub last_known_ip: Option<String>,
    pub last_known_port: Option<u16>,
    pub revoked: bool,
    pub pending_push_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLanListenerInfo {
    pub bind_ip: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSyncStatus {
    pub local_device_id: String,
    pub local_device_name: String,
    pub local_cert_sha256: String,
    pub listener: Option<FfiLanListenerInfo>,
    pub peers: Vec<FfiPeerInfo>,
    pub total_pending_local_changes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPairOutcome {
    pub peer_device_id: String,
    pub peer_name: String,
    pub imported_api_keys: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiApplyCounts {
    pub inserted: u64,
    pub updated: u64,
    pub tombstoned: u64,
    pub ignored: u64,
    pub resurrected_assets: u64,
    pub quotes_updated: u64,
    pub history_updated: u64,
    pub total_applied: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSyncReport {
    pub peer_device_id: String,
    pub peer_name: String,
    pub pushed: FfiApplyCounts,
    pub pulled: FfiApplyCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSyncServerEvent {
    PeerPaired {
        peer_device_id: String,
        peer_name: String,
        peer_ip: String,
        shared_api_keys: bool,
    },
    SyncCompleted {
        report: FfiSyncReport,
    },
    ConnectionRejected {
        peer_ip: String,
        reason: String,
    },
}

#[uniffi::export(callback_interface)]
pub trait FfiSyncEventListener: Send + Sync {
    fn on_event(&self, event: FfiSyncServerEvent);
}
