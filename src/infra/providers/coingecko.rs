use crate::domain::asset::{Asset, CryptoCandidate};
use crate::domain::quote::{PricePoint, Quote};
use crate::infra::providers::http::{build_agent, execute_json};
use crate::ports::market_data::{CryptoSearchProvider, ProviderError};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

const COINGECKO_BASE: &str = "https://api.coingecko.com/api/v3";

#[derive(Clone)]
pub struct CoinGeckoClient {
    agent: ureq::Agent,
    api_key: Arc<RwLock<String>>,
}

impl CoinGeckoClient {
    pub fn new(initial_api_key: String) -> Self {
        Self {
            agent: build_agent(),
            api_key: Arc::new(RwLock::new(initial_api_key)),
        }
    }

    pub fn set_api_key(&self, api_key: String) {
        if let Ok(mut guard) = self.api_key.write() {
            *guard = api_key;
        }
    }

    fn apply_auth(&self, req: ureq::Request) -> ureq::Request {
        let key = self
            .api_key
            .read()
            .map(|k| k.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() {
            req
        } else {
            req.set("x-cg-demo-api-key", &key)
        }
    }

    pub fn fetch_latest_quote(&self, asset: &Asset) -> Result<Quote, ProviderError> {
        let coin_id = resolve_coingecko_id(asset);
        let url = format!(
            "{COINGECKO_BASE}/simple/price?ids={coin_id}&vs_currencies=eur&include_24hr_change=true"
        );
        let req = self.apply_auth(self.agent.get(&url));
        let val = execute_json(req, "CoinGecko")?;
        parse_simple_price(&asset.id, &coin_id, &val)
    }

    pub fn fetch_price_history(
        &self,
        asset: &Asset,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<PricePoint>, ProviderError> {
        let coin_id = resolve_coingecko_id(asset);
        // CoinGecko free/demo market_chart/range supports up to 365 days per call.
        let earliest_allowed = Utc::now().date_naive() - Duration::days(364);
        let effective_from = from.max(earliest_allowed);
        let from_ts = effective_from
            .and_hms_opt(0, 0, 0)
            .map(|dt| dt.and_utc().timestamp())
            .unwrap_or(0);
        let to_ts = (to + Duration::days(1))
            .and_hms_opt(0, 0, 0)
            .map(|dt| dt.and_utc().timestamp())
            .unwrap_or(0);

        let url = format!(
            "{COINGECKO_BASE}/coins/{coin_id}/market_chart/range?vs_currency=eur&from={from_ts}&to={to_ts}"
        );
        let req = self.apply_auth(self.agent.get(&url));
        let val = execute_json(req, "CoinGecko")?;
        let points = parse_market_chart(&val);
        if points.is_empty() {
            return Err(ProviderError::NotFound(coin_id));
        }
        Ok(points)
    }

    pub fn fetch_price_on_date(
        &self,
        asset: &Asset,
        date: NaiveDate,
    ) -> Result<PricePoint, ProviderError> {
        let coin_id = resolve_coingecko_id(asset);

        // Try exact calendar date snapshot first (works even for dates > 365 days ago).
        let date_str = date.format("%d-%m-%Y").to_string();
        let url = format!("{COINGECKO_BASE}/coins/{coin_id}/history?date={date_str}&localization=false");
        let req = self.apply_auth(self.agent.get(&url));
        if let Ok(val) = execute_json(req, "CoinGecko")
            && let Ok(price) = parse_history_snapshot(&val)
        {
            return Ok(PricePoint {
                date,
                price_eur: price,
            });
        }

        // Fallback to range query around the target date.
        let from = date - Duration::days(2);
        let to = date + Duration::days(1);
        let points = self.fetch_price_history(asset, from, to)?;
        points
            .into_iter()
            .filter(|p| p.date <= date)
            .max_by_key(|p| p.date)
            .ok_or_else(|| ProviderError::NotFound(format!("{coin_id} on {date}")))
    }
}

impl CryptoSearchProvider for CoinGeckoClient {
    fn search_crypto(&self, query: &str) -> Result<Vec<CryptoCandidate>, ProviderError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(default_crypto_candidates());
        }
        let encoded = q.replace(' ', "%20");
        let url = format!("{COINGECKO_BASE}/search?query={encoded}");
        let req = self.apply_auth(self.agent.get(&url));
        let val = execute_json(req, "CoinGecko")?;
        Ok(parse_search_results(&val))
    }
}

