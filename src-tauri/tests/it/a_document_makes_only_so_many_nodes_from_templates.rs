//! A few lines can stand for any number of nodes: a grid in every cell of a grid, or templates
//! that each hold several of the one before. A document makes only so many nodes from templates,
//! and what would take it past them is refused, says so, and leaves the rest of the document
//! working. The limit is a small one here, so that a document over it is small too.

use crate::common::serial;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::resolver::make_at_most;
use overseer::types::*;

const WHY: &str = "past 1000 nodes made from templates or brought in by mounts";

fn doc(templates: &str, uses: &str) -> String {
    format!(
        "tab t (label=\"T\", mutable=true) {{\n    div (hidden=true) {{\n{templates}    }}\n\n{uses}\n    int one = 1\n    int two = $(one + 1)\n}}\n"
    )
}

fn problems(nodes: &[OverseerNode]) -> Vec<String> {
    let mut found = Vec::new();
    for node in nodes {
        if let Some(OverseerValue::String(why)) = node.parameters.get("_inherit_error") {
            found.push(why.clone());
        }
        found.extend(problems(&node.children));
    }
    found
}

fn count(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|node| 1 + count(&node.children)).sum()
}

/// The document worked out with room for 1000 nodes, having saved as it was written, and with
/// the fields beside what may have been refused worked out.
fn open(text: &str) -> Vec<OverseerNode> {
    let _most = make_at_most(1000);
    let nodes = app_api::load_document(text.to_string()).unwrap();
    let two = overseer::addressing::find(&nodes, "t/two").expect("the field beside it");
    assert_eq!(two.parameters.get("_computed_value"), Some(&OverseerValue::Integer(2)));
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), text);
    nodes
}

/// It says `what` is refused, and the document did not grow past its room by more than what is
/// written in it.
fn refused(text: &str, what: &str) -> Vec<OverseerNode> {
    let nodes = open(text);
    let said = problems(&nodes);
    assert!(said.iter().any(|why| why.contains(what) && why.contains(WHY)), "{said:?}");
    assert!(count(&nodes) < 1200, "{} nodes", count(&nodes));
    nodes
}

#[test]
fn a_grid_in_every_cell_of_a_grid() {
    let _guard = serial();
    let nodes = refused(
        &doc(
            "        div Inner {\n            grid I (entry=int, columns=10, rows=10) { }\n        }\n",
            "    grid G (entry=<Inner>, columns=10, rows=10) { }\n",
        ),
        "grid 'I'",
    );
    // What there was room for is made, and stays.
    let first = overseer::addressing::find(&nodes, "t/G/A1/I").expect("the first grid");
    assert_eq!(first.children.len(), 100);
}

#[test]
fn a_grid_in_every_day_of_a_calendar() {
    let _guard = serial();
    refused(
        &doc(
            "        div Day {\n            grid I (entry=int, columns=10, rows=10) { }\n        }\n",
            "    calendar C (entry=<Day>, from=\"2026-01-01\", to=\"2026-01-31\") { }\n",
        ),
        "grid 'I'",
    );
}

#[test]
fn a_calendar_whose_days_are_too_many() {
    let _guard = serial();
    let nodes = refused(
        &doc(
            "        div Day {\n            int a = 1\n            int b = 1\n            int c = 1\n        }\n",
            "    calendar C (entry=<Day>, from=\"2026-01-01\", to=\"2026-12-31\") {\n        - 2026-03-04 {\n            - a = 5\n        }\n    }\n",
        ),
        "calendar 'C'",
    );
    let calendar = overseer::addressing::find(&nodes, "t/C").expect("the calendar");
    assert_eq!(calendar.children.len(), 1, "the written day is kept, and no other made");
}

#[test]
fn a_list_whose_entries_are_too_many() {
    let _guard = serial();
    let fields: String = (0..99).map(|n| format!("            int f{n} = 0\n")).collect();
    let entries: String = (0..20).map(|n| format!("        - {{\n            - f0 = {n}\n        }}\n")).collect();
    refused(
        &doc(
            &format!("        div Big {{\n{fields}        }}\n"),
            &format!("    list L (entry=<Big>) {{\n{entries}    }}\n"),
        ),
        "list 'L'",
    );
}

#[test]
fn a_grid_in_every_entry_of_a_list() {
    let _guard = serial();
    let entries: String = (0..20).map(|n| format!("        - {{\n            - n = {n}\n        }}\n")).collect();
    refused(
        &doc(
            "        div Entry {\n            int n = 0\n            grid I (entry=int, columns=10, rows=10) { }\n        }\n",
            &format!("    list L (entry=<Entry>) {{\n{entries}    }}\n"),
        ),
        "grid 'I'",
    );
}

