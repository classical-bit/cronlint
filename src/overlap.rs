use crate::parser::CronExpr;
use crate::schedule::next_runs;
use chrono::{DateTime, Duration};
use chrono_tz::Tz;
use serde::Serialize;
use thiserror::Error;

/// A named schedule participating in an overlap check.
#[derive(Debug, Clone)]
pub struct NamedSchedule {
    pub label: String,
    pub expr: CronExpr,
}

/// A single detected collision between two schedule occurrences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlapEvent {
    pub first_label: String,
    pub first_expr: String,
    pub first_start: String,
    pub second_label: String,
    pub second_expr: String,
    pub second_start: String,
    pub overlap_seconds: i64,
}

/// Summary report returned by [`find_overlaps`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlapReport {
    pub window_seconds: i64,
    pub horizon_seconds: i64,
    pub total_collisions: usize,
    pub truncated: bool,
    pub collisions: Vec<OverlapEvent>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DurationError {
    #[error("duration string is empty")]
    Empty,
    #[error(
        "invalid duration `{0}` (expected forms like `30m`, `1h`, `1h30m`, `90s`, `30d`, `1y`)"
    )]
    Invalid(String),
}

/// Parse a simple human duration like `0m`, `45m`, `1h`, `1h30m`, `30d`, or `1y`.
pub fn parse_duration(input: &str) -> Result<Duration, DurationError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(DurationError::Empty);
    }

    let mut total_secs: i64 = 0;
    let mut num_buf = String::new();
    let mut saw_unit = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else {
            if num_buf.is_empty() {
                return Err(DurationError::Invalid(trimmed.to_string()));
            }
            let n: i64 = num_buf
                .parse()
                .map_err(|_| DurationError::Invalid(trimmed.to_string()))?;
            num_buf.clear();

            let mult = match ch {
                's' | 'S' => 1,
                'm' | 'M' => 60,
                'h' | 'H' => 3_600,
                'd' | 'D' => 86_400,
                'w' | 'W' => 604_800,
                'y' | 'Y' => 31_536_000,
                _ => return Err(DurationError::Invalid(trimmed.to_string())),
            };
            total_secs = total_secs
                .checked_add(
                    n.checked_mul(mult)
                        .ok_or_else(|| DurationError::Invalid(trimmed.to_string()))?,
                )
                .ok_or_else(|| DurationError::Invalid(trimmed.to_string()))?;
            saw_unit = true;
        }
    }

    if !saw_unit || !num_buf.is_empty() {
        return Err(DurationError::Invalid(trimmed.to_string()));
    }

    Ok(Duration::seconds(total_secs))
}

