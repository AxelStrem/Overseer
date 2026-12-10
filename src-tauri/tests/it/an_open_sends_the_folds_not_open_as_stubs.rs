//! An open sends a div folded away as a stub unless the page names it, and the page reads it whole
//! when it is unfolded - see `tab_stubs`. A tracker folds every item's conversation away, which
//! was most of what its open sent.
//!
//! A box narrowing a list by a field folded away asks what the stubs hold instead, in one request.

use crate::common::serialised;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::{json, Value};

const TRACKER: &str = r##"div project (mutable=true) {
    div (hidden=true) {
        div Comment {
            string author = ""
            text body = ""
        }
        div Item {
            string handle = ""
            div Talk (foldable=true, folded=true) {
                list Comments (entry=<Comment>) {
                }
            }
            div Open (foldable=true, folded=$(handle == "two")) {
                string note = "open by the document"
            }
            div Menu (foldable=true, folded=true, float=true) {
                string choice = "a picker"
            }
        }
    }
    textbox find (narrows="/project/Items", by="handle, Comments") = ""
    list Items (entry=<Item>, key="handle") {
        - {
            - handle = "one"
            - Talk {
                - Comments {
                    - {
                        - author = "ann"
                        - body = "the parser drops a quote"
                    }
                    - {
                        - author = "bob"
                        - body = "fixed in the writer"
                    }
                }
            }
        }
        - {
            - handle = "two"
        }
    }
    div About (foldable=true, folded=true) {
        on load {
        }
        string help = "read me"
    }
}
"##;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_folds_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    std::fs::write(root.join("t.os"), TRACKER).expect("write");
    overseer::viewstate::forget_all();
    root
}

fn ask(service: &DocumentRoot, command: &str, args: Value) -> Value {
    service.command_for("alice", Some("t.os"), command, &args).expect("the request was refused")
}

fn open(service: &DocumentRoot, whole: Value) -> Vec<OverseerNode> {
    let answer = ask(service, "parse_overseer_content", json!({ "content": TRACKER, "path": "t.os", "whole_tabs": whole }));
    serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("the open answers a document")
}

fn child<'a>(node: &'a OverseerNode, name: &str) -> &'a OverseerNode {
    node.children
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("{} holds no {}", node.name, name))
}

fn top(nodes: &[OverseerNode]) -> &OverseerNode {
    nodes.iter().find(|n| n.name == "project").expect("the project")
}

/// The items, by their place in the list, and the list's own place in the project.
fn items(nodes: &[OverseerNode]) -> (usize, &OverseerNode) {
    let project = top(nodes);
    let at = project.children.iter().position(|c| c.name == "Items").expect("the list");
    (at, &project.children[at])
}

fn stubbed(node: &OverseerNode) -> bool {
    matches!(node.parameters.get("_stub"), Some(OverseerValue::Boolean(true)))
}

fn index_of(node: &OverseerNode, name: &str) -> usize {
    node.children.iter().position(|c| c.name == name).expect("the child")
}

#[test]
fn an_open_sends_a_folded_div_as_a_stub_with_its_header_and_its_on_children() {
    serialised(|| {
        let root = a_root("stubs");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let (_, list) = items(&nodes);
        let one = &list.children[0];
        let talk = child(one, "Talk");
        assert!(stubbed(talk), "a folded conversation was sent whole");
        assert!(talk.children.iter().all(|c| c.name != "Comments"), "a stub held what it folds away");
        assert!(talk.parameters.get("foldable").is_some(), "a stub lost what its header is drawn from");

        let about = child(top(&nodes), "About");
        assert!(stubbed(about));
        assert!(about.children.iter().any(|c| c.node_type == "on" && c.name == "load"), "a stub lost its on children");
        assert!(about.children.iter().all(|c| c.name != "help"));
    })
}

