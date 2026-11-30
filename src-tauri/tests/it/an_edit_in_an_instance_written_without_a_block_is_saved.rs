//! An instance written without a block of its own, `<Card> c`, is given one when something is
//! set in it, and what was set is in it - inside an unnamed div of the template too, which the
//! instance writes as its own `- name = value`, since an address does not name the div either.

use crate::common::serial;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::types::*;

const DOC: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Card {
            int a = 1
            div (layout="horizontal") {
                int b = 2
            }
        }
    }
    <Card> c
    button set_a {
        on click {
            set (path="../c/a") = 9
        }
    }
}
"#;

fn with_block(lines: &str) -> String {
    DOC.replace("    <Card> c\n", &format!("    <Card> c {{\n{lines}    }}\n"))
}

fn edited_from_the_page(address: &str, value: i64) -> Vec<OverseerNode> {
    let mut changed = std::collections::HashMap::new();
    changed.insert(address.to_string(), OverseerValue::Integer(value));
    app_api::resolve_selective(DOC.to_string(), vec![address.to_string()], Some(changed))
        .expect("the edit")
}

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    overseer::addressing::find(nodes, address)?.parameters.get("value").cloned()
}

#[test]
fn an_unedited_instance_saves_as_it_was_written() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), DOC);
}

#[test]
fn a_field_of_the_instance_set_from_the_page_is_saved_in_a_block_of_its_own() {
    let _guard = serial();
    let saved = FileOperations::serialize_nodes(&edited_from_the_page("t/c/a", 5)).unwrap();
    assert_eq!(saved, with_block("        - a = 5\n"));
}

#[test]
fn a_field_in_an_unnamed_div_set_from_the_page_is_saved_as_the_instances_own() {
    let _guard = serial();
    let saved = FileOperations::serialize_nodes(&edited_from_the_page("t/c/b", 5)).unwrap();
    assert_eq!(saved, with_block("        - b = 5\n"));
    let reread = app_api::load_document(saved.clone()).unwrap();
    assert_eq!(value_at(&reread, "t/c/b"), Some(OverseerValue::Integer(5)));
    assert_eq!(FileOperations::serialize_nodes(&reread).unwrap(), saved);
}

#[test]
fn a_field_set_by_a_press_is_saved_and_the_next_node_keeps_its_indent() {
    let _guard = serial();
    let mut nodes = app_api::load_document(DOC.to_string()).unwrap();
    app_api::execute_event(&mut nodes, &["t".to_string(), "set_a".to_string()], "click").unwrap();
    let saved = FileOperations::serialize_nodes(&nodes).unwrap();
    assert_eq!(saved, with_block("        - a = 9\n"));
}
