use clap::Parser;
use std::path::PathBuf;

/// Static checker and human-readable explainer CLI for cron expressions, CI schedules, and overlapping maintenance windows.
#[derive(Debug, Parser)]
#[command(name = "cronlint", version, about, long_about = None)]
pub struct Cli {
    /// One or more 5-field cron expressions or @macros (e.g. "0 2 * * 1-5", "@daily")
    #[arg(value_name = "EXPR")]
    pub expressions: Vec<String>,

    /// Show the next N upcoming fire times
    #[arg(short = 'n', long = "next", value_name = "N")]
    pub next: Option<usize>,

    /// Timezone for --next and --overlap evaluation (IANA name)
    #[arg(long = "tz", default_value = "UTC", value_name = "IANA_TZ")]
    pub tz: String,

    /// Reference start timestamp (RFC3339) for deterministic previews and tests
    #[arg(long = "from", value_name = "RFC3339")]
    pub from: Option<String>,

    /// Check collisions across two or more schedules or workflow entries
    #[arg(long = "overlap")]
    pub overlap: bool,

    /// Maintenance window duration for --overlap (e.g. 0m, 30m, 1h, 1h30m)
    #[arg(long = "window", default_value = "0m", value_name = "DUR")]
    pub window: String,

    /// Lookahead horizon for --overlap checks (e.g. 30d, 90d, 1y)
    #[arg(long = "horizon", default_value = "90d", value_name = "DUR")]
    pub horizon: String,

    /// Maximum number of overlap events to include in output
    #[arg(long = "max-overlaps", default_value_t = 20, value_name = "N")]
    pub max_overlaps: usize,

    /// Inspect GitHub Actions workflow YAML files, directories, or globs (repeatable)
    #[arg(short = 'f', long = "file", value_name = "PATH")]
    pub files: Vec<PathBuf>,

    /// Suppress specific lint rule codes (e.g. --ignore I003 --ignore W001 or --ignore I003,W001)
    #[arg(long = "ignore", value_name = "CODE", value_delimiter = ',')]
    pub ignore: Vec<String>,

    /// Treat warnings as failures (exit code 1)
    #[arg(long = "strict")]
    pub strict: bool,

    /// Suppress human-readable explanations; show diagnostics and overlaps only
    #[arg(short = 'q', long = "quiet")]
    pub quiet: bool,

    /// Emit structured JSON output for CI pipelines
    #[arg(long = "json")]
    pub json: bool,
}
