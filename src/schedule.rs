use crate::parser::CronExpr;
use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveTime, TimeZone, Timelike};
use chrono_tz::Tz;

const MAX_LOOKAHEAD_YEARS: i32 = 100;

/// Compute the next `count` fire times strictly after `from` in the given timezone.
pub fn next_runs(expr: &CronExpr, from: DateTime<Tz>, count: usize) -> Vec<DateTime<Tz>> {
    if count == 0 || !has_any_valid_date(expr) {
        return Vec::new();
    }

    let max_year = from.year() + MAX_LOOKAHEAD_YEARS;
    let mut results = Vec::with_capacity(count);

    // Start at the next whole minute strictly after `from`.
    let mut cursor = from
        .with_second(0)
        .and_then(|dt| dt.with_nanosecond(0))
        .unwrap_or(from)
        + Duration::minutes(1);

    while results.len() < count {
        if cursor.year() > max_year {
            break;
        }

        let year = cursor.year();
        let month = cursor.month() as u8;

        // 1. Advance month if needed.
        if !expr.month.matches(month) {
            if let Some(next_month_start) = advance_to_next_month(year, month, cursor.timezone()) {
                cursor = next_month_start;
                continue;
            }
            break;
        }

        // 2. Advance day if needed.
        let day = cursor.day() as u8;
        let weekday = cursor.weekday().num_days_from_sunday() as u8;
        if !day_matches(expr, day, weekday) {
            if let Some(next_day_start) =
                advance_to_next_day(cursor.date_naive(), cursor.timezone())
            {
                cursor = next_day_start;
                continue;
            }
            break;
        }

        // 3. Advance hour if needed.
        let hour = cursor.hour() as u8;
        if !expr.hour.matches(hour) {
            cursor += Duration::hours(1);
            if let Some(aligned) = cursor.with_minute(0).and_then(|d| d.with_second(0)) {
                cursor = aligned;
            }
            continue;
        }

        // 4. Advance minute if needed.
        let minute = cursor.minute() as u8;
        if !expr.minute.matches(minute) {
            cursor += Duration::minutes(1);
            continue;
        }

        results.push(cursor);
        cursor += Duration::minutes(1);
    }

    results
}

fn has_any_valid_date(expr: &CronExpr) -> bool {
    if expr.dom.is_wildcard {
        return true;
    }
    expr.month.values.iter().any(|&m| {
        let max_day = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 29,
            _ => 31,
        };
        expr.dom.values.iter().any(|&d| d <= max_day)
    })
}

fn day_matches(expr: &CronExpr, dom: u8, dow: u8) -> bool {
    let dom_match = expr.dom.matches(dom);
    let dow_match = expr.dow.matches(dow);

    if !expr.dom.is_wildcard && !expr.dow.is_wildcard {
        dom_match || dow_match
    } else {
        dom_match && dow_match
    }
}

fn advance_to_next_month(year: i32, month: u8, tz: Tz) -> Option<DateTime<Tz>> {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let date = NaiveDate::from_ymd_opt(next_year, next_month.into(), 1)?;
    resolve_local_start(date, tz)
}

fn advance_to_next_day(date: NaiveDate, tz: Tz) -> Option<DateTime<Tz>> {
    let next = date.succ_opt()?;
    resolve_local_start(next, tz)
}

fn resolve_local_start(date: NaiveDate, tz: Tz) -> Option<DateTime<Tz>> {
    let naive = date.and_time(NaiveTime::from_hms_opt(0, 0, 0)?);
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt),
        LocalResult::Ambiguous(earliest, _) => Some(earliest),
        LocalResult::None => {
            // Handle midnight DST spring-forward by stepping forward up to 3 hours.
            for h in 1..=3 {
                let fallback = date.and_time(NaiveTime::from_hms_opt(h, 0, 0)?);
                if let Some(dt) = tz.from_local_datetime(&fallback).earliest() {
                    return Some(dt);
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn utc(s: &str) -> DateTime<Tz> {
        let dt = DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        dt.with_timezone(&Tz::UTC)
    }

    #[test]
    fn computes_weekday_schedule() {
        let expr = CronExpr::parse("0 2 * * 1-5").unwrap();
        // 2026-12-25 is a Friday.
        let runs = next_runs(&expr, utc("2026-12-25T01:00:00Z"), 3);
        let formatted: Vec<String> = runs.iter().map(|d| d.to_rfc3339()).collect();
        assert_eq!(
            formatted,
            vec![
                "2026-12-25T02:00:00+00:00",
                "2026-12-28T02:00:00+00:00",
                "2026-12-29T02:00:00+00:00",
            ]
        );
    }

    #[test]
    fn uses_or_semantics_when_both_dom_and_dow_are_set() {
        let expr = CronExpr::parse("0 9 1 * 1").unwrap();
        // 2026-12-01 is Tuesday; first Monday after Dec 1 is Dec 7.
        let runs = next_runs(&expr, utc("2026-11-30T10:00:00Z"), 2);
        let formatted: Vec<String> = runs.iter().map(|d| d.to_rfc3339()).collect();
        assert_eq!(
            formatted,
            vec!["2026-12-01T09:00:00+00:00", "2026-12-07T09:00:00+00:00"]
        );
    }

    #[test]
    fn impossible_date_returns_empty() {
        let expr = CronExpr::parse("0 0 31 2 *").unwrap();
        let runs = next_runs(&expr, utc("2026-01-01T00:00:00Z"), 3);
        assert!(runs.is_empty());
    }

    #[test]
    fn leap_day_finds_2028() {
        let expr = CronExpr::parse("0 0 29 2 *").unwrap();
        let runs = next_runs(&expr, utc("2026-01-01T00:00:00Z"), 2);
        let formatted: Vec<String> = runs.iter().map(|d| d.to_rfc3339()).collect();
        assert_eq!(
            formatted,
            vec!["2028-02-29T00:00:00+00:00", "2032-02-29T00:00:00+00:00"]
        );
    }
}
