use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use clap::Parser;
use cronlint::cli::Cli;
use cronlint::output::{render_json, render_text, CliReport, ReportSummary, ScheduleReport};
use cronlint::{
    expand_workflow_paths, explain, extract_workflow_schedules, find_overlaps, lint, next_runs,
    parse_duration, split_expr_window, CronExpr, LintContext, NamedSchedule, Severity,
};
use std::collections::BTreeSet;
use std::process::ExitCode;

struct InputEntry {
    label: String,
    source: Option<String>,
    expr: String,
    window: Option<Duration>,
    is_ci: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.expressions.is_empty() && cli.files.is_empty() {
        eprintln!("error: provide at least one cron expression or --file <PATH>");
        return ExitCode::from(2);
    }

    let tz: Tz = match cli.tz.parse() {
        Ok(tz) => tz,
        Err(_) => {
            eprintln!("error: unknown IANA timezone `{}`", cli.tz);
            return ExitCode::from(2);
        }
    };

    let ref_time: DateTime<Tz> = match &cli.from {
        Some(raw) => match DateTime::parse_from_rfc3339(raw) {
            Ok(dt) => dt.with_timezone(&tz),
            Err(err) => {
                eprintln!("error: invalid --from timestamp `{raw}`: {err}");
                return ExitCode::from(2);
            }
        },
        None => Utc::now().with_timezone(&tz),
    };

    let window = match parse_duration(&cli.window) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    let horizon = match parse_duration(&cli.horizon) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    let ignored_codes: BTreeSet<String> = cli
        .ignore
        .iter()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty())
        .collect();

    let mut entries = Vec::new();
    for (idx, raw_expr) in cli.expressions.iter().enumerate() {
        let (expr, per_window) = match split_expr_window(raw_expr) {
            Ok(parts) => parts,
            Err(err) => {
                eprintln!("error: invalid window suffix in `{raw_expr}`: {err}");
                return ExitCode::from(2);
            }
        };
        entries.push(InputEntry {
            label: format!("expr#{}", idx + 1),
            source: None,
            expr: expr.to_string(),
            window: per_window,
            is_ci: false,
        });
    }

    let expanded_files = match expand_workflow_paths(&cli.files) {
        Ok(paths) => paths,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    for path in &expanded_files {
        match extract_workflow_schedules(path) {
            Ok(found) => {
                for ws in found {
                    entries.push(InputEntry {
                        label: format!("{}#{}", ws.workflow_name, ws.index),
                        source: Some(ws.path),
                        expr: ws.cron,
                        window: None,
                        is_ci: true,
                    });
                }
            }
            Err(err) => {
                eprintln!("error: {err}");
                return ExitCode::from(2);
            }
        }
    }

    if cli.overlap && entries.len() < 2 {
        eprintln!("error: --overlap requires at least two cron schedules");
        return ExitCode::from(2);
    }

    let mut schedule_reports = Vec::with_capacity(entries.len());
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
                let preview = cli
                    .next
                    .map(|n| {
                        next_runs(&parsed, ref_time, n)
                            .into_iter()
                            .map(|dt| dt.to_rfc3339())
                            .collect()
                    })
                    .unwrap_or_default();

                let expanded = Some(parsed.expanded.clone());
                parsed_for_overlap.push(NamedSchedule {
                    label: entry.label.clone(),
                    expr: parsed,
                    window: entry.window,
                });

                schedule_reports.push(ScheduleReport {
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
                schedule_reports.push(ScheduleReport {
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

    let overlap_report = if cli.overlap && parsed_for_overlap.len() >= 2 {
        Some(find_overlaps(
            &parsed_for_overlap,
            ref_time,
            window,
            horizon,
            cli.max_overlaps,
        ))
    } else {
        None
    };

    let collisions = overlap_report
        .as_ref()
        .map(|r| r.total_collisions)
        .unwrap_or(0);

    let ok = errors == 0 && collisions == 0 && (!cli.strict || warnings == 0);

    let report = CliReport {
        timezone: cli.tz,
        reference_time: ref_time.to_rfc3339(),
        summary: ReportSummary {
            total_schedules: schedule_reports.len(),
            errors,
            warnings,
            info,
            collisions,
            ok,
        },
        schedules: schedule_reports,
        overlap: overlap_report,
    };

    if cli.json {
        match render_json(&report) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("error: failed to serialize JSON output: {err}");
                return ExitCode::from(2);
            }
        }
    } else {
        print!("{}", render_text(&report, cli.quiet));
    }

    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
