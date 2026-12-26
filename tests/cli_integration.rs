use assert_cmd::Command;
use predicates::prelude::*;
use std::path::PathBuf;

fn fixture_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

#[test]
fn explains_and_previews_next_runs() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.args([
        "0 2 * * 1-5",
        "--next",
        "3",
        "--from",
        "2026-12-25T01:00:00Z",
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains(
        "At 02:00, on weekdays (Monday–Friday)",
    ))
    .stdout(predicate::str::contains("2026-12-25T02:00:00+00:00"))
    .stdout(predicate::str::contains("2026-12-28T02:00:00+00:00"))
    .stdout(predicate::str::contains("2026-12-29T02:00:00+00:00"));
}

#[test]
fn fails_on_impossible_date() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.arg("0 0 31 2 *")
        .assert()
        .code(1)
        .stdout(predicate::str::contains("E001"));
}

#[test]
fn strict_fails_on_warnings() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.args(["0 3 15 * 5", "--strict"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("W001"));
}

#[test]
fn warns_without_failing_when_not_strict() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.arg("0 3 15 * 5")
        .assert()
        .success()
        .stdout(predicate::str::contains("W001"));
}

#[test]
fn detects_workflow_overlaps_in_json() {
    let wf = fixture_path("workflows/nightly.yml");
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    let output = cmd
        .args([
            "--file",
            wf.to_str().unwrap(),
            "--overlap",
            "--window",
            "45m",
            "--horizon",
            "10d",
            "--from",
            "2026-12-20T00:00:00Z",
            "--json",
        ])
        .assert()
        .code(1)
        .get_output()
        .stdout
        .clone();

    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["summary"]["ok"], false);
    assert_eq!(json["summary"]["total_schedules"], 2);
    assert!(json["summary"]["collisions"].as_u64().unwrap() >= 1);
    assert_eq!(json["overlap"]["collisions"][0]["overlap_seconds"], 900);
}

#[test]
fn usage_error_exits_two() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.assert().code(2);
}

#[test]
fn ignores_suppressed_rule_codes() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.args(["0 3 15 * 5", "--strict", "--ignore", "w001"])
        .assert()
        .success()
        .stdout(predicate::str::contains("W001").not());
}

#[test]
fn supports_per_schedule_window_suffix() {
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    let output = cmd
        .args([
            "--overlap",
            "0 2 * * *@90m",
            "0 3 * * 1@15m",
            "--horizon",
            "8d",
            "--from",
            "2026-12-20T00:00:00Z",
            "--json",
        ])
        .assert()
        .code(1)
        .get_output()
        .stdout
        .clone();

    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["summary"]["collisions"], 1);
    assert_eq!(json["overlap"]["collisions"][0]["overlap_seconds"], 900);
}

#[test]
fn accepts_workflow_directory() {
    let dir = fixture_path("workflows");
    let mut cmd = Command::cargo_bin("cronlint").unwrap();
    cmd.args([
        "--file",
        dir.to_str().unwrap(),
        "--overlap",
        "--window",
        "45m",
        "--horizon",
        "10d",
        "--from",
        "2026-12-20T00:00:00Z",
        "--json",
    ])
    .assert()
    .code(1)
    .stdout(predicate::str::contains("Nightly Maintenance"));
}
