//! The functions a formula calls by name, each an entry of `FUNCTIONS`.

use crate::types::{OverseerError, OverseerValue};
use chrono::{DateTime, Datelike, Local, TimeDelta};
use super::{EvaluationContext, FormulaEvaluator, FormulaExpression};

/// How many arguments a function or a method takes, and how it is written - what its error says
/// when it is given another number of them.
#[derive(Clone, Copy)]
pub(super) struct Takes {
    /// The call as the documentation writes it, `date_add_days(x, n)`.
    usage: &'static str,
    least: usize,
    /// `None` for any number from `least` on.
    most: Option<usize>,
    /// What the error adds after the count.
    hint: &'static str,
}

impl Takes {
    pub(super) const fn between(usage: &'static str, least: usize, most: usize) -> Self {
        Takes { usage, least, most: Some(most), hint: "" }
    }

    pub(super) const fn exactly(usage: &'static str, count: usize) -> Self {
        Self::between(usage, count, count)
    }

    const fn at_least(usage: &'static str, least: usize) -> Self {
        Takes { usage, least, most: None, hint: "" }
    }

    pub(super) const fn hint(self, hint: &'static str) -> Self {
        Takes { hint, ..self }
    }

    /// An error when this many arguments are too few or too many.
    pub(super) fn check(&self, given: usize) -> Result<(), OverseerError> {
        let too_many = self.most.is_some_and(|most| given > most);
        if given >= self.least && !too_many {
            return Ok(());
        }
        let (how, count) = match self.most {
            Some(0) => ("no".to_string(), 0),
            Some(most) if most == self.least => (format!("exactly {most}"), most),
            Some(most) if too_many => (format!("at most {most}"), most),
            _ => (format!("at least {}", self.least), self.least),
        };
        let arguments = if count == 1 { "argument" } else { "arguments" };
        Err(OverseerError::FormulaError(format!("{} takes {how} {arguments}{}", self.usage, self.hint)))
    }
}

/// A function of the language. Adding one is an entry in `FUNCTIONS`, the `fn` it names, and its
/// row in the specification and in the skill's reference, which a test asks for.
pub(super) struct Function {
    pub(super) name: &'static str,
    takes: Takes,
    /// Whether it reads its arguments alone - not the clock, nor the document around the formula -
    /// so that what it gives for an entry can be kept: see `reads_only_its_entry`.
    pub(super) reads_only_its_arguments: bool,
    work: Work,
}

type Work = fn(&[FormulaExpression], &EvaluationContext) -> Result<OverseerValue, OverseerError>;

/// A function that reads something besides its arguments, or is not known not to.
const fn function(name: &'static str, takes: Takes, work: Work) -> Function {
    Function { name, takes, reads_only_its_arguments: false, work }
}

/// A function of its arguments alone.
const fn pure(name: &'static str, takes: Takes, work: Work) -> Function {
    Function { name, takes, reads_only_its_arguments: true, work }
}

