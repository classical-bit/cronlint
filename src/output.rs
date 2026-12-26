use crate::lint::{Diagnostic, Severity};
use crate::overlap::OverlapReport;
use serde::Serialize;

/// Complete inspection result for a single cron expression or workflow entry.
#[derive(Debug, Clone, Serialize)]
pub struct ScheduleReport {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub expression: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expanded: Option<String>,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub next_runs: Vec<String>,
}

/// Top-level JSON / text report emitted by the CLI.
#[derive(Debug, Clone, Serialize)]
pub struct CliReport {
    pub timezone: String,
    pub reference_time: String,
    pub schedules: Vec<ScheduleReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlap: Option<OverlapReport>,
    pub summary: ReportSummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportSummary {
    pub total_schedules: usize,
    pub errors: usize,
    pub warnings: usize,
    pub info: usize,
    pub collisions: usize,
    pub ok: bool,
}

pub fn render_json(report: &CliReport) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}

pub fn render_text(report: &CliReport, quiet: bool) -> String {
    let mut out = String::new();

    for (idx, sched) in report.schedules.iter().enumerate() {
        if idx > 0 && !out.ends_with("\n\n") {
            out.push('\n');
        }

        if let Some(source) = &sched.source {
            out.push_str(&format!("{} ({source})\n", sched.label));
        }
        out.push_str(&format!("Expression: {}\n", sched.expression));

        if let Some(expanded) = &sched.expanded {
            if expanded != &sched.expression {
                out.push_str(&format!("Expanded:   {expanded}\n"));
            }
        }

        if let Some(err) = &sched.parse_error {
            out.push_str(&format!("  [error] {err}\n"));
            continue;
        }

        if !quiet {
            if let Some(explanation) = &sched.explanation {
                out.push_str(&format!("Meaning:    {explanation}\n"));
            }
        }

        for diag in &sched.diagnostics {
            let sev = match diag.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "info",
            };
            out.push_str(&format!("  [{sev} {}] {}\n", diag.code, diag.message));
            if let Some(hint) = &diag.hint {
                out.push_str(&format!("    hint: {hint}\n"));
            }
        }

        if !sched.next_runs.is_empty() {
            out.push_str(&format!(
                "Next {} run(s) ({}):\n",
                sched.next_runs.len(),
                report.timezone
            ));
            for run in &sched.next_runs {
                out.push_str(&format!("  - {run}\n"));
            }
        }
    }

    if let Some(overlap) = &report.overlap {
        if !out.is_empty() {
            out.push('\n');
        }
        if overlap.total_collisions == 0 {
            out.push_str(&format!(
                "Overlap check: no collisions found (window={}s, horizon={}s)\n",
                overlap.window_seconds, overlap.horizon_seconds
            ));
        } else {
            out.push_str(&format!(
                "Overlap check: {} collision(s) detected (window={}s, horizon={}s)\n",
                overlap.total_collisions, overlap.window_seconds, overlap.horizon_seconds
            ));
            for ev in &overlap.collisions {
                if ev.overlap_seconds == 0 {
                    out.push_str(&format!(
                        "  [collision] {} (`{}`) and {} (`{}`) both fire at {}\n",
                        ev.first_label,
                        ev.first_expr,
                        ev.second_label,
                        ev.second_expr,
                        ev.first_start
                    ));
                } else {
                    out.push_str(&format!(
                        "  [overlap {}s] {} (`{}` @ {}) overlaps {} (`{}` @ {})\n",
                        ev.overlap_seconds,
                        ev.first_label,
                        ev.first_expr,
                        ev.first_start,
                        ev.second_label,
                        ev.second_expr,
                        ev.second_start
                    ));
                }
            }
            if overlap.truncated {
                out.push_str(&format!(
                    "  ... truncated ({} shown of {} total)\n",
                    overlap.collisions.len(),
                    overlap.total_collisions
                ));
            }
        }
    }

    out
}
