use crate::parser::{CronExpr, CronField, SegmentBase};
use serde::Serialize;

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// Optional context for context-sensitive lint rules (e.g. CI workflows).
#[derive(Debug, Clone, Copy, Default)]
pub struct LintContext {
    pub is_ci: bool,
}

/// A single lint finding produced for a cron expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

fn max_days_in_month(month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 29,
        _ => 31,
    }
}

/// Run all static lint rules against a parsed [`CronExpr`].
pub fn lint(expr: &CronExpr, ctx: LintContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();

    check_impossible_dates(expr, &mut diags);
    check_dom_dow_quirk(expr, &mut diags);
    check_frequency(expr, ctx, &mut diags);
    check_step_and_range_quirks(expr, &mut diags);
    check_sunday_seven(expr, &mut diags);
    check_ci_thundering_herd(expr, ctx, &mut diags);

    diags
}

fn check_impossible_dates(expr: &CronExpr, diags: &mut Vec<Diagnostic>) {
    if expr.dom.is_wildcard {
        return;
    }

    let mut any_valid = false;
    let mut only_feb_29 = true;
    let mut skipped_months = Vec::new();

    for &m in &expr.month.values {
        let max_day = max_days_in_month(m);
        let month_has_valid = expr.dom.values.iter().any(|&d| d <= max_day);
        if month_has_valid {
            any_valid = true;
            if expr
                .dom
                .values
                .iter()
                .any(|&d| !(m == 2 && d == 29) && d <= max_day)
            {
                only_feb_29 = false;
            }
        } else {
            skipped_months.push(m);
        }
    }

    if !any_valid {
        diags.push(Diagnostic {
            code: "E001",
            severity: Severity::Error,
            message: format!(
                "unreachable date: day-of-month `{}` never occurs in month `{}`",
                expr.dom.raw, expr.month.raw
            ),
            hint: Some("Use a valid calendar day for the selected month(s).".to_string()),
        });
        return;
    }

    if only_feb_29 && !expr.month.is_wildcard {
        diags.push(Diagnostic {
            code: "W002",
            severity: Severity::Warning,
            message: "schedule only matches February 29 (leap years only)".to_string(),
            hint: Some(
                "Runs occur roughly once every 4 years (and skip non-leap century years)."
                    .to_string(),
            ),
        });
    } else if !skipped_months.is_empty() && !expr.month.is_wildcard {
        diags.push(Diagnostic {
            code: "I001",
            severity: Severity::Info,
            message: format!(
                "day-of-month `{}` does not exist in {} selected month(s) and will be skipped there",
                expr.dom.raw,
                skipped_months.len()
            ),
            hint: Some("Consider using day 28 if you need a guaranteed monthly run.".to_string()),
        });
    }
}

fn check_dom_dow_quirk(expr: &CronExpr, diags: &mut Vec<Diagnostic>) {
    if !expr.dom.is_wildcard && !expr.dow.is_wildcard {
        diags.push(Diagnostic {
            code: "W001",
            severity: Severity::Warning,
            message: "both day-of-month and day-of-week are restricted; standard cron treats them as OR, not AND".to_string(),
            hint: Some(
                "This job runs when either field matches. Guard inside the job if you intended AND (e.g. \"Friday the 13th\")."
                    .to_string(),
            ),
        });
    }
}

fn check_frequency(expr: &CronExpr, ctx: LintContext, diags: &mut Vec<Diagnostic>) {
    let every_minute = expr.minute.values.len() == 60;
    if every_minute {
        diags.push(Diagnostic {
            code: "W003",
            severity: Severity::Warning,
            message: "schedule runs every minute (1,440 times/day when active)".to_string(),
            hint: Some(if ctx.is_ci {
                "GitHub Actions enforces a 5-minute minimum schedule interval and may delay or drop frequent runs.".to_string()
            } else {
                "Verify whether a less frequent interval (e.g. `*/5` or `*/15`) is sufficient.".to_string()
            }),
        });
        return;
    }

    if ctx.is_ci && expr.minute.values.len() > 1 {
        let min_gap = expr
            .minute
            .values
            .windows(2)
            .map(|w| w[1] - w[0])
            .chain(std::iter::once(
                60 - expr.minute.values[expr.minute.values.len() - 1] + expr.minute.values[0],
            ))
            .min()
            .unwrap_or(60);

        if min_gap < 5 {
            diags.push(Diagnostic {
                code: "W004",
                severity: Severity::Warning,
                message: format!(
                    "CI schedule fires every {min_gap} minute(s), faster than GitHub Actions' 5-minute minimum"
                ),
                hint: Some("Use `*/5` or a longer interval to avoid throttled or skipped runs.".to_string()),
            });
        }
    }
}

