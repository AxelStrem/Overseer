//! A calendar's `at(date)` finds the cell of any day it holds by the date alone: a day in view, a
//! day written out of view, a day set by a press after the document was opened, the first and the
//! last it holds, through a view of it as well as on the calendar itself. A day it holds no cell
//! for reads as its template, before its first day, after its last and between two.

use crate::common::serial;
use overseer::app_api;
use overseer::types::*;

// Days written out of date order, across years, so that only the order the calendar keeps them in
// - not the order they were written in - can make a search by date find them.
const DOC: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Day {
            int commits = 0
            date day = $(date())
        }
    }

    calendar Days (entry=<Day>, from="2026-11-02", to="2026-11-08") {
        - 2026-11-04 {
            - commits = 5
        }
        - 2024-02-29 {
            - commits = 1
        }
        - 2026-12-31 {
            - commits = 9
        }
        - 2025-06-15 {
            - commits = 3
        }
        - 2026-10-20 {
            - commits = 2
        }
    }

    calendar Week (of="/t/Days", from="2026-11-02", to="2026-11-08")

    int in_view = $(Days.at("2026-11-04")/commits)
    int in_view_empty = $(Days.at("2026-11-05")/commits)
    int first = $(Days.at("2024-02-29")/commits)
    int last = $(Days.at("2026-12-31")/commits)
    int between = $(Days.at("2025-06-15")/commits)
    int october = $(Days.at(date_add_days("2026-10-21", -1))/commits)
    int before_all = $(Days.at("2020-01-01")/commits)
    int after_all = $(Days.at("2030-01-01")/commits)
    int not_held = $(Days.at("2025-06-16")/commits)
    int through_view = $(Week.at("2025-06-15")/commits)
    int set_later = $(Days.at("2026-03-03")/commits)
    int copied = 0
    int sum = $(Days.cells().map(|d| Days.at(d/day)/commits).sum())

    button mark (label="mark") {
        on click {
            set (path="../Days[2026-03-03]/commits") = 7
            set (path="../copied") = $(../Days.at("2026-03-03")/commits + ../Days.at("2025-06-15")/commits)
        }
    }
}
"#;

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address)?;
    node.parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
        .cloned()
}

fn int(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    value_at(nodes, &format!("t/{}", name))
}

#[test]
fn every_day_held_is_found_by_its_date_wherever_it_was_written() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).expect("open");
    let read = |name| int(&nodes, name);
    assert_eq!(read("in_view"), Some(OverseerValue::Integer(5)));
    assert_eq!(read("in_view_empty"), Some(OverseerValue::Integer(0)));
    assert_eq!(read("first"), Some(OverseerValue::Integer(1)));
    assert_eq!(read("last"), Some(OverseerValue::Integer(9)));
    assert_eq!(read("between"), Some(OverseerValue::Integer(3)));
    assert_eq!(read("october"), Some(OverseerValue::Integer(2)));
    assert_eq!(read("through_view"), Some(OverseerValue::Integer(3)));
}

#[test]
fn a_day_not_held_reads_as_the_template_before_after_and_between_the_days() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).expect("open");
    for name in ["before_all", "after_all", "not_held", "set_later"] {
        assert_eq!(int(&nodes, name), Some(OverseerValue::Integer(0)), "{}", name);
    }
}

#[test]
fn a_day_a_press_puts_in_is_found_among_the_others() {
    let _guard = serial();
    let root = std::env::temp_dir().join(format!("overseer_calendar_at_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOC).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let path = file.to_string_lossy().to_string();
    let nodes = app_api::load_document(DOC.to_string()).expect("open");
    let button = overseer::addressing::name_path(&nodes, "t/mark").expect("the button");
    app_api::run_event_at(&path, "d.os", button, "click".into(), "s", Vec::new(), Vec::new())
        .expect("the press was refused");
    let written = std::fs::read_to_string(&file).unwrap();
    let nodes = app_api::load_document(written).expect("open again");
    // Read in the press, just after the day was put in among the others.
    assert_eq!(int(&nodes, "copied"), Some(OverseerValue::Integer(10)));
    assert_eq!(int(&nodes, "set_later"), Some(OverseerValue::Integer(7)));
    assert_eq!(int(&nodes, "between"), Some(OverseerValue::Integer(3)));
    assert_eq!(int(&nodes, "last"), Some(OverseerValue::Integer(9)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn every_day_in_view_is_found_by_the_date_it_holds() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).expect("open");
    assert_eq!(int(&nodes, "sum"), Some(OverseerValue::Integer(5)));
}
