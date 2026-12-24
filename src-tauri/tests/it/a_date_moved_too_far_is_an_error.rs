//! `date_add_days`, `date_add_hours` and `date_add_months` answer with an error when the result is outside the years
//! 0000 to 9999, the ones a date is written with. The library under them panics past its own
//! range, and a panic here is a document nobody can open.

use crate::common::shared;
use overseer::app_api;
use overseer::formula_evaluator::{EvaluationContext, FormulaEvaluator};
use overseer::types::{OverseerNode, OverseerValue};

fn eval(formula: &str) -> Result<OverseerValue, String> {
    let root = vec![OverseerNode::new_with_type("tab".to_string(), Some("t".to_string()))];
    let context = EvaluationContext::new(vec!["t".to_string()], &root);
    FormulaEvaluator::evaluate_formula(formula, &context).map_err(|e| e.to_string())
}

fn out_of_range(formula: &str) {
    match eval(formula) {
        Err(e) => assert!(e.contains("out of range"), "{formula}: {e}"),
        Ok(v) => panic!("{formula} gave {v:?}"),
    }
}

/// Too many for a duration to hold, too many for a date to be moved by, and just past the years
/// a date is written with: each fails in a place of its own.
const DAYS: [&str; 3] = ["99999999999999", "99999999", "3000000"];

fn days_too_far_from(date: &str) {
    let _shared = shared();
    for n in DAYS {
        out_of_range(&format!("date_add_days({date}, {n})"));
        out_of_range(&format!("date_add_days({date}, -{n})"));
        out_of_range(&format!("date_add_months({date}, {n})"));
        out_of_range(&format!("date_add_months({date}, -{n})"));
    }
}

#[test]
fn text_holding_a_date_is_not_moved_out_of_range() {
    days_too_far_from("\"2026-01-01\"");
}

#[test]
fn a_date_is_not_moved_out_of_range() {
    days_too_far_from("date_add_days(\"2026-01-01\", 0)");
}

#[test]
fn a_timestamp_is_not_moved_out_of_range_by_days() {
    days_too_far_from("\"2026-01-01T00:00:00Z\"");
}

#[test]
fn a_timestamp_is_not_moved_out_of_range_by_hours() {
    let _shared = shared();
    for n in ["99999999999999999999", "99999999999999", "9999999999", "72000000"] {
        out_of_range(&format!("date_add_hours(\"2026-01-01T00:00:00Z\", {n})"));
        out_of_range(&format!("date_add_hours(\"2026-01-01T00:00:00Z\", -{n})"));
    }
}

#[test]
fn the_first_and_the_last_day_are_reached_and_the_next_is_not() {
    let _shared = shared();
    let date = |s: &str| Ok(OverseerValue::Date(s.to_string()));
    let moment = |s: &str| Ok(OverseerValue::Timestamp(s.to_string()));
    assert_eq!(eval("date_add_days(\"9999-12-30\", 1)"), date("9999-12-31"));
    assert_eq!(eval("date_add_days(\"0000-01-02\", -1)"), date("0000-01-01"));
    assert_eq!(eval("date_add_days(\"9999-12-30T00:00:00Z\", 1)"), moment("9999-12-31T00:00:00+00:00"));
    assert_eq!(eval("date_add_hours(\"9999-12-31T00:00:00Z\", 23)"), moment("9999-12-31T23:00:00+00:00"));
    out_of_range("date_add_days(\"9999-12-31\", 1)");
    out_of_range("date_add_days(\"0000-01-01\", -1)");
    out_of_range("date_add_days(\"9999-12-31T00:00:00Z\", 1)");
    out_of_range("date_add_hours(\"9999-12-31T00:00:00Z\", 24)");
}

/// One end is out of range east of Greenwich and the other west of it, so between them they are
/// tried wherever this runs but at Greenwich itself.
#[test]
fn a_moment_whose_local_day_is_out_of_range_does_not_panic() {
    let _shared = shared();
    for moment in ["+262142-12-31 23:59", "-262143-01-01 00:00"] {
        let _ = eval(&format!("weekday(\"{moment}\")"));
        let _ = eval(&format!("day(\"{moment}\")"));
    }
}

#[test]
fn a_document_with_a_date_out_of_range_opens() {
    let _shared = shared();
    let text = "div t {\n    date far = $(date_add_days(\"2026-01-01\", 99999999999999))\n    date near = $(date_add_days(\"2026-01-01\", 1))\n}\n";
    let nodes = app_api::load_document(text.to_string()).expect("load");
    let near = nodes[0].children.iter().find(|c| c.name == "near").unwrap();
    assert_eq!(
        near.parameters.get("_computed_value"),
        Some(&OverseerValue::Date("2026-01-02".to_string()))
    );
}

#[test]
fn a_press_that_sets_a_moment_out_of_range_is_refused() {
    let _shared = shared();
    for offset in ["99999999999999", "-99999999999999", "9223372036854775807", "300000000000"] {
        let text = format!(
            "div t {{\n    timestamp d = \"2026-01-01T00:00:00Z\"\n    button b {{\n        on click {{\n            set_now_ts (path=\"../d\", offset={offset})\n        }}\n    }}\n}}\n"
        );
        let mut nodes = app_api::load_document(text).expect("load");
        let refused = app_api::execute_event(&mut nodes, &["t".to_string(), "b".to_string()], "click");
        let why = refused.expect_err(offset).to_string();
        assert!(why.contains("out of range"), "{offset}: {why}");
        let d = nodes[0].children.iter().find(|c| c.name == "d").unwrap();
        assert_eq!(
            d.parameters.get("value"),
            Some(&OverseerValue::String("2026-01-01T00:00:00Z".to_string()))
        );
    }
}
