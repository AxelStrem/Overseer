//! An address that names nothing - a key where a calendar names its days by date, a mistyped
//! field - is refused from the document as it is held, read or written. Working it out again,
//! keeping the address in view, could only find nothing there once more, and cost a food tracker
//! two seconds a guess. What a window or a calendar leaves out is still brought back for it.

use crate::common::serial;
use overseer::resolver::times_worked_out_whole;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::*;

const DOC: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Meal {
            int calories = 0
        }
        div Day {
            string note = ""
            list intake (entry=<Meal>) { }
            int eaten = $(intake.sum(|m| m/calories))
        }
    }

    calendar Days (entry=<Day>, from="2026-11-02", to="2026-11-08") {
        - 2026-10-20 {
            list intake {
                - {
                    - calories = 300
                }
            }
        }
        - 2026-11-05 {
            list intake {
                - {
                    - calories = 200
                }
            }
        }
    }
}
"#;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_naming_nothing_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("t.os"), DOC).unwrap();
    overseer::app_api::forget_baseline();
    overseer::viewstate::forget_all();
    root
}

fn reads(node: &OverseerNode) -> Option<OverseerValue> {
    node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")).cloned()
}

const NOTHING: [&str; 4] = ["t/Days/[2026-11-05]/eaten", "t/Days/2026-11-05/eatn", "t/Dayz/2026-11-05/eaten", "t/Days/today/eaten"];

#[test]
fn a_read_naming_nothing_is_refused_and_nothing_is_worked_out_whole() {
    let _guard = serial();
    let root = a_root("read");
    let service = DocumentRoot::new(&root).expect("open the root");
    let eaten = service.read_at("t.os", "t/Days/2026-11-05/eaten").expect("a day in view");
    assert_eq!(reads(&eaten.node), Some(OverseerValue::Integer(200)));
    let whole = times_worked_out_whole();
    for address in NOTHING {
        match service.read_at("t.os", address) {
            Err(RequestError::NotFound(_)) => {}
            other => panic!("'{}' was not refused as naming nothing: {:?}", address, other.map(|v| v.address)),
        }
    }
    assert_eq!(times_worked_out_whole(), whole, "worked out whole");
}

#[test]
fn a_set_naming_nothing_is_refused_and_nothing_is_worked_out_whole() {
    let _guard = serial();
    let root = a_root("set");
    let service = DocumentRoot::new(&root).expect("open the root");
    service
        .set_at("t.os", "t/Days/2026-11-05/note", OverseerValue::String("in".into()))
        .expect("a day in view");
    let written = std::fs::read_to_string(root.join("t.os")).unwrap();
    let whole = times_worked_out_whole();
    for address in NOTHING {
        match service.set_at("t.os", address, OverseerValue::Integer(1)) {
            Err(RequestError::NotFound(_)) => {}
            other => panic!("'{}' was not refused as naming nothing: {:?}", address, other.map(|v| v.address)),
        }
    }
    assert_eq!(times_worked_out_whole(), whole, "worked out whole");
    assert_eq!(std::fs::read_to_string(root.join("t.os")).unwrap(), written, "the document changed");
}

#[test]
fn what_a_calendar_leaves_out_is_still_brought_back() {
    let _guard = serial();
    let root = a_root("left_out");
    let service = DocumentRoot::new(&root).expect("open the root");
    service.read_at("t.os", "t/Days/2026-11-05/eaten").expect("a day in view");
    let old = service.read_at("t.os", "t/Days/2026-10-20/eaten").expect("a written day out of view");
    assert_eq!(reads(&old.node), Some(OverseerValue::Integer(300)));
    let unwritten = service.read_at("t.os", "t/Days/2026-10-25/eaten").expect("a day nobody wrote");
    assert_eq!(reads(&unwritten.node), Some(OverseerValue::Integer(0)));
    service
        .set_at("t.os", "t/Days/2026-10-26/note", OverseerValue::String("away".into()))
        .expect("a set to a day nobody wrote");
    assert!(std::fs::read_to_string(root.join("t.os")).unwrap().contains("- note = \"away\""));
    assert!(matches!(service.read_at("t.os", "t/Days/2026-10-20/eatn"), Err(RequestError::NotFound(_))));
}
