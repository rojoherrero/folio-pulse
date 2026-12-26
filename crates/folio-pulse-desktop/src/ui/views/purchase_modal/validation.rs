use super::{AssetSourceTab, PurchaseModalState};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::services::portfolio_service::RecordTransactionRequest;
use chrono::{Datelike, Duration, NaiveDate};

impl PurchaseModalState {
    pub fn build_asset(&self) -> Result<Asset, String> {
        match self.source_tab {
            AssetSourceTab::EuropeanEtfEtc => {
                let isin = self.isin_input.trim().to_ascii_uppercase();
                if isin.is_empty() {
                    return Err("Please enter an ISIN (e.g. IE00B4L5Y983).".into());
                }
                let ticker = non_empty_or(&self.ticker_input.to_ascii_uppercase(), &isin);
                let name = non_empty_or(&self.name_input, &ticker);
                let exchange = non_empty_or(&self.exchange_input, "Europe");
                let category = non_empty_or(&self.category_input, "European ETF");
                let asset_type = if self.asset_type == AssetType::Etc {
                    AssetType::Etc
                } else {
                    AssetType::Etf
                };
                Ok(Asset {
                    id: isin.clone(),
                    name,
                    isin: Some(isin),
                    ticker,
                    exchange,
                    coingecko_id: None,
                    asset_type,
                    category,
                    ter_pct: self.ter_pct,
                })
            }
            AssetSourceTab::Crypto => {
                let sym = self.crypto_symbol.trim().to_ascii_uppercase();
                if sym.is_empty() {
                    return Err("Please select or enter a cryptocurrency symbol (e.g. BTC).".into());
                }
                let name = non_empty_or(&self.crypto_name, &sym);
                let cg_id = non_empty_or(
                    &self.coingecko_id.to_ascii_lowercase(),
                    &sym.to_ascii_lowercase(),
                );
                Ok(Asset {
                    id: sym.clone(),
                    name,
                    isin: None,
                    ticker: sym,
                    exchange: "CoinGecko".into(),
                    coingecko_id: Some(cg_id),
                    asset_type: AssetType::Crypto,
                    category: "Crypto".into(),
                    ter_pct: None,
                })
            }
        }
    }

    pub fn parse_date(&self) -> Result<NaiveDate, String> {
        NaiveDate::parse_from_str(self.date_input.trim(), "%Y-%m-%d")
            .map_err(|_| "Date must use YYYY-MM-DD format (e.g. 2026-03-15).".into())
    }

    pub fn build_request(&self) -> Result<RecordTransactionRequest, String> {
        let asset = self.build_asset()?;
        let date = self.parse_date()?;
        let amount_or_quantity = parse_decimal(&self.amount_input)
            .map_err(|_| "Enter a valid positive amount or quantity.".to_string())?;
        if amount_or_quantity <= 0.0 {
            return Err("Amount or quantity must be greater than zero.".into());
        }

        let manual_unit_price_eur = if self.unit_price_input.trim().is_empty() {
            None
        } else {
            let p = parse_decimal(&self.unit_price_input)
                .map_err(|_| "Unit price must be a valid number.".to_string())?;
            if p <= 0.0 {
                return Err("Unit price must be greater than zero.".into());
            }
            Some(p)
        };

        let fee_eur = if self.fee_input.trim().is_empty() {
            0.0
        } else {
            parse_decimal(&self.fee_input)
                .map_err(|_| "Fee must be a valid number.".to_string())?
        };

        Ok(RecordTransactionRequest {
            asset,
            kind: self.kind,
            date,
            input_mode: self.input_mode,
            amount_or_quantity,
            manual_unit_price_eur,
            fee_eur,
            notes: self.notes_input.clone(),
        })
    }
}

pub(super) fn parse_decimal(input: &str) -> Result<f64, String> {
    input
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| format!("Invalid number: '{input}'"))
}

pub(super) fn shift_months(date: NaiveDate, delta_months: i32) -> NaiveDate {
    let total_months = date.year() * 12 + (date.month() as i32 - 1) + delta_months;
    let target_year = total_months.div_euclid(12);
    let target_month = (total_months.rem_euclid(12) + 1) as u32;
    let mut day = date.day();
    while day >= 1 {
        if let Some(d) = NaiveDate::from_ymd_opt(target_year, target_month, day) {
            return d;
        }
        day -= 1;
    }
    date + Duration::days(30 * delta_months as i64)
}

fn non_empty_or(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}
