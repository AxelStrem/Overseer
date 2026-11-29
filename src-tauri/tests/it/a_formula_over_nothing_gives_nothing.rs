//! A formula over nothing gives an empty value, and the methods do what the specification says.
//!
//! `first()` of an empty list, `max()`, `min()` and `avg()` of nothing, a list that is not there
//! and a `map` lambda that fails each gave the text `"null"`, so `"x" + Items.first()` read
//! `"xnull"` where an empty field joins as nothing. `count(|x| ...)` ignored its lambda and gave
//! the whole length; `.first("")/title` lost its default on an empty list; `name#1` could not be
//! written in a formula path; and `files(pattern)`, which the specification never had, was a
//! stub that gave an empty list.

use crate::common::shared;
use overseer::app_api;
use overseer::types::*;

const DOCUMENT: &str = r#"div (hidden=true) {
    div Item {
        string title = ""
        int size = 0
    }
}

tab t (label="T") {
    list Empty (entry=<Item>, key="title") {
    }
    list Full (entry=<Item>, key="title") {
        - {
            - title = "one"
            - size = 1
        }
        - {
            - title = "two"
            - size = 2
        }
    }
    list Numbers (entry=int) {
    }
    string note = "first"
    string note = "second"

    div Out {
        string first_of_none = $("x" + ../../Empty.map(|i| i/title).first())
        string max_of_none = $("x" + ../../Numbers.max())
        string min_of_none = $("x" + ../../Numbers.min())
        string avg_of_none = $("x" + ../../Numbers.avg())
        string avg_by_of_none = $("x" + ../../Empty.avg(|i| i/size))
        string missing_list = $("x" + ../../Nowhere.map(|i| i/title).first())
        string failing_map = $("x" + ../../Full.map(|i| i/size / "a").first())
        int counted = $(../../Full.count())
        string counted_by = $(../../Full.count(|i| i/size > 1))
        string default_through_path = $("x" + ../../Empty.first("y")/title)
        string first_through_path = $(../../Full.first("y")/title)
        string second_note = $(../../note#1)
        string first_note = $(../../note)
        string files_gone = $(files("*.os").count())
    }
}
"#;

fn value<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerValue> {
    let tab = nodes.iter().find(|n| n.name == "t").expect("the tab");
    let out = tab.children.iter().find(|c| c.name == "Out").expect("Out");
    let field = out.children.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {}", name));
    field.parameters.get("_computed_value")
}

fn text(s: &str) -> Option<OverseerValue> {
    Some(OverseerValue::String(s.to_string()))
}

fn open() -> Vec<OverseerNode> {
    app_api::load_document(DOCUMENT.to_string()).expect("open")
}

#[test]
fn the_first_of_an_empty_list_joins_as_nothing() {
    let _shared = shared();
    assert_eq!(value(&open(), "first_of_none").cloned(), text("x"));
}

#[test]
fn the_max_min_and_mean_of_nothing_join_as_nothing() {
    let _shared = shared();
    let nodes = open();
    assert_eq!(value(&nodes, "max_of_none").cloned(), text("x"));
    assert_eq!(value(&nodes, "min_of_none").cloned(), text("x"));
    assert_eq!(value(&nodes, "avg_of_none").cloned(), text("x"));
    assert_eq!(value(&nodes, "avg_by_of_none").cloned(), text("x"));
}

#[test]
fn a_list_that_is_not_there_joins_as_nothing() {
    let _shared = shared();
    assert_eq!(value(&open(), "missing_list").cloned(), text("x"));
}

#[test]
fn a_map_lambda_that_fails_gives_nothing_for_its_entry() {
    let _shared = shared();
    assert_eq!(value(&open(), "failing_map").cloned(), text("x"));
}

#[test]
fn count_counts_every_entry_and_refuses_a_lambda() {
    let _shared = shared();
    let nodes = open();
    assert_eq!(value(&nodes, "counted").cloned(), Some(OverseerValue::Integer(2)));
    assert_eq!(value(&nodes, "counted_by").cloned(), text("invalid formula error"));
}

#[test]
fn first_keeps_its_default_when_a_path_follows() {
    let _shared = shared();
    let nodes = open();
    assert_eq!(value(&nodes, "default_through_path").cloned(), text("xy"));
    assert_eq!(value(&nodes, "first_through_path").cloned(), text("one"));
}

#[test]
fn a_second_sibling_of_one_name_is_read_as_name_hash_one() {
    let _shared = shared();
    let nodes = open();
    assert_eq!(value(&nodes, "second_note").cloned(), text("second"));
    assert_eq!(value(&nodes, "first_note").cloned(), text("first"));
}

#[test]
fn files_is_no_function() {
    let _shared = shared();
    assert_eq!(value(&open(), "files_gone").cloned(), text("invalid formula error"));
}

#[test]
fn a_write_to_the_second_sibling_reaches_what_reads_it_as_name_hash_one() {
    let _shared = shared();
    let root = std::env::temp_dir().join(format!("overseer_name_hash_one_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOCUMENT).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let mut page = open();
    let path = file.to_string_lossy().to_string();
    let node_path = overseer::addressing::name_path(&page, "t/note#1").expect("the second note");
    let write: app_api::ValueWrite =
        serde_json::from_value(serde_json::json!({ "node_path": node_path, "value": OverseerValue::String("changed".into()) }))
            .unwrap();
    let answer = app_api::write_values_at(&path, "d.os", vec![write], "s").expect("the write");
    match answer.nodes {
        Some(whole) => page = whole,
        None => overseer::delta::apply(&mut page, answer.changes.expect("an answer describes something")),
    }
    assert_eq!(value(&page, "second_note").cloned(), text("changed"));
    assert_eq!(value(&page, "first_note").cloned(), text("first"));
    let _ = std::fs::remove_dir_all(&root);
}
