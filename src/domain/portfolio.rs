use crate::domain::asset::Asset;
use crate::domain::quote::{PricePoint, Quote};
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use std::collections::{BTreeMap, HashMap};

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

        // Aggregate positions using weighted-average cost basis.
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

        // Compute weights & sort largest position first.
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

#[derive(Default)]
struct PositionAcc {
    quantity: f64,
    cost_basis_eur: f64,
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

fn build_history_curve(
    sorted_txs: &[&Transaction],
    quotes: &HashMap<String, Quote>,
    histories: &HashMap<String, Vec<PricePoint>>,
    today: NaiveDate,
) -> Vec<PortfolioHistoryPoint> {
    let Some(first_date) = sorted_txs.first().map(|t| t.date) else {
        return Vec::new();
    };
    let end_date = today.max(first_date);

    // Build sorted per-asset price maps for fast carry-forward lookup.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset::AssetType;

    fn sample_assets() -> Vec<Asset> {
        vec![
            Asset {
                id: "IE00B4L5Y983".into(),
                name: "iShares Core MSCI World UCITS ETF".into(),
                isin: Some("IE00B4L5Y983".into()),
                ticker: "EUNL".into(),
                exchange: "XETRA".into(),
                coingecko_id: None,
                asset_type: AssetType::Etf,
                category: "Global Equity".into(),
                ter_pct: Some(0.20),
            },
            Asset {
                id: "BTC".into(),
                name: "Bitcoin".into(),
                isin: None,
                ticker: "BTC".into(),
                exchange: "CRYPTO".into(),
                coingecko_id: Some("bitcoin".into()),
                asset_type: AssetType::Crypto,
                category: "Crypto".into(),
                ter_pct: None,
            },
        ]
    }

    #[test]
    fn computes_eur_valuation_allocations_and_history() {
        let assets = sample_assets();
        let d1 = NaiveDate::from_ymd_opt(2026, 1, 10).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 1, 12).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();

        let txs = vec![
            Transaction {
                id: 1,
                asset_id: "IE00B4L5Y983".into(),
                kind: TransactionKind::Buy,
                date: d1,
                quantity: 10.0,
                unit_price_eur: 40.0,
                fee_eur: 0.0,
                notes: String::new(),
            },
            Transaction {
                id: 2,
                asset_id: "BTC".into(),
                kind: TransactionKind::Buy,
                date: d2,
                quantity: 0.01,
                unit_price_eur: 80_000.0,
                fee_eur: 0.0,
                notes: String::new(),
            },
        ];

        let mut quotes = HashMap::new();
        quotes.insert(
            "IE00B4L5Y983".into(),
            Quote {
                asset_id: "IE00B4L5Y983".into(),
                price_eur: 45.0,
                prev_close_eur: Some(44.0),
                change_24h_pct: None,
                fetched_at: Utc::now(),
            },
        );
        quotes.insert(
            "BTC".into(),
            Quote {
                asset_id: "BTC".into(),
                price_eur: 90_000.0,
                prev_close_eur: None,
                change_24h_pct: Some(5.0),
                fetched_at: Utc::now(),
            },
        );

        let mut histories = HashMap::new();
        histories.insert(
            "IE00B4L5Y983".into(),
            vec![
                PricePoint {
                    date: d1,
                    price_eur: 40.0,
                },
                PricePoint {
                    date: d2,
                    price_eur: 42.0,
                },
            ],
        );

        let summary = PortfolioValuationEngine::compute(&assets, &txs, &quotes, &histories, today);

        // Total invested: 400 + 800 = 1200 EUR
        // Total value: 450 + 900 = 1350 EUR
        assert!((summary.total_invested_eur - 1200.0).abs() < 1e-6);
        assert!((summary.total_value_eur - 1350.0).abs() < 1e-6);
        assert!((summary.total_pnl_eur - 150.0).abs() < 1e-6);
        assert!((summary.total_pnl_pct - 12.5).abs() < 1e-6);
        assert_eq!(summary.holdings.len(), 2);
        assert_eq!(summary.holdings[0].asset.id, "BTC");
        assert!((summary.holdings[0].weight_pct - (900.0 / 1350.0 * 100.0)).abs() < 1e-4);
        assert_eq!(summary.allocation_by_category.len(), 2);
        assert_eq!(summary.history.len(), 5); // Jan 10..=14
        assert!((summary.history.last().unwrap().market_value_eur - 1350.0).abs() < 1e-6);
    }

    #[test]
    fn partial_sell_reduces_cost_basis_proportionally() {
        let assets = sample_assets();
        let d1 = NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 2, 5).unwrap();

        let txs = vec![
            Transaction {
                id: 1,
                asset_id: "IE00B4L5Y983".into(),
                kind: TransactionKind::Buy,
                date: d1,
                quantity: 10.0,
                unit_price_eur: 50.0,
                fee_eur: 0.0,
                notes: String::new(),
            },
            Transaction {
                id: 2,
                asset_id: "IE00B4L5Y983".into(),
                kind: TransactionKind::Sell,
                date: d2,
                quantity: 4.0,
                unit_price_eur: 60.0,
                fee_eur: 0.0,
                notes: String::new(),
            },
        ];

        let mut quotes = HashMap::new();
        quotes.insert(
            "IE00B4L5Y983".into(),
            Quote {
                asset_id: "IE00B4L5Y983".into(),
                price_eur: 60.0,
                prev_close_eur: Some(60.0),
                change_24h_pct: None,
                fetched_at: Utc::now(),
            },
        );

        let summary =
            PortfolioValuationEngine::compute(&assets, &txs, &quotes, &HashMap::new(), d2);
        assert_eq!(summary.holdings.len(), 1);
        assert!((summary.holdings[0].quantity - 6.0).abs() < 1e-6);
        assert!((summary.holdings[0].cost_basis_eur - 300.0).abs() < 1e-6);
        assert!((summary.holdings[0].market_value_eur - 360.0).abs() < 1e-6);
    }
}
