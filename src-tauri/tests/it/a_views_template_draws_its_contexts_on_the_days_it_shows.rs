//! A view's own `entry=` may declare contexts as well as styles: a heatmap of a calendar's days
//! with an icon of its own on each square. They are worked out at each day the view shows, as
//! though the day declared them, and held in a copy marked with the view's address, after the
//! day's own copies. Nothing else looks into it: the calendar draws the day without it, and a
//! square, sent with nothing under it, is sent with it.

use crate::common::serial;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::{json, Value};

const DOC: &str = r##"tab t (label="T", mutable=true) {
    int target = 2000

    div (hidden=true) {
        div Day {
            int total = 0
        }
        <Day> HeatDay (background-color=$(total > ../../target ? "#e5534b" : "#30a14e")) {
            context theme {
                - backdrop (base=none) {
                    - leaf {
                        - kind = "icon"
                        - source = $(total > target ? "leaf" : "")
                    }
                }
            }
        }
    }

    calendar Days (entry=<Day>, period="day", at="2026-11-05", view="day") {
        - 2026-11-01 {
            - total = 2500
        }
        - 2026-11-04 {
            - total = 1500
        }
    }

    calendar Recent (of="Days", from="2026-11-01", to="2026-11-05", view="agenda")
    calendar Heatmap (of="Days", entry=<HeatDay>, from="2026-10-26", to="2026-11-08", view="year")

    button eat (label="Eat") {
        on click {
            set (path="../Days/2026-10-28/total") = 3000
        }
    }
}
"##;

// Saving consults a process-wide registry of parsed sources, and the view state is
// process-wide too.

fn problem(nodes: &[OverseerNode], address: &str) -> Option<String> {
    match overseer::addressing::find(nodes, address)?.parameters.get("_inherit_error") {
        Some(OverseerValue::String(s)) => Some(s.clone()),
        _ => None,
    }
}

/// The copies a day holds of what views declare for it, by the view's address.
fn view_copies<'a>(nodes: &'a [OverseerNode], day: &str) -> Vec<(String, &'a OverseerNode)> {
    let day = overseer::addressing::find(nodes, &format!("t/Days/{}", day)).expect("the day");
    day.children
        .iter()
        .filter(|c| overseer::contexts::is_view_copy(c))
        .map(|c| match c.parameters.get("_view_context") {
            Some(OverseerValue::String(at)) => (at.clone(), c),
            _ => (String::new(), c),
        })
        .collect()
}

/// The icon the heatmap's copy on a day draws.
fn icon(nodes: &[OverseerNode], day: &str) -> Option<OverseerValue> {
    let copies = view_copies(nodes, day);
    let (_, holder) = copies.iter().find(|(at, _)| at == "t/Heatmap")?;
    let theme = holder.children.iter().find(|c| c.name == "theme")?;
    let backdrop = theme.children.iter().find(|c| c.name == "backdrop")?;
    let leaf = backdrop.children.iter().find(|c| c.name == "leaf")?;
    let source = leaf.children.iter().find(|c| c.name == "source")?;
    source.parameters.get("_computed_value").cloned()
}

#[test]
fn a_view_whose_template_declares_a_context_has_nothing_wrong_with_it() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(problem(&nodes, "t/Heatmap"), None);
    assert_eq!(problem(&nodes, "t/Days"), None);
}

#[test]
fn each_day_in_the_view_holds_its_context_worked_out_at_the_day() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(icon(&nodes, "2026-11-01"), Some(OverseerValue::String("leaf".into())));
    assert_eq!(icon(&nodes, "2026-11-04"), Some(OverseerValue::String(String::new())));
    assert_eq!(icon(&nodes, "2026-10-27"), Some(OverseerValue::String(String::new())));
    // A view that declares nothing gives the day nothing.
    for (at, _) in view_copies(&nodes, "2026-11-02") {
        assert_eq!(at, "t/Heatmap");
    }
}

