use crate::dto::{
    FfiAllocationMode, FfiAppSettings, FfiDashboardSnapshot, FfiPricePoint, FfiRecordPurchaseInput,
    FfiRefreshReport, FfiTimeframe, FfiTransaction,
};
use crate::error::FolioPulseError;
use crate::mappers::{
    format_iso_date, parse_iso_date, to_core_purchase_input_mode, to_core_settings,
    to_ffi_dashboard_snapshot, to_ffi_refresh_report, to_ffi_settings, to_ffi_transaction,
};
use chrono::Utc;
use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::transaction::TransactionKind;
use folio_pulse_core::services::portfolio_service::{PortfolioService, RecordTransactionRequest};
use std::collections::HashMap;
use std::sync::Arc;

/// Encapsulates portfolio queries, quick-buy / 1-click DCA writes, market-data refresh,
/// and settings persistence for the UniFFI facade.
pub struct PortfolioBridge {
    service: Arc<PortfolioService>,
}

impl PortfolioBridge {
    pub fn new(service: Arc<PortfolioService>) -> Self {
        Self { service }
    }

    pub fn service(&self) -> &Arc<PortfolioService> {
        &self.service
    }

    pub fn get_dashboard_snapshot(
        &self,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        let data = self.service.load_dashboard()?;
        let today = Utc::now().date_naive();
        Ok(to_ffi_dashboard_snapshot(
            &data,
            timeframe,
            allocation_mode,
            today,
        ))
    }

    pub fn list_transactions(
        &self,
        asset_id_filter: Option<String>,
    ) -> Result<Vec<FfiTransaction>, FolioPulseError> {
        let data = self.service.load_dashboard()?;
        let asset_lookup: HashMap<&str, &Asset> =
            data.assets.iter().map(|a| (a.id.as_str(), a)).collect();

        let filter = asset_id_filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        Ok(data
            .transactions
            .iter()
            .filter(|tx| filter.is_none_or(|id| tx.asset_id == id))
            .map(|tx| to_ffi_transaction(tx, &asset_lookup))
            .collect())
    }

    pub fn lookup_price_on_date(
        &self,
        asset_id: &str,
        date_iso: &str,
    ) -> Result<FfiPricePoint, FolioPulseError> {
        let asset = self.require_existing_asset(asset_id)?;
        let date = parse_iso_date(date_iso)?;
        let point = self.service.lookup_price_on_date(&asset, date)?;
        Ok(FfiPricePoint {
            date_iso: format_iso_date(point.date),
            price_eur: point.price_eur,
        })
    }

    pub fn record_purchase(
        &self,
        input: FfiRecordPurchaseInput,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        let asset = self.require_existing_asset(&input.asset_id)?;
        let date = parse_iso_date(&input.date_iso)?;

        let data = self.service.record_transaction(RecordTransactionRequest {
            asset,
            kind: TransactionKind::Buy,
            date,
            input_mode: to_core_purchase_input_mode(input.input_mode),
            amount_or_quantity: input.amount_or_quantity,
            manual_unit_price_eur: input.manual_unit_price_eur,
            fee_eur: input.fee_eur,
            notes: input.notes,
        })?;

        let today = Utc::now().date_naive();
        Ok(to_ffi_dashboard_snapshot(
            &data,
            timeframe,
            allocation_mode,
            today,
        ))
    }

    pub fn log_dca_occurrence(
        &self,
        asset_id: &str,
        effective_date_iso: &str,
        amount_eur: f64,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        let _ = self.require_existing_asset(asset_id)?;
        let date = parse_iso_date(effective_date_iso)?;
        let data = self
            .service
            .log_dca_occurrence(asset_id.trim(), date, amount_eur)?;
        let today = Utc::now().date_naive();
        Ok(to_ffi_dashboard_snapshot(
            &data,
            timeframe,
            allocation_mode,
            today,
        ))
    }

    pub fn refresh_market_data(
        &self,
        force: bool,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiRefreshReport, FolioPulseError> {
        let report = self.service.refresh_market_data(force)?;
        let today = Utc::now().date_naive();
        Ok(to_ffi_refresh_report(
            &report,
            timeframe,
            allocation_mode,
            today,
        ))
    }

    pub fn save_settings(
        &self,
        settings: FfiAppSettings,
    ) -> Result<FfiAppSettings, FolioPulseError> {
        let saved = self.service.save_settings(to_core_settings(&settings))?;
        Ok(to_ffi_settings(&saved))
    }

    fn require_existing_asset(&self, asset_id: &str) -> Result<Asset, FolioPulseError> {
        let trimmed = asset_id.trim();
        if trimmed.is_empty() {
            return Err(FolioPulseError::Validation {
                message: "asset_id is required".into(),
            });
        }
        self.service
            .get_asset(trimmed)?
            .ok_or_else(|| FolioPulseError::NotFound {
                message: format!("tracked asset '{trimmed}' not found"),
            })
    }
}
