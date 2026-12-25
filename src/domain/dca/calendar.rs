use chrono::{Datelike, Duration, NaiveDate, Weekday};

/// Returns `true` if `date` falls on a European exchange / TARGET2 public holiday
/// (New Year's Day, Good Friday, Easter Monday, Labour Day, Christmas Eve, Christmas Day,
/// Boxing Day, and New Year's Eve).
pub fn is_european_market_holiday(date: NaiveDate) -> bool {
    let m = date.month();
    let d = date.day();

    if matches!(
        (m, d),
        (1, 1) | (5, 1) | (12, 24) | (12, 25) | (12, 26) | (12, 31)
    ) {
        return true;
    }

    let easter = gregorian_easter_sunday(date.year());
    date == easter - Duration::days(2) || date == easter + Duration::days(1)
}

/// Returns `true` if `date` is a labour/business day (Monday–Friday and not a European holiday).
pub fn is_business_day(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) && !is_european_market_holiday(date)
}

/// Rolls `date` forward to the next labour/business day if it lands on a weekend or holiday.
pub fn next_business_day(mut date: NaiveDate) -> NaiveDate {
    while !is_business_day(date) {
        date += Duration::days(1);
    }
    date
}

/// Meeus/Jones/Butcher algorithm for Gregorian Easter Sunday.
fn gregorian_easter_sunday(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = ((h + l - 7 * m + 114) % 31) + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32).unwrap()
}

pub fn weekday_from_u8(day: u8) -> Weekday {
    match day % 7 {
        0 => Weekday::Mon,
        1 => Weekday::Tue,
        2 => Weekday::Wed,
        3 => Weekday::Thu,
        4 => Weekday::Fri,
        5 => Weekday::Sat,
        _ => Weekday::Sun,
    }
}

pub fn weekday_name(day: u8) -> &'static str {
    match day % 7 {
        0 => "Monday",
        1 => "Tuesday",
        2 => "Wednesday",
        3 => "Thursday",
        4 => "Friday",
        5 => "Saturday",
        _ => "Sunday",
    }
}

pub fn weekday_short(day: u8) -> &'static str {
    match day % 7 {
        0 => "Mon",
        1 => "Tue",
        2 => "Wed",
        3 => "Thu",
        4 => "Fri",
        5 => "Sat",
        _ => "Sun",
    }
}

pub fn ordinal(day: u8) -> String {
    let suffix = match day % 100 {
        11..=13 => "th",
        _ => match day % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!("{day}{suffix}")
}

pub(super) fn monthly_date(year: i32, month: u32, requested_day: u8) -> NaiveDate {
    let mut day = if requested_day >= 31 {
        31
    } else {
        requested_day.clamp(1, 28)
    };
    while day >= 1 {
        if let Some(d) = NaiveDate::from_ymd_opt(year, month, day as u32) {
            return d;
        }
        day -= 1;
    }
    NaiveDate::from_ymd_opt(year, month, 1).unwrap()
}

pub(super) fn prev_month(year: i32, month: u32) -> (i32, u32) {
    if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}
