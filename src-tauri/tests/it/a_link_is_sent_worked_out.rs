//! A link's `$(...)` is worked out by the server and sent with the div.
//!
//! The page followed a link by reading each `$(...)` in it as a path, so a key such as
//! `$((../pick + 1) * 1)` - a formula, which the server reads - came out empty, and the div showed a
//! preview with no key. The server works the link out as it works out every formula, and the
//! page follows what it was sent.

use crate::common::shared;
use overseer::app_api;
use overseer::delta::DocumentChange;
use overseer::types::{OverseerNode, OverseerValue};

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

fn link_of(nodes: &[OverseerNode]) -> Option<OverseerValue> {
    find(nodes, "Shown").expect("no Shown div").parameters.get("_computed_link").cloned()
}

fn said(link: &str) -> Option<OverseerValue> {
    Some(OverseerValue::String(link.to_string()))
}

fn days() -> String {
    "tab t (label=\"T\", mutable=true) {\n\
     \x20   div (hidden=true) {\n\
     \x20       div Day {\n\
     \x20           int day (label=\"\") = 0\n\
     \x20       }\n\
     \x20   }\n\
     \x20   list Days (entry=<Day>, key=\"day\") {\n\
     \x20       - {\n\
     \x20           - day = 3\n\
     \x20       }\n\
     \x20   }\n\
     \x20   div Selected {\n\
     \x20       int pick (label=\"\", mutable=\"guarded\") = 2\n\
     \x20       div Shown (link=\"/t/Days[key=$((../pick + 1) * 1)]\") {}\n\
     \x20   }\n\
     }\n"
        .to_string()
}

#[test]
fn a_formula_in_a_link_is_sent_worked_out() {
    let _shared = shared();
    let nodes = app_api::load_document(days()).expect("load");
    assert_eq!(link_of(&nodes), said("/t/Days[key=3]"));
}

#[test]
fn a_change_of_what_the_link_reads_sends_it_again() {
    let _shared = shared();
    app_api::load_document(days()).expect("load");
    let mut values = std::collections::HashMap::new();
    values.insert("t/Selected/pick".to_string(), OverseerValue::Integer(6));
    let update = app_api::resolve_selective_update(days(), vec!["t/Selected/pick".to_string()], Some(values))
        .expect("resolve");
    let changes = update.changes.expect("the edit was answered with a whole document");
    let sent = changes.iter().find_map(|change| match change {
        DocumentChange::Parameters { address, parameters, .. } if address.ends_with("Shown") => {
            parameters.get("_computed_link").cloned()
        }
        _ => None,
    });
    assert_eq!(sent, said("/t/Days[key=7]"), "the link's new text was not among the changes: {changes:?}");
}

#[test]
fn a_link_without_a_formula_is_sent_as_it_is_written() {
    let _shared = shared();
    let text = days().replace("$((../pick + 1) * 1)", "3");
    let nodes = app_api::load_document(text).expect("load");
    assert_eq!(link_of(&nodes), None);
}

#[test]
fn a_worked_out_link_is_never_saved() {
    let _shared = shared();
    let text = days();
    let nodes = app_api::load_document(text.clone()).expect("load");
    let saved = overseer::file_ops::OverseerFileHandler::serialize_nodes(&nodes).expect("save");
    assert_eq!(saved, text);
}
