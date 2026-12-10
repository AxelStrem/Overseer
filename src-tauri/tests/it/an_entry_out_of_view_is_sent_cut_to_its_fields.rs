//! An entry a list's window leaves out goes to the page cut down to the fields it holds itself:
//! its key and the fields a chip or a picker reads, at its place among the list's entries, and
//! none of what it holds in containers - a tracker's conversations and records of work, which
//! were most of what a history was sent. The tree the server keeps holds it whole, and a change
//! never points inside one: an entry out of view before or after goes whole when it changed.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::{json, Value};

const DOC: &str = r##"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Note {
            string body = ""
        }
        div Item {
            string handle = ""
            string title = ""
            int rank = 0
            div Talk {
                list Comments (entry=<Note>) { }
            }
        }
    }

    list Closed (entry=<Item>, key="handle", window=2, sort-by=$(|x| 0 - x/rank)) {
        - {
            - handle = "old"
            - title = "The oldest"
            - rank = 1
            div Talk {
                list Comments {
                    - {
                        - body = "said long ago"
                    }
                }
            }
        }
        - {
            - handle = "mid"
            - title = "In between"
            - rank = 2
            div Talk {
                list Comments {
                    - {
                        - body = "said a while ago"
                    }
                }
            }
        }
        - {
            - handle = "new"
            - title = "The newest"
            - rank = 3
            div Talk {
                list Comments {
                    - {
                        - body = "said just now"
                    }
                }
            }
        }
    }

    button drop (label="Drop the newest") {
        on click {
            remove (list="../Closed", key-field="handle", key-value="new")
        }
    }
}
"##;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_out_of_view_cut_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOC).unwrap();
    overseer::app_api::forget_baseline();
    overseer::viewstate::forget_all();
    root
}

/// The entries of the list in the page's answer, in the order it holds them.
fn entries_sent(answer: &Value) -> Vec<Value> {
    fn seek(here: &Value) -> Option<&Value> {
        let children = here.as_array().or_else(|| here.get("children")?.as_array())?;
        children.iter().find(|c| c.get("name").and_then(Value::as_str) == Some("Closed")).or_else(|| children.iter().find_map(seek))
    }
    let list = seek(answer).expect("the list was sent");
    list["children"].as_array().cloned().unwrap_or_default()
}

fn field_of(entry: &Value, name: &str) -> Option<String> {
    let field = entry["children"].as_array()?.iter().find(|c| c["name"] == name)?;
    let value = field["parameters"].get("_computed_value").or(field["parameters"].get("value"))?;
    value.get("String").and_then(Value::as_str).map(str::to_string)
}

fn out_of_view(entry: &Value) -> bool {
    entry["parameters"]["_out_of_view"] == json!({ "Boolean": true })
}

fn open(service: &DocumentRoot) -> Value {
    service
        .command_for("someone", Some("d.os"), "parse_overseer_content", &json!({ "content": DOC, "path": "d.os" }))
        .expect("open")
}

#[test]
fn an_entry_out_of_view_is_sent_with_its_own_fields_and_without_its_containers() {
    let _guard = serial();
    let root = a_root("open");
    let service = DocumentRoot::new(&root).expect("open the root");
    let answer = open(&service);

    let entries = entries_sent(&answer);
    assert_eq!(entries.len(), 3, "every entry keeps its place: {:?}", entries);
    let left_out: Vec<&Value> = entries.iter().filter(|e| out_of_view(e)).collect();
    assert_eq!(left_out.len(), 1, "{:?}", entries);
    let old = left_out[0];
    assert_eq!(field_of(old, "handle").as_deref(), Some("old"), "{}", old);
    assert_eq!(field_of(old, "title").as_deref(), Some("The oldest"), "{}", old);
    assert!(!old.to_string().contains("said long ago"), "the entry out of view was sent with its conversation: {}", old);

    for shown in entries.iter().filter(|e| !out_of_view(e)) {
        assert!(shown.to_string().contains("said"), "an entry in view lost its conversation: {}", shown);
    }
}

