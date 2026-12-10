//! A list with parts not read gives the chips of their entries as records - see
//! `resolver::UNREAD_VOCABULARY` - one for every entry, a project's whole History. The page draws
//! a record only where a chip names its key, so what it is sent of them is cut to the keys the
//! document's text names, the text of a tab sent as a stub included; the rest it asks for when it
//! meets a key it does not know - see `tab_stubs::chip_records_at`. What is kept for the viewer
//! keeps them all.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::json;
use std::path::PathBuf;

const LOG: &str = r##"tab log (label="Log", mutable=true) {
    context vocabulary = "/log/Items, /log/History"

    div (hidden=true) {
        div Done (layout="horizontal") {
            string handle = ""
            string title = ""
            string shape (hidden=true) = "ticket"
            timestamp done_at = "2026-11-02T10:00:00Z"
        }
        div Item {
            string handle = ""
            text note = ""
        }
    }

    list Items (entry=<Item>, key="handle") {
        - {
            - handle = "p"
            - note = "after <#a>."
        }
    }

    list History (entry=<Done>, key="handle", window=1, parts=$(|x| week(x/done_at)),
                  sort-by=$(|x| 0 - millis_since_epoch(x/done_at))) { }
}

tab notes (label="Notes", mutable=true) {
    text said = "see <#c>"
}
"##;

const OLDER: &str = r#"list History {
    - {
        - handle = "a"
        - title = "The oldest"
        - done_at = "2026-10-20T08:00:00Z"
    }
    - {
        - handle = "c"
        - done_at = "2026-10-21T08:00:00Z"
    }
    - {
        - handle = "e"
        - title = "Named by nothing"
        - done_at = "2026-10-22T08:00:00Z"
    }
}
"#;

const THIS_WEEK: &str = r#"list History {
    - {
        - handle = "b"
        - title = "This week's"
        - done_at = "2026-11-04T08:00:00Z"
    }
    - {
        - handle = "d"
        - title = "Out of view"
    }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_chipsnamed_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("log.parts/History")).unwrap();
    std::fs::write(root.join("log.os"), LOG).unwrap();
    std::fs::write(root.join("log.parts/History/2026-W43.os"), OLDER).unwrap();
    std::fs::write(root.join("log.parts/History/2026-W45.os"), THIS_WEEK).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn keys_of(list: &OverseerNode) -> Vec<String> {
    let Some(OverseerValue::String(records)) = list.parameters.get("_parts_vocabulary") else {
        panic!("no records on the list: {:?}", list.parameters.get("_parts_vocabulary"));
    };
    let records: Vec<serde_json::Value> = serde_json::from_str(records).unwrap();
    let mut keys: Vec<String> = records.iter().map(|r| r["key"].as_str().unwrap().to_string()).collect();
    keys.sort();
    keys
}

fn history(nodes: &[OverseerNode]) -> &OverseerNode {
    overseer::addressing::find(nodes, "log/History").expect("the list")
}

#[test]
fn an_open_sends_the_records_of_the_keys_its_text_names_alone() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("open");
    let answer = documents
        .command_for(
            "alice",
            Some("log.os"),
            "parse_overseer_content",
            &json!({ "content": LOG, "path": "log.os", "whole_tabs": [[0]] }),
        )
        .expect("the open was refused");
    let nodes: Vec<OverseerNode> = serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("the open answers a document");
    assert_eq!(
        keys_of(history(&nodes)),
        vec!["a", "c"],
        "`a` is named in Items, `c` in a tab sent as a stub; `d` only by itself and `e` by nothing"
    );

    // What is kept for the viewer keeps every one.
    let kept = documents.open("log.os").expect("open");
    assert_eq!(keys_of(history(&kept)), vec!["a", "c", "d", "e"]);
}

#[test]
fn the_page_is_given_every_record_when_it_asks() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("asked");
    let answer = documents
        .command_for(
            "alice",
            Some("log.os"),
            "read_overseer_chip_records",
            &json!({ "path": "log.os", "content": LOG, "lists": ["/log/History", "log/Nowhere"] }),
        )
        .expect("reading the records was refused");
    let lists = answer.as_array().expect("one answer for each list");
    assert_eq!(lists.len(), 2);
    let mut keys: Vec<&str> = lists[0]
        .as_array()
        .expect("the list's records")
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    keys.sort();
    assert_eq!(keys, vec!["a", "b", "c", "d", "e"]);
    let oldest = lists[0].as_array().unwrap().iter().find(|r| r["key"] == "a").unwrap();
    assert_eq!(oldest["title"], json!("The oldest"));
    assert_eq!(oldest["shape"], json!("ticket"));
    assert!(lists[1].is_null(), "no list stands there");

    // A text the server no longer knows is answered with nothing, for the page to catch up.
    let unknown = documents
        .command_for(
            "alice",
            Some("log.os"),
            "read_overseer_chip_records",
            &json!({ "path": "log.os", "lists": ["log/History"], "shown_version": "0000000000000000-1" }),
        )
        .expect("reading the records was refused");
    assert!(unknown.is_null());
}
