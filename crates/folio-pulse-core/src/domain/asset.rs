use serde::{Deserialize, Serialize};
use std::fmt;

pub const BITCOIN_ASSET_ID: &str = "BTC";
pub const BITCOIN_COINGECKO_ID: &str = "bitcoin";

/// Returns true if `input` matches a recognized Bitcoin symbol (`BTC`, `XBT`, `BITCOIN`)
/// case-insensitively.
pub fn is_bitcoin_symbol(input: &str) -> bool {
    matches!(
        input.trim().to_ascii_uppercase().as_str(),
        "BTC" | "XBT" | "BITCOIN"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetType {
    Etf,
    Etc,
    #[serde(alias = "Crypto")]
    Bitcoin,
}

impl AssetType {
    pub const ALL: [AssetType; 3] = [AssetType::Etf, AssetType::Etc, AssetType::Bitcoin];

    pub fn as_str(self) -> &'static str {
        match self {
            AssetType::Etf => "ETF",
            AssetType::Etc => "ETC",
            AssetType::Bitcoin => "Bitcoin",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "ETC" => AssetType::Etc,
            "BITCOIN" | "BTC" | "CRYPTO" => AssetType::Bitcoin,
            _ => AssetType::Etf,
        }
    }

    pub fn is_bitcoin(self) -> bool {
        matches!(self, AssetType::Bitcoin)
    }
}

impl fmt::Display for AssetType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Canonical asset tracked in the EUR portfolio.
/// For European ETFs/ETCs, `id` is the uppercase ISIN (e.g. `IE00B4L5Y983`).
/// For Bitcoin, `id` is `BTC`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub isin: Option<String>,
    pub ticker: String,
    pub exchange: String,
    pub coingecko_id: Option<String>,
    pub asset_type: AssetType,
    pub category: String,
    pub ter_pct: Option<f64>,
}

impl Asset {
    pub fn bitcoin() -> Self {
        Self {
            id: BITCOIN_ASSET_ID.into(),
            name: "Bitcoin".into(),
            isin: None,
            ticker: BITCOIN_ASSET_ID.into(),
            exchange: "CoinGecko".into(),
            coingecko_id: Some(BITCOIN_COINGECKO_ID.into()),
            asset_type: AssetType::Bitcoin,
            category: "Bitcoin".into(),
            ter_pct: None,
        }
    }

    pub fn display_code(&self) -> String {
        if !self.ticker.is_empty() {
            self.ticker.clone()
        } else {
            self.id.clone()
        }
    }
}

/// Result returned when resolving an ISIN via OpenFIGI / Eulerpool.
#[derive(Debug, Clone, PartialEq)]
pub struct IsinResolution {
    pub isin: String,
    pub name: String,
    pub ticker: String,
    pub exchange: String,
    pub asset_type: AssetType,
    pub category: String,
    pub ter_pct: Option<f64>,
}