#[test]
fn an_entry_stacked_from_too_many() {
    let _guard = serial();
    let fields: String = (0..99).map(|n| format!("            int f{n} = 0\n")).collect();
    let entries: String = (0..20).map(|n| format!("        - <Big> {{\n            - n = {n}\n        }}\n")).collect();
    refused(
        &doc(
            &format!("        div Entry {{\n            int n = 0\n        }}\n        div Big {{\n{fields}        }}\n"),
            &format!("    list L (entry=<Entry>) {{\n{entries}    }}\n"),
        ),
        "list 'L'",
    );
}

#[test]
fn templates_that_each_hold_ten_of_the_one_before() {
    let _guard = serial();
    let mut templates = "        div T0 {\n            int v = 1\n        }\n".to_string();
    for step in 1..=4 {
        templates.push_str(&format!("        div T{step} {{\n"));
        for n in 0..10 {
            templates.push_str(&format!("            <T{}> c{n} {{ }}\n", step - 1));
        }
        templates.push_str("        }\n");
    }
    // Declared, and used by nothing.
    refused(&doc(&templates, ""), "an instance of 'T");
}

#[test]
fn a_template_that_is_an_instance_is_counted_once_for_what_it_makes() {
    let _guard = serial();
    let entries = "        - {\n            - b = 5\n        }\n".repeat(100);
    let cards: String = (0..100).map(|n| format!("    <Card> card{n} {{ }}\n")).collect();
    // 800 nodes of the entries' and the cards' own. The copies of `Card` worked out on the way
    // are as many again.
    let nodes = open(&doc(
        "        div Base {\n            int a = 1\n            int b = 2\n            int c = 3\n        }\n        <Base> Card {\n            - a = 4\n        }\n",
        &format!("    list L (entry=<Card>) {{\n{entries}    }}\n{cards}"),
    ));
    assert_eq!(problems(&nodes), Vec::<String>::new());
}

#[test]
fn a_document_worked_out_again_is_not_counted_twice() {
    let _guard = serial();
    // `Late` is there only once `Holder` is made, so the entries wait for a second pass.
    let text = doc(
        "        div Holder {\n            div Late {\n                int v = 1\n            }\n        }\n        div Card {\n            int v = 1\n        }\n",
        &format!(
            "    list L (entry=<Late>) {{\n{}    }}\n    <Holder> h {{ }}\n    grid G (entry=<Card>, columns=20, rows=15) {{ }}\n",
            "        - {\n            - v = 2\n        }\n".repeat(50)
        ),
    );
    let mut nodes = open(&text);
    assert_eq!(problems(&nodes), Vec::<String>::new());
    let _most = make_at_most(1000);
    for _ in 0..3 {
        overseer::resolver::resolve_document(&mut nodes);
    }
    assert_eq!(problems(&nodes), Vec::<String>::new());
}

#[test]
fn a_document_already_full_makes_no_more_when_worked_out_again() {
    let _guard = serial();
    let mut nodes = refused(
        &doc(
            "        div Inner {\n            grid I (entry=int, columns=10, rows=10) { }\n        }\n",
            "    grid G (entry=<Inner>, columns=10, rows=10) { }\n",
        ),
        "grid 'I'",
    );
    let _most = make_at_most(1000);
    let before = count(&nodes);
    overseer::resolver::resolve_document(&mut nodes);
    assert_eq!(count(&nodes), before);
}

#[test]
fn a_calendar_that_moves_gives_back_the_days_it_lets_go() {
    let _guard = serial();
    // 151 days of four nodes: twice as many would not fit.
    let mut nodes = open(&doc(
        "        div Day {\n            int a = 1\n            int b = 1\n            int c = 1\n        }\n",
        "    date start = \"2026-01-01\"\n    calendar C (entry=<Day>, from=$(../start), to=$(date_add_days(../start, 150))) { }\n",
    ));
    let _most = make_at_most(1000);
    overseer::actions::ActionExecutor::assign_value(&mut nodes, "/t/start", OverseerValue::String("2027-01-01".into()))
        .expect("the range moved");
    overseer::resolver::resolve_document(&mut nodes);
    assert_eq!(problems(&nodes), Vec::<String>::new());
    let calendar = overseer::addressing::find(&nodes, "t/C").expect("the calendar");
    assert_eq!(calendar.children.len(), 151);
    assert!(calendar.children.iter().all(|day| day.name.starts_with("2027-")));
}