#[test]
fn a_fold_the_document_opens_and_a_floating_one_are_sent_whole() {
    serialised(|| {
        let root = a_root("whole");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let (_, list) = items(&nodes);
        let one = &list.children[0];
        let two = &list.children[1];
        assert!(!stubbed(child(one, "Open")), "a fold whose `folded` works out false was stubbed");
        assert!(stubbed(child(two, "Open")), "a fold whose `folded` works out true was sent whole");
        assert!(!stubbed(child(one, "Menu")), "a floating fold was stubbed");
        // An entry itself is never a stub, whatever it is made of.
        assert!(list.children.iter().all(|entry| !stubbed(entry)));
    })
}

#[test]
fn an_open_sends_whole_the_folds_it_names() {
    serialised(|| {
        let root = a_root("named");
        let service = DocumentRoot::new(&root).expect("open the root");
        let first = open(&service, json!([]));
        let (at, list) = items(&first);
        let talk = index_of(&list.children[0], "Talk");
        let project = first.iter().position(|n| n.name == "project").expect("the project");
        let nodes = open(&service, json!([[project, at, 0, talk]]));
        let (_, list) = items(&nodes);
        let talk = child(&list.children[0], "Talk");
        assert!(!stubbed(talk));
        assert_eq!(child(talk, "Comments").children.len(), 2);
        assert!(stubbed(child(top(&nodes), "About")), "a fold not named was sent whole");
    })
}

#[test]
fn a_fold_sent_as_a_stub_is_read_whole_from_the_text_the_page_holds() {
    serialised(|| {
        let root = a_root("read");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let (at, list) = items(&nodes);
        let talk = index_of(&list.children[0], "Talk");
        let project = nodes.iter().position(|n| n.name == "project").expect("the project");
        let version = overseer::app_api::version_of(TRACKER);
        let answer = ask(
            &service,
            "read_overseer_tab",
            json!({ "path": "t.os", "tab": [project, at, 0, talk], "shown_version": version }),
        );
        let read: OverseerNode = serde_json::from_value::<overseer::types::FromThePage<_>>(answer).map(|p| p.0).expect("the answer is the fold");
        assert_eq!(read.name, "Talk");
        assert!(!stubbed(&read));
        assert_eq!(child(&read, "Comments").children.len(), 2);

        // Nothing where neither a tab nor a fold stands.
        let none = ask(
            &service,
            "read_overseer_tab",
            json!({ "path": "t.os", "tab": [project, at, 0, 0], "shown_version": version }),
        );
        assert_eq!(none, Value::Null);
    })
}

#[test]
fn a_box_narrowing_by_a_field_folded_away_is_told_what_the_stubs_hold() {
    serialised(|| {
        let root = a_root("texts");
        let service = DocumentRoot::new(&root).expect("open the root");
        let nodes = open(&service, json!([]));
        let (at, list) = items(&nodes);
        let project = nodes.iter().position(|n| n.name == "project").expect("the project");
        let one = [project, at, 0, index_of(&list.children[0], "Talk")];
        let two = [project, at, 1, index_of(&list.children[1], "Talk")];
        let version = overseer::app_api::version_of(TRACKER);
        let answer = ask(
            &service,
            "read_overseer_stub_texts",
            json!({ "path": "t.os", "stubs": [one, two, [project, 0]], "names": ["Comments", "nowhere"], "shown_version": version }),
        );
        let said = answer.as_array().expect("one answer for each stub");
        assert_eq!(said.len(), 3);
        let held: Vec<String> = serde_json::from_value(said[0]["Comments"].clone()).expect("the texts of the comments");
        assert!(held.iter().any(|t| t == "the parser drops a quote"), "{:?}", held);
        assert!(held.iter().any(|t| t == "bob"), "{:?}", held);
        assert!(said[0].get("nowhere").is_none(), "a name with no field was answered");
        assert_eq!(said[1]["Comments"], json!([]), "an empty conversation holds nothing");
        assert_eq!(said[2], Value::Null, "something not a fold was read");

        // A version the server does not know is answered with nothing, for the page to send its text.
        let unknown = ask(
            &service,
            "read_overseer_stub_texts",
            json!({ "path": "t.os", "stubs": [one], "names": ["Comments"], "shown_version": "0000000000000000-1" }),
        );
        assert_eq!(unknown, Value::Null);
    })
}
