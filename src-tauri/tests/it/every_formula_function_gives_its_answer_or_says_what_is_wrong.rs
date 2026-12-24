//! Every formula function: what it gives, and the whole text of what it says when it is given the
//! wrong number of arguments, one it cannot read, or nothing.
//!
//! The rows hold what happens today, so that the evaluator can be taken apart and put together
//! again without an answer or a message changing. A row under "only what happens today" is no
//! promise of the language.
//!
//! A result past the years a date is written with is in `a_date_moved_too_far_is_an_error`.

use crate::common::{every_row_holds, shared};
use overseer::app_api;
use overseer::formula_evaluator::{BoundValue, EvaluationContext, FormulaEvaluator};
use overseer::types::{OverseerError, OverseerNode, OverseerValue};

/// `Nobody.first()` is how a row says "nothing": the language has no word for it.
const DOC: &str = r#"tab t (label="T") {
    div (hidden=true) {
        div Book {
            string title = ""
        }
        div Cell {
            int n = 0
        }
        div Part {
            string name = ""
            list Parts (entry=<Part>, key="name") { }
        }
        div Task {
            string handle = ""
            string parent = ""
        }
    }

    string said = "say \"hi\""

    list Books (entry=<Book>, key="title") {
        - {
            - title = "Dune"
        }
    }
    list Nobody (entry=<Book>, key="title") { }
    list Scores (entry=int) {
        - 10
    }

    list Parts (entry=<Part>, key="name", tree="Parts") {
        - {
            - name = "Car"
            list Parts {
                - {
                    - name = "Engine"
                }
            }
        }
    }
    list Tasks (entry=<Task>, key="handle", tree="parent") {
        - {
            - handle = "site"
        }
        - {
            - handle = "page"
            - parent = "site"
        }
    }
    list Loose (entry=<Task>, tree="parent") {
        - {
            - handle = "site"
        }
    }

    grid Board (entry=<Cell>, columns=3, rows=2) { }
    array Week (entry=<Cell>, length=3) { }
    calendar Days (entry=<Cell>, from="2026-08-10", to="2026-08-16") { }
}
"#;

/// The clock at a moment, on this thread, until it is dropped - by a failing test too.
struct Clock;

impl Clock {
    fn at(moment: &str) -> Clock {
        let moment = chrono::DateTime::parse_from_rfc3339(moment).expect("a moment");
        FormulaEvaluator::set_time_override(Some(moment.with_timezone(&chrono::Utc)));
        Clock
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        FormulaEvaluator::set_time_override(None);
    }
}

const NOW: &str = "2026-08-12T12:00:00Z";

fn eval_at(nodes: &[OverseerNode], path: &str, formula: &str) -> Result<OverseerValue, OverseerError> {
    let path = path.split('/').map(str::to_string).collect();
    FormulaEvaluator::evaluate_formula(formula, &EvaluationContext::new(path, nodes))
}

/// The rows, worked out by a formula at `path` in the document, at `NOW`.
fn at(path: &str, rows: &[(&str, &str)]) {
    let _shared = shared();
    let _clock = Clock::at(NOW);
    let nodes = app_api::load_document(DOC.to_string()).expect("load");
    every_row_holds(rows, |formula| eval_at(&nodes, path, formula));
}

/// A moment as the local clock shows it, for what reads one in local time: the tests hold in
/// whatever zone they run.
fn local(moment: &str, format: &str) -> String {
    let moment = chrono::DateTime::parse_from_rfc3339(moment).expect("a moment");
    moment.with_timezone(&chrono::Local).format(format).to_string()
}

