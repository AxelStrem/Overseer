//! Values: operators, comparison, and one kind of value read as another.

use crate::types::{OverseerError, OverseerValue};
use chrono::{DateTime, Datelike, Local, TimeDelta, Utc};
use std::borrow::Cow;
use super::{BinaryOperator, FormulaEvaluator, ListItem, Reads};

impl FormulaEvaluator {
    /// For parameter extraction, convert complex visual types to String for text fields
    pub(super) fn value_for_param_extraction(v: &OverseerValue) -> OverseerValue {
        match v {
            OverseerValue::Color(color) => OverseerValue::String(color.to_string()),
            OverseerValue::CssSize(size) => OverseerValue::String(size.to_string()),
            _ => v.clone(),
        }
    }

    /// Apply a binary operator to two values
    pub(super) fn apply_binary_operator(
        left: &OverseerValue,
        operator: &BinaryOperator,
        right: &OverseerValue,
    ) -> Result<OverseerValue, OverseerError> {
        // Boolean operators handled in evaluate_expression for short-circuit
        if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
            unreachable!("Boolean ops handled earlier")
        }
        // For comparisons, use rich comparison semantics
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::LessThan
                | BinaryOperator::LessThanOrEqual
                | BinaryOperator::GreaterThan
                | BinaryOperator::GreaterThanOrEqual
        ) {
            use std::cmp::Ordering;
            let ord = Self::compare_values(left, right)?;
            let res = match operator {
                BinaryOperator::Equal => OverseerValue::Boolean(ord == Ordering::Equal),
                BinaryOperator::NotEqual => OverseerValue::Boolean(ord != Ordering::Equal),
                BinaryOperator::LessThan => OverseerValue::Boolean(ord == Ordering::Less),
                BinaryOperator::LessThanOrEqual => {
                    OverseerValue::Boolean(ord == Ordering::Less || ord == Ordering::Equal)
                }
                BinaryOperator::GreaterThan => OverseerValue::Boolean(ord == Ordering::Greater),
                BinaryOperator::GreaterThanOrEqual => {
                    OverseerValue::Boolean(ord == Ordering::Greater || ord == Ordering::Equal)
                }
                _ => unreachable!(),
            };
            return Ok(res);
        }

        // `+` joins text. The test is whether a side cannot be read as a number, not whether it
        // is a string: values often reach a formula as strings that hold numbers, and "5" + "3"
        // has always been 8. A side that is nothing joins as nothing, since a field not yet
        // filled in is ordinary; nothing added to a number stays the error it was.
        if matches!(operator, BinaryOperator::Add) {
            let is_text = |v: &OverseerValue| match v {
                OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => {
                    s.parse::<f64>().is_err()
                }
                _ => false,
            };
            if is_text(left) || is_text(right) {
                return Ok(OverseerValue::String(
                    Self::value_to_string(left) + &Self::value_to_string(right),
                ));
            }
        }

        // For arithmetic, convert both to numbers
        let left_num = Self::value_to_number(left)?;
        let right_num = Self::value_to_number(right)?;

        let result = match operator {
            BinaryOperator::Add => OverseerValue::Float(left_num + right_num),
            BinaryOperator::Subtract => OverseerValue::Float(left_num - right_num),
            BinaryOperator::Multiply => OverseerValue::Float(left_num * right_num),
            BinaryOperator::Divide => {
                if right_num == 0.0 {
                    return Err(OverseerError::FormulaError("Division by zero".to_string()));
                }
                OverseerValue::Float(left_num / right_num)
            }
            // What is left over. Rust's `%` keeps the sign of the left operand, as C does and
            // as every language a formula here is likely to be written by habit from does:
            // -1 % 3 is -1, not 2. Worth knowing before using it to pick one of three things.
            BinaryOperator::Modulo => {
                if right_num == 0.0 {
                    return Err(OverseerError::FormulaError("Modulo by zero".to_string()));
                }
                OverseerValue::Float(left_num % right_num)
            }
            BinaryOperator::Equal => OverseerValue::Boolean(left_num == right_num),
            BinaryOperator::NotEqual => OverseerValue::Boolean(left_num != right_num),
            BinaryOperator::LessThan => OverseerValue::Boolean(left_num < right_num),
            BinaryOperator::LessThanOrEqual => OverseerValue::Boolean(left_num <= right_num),
            BinaryOperator::GreaterThan => OverseerValue::Boolean(left_num > right_num),
            BinaryOperator::GreaterThanOrEqual => OverseerValue::Boolean(left_num >= right_num),
            BinaryOperator::And => {
                // Should have been handled earlier; fallback without short-circuit
                let lb = Self::value_to_bool(left)?;
                let rb = Self::value_to_bool(right)?;
                OverseerValue::Boolean(lb && rb)
            }
            BinaryOperator::Or => {
                let lb = Self::value_to_bool(left)?;
                let rb = Self::value_to_bool(right)?;
                OverseerValue::Boolean(lb || rb)
            }
        };

        // For arithmetic results, normalize integers if whole
        Ok(match result {
            OverseerValue::Float(f) => {
                if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                    OverseerValue::Integer(f as i64)
                } else {
                    OverseerValue::Float(f)
                }
            }
            other => other,
        })
    }

    /// The order two values are put in by a caller sorting: nothing and the empty text first, then
    /// numbers, then text.
    ///
    /// A comparison in a formula takes each pair by its own rule, a number and a text as texts, and
    /// those rules make a circle: 9 before 10, 10 before `"5"`, `"5"` before 9. The standard sort
    /// panics on one, which took down the opening of a windowed list with a mixed `sort-by`.
    pub fn compare_for_sort(a: &OverseerValue, b: &OverseerValue) -> std::cmp::Ordering {
        fn kind(value: &OverseerValue) -> u8 {
            match value {
                OverseerValue::Null => 0,
                OverseerValue::String(s) if s.is_empty() => 0,
                OverseerValue::Integer(_) | OverseerValue::Float(_) => 1,
                _ => 2,
            }
        }
        kind(a).cmp(&kind(b)).then_with(|| match (a, b) {
            (OverseerValue::Integer(x), OverseerValue::Integer(y)) => x.cmp(y),
            _ if kind(a) == 1 => {
                let of = |value: &OverseerValue| match value {
                    OverseerValue::Integer(i) => *i as f64,
                    OverseerValue::Float(f) => *f,
                    _ => 0.0,
                };
                let (x, y) = (of(a), of(b));
                x.partial_cmp(&y).unwrap_or_else(|| x.total_cmp(&y))
            }
            _ => Self::text_compared(a).cmp(&Self::text_compared(b)),
        })
    }

    /// The text a value is compared by: its own, but for a moment, which is written one way
    /// whatever offset it was given in, so that the order of the texts is the order of the
    /// moments and one moment is one text.
    ///
    /// Everything that compares goes by this one text - the operators, `max` and `min`, a sort, an
    /// index's keys and a summary's - so none can answer differently from another. And since every
    /// value has just one, the order has no circles in a list that mixes moments with other text,
    /// as it would were a pair compared as moments only when both are.
    pub(crate) fn text_compared(value: &OverseerValue) -> Cow<'_, str> {
        match value {
            OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => {
                Self::moment_compared(s).map_or(Cow::Borrowed(s.as_str()), Cow::Owned)
            }
            other => Cow::Owned(Self::value_to_string(other)),
        }
    }

    /// A whole moment as `text_compared` writes it, or nothing for any other text: in UTC, with
    /// what is zero at its end left out, `2026-01-01T10:00:00.5`, and only the date at midnight.
    /// So a longer one is always the later, and a bare date, which is its midnight, is already
    /// written so.
    fn moment_compared(text: &str) -> Option<String> {
        // Asked of every text compared, nearly none of them a moment: a look at its shape first.
        let b = text.as_bytes();
        let shaped = b.len() > 10
            && b[4] == b'-'
            && b[7] == b'-'
            && matches!(b[10], b'T' | b't' | b' ')
            && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|at| b[*at].is_ascii_digit());
        if !shaped {
            return None;
        }
        let moment = Self::moment_in(text)?;
        // An offset can take a moment out of the years four digits write, and such a one would not
        // sort by its text.
        if !(0..=9999).contains(&moment.year()) {
            return None;
        }
        if moment.time() == chrono::NaiveTime::MIN {
            return Some(moment.format("%Y-%m-%d").to_string());
        }
        let mut written = moment.format("%Y-%m-%dT%H:%M:%S%.f").to_string();
        if written.contains('.') {
            written.truncate(written.trim_end_matches('0').len());
        }
        Some(written)
    }

    /// Compare values (numbers/strings/bools/dates/timestamps) with sensible defaults. Text, dates
    /// and timestamps are compared by `text_compared`, and so is a value with one of another kind.
    pub(super) fn compare_values(
        a: &OverseerValue,
        b: &OverseerValue,
    ) -> Result<std::cmp::Ordering, OverseerError> {
        use std::cmp::Ordering;
        Ok(match (a, b) {
            (OverseerValue::Integer(x), OverseerValue::Integer(y)) => x.cmp(y),
            (OverseerValue::Float(x), OverseerValue::Float(y)) => {
                x.partial_cmp(y).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::Integer(x), OverseerValue::Float(y)) => {
                (*x as f64).partial_cmp(y).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::Float(x), OverseerValue::Integer(y)) => {
                x.partial_cmp(&(*y as f64)).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::Boolean(x), OverseerValue::Boolean(y)) => x.cmp(y),
            _ => Self::text_compared(a).cmp(&Self::text_compared(b)),
        })
    }

    /// Convert an OverseerValue to a number for arithmetic/comparisons
    pub(super) fn value_to_number(value: &OverseerValue) -> Result<f64, OverseerError> {
        match value {
            OverseerValue::Null => Err(OverseerError::FormulaError(
                "Cannot convert null to number".to_string(),
            )),
            OverseerValue::Integer(i) => Ok(*i as f64), // i64
            OverseerValue::Float(f) => Ok(*f),
            OverseerValue::String(s) => s.parse::<f64>().map_err(|_| {
                OverseerError::FormulaError(format!("Cannot convert '{}' to number", s))
            }),
            _ => Err(OverseerError::FormulaError(
                "Cannot convert value to number".to_string(),
            )),
        }
    }

    /// Convert an OverseerValue to boolean for logical operations
    pub(super) fn value_to_bool(value: &OverseerValue) -> Result<bool, OverseerError> {
        match value {
            OverseerValue::Null => Ok(false),
            OverseerValue::Boolean(b) => Ok(*b),
            OverseerValue::Integer(i) => Ok(*i != 0),
            OverseerValue::Float(f) => Ok(*f != 0.0),
            OverseerValue::String(s) => {
                let sl = s.to_lowercase();
                if sl == "true" {
                    Ok(true)
                } else if sl == "false" {
                    Ok(false)
                } else if let Ok(n) = s.parse::<f64>() {
                    Ok(n != 0.0)
                } else {
                    Ok(!s.is_empty())
                } // treat non-empty strings as true, empty as false
            }
            OverseerValue::Date(d) => Ok(!d.is_empty()),
            OverseerValue::Timestamp(ts) => Ok(!ts.is_empty()),
            _ => Err(OverseerError::FormulaError(
                "Cannot convert value to bool".to_string(),
            )),
        }
    }

    /// An instant, however it was written.
    ///
    /// One parser for every date function, because they were three and they disagreed.
    /// `same_day` read "2026-08-12T09:17:00" quite happily while `days_since` refused it, so a
    /// task written by the bot sorted by a date the document could not subtract - and reported
    /// "invalid formula error" in the one field a person actually looks at. Whether a string is
    /// a timestamp is not a question two functions in the same document may answer differently.
    ///
    /// Accepted: RFC3339; a space in place of the `T`; a trailing `Z`; no zone at all; and a
    /// bare date, which is midnight.
    ///
    /// With no zone the instant is taken as UTC. It is genuinely ambiguous - someone writing a
    /// wall-clock time usually means their own - but UTC is what `same_day` has always assumed,
    /// and a silent change of meaning is worse than a documented guess. Anything writing a
    /// timestamp should include the offset; the guides say so.
    pub(crate) fn to_utc(v: &OverseerValue) -> Option<chrono::DateTime<chrono::Utc>> {
        match v {
            OverseerValue::Date(text) | OverseerValue::Timestamp(text) | OverseerValue::String(text) => {
                Self::moment_in(text)
            }
            _ => None,
        }
    }

    /// `to_utc`, of text.
    fn moment_in(text: &str) -> Option<DateTime<Utc>> {
        use chrono::{NaiveDate, NaiveDateTime};
        let txt = text.trim();
        if let Ok(dt) = DateTime::parse_from_rfc3339(txt) {
            return Some(dt.with_timezone(&Utc));
        }
        let mut patched = txt.replace('T', " ");
        if patched.ends_with('Z') {
            patched = patched.trim_end_matches('Z').trim_end().to_string();
        }
        for fmt in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
            if let Ok(ndt) = NaiveDateTime::parse_from_str(&patched, fmt) {
                return Some(DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc));
            }
        }
        let nd = NaiveDate::parse_from_str(txt, "%Y-%m-%d").ok()?;
        Some(DateTime::<Utc>::from_naive_utc_and_offset(
            nd.and_hms_opt(0, 0, 0)?,
            Utc,
        ))
    }

    /// A moment moved by a duration, or nothing when the duration is more than one can hold or
    /// the result falls outside the years 0000 to 9999. The library reaches further, but a year
    /// past those is written with a sign, and a timestamp written so is not read back.
    pub(crate) fn moved(from: DateTime<Utc>, by: Option<TimeDelta>) -> Option<DateTime<Utc>> {
        from.checked_add_signed(by?).filter(|to| (0..=9999).contains(&to.year()))
    }

    /// A date value as a local calendar date, however it was written.
    ///
    /// Timestamps are instants and dates are not, so turning one into the other needs a
    /// timezone; local is the one the person reading the document lives in.
    ///
    /// A bare date is taken as written rather than run through UTC and back: "2026-08-12" is
    /// the 12th to whoever wrote it, and west of Greenwich the round trip would make it the
    /// 11th.
    pub(crate) fn to_local_date(v: &OverseerValue) -> Option<chrono::NaiveDate> {
        use chrono::{NaiveDate, Offset};
        if let OverseerValue::Date(d) = v {
            return NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok();
        }
        if let OverseerValue::Timestamp(ts) | OverseerValue::String(ts) = v {
            if let Ok(nd) = NaiveDate::parse_from_str(ts.trim(), "%Y-%m-%d") {
                return Some(nd);
            }
        }
        let moment = Self::to_utc(v)?;
        // `date_naive` panics when the zone's offset takes a moment past the last day there is.
        let offset = DateTime::<Local>::from(moment).offset().fix();
        moment.naive_utc().checked_add_offset(offset).map(|local| local.date())
    }
    pub(crate) fn value_to_string(v: &OverseerValue) -> String {
        match v {
            OverseerValue::Null => "".to_string(),
            OverseerValue::Integer(i) => i.to_string(),
            OverseerValue::Float(f) => f.to_string(),
            OverseerValue::String(s) => s.clone(),
            OverseerValue::Boolean(b) => b.to_string(),
            OverseerValue::Date(d) => d.clone(),
            OverseerValue::Timestamp(ts) => ts.clone(),
            OverseerValue::Color(c) => c.to_string(),
            OverseerValue::CssSize(s) => s.to_string(),
            OverseerValue::BorderStyle(s) => s.to_string(),
            OverseerValue::Formula(s) => s.to_string(),
            OverseerValue::Template(s) => s.clone(),
        }
    }

    pub(super) fn item_to_number(item: &ListItem, reads: &Reads) -> Option<f64> {
        match item {
            ListItem::Value(v) => Self::value_to_number(v).ok(),
            ListItem::Node(n) => {
                if let Some(v) = Self::value_of_node(n, reads) {
                    Self::value_to_number(&v).ok()
                } else {
                    None
                }
            }
        }
    }

    /// Extract a value suitable for generic comparison from a list item.
    /// - For Value items, use as-is.
    /// - For Node items, use the effective "value" parameter if present; otherwise None.
    pub(super) fn item_to_value(item: &ListItem, reads: &Reads) -> Option<OverseerValue> {
        match item {
            ListItem::Value(v) => Some(v.clone()),
            ListItem::Node(n) => Self::value_of_node(n, reads),
        }
    }

    pub(super) fn normalize_number(n: f64) -> OverseerValue {
        if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
            OverseerValue::Integer(n as i64)
        } else {
            OverseerValue::Float(n)
        }
    }
}
