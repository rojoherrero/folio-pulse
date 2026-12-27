use super::parser::{ColumnMapping, RawCsvTable, parse_flexible_date, parse_flexible_decimal};
use crate::domain::asset::{Asset, AssetType, BITCOIN_ASSET_ID, is_bitcoin_symbol};
use crate::domain::money::is_valid_isin_format;
use crate::domain::transaction::{NewTransaction, Transaction, TransactionKind};
use chrono::NaiveDate;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvRowStatus {
    Ready,
    Duplicate,
    Error(String),
}

impl CsvRowStatus {
    pub fn is_error(&self) -> bool {
        matches!(self, CsvRowStatus::Error(_))
    }
}

#[derive(Debug, Clone)]
pub struct ParsedCsvRow {
    pub row_number: usize,
    pub selected: bool,
    pub status: CsvRowStatus,
    pub asset_id: String,
    pub is_new_asset: bool,
    pub kind: TransactionKind,
    pub date: Option<NaiveDate>,
    pub quantity: Option<f64>,
    pub unit_price_eur: Option<f64>,
    pub fee_eur: f64,
    pub notes: String,
}

impl ParsedCsvRow {
    pub fn to_new_transaction(&self) -> Option<NewTransaction> {
        Some(NewTransaction {
            asset_id: self.asset_id.clone(),
            kind: self.kind,
            date: self.date?,
            quantity: self.quantity?,
            unit_price_eur: self.unit_price_eur?,
            fee_eur: self.fee_eur,
            notes: self.notes.clone(),
        })
    }

    pub fn total_eur(&self) -> Option<f64> {
        let qty = self.quantity?;
        let price = self.unit_price_eur?;
        let gross = qty * price;
        Some(match self.kind {
            TransactionKind::Buy => gross + self.fee_eur,
            TransactionKind::Sell => (gross - self.fee_eur).max(0.0),
        })
    }
}

