use serde_yml::Value;
use std::fs;
use std::path::Path;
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
}
