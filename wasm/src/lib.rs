use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use cronlint::output::{CliReport, ReportSummary, ScheduleReport};
use cronlint::{
    explain, extract_from_str, find_overlaps, lint, next_runs, parse_duration, split_expr_window,
    CronExpr, LintContext, NamedSchedule, Severity,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use wasm_bindgen::prelude::*;

#[derive(Debug, Deserialize)]
struct ScheduleRequest {
    expressions: Vec<String>,
    #[serde(default = "default_tz")]
    tz: String,
    #[serde(default = "default_next")]
    next: usize,
    #[serde(default)]
    overlap: bool,
    #[serde(default = "default_window")]
    window: String,
    #[serde(default = "default_horizon")]
    horizon: String,
    #[serde(default)]
    ignore: Vec<String>,
    #[serde(default)]
    is_ci: bool,
    #[serde(default)]
    strict: bool,
}

#[derive(Debug, Deserialize)]
struct WorkflowRequest {
    yaml: String,
    #[serde(default = "default_tz")]
    tz: String,
    #[serde(default = "default_next")]
    next: usize,
    #[serde(default = "default_window")]
    window: String,
    #[serde(default = "default_horizon")]
    horizon: String,
    #[serde(default)]
    ignore: Vec<String>,
    #[serde(default)]
    strict: bool,
}

#[derive(Debug, Serialize)]
struct ErrorPayload {
    error: String,
}

fn default_tz() -> String {
    "UTC".to_string()
}

fn default_next() -> usize {
    5
}

fn default_window() -> String {
    "0m".to_string()
}

fn default_horizon() -> String {
    "90d".to_string()
}

fn now_in_tz(tz: Tz) -> DateTime<Tz> {
    let millis = js_sys::Date::now() as i64;
    Utc.timestamp_millis_opt(millis)
        .single()
        .unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap())
        .with_timezone(&tz)
}

fn err_json(msg: impl Into<String>) -> String {
    serde_json::to_string(&ErrorPayload { error: msg.into() })
        .unwrap_or_else(|_| "{\"error\":\"serialization failure\"}".to_string())
}

struct Entry {
    label: String,
    source: Option<String>,
    expr: String,
    window: Option<chrono::Duration>,
    is_ci: bool,
}

struct EvalOptions<'a> {
    tz_str: &'a str,
    next_count: usize,
    overlap: bool,
    window_str: &'a str,
    horizon_str: &'a str,
    ignore: &'a [String],
    strict: bool,
}

