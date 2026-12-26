# cronlint

[![CI](https://github.com/classical-bit/cronlint/actions/workflows/ci.yml/badge.svg)](https://github.com/classical-bit/cronlint/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/classical-bit/cronlint)](https://github.com/classical-bit/cronlint/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A fast static checker and human-readable explainer CLI for cron expressions, CI schedules, and overlapping maintenance windows — written in Rust.

**Interactive Playground (WebAssembly):** `https://classical-bit.github.io/cronlint/` *(enabled once GitHub Pages is turned on in repository settings)*

## Features

- **Standard 5-field cron & macros:** Parses `minute hour dom month dow` expressions (with named months/weekdays like `JAN`, `MON-FRI`) and `@yearly`, `@annually`, `@monthly`, `@weekly`, `@daily`, `@midnight`, `@hourly`.
- **Static lint rules:** Catches subtle pitfalls before they hit production or CI:
  - `E001` — Unreachable dates (e.g. Feb 31, Apr 31)
  - `W001` — Day-of-month + day-of-week OR semantics quirk
  - `W002` — Leap-day-only schedules (`29 2`)
  - `W003` — Every-minute schedule warning
  - `W004` — CI schedule faster than GitHub Actions' 5-minute minimum
  - `W005` — Redundant `/1` step
  - `W006` — Step larger than field range span
  - `W007` — Redundant single-value range (e.g. `5-5`)
  - `I001` — Day-of-month skipped in shorter selected months
  - `I002` — Non-standard `7` for Sunday (`0` is more portable)
  - `I003` — CI schedule firing on the top of the hour (queue contention)
- **Human-readable explanations & previews:** Translates expressions into plain English and previews upcoming fire times with `--next N` and `--tz <IANA_TZ>`.
- **Overlap detection:** Finds exact timestamp collisions or overlapping maintenance windows (`--overlap --window 45m --horizon 90d`) across two or more expressions or workflow entries.
- **GitHub Actions integration:** Inspects `.github/workflows/*.yml` `on.schedule` blocks with `--file` and emits structured `--json` output for CI pipelines.

## Installation

```sh
cargo install --path .
```

## Usage

```sh
# Lint, explain, and preview the next 5 fire times
cronlint "0 2 * * 1-5" --next 5

# Preview in a specific timezone
cronlint "@daily" --next 3 --tz America/New_York

# Detect overlapping maintenance windows (shared --window or per-schedule @duration)
cronlint --overlap "0 2 * * *" "30 2 * * 1" --window 45m --horizon 30d
cronlint --overlap "0 2 * * *@90m" "0 3 * * 1@15m" --horizon 30d

# Lint GitHub Actions workflow files, directories, or globs and emit JSON
cronlint --file .github/workflows/ --overlap --json
cronlint --file ".github/workflows/*.yml" --ignore I003 --strict
```

### Sample Output

```text
$ cronlint "0 2 * * 1-5" --next 3 --from 2026-12-25T01:00:00Z
Expression: 0 2 * * 1-5
Meaning:    At 02:00, on weekdays (Monday–Friday)
Next 3 run(s) (UTC):
  - 2026-12-25T02:00:00+00:00
  - 2026-12-28T02:00:00+00:00
  - 2026-12-29T02:00:00+00:00

$ cronlint --overlap "0 2 * * *@90m" "0 3 * * 1@15m" --horizon 8d --from 2026-12-20T00:00:00Z --quiet
Expression: 0 2 * * *

Expression: 0 3 * * 1

Overlap check: 1 collision(s) detected (window=0s, horizon=691200s)
  [overlap 900s] expr#1 (`0 2 * * *` @ 2026-12-21T02:00:00+00:00) overlaps expr#2 (`0 3 * * 1` @ 2026-12-21T03:00:00+00:00)
```

### Exit Codes

- `0` — Clean (or warnings only when `--strict` is not set)
- `1` — Parse/lint error, warnings under `--strict`, or detected overlap
- `2` — Invalid CLI arguments or file I/O error

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

[MIT](LICENSE)
