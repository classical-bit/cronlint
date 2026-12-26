use crate::parser::{CronExpr, CronField, FieldKind, SegmentBase};

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const DOW_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Generate a concise, human-readable English description of a parsed cron expression.
pub fn explain(expr: &CronExpr) -> String {
    let time_part = describe_time(&expr.minute, &expr.hour);
    let mut parts = vec![time_part];

    if !expr.dom.is_wildcard && !expr.dow.is_wildcard {
        parts.push(format!(
            "on {} or on {}",
            describe_dom(&expr.dom),
            describe_dow(&expr.dow)
        ));
    } else if !expr.dom.is_wildcard {
        parts.push(format!("on {}", describe_dom(&expr.dom)));
    } else if !expr.dow.is_wildcard {
        parts.push(format!("on {}", describe_dow(&expr.dow)));
    } else if !expr.hour.is_wildcard || expr.minute.is_wildcard {
        // Keep phrasing natural when running every day or every hour.
    }

    if !expr.month.is_wildcard {
        parts.push(format!("in {}", describe_month(&expr.month)));
    }

    let mut sentence = parts.join(", ");
    if let Some(first) = sentence.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    sentence
}

fn describe_time(minute: &CronField, hour: &CronField) -> String {
    // Exact single time: e.g. `02:30`
    if minute.values.len() == 1 && hour.values.len() == 1 {
        return format!("at {:02}:{:02}", hour.values[0], minute.values[0]);
    }

    // Simple wildcard minute step with wildcard hour: `*/15 *`
    if hour.is_wildcard {
        if minute.is_wildcard {
            return "every minute".to_string();
        }
        if let Some(step) = simple_wildcard_step(minute) {
            return format!("every {step} minutes");
        }
        return format!(
            "at minute {} past every hour",
            join_list(&minute.values, |v| v.to_string())
        );
    }

    // Exact minute(s) past specific hour(s)
    if minute.values.len() == 1 {
        let min_str = format!("{:02}", minute.values[0]);
        if let Some(step) = simple_wildcard_step(hour) {
            return format!("at minute {min_str} past every {step} hours");
        }
        return format!(
            "at minute {min_str} past hour {}",
            describe_generic_field(hour, |v| format!("{v:02}"))
        );
    }

    let min_desc = if minute.is_wildcard {
        "every minute".to_string()
    } else if let Some(step) = simple_wildcard_step(minute) {
        format!("every {step} minutes")
    } else {
        format!("at minute {}", join_list(&minute.values, |v| v.to_string()))
    };

    format!(
        "{min_desc} during hour {}",
        describe_generic_field(hour, |v| format!("{v:02}"))
    )
}

fn describe_dom(dom: &CronField) -> String {
    if let Some(step) = simple_wildcard_step(dom) {
        return format!("every {step} days of the month");
    }
    format!(
        "day {} of the month",
        join_list(&dom.values, ordinal)
    )
}

fn describe_dow(dow: &CronField) -> String {
    if dow.values == [1, 2, 3, 4, 5] {
        return "weekdays (Monday–Friday)".to_string();
    }
    if dow.values == [0, 6] {
        return "weekends (Saturday and Sunday)".to_string();
    }
    if let Some((start, end)) = contiguous_range(&dow.values) {
        if end - start >= 2 {
            return format!("{}–{}", DOW_NAMES[start as usize], DOW_NAMES[end as usize]);
        }
    }
    join_list(&dow.values, |v| DOW_NAMES[v as usize].to_string())
}

fn describe_month(month: &CronField) -> String {
    if let Some(step) = simple_wildcard_step(month) {
        return format!("every {step} months");
    }
    if let Some((start, end)) = contiguous_range(&month.values) {
        if end - start >= 2 {
            return format!(
                "{}–{}",
                MONTH_NAMES[(start - 1) as usize],
                MONTH_NAMES[(end - 1) as usize]
            );
        }
    }
    join_list(&month.values, |v| MONTH_NAMES[(v - 1) as usize].to_string())
}

fn describe_generic_field<F: Fn(u8) -> String>(field: &CronField, fmt_val: F) -> String {
    if field.segments.len() == 1 {
        if let SegmentBase::Range { start, end } = field.segments[0].base {
            return match field.segments[0].step {
                Some(step) => format!("{}–{} (step {step})", fmt_val(start), fmt_val(end)),
                None => format!("{}–{}", fmt_val(start), fmt_val(end)),
            };
        }
    }
    if field.kind == FieldKind::Hour {
        if let Some((start, end)) = contiguous_range(&field.values) {
            if end - start >= 2 {
                return format!("{}–{}", fmt_val(start), fmt_val(end));
            }
        }
    }
    join_list(&field.values, fmt_val)
}

fn simple_wildcard_step(field: &CronField) -> Option<u8> {
    if field.segments.len() == 1 && field.segments[0].base == SegmentBase::Wildcard {
        return field.segments[0].step;
    }
    None
}

fn contiguous_range(values: &[u8]) -> Option<(u8, u8)> {
    if values.len() < 2 {
        return None;
    }
    for pair in values.windows(2) {
        if pair[1] != pair[0] + 1 {
            return None;
        }
    }
    Some((*values.first()?, *values.last()?))
}

fn join_list<F: Fn(u8) -> String>(values: &[u8], fmt_val: F) -> String {
    let items: Vec<String> = values.iter().copied().map(fmt_val).collect();
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        _ => {
            let last = items.last().unwrap();
            format!("{}, and {}", items[..items.len() - 1].join(", "), last)
        }
    }
}

fn ordinal(n: u8) -> String {
    let suffix = match n % 100 {
        11..=13 => "th",
        _ => match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_common_schedules() {
        let e1 = CronExpr::parse("0 2 * * 1-5").unwrap();
        assert_eq!(explain(&e1), "At 02:00, on weekdays (Monday–Friday)");

        let e2 = CronExpr::parse("*/15 * * * *").unwrap();
        assert_eq!(explain(&e2), "Every 15 minutes");

        let e3 = CronExpr::parse("@daily").unwrap();
        assert_eq!(explain(&e3), "At 00:00");

        let e4 = CronExpr::parse("0 9 1 1 *").unwrap();
        assert_eq!(
            explain(&e4),
            "At 09:00, on day 1st of the month, in January"
        );

        let e5 = CronExpr::parse("0 3 15 * 5").unwrap();
        assert_eq!(
            explain(&e5),
            "At 03:00, on day 15th of the month or on Friday"
        );
    }
}
