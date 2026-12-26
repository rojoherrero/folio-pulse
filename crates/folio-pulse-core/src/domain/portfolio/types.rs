use crate::domain::asset::Asset;
use chrono::{DateTime, NaiveDate, Utc};

#[derive(Debug, Clone, PartialEq)]
pub struct HoldingSnapshot {
    pub asset: Asset,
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct AllocationSlice {
    pub label: String,
    pub value_eur: f64,
    pub weight_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortfolioHistoryPoint {
    pub date: NaiveDate,
    pub market_value_eur: f64,
    pub cost_basis_eur: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PortfolioSummary {
    pub total_value_eur: f64,
    pub total_invested_eur: f64,
    pub total_pnl_eur: f64,
    pub total_pnl_pct: f64,
    pub daily_change_eur: f64,
    pub daily_change_pct: f64,
    pub holdings: Vec<HoldingSnapshot>,
    pub allocation_by_asset: Vec<AllocationSlice>,
    pub allocation_by_type: Vec<AllocationSlice>,
    pub allocation_by_category: Vec<AllocationSlice>,
    pub history: Vec<PortfolioHistoryPoint>,
    pub last_updated: Option<DateTime<Utc>>,
}

#[derive(Default)]
pub(super) struct PositionAcc {
    pub quantity: f64,
    pub cost_basis_eur: f64,
}
