//! `quoted(x)`: a value as a string literal, so a document can compose another document's text
//! from what a person typed - a project's name, a title - without a quote or a line break in it
//! breaking the text it is written into.

use crate::common::shared;
use overseer::app_api;
use overseer::types::*;

const DOCUMENT: &str = r#"tab t (label="T") {
    string typed = "say \"hi\" to C:\\ now\nand\tthen"
    string blank = ""
    int seven = 7

    div Out {
        string typed = $(quoted(../../typed))
        string blank = $(quoted(../../blank))
        string seven = $(quoted(../../seven))
    }
}
"#;

fn field<'a>(nodes: &'a [OverseerNode], name: &str) -> &'a OverseerNode {
    let tab = nodes.iter().find(|n| n.name == "t").expect("the tab");
    tab.children.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {}", name))
}

fn quoted(nodes: &[OverseerNode], name: &str) -> String {
    let out = field(nodes, "Out");
    let value = out.children.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {}", name));
    match value.parameters.get("_computed_value") {
        Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("{} is {:?}", name, other),
    }
}

/// What a document written with the literal as a field's value reads that field as.
fn read_back(literal: &str) -> Option<OverseerValue> {
    let text = format!("tab t (label=\"T\") {{\n    string got = {}\n}}\n", literal);
    let nodes = app_api::load_document(text).expect("the composed document parses");
    field(&nodes, "got").parameters.get("value").cloned()
}

#[test]
fn quoted_text_holding_quotes_backslashes_and_line_breaks_reads_back_as_itself() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    let typed = field(&nodes, "typed").parameters.get("value").cloned();
    assert_eq!(typed, Some(OverseerValue::String("say \"hi\" to C:\\ now\nand\tthen".to_string())));
    let literal = quoted(&nodes, "typed");
    assert!(!literal.contains('\n'), "the literal keeps to one line: {}", literal);
    assert_eq!(read_back(&literal), typed);
}

#[test]
fn quoted_nothing_is_an_empty_string_and_a_number_is_its_text() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(quoted(&nodes, "blank"), "\"\"");
    assert_eq!(quoted(&nodes, "seven"), "\"7\"");
}
