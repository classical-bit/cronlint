use serde::Serialize;
use std::collections::BTreeSet;
use std::fmt;
use thiserror::Error;

/// Errors produced when parsing a cron expression or macro.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ParseError {
    #[error("cron expression is empty")]
    Empty,

    #[error("unsupported macro `{0}` (cannot compute calendar fire times)")]
    UnsupportedMacro(String),

    #[error("unknown macro `{0}` (expected @yearly, @annually, @monthly, @weekly, @daily, @midnight, or @hourly)")]
    UnknownMacro(String),

    #[error("expected 5 fields (minute hour dom month dow), got {found} in `{expr}`")]
    WrongFieldCount { found: usize, expr: String },

    #[error("invalid {field} field `{token}`: {reason}")]
    InvalidField {
        field: &'static str,
        token: String,
        reason: String,
    },
}

/// Which of the five standard cron fields a [`CronField`] represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Minute,
    Hour,
    DayOfMonth,
    Month,
    DayOfWeek,
}

impl FieldKind {
    pub fn label(self) -> &'static str {
        match self {
            FieldKind::Minute => "minute",
            FieldKind::Hour => "hour",
            FieldKind::DayOfMonth => "day-of-month",
            FieldKind::Month => "month",
            FieldKind::DayOfWeek => "day-of-week",
        }
    }

    pub fn bounds(self) -> (u8, u8) {
        match self {
            FieldKind::Minute => (0, 59),
            FieldKind::Hour => (0, 23),
            FieldKind::DayOfMonth => (1, 31),
            FieldKind::Month => (1, 12),
            FieldKind::DayOfWeek => (0, 7),
        }
    }

    pub fn canonical_bounds(self) -> (u8, u8) {
        match self {
            FieldKind::DayOfWeek => (0, 6),
            other => other.bounds(),
        }
    }
}

/// The base atom of a comma-separated cron segment before any `/step`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SegmentBase {
    Wildcard,
    Single { value: u8 },
    Range { start: u8, end: u8 },
}

/// A single comma-separated segment inside a cron field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldSegment {
    pub base: SegmentBase,
    pub step: Option<u8>,
}

/// A parsed cron field preserving both its AST segments and expanded sorted values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CronField {
    pub kind: FieldKind,
    pub raw: String,
    pub segments: Vec<FieldSegment>,
    pub values: Vec<u8>,
    pub is_wildcard: bool,
}

impl CronField {
    pub fn matches(&self, value: u8) -> bool {
        self.values.binary_search(&value).is_ok()
    }
}

/// A parsed standard 5-field cron expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CronExpr {
    pub raw: String,
    pub expanded: String,
    pub macro_name: Option<String>,
    pub minute: CronField,
    pub hour: CronField,
    pub dom: CronField,
    pub month: CronField,
    pub dow: CronField,
}

impl CronExpr {
    /// Parse a 5-field cron expression or a standard `@macro`.
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ParseError::Empty);
        }

        let (expanded, macro_name) = if trimmed.starts_with('@') {
            let lower = trimmed.to_ascii_lowercase();
            let mapped = match lower.as_str() {
                "@yearly" | "@annually" => "0 0 1 1 *",
                "@monthly" => "0 0 1 * *",
                "@weekly" => "0 0 * * 0",
                "@daily" | "@midnight" => "0 0 * * *",
                "@hourly" => "0 * * * *",
                "@reboot" => return Err(ParseError::UnsupportedMacro(trimmed.to_string())),
                _ => return Err(ParseError::UnknownMacro(trimmed.to_string())),
            };
            (mapped.to_string(), Some(lower))
        } else {
            (trimmed.to_string(), None)
        };

        let parts: Vec<&str> = expanded.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(ParseError::WrongFieldCount {
                found: parts.len(),
                expr: trimmed.to_string(),
            });
        }

        let minute = parse_field(FieldKind::Minute, parts[0])?;
        let hour = parse_field(FieldKind::Hour, parts[1])?;
        let dom = parse_field(FieldKind::DayOfMonth, parts[2])?;
        let month = parse_field(FieldKind::Month, parts[3])?;
        let dow = parse_field(FieldKind::DayOfWeek, parts[4])?;

        Ok(Self {
            raw: trimmed.to_string(),
            expanded: parts.join(" "),
            macro_name,
            minute,
            hour,
            dom,
            month,
            dow,
        })
    }

    pub fn fields(&self) -> [&CronField; 5] {
        [&self.minute, &self.hour, &self.dom, &self.month, &self.dow]
    }
}

