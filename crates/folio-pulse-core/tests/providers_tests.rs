use chrono::NaiveDate;
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::infra::providers::coingecko::{
    CoinGeckoClient, bitcoin_coin_id, parse_history_snapshot, parse_market_chart,
    parse_simple_price,
};
use folio_pulse_core::infra::providers::composite::{
    CompositeIsinResolver, CompositeMarketDataProvider,
};
use folio_pulse_core::infra::providers::eulerpool::{
    EulerpoolClient, parse_etf_profile, parse_price_series,
};
use folio_pulse_core::infra::providers::openfigi::{OpenFigiClient, parse_openfigi_response};
use folio_pulse_core::ports::market_data::{IsinResolver, MarketDataProvider, ProviderError};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct MockHttpServer {
    base_url: String,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockHttpServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> (u16, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_bg = shutdown.clone();
        let handler = Arc::new(handler);

        let handle = thread::spawn(move || {
            while !shutdown_bg.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req_str = String::from_utf8_lossy(&buf[..n]);
                        let path = req_str
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/");
                        let (status, body) = handler(path);
                        let reason = match status {
                            200 => "OK",
                            401 => "Unauthorized",
                            404 => "Not Found",
                            429 => "Too Many Requests",
                            _ => "Internal Server Error",
                        };
                        let resp = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            shutdown,
            handle: Some(handle),
        }
    }
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn etf_asset() -> Asset {
    Asset {
        id: "IE00B4L5Y983".into(),
        name: "MSCI World".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.2),
    }
}

fn btc_asset() -> Asset {
    Asset::bitcoin()
}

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
fn parses_coingecko_simple_price_chart_history_and_enforces_bitcoin_only() {
    let payload = json!({
        "bitcoin": {
            "eur": 88420.5,
            "eur_24h_change": 2.34
        }
    });
    let q = parse_simple_price("BTC", "bitcoin", &payload).unwrap();
    assert!((q.price_eur - 88420.5).abs() < 1e-6);
    assert_eq!(q.change_24h_pct, Some(2.34));

    let chart = json!({
        "prices": [
            [1735689600000.0],
            [1735689600000.0, 0.0],
            [1735689600000.0, -50.0],
            [1735689600000.0, 90100.0],
            [1735732800000.0, 90500.0],
            [1735776000000.0, 91200.0]
        ]
    });
    let points = parse_market_chart(&chart);
    assert_eq!(points.len(), 2);

    let snapshot = json!({
        "market_data": { "current_price": { "eur": 78500.25 } }
    });
    assert!((parse_history_snapshot(&snapshot).unwrap() - 78500.25).abs() < 1e-6);

    let zero_snapshot = json!({
        "market_data": { "current_price": { "eur": 0.0 } }
    });
    assert!(parse_history_snapshot(&zero_snapshot).is_err());

    assert_eq!(bitcoin_coin_id(&btc_asset()).unwrap(), "bitcoin");
    assert!(matches!(
        bitcoin_coin_id(&etf_asset()),
        Err(ProviderError::NotFound(id)) if id == "IE00B4L5Y983"
    ));
}

#[test]
fn mock_http_providers_and_composite_routing_work_offline() {
    let server = MockHttpServer::start(|path| {
        if path.starts_with("/v3/mapping") {
            (
                200,
                json!([{
                    "data": [{
                        "ticker": "EUNL",
                        "name": "ISHARES CORE MSCI WORLD",
                        "exchCode": "GY",
                        "securityType": "ETP"
                    }]
                }])
                .to_string(),
            )
        } else if path.starts_with("/etf/profile/") {
            (
                200,
                json!({
                    "isin": "IE00B4L5Y983",
                    "symbol": "EUNL.DE",
                    "name": "iShares Core MSCI World UCITS ETF",
                    "assetClass": "Equity",
                    "investmentSegment": "Global Developed",
                    "expenseRatio": 0.20
                })
                .to_string(),
            )
        } else if path.starts_with("/funds/etf-prices-eu") {
            (
                200,
                json!([
                    { "date": "2026-03-01", "price_eur": 100.0 },
                    { "date": "2026-03-02", "price_eur": 102.5 }
                ])
                .to_string(),
            )
        } else if path.starts_with("/etf/quotes/") {
            (
                200,
                json!({ "data": [{ "date": "2026-03-02T00:00:00Z", "price": 103.0 }] }).to_string(),
            )
        } else if path.starts_with("/simple/price?ids=bitcoin&") {
            (
                200,
                json!({ "bitcoin": { "eur": 89000.0, "eur_24h_change": 1.8 } }).to_string(),
            )
        } else if path.starts_with("/coins/bitcoin/market_chart/range") {
            (
                200,
                json!({ "prices": [[1772323200000.0, 88000.0], [1772409600000.0, 89000.0]] })
                    .to_string(),
            )
        } else if path.starts_with("/coins/bitcoin/history?") {
            (
                200,
                json!({ "market_data": { "current_price": { "eur": 87500.0 } } }).to_string(),
            )
        } else {
            (404, json!({ "error": "not found" }).to_string())
        }
    });

    let eulerpool = EulerpoolClient::new("test_ep_key".into()).with_base_url(&server.base_url);
    let coingecko = CoinGeckoClient::new(String::new()).with_base_url(&server.base_url);
    let openfigi = OpenFigiClient::new().with_url(format!("{}/v3/mapping", server.base_url));

    let resolver = CompositeIsinResolver::new(openfigi, eulerpool.clone());
    let resolved = resolver.resolve_isin("IE00B4L5Y983").unwrap();
    assert_eq!(resolved.ticker, "EUNL");
    assert_eq!(resolved.exchange, "XETRA");
    assert_eq!(resolved.ter_pct, Some(0.20));

    // Start composite with empty Eulerpool key to verify update_api_keys actually propagates keys.
    let eulerpool_for_composite = EulerpoolClient::new(String::new()).with_base_url(&server.base_url);
    let composite = CompositeMarketDataProvider::new(eulerpool_for_composite, coingecko.clone());
    assert!(matches!(
        composite.fetch_latest_quote(&etf_asset()),
        Err(ProviderError::MissingApiKey("Eulerpool"))
    ));
    composite.update_api_keys("test_ep_key".into(), "test_cg_key".into());

    let etf = etf_asset();
    let btc = btc_asset();
    let d1 = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();

    // ETF paths via Eulerpool
    let etf_quote = composite.fetch_latest_quote(&etf).unwrap();
    assert!((etf_quote.price_eur - 102.5).abs() < 1e-6);
    assert_eq!(etf_quote.prev_close_eur, Some(100.0));
    let etf_hist = composite.fetch_price_history(&etf, d1, d2).unwrap();
    assert_eq!(etf_hist.len(), 2);
    let etf_on_date = composite.fetch_price_on_date(&etf, d2).unwrap();
    assert!((etf_on_date.price_eur - 102.5).abs() < 1e-6);

    // Bitcoin paths via CoinGecko (strictly queries `bitcoin` even if coingecko_id is unset)
    let mut btc_no_cg_id = btc.clone();
    btc_no_cg_id.coingecko_id = None;
    let btc_quote = composite.fetch_latest_quote(&btc_no_cg_id).unwrap();
    assert!((btc_quote.price_eur - 89_000.0).abs() < 1e-6);
    let btc_hist = composite.fetch_price_history(&btc, d1, d2).unwrap();
    assert!(!btc_hist.is_empty());
    let btc_on_date = composite.fetch_price_on_date(&btc, d2).unwrap();
    assert!((btc_on_date.price_eur - 87_500.0).abs() < 1e-6);

    // CoinGecko strictly rejects non-Bitcoin asset types
    assert!(matches!(
        coingecko.fetch_latest_quote(&etf),
        Err(ProviderError::NotFound(_))
    ));
    assert!(matches!(
        coingecko.fetch_price_history(&etf, d1, d2),
        Err(ProviderError::NotFound(_))
    ));
    assert!(matches!(
        coingecko.fetch_price_on_date(&etf, d2),
        Err(ProviderError::NotFound(_))
    ));
}

#[test]
fn mock_http_providers_handle_fallbacks_and_error_statuses() {
    let server = MockHttpServer::start(|path| {
        if path.starts_with("/funds/etf-prices-eu") {
            (404, json!({}).to_string())
        } else if path.starts_with("/etf/quotes/") {
            (
                200,
                json!({ "data": [{ "date": "2026-03-02T00:00:00Z", "price": 111.0 }] }).to_string(),
            )
        } else if path.contains("/history?") {
            (429, json!({ "error": "rate limit" }).to_string())
        } else if path.contains("/market_chart/range") {
            (
                200,
                json!({ "prices": [[1772409600000.0, 90000.0]] }).to_string(),
            )
        } else if path.starts_with("/etf/profile/BAD401") {
            (401, json!({ "error": "unauthorized" }).to_string())
        } else if path.starts_with("/etf/profile/BAD500") {
            (500, json!({ "error": "server err" }).to_string())
        } else {
            (404, json!({}).to_string())
        }
    });

    // Missing API key guard on Eulerpool
    let ep_no_key = EulerpoolClient::new(String::new()).with_base_url(&server.base_url);
    assert!(!ep_no_key.has_api_key());
    assert!(matches!(
        ep_no_key.fetch_etf_profile("IE00B4L5Y983"),
        Err(ProviderError::MissingApiKey("Eulerpool"))
    ));

    // Eulerpool fallback from etf-prices-eu 404 -> etf/quotes 200
    let ep = EulerpoolClient::new("key".into()).with_base_url(&server.base_url);
    let d1 = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
    let pts = ep.fetch_price_history(&etf_asset(), d1, d2).unwrap();
    assert_eq!(pts.len(), 1);
    assert!((pts[0].price_eur - 111.0).abs() < 1e-6);

    // HTTP 401 & 500 error mapping
    assert!(matches!(
        ep.fetch_etf_profile("BAD401"),
        Err(ProviderError::Network(_))
    ));
    assert!(matches!(
        ep.fetch_etf_profile("BAD500"),
        Err(ProviderError::Network(_))
    ));

    // CoinGecko history 429 falls back cleanly to market_chart/range
    let cg = CoinGeckoClient::new(String::new()).with_base_url(&server.base_url);
    let point = cg.fetch_price_on_date(&btc_asset(), d2).unwrap();
    assert!((point.price_eur - 90_000.0).abs() < 1e-6);
}

#[test]
fn coingecko_sends_updated_api_key_and_valid_range_timestamps() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_bg = shutdown.clone();
    let seen_key = Arc::new(AtomicBool::new(false));
    let seen_range_ok = Arc::new(AtomicBool::new(false));
    let seen_key_bg = seen_key.clone();
    let seen_range_bg = seen_range_ok.clone();

    let handle = thread::spawn(move || {
        while !shutdown_bg.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.to_ascii_lowercase().contains("x-cg-demo-api-key: rotated_cg_key") {
                        seen_key_bg.store(true, Ordering::SeqCst);
                    }
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let body = if path.contains("/market_chart/range") {
                        let from_ts: i64 = path
                            .split("from=")
                            .nth(1)
                            .and_then(|s| s.split('&').next())
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                        let to_ts: i64 = path
                            .split("to=")
                            .nth(1)
                            .and_then(|s| s.split('&').next())
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                        if to_ts > from_ts && (to_ts - from_ts) >= 86_400 {
                            seen_range_bg.store(true, Ordering::SeqCst);
                        }
                        json!({ "prices": [[1772409600000.0, 90000.0]] }).to_string()
                    } else {
                        json!({ "bitcoin": { "eur": 91000.0, "eur_24h_change": 1.0 } }).to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let cg = CoinGeckoClient::new(String::new()).with_base_url(format!("http://{addr}"));
    cg.set_api_key("rotated_cg_key".into());
    let btc = btc_asset();
    let _ = cg.fetch_latest_quote(&btc).unwrap();

    let today = chrono::Utc::now().date_naive();
    let from = today - chrono::Duration::days(10);
    let hist = cg.fetch_price_history(&btc, from, today).unwrap();
    shutdown.store(true, Ordering::SeqCst);
    let _ = handle.join();

    assert!(!hist.is_empty());
    assert!(seen_key.load(Ordering::SeqCst));
    assert!(seen_range_ok.load(Ordering::SeqCst));
}
