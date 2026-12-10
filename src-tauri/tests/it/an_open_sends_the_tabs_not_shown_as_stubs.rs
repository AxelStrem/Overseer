//! An open sends the tabs a page is not showing as stubs, and the page reads one whole when it is
//! shown - see `tab_stubs`.
//!
//! A stub keeps what the page reads of a tab it does not draw: its parameters, for its header, its
//! `on` children, and the lists a vocabulary names, their entries given as chip records. What is
//! kept for the viewer stays whole, so formulas across tabs and a write's changes are as before.

use crate::common::serialised;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::{json, Value};

const PROJECT: &str = r##"tab project (label="P", mutable=true) {
    context vocabulary {
        - items = "/project/Items, /project/History"
    }
    div (hidden=true) {
        div Item {
            string handle (label="") = ""
            string title (label="") = ""
            string color (label="") = "#123456"
        }
    }
    tab (label="Open") {
        int closed (label="Closed") = $(History.count())
        list Items (entry=<Item>, key="handle") {
            - {
                - handle = "open-one"
                - title = "Still to do"
            }
        }
    }
    tab (label="Closed") {
        on load {
        }
        div (layout="horizontal") {
            list History (entry=<Item>, key="handle") {
                - {
                    - handle = "done-one"
                    - title = "Done long ago"
                    - color = "#abcdef"
                }
                - {
                    - handle = "done-two"
                    - title = "Done yesterday"
                }
            }
        }
        string note (label="Note") = "only here"
    }
    tab (label="Stats", hidden=true) {
        int count (label="") = 1
    }
}
"##;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_stubs_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    std::fs::write(root.join("p.os"), PROJECT).expect("write");
    overseer::viewstate::forget_all();
    root
}

fn open(service: &DocumentRoot, whole: Value) -> Vec<OverseerNode> {
    let answer = service
        .command_for(
            "alice",
            Some("p.os"),
            "parse_overseer_content",
            &json!({ "content": PROJECT, "path": "p.os", "whole_tabs": whole }),
        )
        .expect("the open was refused");
    serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("the open answers a document")
}

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    for n in nodes {
        if n.name == name {
            return Some(n);
        }
        if let Some(f) = find(&n.children, name) {
            return Some(f);
        }
    }
    None
}

fn tabs(nodes: &[OverseerNode]) -> Vec<&OverseerNode> {
    nodes[0].children.iter().filter(|c| c.node_type == "tab").collect()
}

fn stubbed(node: &OverseerNode) -> bool {
    matches!(node.parameters.get("_stub"), Some(OverseerValue::Boolean(true)))
}

fn label(node: &OverseerNode) -> String {
    match node.parameters.get("label") {
        Some(OverseerValue::String(s)) => s.clone(),
        _ => String::new(),
    }
}

#[test]
fn an_open_naming_no_tab_sends_the_first_shown_whole_and_the_rest_as_stubs() {
    serialised(|| {
        let root = a_root("first");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let tabs = tabs(&nodes);
        assert_eq!(tabs.iter().map(|t| stubbed(t)).collect::<Vec<_>>(), vec![false, true, true]);
        assert_eq!(tabs.iter().map(|t| label(t)).collect::<Vec<_>>(), vec!["Open", "Closed", "Stats"]);
        assert!(find(&nodes, "note").is_none(), "a stub held what its tab holds");
        // Worked out across tabs as before: the count in Open reads History in Closed.
        let closed = find(&nodes, "closed").expect("Open is whole");
        assert_eq!(closed.parameters.get("_computed_value"), Some(&OverseerValue::Integer(2)));
    })
}

#[test]
fn an_open_sends_whole_the_tab_it_names() {
    serialised(|| {
        let root = a_root("named");
        let service = DocumentRoot::new(&root).expect("open the root");
        let index = nodes_index_of_closed();
        let nodes = open(&service, json!([[0, index]]));
        let tabs = tabs(&nodes);
        assert_eq!(tabs.iter().map(|t| stubbed(t)).collect::<Vec<_>>(), vec![true, false, true]);
        assert!(find(&nodes, "note").is_some());
        assert!(find(&nodes, "closed").is_none(), "Open was sent whole though not named");
    })
}

