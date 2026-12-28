use chrono::{NaiveDate, TimeZone, Utc};
use folio_pulse_core::domain::asset::{Asset, AssetType};
use folio_pulse_core::domain::dca::{
    BuyChartMarker, DcaFrequency, DcaPlan, DcaScheduleItem, DcaStatus,
};
use folio_pulse_core::domain::portfolio::{
    AllocationSlice, HoldingSnapshot, PortfolioHistoryPoint, PortfolioSummary,
};
use folio_pulse_core::domain::transaction::{Transaction, TransactionKind};
use folio_pulse_core::ports::market_data::ProviderError;
use folio_pulse_core::ports::repository::{AppSettings, RepoError};
use folio_pulse_core::services::portfolio_service::{DashboardData, ServiceError};
use folio_pulse_core::sync::SyncError;
use folio_pulse_core::sync::protocol::ApplyCounts;
use folio_pulse_core::sync::transport::{SyncReport, SyncServerEvent};
use folio_pulse_uniffi::dto::{
    FfiAllocationMode, FfiDcaFrequency, FfiDcaStatus, FfiSyncServerEvent, FfiTimeframe,
    FfiTransactionKind,
};
use folio_pulse_uniffi::error::FolioPulseError;
use folio_pulse_uniffi::mappers::{
    parse_iso_date, timeframe_start_date, to_ffi_dashboard_snapshot, to_ffi_sync_server_event,
    to_ffi_transaction,
};
use std::collections::HashMap;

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

fn sample_dashboard_data() -> DashboardData {
    let etf = sample_etf();
    let btc = Asset::bitcoin();
    let plan = DcaPlan {
        asset_id: etf.id.clone(),
        enabled: true,
        frequency: DcaFrequency::Monthly,
        day_of_month: 5,
        weekday: 0,
        anchor_date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        amount_eur: Some(250.0),
        roll_to_next_business_day: true,
    };

    DashboardData {
        summary: PortfolioSummary {
            total_value_eur: 1500.0,
            total_invested_eur: 1200.0,
            total_pnl_eur: 300.0,
            total_pnl_pct: 25.0,
            daily_change_eur: 15.0,
            daily_change_pct: 1.0,
            holdings: vec![HoldingSnapshot {
                asset: etf.clone(),
                quantity: 10.0,
                avg_cost_eur: 90.0,
                cost_basis_eur: 900.0,
                current_price_eur: 100.0,
                market_value_eur: 1000.0,
                unrealized_pnl_eur: 100.0,
                unrealized_pnl_pct: 11.11,
                daily_change_eur: 10.0,
                daily_change_pct: 1.0,
                weight_pct: 66.67,
                has_live_quote: true,
            }],
            allocation_by_asset: vec![AllocationSlice {
                label: "IWDA".into(),
                value_eur: 1000.0,
                weight_pct: 66.67,
            }],
            allocation_by_type: vec![AllocationSlice {
                label: "ETF".into(),
                value_eur: 1000.0,
                weight_pct: 66.67,
            }],
            allocation_by_category: vec![AllocationSlice {
                label: "Global Equity".into(),
                value_eur: 1000.0,
                weight_pct: 66.67,
            }],
            history: vec![
                PortfolioHistoryPoint {
                    date: NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(),
                    market_value_eur: 800.0,
                    cost_basis_eur: 800.0,
                },
                PortfolioHistoryPoint {
                    date: NaiveDate::from_ymd_opt(2026, 11, 15).unwrap(),
                    market_value_eur: 1300.0,
                    cost_basis_eur: 1100.0,
                },
                PortfolioHistoryPoint {
                    date: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                    market_value_eur: 1500.0,
                    cost_basis_eur: 1200.0,
                },
            ],
            last_updated: Some(Utc.with_ymd_and_hms(2026, 12, 28, 12, 0, 0).unwrap()),
        },
        assets: vec![etf.clone(), btc],
        transactions: vec![],
        dca_plans: vec![plan.clone()],
        dca_schedule: vec![DcaScheduleItem {
            asset: etf,
            plan,
            nominal_date: NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(),
            scheduled_date: NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(),
            status: DcaStatus::DueToday,
        }],
        buy_markers: vec![
            BuyChartMarker {
                date: NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(),
                portfolio_value_eur: 800.0,
                total_bought_eur: 800.0,
                summary_label: "DCA / Buy: IWDA €800.00".into(),
            },
            BuyChartMarker {
                date: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
                portfolio_value_eur: 1500.0,
                total_bought_eur: 400.0,
                summary_label: "DCA / Buy: IWDA €400.00".into(),
            },
        ],
        settings: AppSettings {
            eulerpool_api_key: "ep_test_key".into(),
            coingecko_api_key: String::new(),
            cache_ttl_minutes: 120,
            lan_sync_enabled: true,
            lan_sync_port: 47832,
            lan_sync_bind_ip: "192.168.1.42".into(),
        },
    }
}

