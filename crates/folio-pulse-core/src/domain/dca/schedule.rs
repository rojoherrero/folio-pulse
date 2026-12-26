use super::plan::{DcaFrequency, DcaPlan};
use crate::domain::asset::Asset;
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::{Duration, NaiveDate};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DcaStatus {
    DueToday,
    Overdue { days: i64 },
    Upcoming { days: i64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DcaScheduleItem {
    pub asset: Asset,
    pub plan: DcaPlan,
    pub nominal_date: NaiveDate,
    pub scheduled_date: NaiveDate,
    pub status: DcaStatus,
}

impl DcaScheduleItem {
    pub fn is_due_or_overdue(&self) -> bool {
        matches!(self.status, DcaStatus::DueToday | DcaStatus::Overdue { .. })
    }

    pub fn was_rolled(&self) -> bool {
        self.scheduled_date != self.nominal_date
    }
}

/// Evaluates all enabled DCA plans against recorded Buy transactions to produce
/// prioritized Due / Overdue / Upcoming reminders.
pub fn evaluate_dca_schedules(
    plans: &[DcaPlan],
    assets: &[Asset],
    transactions: &[Transaction],
    today: NaiveDate,
) -> Vec<DcaScheduleItem> {
    let asset_map: HashMap<&str, &Asset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();

    let mut buy_dates_by_asset: HashMap<&str, Vec<NaiveDate>> = HashMap::new();
    for tx in transactions {
        if tx.kind == TransactionKind::Buy {
            buy_dates_by_asset
                .entry(tx.asset_id.as_str())
                .or_default()
                .push(tx.date);
        }
    }

    let mut items = Vec::new();
    for plan in plans {
        if !plan.enabled {
            continue;
        }
        let Some(asset) = asset_map.get(plan.asset_id.as_str()) else {
            continue;
        };

        let buy_dates = buy_dates_by_asset
            .get(plan.asset_id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let (latest_nominal, latest_effective) = plan.latest_occurrence_on_or_before(today);
        let (before_tol, after_tol, overdue_window) = match plan.frequency {
            DcaFrequency::Monthly => (3, 5, 14),
            DcaFrequency::Biweekly => (2, 4, 10),
            DcaFrequency::Weekly => (1, 2, 5),
        };

        let already_logged = buy_dates.iter().any(|&d| {
            d >= latest_effective - Duration::days(before_tol)
                && d <= latest_effective + Duration::days(after_tol)
        });

        let days_since_due = (today - latest_effective).num_days();
        let (nominal_date, scheduled_date, status) =
            if !already_logged && days_since_due >= 0 && days_since_due <= overdue_window {
                let status = if days_since_due == 0 {
                    DcaStatus::DueToday
                } else {
                    DcaStatus::Overdue {
                        days: days_since_due,
                    }
                };
                (latest_nominal, latest_effective, status)
            } else {
                let (next_nominal, next_effective) = plan.next_occurrence_after(today);
                let days_until = (next_effective - today).num_days().max(1);
                (
                    next_nominal,
                    next_effective,
                    DcaStatus::Upcoming { days: days_until },
                )
            };

        items.push(DcaScheduleItem {
            asset: (*asset).clone(),
            plan: plan.clone(),
            nominal_date,
            scheduled_date,
            status,
        });
    }

    // Sort: Overdue & DueToday first (most urgent first), then Upcoming soonest first.
    items.sort_by_key(|item| match item.status {
        DcaStatus::Overdue { days } => (0, -days),
        DcaStatus::DueToday => (1, 0),
        DcaStatus::Upcoming { days } => (2, days),
    });

    items
}