/// Detect collisions across two or more schedules within `[from, from + horizon]`.
///
/// When `window` is zero, only exact start-timestamp collisions are reported.
/// When `window > 0`, half-open `[start, start + window)` interval overlaps are reported.
pub fn find_overlaps(
    schedules: &[NamedSchedule],
    from: DateTime<Tz>,
    window: Duration,
    horizon: Duration,
    max_events: usize,
) -> OverlapReport {
    let end = from + horizon;
    let window_secs = window.num_seconds().max(0);
    let horizon_secs = horizon.num_seconds().max(0);

    // Collect occurrences within the horizon for each schedule.
    // Cap per-schedule occurrences to prevent runaway memory on `* * * * *` with a 1y horizon.
    const MAX_RUNS_PER_SCHEDULE: usize = 50_000;
    let mut all_runs: Vec<Vec<DateTime<Tz>>> = Vec::with_capacity(schedules.len());
    for sched in schedules {
        let mut runs = Vec::new();
        for dt in next_runs(
            &sched.expr,
            from - Duration::seconds(1),
            MAX_RUNS_PER_SCHEDULE,
        ) {
            if dt > end {
                break;
            }
            if dt >= from {
                runs.push(dt);
            }
        }
        all_runs.push(runs);
    }

    let mut collisions = Vec::new();
    let mut total_collisions = 0usize;
    let mut truncated = false;

    for i in 0..schedules.len() {
        for j in (i + 1)..schedules.len() {
            let runs_a = &all_runs[i];
            let runs_b = &all_runs[j];
            let mut b_start_idx = 0usize;

            for &a_start in runs_a {
                let a_end = a_start + window;

                while b_start_idx < runs_b.len() {
                    let b_end = runs_b[b_start_idx] + window;
                    if (window_secs == 0 && runs_b[b_start_idx] < a_start)
                        || (window_secs > 0 && b_end <= a_start)
                    {
                        b_start_idx += 1;
                    } else {
                        break;
                    }
                }

                let mut k = b_start_idx;
                while k < runs_b.len() {
                    let b_start = runs_b[k];
                    let b_end = b_start + window;

                    if window_secs == 0 {
                        if b_start > a_start {
                            break;
                        }
                        if b_start == a_start {
                            total_collisions += 1;
                            if collisions.len() < max_events {
                                collisions.push(OverlapEvent {
                                    first_label: schedules[i].label.clone(),
                                    first_expr: schedules[i].expr.raw.clone(),
                                    first_start: a_start.to_rfc3339(),
                                    second_label: schedules[j].label.clone(),
                                    second_expr: schedules[j].expr.raw.clone(),
                                    second_start: b_start.to_rfc3339(),
                                    overlap_seconds: 0,
                                });
                            } else {
                                truncated = true;
                            }
                        }
                    } else {
                        if b_start >= a_end {
                            break;
                        }
                        let overlap_start = a_start.max(b_start);
                        let overlap_end = a_end.min(b_end);
                        if overlap_start < overlap_end {
                            total_collisions += 1;
                            if collisions.len() < max_events {
                                collisions.push(OverlapEvent {
                                    first_label: schedules[i].label.clone(),
                                    first_expr: schedules[i].expr.raw.clone(),
                                    first_start: a_start.to_rfc3339(),
                                    second_label: schedules[j].label.clone(),
                                    second_expr: schedules[j].expr.raw.clone(),
                                    second_start: b_start.to_rfc3339(),
                                    overlap_seconds: (overlap_end - overlap_start).num_seconds(),
                                });
                            } else {
                                truncated = true;
                            }
                        }
                    }
                    k += 1;
                }
            }
        }
    }

    OverlapReport {
        window_seconds: window_secs,
        horizon_seconds: horizon_secs,
        total_collisions,
        truncated,
        collisions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn utc(s: &str) -> DateTime<Tz> {
        DateTime::parse_from_rfc3339(s)
            .unwrap()
            .with_timezone(&Utc)
            .with_timezone(&Tz::UTC)
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("0m").unwrap(), Duration::seconds(0));
        assert_eq!(parse_duration("45m").unwrap(), Duration::minutes(45));
        assert_eq!(parse_duration("1h30m").unwrap(), Duration::minutes(90));
        assert_eq!(parse_duration("2d").unwrap(), Duration::days(2));
        assert!(parse_duration("").is_err());
        assert!(parse_duration("15").is_err());
        assert!(parse_duration("10q").is_err());
    }

    #[test]
    fn detects_exact_collisions() {
        let schedules = vec![
            NamedSchedule {
                label: "backup".to_string(),
                expr: CronExpr::parse("0 2 * * *").unwrap(),
            },
            NamedSchedule {
                label: "cleanup".to_string(),
                expr: CronExpr::parse("0 2 * * 1").unwrap(),
            },
        ];

        let report = find_overlaps(
            &schedules,
            utc("2026-12-20T00:00:00Z"),
            Duration::minutes(0),
            Duration::days(14),
            10,
        );
        assert_eq!(report.total_collisions, 2);
        assert_eq!(report.collisions[0].overlap_seconds, 0);
    }

    #[test]
    fn detects_window_overlaps() {
        let schedules = vec![
            NamedSchedule {
                label: "db-backup".to_string(),
                expr: CronExpr::parse("0 2 * * *").unwrap(),
            },
            NamedSchedule {
                label: "reindex".to_string(),
                expr: CronExpr::parse("30 2 * * 1").unwrap(),
            },
        ];

        let report = find_overlaps(
            &schedules,
            utc("2026-12-20T00:00:00Z"),
            Duration::minutes(45),
            Duration::days(8),
            10,
        );
        assert_eq!(report.total_collisions, 1);
        assert_eq!(report.collisions[0].overlap_seconds, 900); // 15 minutes
    }

    #[test]
    fn disjoint_windows_do_not_collide() {
        let schedules = vec![
            NamedSchedule {
                label: "a".to_string(),
                expr: CronExpr::parse("0 2 * * *").unwrap(),
            },
            NamedSchedule {
                label: "b".to_string(),
                expr: CronExpr::parse("0 4 * * *").unwrap(),
            },
        ];

        let report = find_overlaps(
            &schedules,
            utc("2026-12-20T00:00:00Z"),
            Duration::minutes(60),
            Duration::days(7),
            10,
        );
        assert_eq!(report.total_collisions, 0);
    }
}
