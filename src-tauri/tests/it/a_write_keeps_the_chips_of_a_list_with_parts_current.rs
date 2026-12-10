//! What a vocabulary reads of a windowed list with parts - the records of the entries it does not
//! draw, and of a tab the page holds as a stub - follows a write as it follows an open: an entry a
//! press moves into the list has its record in the stub, and one the window then leaves out has
//! its record on the list. And none of it reads or summarises a part the open did not.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::PathBuf;

const HOST: &str = r##"tab log (label="Log", mutable=true) {
    context vocabulary = "/log/Items, /log/History"

    div (hidden=true) {
        div Done (layout="horizontal") {
            string handle = ""
            string title = ""
            string status = "done"
            string colour (hidden=true) = $(/log/Statuses.filter(|s| s/tag == ../status).map(|s| s/colour).first())
            timestamp done_at = "2026-11-02T10:00:00Z"
        }
        div Status {
            string tag = ""
            string colour = ""
        }
        div Item {
            string handle = ""
            string title = ""
            button finish (label="Finish") {
                on click {
                    append (list="/log/History", from="..") {
                        - done_at = "2026-11-05T10:00:00Z"
                    }
                    remove (list="/log/Items", key-field="handle", key-value=$(../handle))
                }
            }
        }
    }

    list Statuses (entry=<Status>, key="tag") {
        - {
            - tag = "done"
            - colour = "#15803d"
        }
    }

    tab (label="Open") {
        list Items (entry=<Item>, key="handle") {
            - {
                - handle = "p"
                - title = "The one finished now"
            }
            - {
                - handle = "q"
                - title = "after <#p> and <#b>"
            }
        }
    }

    tab (label="Closed") {
        list History (entry=<Done>, key="handle", window=1, parts=$(|x| week(x/done_at)),
                      sort-by=$(|x| 0 - millis_since_epoch(x/done_at))) { }
    }
}
"##;

const OLDER: &str = r#"list History {
    - {
        - handle = "a"
        - title = "The oldest"
        - done_at = "2026-10-20T08:00:00Z"
    }
}
"#;

const THIS_WEEK: &str = r#"list History {
    - {
        - handle = "b"
        - title = "This week's"
    }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn forget() {
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_chipwrite_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("log.parts/History")).unwrap();
    std::fs::write(root.join("log.os"), HOST).unwrap();
    std::fs::write(root.join("log.parts/History/2026-W43.os"), OLDER).unwrap();
    std::fs::write(root.join("log.parts/History/2026-W45.os"), THIS_WEEK).unwrap();
    forget();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

/// The records a vocabulary reads, by key, from a JSON array of them.
fn by_key(text: &str) -> std::collections::BTreeMap<String, serde_json::Value> {
    let records: Vec<serde_json::Value> = serde_json::from_str(text).expect("records are JSON");
    records.into_iter().map(|r| (r["key"].as_str().unwrap_or_default().to_string(), r)).collect()
}

/// The records the list gives for the entries it does not draw and the parts it does not read.
fn left_out(nodes: &[OverseerNode]) -> std::collections::BTreeMap<String, serde_json::Value> {
    let list = overseer::addressing::find(nodes, "log/History").expect("the list");
    match list.parameters.get("_parts_vocabulary") {
        Some(OverseerValue::String(text)) => by_key(text),
        other => panic!("no records on the list: {:?}", other),
    }
}

/// The records the Closed tab gives as a stub, as a page not showing it holds them.
fn in_the_stub(nodes: Vec<OverseerNode>) -> std::collections::BTreeMap<String, serde_json::Value> {
    let closed = nodes[0]
        .children
        .iter()
        .position(|c| matches!(c.parameters.get("label"), Some(OverseerValue::String(l)) if l == "Closed"))
        .expect("the Closed tab");
    let stub = overseer::tab_stubs::take_stub(nodes, &[0, closed]).expect("a stub");
    assert!(overseer::tab_stubs::is_stub(&stub));
    let list = stub.children.iter().find(|c| c.name == "History").expect("History in the stub");
    assert!(list.children.is_empty(), "a stub holds no entries");
    match list.parameters.get("_parts_vocabulary") {
        Some(OverseerValue::String(text)) => by_key(text),
        other => panic!("no records in the stub: {:?}", other),
    }
}

fn held(nodes: &[OverseerNode]) -> Vec<String> {
    let list = overseer::addressing::find(nodes, "log/History").expect("the list");
    list.children
        .iter()
        .filter_map(|e| {
            e.children.iter().find(|c| c.name == "handle").and_then(|h| {
                match h.parameters.get("_computed_value").or_else(|| h.parameters.get("value")) {
                    Some(OverseerValue::String(s)) => Some(s.clone()),
                    _ => None,
                }
            })
        })
        .collect()
}

#[test]
fn an_entry_moved_into_the_list_has_its_record_in_the_stub() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("moved");
    let nodes = documents.open("log.os").expect("open");
    assert!(!in_the_stub(nodes).contains_key("p"), "not finished yet");

    documents.run_event("log.os", "log/Items/[p]/finish", "click").expect("finish");
    let nodes = documents.open("log.os").expect("open after the press");
    let records = in_the_stub(nodes);
    let p = records.get("p").unwrap_or_else(|| panic!("no record of the entry moved in: {:?}", records));
    assert_eq!(p["colour"], serde_json::json!("#15803d"));
    assert!(records.contains_key("b"), "{:?}", records);
    assert!(records.contains_key("a"), "{:?}", records);
}

#[test]
fn an_entry_a_write_leaves_out_of_the_window_keeps_its_record() {
    let _guard = serial();
    let (sandbox, documents) = sandbox("pushed");
    let nodes = documents.open("log.os").expect("open");
    assert!(!left_out(&nodes).contains_key("b"), "b is in view before the press");

    documents.run_event("log.os", "log/Items/[p]/finish", "click").expect("finish");
    let nodes = documents.open("log.os").expect("open after the press");
    let records = left_out(&nodes);
    let b = records.get("b").unwrap_or_else(|| panic!("no record of the entry left out: {:?}", records));
    assert_eq!(b["colour"], serde_json::json!("#15803d"));
    assert_eq!(b["title"], serde_json::json!("This week's"));

    // As a fresh server reading the same files gives them.
    forget();
    let again = DocumentRoot::new(&sandbox.0).unwrap().open("log.os").expect("open again");
    assert_eq!(left_out(&again), records);
}

#[test]
fn a_write_reaching_the_records_reads_and_summarises_no_older_part() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("unread");
    let nodes = documents.open("log.os").expect("open");
    assert_eq!(held(&nodes), vec!["b".to_string()], "only this week is read");

    let made = overseer::partsums::summaries_made();
    let parsed = overseer::parts::parts_parsed();
    documents.run_event("log.os", "log/Items/[p]/finish", "click").expect("finish");
    let nodes = documents.open("log.os").expect("open after the press");
    assert_eq!(overseer::partsums::summaries_made(), made, "no part is summarised again");
    assert!(
        overseer::parts::parts_parsed() - parsed <= 1,
        "only this week's part, if any, is read again: {}",
        overseer::parts::parts_parsed() - parsed
    );
    let mut held = held(&nodes);
    held.sort();
    assert_eq!(held, vec!["b".to_string(), "p".to_string()], "the older part stays unread");
    assert!(left_out(&nodes).contains_key("a"), "the older part is still answered from its summary");
}
