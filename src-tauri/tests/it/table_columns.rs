//! The columns a table draws, worked out from the entry template.
//!
//! A row only shows the fields it currently has, and which those are differs from row to row: a
//! task with children shows a percentage, a leaf does not. So no row knows the whole
//! set, and a list with nothing in it has no rows to ask at all - which is when a heading is
//! worth most. The template knows, and the resolver reads it there.
//!
//! The distinction that makes it work is between a field hidden by its declaration and one hidden
//! by a formula. `hidden=true` is bookkeeping - a number other formulas read and nobody sees - and
//! gets no column. `hidden=$(kids == 0)` is a field that appears on some rows and not others, and
//! must get one: without a column of its own the rows that lack it slide left, and the whole table
//! below stops lining up.

use crate::common::shared;
use overseer::parser;
use overseer::resolver;
use overseer::types::{OverseerNode, OverseerValue};

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    for node in nodes {
        if node.name == name {
            return Some(node);
        }
        if let Some(hit) = find(&node.children, name) {
            return Some(hit);
        }
    }
    None
}

fn resolved(source: &str) -> Vec<OverseerNode> {
    let (_rest, mut nodes) = parser::parse_document(source).expect("parse");
    resolver::resolve_document(&mut nodes);
    nodes
}

/// The column set the renderer is handed, as it is handed it.
fn columns(nodes: &[OverseerNode], list: &str) -> Vec<serde_json::Value> {
    let node = find(nodes, list).unwrap_or_else(|| panic!("no list named `{}`", list));
    match node.parameters.get("_columns") {
        Some(OverseerValue::String(json)) => serde_json::from_str(json).expect("column json"),
        other => panic!("`{}` has no columns: {:?}", list, other),
    }
}

fn names(nodes: &[OverseerNode], list: &str) -> Vec<String> {
    columns(nodes, list)
        .iter()
        .map(|c| c["name"].as_str().unwrap_or("").to_string())
        .collect()
}

const DOC: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            timestamp added (hidden=true) = "2026-01-01T00:00:00Z"
            string handle (label="id", width=10%) = ""
            string title (label="title", width=40%) = ""
            int done (label="done", width=10%, hidden=$(kids == 0)) = 0
            int kids (hidden=true) = 0
            button act (label="do", width=10%) {
                on click {
                    set (path="../done", mode="value") = 1
                }
            }
            string note (label="", span="row", hidden=$(note == "")) = ""
        }
    }

    list Rows (entry=<Row>, view="table", header=true) {
        - {
            - handle = "one"
        }
    }

    list Plain (entry=<Row>) {
        - {
            - handle = "two"
        }
    }
}
"#;

#[test]
fn a_field_hidden_by_a_formula_keeps_its_column() {
    let _shared = shared();
    // The one that matters. `done` is not on every row, and if it had no column the rows without
    // it would pull everything after them one place to the left.
    assert!(names(&resolved(DOC), "Rows").contains(&"done".to_string()));
}

#[test]
fn a_field_hidden_by_its_declaration_gets_none() {
    let _shared = shared();
    let names = names(&resolved(DOC), "Rows");
    for bookkeeping in ["added", "kids"] {
        assert!(
            !names.contains(&bookkeeping.to_string()),
            "`{}` took a column; it is never drawn, so the table would carry an empty one",
            bookkeeping,
        );
    }
}

#[test]
fn the_columns_are_the_template_in_order() {
    let _shared = shared();
    assert_eq!(
        names(&resolved(DOC), "Rows"),
        vec!["handle", "title", "done", "act", "note"],
        "a table reads left to right in the order the template declares",
    );
}

#[test]
fn each_column_carries_its_heading_and_its_width() {
    let _shared = shared();
    let columns = columns(&resolved(DOC), "Rows");
    let handle = &columns[0];
    assert_eq!(handle["label"], "id");
    assert_eq!(handle["width"], "10%");

    // The width has to travel, not stay on the field: a percentage left on a grid item is read
    // against its own column rather than the row, and every cell would be a sliver of its share.
    let title = &columns[1];
    assert_eq!(title["width"], "40%");
}

#[test]
fn a_field_can_ask_for_a_line_of_its_own() {
    let _shared = shared();
    let columns = columns(&resolved(DOC), "Rows");
    let spanning: Vec<&serde_json::Value> = columns
        .iter()
        .filter(|c| c["span"].as_bool().unwrap_or(false))
        .collect();
    assert_eq!(spanning.len(), 1);
    assert_eq!(spanning[0]["name"], "note");
}

