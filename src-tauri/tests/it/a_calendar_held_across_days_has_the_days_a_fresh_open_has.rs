//! A document held worked out and opened again later is brought up to the minute, and a calendar
//! whose range reads the clock holds then what it would have opened from nothing: the days now in
//! view, the days written, and none of the days that left the range.

use crate::common::serial;
use chrono::{Local, TimeZone, Utc};
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::resolver;
use overseer::types::OverseerNode;
use std::collections::BTreeMap;

const DOC: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Day {
            int commits = 0
        }
    }

    calendar Days (entry=<Day>, from=$(date_add_days(today(), -2)), to=$(today())) {
        - 2026-06-01 {
            - commits = 4
        }
        - 2026-06-14 {
            - commits = 2
        }
    }
}
"#;

fn days(nodes: &[OverseerNode]) -> Vec<String> {
    fn find(nodes: &[OverseerNode]) -> Option<&OverseerNode> {
        nodes.iter().find_map(|n| if n.node_type == "calendar" { Some(n) } else { find(&n.children) })
    }
    find(nodes).expect("the calendar").children.iter().map(|c| c.name.to_string()).collect()
}

fn at_noon(day: u32) -> chrono::DateTime<Utc> {
    Local.with_ymd_and_hms(2026, 6, day, 12, 0, 0).unwrap().with_timezone(&Utc)
}

/// The calendar's days opened at `first`, then opened again at `then` from what was held, and the
/// same opened at `then` from nothing held.
fn held_and_fresh(first: u32, then: u32) -> (Vec<String>, Vec<String>) {
    overseer::document_cache::forget_nodes();
    overseer::document_cache::forget_graphs();
    FormulaEvaluator::set_time_override(Some(at_noon(first)));
    app_api::load_document(DOC.to_string()).expect("loads");
    FormulaEvaluator::set_time_override(Some(at_noon(then)));
    let held = days(&app_api::load_document(DOC.to_string()).expect("loads again"));
    overseer::document_cache::forget_nodes();
    overseer::document_cache::forget_graphs();
    let fresh = days(&app_api::load_document(DOC.to_string()).expect("loads fresh"));
    FormulaEvaluator::set_time_override(None);
    (held, fresh)
}

#[test]
fn a_day_later_the_day_that_left_the_range_is_gone() {
    let _serial = serial();
    let (held, fresh) = held_and_fresh(15, 16);
    assert_eq!(fresh, ["2026-06-01", "2026-06-14", "2026-06-15", "2026-06-16"]);
    assert_eq!(held, fresh);
}

#[test]
fn with_the_clock_set_back_the_days_after_the_new_today_are_gone() {
    let _serial = serial();
    let (held, fresh) = held_and_fresh(15, 10);
    assert_eq!(fresh, ["2026-06-01", "2026-06-08", "2026-06-09", "2026-06-10", "2026-06-14"]);
    assert_eq!(held, fresh);
}

/// Every worked-out value, by the names and places of the nodes down to it.
fn worked_out(nodes: &[OverseerNode]) -> BTreeMap<String, String> {
    fn walk(nodes: &[OverseerNode], above: &str, out: &mut BTreeMap<String, String>) {
        for (at, node) in nodes.iter().enumerate() {
            let same = nodes[..at].iter().filter(|n| n.name == node.name).count();
            let path = format!("{above}/{}#{same}", node.name);
            for (key, value) in &node.parameters {
                if key.starts_with("_computed_") {
                    out.insert(format!("{path} {key}"), format!("{value:?}"));
                }
            }
            walk(&node.children, &path, out);
        }
    }
    let mut out = BTreeMap::new();
    walk(nodes, "", &mut out);
    out
}

fn at(day: &str) -> chrono::DateTime<Utc> {
    format!("{day}T09:00:00Z").parse().expect("an instant")
}

/// Every value `source` opened at `first` has when opened again at `then` from what was held, and
/// the same opened at `then` from nothing held.
///
/// Another working out at `then` comes between the two, as another document of the same top name
/// is on a server. It leaves the guess of what a working out will reach that is right for `then`
/// - see `resolver::Guessing` - and with that the calendar is made again in place. With a guess
/// that fails the document is worked out whole, and nothing here would be tested.
fn values_held_and_fresh(source: &str, first: &str, then: &str) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let forget = || {
        overseer::document_cache::forget_nodes();
        overseer::document_cache::forget_graphs();
        resolver::forget_guesses();
    };
    forget();
    FormulaEvaluator::set_time_override(Some(at(first)));
    app_api::load_document(source.to_string()).expect("loads");
    FormulaEvaluator::set_time_override(Some(at(then)));
    let (_, mut between) = overseer::parser::parse_document(source).expect("parses");
    resolver::resolve_document(&mut between);
    let held = worked_out(&app_api::load_document(source.to_string()).expect("loads again"));
    forget();
    let fresh = worked_out(&app_api::load_document(source.to_string()).expect("loads fresh"));
    forget();
    FormulaEvaluator::set_time_override(None);
    (held, fresh)
}

fn holds_what_a_fresh_open_has(source: &str, first: &str, then: &str) -> BTreeMap<String, String> {
    let (held, fresh) = values_held_and_fresh(source, first, then);
    let missing: Vec<_> = fresh.iter().filter(|(path, value)| held.get(*path) != Some(*value)).collect();
    assert!(missing.is_empty(), "{first} to {then}: {} values are not as a fresh open has them: {:?}", missing.len(), &missing[..missing.len().min(3)]);
    held
}

const PROJECT: &str = include_str!("../../../examples/projects/project.os");

#[test]
fn a_day_later_the_new_square_of_a_year_has_its_colour() {
    let _serial = serial();
    holds_what_a_fresh_open_has(PROJECT, "2026-09-01", "2026-09-02");
}

#[test]
fn a_month_later_every_new_square_of_a_year_has_its_colour() {
    let _serial = serial();
    let held = holds_what_a_fresh_open_has(PROJECT, "2026-09-01", "2026-10-01");
    let painted = held
        .iter()
        .any(|(path, colour)| path.contains("/Activity#0/2026-09-05#0 ") && colour.contains("#30a14e"));
    assert!(painted, "a day something was finished on has its colour");
}

/// A year of squares coloured by a reading of all of them, one of its days written.
const SQUARES: &str = r##"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Day (background-color=$(commits == 0 ? "" : commits * 2 > busiest ? "#216e39" : "#9be9a8")) {
            int commits = 0
        }
    }

    int busiest = $(Days.cells().map(|d| d/commits).max())

    div (layout="vertical") {
        calendar Days (entry=<Day>, from=$(date_add_days(today(), -2)), to=$(today()), view="year") {
            - 2026-06-14 {
                - commits = 4
            }
        }
    }
}
"##;

#[test]
fn a_written_day_that_comes_into_the_year_has_its_colour() {
    let _serial = serial();
    let held = holds_what_a_fresh_open_has(SQUARES, "2026-06-10", "2026-06-15");
    let painted = held.iter().any(|(path, colour)| path.contains("2026-06-14") && colour.contains("#216e39"));
    assert!(painted, "the written day has its colour: {held:?}");
}
