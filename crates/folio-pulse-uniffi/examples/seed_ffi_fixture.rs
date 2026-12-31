use chrono::{Datelike, NaiveDate, Utc};
use folio_pulse_core::bootstrap::open_sqlite_runtime;
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan};
use folio_pulse_core::domain::quote::{PricePoint, Quote};
use folio_pulse_core::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse_core::ports::repository::PriceCacheRepository;
use std::env;
use std::path::Path;
use std::process;

fn sample_etf() -> Asset {
    Asset {
        id: "IE00B4L5Y983".into(),
        name: "iShares Core MSCI World UCITS ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "IWDA".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    }
}

fn parse_date(label: &str, raw: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|e| format!("invalid {label} '{raw}' (expected YYYY-MM-DD): {e}"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 3 {
        return Err(
            "usage: seed_ffi_fixture <db_path> <buy_date_iso> <dca_date_iso>".to_string(),
        );
    }

    let db_path = Path::new(&args[0]);
    let buy_date = parse_date("buy_date_iso", &args[1])?;
    let dca_date = parse_date("dca_date_iso", &args[2])?;

    let runtime =
        open_sqlite_runtime(db_path).map_err(|e| format!("open sqlite runtime: {e}"))?;

    let etf = sample_etf();
    let btc = Asset::bitcoin();
    runtime
        .portfolio
        .update_asset(etf.clone())
        .map_err(|e| format!("seed etf asset: {e}"))?;
    runtime
        .portfolio
        .update_asset(btc.clone())
        .map_err(|e| format!("seed btc asset: {e}"))?;

    let now = Utc::now();
    let cache_repo = SqlitePriceCacheRepo::new(runtime.sync_store.db().clone());
    cache_repo
        .upsert_history(
            &etf.id,
            &[
                PricePoint {
                    date: buy_date,
                    price_eur: 100.0,
                },
                PricePoint {
                    date: dca_date,
                    price_eur: 125.0,
                },
            ],
        )
        .map_err(|e| format!("seed etf history: {e}"))?;
    cache_repo
        .upsert_quote(&Quote {
            asset_id: etf.id.clone(),
            price_eur: 125.0,
            prev_close_eur: Some(120.0),
            change_24h_pct: Some(4.16),
            fetched_at: now,
        })
        .map_err(|e| format!("seed etf quote: {e}"))?;

    cache_repo
        .upsert_history(
            &btc.id,
            &[
                PricePoint {
                    date: buy_date,
                    price_eur: 80_000.0,
                },
                PricePoint {
                    date: dca_date,
                    price_eur: 82_000.0,
                },
            ],
        )
        .map_err(|e| format!("seed btc history: {e}"))?;
    cache_repo
        .upsert_quote(&Quote {
            asset_id: btc.id.clone(),
            price_eur: 82_000.0,
            prev_close_eur: Some(80_000.0),
            change_24h_pct: Some(2.50),
            fetched_at: now,
        })
        .map_err(|e| format!("seed btc quote: {e}"))?;

    runtime
        .portfolio
        .save_dca_plan(DcaPlan {
            asset_id: etf.id,
            enabled: true,
            frequency: DcaFrequency::Weekly,
            day_of_month: 1,
            weekday: dca_date.weekday().num_days_from_monday() as u8,
            anchor_date: dca_date,
            amount_eur: Some(250.0),
            roll_to_next_business_day: false,
        })
        .map_err(|e| format!("seed dca plan: {e}"))?;

    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("seed_ffi_fixture error: {err}");
        process::exit(1);
    }
}