pub fn default_crypto_candidates() -> Vec<CryptoCandidate> {
    vec![
        CryptoCandidate {
            symbol: "BTC".into(),
            name: "Bitcoin".into(),
            coingecko_id: "bitcoin".into(),
        },
        CryptoCandidate {
            symbol: "ETH".into(),
            name: "Ethereum".into(),
            coingecko_id: "ethereum".into(),
        },
        CryptoCandidate {
            symbol: "SOL".into(),
            name: "Solana".into(),
            coingecko_id: "solana".into(),
        },
    ]
}

pub fn resolve_coingecko_id(asset: &Asset) -> String {
    if let Some(id) = asset.coingecko_id.as_deref()
        && !id.trim().is_empty()
    {
        return id.trim().to_ascii_lowercase();
    }
    match asset.ticker.to_ascii_uppercase().as_str() {
        "BTC" | "XBT" => "bitcoin".into(),
        "ETH" => "ethereum".into(),
        "SOL" => "solana".into(),
        "ADA" => "cardano".into(),
        "XRP" => "ripple".into(),
        "LTC" => "litecoin".into(),
        "DOT" => "polkadot".into(),
        "LINK" => "chainlink".into(),
        other => other.to_ascii_lowercase(),
    }
}

pub fn parse_simple_price(
    asset_id: &str,
    coin_id: &str,
    val: &Value,
) -> Result<Quote, ProviderError> {
    let entry = val
        .get(coin_id)
        .ok_or_else(|| ProviderError::NotFound(coin_id.to_string()))?;
    let price_eur = entry
        .get("eur")
        .and_then(Value::as_f64)
        .ok_or_else(|| ProviderError::Parse {
            provider: "CoinGecko",
            detail: "missing eur price".into(),
        })?;
    let change_24h_pct = entry.get("eur_24h_change").and_then(Value::as_f64);
    Ok(Quote {
        asset_id: asset_id.to_string(),
        price_eur,
        prev_close_eur: None,
        change_24h_pct,
        fetched_at: Utc::now(),
    })
}

pub fn parse_market_chart(val: &Value) -> Vec<PricePoint> {
    let Some(prices) = val.get("prices").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut by_date: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for pair in prices {
        let Some(arr) = pair.as_array() else {
            continue;
        };
        if arr.len() < 2 {
            continue;
        }
        let Some(ts_ms) = arr[0].as_f64() else {
            continue;
        };
        let Some(price) = arr[1].as_f64() else {
            continue;
        };
        if price <= 0.0 || !price.is_finite() {
            continue;
        }
        let secs = (ts_ms / 1000.0) as i64;
        if let Some(dt) = DateTime::<Utc>::from_timestamp(secs, 0) {
            by_date.insert(dt.date_naive(), price);
        }
    }
    by_date
        .into_iter()
        .map(|(date, price_eur)| PricePoint { date, price_eur })
        .collect()
}

pub fn parse_history_snapshot(val: &Value) -> Result<f64, ProviderError> {
    val.get("market_data")
        .and_then(|m| m.get("current_price"))
        .and_then(|p| p.get("eur"))
        .and_then(Value::as_f64)
        .filter(|p| *p > 0.0 && p.is_finite())
        .ok_or_else(|| ProviderError::Parse {
            provider: "CoinGecko",
            detail: "missing market_data.current_price.eur".into(),
        })
}

pub fn parse_search_results(val: &Value) -> Vec<CryptoCandidate> {
    val.get("coins")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(8)
                .filter_map(|c| {
                    let id = c.get("id")?.as_str()?.to_string();
                    let name = c.get("name")?.as_str()?.to_string();
                    let symbol = c.get("symbol")?.as_str()?.to_ascii_uppercase();
                    Some(CryptoCandidate {
                        symbol,
                        name,
                        coingecko_id: id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
