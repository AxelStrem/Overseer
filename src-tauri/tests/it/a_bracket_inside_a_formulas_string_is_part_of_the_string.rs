//! A `(` or `)` inside a quoted string in a formula belongs to the string, not to the formula.
//!
//! The parser found the end of `$( ... )` by counting brackets with no notion of strings, so
//! `$("a)" + "b")` ended at the `)` inside `"a)"`: the formula read `"a`, and the rest of the line
//! was left over. A link's `$(...)` was counted the same way. Both now skip strings as the
//! formula's own lexer reads them - from `"` to the next `"` not escaped with `\`.

use crate::common::shared;
use overseer::app_api;
use overseer::types::{OverseerNode, OverseerValue};

const DOCUMENT: &str = "tab t (label=\"T\") {\n    string closing = $(\"a)\" + \"b\")\n    string opening = $(\"(\" + \"c\")\n    string both = $((\"x(\" + \")y\"))\n}\n";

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
fn a_formula_holding_a_bracket_in_a_string_reads_whole() {
    let (_rest, nodes) = overseer::parser::parse_document(DOCUMENT).expect("parse");
    assert_eq!(
        find(&nodes, "closing").expect("closing").parameters.get("value").cloned(),
        Some(OverseerValue::Formula("\"a)\" + \"b\"".into()))
    );
    assert_eq!(
        find(&nodes, "opening").expect("opening").parameters.get("value").cloned(),
        Some(OverseerValue::Formula("\"(\" + \"c\"".into()))
    );
    assert_eq!(
        find(&nodes, "both").expect("both").parameters.get("value").cloned(),
        Some(OverseerValue::Formula("(\"x(\" + \")y\")".into()))
    );
}

#[test]
fn a_formula_holding_a_bracket_in_a_string_evaluates() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(computed(&nodes, "closing"), text("a)b"));
    assert_eq!(computed(&nodes, "opening"), text("(c"));
    assert_eq!(computed(&nodes, "both"), text("x()y"));
}

#[test]
fn a_formula_holding_a_bracket_in_a_string_is_written_back_unchanged() {
    let _shared = shared();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    let saved = overseer::file_ops::FileOperations::serialize_nodes(&nodes).expect("save");
    assert_eq!(saved, DOCUMENT);
}

#[test]
fn a_link_holding_a_bracket_in_a_string_is_worked_out_whole() {
    let _shared = shared();
    let document = "tab t (label=\"T\") {\n    div (hidden=true) {\n        div Day {\n            int day (label=\"\") = 0\n        }\n    }\n    list Days (entry=<Day>, key=\"day\") {\n        - {\n            - day = 3\n        }\n    }\n    div Selected {\n        int pick (label=\"\") = 2\n        div Shown (link=\"/t/Days[key=$(../pick + (\\\"a)\\\" == \\\"b\\\" ? 0 : 1))]\") {}\n    }\n}\n";
    let nodes = app_api::load_document(document.to_string()).expect("open");
    assert_eq!(
        find(&nodes, "Shown").expect("Shown").parameters.get("_computed_link").cloned(),
        text("/t/Days[key=3]")
    );
}