const MARKS: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            mark (type="grip")
            string handle (label="id", width=10%) = ""
            mark (type="separator")
            string title (label="title", width=40%) = ""
            mark (type="separator", width=8px)
            string points (label="pts", width=10%) = ""
            mark (type="separator", layout="horizontal")
        }
    }

    list Rows (entry=<Row>, view="table", header=true) { }
}
"#;

#[test]
fn marks_are_numbered_among_marks_so_two_never_share_a_column() {
    let _shared = shared();
    // Every unnamed mark is called `mark`; named by that, the two separators would be one column
    // and every row's cells would pile into it.
    assert_eq!(
        names(&resolved(MARKS), "Rows"),
        vec!["mark#0", "handle", "mark#1", "title", "mark#2", "points", "mark#3"],
    );
}

#[test]
fn a_separator_down_the_row_is_a_column_that_takes_no_room() {
    let _shared = shared();
    let columns = columns(&resolved(MARKS), "Rows");
    let separators: Vec<&serde_json::Value> =
        columns.iter().filter(|c| c["separator"] == true).collect();
    assert_eq!(separators.len(), 3, "the grip is no separator: {:?}", columns);
    assert_eq!(separators[0]["width"], "0px");
    assert_eq!(separators[0]["span"], false);
    // One that asks for room has it.
    assert_eq!(separators[1]["width"], "8px");
}

#[test]
fn a_separator_along_the_row_is_a_line_of_its_own() {
    let _shared = shared();
    let columns = columns(&resolved(MARKS), "Rows");
    let last = columns.last().expect("no columns");
    assert_eq!(last["separator"], true);
    assert_eq!(last["span"], true, "{:?}", last);
}

#[test]
fn a_list_that_did_not_ask_gets_nothing() {
    let _shared = shared();
    // Every list is templated; only the ones drawn as tables should carry the extra parameter,
    // which travels in every delta for as long as it exists.
    let nodes = resolved(DOC);
    let plain = find(&nodes, "Plain").expect("no Plain list");
    assert!(plain.parameters.get("_columns").is_none());
}

#[test]
fn the_columns_never_reach_the_file() {
    let _shared = shared();
    let nodes = resolved(DOC);
    let written = overseer::file_ops::OverseerFileHandler::serialize_nodes(&nodes)
        .expect("serialize");
    assert!(
        !written.contains("_columns"),
        "the column set was written back into the document:\n{}",
        written,
    );
}

#[test]
fn the_project_tracker_draws_the_columns_it_means_to() {
    let _shared = shared();
    // The real one, so a field added to the template without a thought for the table shows up
    // here rather than as a column with no heading.
    let nodes = resolved(include_str!("../../../examples/projects/project.os"));
    assert_eq!(
        names(&nodes, "Items"),
        vec![
            // Who is at work on the item, a line over the row rather than a column.
            "worker_chip",
            // The grip each row is dragged by, in a column of its own with no heading, and a
            // separator before each column with a rule at its left.
            "mark#0",
            "handle",
            "mark#1",
            "owner",
            "mark#2",
            "assignee",
            "mark#3",
            "title",
            "mark#4",
            "stage",
            "mark#5",
            "after",
            "mark#6",
            "labels",
            "mark#7",
            "milestones",
            "mark#8",
            "flags",
            "mark#9",
            "points",
            "mark#10",
            "complexity",
            "mark#11",
            "moved_at",
            // The row's controls, together at its end.
            "mark#12",
            "talk",
            "work",
            "pin",
            "drop",
            // How much of a composite item is done, a bar under the row rather than a column.
            "done",
            "Talk",
            "Agents",
        ],
    );

    let columns = columns(&nodes, "Items");
    // Bar the marks and the talk, work, pin and drop buttons, which say what they are by their icons - as
    // the note beside a task in the task manager does - and have no room for a word in their columns.
    let headings: Vec<&str> = columns
        .iter()
        .filter(|c| !c["span"].as_bool().unwrap_or(false)
            && !c["name"].as_str().unwrap_or("").starts_with("mark#")
            && !["talk", "work", "pin", "drop"].contains(&c["name"].as_str().unwrap_or("")))
        .map(|c| c["label"].as_str().unwrap_or(""))
        .collect();
    assert!(
        headings.iter().all(|h| !h.is_empty()),
        "a column with no heading reads as an unexplained strip: {:?}",
        headings,
    );

    // The progress bar, the conversation and the agents' work break the table on purpose: each is
    // a line of its own under the row - the last two folded away until their buttons open them.
    for folded in &columns[columns.len() - 3..] {
        assert_eq!(folded["span"], true, "{} is a cell of the row", folded["name"]);
    }
}

