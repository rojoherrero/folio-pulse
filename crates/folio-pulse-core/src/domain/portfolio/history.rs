use super::types::{PortfolioHistoryPoint, PositionAcc};
use crate::domain::quote::{PricePoint, Quote};
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::{Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap};

pub(super) fn build_history_curve(
    sorted_txs: &[&Transaction],
    quotes: &HashMap<String, Quote>,
    histories: &HashMap<String, Vec<PricePoint>>,
    today: NaiveDate,
) -> Vec<PortfolioHistoryPoint> {
    let Some(first_date) = sorted_txs.first().map(|t| t.date) else {
        return Vec::new();
    };
    let end_date = today.max(first_date);

    let mut price_maps: HashMap<&str, BTreeMap<NaiveDate, f64>> = HashMap::new();
    for (asset_id, points) in histories {
        let map = price_maps.entry(asset_id.as_str()).or_default();
        for p in points {
            map.insert(p.date, p.price_eur);
        }
    }
    for (asset_id, quote) in quotes {
        price_maps
            .entry(asset_id.as_str())
            .or_default()
            .insert(end_date, quote.price_eur);
    }

    let mut points = Vec::new();
    let mut positions: HashMap<&str, PositionAcc> = HashMap::new();
    let mut last_tx_price: HashMap<&str, f64> = HashMap::new();
    let mut tx_idx = 0usize;

    let mut cursor = first_date;
    while cursor <= end_date {
        while tx_idx < sorted_txs.len() && sorted_txs[tx_idx].date <= cursor {
            let tx = sorted_txs[tx_idx];
            let acc = positions.entry(tx.asset_id.as_str()).or_default();
            match tx.kind {
                TransactionKind::Buy => {
                    acc.quantity += tx.quantity;
                    acc.cost_basis_eur += tx.quantity * tx.unit_price_eur + tx.fee_eur;
                }
                TransactionKind::Sell => {
                    if acc.quantity > 1e-12 {
                        let ratio = (tx.quantity / acc.quantity).min(1.0);
                        acc.cost_basis_eur *= 1.0 - ratio;
                        acc.quantity = (acc.quantity - tx.quantity).max(0.0);
                    }
                }
            }
            last_tx_price.insert(tx.asset_id.as_str(), tx.unit_price_eur);
            tx_idx += 1;
        }

        let mut day_value = 0.0;
        let mut day_cost = 0.0;
        for (asset_id, acc) in &positions {
            if acc.quantity <= 1e-9 {
                continue;
            }
            let price = price_maps
                .get(asset_id)
                .and_then(|m| m.range(..=cursor).next_back().map(|(_, p)| *p))
                .or_else(|| last_tx_price.get(asset_id).copied())
                .unwrap_or(0.0);
            day_value += acc.quantity * price;
            day_cost += acc.cost_basis_eur;
        }

        points.push(PortfolioHistoryPoint {
            date: cursor,
            market_value_eur: day_value,
            cost_basis_eur: day_cost,
        });

        cursor += Duration::days(1);
    }

    points
}
