use super::{CsvImportReport, PortfolioService, ServiceError};
use crate::domain::asset::{Asset, BITCOIN_ASSET_ID, is_bitcoin_symbol};
use crate::domain::csv_import::placeholder_asset;
use crate::domain::money::is_valid_isin_format;
use crate::domain::quote::PricePoint;
use crate::domain::transaction::NewTransaction;
use std::collections::HashMap;

impl PortfolioService {
    /// Resolves unknown ISINs (via OpenFIGI/Eulerpool) with offline placeholder fallback,
    /// normalizes Bitcoin symbols directly to `Asset::bitcoin()` without network calls,
    /// and skips unsupported non-ISIN, non-BTC symbols.
    pub fn resolve_csv_assets(&self, asset_ids: &[String]) -> HashMap<String, Asset> {
        let mut resolved = HashMap::new();
        for raw_id in asset_ids {
            let raw_upper = raw_id.trim().to_ascii_uppercase();
            if raw_upper.is_empty() {
                continue;
            }
            let id = if is_bitcoin_symbol(&raw_upper) {
                BITCOIN_ASSET_ID.to_string()
            } else {
                raw_upper
            };
            if resolved.contains_key(&id) {
                continue;
            }
            if let Ok(Some(existing)) = self.assets.get_asset(&id) {
                resolved.insert(id, existing);
                continue;
            }

            if is_bitcoin_symbol(&id) {
                resolved.insert(id, Asset::bitcoin());
            } else if is_valid_isin_format(&id) {
                let asset = match self.isin_resolver.resolve_isin(&id) {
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
                };
                resolved.insert(id, asset);
            }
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
