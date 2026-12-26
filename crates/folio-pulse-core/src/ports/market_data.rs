use crate::domain::asset::{Asset, CryptoCandidate, IsinResolution};
use crate::domain::quote::{PricePoint, Quote};
use chrono::NaiveDate;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("missing API key for {0}; configure it in Settings")]
    MissingApiKey(&'static str),
    #[error("network request failed: {0}")]
    Network(String),
    #[error("invalid response from {provider}: {detail}")]
    Parse {
        provider: &'static str,
        detail: String,
    },
    #[error("no market data found for {0}")]
    NotFound(String),
}

/// Resolves an ISIN into a European ETF/ETC candidate (name, ticker, exchange, category).
pub trait IsinResolver: Send + Sync {
    fn resolve_isin(&self, isin: &str) -> Result<IsinResolution, ProviderError>;
}

/// Searches cryptocurrencies (e.g. BTC -> bitcoin).
pub trait CryptoSearchProvider: Send + Sync {
    fn search_crypto(&self, query: &str) -> Result<Vec<CryptoCandidate>, ProviderError>;
}

/// Fetches EUR live quotes and historical EUR daily prices for an asset.
pub trait MarketDataProvider: Send + Sync {
    fn fetch_latest_quote(&self, asset: &Asset) -> Result<Quote, ProviderError>;
    fn fetch_price_history(
        &self,
        asset: &Asset,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<PricePoint>, ProviderError>;
    fn fetch_price_on_date(&self, asset: &Asset, date: NaiveDate) -> Result<PricePoint, ProviderError>;
}