/// Evaluates raw CSV rows under `mapping`, validating fields and detecting existing duplicates.
pub fn evaluate_csv_rows(
    table: &RawCsvTable,
    mapping: &ColumnMapping,
    existing_assets: &[Asset],
    existing_txs: &[Transaction],
) -> Vec<ParsedCsvRow> {
    let existing_asset_ids: HashSet<String> = existing_assets
        .iter()
        .map(|a| a.id.to_ascii_uppercase())
        .collect();

    let mut parsed = Vec::with_capacity(table.rows.len());

    for (idx, row) in table.rows.iter().enumerate() {
        let row_number = idx + 1;
        let get = |col: Option<usize>| -> &str {
            col.and_then(|c| row.get(c))
                .map(String::as_str)
                .unwrap_or("")
                .trim()
        };

        let raw_date = get(mapping.date_col);
        let raw_asset = get(mapping.asset_col);
        let raw_kind = get(mapping.kind_col);
        let raw_qty = get(mapping.quantity_col);
        let raw_price = get(mapping.unit_price_col);
        let raw_fee = get(mapping.fee_col);
        let notes = get(mapping.notes_col).to_string();

        let mut errors = Vec::new();

        let date = if mapping.date_col.is_none() {
            errors.push("Map the Date column".to_string());
            None
        } else {
            match parse_flexible_date(raw_date) {
                Some(d) => Some(d),
                None => {
                    errors.push(format!("Invalid date '{raw_date}'"));
                    None
                }
            }
        };

        let raw_asset_upper = raw_asset.to_ascii_uppercase();
        let asset_id = if is_bitcoin_symbol(&raw_asset_upper) {
            BITCOIN_ASSET_ID.to_string()
        } else {
            raw_asset_upper
        };
        if mapping.asset_col.is_none() {
            errors.push("Map the Asset column".to_string());
        } else if asset_id.is_empty() {
            errors.push("Missing asset ISIN or BTC".to_string());
        } else if !existing_asset_ids.contains(&asset_id)
            && !is_valid_isin_format(&asset_id)
            && !is_bitcoin_symbol(&asset_id)
        {
            errors.push(format!(
                "Unsupported asset '{raw_asset}' (use a 12-char European ISIN or BTC)"
            ));
        }

        let kind = match parse_kind(raw_kind) {
            Ok(k) => k,
            Err(e) => {
                errors.push(e);
                TransactionKind::Buy
            }
        };

        let quantity = if mapping.quantity_col.is_none() {
            errors.push("Map the Quantity column".to_string());
            None
        } else {
            match parse_flexible_decimal(raw_qty) {
                Some(q) if q > 0.0 => Some(q),
                _ => {
                    errors.push(format!("Invalid quantity '{raw_qty}'"));
                    None
                }
            }
        };

        let unit_price_eur = if mapping.unit_price_col.is_none() {
            errors.push("Map the Unit Price column".to_string());
            None
        } else {
            match parse_flexible_decimal(raw_price) {
                Some(p) if p > 0.0 => Some(p),
                _ => {
                    errors.push(format!("Invalid unit price '{raw_price}'"));
                    None
                }
            }
        };

        let fee_eur = if raw_fee.is_empty() {
            0.0
        } else {
            match parse_flexible_decimal(raw_fee) {
                Some(f) if f >= 0.0 => f,
                _ => {
                    errors.push(format!("Invalid fee '{raw_fee}'"));
                    0.0
                }
            }
        };

        let is_new_asset = !asset_id.is_empty() && !existing_asset_ids.contains(&asset_id);

        let status = if !errors.is_empty() {
            CsvRowStatus::Error(errors.join("; "))
        } else if let (Some(d), Some(q), Some(p)) = (date, quantity, unit_price_eur)
            && is_duplicate_tx(&asset_id, d, kind, q, p, existing_txs)
        {
            CsvRowStatus::Duplicate
        } else {
            CsvRowStatus::Ready
        };

        let selected = matches!(status, CsvRowStatus::Ready);

        parsed.push(ParsedCsvRow {
            row_number,
            selected,
            status,
            asset_id,
            is_new_asset,
            kind,
            date,
            quantity,
            unit_price_eur,
            fee_eur,
            notes,
        });
    }

    parsed
}

/// Builds a sensible local fallback `Asset` when network resolution is unavailable or offline.
pub fn placeholder_asset(asset_id: &str) -> Asset {
    let normalized = asset_id.trim().to_ascii_uppercase();
    if is_valid_isin_format(&normalized) {
        Asset {
            id: normalized.clone(),
            name: normalized.clone(),
            isin: Some(normalized.clone()),
            ticker: normalized,
            exchange: "Europe".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "European ETF".into(),
            ter_pct: None,
        }
    } else if is_bitcoin_symbol(&normalized) {
        Asset::bitcoin()
    } else {
        Asset {
            id: normalized.clone(),
            name: normalized.clone(),
            isin: None,
            ticker: normalized,
            exchange: "Europe".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "European ETF".into(),
            ter_pct: None,
        }
    }
}

fn parse_kind(raw: &str) -> Result<TransactionKind, String> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "" | "BUY" | "B" | "COMPRA" | "PURCHASE" => Ok(TransactionKind::Buy),
        "SELL" | "S" | "VENTA" | "SALE" => Ok(TransactionKind::Sell),
        other => Err(format!("Unknown kind '{other}' (use BUY or SELL)")),
    }
}

fn is_duplicate_tx(
    asset_id: &str,
    date: NaiveDate,
    kind: TransactionKind,
    quantity: f64,
    unit_price_eur: f64,
    existing_txs: &[Transaction],
) -> bool {
    existing_txs.iter().any(|tx| {
        tx.asset_id.eq_ignore_ascii_case(asset_id)
            && tx.date == date
            && tx.kind == kind
            && (tx.quantity - quantity).abs() < 1e-6
            && (tx.unit_price_eur - unit_price_eur).abs() < 1e-3
    })
}