#[test]
fn an_open_that_names_no_tabs_sends_them_all() {
    serialised(|| {
        let root = a_root("all");
        let service = DocumentRoot::new(&root).expect("open the root");
        let answer = service
            .command_for("alice", Some("p.os"), "parse_overseer_content", &json!({ "content": PROJECT, "path": "p.os" }))
            .expect("the open was refused");
        let nodes: Vec<OverseerNode> = serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("a document");
        assert!(tabs(&nodes).iter().all(|t| !stubbed(t)));
    })
}

#[test]
fn a_stub_keeps_its_on_children_and_the_chips_of_the_lists_a_vocabulary_names() {
    serialised(|| {
        let root = a_root("chips");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let closed = tabs(&nodes)[1];
        assert!(closed.children.iter().any(|c| c.node_type == "on" && c.name == "load"));
        let history = find(&closed.children, "History").expect("the list a vocabulary names is kept");
        assert!(history.children.is_empty(), "a stub's list held its entries");
        let records: Vec<Value> = match history.parameters.get("_parts_vocabulary") {
            Some(OverseerValue::String(said)) => serde_json::from_str(said).expect("records are JSON"),
            other => panic!("no records: {:?}", other),
        };
        let one = records.iter().find(|r| r["key"] == "done-one").expect("done-one has a record");
        assert_eq!(one["title"], "Done long ago");
        assert_eq!(one["color"], "#abcdef");
        let two = records.iter().find(|r| r["key"] == "done-two").expect("done-two has a record");
        assert_eq!(two["color"], "#123456", "a record lacks what the template gives");
    })
}

#[test]
fn a_tab_sent_as_a_stub_is_read_whole_from_the_text_the_page_holds() {
    serialised(|| {
        let root = a_root("read");
        let service = DocumentRoot::new(&root).expect("open the root");
        let index = nodes_index_of_closed();
        let version = overseer::app_api::version_of(PROJECT);
        let answer = service
            .command_for(
                "alice",
                Some("p.os"),
                "read_overseer_tab",
                &json!({ "path": "p.os", "tab": [0, index], "shown_version": version }),
            )
            .expect("reading the tab was refused");
        let tab: OverseerNode = serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("the answer is the tab");
        assert_eq!(label(&tab), "Closed");
        assert!(!stubbed(&tab));
        let history = find(&tab.children, "History").expect("History is in it");
        assert_eq!(history.children.len(), 2);
        assert!(find(&tab.children, "note").is_some());

        // A version the server does not know is answered with nothing, for the page to catch up.
        let unknown = service
            .command_for(
                "alice",
                Some("p.os"),
                "read_overseer_tab",
                &json!({ "path": "p.os", "tab": [0, index], "shown_version": "0000000000000000-1" }),
            )
            .expect("reading the tab was refused");
        assert_eq!(unknown, Value::Null);
        // Nor anything where no tab stands.
        let none = service
            .command_for(
                "alice",
                Some("p.os"),
                "read_overseer_tab",
                &json!({ "path": "p.os", "tab": [0, 0], "shown_version": version }),
            )
            .expect("reading the tab was refused");
        assert_eq!(none, Value::Null);
    })
}

#[test]
fn showing_more_keeps_the_tabs_the_page_holds_whole() {
    serialised(|| {
        let root = a_root("more");
        let service = DocumentRoot::new(&root).expect("open the root");
        let index = nodes_index_of_closed();
        let answer = service
            .command_for(
                "alice",
                Some("p.os"),
                "show_more_of_overseer_list",
                &json!({ "path": "p.os", "list_path": ["project", "History"], "whole_tabs": [[0, index]] }),
            )
            .expect("showing more was refused");
        let nodes: Vec<OverseerNode> = serde_json::from_value::<overseer::types::FromThePage<_>>(answer["nodes"].clone()).map(|p| p.0).expect("a document");
        assert_eq!(tabs(&nodes).iter().map(|t| stubbed(t)).collect::<Vec<_>>(), vec![true, false, true]);
    })
}

/// Where the Closed tab stands among the project's children, counted from the whole document.
fn nodes_index_of_closed() -> usize {
    let nodes = overseer::app_api::load_document(PROJECT.to_string()).expect("resolve");
    nodes[0]
        .children
        .iter()
        .position(|c| c.node_type == "tab" && label(c) == "Closed")
        .expect("a Closed tab")
}
