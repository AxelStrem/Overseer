//! An `on` block goes to the page whole only when the page reads its actions: a fold, a
//! narrowing, a call or an old handler's button somewhere in it. Any other is sent with its
//! name and parameters alone - the page asks only whether it is there, and the server runs it.
//! Nothing but the page's answers changes.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::json;
use std::path::PathBuf;

const BOARD: &str = r#"tab board (label="Board", mutable=true) {
    int count (label="Count") = 0

    string note (label="Note") = "" {
        on change {
            inc (path="../count") = 1
        }
    }

    button add (label="Add") {
        on click {
            set (path="../count") = $(../count + 1)
        }
    }

    button show (label="Show") {
        on click {
            toggle_fold (path="../More")
        }
    }

    button maybe (label="Maybe") {
        on click {
            if (cond=$(../count > 0)) {
                unfold (path="../More")
            }
        }
    }

    button notes (label="Notes") {
        on click {
            call (name="open") {
                string path = "notes.os"
            }
        }
    }

    div More (foldable=true, folded=true) {
        string said = "more"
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
    let root = std::env::temp_dir().join(format!("overseer_wireactions_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("board.os"), BOARD).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn find<'a>(value: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
    if value.get("name").and_then(|n| n.as_str()) == Some(name) {
        return Some(value);
    }
    let children = value.get("children").and_then(|c| c.as_array()).or_else(|| value.as_array())?;
    children.iter().find_map(|child| find(child, name))
}

/// The `on` block of the named node, as the page is sent it.
fn handler<'a>(answer: &'a serde_json::Value, node: &str) -> &'a serde_json::Value {
    let node = find(answer, node).unwrap_or_else(|| panic!("no {node} in the answer"));
    node["children"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["node_type"] == "on"))
        .unwrap_or_else(|| panic!("{} lost its on block", node["name"]))
}

fn actions(handler: &serde_json::Value) -> Vec<&str> {
    handler
        .get("children")
        .and_then(|c| c.as_array())
        .map(|c| c.iter().filter_map(|a| a["node_type"].as_str()).collect())
        .unwrap_or_default()
}

#[test]
fn an_action_the_server_runs_reaches_the_page_as_its_event_alone() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("open");
    let answer = documents
        .command_for("alice", Some("board.os"), "parse_overseer_content", &json!({ "content": BOARD, "path": "board.os" }))
        .expect("the open was refused");

    let click = handler(&answer, "add");
    assert_eq!(click["name"], "click");
    assert!(click.get("children").is_none(), "a set is sent: {click}");
    let change = handler(&answer, "note");
    assert_eq!(change["name"], "change");
    assert!(change.get("children").is_none(), "an inc is sent: {change}");
    assert!(!answer.to_string().contains("../count + 1"), "the set's formula is sent");

    // What the page works out or opens itself keeps its actions.
    assert_eq!(actions(handler(&answer, "show")), ["toggle_fold"]);
    assert_eq!(actions(handler(&answer, "maybe")), ["if"]);
    assert_eq!(actions(handler(&answer, "notes")), ["call"]);
    assert!(answer.to_string().contains("notes.os"), "the call's document is not sent");
}

#[test]
fn a_press_sent_without_its_actions_is_still_run_by_the_server() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("press");
    let answer = documents
        .command_for(
            "alice",
            Some("board.os"),
            "execute_overseer_event_with_text",
            &json!({ "path": "board.os", "content": BOARD, "node_path": ["board", "add"], "event_name": "click" }),
        )
        .expect("the press was refused");
    let text = answer["text"].as_str().expect("the press wrote no text");
    assert!(text.contains("int count (label=\"Count\") = 1"), "the press did not count: {text}");
}

#[test]
fn off_the_page_an_on_block_keeps_its_actions() {
    let mut set = OverseerNode::new_with_type("set".to_string(), None);
    set.parameters.insert("path", OverseerValue::String("../count".into()));
    let mut on = OverseerNode::new_with_type("on".to_string(), Some("click".to_string()));
    on.children.push(set);
    let plain = serde_json::to_value(&on).unwrap();
    assert_eq!(plain["children"][0]["node_type"], "set");
    let page = serde_json::to_value(ForThePage(&on)).unwrap();
    assert!(page.get("children").is_none(), "the page was sent the set: {page}");
    assert_eq!(page["name"], "click");
}
