use crate::domain::asset::{Asset, AssetType, CryptoCandidate, IsinResolution};
use crate::domain::quote::{PricePoint, Quote};
use crate::infra::providers::coingecko::CoinGeckoClient;
use crate::infra::providers::eulerpool::EulerpoolClient;
use crate::infra::providers::openfigi::OpenFigiClient;
use crate::ports::market_data::{
    CryptoSearchProvider, IsinResolver, MarketDataProvider, ProviderError,
};
use chrono::NaiveDate;

/// Combines OpenFIGI (free exchange/ticker mapping) with Eulerpool ETF profile (category, TER).
#[derive(Clone)]
pub struct CompositeIsinResolver {
    openfigi: OpenFigiClient,
    eulerpool: EulerpoolClient,
}

impl CompositeIsinResolver {
    pub fn new(openfigi: OpenFigiClient, eulerpool: EulerpoolClient) -> Self {
        Self {
            openfigi,
            eulerpool,
        }
    }
}

impl IsinResolver for CompositeIsinResolver {
    fn resolve_isin(&self, isin: &str) -> Result<IsinResolution, ProviderError> {
        let figi_res = self.openfigi.resolve_isin(isin);
        let ep_res = if self.eulerpool.has_api_key() {
            self.eulerpool.fetch_etf_profile(isin)
        } else {
            Err(ProviderError::MissingApiKey("Eulerpool"))
        };

        match (ep_res, figi_res) {
            (Ok(mut ep), Ok(figi)) => {
                // Prefer OpenFIGI's European exchange & ticker if Eulerpool didn't specify a specific venue.
                if !figi.ticker.is_empty() {
                    ep.ticker = figi.ticker;
                }
                if !figi.exchange.is_empty() {
                    ep.exchange = figi.exchange;
                }
                Ok(ep)
            }
            (Ok(ep), Err(_)) => Ok(ep),
            (Err(_), Ok(figi)) => Ok(figi),
            (Err(ep_err), Err(figi_err)) => match figi_err {
                ProviderError::NotFound(_) => Err(ep_err),
                other => Err(other),
            },
        }
    }
}

/// Routes market data queries to Eulerpool (European ETFs/ETCs) or CoinGecko (Crypto).
#[derive(Clone)]
pub struct CompositeMarketDataProvider {
    eulerpool: EulerpoolClient,
    coingecko: CoinGeckoClient,
}

impl CompositeMarketDataProvider {
    pub fn new(eulerpool: EulerpoolClient, coingecko: CoinGeckoClient) -> Self {
        Self {
            eulerpool,
            coingecko,
        }
    }

    pub fn update_api_keys(&self, eulerpool_key: String, coingecko_key: String) {
        self.eulerpool.set_api_key(eulerpool_key);
        self.coingecko.set_api_key(coingecko_key);
    }
}

impl MarketDataProvider for CompositeMarketDataProvider {
    fn fetch_latest_quote(&self, asset: &Asset) -> Result<Quote, ProviderError> {
        match asset.asset_type {
            AssetType::Crypto => self.coingecko.fetch_latest_quote(asset),
            AssetType::Etf | AssetType::Etc => self.eulerpool.fetch_latest_quote(asset),
        }
    }

    fn fetch_price_history(
        &self,
        asset: &Asset,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<PricePoint>, ProviderError> {
        match asset.asset_type {
            AssetType::Crypto => self.coingecko.fetch_price_history(asset, from, to),
            AssetType::Etf | AssetType::Etc => self.eulerpool.fetch_price_history(asset, from, to),
        }
    }

    fn fetch_price_on_date(
        &self,
        asset: &Asset,
        date: NaiveDate,
    ) -> Result<PricePoint, ProviderError> {
        match asset.asset_type {
            AssetType::Crypto => self.coingecko.fetch_price_on_date(asset, date),
            AssetType::Etf | AssetType::Etc => self.eulerpool.fetch_price_on_date(asset, date),
        }
    }
}

impl CryptoSearchProvider for CompositeMarketDataProvider {
    fn search_crypto(&self, query: &str) -> Result<Vec<CryptoCandidate>, ProviderError> {
        self.coingecko.search_crypto(query)
    }
}
