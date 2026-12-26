use chrono::NaiveDate;
use folio_pulse_core::domain::asset::AssetType;
use folio_pulse_core::infra::providers::coingecko::{
    parse_history_snapshot, parse_market_chart, parse_simple_price,
};
use folio_pulse_core::infra::providers::eulerpool::{parse_etf_profile, parse_price_series};
use folio_pulse_core::infra::providers::openfigi::parse_openfigi_response;
use serde_json::json;

#[test]
fn prefers_xetra_eur_listing_over_london() {
    let payload = json!([{
        "data": [
            {
                "ticker": "IWDA",
                "name": "ISHARES CORE MSCI WORLD",
                "exchCode": "LN",
                "securityType": "ETP"
            },
            {
                "ticker": "EUNL",
                "name": "ISHARES CORE MSCI WORLD",
                "exchCode": "GY",
                "securityType": "ETP"
            }
        ]
    }]);

    let resolved = parse_openfigi_response("IE00B4L5Y983", &payload).unwrap();
    assert_eq!(resolved.ticker, "EUNL");
    assert_eq!(resolved.exchange, "XETRA");
    assert_eq!(resolved.asset_type, AssetType::Etf);
    assert_eq!(resolved.category, "Global Equity");
}

#[test]
fn parses_etf_prices_eu_payload() {
    let payload = json!([
        { "date": "2026-12-19", "isin": "IE00B4L5Y983", "price_eur": 102.50 },
        { "date": "2026-12-22", "isin": "IE00B4L5Y983", "price_eur": 104.10 }
    ]);
    let points = parse_price_series(&payload);
    assert_eq!(points.len(), 2);
    assert_eq!(
        points[0].date,
        NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()
    );
    assert!((points[0].price_eur - 102.50).abs() < 1e-6);
    assert!((points[1].price_eur - 104.10).abs() < 1e-6);
}

#[test]
fn parses_etf_quotes_fallback_payload() {
    let payload = json!({
        "data": [
            { "date": "2026-01-02T00:00:00Z", "price": 124.50, "open": 124.10 }
        ]
    });
    let points = parse_price_series(&payload);
    assert_eq!(points.len(), 1);
    assert!((points[0].price_eur - 124.50).abs() < 1e-6);
}

#[test]
fn parses_etf_profile_payload() {
    let payload = json!({
        "isin": "IE00B4L5Y983",
        "symbol": "EUNL.DE",
        "name": "iShares Core MSCI World UCITS ETF",
        "assetClass": "Equity",
        "investmentSegment": "Global Developed",
        "expenseRatio": 0.2
    });
    let res = parse_etf_profile("IE00B4L5Y983", &payload).unwrap();
    assert_eq!(res.name, "iShares Core MSCI World UCITS ETF");
    assert_eq!(res.category, "Global Developed");
    assert_eq!(res.ter_pct, Some(0.2));
    assert_eq!(res.asset_type, AssetType::Etf);
}

#[test]
fn parses_coingecko_simple_price() {
    let payload = json!({
        "bitcoin": {
            "eur": 88420.5,
            "eur_24h_change": 2.34
        }
    });
    let q = parse_simple_price("BTC", "bitcoin", &payload).unwrap();
    assert!((q.price_eur - 88420.5).abs() < 1e-6);
    assert_eq!(q.change_24h_pct, Some(2.34));
}

#[test]
fn parses_coingecko_market_chart_into_daily_points() {
    let payload = json!({
        "prices": [
            [1735689600000.0, 90100.0],
            [1735732800000.0, 90500.0],
            [1735776000000.0, 91200.0]
        ]
    });
    let points = parse_market_chart(&payload);
    assert_eq!(points.len(), 2);
    assert!((points[0].price_eur - 90500.0).abs() < 1e-6);
    assert!((points[1].price_eur - 91200.0).abs() < 1e-6);
}

#[test]
fn parses_coingecko_history_snapshot() {
    let payload = json!({
        "market_data": {
            "current_price": {
                "eur": 78500.25
            }
        }
    });
    let price = parse_history_snapshot(&payload).unwrap();
    assert!((price - 78500.25).abs() < 1e-6);
}
