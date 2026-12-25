use super::history::build_history_curve;
use super::types::{AllocationSlice, HoldingSnapshot, PortfolioSummary, PositionAcc};
use crate::domain::asset::Asset;
use crate::domain::quote::{PricePoint, Quote};
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::{DateTime, NaiveDate, Utc};
use std::collections::{BTreeMap, HashMap};

/// Pure, stateless valuation engine operating entirely on in-memory EUR domain types.
pub struct PortfolioValuationEngine;

impl PortfolioValuationEngine {
    pub fn compute(
        assets: &[Asset],
        transactions: &[Transaction],
        quotes: &HashMap<String, Quote>,
        histories: &HashMap<String, Vec<PricePoint>>,
        today: NaiveDate,
    ) -> PortfolioSummary {
        let asset_map: HashMap<&str, &Asset> =
            assets.iter().map(|a| (a.id.as_str(), a)).collect();

        let mut sorted_txs: Vec<&Transaction> = transactions.iter().collect();
        sorted_txs.sort_by_key(|tx| (tx.date, tx.id));

        let mut positions: HashMap<&str, PositionAcc> = HashMap::new();
        for tx in &sorted_txs {
            let acc = positions.entry(tx.asset_id.as_str()).or_default();
            match tx.kind {
                TransactionKind::Buy => {
                    acc.quantity += tx.quantity;
                    acc.cost_basis_eur += tx.quantity * tx.unit_price_eur + tx.fee_eur;
                }
                TransactionKind::Sell => {
                    if acc.quantity > 1e-12 {
                        let sold_ratio = (tx.quantity / acc.quantity).min(1.0);
                        acc.cost_basis_eur *= 1.0 - sold_ratio;
                        acc.quantity = (acc.quantity - tx.quantity).max(0.0);
                    }
                }
            }
        }

        let mut holdings = Vec::new();
        let mut total_value_eur = 0.0;
        let mut total_invested_eur = 0.0;
        let mut total_daily_change_eur = 0.0;
        let mut last_updated: Option<DateTime<Utc>> = None;

        for (asset_id, acc) in positions {
            if acc.quantity <= 1e-9 {
                continue;
            }
            let Some(asset) = asset_map.get(asset_id) else {
                continue;
            };

            let avg_cost_eur = if acc.quantity > 0.0 {
                acc.cost_basis_eur / acc.quantity
            } else {
                0.0
            };

            let quote = quotes.get(asset_id);
            if let Some(q) = quote {
                last_updated = Some(match last_updated {
                    Some(prev) => prev.max(q.fetched_at),
                    None => q.fetched_at,
                });
            }

            let latest_history_price = histories
                .get(asset_id)
                .and_then(|pts| pts.iter().max_by_key(|p| p.date))
                .map(|p| p.price_eur);

            let (current_price_eur, daily_unit_change, daily_pct, has_live_quote) =
                if let Some(q) = quote {
                    (
                        q.price_eur,
                        q.daily_change_eur(),
                        q.daily_change_pct(),
                        true,
                    )
                } else if let Some(hp) = latest_history_price {
                    (hp, 0.0, 0.0, false)
                } else {
                    (avg_cost_eur, 0.0, 0.0, false)
                };

            let market_value_eur = acc.quantity * current_price_eur;
            let unrealized_pnl_eur = market_value_eur - acc.cost_basis_eur;
            let unrealized_pnl_pct = if acc.cost_basis_eur > 1e-9 {
                (unrealized_pnl_eur / acc.cost_basis_eur) * 100.0
            } else {
                0.0
            };
            let daily_change_eur = acc.quantity * daily_unit_change;

            total_value_eur += market_value_eur;
            total_invested_eur += acc.cost_basis_eur;
            total_daily_change_eur += daily_change_eur;

            holdings.push(HoldingSnapshot {
                asset: (*asset).clone(),
                quantity: acc.quantity,
                avg_cost_eur,
                cost_basis_eur: acc.cost_basis_eur,
                current_price_eur,
                market_value_eur,
                unrealized_pnl_eur,
                unrealized_pnl_pct,
                daily_change_eur,
                daily_change_pct: daily_pct,
                weight_pct: 0.0,
                has_live_quote,
            });
        }

        for h in &mut holdings {
            h.weight_pct = if total_value_eur > 1e-9 {
                (h.market_value_eur / total_value_eur) * 100.0
            } else {
                0.0
            };
        }
        holdings.sort_by(|a, b| {
            b.market_value_eur
                .total_cmp(&a.market_value_eur)
                .then_with(|| a.asset.id.cmp(&b.asset.id))
        });

        let total_pnl_eur = total_value_eur - total_invested_eur;
        let total_pnl_pct = if total_invested_eur > 1e-9 {
            (total_pnl_eur / total_invested_eur) * 100.0
        } else {
            0.0
        };
        let prev_portfolio_value = total_value_eur - total_daily_change_eur;
        let daily_change_pct = if prev_portfolio_value > 1e-9 {
            (total_daily_change_eur / prev_portfolio_value) * 100.0
        } else {
            0.0
        };

        let allocation_by_asset = build_allocations(
            holdings
                .iter()
                .map(|h| (h.asset.display_code(), h.market_value_eur)),
            total_value_eur,
        );
        let allocation_by_type = build_allocations(
            holdings
                .iter()
                .map(|h| (h.asset.asset_type.as_str().to_string(), h.market_value_eur)),
            total_value_eur,
        );
        let allocation_by_category = build_allocations(
            holdings.iter().map(|h| {
                let label = if h.asset.category.trim().is_empty() {
                    "Uncategorized".to_string()
                } else {
                    h.asset.category.clone()
                };
                (label, h.market_value_eur)
            }),
            total_value_eur,
        );

        let history = build_history_curve(&sorted_txs, quotes, histories, today);

        PortfolioSummary {
            total_value_eur,
            total_invested_eur,
            total_pnl_eur,
            total_pnl_pct,
            daily_change_eur: total_daily_change_eur,
            daily_change_pct,
            holdings,
            allocation_by_asset,
            allocation_by_type,
            allocation_by_category,
            history,
            last_updated,
        }
    }
}

fn build_allocations<I>(entries: I, total_value_eur: f64) -> Vec<AllocationSlice>
where
    I: IntoIterator<Item = (String, f64)>,
{
    let mut grouped: BTreeMap<String, f64> = BTreeMap::new();
    for (label, value) in entries {
        *grouped.entry(label).or_insert(0.0) += value;
    }

    let mut slices: Vec<AllocationSlice> = grouped
        .into_iter()
        .filter(|(_, value)| *value > 1e-9)
        .map(|(label, value_eur)| AllocationSlice {
            label,
            value_eur,
            weight_pct: if total_value_eur > 1e-9 {
                (value_eur / total_value_eur) * 100.0
            } else {
                0.0
            },
        })
        .collect();

    slices.sort_by(|a, b| b.value_eur.total_cmp(&a.value_eur));
    slices
}