impl fmt::Display for CronExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

fn parse_field(kind: FieldKind, raw: &str) -> Result<CronField, ParseError> {
    let field = kind.label();
    let (min_bound, max_bound) = kind.bounds();
    let (canon_min, canon_max) = kind.canonical_bounds();

    if raw.is_empty() {
        return Err(ParseError::InvalidField {
            field,
            token: raw.to_string(),
            reason: "field cannot be empty".to_string(),
        });
    }

    let mut segments = Vec::new();
    let mut set = BTreeSet::new();

    for part in raw.split(',') {
        if part.is_empty() {
            return Err(ParseError::InvalidField {
                field,
                token: raw.to_string(),
                reason: "empty element in comma-separated list".to_string(),
            });
        }

        let (base_str, step) = if let Some((left, right)) = part.split_once('/') {
            if right.contains('/') {
                return Err(ParseError::InvalidField {
                    field,
                    token: part.to_string(),
                    reason: "multiple `/` step separators in segment".to_string(),
                });
            }
            if right.is_empty() {
                return Err(ParseError::InvalidField {
                    field,
                    token: part.to_string(),
                    reason: "missing step value after `/`".to_string(),
                });
            }
            let step_val: u8 = right.parse().map_err(|_| ParseError::InvalidField {
                field,
                token: part.to_string(),
                reason: format!("step `{right}` is not a valid positive integer"),
            })?;
            if step_val == 0 {
                return Err(ParseError::InvalidField {
                    field,
                    token: part.to_string(),
                    reason: "step value must be at least 1".to_string(),
                });
            }
            (left, Some(step_val))
        } else {
            (part, None)
        };

        let (base, range_start, range_end) = if base_str == "*" {
            (SegmentBase::Wildcard, canon_min, canon_max)
        } else if let Some((start_s, end_s)) = base_str.split_once('-') {
            if end_s.contains('-') {
                return Err(ParseError::InvalidField {
                    field,
                    token: part.to_string(),
                    reason: "multiple `-` range separators in segment".to_string(),
                });
            }
            let start = parse_value(kind, start_s, part)?;
            let end = parse_value(kind, end_s, part)?;
            if start > end {
                return Err(ParseError::InvalidField {
                    field,
                    token: part.to_string(),
                    reason: format!("range start ({start}) is greater than range end ({end})"),
                });
            }
            (SegmentBase::Range { start, end }, start, end)
        } else {
            let val = parse_value(kind, base_str, part)?;
            // Standard Vixie cron allows `N/step` meaning start at N through max bound.
            let effective_end = if step.is_some() { max_bound } else { val };
            (SegmentBase::Single { value: val }, val, effective_end)
        };

        if range_start < min_bound || range_end > max_bound {
            return Err(ParseError::InvalidField {
                field,
                token: part.to_string(),
                reason: format!("value out of bounds ({min_bound}..={max_bound})"),
            });
        }

        let step_usize = step.unwrap_or(1) as usize;
        let mut current = range_start;
        loop {
            let normalized = if kind == FieldKind::DayOfWeek && current == 7 {
                0
            } else {
                current
            };
            set.insert(normalized);
            let next = current as usize + step_usize;
            if next > range_end as usize {
                break;
            }
            current = next as u8;
        }

        segments.push(FieldSegment { base, step });
    }

    let is_wildcard = raw == "*";
    let values: Vec<u8> = set.into_iter().collect();

    Ok(CronField {
        kind,
        raw: raw.to_string(),
        segments,
        values,
        is_wildcard,
    })
}

