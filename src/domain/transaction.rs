use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransactionKind {
    Buy,
    Sell,
}

impl TransactionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TransactionKind::Buy => "BUY",
            TransactionKind::Sell => "SELL",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "SELL" => TransactionKind::Sell,
            _ => TransactionKind::Buy,
        }
    }
}

impl fmt::Display for TransactionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransactionKind::Buy => f.write_str("Buy"),
            TransactionKind::Sell => f.write_str("Sell"),
        }
    }
}

/// Controls whether the user specifies a purchase in EUR amount or in asset units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurchaseInputMode {
    ByEurAmount,
    ByQuantity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: i64,
    pub asset_id: String,
    pub kind: TransactionKind,
    pub date: NaiveDate,
    pub quantity: f64,
    pub unit_price_eur: f64,
    pub fee_eur: f64,
    pub notes: String,
}

impl Transaction {
    pub fn gross_eur(&self) -> f64 {
        self.quantity * self.unit_price_eur
    }

    pub fn net_cash_flow_eur(&self) -> f64 {
        match self.kind {
            TransactionKind::Buy => self.gross_eur() + self.fee_eur,
            TransactionKind::Sell => (self.gross_eur() - self.fee_eur).max(0.0),
        }
    }
}

/// Unsaved transaction payload before persistence assigns a database `id`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTransaction {
    pub asset_id: String,
    pub kind: TransactionKind,
    pub date: NaiveDate,
    pub quantity: f64,
    pub unit_price_eur: f64,
    pub fee_eur: f64,
    pub notes: String,
}
