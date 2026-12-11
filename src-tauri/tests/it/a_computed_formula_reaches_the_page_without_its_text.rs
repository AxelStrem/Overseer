//! A formula whose value is worked out goes to the page as `{"Formula": true}` beside its
//! `_computed_` value - see `Params::for_the_page` - and the page asks for its text with
//! `read_overseer_formula` when a person opens it to edit. One with no value beside it - an
//! action's - keeps its text, and nothing but the page's answers changes.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::json;
use std::path::PathBuf;

const SHOP: &str = r#"tab shop (label="Shop", mutable=true) {
    div (hidden=true) {
        div Item {
            string name = ""
            int price = 0
            int doubled = $(price * 2)
        }
    }

    list Items (entry=<Item>, key="name") {
        - {
            - name = "milk"
            - price = 3
        }
        - {
            - name = "bread"
            - price = 2
            - doubled = $(price * 3)
        }
    }

    int total (label="Total") = $(Items.sum(|x| x/price))

    button add (label="Add") {
        on click {
            set (path="../total") = $(../total + 1)
        }
    }

    button more (label="More") {
        on click {
            if (cond=$(../total > 1)) {
                unfold (path="../Extra")
            }
        }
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
    let root = std::env::temp_dir().join(format!("overseer_formulatext_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("shop.os"), SHOP).unwrap();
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

#[test]
fn a_computed_formula_is_sent_to_the_page_as_a_mark_and_its_value() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("open");
    let answer = documents
        .command_for("alice", Some("shop.os"), "parse_overseer_content", &json!({ "content": SHOP, "path": "shop.os" }))
        .expect("the open was refused");
    let total = find(&answer, "total").expect("the total");
    assert_eq!(total["parameters"]["value"], json!({ "Formula": true }));
    assert_eq!(total["parameters"]["_computed_value"], json!(5));

    // An action's formula has no value worked out beside it, and keeps its text - in a block
    // the page reads; one it does not goes without its actions at all.
    let text = answer.to_string();
    assert!(text.contains("../total > 1"), "the action's formula keeps its text");
    assert!(!text.contains("Items.sum"), "no computed formula's text is sent");
    assert!(!text.contains("price * 2"), "nor one an entry takes from its template");
}

#[test]
fn the_page_is_given_a_formulas_text_when_it_asks() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("asked");
    let ask = |args: serde_json::Value| {
        documents
            .command_for("alice", Some("shop.os"), "read_overseer_formula", &args)
            .expect("reading the formula was refused")
    };
    assert_eq!(
        ask(json!({ "path": "shop.os", "content": SHOP, "node_path": ["shop", "total"] })),
        json!("Items.sum(|x| x/price)")
    );
    // An entry's own formula, and one it takes from its template.
    assert_eq!(
        ask(json!({ "path": "shop.os", "content": SHOP, "node_path": ["shop", "Items", "[bread]", "doubled"] })),
        json!("price * 3")
    );
    assert_eq!(
        ask(json!({ "path": "shop.os", "content": SHOP, "node_path": ["shop", "Items", "[milk]", "doubled"] })),
        json!("price * 2")
    );
    // A value that is no formula, a node that is not there, and a text the server no longer knows.
    assert!(ask(json!({ "path": "shop.os", "content": SHOP, "node_path": ["shop", "Items", "[milk]", "price"] })).is_null());
    assert!(ask(json!({ "path": "shop.os", "content": SHOP, "node_path": ["shop", "nowhere"] })).is_null());
    assert!(ask(json!({ "path": "shop.os", "node_path": ["shop", "total"], "shown_version": "0000000000000000-1" })).is_null());
}

#[test]
fn off_the_page_a_formula_keeps_its_text() {
    let mut node = OverseerNode::new_with_type("int".to_string(), Some("total".to_string()));
    node.parameters.insert("value", OverseerValue::Formula("a + 1".into()));
    node.parameters.insert("_computed_value", OverseerValue::Integer(2));
    let plain = serde_json::to_value(&node).unwrap();
    assert_eq!(plain["parameters"]["value"], json!({ "Formula": "a + 1" }));
    let page = serde_json::to_value(ForThePage(&node)).unwrap();
    assert_eq!(page["parameters"]["value"], json!({ "Formula": true }));
    let FromThePage(read): FromThePage<OverseerNode> = serde_json::from_value(page).unwrap();
    assert_eq!(read.parameters.get("value"), Some(&OverseerValue::Formula("".into())));
}
