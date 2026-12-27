use super::*;
use crate::domain::asset::{Asset, AssetType};
use crate::domain::quote::{PricePoint, Quote};
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::{NaiveDate, Utc};
use std::collections::HashMap;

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
            exchange: "CoinGecko".into(),
            coingecko_id: Some("bitcoin".into()),
            asset_type: AssetType::Bitcoin,
            category: "Bitcoin".into(),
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

    assert!((summary.total_invested_eur - 1200.0).abs() < 1e-6);
    assert!((summary.total_value_eur - 1350.0).abs() < 1e-6);
    assert!((summary.total_pnl_eur - 150.0).abs() < 1e-6);
    assert!((summary.total_pnl_pct - 12.5).abs() < 1e-6);
    assert_eq!(summary.holdings.len(), 2);
    assert_eq!(summary.holdings[0].asset.id, "BTC");
    assert!((summary.holdings[0].weight_pct - (900.0 / 1350.0 * 100.0)).abs() < 1e-4);
    assert_eq!(summary.allocation_by_category.len(), 2);
    assert_eq!(summary.history.len(), 5);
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
