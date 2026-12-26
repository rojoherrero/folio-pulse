use super::{PortfolioService, RefreshReport, ServiceError};
use crate::domain::asset::Asset;
use crate::domain::quote::PricePoint;
use chrono::{Duration, NaiveDate, Utc};
use std::collections::HashMap;

impl PortfolioService {
    pub fn lookup_price_on_date(
        &self,
        asset: &Asset,
        date: NaiveDate,
    ) -> Result<PricePoint, ServiceError> {
        if let Ok(history) = self.cache.get_history(&asset.id)
            && let Some(exact) = history.iter().find(|p| p.date == date)
        {
            return Ok(*exact);
        }
        let point = self.market.fetch_price_on_date(asset, date)?;
        if self.assets.get_asset(&asset.id)?.is_some() {
            let _ = self.cache.upsert_history(&asset.id, &[point]);
        }
        Ok(point)
    }

    pub fn refresh_market_data(&self, force: bool) -> Result<RefreshReport, ServiceError> {
        let settings = self.settings.load_settings()?;
        let assets = self.assets.list_assets()?;
        let transactions = self.transactions.list_transactions()?;
        let cached_quotes = self.cache.get_all_quotes()?;
        let cached_histories = self.cache.get_all_histories()?;

        let mut earliest_tx_date: HashMap<&str, NaiveDate> = HashMap::new();
        for tx in &transactions {
            earliest_tx_date
                .entry(tx.asset_id.as_str())
                .and_modify(|d| {
                    if tx.date < *d {
                        *d = tx.date;
                    }
                })
                .or_insert(tx.date);
        }

        let now = Utc::now();
        let today = now.date_naive();
        let ttl = Duration::minutes(settings.cache_ttl_minutes as i64);

        let mut refreshed_count = 0usize;
        let mut skipped_cached_count = 0usize;
        let mut warnings = Vec::new();

        for asset in &assets {
            let Some(&first_date) = earliest_tx_date.get(asset.id.as_str()) else {
                continue;
            };

            if !force
                && let Some(q) = cached_quotes.get(&asset.id)
                && now.signed_duration_since(q.fetched_at) < ttl
            {
                skipped_cached_count += 1;
                continue;
            }

            let mut asset_ok = false;
            match self.market.fetch_latest_quote(asset) {
                Ok(quote) => {
                    self.cache.upsert_quote(&quote)?;
                    asset_ok = true;
                }
                Err(err) => {
                    warnings.push(format!("{} quote: {err}", asset.display_code()));
                }
            }

            let history_from = cached_histories
                .get(&asset.id)
                .and_then(|pts| pts.last().map(|p| p.date - Duration::days(5)))
                .map(|recent| recent.max(first_date))
                .unwrap_or(first_date);

            match self.market.fetch_price_history(asset, history_from, today) {
                Ok(points) => {
                    self.cache.upsert_history(&asset.id, &points)?;
                    asset_ok = true;
                }
                Err(err) => {
                    warnings.push(format!("{} history: {err}", asset.display_code()));
                }
            }

            if asset_ok {
                refreshed_count += 1;
            }
        }

        let data = self.load_dashboard()?;
        Ok(RefreshReport {
            data,
            refreshed_count,
            skipped_cached_count,
            warnings,
        })
    }
}