#[test]
fn the_view_copy_follows_the_days_own_copies_and_no_lookup_meets_it() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    let day = overseer::addressing::find(&nodes, "t/Days/2026-11-01").unwrap();
    let first_not_copy = day.children.iter().position(|c| !overseer::contexts::is_copy(c)).unwrap();
    let view_copy = day.children.iter().position(overseer::contexts::is_view_copy).unwrap();
    assert!(view_copy < first_not_copy);
    assert!(day.children[..view_copy].iter().all(|c| !overseer::contexts::is_view_copy(c)));
    assert!(day.children.iter().all(|c| c.name != "theme"), "the view's theme stands where the day's would");
}

#[test]
fn a_view_with_a_context_saves_the_document_as_it_was_written() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), DOC);
}

#[test]
fn an_edit_of_a_day_works_its_view_copy_out_again() {
    let _guard = serial();
    let mut changed = std::collections::HashMap::new();
    changed.insert("t/Days/2026-11-04/total".to_string(), OverseerValue::Integer(3000));
    let nodes = app_api::resolve_selective(DOC.to_string(), changed.keys().cloned().collect(), Some(changed))
        .expect("the edit");
    assert_eq!(icon(&nodes, "2026-11-04"), Some(OverseerValue::String("leaf".into())));
}

#[test]
fn a_field_the_views_template_adds_is_still_refused() {
    let _guard = serial();
    let doc = DOC.replace("            context theme {\n", "            int extra = 1\n            context theme {\n");
    let nodes = app_api::load_document(doc).unwrap();
    let said = problem(&nodes, "t/Heatmap").unwrap_or_default();
    assert!(said.contains("extra"), "{}", said);
    assert!(!said.contains("theme"), "{}", said);
}

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_view_context_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOC).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    root
}

/// A node of the page's answer, found by the names on the way to it.
fn sent<'a>(nodes: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut here = nodes;
    for name in path {
        let children = here.as_array().or_else(|| here.get("children")?.as_array())?;
        here = children.iter().find(|c| c.get("name").and_then(Value::as_str) == Some(name))?;
    }
    Some(here)
}

#[test]
fn a_square_is_sent_with_its_view_copy_and_nothing_else_under_it() {
    let _guard = serial();
    let root = a_root("square");
    let service = DocumentRoot::new(&root).expect("open the root");
    let answer = service
        .command_for("someone", Some("d.os"), "parse_overseer_content", &json!({ "content": DOC, "path": "d.os" }))
        .expect("open");
    let square = sent(&answer, &["t", "Days", "2026-10-27"]).expect("the square");
    assert_eq!(square["parameters"]["_drawn_by_style"], json!({ "Boolean": true }), "{}", square);
    let children = square["children"].as_array().expect("the square's copies");
    assert!(!children.is_empty());
    assert!(children.iter().all(|c| c["node_type"] == "context"), "{}", square);
    assert!(children.iter().any(|c| c["parameters"]["_view_context"] == json!({ "String": "t/Heatmap" })), "{}", square);
    assert!(sent(&answer, &["t", "Days", "2026-10-27", "total"]).is_none(), "{}", square);
}

#[test]
fn a_press_writing_a_square_day_brings_its_icon() {
    let _guard = serial();
    let root = a_root("press");
    let service = DocumentRoot::new(&root).expect("open the root");
    let nodes = service.open_for("someone", "d.os").expect("open");
    assert_eq!(icon(&nodes, "2026-10-28"), Some(OverseerValue::String(String::new())));
    let path = overseer::addressing::name_path(&nodes, "t/eat").expect("the button");
    service
        .command_for("someone", Some("d.os"), "run_overseer_event", &json!({ "node_path": path, "event_name": "click" }))
        .expect("the press was refused");
    let seen = service.open_for("someone", "d.os").expect("open again");
    assert_eq!(icon(&seen, "2026-10-28"), Some(OverseerValue::String("leaf".into())));
}