fn parse_value(kind: FieldKind, raw: &str, full_token: &str) -> Result<u8, ParseError> {
    let field = kind.label();
    if raw.is_empty() {
        return Err(ParseError::InvalidField {
            field,
            token: full_token.to_string(),
            reason: "missing value".to_string(),
        });
    }

    let upper = raw.to_ascii_uppercase();
    let named = match kind {
        FieldKind::Month => match upper.as_str() {
            "JAN" => Some(1),
            "FEB" => Some(2),
            "MAR" => Some(3),
            "APR" => Some(4),
            "MAY" => Some(5),
            "JUN" => Some(6),
            "JUL" => Some(7),
            "AUG" => Some(8),
            "SEP" => Some(9),
            "OCT" => Some(10),
            "NOV" => Some(11),
            "DEC" => Some(12),
            _ => None,
        },
        FieldKind::DayOfWeek => match upper.as_str() {
            "SUN" => Some(0),
            "MON" => Some(1),
            "TUE" => Some(2),
            "WED" => Some(3),
            "THU" => Some(4),
            "FRI" => Some(5),
            "SAT" => Some(6),
            _ => None,
        },
        _ => None,
    };

    if let Some(v) = named {
        return Ok(v);
    }

    let val: u8 = raw.parse().map_err(|_| ParseError::InvalidField {
        field,
        token: full_token.to_string(),
        reason: format!("invalid value `{raw}`"),
    })?;

    let (min_b, max_b) = kind.bounds();
    if val < min_b || val > max_b {
        return Err(ParseError::InvalidField {
            field,
            token: full_token.to_string(),
            reason: format!("value `{val}` out of bounds ({min_b}..={max_b})"),
        });
    }

    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_expression() {
        let expr = CronExpr::parse("0 2 * * 1-5").unwrap();
        assert_eq!(expr.minute.values, vec![0]);
        assert_eq!(expr.hour.values, vec![2]);
        assert!(expr.dom.is_wildcard);
        assert!(expr.month.is_wildcard);
        assert_eq!(expr.dow.values, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn parses_macros() {
        let daily = CronExpr::parse("@daily").unwrap();
        assert_eq!(daily.expanded, "0 0 * * *");
        assert_eq!(daily.macro_name.as_deref(), Some("@daily"));

        let yearly = CronExpr::parse("@ANNUALLY").unwrap();
        assert_eq!(yearly.expanded, "0 0 1 1 *");
    }

    #[test]
    fn parses_named_months_and_days() {
        let expr = CronExpr::parse("15 9 * JAN,JUN MON-FRI").unwrap();
        assert_eq!(expr.month.values, vec![1, 6]);
        assert_eq!(expr.dow.values, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn normalizes_sunday_seven_to_zero() {
        let expr = CronExpr::parse("0 0 * * 7").unwrap();
        assert_eq!(expr.dow.values, vec![0]);
    }

    #[test]
    fn parses_step_and_single_step() {
        let expr = CronExpr::parse("*/15 9-17/2 * * *").unwrap();
        assert_eq!(expr.minute.values, vec![0, 15, 30, 45]);
        assert_eq!(expr.hour.values, vec![9, 11, 13, 15, 17]);

        let from_five = CronExpr::parse("5/20 * * * *").unwrap();
        assert_eq!(from_five.minute.values, vec![5, 25, 45]);
    }

    #[test]
    fn rejects_invalid_expressions() {
        assert!(matches!(CronExpr::parse(""), Err(ParseError::Empty)));
        assert!(matches!(
            CronExpr::parse("@reboot"),
            Err(ParseError::UnsupportedMacro(_))
        ));
        assert!(matches!(
            CronExpr::parse("@hourlyish"),
            Err(ParseError::UnknownMacro(_))
        ));
        assert!(matches!(
            CronExpr::parse("0 0 * *"),
            Err(ParseError::WrongFieldCount { found: 4, .. })
        ));
        assert!(matches!(
            CronExpr::parse("60 0 * * *"),
            Err(ParseError::InvalidField {
                field: "minute",
                ..
            })
        ));
        assert!(matches!(
            CronExpr::parse("*/0 * * * *"),
            Err(ParseError::InvalidField {
                field: "minute",
                ..
            })
        ));
        assert!(matches!(
            CronExpr::parse("10-2 * * * *"),
            Err(ParseError::InvalidField {
                field: "minute",
                ..
            })
        ));
    }
}