const PARTS: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Part (layout="horizontal") {
            string name (label="Name", width=2fr) = ""
            string note (label="Note", width=1.5fr) = ""
            int count (label="Count", width=auto) = 0
            int size (label="Size", width=80px) = 0
        }
    }

    list Parts (entry=<Part>, view="table") { }
}
"#;

#[test]
fn a_column_can_take_parts_of_what_is_left() {
    let _shared = shared();
    let columns = columns(&resolved(PARTS), "Parts");
    let widths: Vec<&str> = columns.iter().map(|c| c["width"].as_str().unwrap_or("")).collect();
    assert_eq!(widths, vec!["2fr", "1.5fr", "auto", "80px"]);
}

#[test]
fn a_width_in_parts_is_written_back_as_it_was_given() {
    let _shared = shared();
    fn forget_source(nodes: &mut [OverseerNode]) {
        for node in nodes {
            node.source_snapshot = None;
            node.set_source_fingerprint(None);
            forget_source(&mut node.children);
        }
    }
    let (_rest, mut nodes) = parser::parse_document(PARTS).expect("parse");
    // Written from the values, not from the text they were read from.
    forget_source(&mut nodes);
    let written = overseer::file_ops::OverseerFileHandler::serialize_nodes(&nodes)
        .expect("serialize");
    assert!(written.contains("width=2fr"), "{}", written);
    assert!(written.contains("width=1.5fr"), "{}", written);
    assert!(written.contains("width=auto"), "{}", written);
}

#[test]
fn a_column_carries_where_its_field_says_its_value_sits() {
    let _shared = shared();
    let doc = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string handle (label="id", width=10%) = ""
            string stage (label="stage", width=10%, alignment="center") = ""
            mark (type="separator")
            int points (label="pts", width=10%, alignment="far") = 0
        }
    }

    list Rows (entry=<Row>, view="table", header=true) { }
}
"#;
    let columns = columns(&resolved(doc), "Rows");
    let align: Vec<&str> = columns.iter().map(|c| c["align"].as_str().unwrap_or("?")).collect();
    assert_eq!(align, vec!["", "center", "", "far"]);
}

#[test]
fn a_node_lifted_over_its_row_takes_no_column() {
    let _shared = shared();
    let doc = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string handle (label="id") = ""
            string flag (on-top=true, anchor="top right") = "!"
            string title (label="title") = ""
        }
    }

    list Rows (entry=<Row>, view="table", header=true) { }
}
"#;
    assert_eq!(names(&resolved(doc), "Rows"), vec!["handle", "title"]);
}

#[test]
fn a_negative_offset_is_written_back_as_it_was_given() {
    let _shared = shared();
    fn forget_source(nodes: &mut [OverseerNode]) {
        for node in nodes {
            node.source_snapshot = None;
            node.set_source_fingerprint(None);
            forget_source(&mut node.children);
        }
    }
    let doc = r#"
tab t (label="T") {
    div badge (on-top=true, anchor="top right", offset-x=50%, offset-y=-50%) { }
    div note (offset-x=-16, offset-y=8px) { }
}
"#;
    let (_rest, mut nodes) = parser::parse_document(doc).expect("parse");
    forget_source(&mut nodes);
    let written = overseer::file_ops::OverseerFileHandler::serialize_nodes(&nodes)
        .expect("serialize");
    assert!(written.contains("offset-x=50%"), "{}", written);
    assert!(written.contains("offset-y=-50%"), "{}", written);
    assert!(written.contains("offset-x=-16"), "{}", written);
    assert!(written.contains("offset-y=8px"), "{}", written);
}

/// Only the events something fires stand apart from fields: a field called `input` or `hover` is
/// a field like any other, and has its column.
#[test]
fn a_field_named_like_an_event_nothing_fires_has_its_column() {
    let nodes = resolved(
        r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string input (label="input") = ""
            string hover (label="hover") = ""
            string submit (label="submit") = ""
        }
    }

    list Rows (entry=<Row>, view="table", header=true) {
        - {
            - input = "one"
        }
    }
}
"#,
    );
    assert_eq!(names(&nodes, "Rows"), vec!["input", "hover", "submit"]);
}