/// Every function a formula can call.
pub(super) static FUNCTIONS: &[Function] = &[
    function("today", Takes::exactly("today()", 0), FormulaEvaluator::today),
    function("now", Takes::exactly("now()", 0), FormulaEvaluator::now),
    function("days_since", Takes::exactly("days_since(x)", 1), FormulaEvaluator::days_since),
    function("minutes_since", Takes::exactly("minutes_since(x)", 1), FormulaEvaluator::minutes_since),
    pure("date_add_days", Takes::exactly("date_add_days(x, n)", 2), FormulaEvaluator::date_add_days),
    pure("date_add_months", Takes::exactly("date_add_months(x, n)", 2), FormulaEvaluator::date_add_months),
    pure("date_add_hours", Takes::exactly("date_add_hours(x, n)", 2), FormulaEvaluator::date_add_hours),
    pure("same_day", Takes::exactly("same_day(a, b)", 2), FormulaEvaluator::same_day),
    pure("weekday", Takes::exactly("weekday(x)", 1), FormulaEvaluator::weekday),
    pure("day_of_month", Takes::exactly("day_of_month(x)", 1), FormulaEvaluator::day_of_month),
    pure("month_of", Takes::exactly("month_of(x)", 1), FormulaEvaluator::month_of),
    pure("day", Takes::exactly("day(x)", 1), FormulaEvaluator::day),
    pure("week", Takes::exactly("week(x)", 1), FormulaEvaluator::week),
    pure("month", Takes::exactly("month(x)", 1), FormulaEvaluator::month),
    pure("year", Takes::exactly("year(x)", 1), FormulaEvaluator::year),
    pure("minutes_of_day", Takes::exactly("minutes_of_day(x)", 1), FormulaEvaluator::minutes_of_day),
    pure("millis_since_epoch", Takes::exactly("millis_since_epoch(x)", 1), FormulaEvaluator::millis_since_epoch),
    function("depth", Takes::exactly("depth()", 0), FormulaEvaluator::depth),
    function("index", Takes::exactly("index()", 0), FormulaEvaluator::index),
    function(
        "column",
        Takes::exactly("column()", 0).hint(" - a grid's own column(n) is called on the grid"),
        FormulaEvaluator::column,
    ),
    function(
        "row",
        Takes::exactly("row()", 0).hint(" - a grid's own row(n) is called on the grid"),
        FormulaEvaluator::row,
    ),
    function("date", Takes::exactly("date()", 0), FormulaEvaluator::date),
    function("fresh_key", Takes::at_least("fresh_key(list, ...)", 1), FormulaEvaluator::fresh_key),
    pure("length", Takes::exactly("length(x)", 1), FormulaEvaluator::length),
    function("quoted", Takes::exactly("quoted(x)", 1), FormulaEvaluator::quoted),
    function("random", Takes::at_least("random(seed, ..., n)", 2), FormulaEvaluator::random),
    function("pow", Takes::exactly("pow(x, y)", 2), FormulaEvaluator::pow),
    function("exp", Takes::exactly("exp(x)", 1), FormulaEvaluator::exp),
    function("ln", Takes::exactly("ln(x)", 1), FormulaEvaluator::ln),
];

impl FormulaEvaluator {
    /// Evaluate a function call
    pub(super) fn evaluate_function_call(
        name: &str,
        args: &[FormulaExpression],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        let function = Self::function_named(name)
            .ok_or_else(|| OverseerError::FormulaError(format!("Unknown function: {}", name)))?;
        function.takes.check(args.len())?;
        (function.work)(args, context)
    }

