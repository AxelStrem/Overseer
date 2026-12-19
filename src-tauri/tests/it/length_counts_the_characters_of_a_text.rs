//! `length(x)` is the number of characters of a value's text: how long a comment is, so a
//! project can chart how much was written on each task.
//!
//! Characters, not bytes, so a comment in Cyrillic counts as one in Latin letters does; an empty
//! or missing value is 0, so a sum over comments where some have no body still adds up.

use crate::common::shared;
use overseer::app_api;
use overseer::types::*;

const DOCUMENT: &str = r#"div (hidden=true) {
    div Comment {
        text body = ""
    }
}

tab t (label="T") {
    string word = "stage"
    string cyrillic = "привет"
    string blank = ""
    text note = "two
lines"

    list Comments (entry=<Comment>) {
        - {
            - body = "abc"
        }
        - { }
        - {
            - body = "добрый день"
        }
    }

    div Out {
        int of_word = $(length(../../word))
        int of_cyrillic = $(length(../../cyrillic))
        int of_blank = $(length(../../blank))
        int of_text = $(length(../../note))
        int of_number = $(length(1234))
        int of_comments = $(../../Comments.sum(|c| length(c/body)))
    }
}
"#;

fn value(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    let tab = nodes.iter().find(|n| n.name == "t").expect("the tab");
    let out = tab.children.iter().find(|c| c.name == "Out").expect("Out");
    let field = out.children.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {}", name));
    field.parameters.get("_computed_value").cloned()
}

fn int(n: i64) -> Option<OverseerValue> {
    Some(OverseerValue::Integer(n))
}

#[test]
fn a_strings_length_is_its_characters() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(value(&nodes, "of_word"), int(5));
    assert_eq!(value(&nodes, "of_cyrillic"), int(6));
    assert_eq!(value(&nodes, "of_number"), int(4));
}

#[test]
fn an_empty_value_has_length_zero() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(value(&nodes, "of_blank"), int(0));
}

#[test]
fn a_texts_length_counts_its_line_breaks() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(value(&nodes, "of_text"), int(9));
}

#[test]
fn lengths_sum_over_a_lists_entries() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(value(&nodes, "of_comments"), int(3 + 0 + 11));
}