#[test]
fn the_clock_is_read_as_a_day_and_as_a_moment() {
    let today = format!("Date({:?})", local(NOW, "%Y-%m-%d"));
    at("t", &[
        ("today()", &today),
        ("today(1)", "Formula error: today() takes no arguments"),
        ("now()", r#"Timestamp("2026-08-12T12:00:00+00:00")"#),
        ("now(1)", "Formula error: now() takes no arguments"),
    ]);
}

#[test]
fn time_passed_is_counted_from_a_date_or_a_moment() {
    at("t", &[
        (r#"days_since("2026-08-10")"#, "Integer(2)"),
        (r#"days_since("2026-08-15")"#, "Integer(-2)"),
        (r#"days_since("2026-08-12T15:00:00Z")"#, "Integer(0)"),
        ("days_since()", "Formula error: days_since(x) takes exactly 1 argument"),
        (r#"days_since("soon")"#, "Formula error: days_since: unable to parse timestamp/date"),
        ("days_since(5)", "Formula error: days_since: unable to parse timestamp/date"),
        ("days_since(Nobody.first())", "Formula error: days_since: unable to parse timestamp/date"),
        (r#"minutes_since("2026-08-12T11:00:00Z")"#, "Integer(60)"),
        (r#"minutes_since("2026-08-12 13:00")"#, "Integer(-60)"),
        ("minutes_since(now(), 1)", "Formula error: minutes_since(x) takes exactly 1 argument"),
        (r#"minutes_since("soon")"#, "Formula error: minutes_since: unable to parse timestamp/date"),
        ("minutes_since(Nobody.first())", "Formula error: minutes_since: unable to parse timestamp/date"),
    ]);
}

#[test]
fn a_date_is_moved_by_days_and_a_moment_by_days_or_hours() {
    at("t", &[
        (r#"date_add_days("2026-08-31", 1)"#, r#"Date("2026-09-01")"#),
        (r#"date_add_days(date_add_days("2026-08-31", 1), -1)"#, r#"Date("2026-08-31")"#),
        (r#"date_add_days("2026-08-12T10:00:00Z", 1)"#, r#"Timestamp("2026-08-13T10:00:00+00:00")"#),
        (r#"date_add_days("2026-08-12", "2")"#, r#"Date("2026-08-14")"#),
        (r#"date_add_days("2026-08-12")"#, "Formula error: date_add_days(x, n) takes exactly 2 arguments"),
        (r#"date_add_days("2026-08-12", "1.5")"#, "Formula error: date_add_days: n must be integer"),
        (r#"date_add_days("2026-08-12", true)"#, "Formula error: date_add_days: n must be integer"),
        (r#"date_add_days("2026-08-12", Nobody.first())"#, "Formula error: date_add_days: n must be integer"),
        (r#"date_add_days("soon", 1)"#, "Formula error: date_add_days: unable to parse timestamp/date"),
        ("date_add_days(5, 1)", "Formula error: date_add_days: unsupported argument type"),
        ("date_add_days(Nobody.first(), 1)", "Formula error: date_add_days: unsupported argument type"),
        // Only what happens today: a part of a day is cut off as a number, and refused as text.
        (r#"date_add_days("2026-08-12", 1.9)"#, r#"Date("2026-08-13")"#),
        (r#"date_add_months("2026-01-31", 1)"#, r#"Date("2026-02-28")"#),
        (r#"date_add_months("2028-01-31", 1)"#, r#"Date("2028-02-29")"#),
        (r#"date_add_months("2026-11-30", 3)"#, r#"Date("2027-02-28")"#),
        (r#"date_add_months("2026-03-31", -1)"#, r#"Date("2026-02-28")"#),
        (r#"date_add_months("2026-08-12", "2")"#, r#"Date("2026-10-12")"#),
        (r#"day_of_month(date_add_months("2026-01-15T10:00:00Z", 1))"#, "Integer(15)"),
        (r#"minutes_of_day(date_add_months("2026-01-15T10:00:00Z", 6)) == minutes_of_day("2026-01-15T10:00:00Z")"#, "Boolean(true)"),
        (r#"date_add_months("2026-08-12")"#, "Formula error: date_add_months(x, n) takes exactly 2 arguments"),
        (r#"date_add_months("2026-08-12", "soon")"#, "Formula error: date_add_months: n must be integer"),
        (r#"date_add_months("2026-08-12", true)"#, "Formula error: date_add_months: n must be integer"),
        (r#"date_add_months("soon", 1)"#, "Formula error: date_add_months: unable to parse timestamp/date"),
        ("date_add_months(5, 1)", "Formula error: date_add_months: unsupported argument type"),
        (r#"date_add_hours("2026-08-12T10:00:00Z", 0.5)"#, r#"Timestamp("2026-08-12T10:30:00+00:00")"#),
        (r#"date_add_hours("2026-08-12", "1.5")"#, r#"Timestamp("2026-08-12T01:30:00+00:00")"#),
        ("date_add_hours(now())", "Formula error: date_add_hours(x, n) takes exactly 2 arguments"),
        (r#"date_add_hours(now(), "soon")"#, "Formula error: date_add_hours: n must be a number"),
        ("date_add_hours(now(), true)", "Formula error: date_add_hours: n must be a number"),
        ("date_add_hours(now(), Nobody.first())", "Formula error: date_add_hours: n must be a number"),
        (r#"date_add_hours("soon", 1)"#, "Formula error: date_add_hours: unable to parse timestamp/date"),
        ("date_add_hours(Nobody.first(), 1)", "Formula error: date_add_hours: unable to parse timestamp/date"),
    ]);
}

/// A field's text that is no date reaches a formula as text; a date value holding one is only made
/// by the engine itself.
#[test]
fn a_date_value_that_holds_no_date_is_not_moved() {
    let root = vec![OverseerNode::new_with_type("tab".to_string(), Some("t".to_string()))];
    let context = EvaluationContext::new(vec!["t".to_string()], &root)
        .with_var("d", BoundValue::Value(OverseerValue::Date("soon".to_string())));
    let _shared = shared();
    every_row_holds(&[("date_add_days(d, 1)", "Formula error: date_add_days: invalid date")], |formula| {
        FormulaEvaluator::evaluate_formula(formula, &context)
    });
}

#[test]
fn two_moments_are_or_are_not_the_same_day() {
    at("t", &[
        (r#"same_day("2026-08-12", "2026-08-12")"#, "Boolean(true)"),
        (r#"same_day("2026-08-12", "2026-08-13")"#, "Boolean(false)"),
        ("same_day(now(), today())", "Boolean(true)"),
        ("same_day(now())", "Formula error: same_day(a, b) takes exactly 2 arguments"),
        (r#"same_day("2026-08-12", "soon")"#, "Formula error: same_day: unable to parse arguments as date/timestamp"),
        ("same_day(Nobody.first(), now())", "Formula error: same_day: unable to parse arguments as date/timestamp"),
    ]);
}

#[test]
fn a_date_says_its_day_week_month_and_year() {
    let day = format!("String({:?})", local("2026-08-12T23:30:00Z", "%Y-%m-%d"));
    at("t", &[
        (r#"day("2026-08-12")"#, r#"String("2026-08-12")"#),
        (r#"day("2026-08-12T23:30:00Z")"#, &day),
        ("day()", "Formula error: day(x) takes exactly 1 argument"),
        (r#"day("soon")"#, "Formula error: day: unable to parse argument as date/timestamp"),
        ("day(Nobody.first())", "Formula error: day: unable to parse argument as date/timestamp"),
        (r#"week("2026-08-12")"#, r#"String("2026-W33")"#),
        // The week belongs to the ISO year, which is not always the date's.
        (r#"week("2024-12-30")"#, r#"String("2025-W01")"#),
        (r#"week("2027-01-01")"#, r#"String("2026-W53")"#),
        ("week()", "Formula error: week(x) takes exactly 1 argument"),
        (r#"week("soon")"#, "Formula error: week: unable to parse argument as date/timestamp"),
        ("week(Nobody.first())", "Formula error: week: unable to parse argument as date/timestamp"),
        (r#"month("2026-08-12")"#, r#"String("2026-08")"#),
        ("month()", "Formula error: month(x) takes exactly 1 argument"),
        (r#"month("soon")"#, "Formula error: month: unable to parse argument as date/timestamp"),
        ("month(Nobody.first())", "Formula error: month: unable to parse argument as date/timestamp"),
        (r#"year("2026-08-12")"#, r#"String("2026")"#),
        ("year()", "Formula error: year(x) takes exactly 1 argument"),
        (r#"year("soon")"#, "Formula error: year: unable to parse argument as date/timestamp"),
        ("year(Nobody.first())", "Formula error: year: unable to parse argument as date/timestamp"),
    ]);
}

#[test]
fn a_date_says_its_weekday_its_day_of_the_month_and_its_month_as_numbers() {
    at("t", &[
        (r#"weekday("2026-08-10")"#, "Integer(1)"),
        (r#"weekday("2026-08-16")"#, "Integer(7)"),
        ("weekday()", "Formula error: weekday(x) takes exactly 1 argument"),
        (r#"weekday("soon")"#, "Formula error: weekday: unable to parse argument as date/timestamp"),
        ("weekday(Nobody.first())", "Formula error: weekday: unable to parse argument as date/timestamp"),
        (r#"day_of_month("2026-08-12")"#, "Integer(12)"),
        ("day_of_month()", "Formula error: day_of_month(x) takes exactly 1 argument"),
        (r#"day_of_month("soon")"#, "Formula error: day_of_month: unable to parse argument as date/timestamp"),
        ("day_of_month(Nobody.first())", "Formula error: day_of_month: unable to parse argument as date/timestamp"),
        (r#"month_of("2026-08-12")"#, "Integer(8)"),
        ("month_of()", "Formula error: month_of(x) takes exactly 1 argument"),
        (r#"month_of("soon")"#, "Formula error: month_of: unable to parse argument as date/timestamp"),
        ("month_of(Nobody.first())", "Formula error: month_of: unable to parse argument as date/timestamp"),
    ]);
}

#[test]
fn a_moment_is_a_number_since_the_epoch_and_since_midnight() {
    let clock = local(NOW, "%H:%M");
    let (hours, minutes) = clock.split_once(':').expect("a time");
    let since_midnight = hours.parse::<i64>().unwrap() * 60 + minutes.parse::<i64>().unwrap();
    let since_midnight = format!("Integer({since_midnight})");
    at("t", &[
        (r#"millis_since_epoch("1970-01-02")"#, "Integer(86400000)"),
        (r#"millis_since_epoch("1970-01-01T00:00:00.015Z")"#, "Integer(15)"),
        ("millis_since_epoch()", "Formula error: millis_since_epoch(x) takes exactly 1 argument"),
        (r#"millis_since_epoch("soon")"#, "Formula error: millis_since_epoch: unable to parse argument as date/timestamp"),
        ("millis_since_epoch(Nobody.first())", "Formula error: millis_since_epoch: unable to parse argument as date/timestamp"),
        ("minutes_of_day(now())", &since_midnight),
        ("minutes_of_day()", "Formula error: minutes_of_day(x) takes exactly 1 argument"),
        (r#"minutes_of_day("soon")"#, "Formula error: minutes_of_day: unable to parse argument as date/timestamp"),
        ("minutes_of_day(Nobody.first())", "Formula error: minutes_of_day: unable to parse argument as date/timestamp"),
    ]);
}

#[test]
fn a_text_is_quoted_and_measured() {
    at("t", &[
        (r#"quoted("Dune")"#, r#"String("\"Dune\"")"#),
        ("quoted(said)", r#"String("\"say \\\"hi\\\"\"")"#),
        ("quoted(5)", r#"String("\"5\"")"#),
        ("quoted(Nobody.first())", r#"String("\"\"")"#),
        ("quoted()", "Formula error: quoted(x) takes exactly 1 argument"),
        (r#"length("Dune")"#, "Integer(4)"),
        // Characters, not bytes.
        (r#"length("Дюна")"#, "Integer(4)"),
        ("length(120)", "Integer(3)"),
        (r#"length("")"#, "Integer(0)"),
        ("length(Nobody.first())", "Integer(0)"),
        (r#"length("a", "b")"#, "Formula error: length(x) takes exactly 1 argument"),
    ]);
}

/// The numbers and the code themselves are held: the same seed gives the same one on every
/// machine and after every release.
#[test]
fn a_seed_and_the_keys_in_use_fix_what_is_picked() {
    at("t", &[
        ("random(1, 1000)", "Integer(626)"),
        ("random(1.0, 1000)", "Integer(626)"),
        (r#"random("1", 1000)"#, "Integer(48)"),
        (r#"random("ab", "c", 1000)"#, "Integer(554)"),
        (r#"random("a", "bc", 1000)"#, "Integer(845)"),
        ("random(true, 1000)", "Integer(951)"),
        ("random(1.5, 1000)", "Integer(762)"),
        ("random(1, 1)", "Integer(0)"),
        ("random(10)", "Formula error: random(seed, ..., n) takes at least 2 arguments"),
        ("random(1, 0)", "Formula error: random(seed, ..., n): n must be a whole number above 0"),
        ("random(1, 2.5)", "Formula error: random(seed, ..., n): n must be a whole number above 0"),
        (r#"random(1, "10")"#, "Formula error: random(seed, ..., n): n must be a whole number above 0"),
        ("random(1, Nobody.first())", "Formula error: random(seed, ..., n): n must be a whole number above 0"),
        ("random(Nobody.first(), 10)", "Formula error: random: a part of the seed has no value"),
        ("fresh_key(Books)", r#"String("acxe")"#),
        ("fresh_key(Books, Nobody)", r#"String("acxe")"#),
        ("fresh_key(Nobody)", r#"String("kn3y")"#),
        ("fresh_key()", "Formula error: fresh_key(list, ...) takes at least 1 argument"),
        ("fresh_key(5)", "Formula error: fresh_key: each argument must be a list"),
        ("fresh_key(Nowhere)", "Formula error: fresh_key: each argument must be a list"),
        ("fresh_key(Books, Scores)", "Formula error: fresh_key: each list must declare a key"),
    ]);
}

#[test]
fn powers_exponents_and_logarithms_say_what_they_take() {
    at("t", &[
        ("pow(2, 3)", "Integer(8)"),
        ("pow(2, -1)", "Float(0.5)"),
        ("pow(2)", "Formula error: pow(x, y) takes exactly 2 arguments"),
        (r#"pow("2", 3)"#, "Formula error: pow(x, y) takes two numbers"),
        ("pow(2, Nobody.first())", "Formula error: pow(x, y) takes two numbers"),
        ("pow(-8, 0.5)", "Formula error: pow(x, y): a negative x has no real power y that is not whole"),
        ("pow(0, -1)", "Formula error: pow(x, y): 0 has no negative power"),
        ("pow(10, 400)", "Formula error: pow: the result is too large"),
        ("exp(0)", "Integer(1)"),
        ("exp()", "Formula error: exp(x) takes exactly 1 argument"),
        (r#"exp("1")"#, "Formula error: exp(x) takes one number"),
        ("exp(Nobody.first())", "Formula error: exp(x) takes one number"),
        ("exp(1000)", "Formula error: exp: the result is too large"),
        ("ln(1)", "Integer(0)"),
        ("ln(1, 2)", "Formula error: ln(x) takes exactly 1 argument"),
        (r#"ln("1")"#, "Formula error: ln(x) takes one number"),
        ("ln(Nobody.first())", "Formula error: ln(x) takes one number"),
        ("ln(0)", "Formula error: ln(x): x must be above 0"),
    ]);
}

#[test]
fn a_formula_outside_a_cell_or_a_tree_has_no_place() {
    at("t", &[
        ("column()", "Formula error: column() is only for a formula inside a grid's cell"),
        ("row()", "Formula error: row() is only for a formula inside a grid's cell"),
        ("index()", "Formula error: index() is only for a formula inside an array's element"),
        ("date()", "Formula error: date() is only for a formula inside a calendar's cell"),
        ("depth()", "Formula error: depth() is only for a formula inside an entry of a list drawn as a tree"),
        ("column(1)", "Formula error: column() takes no arguments - a grid's own column(n) is called on the grid"),
        ("row(1)", "Formula error: row() takes no arguments - a grid's own row(n) is called on the grid"),
        ("index(1)", "Formula error: index() takes no arguments"),
        ("date(1)", "Formula error: date() takes no arguments"),
        ("depth(1)", "Formula error: depth() takes no arguments"),
    ]);
}

#[test]
fn a_formula_inside_a_cell_knows_its_place() {
    at("t/Board/C2/n", &[
        ("column()", "Integer(2)"),
        ("row()", "Integer(1)"),
        ("index()", "Formula error: index() is only for a formula inside an array's element"),
    ]);
    at("t/Week/C/n", &[
        ("index()", "Integer(2)"),
        ("column()", "Formula error: column() is only for a formula inside a grid's cell"),
    ]);
    at("t/Days/2026-08-11/n", &[("date()", r#"Date("2026-08-11")"#)]);
}

#[test]
fn a_formula_inside_a_tree_knows_its_depth() {
    at("t/Parts/Part__1/name", &[("depth()", "Integer(0)")]);
    at("t/Parts/Part__1/Parts/Part__1/name", &[("depth()", "Integer(1)")]);
    at("t/Tasks/Task__2/handle", &[("depth()", "Integer(1)")]);
    at("t/Loose/Task__1/handle", &[
        ("depth()", "Formula error: depth(): a tree by a parent field needs its list's key="),
    ]);
    at("t/Tasks/Task__9/handle", &[("depth()", "Formula error: depth(): the entry is not in its list")]);
}

#[test]
fn a_function_nobody_wrote_is_named_in_the_error() {
    at("t", &[
        ("tomorrow()", "Formula error: Unknown function: tomorrow"),
        (r#"files("a").count()"#, "Formula error: Unknown function: files"),
    ]);
}