#[test]
fn parse_iso_date_validates_format() {
    assert_eq!(
        parse_iso_date("2026-12-28").unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
    );
    assert_eq!(
        parse_iso_date(" 2026-01-05 ").unwrap(),
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
    );
    assert!(matches!(
        parse_iso_date("28-12-2026"),
        Err(FolioPulseError::Validation { .. })
    ));
}

#[test]
fn timeframe_start_dates_match_desktop_windows() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    assert_eq!(
        timeframe_start_date(FfiTimeframe::M1, today),
        Some(NaiveDate::from_ymd_opt(2026, 11, 28).unwrap())
    );
    assert_eq!(
        timeframe_start_date(FfiTimeframe::M3, today),
        Some(NaiveDate::from_ymd_opt(2026, 9, 29).unwrap())
    );
    assert_eq!(
        timeframe_start_date(FfiTimeframe::M6, today),
        Some(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap())
    );
    assert_eq!(
        timeframe_start_date(FfiTimeframe::Ytd, today),
        Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
    );
    assert_eq!(
        timeframe_start_date(FfiTimeframe::Y1, today),
        Some(NaiveDate::from_ymd_opt(2025, 12, 28).unwrap())
    );
    assert_eq!(timeframe_start_date(FfiTimeframe::All, today), None);
}

#[test]
fn dashboard_snapshot_maps_timeframes_allocations_dca_and_settings() {
    let data = sample_dashboard_data();
    let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();

    let snap_m1 =
        to_ffi_dashboard_snapshot(&data, FfiTimeframe::M1, FfiAllocationMode::Asset, today);
    assert_eq!(snap_m1.history.len(), 1);
    assert_eq!(snap_m1.history[0].date_iso, "2026-12-20");
    assert_eq!(snap_m1.buy_markers.len(), 1);
    assert_eq!(snap_m1.buy_markers[0].date_iso, "2026-12-20");
    assert_eq!(snap_m1.allocation_slices[0].label, "IWDA");
    assert_eq!(
        snap_m1.holdings[0].dca_short_label.as_deref(),
        Some("Monthly · 5th")
    );
    assert_eq!(snap_m1.dca_schedule.len(), 1);
    assert_eq!(snap_m1.dca_schedule[0].frequency, FfiDcaFrequency::Monthly);
    assert_eq!(snap_m1.dca_schedule[0].status, FfiDcaStatus::DueToday);
    assert!(snap_m1.dca_schedule[0].was_rolled);
    assert!(snap_m1.dca_schedule[0].is_due_or_overdue);
    assert!(snap_m1.settings.has_eulerpool_api_key);
    assert!(!snap_m1.settings.has_coingecko_api_key);

    let snap_type =
        to_ffi_dashboard_snapshot(&data, FfiTimeframe::All, FfiAllocationMode::AssetType, today);
    assert_eq!(snap_type.history.len(), 3);
    assert_eq!(snap_type.buy_markers.len(), 2);
    assert_eq!(snap_type.allocation_slices[0].label, "ETF");

    let snap_cat =
        to_ffi_dashboard_snapshot(&data, FfiTimeframe::Ytd, FfiAllocationMode::Category, today);
    assert_eq!(snap_cat.history.len(), 2);
    assert_eq!(snap_cat.allocation_slices[0].label, "Global Equity");

    // If all history predates cutoff, anchor with latest valuation point.
    let future_today = NaiveDate::from_ymd_opt(2028, 6, 1).unwrap();
    let snap_anchor = to_ffi_dashboard_snapshot(
        &data,
        FfiTimeframe::M1,
        FfiAllocationMode::Asset,
        future_today,
    );
    assert_eq!(snap_anchor.history.len(), 1);
    assert_eq!(snap_anchor.history[0].date_iso, "2026-12-20");
}

