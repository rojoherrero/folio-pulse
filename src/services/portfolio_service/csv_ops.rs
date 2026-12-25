use super::{CsvImportReport, PortfolioService, ServiceError};
use crate::domain::asset::{Asset, AssetType};
use crate::domain::csv_import::placeholder_asset;
use crate::domain::money::is_valid_isin_format;
use crate::domain::quote::PricePoint;
use crate::domain::transaction::NewTransaction;
use std::collections::HashMap;

impl PortfolioService {
    /// Resolves unknown ISINs (via OpenFIGI/Eulerpool) and crypto symbols (via CoinGecko),
    /// always falling back to a clean placeholder asset when offline or unconfigured.
    pub fn resolve_csv_assets(&self, asset_ids: &[String]) -> HashMap<String, Asset> {
        let mut resolved = HashMap::new();
        for raw_id in asset_ids {
            let id = raw_id.trim().to_ascii_uppercase();
            if id.is_empty() || resolved.contains_key(&id) {
                continue;
            }
            if let Ok(Some(existing)) = self.assets.get_asset(&id) {
                resolved.insert(id, existing);
                continue;
            }

            let asset = if is_valid_isin_format(&id) {
                match self.isin_resolver.resolve_isin(&id) {
                    Ok(info) => Asset {
                        id: info.isin.clone(),
                        name: info.name,
                        isin: Some(info.isin),
                        ticker: info.ticker,
                        exchange: info.exchange,
                        coingecko_id: None,
                        asset_type: info.asset_type,
                        category: info.category,
                        ter_pct: info.ter_pct,
                    },
                    Err(_) => placeholder_asset(&id),
                }
            } else {
                let fallback = placeholder_asset(&id);
                match self.crypto_search.search_crypto(&id) {
                    Ok(candidates) => candidates
                        .into_iter()
                        .find(|c| c.symbol.eq_ignore_ascii_case(&id))
                        .map(|c| Asset {
                            id: id.clone(),
                            name: c.name,
                            isin: None,
                            ticker: c.symbol,
                            exchange: "CoinGecko".into(),
                            coingecko_id: Some(c.coingecko_id),
                            asset_type: AssetType::Crypto,
                            category: "Crypto".into(),
                            ter_pct: None,
                        })
                        .unwrap_or(fallback),
                    Err(_) => fallback,
                }
            };

            resolved.insert(id, asset);
        }
        resolved
    }

    /// Persists a batch of CSV-imported assets and transactions into SQLite.
    pub fn import_csv_transactions(
        &self,
        assets: Vec<Asset>,
        transactions: Vec<NewTransaction>,
    ) -> Result<CsvImportReport, ServiceError> {
        if transactions.is_empty() {
            return Err(ServiceError::Validation(
                "No transactions selected for import.".into(),
            ));
        }

        let mut new_assets_count = 0usize;
        for asset in &assets {
            if self.assets.get_asset(&asset.id)?.is_none() {
                self.assets.upsert_asset(asset)?;
                new_assets_count += 1;
            }
        }

        for tx in &transactions {
            if self.assets.get_asset(&tx.asset_id)?.is_none() {
                self.assets.upsert_asset(&placeholder_asset(&tx.asset_id))?;
                new_assets_count += 1;
            }
            self.transactions.insert_transaction(tx)?;
            let _ = self.cache.upsert_history(
                &tx.asset_id,
                &[PricePoint {
                    date: tx.date,
                    price_eur: tx.unit_price_eur,
                }],
            );
        }

        let imported_count = transactions.len();
        let data = self.load_dashboard()?;
        Ok(CsvImportReport {
            data,
            imported_count,
            new_assets_count,
        })
    }
}