    pub(super) fn function_named(name: &str) -> Option<&'static Function> {
        FUNCTIONS.iter().find(|function| function.name == name)
    }

    fn today(_args: &[FormulaExpression], _context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let local_dt: DateTime<Local> = DateTime::<Local>::from(Self::now_utc());
        let today = local_dt.format("%Y-%m-%d").to_string();
        Ok(OverseerValue::Date(today))
    }

    fn now(_args: &[FormulaExpression], _context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let now = Self::now_utc().to_rfc3339();
        Ok(OverseerValue::Timestamp(now))
    }

    /// fresh_key(list, ...): a short code that no entry of the given keyed lists holds as
    /// its key - what an add form offers as the id of the next entry.
    ///
    /// Made from the keys already used rather than at random: a formula is resolved again
    /// and again, and a random code would change under the cursor on every pass. Derived
    /// like this it stays put while the lists do, and moves on once an add changes them.
    fn fresh_key(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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
                let key = Self::key_of(entry, key_field).and_then(|key| Self::value_of_node(key, &context.reads));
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

    /// quoted(x): `x` as a string literal, escaped as the writer escapes a value - for a
    /// document that composes a document's text, or any text a host is to read back.
    fn quoted(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let val = Self::evaluate_expression(&args[0], context)?;
        let escaped = crate::file_ops::FileOperations::escape_string(&Self::value_to_string(&val));
        Ok(OverseerValue::String(format!("\"{}\"", escaped)))
    }

    /// Characters, not bytes: a comment in Cyrillic is as long as one in Latin letters.
    fn length(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let val = Self::evaluate_expression(&args[0], context)?;
        let count = match val {
            OverseerValue::Null => 0,
            other => Self::value_to_string(&other).chars().count(),
        };
        Ok(OverseerValue::Integer(count as i64))
    }

    /// days_since(ts): returns whole days between now() and the given timestamp/date/string
    fn days_since(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// minutes_since(ts): the same as days_since, at the resolution a deadline needs.
    ///
    /// `days_since` truncates toward zero, so three hours late and three hours early
    /// both come out 0 and neither can be told from the other. A deadline is exactly
    /// the question that turns on which side of zero you are.
    ///
    /// Negative in the future, which is what makes `minutes_since(due) > 0` read as
    /// "overdue" rather than needing a second function to say the opposite.
    fn minutes_since(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// date_add_hours(x, n): a deadline an interval after something, where the interval
    /// is shorter than a day. `n` may be fractional, so half an hour is 0.5 and there is
    /// no need for a third function to say it in minutes.
    fn date_add_hours(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// date_add_days(x, n): add n days to a Date (YYYY-MM-DD) or Timestamp (RFC3339)
    fn date_add_days(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// date_add_months(x, n): the same day `n` months on, or the last day of a month too short to
    /// have it. A month is not a number of days, so no arithmetic with `date_add_days` says this.
    ///
    /// A timestamp is moved by its local day and keeps its local time: the 1st at 01:00 east of
    /// Greenwich is still the month before in UTC, and would be cut to the wrong month's length.
    fn date_add_months(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let error = |what: &str| OverseerError::FormulaError(format!("date_add_months: {}", what));
        let val = Self::evaluate_expression(&args[0], context)?;
        let n: i64 = match Self::evaluate_expression(&args[1], context)? {
            OverseerValue::Integer(i) => i,
            OverseerValue::Float(f) => f as i64,
            OverseerValue::String(s) => s.parse().map_err(|_| error("n must be integer"))?,
            _ => return Err(error("n must be integer")),
        };
        let out_of_range = || error("the result is out of range");
        let moved_day = |day: chrono::NaiveDate| {
            let by = chrono::Months::new(u32::try_from(n.unsigned_abs()).ok()?);
            let to = if n < 0 { day.checked_sub_months(by) } else { day.checked_add_months(by) };
            to.filter(|to| (0..=9999).contains(&to.year()))
        };
        let text = match &val {
            OverseerValue::Date(text) | OverseerValue::Timestamp(text) | OverseerValue::String(text) => text.trim(),
            _ => return Err(error("unsupported argument type")),
        };
        if let Ok(day) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
            return moved_day(day)
                .map(|to| OverseerValue::Date(crate::addressing::date_name(to)))
                .ok_or_else(out_of_range);
        }
        let unread = || error("unable to parse timestamp/date");
        let moment = Self::to_utc(&val).ok_or_else(unread)?;
        let day = Self::to_local_date(&val).ok_or_else(unread)?;
        let local = moved_day(day)
            .ok_or_else(out_of_range)?
            .and_time(DateTime::<Local>::from(moment).time());
        // A time the clocks skip that day is the one an hour later, as the clocks themselves say.
        let to = local
            .and_local_timezone(Local)
            .earliest()
            .or_else(|| (local + TimeDelta::hours(1)).and_local_timezone(Local).earliest())
            .ok_or_else(out_of_range)?;
        Self::moved(to.with_timezone(&chrono::Utc), Some(TimeDelta::zero()))
            .map(|to| OverseerValue::Timestamp(to.to_rfc3339()))
            .ok_or_else(out_of_range)
    }

    /// same_day(a, b): true if both timestamps/dates fall on the same calendar day (local time for timestamps)
    fn same_day(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// random(seed, ..., n): a whole number from 0 to n-1, fixed by its seed.
    ///
    /// Seeded rather than drawn for the same reason fresh_key is derived: a formula is
    /// resolved again and again, and a number drawn afresh on every pass would change under
    /// the cursor. A guarded timestamp that an action sets is the seed when a new draw is
    /// wanted. The hash is written out here, not taken from the standard library, whose
    /// hasher may change between releases: the same seed has to give the same number on
    /// the server, the desktop app, and after an upgrade.
    fn random(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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

    /// pow(x, y), exp(x), ln(x): the maths a rating or a decay needs. A result that is no
    /// real number is refused here, with what went wrong, rather than passed on as NaN or
    /// an infinity that every comparison and sum after it would quietly get wrong.
    fn finite(name: &str, result: f64) -> Result<OverseerValue, OverseerError> {
        if !result.is_finite() {
            return Err(OverseerError::FormulaError(format!("{name}: the result is too large")));
        }
        Ok(Self::normalize_number(result))
    }

    /// The arguments as numbers, or `refusal` when one of them is none.
    fn numbers<const N: usize>(
        args: &[FormulaExpression],
        context: &EvaluationContext,
        refusal: &str,
    ) -> Result<[f64; N], OverseerError> {
        let mut numbers = [0.0; N];
        for (number, arg) in numbers.iter_mut().zip(args) {
            *number = match Self::evaluate_expression(arg, context)? {
                OverseerValue::Integer(i) => i as f64,
                OverseerValue::Float(f) => f,
                _ => return Err(OverseerError::FormulaError(refusal.to_string())),
            };
        }
        Ok(numbers)
    }

    fn pow(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let [x, y] = Self::numbers(args, context, "pow(x, y) takes two numbers")?;
        if x < 0.0 && y.fract() != 0.0 {
            return Err(OverseerError::FormulaError(
                "pow(x, y): a negative x has no real power y that is not whole".to_string(),
            ));
        }
        if x == 0.0 && y < 0.0 {
            return Err(OverseerError::FormulaError("pow(x, y): 0 has no negative power".to_string()));
        }
        Self::finite("pow", x.powf(y))
    }

    fn exp(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let [x] = Self::numbers(args, context, "exp(x) takes one number")?;
        Self::finite("exp", x.exp())
    }

    fn ln(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let [x] = Self::numbers(args, context, "ln(x) takes one number")?;
        if x <= 0.0 {
            return Err(OverseerError::FormulaError("ln(x): x must be above 0".to_string()));
        }
        Self::finite("ln", x.ln())
    }

    /// The place, as `place_of` reads it from a name, of the nearest cell of a `container` the
    /// formula is in. A cell's name is its place, and it is a step of every path under it.
    fn place_in<T>(container: &str, context: &EvaluationContext, place_of: impl Fn(&str) -> Option<T>) -> Option<T> {
        let path = &context.node_path;
        (1..path.len()).rev().find_map(|i| {
            let place = place_of(&path[i])?;
            Self::resolve_path_to_node(&path[..i], context.document_root, &context.reads)
                .is_some_and(|parent| parent.node_type == container)
                .then_some(place)
        })
    }

    /// The column and row of the grid cell the formula is in, from 0, for the function `name`.
    fn cell_place(name: &str, context: &EvaluationContext) -> Result<(usize, usize), OverseerError> {
        Self::place_in("grid", context, crate::addressing::cell_place).ok_or_else(|| {
            OverseerError::FormulaError(format!("{}() is only for a formula inside a grid's cell", name))
        })
    }

    /// column() and row(): the place of the grid cell the formula is in, from 0, as `at()` takes
    /// it - so a cell made from a template can reach its neighbours.
    fn column(_args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Ok(OverseerValue::Integer(Self::cell_place("column", context)?.0 as i64))
    }

    /// See `column`.
    fn row(_args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Ok(OverseerValue::Integer(Self::cell_place("row", context)?.1 as i64))
    }

    /// index(): the place of the array element the formula is in, from 0, as `at()` takes
    /// it - the array's own `column()`.
    fn index(_args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Self::place_in("array", context, crate::addressing::element_place)
            .map(|place| OverseerValue::Integer(place as i64))
            .ok_or_else(|| {
                OverseerError::FormulaError("index() is only for a formula inside an array's element".to_string())
            })
    }

    /// date(): the day of the calendar cell the formula is in, the date `at()` takes - a
    /// calendar's own `index()`.
    fn date(_args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Self::place_in("calendar", context, crate::addressing::date_of)
            .map(|day| OverseerValue::Date(crate::addressing::date_name(day)))
            .ok_or_else(|| {
                OverseerError::FormulaError("date() is only for a formula inside a calendar's cell".to_string())
            })
    }

    /// The local day the one argument of the function `name` falls on.
    fn local_day(
        name: &str,
        args: &[FormulaExpression],
        context: &EvaluationContext,
    ) -> Result<chrono::NaiveDate, OverseerError> {
        let val = Self::evaluate_expression(&args[0], context)?;
        Self::to_local_date(&val).ok_or_else(|| {
            OverseerError::FormulaError(format!("{}: unable to parse argument as date/timestamp", name))
        })
    }

    /// The period a moment falls in, as text that sorts in time order: what a list's parts
    /// are keyed on, and anything else grouped by day, week, month or year.
    fn day(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let date = Self::local_day("day", args, context)?;
        Ok(OverseerValue::String(date.format("%Y-%m-%d").to_string()))
    }

    /// The ISO week, numbered within the ISO year it belongs to: the last days of December can be
    /// week 1 of the next year, and the first days of January the last week of the one before.
    fn week(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let week = Self::local_day("week", args, context)?.iso_week();
        Ok(OverseerValue::String(format!("{:04}-W{:02}", week.year(), week.week())))
    }

    fn month(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let date = Self::local_day("month", args, context)?;
        Ok(OverseerValue::String(date.format("%Y-%m").to_string()))
    }

    fn year(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let date = Self::local_day("year", args, context)?;
        Ok(OverseerValue::String(format!("{:04}", date.year())))
    }

    /// Which day of the week, of the month, or which month a date falls on.
    ///
    /// Enough to say "every Tuesday" or "the 7th of each month" in a formula, which
    /// durations cannot express: months and years are not a fixed number of days, and
    /// there is no modulo operator to derive a weekday from one.
    ///
    /// Weekdays are 1-7 from Monday, as ISO numbers them and as people say them.
    /// Months are 1-12. Both read the date the way `same_day` does, in local time, so
    /// "is it Tuesday" and "is it still the same day" never disagree about where a
    /// midnight falls.
    fn weekday(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let date = Self::local_day("weekday", args, context)?;
        Ok(OverseerValue::Integer(date.weekday().num_days_from_monday() as i64 + 1))
    }

    fn day_of_month(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Ok(OverseerValue::Integer(Self::local_day("day_of_month", args, context)?.day() as i64))
    }

    fn month_of(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        Ok(OverseerValue::Integer(Self::local_day("month_of", args, context)?.month() as i64))
    }

    /// An instant as a plain number, so instants can be ordered.
    ///
    /// Every other date function here answers "how long ago?", which means it answers
    /// differently every minute. That is right for a countdown and wrong for a sort:
    /// `sort-by` sorts ascending only, so putting the newest thing first means negating
    /// something - and negating `minutes_since` gives every entry of a history a key
    /// that moves with the clock. Sorting a 60-entry history that way put 209 changes
    /// and 99 KB into the delta of every interaction that touched nothing near it,
    /// against 38 and 16 KB without it.
    ///
    /// This depends on the instant alone, so it never changes and never shows up in a
    /// delta.
    ///
    /// Milliseconds, because equal keys fall back to the order the file holds -
    /// which is oldest first, so anything that ties reads backwards. Minutes tied
    /// two items bought in one turn; seconds still tied three bought in the same
    /// second, fifteen milliseconds apart. Nothing a person or a bot records lands
    /// twice in one millisecond, and the key costs no more for being large.
    fn millis_since_epoch(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let val = Self::evaluate_expression(&args[0], context)?;
        let instant = Self::to_utc(&val).ok_or_else(|| {
            OverseerError::FormulaError(
                "millis_since_epoch: unable to parse argument as date/timestamp"
                    .to_string(),
            )
        })?;
        Ok(OverseerValue::Integer(instant.timestamp_millis()))
    }

    /// Minutes since local midnight: the clock on the wall, as a number that compares.
    ///
    /// The one thing the calendar functions could not say. A rule can ask what day it
    /// is and how long ago something happened, but not what time it is now - so "every
    /// morning at 07:30" had nowhere to live, and the nearest workaround,
    /// `minutes_since(today())`, is wrong in a way that looks right: `today()` is a
    /// local date, `to_utc` reads a bare date as midnight UTC, and `now()` is UTC - so
    /// it answers with UTC time of day. Four hours early in Tbilisi, every day, and
    /// fine on the machine of anyone who happens to live at Greenwich.
    ///
    /// Local, like `weekday` and `same_day`, so a rule that fires "on Tuesday at 07:30"
    /// cannot disagree with itself about which of those comes first.
    fn minutes_of_day(args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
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
    fn depth(_args: &[FormulaExpression], context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let path = &context.node_path;
        let mut found = None;
        for i in (1..path.len()).rev() {
            let Some(list) = Self::resolve_path_to_node(&path[..i], context.document_root, &context.reads) else {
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
        let entry = crate::addressing::step_among_by(&list.children, &path[at], context.reads.steps()).ok_or_else(|| {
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

        let depth = Self::depth_by_parent(&context.reads, list, &tree, &key, entry, || {
            Self::depths_by_parent(&list.children, &tree, &key)
        });
        Ok(OverseerValue::Integer(depth.unwrap_or(0)))
    }

    /// The depth of every entry of a tree by a parent field, by place - see `depth` for what a
    /// missing parent and a cycle give.
    ///
    /// Each chain is followed only as far as an entry whose depth is known, so the whole list
    /// takes one step per entry however long its chains are.
    fn depths_by_parent(entries: &[crate::types::OverseerNode], tree: &str, key: &str) -> Vec<i64> {
        let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (place, entry) in entries.iter().enumerate() {
            if let Some(k) = crate::addressing::key_of(entry, key) {
                by_key.entry(k).or_insert(place);
            }
        }
        let parent_of = |place: usize| -> Option<usize> {
            let said = crate::addressing::key_of(&entries[place], tree)?;
            by_key.get(&said).copied().filter(|p| *p != place)
        };
        let mut depths: Vec<Option<i64>> = vec![None; entries.len()];
        // Where each entry stands on the chain being followed. Every entry of a chain has its
        // depth once the chain is done, so one that has a step and no depth is on this chain.
        let mut step_of: Vec<Option<usize>> = vec![None; entries.len()];
        for start in 0..entries.len() {
            let mut chain: Vec<usize> = Vec::new();
            let mut here = Some(start);
            // What the last entry of the chain stands below: nothing, until one is met.
            let mut above = -1;
            while let Some(place) = here {
                if let Some(known) = depths[place] {
                    above = known;
                    break;
                }
                if let Some(cycle_from) = step_of[place] {
                    for on_cycle in chain.drain(cycle_from..) {
                        depths[on_cycle] = Some(0);
                    }
                    above = 0;
                    break;
                }
                step_of[place] = Some(chain.len());
                chain.push(place);
                here = parent_of(place);
            }
            for place in chain.into_iter().rev() {
                above += 1;
                depths[place] = Some(above);
            }
        }
        depths.into_iter().map(|depth| depth.unwrap_or(0)).collect()
    }
}
