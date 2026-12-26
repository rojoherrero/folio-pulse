use super::*;
use crate::domain::asset::{Asset, AssetType};
use crate::domain::portfolio::PortfolioHistoryPoint;
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::NaiveDate;

fn sample_asset() -> Asset {
    Asset {
        id: "IE00B4L5Y983".into(),
        name: "iShares Core MSCI World UCITS ETF".into(),
        isin: Some("IE00B4L5Y983".into()),
        ticker: "EUNL".into(),
        exchange: "XETRA".into(),
        coingecko_id: None,
        asset_type: AssetType::Etf,
        category: "Global Equity".into(),
        ter_pct: Some(0.20),
    }
}

#[test]
fn rolls_weekends_and_european_holidays_to_next_business_day() {
    let xmas = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
    assert_eq!(
        next_business_day(xmas),
        NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
    );

    let may1 = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
    assert_eq!(
        next_business_day(may1),
        NaiveDate::from_ymd_opt(2026, 5, 4).unwrap()
    );

    let good_friday = NaiveDate::from_ymd_opt(2026, 4, 3).unwrap();
    assert_eq!(
        next_business_day(good_friday),
        NaiveDate::from_ymd_opt(2026, 4, 7).unwrap()
    );
}

#[test]
fn monthly_end_of_month_rolls_weekend_to_next_business_day() {
    let plan = DcaPlan {
        asset_id: "IE00B4L5Y983".into(),
        enabled: true,
        frequency: DcaFrequency::Monthly,
        day_of_month: 31,
        weekday: 0,
        anchor_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        amount_eur: Some(300.0),
        roll_to_next_business_day: true,
    };
    let feb10 = NaiveDate::from_ymd_opt(2026, 2, 10).unwrap();
    let (nominal, effective) = plan.next_occurrence_after(feb10);
    assert_eq!(nominal, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    assert_eq!(effective, NaiveDate::from_ymd_opt(2026, 3, 2).unwrap());
}

#[test]
fn detects_due_overdue_and_already_logged() {
    let asset = sample_asset();
    let plan = DcaPlan {
        asset_id: asset.id.clone(),
        enabled: true,
        frequency: DcaFrequency::Monthly,
        day_of_month: 5,
        weekday: 0,
        anchor_date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        amount_eur: Some(500.0),
        roll_to_next_business_day: true,
    };

    let mar7 = NaiveDate::from_ymd_opt(2026, 3, 7).unwrap();
    let items = evaluate_dca_schedules(
        std::slice::from_ref(&plan),
        std::slice::from_ref(&asset),
        &[],
        mar7,
    );
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].status, DcaStatus::Overdue { days: 2 });
    assert_eq!(
        items[0].scheduled_date,
        NaiveDate::from_ymd_opt(2026, 3, 5).unwrap()
    );

    let tx = Transaction {
        id: 1,
        asset_id: asset.id.clone(),
        kind: TransactionKind::Buy,
        date: NaiveDate::from_ymd_opt(2026, 3, 6).unwrap(),
        quantity: 5.0,
        unit_price_eur: 100.0,
        fee_eur: 0.0,
        notes: String::new(),
    };
    let items_after = evaluate_dca_schedules(&[plan], &[asset], &[tx], mar7);
    assert_eq!(
        items_after[0].nominal_date,
        NaiveDate::from_ymd_opt(2026, 4, 5).unwrap()
    );
    assert_eq!(
        items_after[0].scheduled_date,
        NaiveDate::from_ymd_opt(2026, 4, 7).unwrap()
    );
    assert!(items_after[0].was_rolled());
}

#[test]
fn biweekly_schedule_steps_in_14_day_intervals() {
    let anchor = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
    let plan = DcaPlan {
        asset_id: "BTC".into(),
        enabled: true,
        frequency: DcaFrequency::Biweekly,
        day_of_month: 1,
        weekday: 0,
        anchor_date: anchor,
        amount_eur: Some(100.0),
        roll_to_next_business_day: false,
    };
    let jan19 = NaiveDate::from_ymd_opt(2026, 1, 19).unwrap();
    assert_eq!(plan.latest_occurrence_on_or_before(jan19).1, jan19);
    assert_eq!(
        plan.next_occurrence_after(jan19).1,
        NaiveDate::from_ymd_opt(2026, 2, 2).unwrap()
    );
}

#[test]
fn builds_grouped_buy_markers_aligned_with_history() {
    let asset = sample_asset();
    let d1 = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap();
    let txs = vec![Transaction {
        id: 1,
        asset_id: asset.id.clone(),
        kind: TransactionKind::Buy,
        date: d1,
        quantity: 5.0,
        unit_price_eur: 100.0,
        fee_eur: 0.0,
        notes: String::new(),
    }];
    let history = vec![PortfolioHistoryPoint {
        date: d1,
        market_value_eur: 520.0,
        cost_basis_eur: 500.0,
    }];

    let markers = build_buy_markers(&txs, &[asset], &history);
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0].date, d1);
    assert!((markers[0].portfolio_value_eur - 520.0).abs() < 1e-6);
    assert!(markers[0].summary_label.contains("EUNL"));
}
