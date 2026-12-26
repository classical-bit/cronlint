use serde_yml::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// A cron schedule entry extracted from a GitHub Actions workflow YAML file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowSchedule {
    pub path: String,
    pub workflow_name: String,
    pub index: usize,
    pub cron: String,
}

#[derive(Debug, Error)]
pub enum WorkflowError {
    #[error("failed to read workflow file `{path}`: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse YAML in `{path}`: {source}")]
    Yaml {
        path: String,
        #[source]
        source: serde_yml::Error,
    },
    #[error("invalid glob pattern `{pattern}`: {message}")]
    Glob { pattern: String, message: String },
}

/// Expand file paths, directories (recursively finding `*.yml`/`*.yaml`), and glob patterns.
pub fn expand_workflow_paths(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, WorkflowError> {
    let mut seen = BTreeSet::new();
    let mut results = Vec::new();

    for input in inputs {
        let s = input.to_string_lossy();
        if s.contains('*') || s.contains('?') || s.contains('[') {
            let paths = glob::glob(&s).map_err(|err| WorkflowError::Glob {
                pattern: s.to_string(),
                message: err.msg.to_string(),
            })?;
            let mut matched = Vec::new();
            for entry in paths {
                let path = entry.map_err(|err| WorkflowError::Io {
                    path: err.path().display().to_string(),
                    source: err.into(),
                })?;
                if path.is_file() {
                    matched.push(path);
                }
            }
            matched.sort();
            for path in matched {
                if seen.insert(path.clone()) {
                    results.push(path);
                }
            }
        } else if input.is_dir() {
            let mut dir_files = Vec::new();
            collect_yaml_files(input, &mut dir_files)?;
            dir_files.sort();
            for path in dir_files {
                if seen.insert(path.clone()) {
                    results.push(path);
                }
            }
        } else if seen.insert(input.clone()) {
            results.push(input.clone());
        }
    }

    Ok(results)
}

fn collect_yaml_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), WorkflowError> {
    let entries = fs::read_dir(dir).map_err(|source| WorkflowError::Io {
        path: dir.display().to_string(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| WorkflowError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(&path, out)?;
        } else if path.is_file() {
            let is_yaml = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("yml") || e.eq_ignore_ascii_case("yaml"))
                .unwrap_or(false);
            if is_yaml {
                out.push(path);
            }
        }
    }

    Ok(())
}

/// Extract all `on.schedule[].cron` entries from a GitHub Actions workflow file.
pub fn extract_workflow_schedules(path: &Path) -> Result<Vec<WorkflowSchedule>, WorkflowError> {
    let path_str = path.display().to_string();
    let content = fs::read_to_string(path).map_err(|source| WorkflowError::Io {
        path: path_str.clone(),
        source,
    })?;
    extract_from_str(&path_str, &content)
}

/// Extract `on.schedule[].cron` entries from a YAML string.
pub fn extract_from_str(
    path_label: &str,
    yaml_content: &str,
) -> Result<Vec<WorkflowSchedule>, WorkflowError> {
    let doc: Value = serde_yml::from_str(yaml_content).map_err(|source| WorkflowError::Yaml {
        path: path_label.to_string(),
        source,
    })?;

    let Some(root) = doc.as_mapping() else {
        return Ok(Vec::new());
    };

    let workflow_name = root
        .get(Value::String("name".to_string()))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            Path::new(path_label)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path_label)
                .to_string()
        });

    // YAML 1.1 parsers may interpret bare `on:` as boolean `true`.
    let on_value = root
        .get(Value::String("on".to_string()))
        .or_else(|| root.get(Value::Bool(true)));

    let Some(on_map) = on_value.and_then(Value::as_mapping) else {
        return Ok(Vec::new());
    };

    let Some(schedule_seq) = on_map
        .get(Value::String("schedule".to_string()))
        .and_then(Value::as_sequence)
    else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for (idx, item) in schedule_seq.iter().enumerate() {
        if let Some(cron) = item
            .as_mapping()
            .and_then(|m| m.get(Value::String("cron".to_string())))
            .and_then(Value::as_str)
        {
            out.push(WorkflowSchedule {
                path: path_label.to_string(),
                workflow_name: workflow_name.clone(),
                index: idx + 1,
                cron: cron.to_string(),
            });
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_multiple_schedules() {
        let yaml = r#"
name: Nightly Checks
on:
  push:
    branches: [main]
  schedule:
    - cron: '17 2 * * *'
    - cron: '0 6 * * 1'
jobs:
  test:
    runs-on: ubuntu-latest
"#;
        let items = extract_from_str(".github/workflows/nightly.yml", yaml).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].workflow_name, "Nightly Checks");
        assert_eq!(items[0].cron, "17 2 * * *");
        assert_eq!(items[1].index, 2);
        assert_eq!(items[1].cron, "0 6 * * 1");
    }

    #[test]
    fn returns_empty_when_no_schedule_trigger() {
        let yaml = r#"
name: Push Only
on: [push, pull_request]
jobs: {}
"#;
        let items = extract_from_str("push.yml", yaml).unwrap();
        assert!(items.is_empty());
    }

    #[test]
    fn expands_directory_and_glob() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.yml");
        let b = dir.path().join("b.yaml");
        let c = dir.path().join("ignore.txt");
        fs::write(&a, "name: A\n").unwrap();
        fs::write(&b, "name: B\n").unwrap();
        fs::write(&c, "not yaml").unwrap();

        let from_dir = expand_workflow_paths(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(from_dir, vec![a.clone(), b.clone()]);

        let pattern = dir.path().join("*.yml");
        let from_glob = expand_workflow_paths(&[pattern]).unwrap();
        assert_eq!(from_glob, vec![a]);
    }
}
