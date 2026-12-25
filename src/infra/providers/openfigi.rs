use crate::domain::asset::{AssetType, IsinResolution};
use crate::infra::providers::http::{build_agent, execute_post_json};
use crate::ports::market_data::{IsinResolver, ProviderError};
use serde_json::{Value, json};

const OPENFIGI_URL: &str = "https://api.openfigi.com/v3/mapping";

#[derive(Clone)]
pub struct OpenFigiClient {
    agent: ureq::Agent,
}

impl Default for OpenFigiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenFigiClient {
    pub fn new() -> Self {
        Self {
            agent: build_agent(),
        }
    }
}

impl IsinResolver for OpenFigiClient {
    fn resolve_isin(&self, isin: &str) -> Result<IsinResolution, ProviderError> {
        let normalized = isin.trim().to_ascii_uppercase();
        let body = json!([{
            "idType": "ID_ISIN",
            "idValue": normalized,
        }]);
        let req = self
            .agent
            .post(OPENFIGI_URL)
            .set("Content-Type", "application/json");
        let val = execute_post_json(req, &body, "OpenFIGI")?;
        parse_openfigi_response(&normalized, &val)
    }
}

pub fn parse_openfigi_response(isin: &str, val: &Value) -> Result<IsinResolution, ProviderError> {
    let first = val
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| ProviderError::NotFound(isin.to_string()))?;

    let items = first
        .get("data")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| ProviderError::NotFound(isin.to_string()))?;

    // Prefer primary European EUR venues (Xetra, Euronext Paris/Amsterdam, Milan, Madrid).
    let best = items
        .iter()
        .min_by_key(|item| {
            let exch = item.get("exchCode").and_then(Value::as_str).unwrap_or("");
            european_exchange_rank(exch)
        })
        .unwrap_or(&items[0]);

    let ticker = best
        .get("ticker")
        .and_then(Value::as_str)
        .unwrap_or(isin)
        .trim()
        .to_string();
    let name = best
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(isin)
        .trim()
        .to_string();
    let exch_code = best
        .get("exchCode")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let sec_type = best
        .get("securityType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    let sec_type2 = best
        .get("securityType2")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();

    let upper_name = name.to_ascii_uppercase();
    let asset_type = if upper_name.contains("ETC")
        || upper_name.contains("GOLD")
        || sec_type.contains("ETC")
        || sec_type2.contains("ETC")
    {
        AssetType::Etc
    } else {
        AssetType::Etf
    };

    let category = infer_category(&upper_name, asset_type);

    Ok(IsinResolution {
        isin: isin.to_string(),
        name,
        ticker,
        exchange: friendly_exchange_name(exch_code),
        asset_type,
        category,
        ter_pct: None,
    })
}

fn european_exchange_rank(exch_code: &str) -> u8 {
    match exch_code.to_ascii_uppercase().as_str() {
        "GY" => 0, // Xetra (EUR)
        "FP" => 1, // Euronext Paris (EUR)
        "NA" => 2, // Euronext Amsterdam (EUR)
        "IM" => 3, // Borsa Italiana (EUR)
        "SM" => 4, // Bolsa de Madrid (EUR)
        "GR" => 5, // Germany composite (EUR)
        "GF" => 6, // Frankfurt (EUR)
        "AV" => 7, // Vienna (EUR)
        "BB" => 8, // Brussels (EUR)
        "SW" | "SE" => 9,
        "LN" => 10,
        _ => 50,
    }
}

fn friendly_exchange_name(exch_code: &str) -> String {
    match exch_code.to_ascii_uppercase().as_str() {
        "GY" => "XETRA".into(),
        "FP" => "Euronext Paris".into(),
        "NA" => "Euronext Amsterdam".into(),
        "IM" => "Borsa Italiana".into(),
        "SM" => "Bolsa de Madrid".into(),
        "GR" | "GF" => "Frankfurt".into(),
        "SW" | "SE" => "SIX Swiss".into(),
        "LN" => "LSE".into(),
        other if !other.is_empty() => other.into(),
        _ => "Europe".into(),
    }
}

fn infer_category(upper_name: &str, asset_type: AssetType) -> String {
    if upper_name.contains("GOLD") || upper_name.contains("SILVER") || asset_type == AssetType::Etc {
        "Commodities / Gold".into()
    } else if upper_name.contains("OVERNIGHT")
        || upper_name.contains("CASH")
        || upper_name.contains("MONEY MARKET")
        || upper_name.contains("ESTR")
    {
        "Money Market".into()
    } else if upper_name.contains("BOND")
        || upper_name.contains("TREASURY")
        || upper_name.contains("GOVT")
    {
        "Fixed Income".into()
    } else {
        "Global Equity".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
