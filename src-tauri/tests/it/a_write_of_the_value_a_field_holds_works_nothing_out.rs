//! Writing a field the value it already holds works nothing out, writes nothing, and answers with
//! no changes.
//!
//! A write said it had acted before it knew whether the value moved, so a value written again
//! left a report that had acted and moved nothing. The graph was asked about nothing, and the
//! document was worked out whole for it: on the project tracker, picking the stage an item
//! already showed took twice as long as moving it, and answered with 75 KB of changes.

use crate::common::serialised;
use overseer::app_api;
use overseer::resolver::times_worked_out_whole;
use overseer::types::*;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Item (layout="horizontal") {
            string handle = ""
            enum stage (options="filed, ready, planning") = "filed"
            int points = 1
        }
    }

    list Items (entry=<Item>, key="handle") {
        - {
            - handle = "a"
            - stage = "planning"
            - points = 3
        }
        - {
            - handle = "b"
        }
    }
    int planned = $(Items.filter(|x| x/stage == "planning").count())
    int points = $(Items.sum(|x| x/points))
}
"#;

fn opened(tag: &str) -> (String, Vec<OverseerNode>) {
    let root = std::env::temp_dir().join(format!("overseer_same_value_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOCUMENT).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    (file.to_string_lossy().to_string(), nodes)
}

fn write(path: &str, page: &[OverseerNode], address: &str, value: OverseerValue) -> app_api::ResolvedUpdate {
    let node_path = overseer::addressing::name_path(page, address).unwrap_or_else(|| panic!("nothing at {}", address));
    let w: app_api::ValueWrite =
        serde_json::from_value(serde_json::json!({ "node_path": node_path, "value": value })).unwrap();
    app_api::write_values_at(path, "d.os", vec![w], "s").expect("the write")
}

fn number(page: &[OverseerNode], address: &str) -> Option<i64> {
    match overseer::addressing::find(page, address)?.parameters.get("_computed_value") {
        Some(OverseerValue::Integer(i)) => Some(*i),
        _ => None,
    }
}

#[test]
fn a_value_written_again_works_nothing_out_and_changes_nothing() {
    serialised(|| {
        let (path, page) = opened("again");
        let whole = times_worked_out_whole();
        for (address, value) in [
            ("t/Items/[a]/stage", OverseerValue::String("planning".into())),
            ("t/Items/[a]/points", OverseerValue::Integer(3)),
            // Left to the template's value, and written that value: still nothing to write.
            ("t/Items/[b]/stage", OverseerValue::String("filed".into())),
        ] {
            let answer = write(&path, &page, address, value);
            assert_eq!(times_worked_out_whole(), whole, "{} worked the document out whole", address);
            assert!(!answer.wrote, "{} wrote the file", address);
            assert_eq!(answer.changes.as_ref().map(|c| c.len()), Some(0), "{} answered with changes", address);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), DOCUMENT, "{} changed the file", address);
        }
    });
}

#[test]
fn a_value_that_moves_is_still_written_and_followed() {
    serialised(|| {
        let (path, mut page) = opened("moves");
        let whole = times_worked_out_whole();
        write(&path, &page, "t/Items/[a]/stage", OverseerValue::String("planning".into()));
        let answer = write(&path, &page, "t/Items/[b]/stage", OverseerValue::String("planning".into()));
        assert_eq!(times_worked_out_whole(), whole, "worked out whole");
        assert!(answer.wrote, "the file was not written");
        overseer::delta::apply(&mut page, answer.changes.expect("an answer describes something"));
        assert_eq!(number(&page, "t/planned"), Some(2));
    });
}