fn evaluate(entries: Vec<Entry>, opts: EvalOptions<'_>) -> String {
    let tz: Tz = match opts.tz_str.parse() {
        Ok(tz) => tz,
        Err(_) => return err_json(format!("Unknown IANA timezone `{}`", opts.tz_str)),
    };

    let window = match parse_duration(opts.window_str) {
        Ok(d) => d,
        Err(err) => return err_json(err.to_string()),
    };

    let horizon = match parse_duration(opts.horizon_str) {
        Ok(d) => d,
        Err(err) => return err_json(err.to_string()),
    };

    let ignored_codes: BTreeSet<String> = opts
        .ignore
        .iter()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty())
        .collect();

    let ref_time = now_in_tz(tz);
    let mut schedules = Vec::with_capacity(entries.len());
    let mut parsed_for_overlap = Vec::new();
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut info = 0usize;

    for entry in entries {
        match CronExpr::parse(&entry.expr) {
            Ok(parsed) => {
                let diags: Vec<_> = lint(&parsed, LintContext { is_ci: entry.is_ci })
                    .into_iter()
                    .filter(|d| !ignored_codes.contains(&d.code.to_ascii_uppercase()))
                    .collect();
                for d in &diags {
                    match d.severity {
                        Severity::Error => errors += 1,
                        Severity::Warning => warnings += 1,
                        Severity::Info => info += 1,
                    }
                }

                let explanation = explain(&parsed);
                let preview = if opts.next_count > 0 {
                    next_runs(&parsed, ref_time, opts.next_count.min(20))
                        .into_iter()
                        .map(|dt| dt.to_rfc3339())
                        .collect()
                } else {
                    Vec::new()
                };

                let expanded = Some(parsed.expanded.clone());
                parsed_for_overlap.push(NamedSchedule {
                    label: entry.label.clone(),
                    expr: parsed,
                    window: entry.window,
                });

                schedules.push(ScheduleReport {
                    label: entry.label,
                    source: entry.source,
                    expression: entry.expr,
                    expanded,
                    valid: true,
                    parse_error: None,
                    explanation: Some(explanation),
                    diagnostics: diags,
                    next_runs: preview,
                });
            }
            Err(err) => {
                errors += 1;
                schedules.push(ScheduleReport {
                    label: entry.label,
                    source: entry.source,
                    expression: entry.expr,
                    expanded: None,
                    valid: false,
                    parse_error: Some(err.to_string()),
                    explanation: None,
                    diagnostics: Vec::new(),
                    next_runs: Vec::new(),
                });
            }
        }
    }

    let overlap_report = if opts.overlap && parsed_for_overlap.len() >= 2 {
        Some(find_overlaps(
            &parsed_for_overlap,
            ref_time,
            window,
            horizon,
            25,
        ))
    } else {
        None
    };

    let collisions = overlap_report
        .as_ref()
        .map(|r| r.total_collisions)
        .unwrap_or(0);
    let ok = errors == 0 && collisions == 0 && (!opts.strict || warnings == 0);

    let report = CliReport {
        timezone: opts.tz_str.to_string(),
        reference_time: ref_time.to_rfc3339(),
        summary: ReportSummary {
            total_schedules: schedules.len(),
            errors,
            warnings,
            info,
            collisions,
            ok,
        },
        schedules,
        overlap: overlap_report,
    };

    serde_json::to_string(&report).unwrap_or_else(|e| err_json(e.to_string()))
}

#[wasm_bindgen]
pub fn inspect_schedules(req_json: &str) -> String {
    let req: ScheduleRequest = match serde_json::from_str(req_json) {
        Ok(r) => r,
        Err(err) => return err_json(format!("Invalid request JSON: {err}")),
    };

    let mut entries = Vec::new();
    for (idx, raw) in req.expressions.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (expr, per_window) = match split_expr_window(trimmed) {
            Ok(parts) => parts,
            Err(err) => {
                return err_json(format!("Invalid window suffix in `{trimmed}`: {err}"));
            }
        };
        entries.push(Entry {
            label: format!("expr#{}", idx + 1),
            source: None,
            expr: expr.to_string(),
            window: per_window,
            is_ci: req.is_ci,
        });
    }

    if entries.is_empty() {
        return err_json("Enter at least one cron expression.");
    }

    evaluate(
        entries,
        EvalOptions {
            tz_str: &req.tz,
            next_count: req.next,
            overlap: req.overlap,
            window_str: &req.window,
            horizon_str: &req.horizon,
            ignore: &req.ignore,
            strict: req.strict,
        },
    )
}

#[wasm_bindgen]
pub fn inspect_workflow_yaml(req_json: &str) -> String {
    let req: WorkflowRequest = match serde_json::from_str(req_json) {
        Ok(r) => r,
        Err(err) => return err_json(format!("Invalid request JSON: {err}")),
    };

    let found = match extract_from_str("workflow.yml", &req.yaml) {
        Ok(items) => items,
        Err(err) => return err_json(err.to_string()),
    };

    if found.is_empty() {
        return err_json("No `on.schedule[].cron` entries found in the YAML.");
    }

    let entries = found
        .into_iter()
        .map(|ws| Entry {
            label: format!("{}#{}", ws.workflow_name, ws.index),
            source: Some(ws.path),
            expr: ws.cron,
            window: None,
            is_ci: true,
        })
        .collect();

    evaluate(
        entries,
        EvalOptions {
            tz_str: &req.tz,
            next_count: req.next,
            overlap: true,
            window_str: &req.window,
            horizon_str: &req.horizon,
            ignore: &req.ignore,
            strict: req.strict,
        },
    )
}
