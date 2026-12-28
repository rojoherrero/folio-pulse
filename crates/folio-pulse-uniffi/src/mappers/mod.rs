mod portfolio;
mod sync;

use crate::dto::FfiTimeframe;
use crate::error::FolioPulseError;
use chrono::{Datelike, Duration, NaiveDate};

pub use portfolio::{
    to_core_purchase_input_mode, to_core_settings, to_ffi_asset, to_ffi_asset_type,
    to_ffi_dashboard_snapshot, to_ffi_dca_frequency, to_ffi_dca_schedule_item, to_ffi_dca_status,
    to_ffi_refresh_report, to_ffi_settings, to_ffi_transaction, to_ffi_transaction_kind,
};
pub use sync::{
    to_ffi_apply_counts, to_ffi_pair_outcome, to_ffi_peer, to_ffi_sync_report,
    to_ffi_sync_server_event,
};

pub fn parse_iso_date(date_iso: &str) -> Result<NaiveDate, FolioPulseError> {
    NaiveDate::parse_from_str(date_iso.trim(), "%Y-%m-%d").map_err(|_| {
        FolioPulseError::Validation {
            message: format!(
                "invalid ISO date '{date_iso}' (expected YYYY-MM-DD, e.g. 2026-12-28)"
            ),
        }
    })
}

pub fn format_iso_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn timeframe_start_date(timeframe: FfiTimeframe, today: NaiveDate) -> Option<NaiveDate> {
    match timeframe {
        FfiTimeframe::M1 => Some(today - Duration::days(30)),
        FfiTimeframe::M3 => Some(today - Duration::days(90)),
        FfiTimeframe::M6 => Some(today - Duration::days(180)),
        FfiTimeframe::Ytd => NaiveDate::from_ymd_opt(today.year(), 1, 1),
        FfiTimeframe::Y1 => Some(today - Duration::days(365)),
        FfiTimeframe::All => None,
    }
}
