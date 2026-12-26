use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetType {
    Etf,
    Etc,
    Crypto,
}

impl AssetType {
    pub const ALL: [AssetType; 3] = [AssetType::Etf, AssetType::Etc, AssetType::Crypto];

    pub fn as_str(self) -> &'static str {
        match self {
            AssetType::Etf => "ETF",
            AssetType::Etc => "ETC",
            AssetType::Crypto => "Crypto",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "ETC" => AssetType::Etc,
            "CRYPTO" => AssetType::Crypto,
            _ => AssetType::Etf,
        }
    }

    pub fn is_crypto(self) -> bool {
        matches!(self, AssetType::Crypto)
    }
}

impl fmt::Display for AssetType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Canonical asset tracked in the EUR portfolio.
/// For European ETFs/ETCs, `id` is the uppercase ISIN (e.g. `IE00B4L5Y983`).
/// For Crypto, `id` is the uppercase symbol (e.g. `BTC`).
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

/// Result returned when searching cryptocurrencies via CoinGecko.
#[derive(Debug, Clone, PartialEq)]
pub struct CryptoCandidate {
    pub symbol: String,
    pub name: String,
    pub coingecko_id: String,
}
