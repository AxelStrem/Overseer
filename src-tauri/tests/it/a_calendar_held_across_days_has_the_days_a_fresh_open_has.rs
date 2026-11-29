//! A document held worked out and opened again later is brought up to the minute, and a calendar
//! whose range reads the clock holds then what it would have opened from nothing: the days now in
//! view, the days written, and none of the days that left the range.

use crate::common::serial;
use chrono::{Local, TimeZone, Utc};
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::OverseerNode;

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
    fn find<'a>(nodes: &'a [OverseerNode]) -> Option<&'a OverseerNode> {
        nodes.iter().find_map(|n| if n.node_type == "calendar" { Some(n) } else { find(&n.children) })
    }
    find(nodes).expect("the calendar").children.iter().map(|c| c.name.clone()).collect()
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
