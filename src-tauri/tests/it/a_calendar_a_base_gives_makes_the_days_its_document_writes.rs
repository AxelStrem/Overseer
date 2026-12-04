//! A calendar a base gives is made into days in the document made from it, the days that
//! document writes included.
//!
//! A base's calendar whose range is a formula arrives made, with no day for the document's to be
//! merged into. The days the document wrote were added to it as bare entries, and the calendar,
//! made already for the same range, was not made again: a written day held only what it wrote,
//! with none of the template's fields or formulas, and drew as a bare number.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::{Path, PathBuf};

const BASE: &str = r#"tab w (label="Weight", mutable=true) {
    div (hidden=true) {
        div Day (layout="vertical") {
            float kg = null
            float doubled = $(kg > 0 ? kg * 2 : 0)
        }
        div Card (padding=16) { }
    }
    float july = $(Days.at("2026-07-10")/doubled)
    <Card> {
        date showing (mutable="guarded") = "2026-08-03"
        calendar Days (entry=<Day>, period="month", at=$(../showing), view="month") { }
    }
}
"#;

const DERIVED: &str = "<base.os/w> w {\n    - Days {\n        - 2026-07-10 {\n            - kg = 90\n        }\n        - 2026-08-03 {\n            - kg = 80\n        }\n    }\n}\n";

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_base_calendar_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("base.os"), BASE).unwrap();
    std::fs::write(root.join("d.os"), DERIVED).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    root
}

fn number_at(nodes: &[OverseerNode], address: &str) -> Option<f64> {
    let node = overseer::addressing::find(nodes, address)?;
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value"))? {
        OverseerValue::Integer(i) => Some(*i as f64),
        OverseerValue::Float(f) => Some(*f),
        _ => None,
    }
}

fn on_disk(root: &Path) -> String {
    std::fs::read_to_string(root.join("d.os")).unwrap()
}

#[test]
fn a_day_the_document_wrote_is_made_from_the_calendars_template() {
    let _guard = serial();
    let root = folder("written");
    let nodes = DocumentRoot::new(&root).unwrap().open("d.os").expect("open");
    let day = overseer::addressing::find(&nodes, "w/Days/2026-08-03").expect("the day");
    assert_eq!(day.node_type.as_str(), "Day", "{:?}", day);
    assert_eq!(number_at(&nodes, "w/Days/2026-08-03/doubled"), Some(160.0));
    // One out of view is kept as written, and made once a formula reads it.
    assert_eq!(number_at(&nodes, "w/july"), Some(180.0));
    // One nobody wrote is made from it as before.
    assert_eq!(number_at(&nodes, "w/Days/2026-08-04/doubled"), Some(0.0));
}

#[test]
fn a_day_written_into_it_is_saved_beside_the_others_and_read_back() {
    let _guard = serial();
    let root = folder("write");
    let service = DocumentRoot::new(&root).unwrap();
    service.set_at("d.os", "w/Days/2026-08-05/kg", OverseerValue::Float(79.5)).expect("the write");
    let saved = on_disk(&root);
    assert_eq!(
        saved,
        "<base.os/w> w {\n    - Days {\n        - 2026-07-10 {\n            - kg = 90\n        }\n        - 2026-08-03 {\n            - kg = 80\n        }\n        - 2026-08-05 {\n            - kg = 79.5\n        }\n    }\n}\n",
        "{}",
        saved
    );
    let nodes = DocumentRoot::new(&root).unwrap().open("d.os").expect("open");
    assert_eq!(number_at(&nodes, "w/Days/2026-08-05/doubled"), Some(159.0));
    assert_eq!(number_at(&nodes, "w/Days/2026-08-03/doubled"), Some(160.0));
}
