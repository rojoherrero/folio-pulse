use super::calendar::{
    monthly_date, next_business_day, ordinal, prev_month, weekday_from_u8, weekday_short,
};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DcaFrequency {
    Monthly,
    Biweekly,
    Weekly,
}

impl DcaFrequency {
    pub const ALL: [DcaFrequency; 3] = [
        DcaFrequency::Monthly,
        DcaFrequency::Biweekly,
        DcaFrequency::Weekly,
    ];

    pub fn as_db_str(self) -> &'static str {
        match self {
            DcaFrequency::Monthly => "MONTHLY",
            DcaFrequency::Biweekly => "BIWEEKLY",
            DcaFrequency::Weekly => "WEEKLY",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "BIWEEKLY" => DcaFrequency::Biweekly,
            "WEEKLY" => DcaFrequency::Weekly,
            _ => DcaFrequency::Monthly,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DcaFrequency::Monthly => "Monthly",
            DcaFrequency::Biweekly => "Biweekly",
            DcaFrequency::Weekly => "Weekly",
        }
    }
}

impl fmt::Display for DcaFrequency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Per-asset Dollar-Cost Averaging schedule.
/// For `Monthly`: `day_of_month` is `1..=28`, or `31` meaning "last day of month".
/// For `Weekly` / `Biweekly`: `weekday` is `0..=6` (`Mon`..`Sun`), and `anchor_date` sets biweekly parity.
/// When `roll_to_next_business_day` is true, dates falling on weekends or European exchange holidays
/// automatically shift forward to the next labour/business day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DcaPlan {
    pub asset_id: String,
    pub enabled: bool,
    pub frequency: DcaFrequency,
    pub day_of_month: u8,
    pub weekday: u8,
    pub anchor_date: NaiveDate,
    pub amount_eur: Option<f64>,
    pub roll_to_next_business_day: bool,
}

impl DcaPlan {
    pub fn default_for_asset(asset_id: String, today: NaiveDate) -> Self {
        Self {
            asset_id,
            enabled: true,
            frequency: DcaFrequency::Monthly,
            day_of_month: today.day().min(28) as u8,
            weekday: today.weekday().num_days_from_monday() as u8,
            anchor_date: today,
            amount_eur: None,
            roll_to_next_business_day: true,
        }
    }

    pub fn chrono_weekday(&self) -> Weekday {
        weekday_from_u8(self.weekday)
    }

    /// Short human-readable summary for badges (e.g. "Monthly · 5th" or "Weekly · Mon").
    pub fn short_label(&self) -> String {
        match self.frequency {
            DcaFrequency::Monthly => {
                if self.day_of_month >= 31 {
                    "Monthly · End".into()
                } else {
                    format!("Monthly · {}", ordinal(self.day_of_month))
                }
            }
            DcaFrequency::Biweekly => format!("Biweekly · {}", weekday_short(self.weekday)),
            DcaFrequency::Weekly => format!("Weekly · {}", weekday_short(self.weekday)),
        }
    }

    /// Adjusts a nominal schedule date forward to the next business day if configured.
    pub fn effective_date(&self, nominal: NaiveDate) -> NaiveDate {
        if self.roll_to_next_business_day {
            next_business_day(nominal)
        } else {
            nominal
        }
    }

    /// Returns `(nominal_date, effective_date)` for the latest cycle whose effective date is `<= ref_date`.
    pub fn latest_occurrence_on_or_before(&self, ref_date: NaiveDate) -> (NaiveDate, NaiveDate) {
        let mut nominal = self.nominal_on_or_before(ref_date);
        while self.effective_date(nominal) > ref_date {
            nominal = self.step_nominal(nominal, -1);
        }
        (nominal, self.effective_date(nominal))
    }

    /// Returns `(nominal_date, effective_date)` for the next cycle whose effective date is `> after_date`.
    pub fn next_occurrence_after(&self, after_date: NaiveDate) -> (NaiveDate, NaiveDate) {
        let mut nominal = self.nominal_on_or_before(after_date);
        while self.effective_date(nominal) <= after_date {
            nominal = self.step_nominal(nominal, 1);
        }
        (nominal, self.effective_date(nominal))
    }

    fn nominal_on_or_before(&self, ref_date: NaiveDate) -> NaiveDate {
        match self.frequency {
            DcaFrequency::Monthly => {
                let this_month =
                    monthly_date(ref_date.year(), ref_date.month(), self.day_of_month);
                if this_month <= ref_date {
                    this_month
                } else {
                    let (py, pm) = prev_month(ref_date.year(), ref_date.month());
                    monthly_date(py, pm, self.day_of_month)
                }
            }
            DcaFrequency::Weekly => {
                let target_wd = self.weekday.min(6) as i64;
                let ref_wd = ref_date.weekday().num_days_from_monday() as i64;
                let back = (ref_wd - target_wd).rem_euclid(7);
                ref_date - Duration::days(back)
            }
            DcaFrequency::Biweekly => {
                let target_wd = self.weekday.min(6) as i64;
                let anchor_wd = self.anchor_date.weekday().num_days_from_monday() as i64;
                let shift = (target_wd - anchor_wd).rem_euclid(7);
                let aligned_anchor = self.anchor_date + Duration::days(shift);

                let diff = (ref_date - aligned_anchor).num_days();
                let periods = diff.div_euclid(14);
                aligned_anchor + Duration::days(periods * 14)
            }
        }
    }

    fn step_nominal(&self, current: NaiveDate, delta_cycles: i32) -> NaiveDate {
        match self.frequency {
            DcaFrequency::Monthly => {
                let total_months = current.year() * 12 + (current.month() as i32 - 1) + delta_cycles;
                let y = total_months.div_euclid(12);
                let m = (total_months.rem_euclid(12) + 1) as u32;
                monthly_date(y, m, self.day_of_month)
            }
            DcaFrequency::Weekly => current + Duration::days(7 * delta_cycles as i64),
            DcaFrequency::Biweekly => current + Duration::days(14 * delta_cycles as i64),
        }
    }
}
