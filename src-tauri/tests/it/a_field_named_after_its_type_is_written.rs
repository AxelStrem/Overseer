//! A field named after its type - the project template's quick-add request holds `text text` - is
//! written like any other.
//!
//! The parser names an unnamed node after its type, so `text text` looked unnamed to the writer,
//! which walked through it as layout and wrote nothing of the value set on it: a request's text,
//! typed or recorded into the box the request opened, was answered as saved and never reached
//! the file.

use crate::common::serial;
use overseer::app_api;
use overseer::types::*;

const DOCUMENT: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Request (layout="horizontal") {
            timestamp added = "2026-01-01T00:00:00Z"
            text text = ""
        }
        div Row (layout="horizontal") {
            string id = ""
            int qty = 0
        }
    }
    list Inbox (entry=<Request>, key="added") {
        - {
            - added = "2026-12-02T08:51:13.757153322+00:00"
        }
    }
    list Rows (entry=<Row>, key="id") {
        - {
            - id = "b"
            - qty = 2
        }
    }
}
"#;

const REQUEST: &str = "t/Inbox/[2026-12-02T08:51:13.757153322+00:00]";

fn a_file(tag: &str) -> String {
    let root = std::env::temp_dir().join(format!("overseer_named_after_type_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOCUMENT).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    file.to_string_lossy().to_string()
}

/// A value set as the page sets one, by the names it speaks in, saying which text it shows.
fn sets(path: &str, session: &str, entry: &str, field: &str, value: OverseerValue, showing: Option<&str>) {
    let nodes = app_api::load_document(std::fs::read_to_string(path).unwrap()).unwrap();
    let mut node_path = overseer::addressing::name_path(&nodes, entry).expect("no such entry");
    node_path.push(field.into());
    let w: app_api::ValueWrite =
        serde_json::from_value(serde_json::json!({ "node_path": node_path, "value": value })).unwrap();
    let _showing = showing.map(|s| app_api::describing_for(Some(app_api::version_of(s))));
    app_api::write_values_at(path, "d.os", vec![w], session).expect("the write");
}

#[test]
fn a_requests_text_is_written() {
    let _serial = serial();
    let path = a_file("plain");
    let _held = app_api::load_document_for(DOCUMENT.to_string(), "d.os", "page").expect("open");
    sets(&path, "page", REQUEST, "text", OverseerValue::String("what is to be done".into()), Some(DOCUMENT));
    let now = std::fs::read_to_string(&path).unwrap();
    assert!(now.contains("- text = \"what is to be done\""), "the text was not written:\n{}", now);
}

#[test]
fn a_requests_text_is_written_after_a_write_elsewhere() {
    // A loop comments on an item while the person is still at the request's box.
    let _serial = serial();
    let path = a_file("elsewhere");
    let (_, _listening) = overseer::watch::listen(std::path::Path::new(&path));
    let _held = app_api::load_document_for(DOCUMENT.to_string(), "d.os", "page").expect("open");
    sets(&path, "bot", "t/Rows/[b]", "qty", OverseerValue::Integer(7), None);
    sets(&path, "page", REQUEST, "text", OverseerValue::String("what is to be done".into()), Some(DOCUMENT));
    let now = std::fs::read_to_string(&path).unwrap();
    assert!(now.contains("- text = \"what is to be done\""), "the text was not written:\n{}", now);
    assert!(now.contains("- qty = 7"), "the write elsewhere was lost:\n{}", now);
}
