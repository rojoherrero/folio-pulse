use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub asset_id: String,
    pub price_eur: f64,
    pub prev_close_eur: Option<f64>,
    pub change_24h_pct: Option<f64>,
    pub fetched_at: DateTime<Utc>,
}

impl Quote {
    /// Returns absolute daily change per unit in EUR.
    pub fn daily_change_eur(&self) -> f64 {
        if let Some(prev) = self.prev_close_eur
            && prev > 0.0
        {
            return self.price_eur - prev;
        }
        if let Some(pct) = self.change_24h_pct {
            let denom = 1.0 + pct / 100.0;
            if denom > 0.0 {
                let prev = self.price_eur / denom;
                return self.price_eur - prev;
            }
        }
        0.0
    }

    /// Returns daily percentage change.
    pub fn daily_change_pct(&self) -> f64 {
        if let Some(pct) = self.change_24h_pct {
            return pct;
        }
        if let Some(prev) = self.prev_close_eur
            && prev > 0.0
        {
            return ((self.price_eur - prev) / prev) * 100.0;
        }
        0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PricePoint {
    pub date: NaiveDate,
    pub price_eur: f64,
}
