use crate::domain::asset::{Asset, AssetType, IsinResolution};
use crate::domain::quote::{PricePoint, Quote};
use crate::infra::providers::http::{build_agent, execute_json};
use crate::ports::market_data::ProviderError;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

const BASE_URL: &str = "https://api.eulerpool.com/api/1";

#[derive(Clone)]
pub struct EulerpoolClient {
    agent: ureq::Agent,
    api_key: Arc<RwLock<String>>,
    base_url: String,
}

impl EulerpoolClient {
    pub fn new(initial_api_key: String) -> Self {
        Self {
            agent: build_agent(),
            api_key: Arc::new(RwLock::new(initial_api_key)),
            base_url: BASE_URL.to_string(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn set_api_key(&self, api_key: String) {
        if let Ok(mut guard) = self.api_key.write() {
            *guard = api_key;
        }
    }

    pub fn has_api_key(&self) -> bool {
        self.api_key
            .read()
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false)
    }

    fn require_key(&self) -> Result<String, ProviderError> {
        let key = self
            .api_key
            .read()
            .map(|k| k.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() {
            Err(ProviderError::MissingApiKey("Eulerpool"))
        } else {
            Ok(key)
        }
    }

    pub fn fetch_etf_profile(&self, isin: &str) -> Result<IsinResolution, ProviderError> {
        let key = self.require_key()?;
        let normalized = isin.trim().to_ascii_uppercase();
        let url = format!("{}/etf/profile/{normalized}", self.base_url);
        let req = self
            .agent
            .get(&url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Accept", "application/json");
        let val = execute_json(req, "Eulerpool")?;
        parse_etf_profile(&normalized, &val)
    }

    pub fn fetch_price_history(
        &self,
        asset: &Asset,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<PricePoint>, ProviderError> {
        let key = self.require_key()?;
        let identifier = asset.isin.as_deref().unwrap_or(&asset.id);

        // Primary endpoint: daily EUR prices for European ETFs/ETCs/ETNs.
        let eu_url = format!(
            "{}/funds/etf-prices-eu?identifier={identifier}&from={}&to={}&limit=2000",
            self.base_url,
            from.format("%Y-%m-%d"),
            to.format("%Y-%m-%d"),
        );
        let eu_req = self
            .agent
            .get(&eu_url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Accept", "application/json");

        if let Ok(val) = execute_json(eu_req, "Eulerpool") {
            let points = parse_price_series(&val);
            if !points.is_empty() {
                return Ok(points);
            }
        }

        // Fallback endpoint: ETF quotes by ISIN/ticker with ms epoch bounds.
        let start_ms = from
            .and_hms_opt(0, 0, 0)
            .map(|dt| dt.and_utc().timestamp_millis())
            .unwrap_or(0);
        let end_ms = to
            .and_hms_opt(23, 59, 59)
            .map(|dt| dt.and_utc().timestamp_millis())
            .unwrap_or(0);

        let quotes_url = format!(
            "{}/etf/quotes/{identifier}?startdate={start_ms}&enddate={end_ms}",
            self.base_url
        );
        let quotes_req = self
            .agent
            .get(&quotes_url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Accept", "application/json");
        let val = execute_json(quotes_req, "Eulerpool")?;
        let points = parse_price_series(&val);
        if points.is_empty() {
            return Err(ProviderError::NotFound(identifier.to_string()));
        }
        Ok(points)
    }

    pub fn fetch_latest_quote(&self, asset: &Asset) -> Result<Quote, ProviderError> {
        let today = Utc::now().date_naive();
        let from = today - Duration::days(14);
        let points = self.fetch_price_history(asset, from, today)?;
        let last = points
            .last()
            .ok_or_else(|| ProviderError::NotFound(asset.id.clone()))?;
        let prev = if points.len() >= 2 {
            Some(points[points.len() - 2].price_eur)
        } else {
            None
        };
        Ok(Quote {
            asset_id: asset.id.clone(),
            price_eur: last.price_eur,
            prev_close_eur: prev,
            change_24h_pct: None,
            fetched_at: Utc::now(),
        })
    }

    pub fn fetch_price_on_date(
        &self,
        asset: &Asset,
        date: NaiveDate,
    ) -> Result<PricePoint, ProviderError> {
        // Look back up to 10 days to handle weekends and European exchange holidays.
        let from = date - Duration::days(10);
        let points = self.fetch_price_history(asset, from, date)?;
        points
            .into_iter()
            .filter(|p| p.date <= date)
            .max_by_key(|p| p.date)
            .ok_or_else(|| ProviderError::NotFound(format!("{} on {date}", asset.id)))
    }
}

pub fn parse_price_series(val: &Value) -> Vec<PricePoint> {
    let items = extract_array(val);
    let mut by_date: BTreeMap<NaiveDate, f64> = BTreeMap::new();

    for item in items {
        let Some(date) = extract_date(item) else {
            continue;
        };
        let Some(price) = extract_price(item) else {
            continue;
        };
        if price > 0.0 && price.is_finite() {
            by_date.insert(date, price);
        }
    }

    by_date
        .into_iter()
        .map(|(date, price_eur)| PricePoint { date, price_eur })
        .collect()
}

pub fn parse_etf_profile(isin: &str, val: &Value) -> Result<IsinResolution, ProviderError> {
    let obj = val.get("data").unwrap_or(val);
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ProviderError::NotFound(isin.to_string()))?
        .trim()
        .to_string();

    let symbol = obj
        .get("symbol")
        .and_then(Value::as_str)
        .unwrap_or(isin)
        .trim()
        .to_string();

    let asset_class = obj
        .get("assetClass")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let segment = obj
        .get("investmentSegment")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();

    let upper_name = name.to_ascii_uppercase();
    let asset_type = if upper_name.contains("ETC")
        || asset_class.eq_ignore_ascii_case("commodities")
        || asset_class.eq_ignore_ascii_case("commodity")
    {
        AssetType::Etc
    } else {
        AssetType::Etf
    };

    let category = if !segment.is_empty() {
        segment.to_string()
    } else if !asset_class.is_empty() {
        asset_class.to_string()
    } else {
        "European ETF".to_string()
    };

    let ter_pct = obj.get("expenseRatio").and_then(Value::as_f64);

    Ok(IsinResolution {
        isin: isin.to_string(),
        name,
        ticker: symbol,
        exchange: "Europe".to_string(),
        asset_type,
        category,
        ter_pct,
    })
}

fn extract_array(val: &Value) -> &[Value] {
    if let Some(arr) = val.as_array() {
        return arr;
    }
    for key in ["data", "prices", "quotes", "items", "results"] {
        if let Some(arr) = val.get(key).and_then(Value::as_array) {
            return arr;
        }
    }
    &[]
}

fn extract_date(item: &Value) -> Option<NaiveDate> {
    for key in ["date", "timestamp", "t"] {
        if let Some(v) = item.get(key) {
            if let Some(s) = v.as_str()
                && let Ok(d) = NaiveDate::parse_from_str(s.get(..10).unwrap_or(s), "%Y-%m-%d")
            {
                return Some(d);
            } else if let Some(ts) = v.as_i64() {
                let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
                if let Some(dt) = DateTime::<Utc>::from_timestamp(secs, 0) {
                    return Some(dt.date_naive());
                }
            }
        }
    }
    None
}

fn extract_price(item: &Value) -> Option<f64> {
    for key in ["price_eur", "priceEur", "price", "close", "nav", "c"] {
        if let Some(v) = item.get(key) {
            if let Some(n) = v.as_f64() {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.parse::<f64>()
            {
                return Some(n);
            }
        }
    }
    None
}
