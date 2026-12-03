//! A string inside a formula takes the escapes a document's strings do: `\"`, `\\`, `\n`, `\t`
//! and `\r`, and an escape nobody defined keeps both of its characters.
//!
//! A formula's string ran from one `"` to the next with no escapes, so `"\n"` was a backslash and
//! an `n`, and a formula could not hold a quote at all. Every scanner that skips a formula's
//! strings - where a formula ends, the braces of a list entry, the reads of a context - reads an
//! escaped quote the same way, so it never ends a string early.

use crate::common::shared;
use overseer::app_api;
use overseer::types::{OverseerNode, OverseerValue};

const DOCUMENT: &str = r#"tab t (label="T") {
    string broken = $("a\nb")
    string quoted = $("say \"hi\"")
    string slash = $("a\\b")
    string tabbed = $("a\tb")
    string path = $("C:\Users")
    string closing = $("\")" + "b")
    div (hidden=true) {
        div Note {
            string text (label="") = ""
        }
    }
    list Notes (entry=<Note>) {
        - {
            - text = $("{ \"}\" " + "x")
        }
        - {
            - text = "plain"
        }
    }
}
"#;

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

fn computed(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    find(nodes, name).unwrap_or_else(|| panic!("no {name}")).parameters.get("_computed_value").cloned()
}

fn text(s: &str) -> Option<OverseerValue> {
    Some(OverseerValue::String(s.to_string()))
}

#[test]
fn a_formulas_string_reads_the_five_escapes() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(computed(&nodes, "broken"), text("a\nb"));
    assert_eq!(computed(&nodes, "quoted"), text("say \"hi\""));
    assert_eq!(computed(&nodes, "slash"), text("a\\b"));
    assert_eq!(computed(&nodes, "tabbed"), text("a\tb"));
}

#[test]
fn an_escape_nobody_defined_keeps_its_backslash() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(computed(&nodes, "path"), text("C:\\Users"));
}

#[test]
fn an_escaped_quote_does_not_end_the_formula() {
    let (_rest, nodes) = overseer::parser::parse_document(DOCUMENT).expect("parse");
    assert_eq!(
        find(&nodes, "closing").expect("closing").parameters.get("value").cloned(),
        Some(OverseerValue::Formula(r#""\")" + "b""#.into()))
    );
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(computed(&nodes, "closing"), text("\")b"));
}

#[test]
fn an_entry_holding_an_escaped_quote_and_a_brace_in_a_formula_reads_whole() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    let notes = find(&nodes, "Notes").expect("Notes");
    assert_eq!(notes.children.len(), 2);
    let first = notes.children[0].children.iter().find(|c| c.name == "text").expect("text");
    assert_eq!(first.parameters.get("_computed_value").cloned(), text("{ \"}\" x"));
}

#[test]
fn a_document_with_escapes_in_its_formulas_is_written_back_unchanged() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    let saved = overseer::file_ops::FileOperations::serialize_nodes(&nodes).expect("save");
    assert_eq!(saved, DOCUMENT);
}