fn check_step_and_range_quirks(expr: &CronExpr, diags: &mut Vec<Diagnostic>) {
    for field in expr.fields() {
        check_field_quirks(field, diags);
    }
}

fn check_field_quirks(field: &CronField, diags: &mut Vec<Diagnostic>) {
    let (min_b, max_b) = field.kind.bounds();

    for seg in &field.segments {
        if let Some(step) = seg.step {
            if step == 1 {
                diags.push(Diagnostic {
                    code: "W005",
                    severity: Severity::Warning,
                    message: format!(
                        "redundant `/1` step in {} field `{}`",
                        field.kind.label(),
                        field.raw
                    ),
                    hint: Some("Remove `/1` for clarity; it has no effect.".to_string()),
                });
            }

            let span = match seg.base {
                SegmentBase::Wildcard => (max_b - min_b) as usize,
                SegmentBase::Range { start, end } => (end - start) as usize,
                SegmentBase::Single { value } => (max_b - value) as usize,
            };

            if step as usize > span && span > 0 {
                diags.push(Diagnostic {
                    code: "W006",
                    severity: Severity::Warning,
                    message: format!(
                        "step `/{step}` exceeds the {} range span ({span}) in `{}` — only the start value ever matches",
                        field.kind.label(),
                        field.raw
                    ),
                    hint: Some("Replace with the single value or reduce the step.".to_string()),
                });
            }
        }

        if let SegmentBase::Range { start, end } = seg.base {
            if start == end {
                diags.push(Diagnostic {
                    code: "W007",
                    severity: Severity::Warning,
                    message: format!(
                        "redundant single-value range `{start}-{end}` in {} field",
                        field.kind.label()
                    ),
                    hint: Some(format!("Use `{start}` instead of `{start}-{end}`.")),
                });
            }
        }
    }
}

fn check_sunday_seven(expr: &CronExpr, diags: &mut Vec<Diagnostic>) {
    let uses_seven = expr.dow.segments.iter().any(|s| match s.base {
        SegmentBase::Single { value } => value == 7,
        SegmentBase::Range { start, end } => start == 7 || end == 7,
        SegmentBase::Wildcard => false,
    });

    if uses_seven {
        diags.push(Diagnostic {
            code: "I002",
            severity: Severity::Info,
            message:
                "day-of-week uses `7` for Sunday; `0` is more portable across cron implementations"
                    .to_string(),
            hint: Some("Replace `7` with `0` (or `SUN`).".to_string()),
        });
    }
}

fn check_ci_thundering_herd(expr: &CronExpr, ctx: LintContext, diags: &mut Vec<Diagnostic>) {
    if ctx.is_ci && expr.minute.values == [0] && !expr.hour.values.is_empty() {
        diags.push(Diagnostic {
            code: "I003",
            severity: Severity::Info,
            message: "CI schedule runs on the hour (minute `0`), where GitHub Actions experiences peak load".to_string(),
            hint: Some("Offsetting the minute (e.g. `17` or `42`) reduces queue delays.".to_string()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(input: &str, is_ci: bool) -> Vec<&'static str> {
        let expr = CronExpr::parse(input).unwrap();
        lint(&expr, LintContext { is_ci })
            .into_iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn detects_unreachable_feb_31() {
        assert!(codes("0 0 31 2 *", false).contains(&"E001"));
        assert!(codes("0 0 31 4,6,9,11 *", false).contains(&"E001"));
    }

    #[test]
    fn detects_leap_day_only() {
        assert!(codes("0 0 29 2 *", false).contains(&"W002"));
    }

    #[test]
    fn detects_dom_and_dow_quirk() {
        assert!(codes("0 3 15 * 5", false).contains(&"W001"));
    }

    #[test]
    fn detects_high_frequency_and_ci_rules() {
        assert!(codes("* * * * *", false).contains(&"W003"));
        assert!(codes("*/2 * * * *", true).contains(&"W004"));
        assert!(!codes("*/2 * * * *", false).contains(&"W004"));
        assert!(codes("0 2 * * *", true).contains(&"I003"));
    }

    #[test]
    fn detects_step_and_range_quirks() {
        assert!(codes("*/1 * * * *", false).contains(&"W005"));
        assert!(codes("*/90 * * * *", false).contains(&"W006"));
        assert!(codes("5-5 0 * * *", false).contains(&"W007"));
        assert!(codes("0 0 * * 7", false).contains(&"I002"));
    }

    #[test]
    fn clean_expression_has_no_errors_or_warnings() {
        let expr = CronExpr::parse("15 2 * * 1-5").unwrap();
        let diags = lint(&expr, LintContext::default());
        assert!(diags.is_empty());
    }
}
