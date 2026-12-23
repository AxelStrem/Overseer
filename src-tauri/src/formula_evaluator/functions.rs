//! The functions a formula calls by name.

use crate::types::{OverseerError, OverseerValue};
use chrono::{DateTime, Local, TimeDelta};
use super::{EvaluationContext, FormulaEvaluator, FormulaExpression};

impl FormulaEvaluator {
    /// Evaluate a function call
    pub(super) fn evaluate_function_call(
        name: &str,
        args: &[FormulaExpression],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        match name {
            "today" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "today() function takes no arguments".to_string(),
                    ));
                }
                let local_dt: DateTime<Local> = DateTime::<Local>::from(Self::now_utc());
                let today = local_dt.format("%Y-%m-%d").to_string();
                Ok(OverseerValue::Date(today))
            }
            "now" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "now() takes no arguments".to_string(),
                    ));
                }
                let now = Self::now_utc().to_rfc3339();
                Ok(OverseerValue::Timestamp(now))
            }
            // fresh_key(list, ...): a short code that no entry of the given keyed lists holds as
            // its key - what an add form offers as the id of the next entry.
            //
            // Made from the keys already used rather than at random: a formula is resolved again
            // and again, and a random code would change under the cursor on every pass. Derived
            // like this it stays put while the lists do, and moves on once an add changes them.
            "fresh_key" => {
                if args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "fresh_key(list, ...) takes at least one keyed list".to_string(),
                    ));
                }
                let mut used: Vec<String> = Vec::new();
                for arg in args {
                    let list = Self::eval_expr_to_node(arg, context).ok_or_else(|| {
                        OverseerError::FormulaError(
                            "fresh_key: each argument must be a list".to_string(),
                        )
                    })?;
                    let Some(OverseerValue::String(key_field)) = list.parameters.get("key") else {
                        return Err(OverseerError::FormulaError(
                            "fresh_key: each list must declare a key".to_string(),
                        ));
                    };
                    for entry in list.get_accessible_children() {
                        // Read as a keyed lookup reads it, without reaching the entry: an entry a
                        // window left unworked writes its key itself.
                        let key = Self::key_of(entry, key_field).and_then(Self::value_of_node);
                        if let Some(key) = key {
                            used.push(Self::value_to_string(&key));
                        }
                    }
                    // And those of the parts it has not read, from their summaries.
                    if crate::parts::leaves_parts_unread(list) {
                        match Self::unread_keys(list, key_field, context) {
                            Ok(keys) => used.extend(keys),
                            Err(_) => crate::resolver::note_missed_under(list),
                        }
                    }
                }
                used.sort();
                used.dedup();
                Self::fresh_code(&used).map(OverseerValue::String).ok_or_else(|| {
                    OverseerError::FormulaError("fresh_key: no free code left".to_string())
                })
            }
            // days_since(ts): returns whole days between now() and the given timestamp/date/string
            // quoted(x): `x` as a string literal, escaped as the writer escapes a value - for a
            // document that composes a document's text, or any text a host is to read back.
            "quoted" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "quoted(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let escaped = crate::file_ops::FileOperations::escape_string(&Self::value_to_string(&val));
                Ok(OverseerValue::String(format!("\"{}\"", escaped)))
            }
            // Characters, not bytes: a comment in Cyrillic is as long as one in Latin letters.
            "length" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "length(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let count = match val {
                    OverseerValue::Null => 0,
                    other => Self::value_to_string(&other).chars().count(),
                };
                Ok(OverseerValue::Integer(count as i64))
            }
            "days_since" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "days_since(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                if let Some(ts) = Self::to_utc(&val) {
                    let now = Self::now_utc();
                    let dur = now.signed_duration_since(ts);
                    let days = dur.num_days();
                    Ok(OverseerValue::Integer(days))
                } else {
                    Err(OverseerError::FormulaError(
                        "days_since: unable to parse timestamp/date".to_string(),
                    ))
                }
            }
            // minutes_since(ts): the same as days_since, at the resolution a deadline needs.
            //
            // `days_since` truncates toward zero, so three hours late and three hours early
            // both come out 0 and neither can be told from the other. A deadline is exactly
            // the question that turns on which side of zero you are.
            //
            // Negative in the future, which is what makes `minutes_since(due) > 0` read as
            // "overdue" rather than needing a second function to say the opposite.
            "minutes_since" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "minutes_since(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                match Self::to_utc(&val) {
                    Some(ts) => {
                        let now = Self::now_utc();
                        Ok(OverseerValue::Integer(
                            now.signed_duration_since(ts).num_minutes(),
                        ))
                    }
                    None => Err(OverseerError::FormulaError(
                        "minutes_since: unable to parse timestamp/date".to_string(),
                    )),
                }
            }
            // date_add_hours(x, n): a deadline an interval after something, where the interval
            // is shorter than a day. `n` may be fractional, so half an hour is 0.5 and there is
            // no need for a third function to say it in minutes.
            "date_add_hours" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "date_add_hours(x, n) takes exactly 2 arguments".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let hours = match Self::evaluate_expression(&args[1], context)? {
                    OverseerValue::Integer(i) => i as f64,
                    OverseerValue::Float(f) => f,
                    OverseerValue::String(ref s) => s.parse::<f64>().map_err(|_| {
                        OverseerError::FormulaError("date_add_hours: n must be a number".into())
                    })?,
                    _ => {
                        return Err(OverseerError::FormulaError(
                            "date_add_hours: n must be a number".to_string(),
                        ))
                    }
                };
                match Self::to_utc(&val) {
                    Some(dt) => {
                        // To the second, so that `date_add_hours(now(), 10 / 3600)` is ten
                        // seconds from now - what `set_now_ts`'s offset gave.
                        let seconds = (hours * 3600.0).round() as i64;
                        Self::moved(dt, TimeDelta::try_seconds(seconds))
                            .map(|dt| OverseerValue::Timestamp(dt.to_rfc3339()))
                            .ok_or_else(|| {
                                OverseerError::FormulaError(
                                    "date_add_hours: the result is out of range".to_string(),
                                )
                            })
                    }
                    None => Err(OverseerError::FormulaError(
                        "date_add_hours: unable to parse timestamp/date".to_string(),
                    )),
                }
            }
            // date_add_days(x, n): add n days to a Date (YYYY-MM-DD) or Timestamp (RFC3339)
            "date_add_days" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "date_add_days(x, n) takes exactly 2 arguments".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let days_val = Self::evaluate_expression(&args[1], context)?;
                let n_days: i64 = match days_val {
                    OverseerValue::Integer(i) => i,
                    OverseerValue::Float(f) => f as i64,
                    OverseerValue::String(ref s) => s.parse::<i64>().map_err(|_| {
                        OverseerError::FormulaError("date_add_days: n must be integer".to_string())
                    })?,
                    _ => {
                        return Err(OverseerError::FormulaError(
                            "date_add_days: n must be integer".to_string(),
                        ))
                    }
                };
                let by = TimeDelta::try_days(n_days);
                let out_of_range = || {
                    OverseerError::FormulaError(
                        "date_add_days: the result is out of range".to_string(),
                    )
                };
                let moved_day = |day: chrono::NaiveDate| {
                    Self::moved(day.and_time(chrono::NaiveTime::MIN).and_utc(), by)
                        .map(|dt| OverseerValue::Date(crate::addressing::date_name(dt.date_naive())))
                        .ok_or_else(out_of_range)
                };
                match val {
                    OverseerValue::Date(ref d) => {
                        let nd =
                            chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| {
                                OverseerError::FormulaError(
                                    "date_add_days: invalid date".to_string(),
                                )
                            })?;
                        moved_day(nd)
                    }
                    OverseerValue::Timestamp(ref ts) | OverseerValue::String(ref ts) => {
                        // A bare date stays a date: adding a day to "2026-08-12" should not
                        // hand back an instant with a midnight in it.
                        if let Ok(nd) = chrono::NaiveDate::parse_from_str(ts.trim(), "%Y-%m-%d") {
                            return moved_day(nd);
                        }
                        match Self::to_utc(&val) {
                            Some(dt) => Self::moved(dt, by)
                                .map(|dt| OverseerValue::Timestamp(dt.to_rfc3339()))
                                .ok_or_else(out_of_range),
                            None => Err(OverseerError::FormulaError(
                                "date_add_days: unable to parse timestamp/date".to_string(),
                            )),
                        }
                    }
                    _ => Err(OverseerError::FormulaError(
                        "date_add_days: unsupported argument type".to_string(),
                    )),
                }
            }
            // same_day(a, b): true if both timestamps/dates fall on the same calendar day (local time for timestamps)
            "same_day" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "same_day(a, b) takes exactly 2 arguments".to_string(),
                    ));
                }
                let a = Self::evaluate_expression(&args[0], context)?;
                let b = Self::evaluate_expression(&args[1], context)?;
                if let (Some(da), Some(db)) = (Self::to_local_date(&a), Self::to_local_date(&b)) {
                    Ok(OverseerValue::Boolean(da == db))
                } else {
                    Err(OverseerError::FormulaError(
                        "same_day: unable to parse arguments as date/timestamp".to_string(),
                    ))
                }
            }
            // Which day of the week, of the month, or which month a date falls on.
            //
            // Enough to say "every Tuesday" or "the 7th of each month" in a formula, which
            // durations cannot express: months and years are not a fixed number of days, and
            // there is no modulo operator to derive a weekday from one.
            //
            // Weekdays are 1-7 from Monday, as ISO numbers them and as people say them.
            // Months are 1-12. Both read the date the way `same_day` does, in local time, so
            // "is it Tuesday" and "is it still the same day" never disagree about where a
            // midnight falls.
            // random(seed, ..., n): a whole number from 0 to n-1, fixed by its seed.
            //
            // Seeded rather than drawn for the same reason fresh_key is derived: a formula is
            // resolved again and again, and a number drawn afresh on every pass would change under
            // the cursor. A guarded timestamp that an action sets is the seed when a new draw is
            // wanted. The hash is written out here, not taken from the standard library, whose
            // hasher may change between releases: the same seed has to give the same number on
            // the server, the desktop app, and after an upgrade.
            "random" => {
                if args.len() < 2 {
                    return Err(OverseerError::FormulaError(
                        "random(seed, ..., n) takes a seed and n".to_string(),
                    ));
                }
                let (seed_args, n_arg) = args.split_at(args.len() - 1);
                let n = match Self::evaluate_expression(&n_arg[0], context)? {
                    OverseerValue::Integer(i) => i,
                    OverseerValue::Float(f) if f.is_finite() && f.fract() == 0.0 => f as i64,
                    _ => 0,
                };
                if n <= 0 {
                    return Err(OverseerError::FormulaError(
                        "random(seed, ..., n): n must be a whole number above 0".to_string(),
                    ));
                }
                let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
                let mut feed = |bytes: &[u8]| {
                    for b in bytes {
                        hash ^= *b as u64;
                        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                };
                for arg in seed_args {
                    // Each part goes in with its kind and a separator, so ("ab", "c") and
                    // ("a", "bc") are different seeds, and so are 1 and "1". A whole float is
                    // the integer it equals: `column() + 1` comes out of arithmetic as a float.
                    let (kind, text) = match Self::evaluate_expression(arg, context)? {
                        OverseerValue::Integer(i) => (b'n', i.to_string()),
                        OverseerValue::Float(f) if f.is_finite() && f.fract() == 0.0 => {
                            (b'n', (f as i64).to_string())
                        }
                        OverseerValue::Float(f) => (b'f', f.to_string()),
                        // Text is text whatever its field is typed: a timestamp read through a
                        // path may reach a formula as a string.
                        OverseerValue::String(s)
                        | OverseerValue::Date(s)
                        | OverseerValue::Timestamp(s) => (b's', s),
                        OverseerValue::Boolean(b) => (b'b', b.to_string()),
                        OverseerValue::Null => {
                            return Err(OverseerError::FormulaError(
                                "random: a part of the seed has no value".to_string(),
                            ))
                        }
                        other => (b'o', format!("{:?}", other)),
                    };
                    feed(&[kind]);
                    feed(text.as_bytes());
                    feed(&[0]);
                }
                // FNV leaves its low bits poorly mixed; splitmix64's finaliser spreads them
                // before the remainder takes them.
                let mut z = hash;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z ^= z >> 31;
                Ok(OverseerValue::Integer((z % n as u64) as i64))
            }
            // pow(x, y), exp(x), ln(x): the maths a rating or a decay needs. A result that is no
            // real number is refused here, with what went wrong, rather than passed on as NaN or
            // an infinity that every comparison and sum after it would quietly get wrong.
            "pow" | "exp" | "ln" => {
                let (usage, count) = match name {
                    "pow" => ("pow(x, y) takes two numbers", 2),
                    "exp" => ("exp(x) takes one number", 1),
                    _ => ("ln(x) takes one number", 1),
                };
                if args.len() != count {
                    return Err(OverseerError::FormulaError(usage.to_string()));
                }
                let mut nums = Vec::with_capacity(count);
                for arg in args {
                    match Self::evaluate_expression(arg, context)? {
                        OverseerValue::Integer(i) => nums.push(i as f64),
                        OverseerValue::Float(f) => nums.push(f),
                        _ => return Err(OverseerError::FormulaError(usage.to_string())),
                    }
                }
                let result = match name {
                    "pow" => {
                        let (x, y) = (nums[0], nums[1]);
                        if x < 0.0 && y.fract() != 0.0 {
                            return Err(OverseerError::FormulaError(
                                "pow(x, y): a negative x has no real power y that is not whole"
                                    .to_string(),
                            ));
                        }
                        if x == 0.0 && y < 0.0 {
                            return Err(OverseerError::FormulaError(
                                "pow(x, y): 0 has no negative power".to_string(),
                            ));
                        }
                        x.powf(y)
                    }
                    "exp" => nums[0].exp(),
                    _ => {
                        if nums[0] <= 0.0 {
                            return Err(OverseerError::FormulaError(
                                "ln(x): x must be above 0".to_string(),
                            ));
                        }
                        nums[0].ln()
                    }
                };
                if !result.is_finite() {
                    return Err(OverseerError::FormulaError(format!(
                        "{name}: the result is too large"
                    )));
                }
                Ok(Self::normalize_number(result))
            }
            // column() and row(): the place of the grid cell the formula is in, from 0, as `at()`
            // takes it - so a cell made from a template can reach its neighbours. A cell's name is
            // its place, and it is a step of every path under it; the nearest cell wins.
            "column" | "row" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(format!(
                        "{}() takes no arguments - a grid's own {}(n) is called on the grid",
                        name, name
                    )));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some((column, row)) = crate::addressing::cell_place(&path[i]) else {
                        continue;
                    };
                    let in_a_grid = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "grid");
                    if in_a_grid {
                        let place = if name == "column" { column } else { row };
                        return Ok(OverseerValue::Integer(place as i64));
                    }
                }
                Err(OverseerError::FormulaError(format!(
                    "{}() is only for a formula inside a grid's cell",
                    name
                )))
            }
            // index(): the place of the array element the formula is in, from 0, as `at()` takes
            // it - the array's own `column()`.
            "index" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "index() takes no arguments".to_string(),
                    ));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some(place) = crate::addressing::element_place(&path[i]) else {
                        continue;
                    };
                    let in_an_array = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "array");
                    if in_an_array {
                        return Ok(OverseerValue::Integer(place as i64));
                    }
                }
                Err(OverseerError::FormulaError(
                    "index() is only for a formula inside an array's element".to_string(),
                ))
            }
            // date(): the day of the calendar cell the formula is in, the date `at()` takes - a
            // calendar's own `index()`.
            "date" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "date() takes no arguments".to_string(),
                    ));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some(day) = crate::addressing::date_of(&path[i]) else {
                        continue;
                    };
                    let in_a_calendar = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "calendar");
                    if in_a_calendar {
                        return Ok(OverseerValue::Date(crate::addressing::date_name(day)));
                    }
                }
                Err(OverseerError::FormulaError(
                    "date() is only for a formula inside a calendar's cell".to_string(),
                ))
            }
            // depth(): how deep in its tree the entry the formula is in stands, 0 at the top -
            // for a list drawn with `tree=`, in either of its shapes.
            "depth" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "depth() takes no arguments".to_string(),
                    ));
                }
                Self::depth_in_tree(context)
            }
            // The period a moment falls in, as text that sorts in time order: what a list's parts
            // are keyed on, and anything else grouped by day, week, month or year.
            "day" | "week" | "month" | "year" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(format!(
                        "{}(x) takes exactly 1 argument",
                        name
                    )));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let date = Self::to_local_date(&val).ok_or_else(|| {
                    OverseerError::FormulaError(format!(
                        "{}: unable to parse argument as date/timestamp",
                        name
                    ))
                })?;
                use chrono::Datelike;
                let text = match name {
                    "day" => date.format("%Y-%m-%d").to_string(),
                    // The ISO week, numbered within the ISO year it belongs to: the last days of
                    // December can be week 1 of the next year, and the first days of January the
                    // last week of the one before.
                    "week" => {
                        let week = date.iso_week();
                        format!("{:04}-W{:02}", week.year(), week.week())
                    }
                    "month" => date.format("%Y-%m").to_string(),
                    _ => format!("{:04}", date.year()),
                };
                Ok(OverseerValue::String(text))
            }
            "weekday" | "day_of_month" | "month_of" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(format!(
                        "{}(x) takes exactly 1 argument",
                        name
                    )));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let date = Self::to_local_date(&val).ok_or_else(|| {
                    OverseerError::FormulaError(format!(
                        "{}: unable to parse argument as date/timestamp",
                        name
                    ))
                })?;
                use chrono::Datelike;
                let n = match name {
                    "weekday" => date.weekday().num_days_from_monday() as i64 + 1,
                    "day_of_month" => date.day() as i64,
                    _ => date.month() as i64,
                };
                Ok(OverseerValue::Integer(n))
            }
            // An instant as a plain number, so instants can be ordered.
            //
            // Every other date function here answers "how long ago?", which means it answers
            // differently every minute. That is right for a countdown and wrong for a sort:
            // `sort-by` sorts ascending only, so putting the newest thing first means negating
            // something - and negating `minutes_since` gives every entry of a history a key
            // that moves with the clock. Sorting a 60-entry history that way put 209 changes
            // and 99 KB into the delta of every interaction that touched nothing near it,
            // against 38 and 16 KB without it.
            //
            // This depends on the instant alone, so it never changes and never shows up in a
            // delta.
            //
            // Milliseconds, because equal keys fall back to the order the file holds -
            // which is oldest first, so anything that ties reads backwards. Minutes tied
            // two items bought in one turn; seconds still tied three bought in the same
            // second, fifteen milliseconds apart. Nothing a person or a bot records lands
            // twice in one millisecond, and the key costs no more for being large.
            "millis_since_epoch" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "millis_since_epoch(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let instant = Self::to_utc(&val).ok_or_else(|| {
                    OverseerError::FormulaError(
                        "millis_since_epoch: unable to parse argument as date/timestamp"
                            .to_string(),
                    )
                })?;
                Ok(OverseerValue::Integer(instant.timestamp_millis()))
            }
            // Minutes since local midnight: the clock on the wall, as a number that compares.
            //
            // The one thing the calendar functions could not say. A rule can ask what day it
            // is and how long ago something happened, but not what time it is now - so "every
            // morning at 07:30" had nowhere to live, and the nearest workaround,
            // `minutes_since(today())`, is wrong in a way that looks right: `today()` is a
            // local date, `to_utc` reads a bare date as midnight UTC, and `now()` is UTC - so
            // it answers with UTC time of day. Four hours early in Tbilisi, every day, and
            // fine on the machine of anyone who happens to live at Greenwich.
            //
            // Local, like `weekday` and `same_day`, so a rule that fires "on Tuesday at 07:30"
            // cannot disagree with itself about which of those comes first.
            "minutes_of_day" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "minutes_of_day(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let instant = Self::to_utc(&val).ok_or_else(|| {
                    OverseerError::FormulaError(
                        "minutes_of_day: unable to parse argument as date/timestamp".to_string(),
                    )
                })?;
                use chrono::Timelike;
                let local = instant.with_timezone(&chrono::Local);
                Ok(OverseerValue::Integer(
                    local.hour() as i64 * 60 + local.minute() as i64,
                ))
            }
            _ => Err(OverseerError::FormulaError(format!(
                "Unknown function: {}",
                name
            ))),
        }
    }

    /// Four letters and digits that none of `used` (sorted) is, picked by a hash of them.
    ///
    /// FNV-1a written out rather than the standard hasher, whose output Rust does not promise to
    /// keep between versions - an upgrade would otherwise change every suggestion on the page.
    /// The alphabet leaves out 0, o, 1 and l, which read as one another.
    fn fresh_code(used: &[String]) -> Option<String> {
        const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
        fn fnv(hash: u64, bytes: &[u8]) -> u64 {
            bytes.iter().fold(hash, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
        }
        let mut seed = 0xcbf29ce484222325u64;
        for key in used {
            seed = fnv(seed, key.as_bytes());
            seed = fnv(seed, b"\n");
        }
        for attempt in 0u32..10_000 {
            let mut h = fnv(seed, &attempt.to_le_bytes());
            h ^= h >> 32;
            let mut code = String::with_capacity(4);
            for _ in 0..4 {
                code.push(ALPHABET[(h % ALPHABET.len() as u64) as usize] as char);
                h /= ALPHABET.len() as u64;
            }
            if used.binary_search(&code).is_err() {
                return Some(code);
            }
        }
        None
    }
    /// What `depth()` gives: how deep the entry the formula is in stands in the tree of the
    /// nearest list above it drawn with `tree=`.
    ///
    /// A tree whose entries hold their children in a list named by `tree=` has the depth in the
    /// path itself - each further `<tree>/<entry>` pair is one level down. A tree by a field
    /// naming the parent's key counts the steps up that chain within the list. A chain that
    /// meets a parent not in the list ends there; one that meets a cycle ends at it, so every entry
    /// of a cycle is 0 - the page draws only the first of one at the top, by an order a reader's
    /// sort can change, which a formula cannot know.
    fn depth_in_tree(context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let path = &context.node_path;
        let mut found = None;
        for i in (1..path.len()).rev() {
            let Some(list) = Self::resolve_path_to_node(&path[..i], context.document_root) else {
                continue;
            };
            if list.node_type != "list" {
                continue;
            }
            if let Ok(Some(tree)) = crate::entry_picker::field_of(list.parameters.get("tree")) {
                found = Some((i, list, tree));
                break;
            }
        }
        let Some((at, list, tree)) = found else {
            return Err(OverseerError::FormulaError(
                "depth() is only for a formula inside an entry of a list drawn as a tree"
                    .to_string(),
            ));
        };
        let entry = crate::addressing::step_among(&list.children, &path[at]).ok_or_else(|| {
            OverseerError::FormulaError("depth(): the entry is not in its list".to_string())
        })?;

        let holds_its_children = crate::addressing::effective_children(entry)
            .into_iter()
            .any(|(_, child)| child.name == tree && child.node_type == "list");
        if holds_its_children {
            let mut depth = 0;
            let mut step = at + 1;
            while step + 1 < path.len() && path[step] == tree {
                depth += 1;
                step += 2;
            }
            return Ok(OverseerValue::Integer(depth));
        }

        // The chain runs through the other entries' keys and parents, so a change to any of
        // them can move this one: both are read for every entry, and which entries there are.
        let key = match list.parameters.get("key") {
            Some(OverseerValue::String(k)) if !k.is_empty() => k.clone(),
            _ => {
                return Err(OverseerError::FormulaError(
                    "depth(): a tree by a parent field needs its list's key=".to_string(),
                ))
            }
        };
        let list_path = &path[..at];
        crate::dependencies::note_read_of_entries(list_path);
        crate::dependencies::note_read_of_every_entry(list_path, std::slice::from_ref(&tree));
        crate::dependencies::note_read_of_every_entry(list_path, std::slice::from_ref(&key));

        let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (place, child) in list.children.iter().enumerate() {
            if let Some(k) = crate::addressing::key_of(child, &key) {
                by_key.entry(k).or_insert(place);
            }
        }
        let parent_of = |place: usize| -> Option<usize> {
            let said = crate::addressing::key_of(&list.children[place], &tree)?;
            by_key.get(&said).copied().filter(|p| *p != place)
        };
        let Some(start) = list.children.iter().position(|c| std::ptr::eq(c, entry)) else {
            return Ok(OverseerValue::Integer(0));
        };
        let mut seen = vec![start];
        let mut here = start;
        while let Some(up) = parent_of(here) {
            if let Some(cycle_from) = seen.iter().position(|s| *s == up) {
                return Ok(OverseerValue::Integer(cycle_from as i64));
            }
            seen.push(up);
            here = up;
        }
        Ok(OverseerValue::Integer(seen.len() as i64 - 1))
    }
}