#[test]
fn transaction_mapper_resolves_known_and_unknown_assets() {
    let etf = sample_etf();
    let mut lookup = HashMap::new();
    lookup.insert(etf.id.as_str(), &etf);

    let tx_known = Transaction {
        id: 7,
        asset_id: etf.id.clone(),
        kind: TransactionKind::Buy,
        date: NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
        quantity: 2.0,
        unit_price_eur: 100.0,
        fee_eur: 1.5,
        notes: "Monthly DCA".into(),
    };
    let mapped = to_ffi_transaction(&tx_known, &lookup);
    assert_eq!(mapped.asset_display_code, "IWDA");
    assert_eq!(mapped.asset_name, "iShares Core MSCI World UCITS ETF");
    assert_eq!(mapped.kind, FfiTransactionKind::Buy);
    assert_eq!(mapped.date_iso, "2026-12-10");
    assert!((mapped.gross_eur - 200.0).abs() < 1e-9);
    assert!((mapped.net_cash_flow_eur - 201.5).abs() < 1e-9);

    let tx_unknown = Transaction {
        id: 8,
        asset_id: "ORPHAN".into(),
        kind: TransactionKind::Sell,
        date: NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
        quantity: 1.0,
        unit_price_eur: 50.0,
        fee_eur: 2.0,
        notes: String::new(),
    };
    let mapped_unknown = to_ffi_transaction(&tx_unknown, &lookup);
    assert_eq!(mapped_unknown.asset_display_code, "ORPHAN");
    assert_eq!(mapped_unknown.kind, FfiTransactionKind::Sell);
    assert!((mapped_unknown.net_cash_flow_eur - 48.0).abs() < 1e-9);
}

#[test]
fn error_conversions_preserve_domain_semantics() {
    assert!(matches!(
        FolioPulseError::from(RepoError::Storage("locked".into())),
        FolioPulseError::Storage { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(ProviderError::Network("timeout".into())),
        FolioPulseError::MarketData { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(ServiceError::Validation("bad qty".into())),
        FolioPulseError::Validation { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(SyncError::NonLanAddress {
            ip: "8.8.8.8".into(),
            reason: "public".into(),
        }),
        FolioPulseError::LanPolicy { ip, .. } if ip == "8.8.8.8"
    ));
    assert!(matches!(
        FolioPulseError::from(SyncError::Pairing("expired".into())),
        FolioPulseError::Pairing { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(SyncError::UnauthorizedPeer("revoked".into())),
        FolioPulseError::UnauthorizedPeer { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(SyncError::InvalidPayload("bad uri".into())),
        FolioPulseError::Validation { .. }
    ));
    assert!(matches!(
        FolioPulseError::from(SyncError::Protocol("bad frame".into())),
        FolioPulseError::Sync { .. }
    ));
}

#[test]
fn sync_server_event_mapper_covers_all_variants() {
    let paired = to_ffi_sync_server_event(SyncServerEvent::PeerPaired {
        peer_device_id: "dev-1".into(),
        peer_name: "Pixel".into(),
        peer_ip: "192.168.1.50".into(),
        shared_api_keys: true,
    });
    assert!(matches!(
        paired,
        FfiSyncServerEvent::PeerPaired {
            shared_api_keys: true,
            ..
        }
    ));

    let completed = to_ffi_sync_server_event(SyncServerEvent::SyncCompleted(SyncReport {
        peer_device_id: "dev-1".into(),
        peer_name: "Pixel".into(),
        pushed: ApplyCounts {
            inserted: 2,
            ..Default::default()
        },
        pulled: ApplyCounts {
            updated: 1,
            quotes_updated: 3,
            ..Default::default()
        },
    }));
    match completed {
        FfiSyncServerEvent::SyncCompleted { report } => {
            assert_eq!(report.pushed.total_applied, 2);
            assert_eq!(report.pulled.total_applied, 4);
        }
        other => panic!("unexpected variant: {other:?}"),
    }

    let rejected = to_ffi_sync_server_event(SyncServerEvent::ConnectionRejected {
        peer_ip: "203.0.113.5".into(),
        reason: "non-LAN".into(),
    });
    assert!(matches!(
        rejected,
        FfiSyncServerEvent::ConnectionRejected { .. }
    ));
}