#[test]
fn what_the_server_keeps_still_holds_an_entry_out_of_view_whole() {
    let _guard = serial();
    let nodes = overseer::app_api::load_document(DOC.to_string()).unwrap();
    let plain = serde_json::to_string(&nodes).unwrap();
    assert!(plain.contains("said long ago"), "the ordinary form lost the conversation of an entry out of view");

    // And writing for the page leaves nothing switched on behind it.
    let slim = serde_json::to_string(&ForThePage(&nodes)).unwrap();
    assert!(!slim.contains("said long ago"));
    assert_eq!(serde_json::to_string(&nodes).unwrap(), plain);
}

#[test]
fn an_entry_coming_into_view_is_sent_whole_and_none_is_reached_into() {
    let _guard = serial();
    let before = overseer::app_api::load_document(DOC.to_string()).unwrap();
    let after_text = DOC.replacen("- rank = 3", "- rank = 0", 1);
    let after = overseer::app_api::load_document(after_text).unwrap();

    let changes = overseer::delta::diff(&before, &after);
    let list = overseer::delta::indices_of(&after, "t/Closed").expect("the list");
    for change in &changes {
        let path = change.path();
        if path.len() > list.len() + 1 && path.starts_with(&list) {
            let inside = before_or_after(&before, &after, &path[..=list.len()]);
            assert!(!inside, "a change points inside an entry out of view: {:?}", change);
        }
    }
    let came = changes
        .iter()
        .find_map(|c| match c {
            overseer::delta::DocumentChange::Subtree { address, node, .. } if address.ends_with("[old]") => Some(node),
            _ => None,
        })
        .expect("the entry come into view was not sent whole");
    assert!(!overseer::resolver::out_of_view(came));
    let sent = serde_json::to_string(&ForThePage(came)).unwrap();
    assert!(sent.contains("said long ago"), "the entry come into view came without its conversation: {}", sent);

    let gone = changes
        .iter()
        .find_map(|c| match c {
            overseer::delta::DocumentChange::Subtree { address, node, .. } if address.ends_with("[new]") => Some(node),
            _ => None,
        })
        .expect("the entry gone out of view was not sent");
    let sent = serde_json::to_string(&ForThePage(gone)).unwrap();
    assert!(!sent.contains("said just now"), "the entry gone out of view was sent with its conversation: {}", sent);

    let mut applied = before.clone();
    overseer::delta::apply(&mut applied, changes);
    // As the page holds them: where each node came from in the text differs between two parses.
    assert_eq!(serde_json::to_string(&ForThePage(&applied)).unwrap(), serde_json::to_string(&ForThePage(&after)).unwrap());
}

/// Whether the node at this index path is out of view in either document.
fn before_or_after(before: &[OverseerNode], after: &[OverseerNode], path: &[usize]) -> bool {
    let at = |nodes: &[OverseerNode]| {
        let mut level = nodes;
        let mut node = None;
        for &i in path {
            let Some(here) = level.get(i) else { return false };
            node = Some(here);
            level = &here.children;
        }
        node.is_some_and(overseer::resolver::out_of_view)
    };
    at(before) || at(after)
}

#[test]
fn a_press_that_brings_an_entry_into_view_sends_it_whole() {
    let _guard = serial();
    let root = a_root("press");
    let service = DocumentRoot::new(&root).expect("open the root");
    open(&service);
    let nodes = service.open_for("someone", "d.os").expect("open");
    let path = overseer::addressing::name_path(&nodes, "t/drop").expect("the button");
    let change = service
        .command_for("someone", Some("d.os"), "run_overseer_event", &json!({ "node_path": path, "event_name": "click" }))
        .expect("the press was refused");
    assert!(change.to_string().contains("said long ago"), "the entry come into view was not sent whole: {}", change);
}
