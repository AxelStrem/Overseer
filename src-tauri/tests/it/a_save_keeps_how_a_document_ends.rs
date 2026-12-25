//! A save gives back what follows a document's last node as it was read.
//!
//! Whatever stands there - blank lines, comments, a missing last newline - belongs to no node the
//! writer writes. The blank line was held only at the end of the last node's own text, so a write
//! that rebuilt that node lost it, and a closing comment of several lines was read again from each
//! of its lines, so every write repeated it.

use crate::common::serial;
use overseer::file_ops::FileOperations;
use overseer::parser::parse_document;
use overseer::resolver::resolve_document;
use overseer::server::DocumentRoot;

/// A tab holding a list, which a write to an entry rebuilds.
const WITH_A_LIST: &str = "div (hidden=true) {
    div Row {
        string id = \"\"
        int qty = 0
    }
}

tab t (mutable=true) {
    list Rows (entry=<Row>, key=\"id\") {
        - {
            - id = \"a\"
            - qty = 1
        }
    }
    int total = $(Rows.sum(|x| x/qty))
}";

/// A tab whose text a write only patches.
const PLAIN: &str = "tab t (mutable=true) {
    int qty = 1
}";

/// A last node with no block.
const A_FIELD: &str = "int qty (mutable=true) = 1";

const ENDINGS: [&str; 13] = [
    "\n",
    "",
    "\n\n\n",
    "\n\n// the last words\n",
    "\n// the last words\n",
    "\n\n// the last words",
    "\n\n// one\n// two\n",
    "\n\n\n// one\n\n// two\n// three\n\n",
    " // beside it\n",
    " // beside it\n\n// below\n",
    "\n\n/* over\n   two lines */\n",
    "\n\n    // indented\n",
    "\n  \n// after a line of spaces\n",
];

fn cases() -> Vec<(&'static str, String)> {
    let mut all = Vec::new();
    for (address, body) in [("t/Rows/[a]/qty", WITH_A_LIST), ("t/qty", PLAIN), ("qty", A_FIELD)] {
        for ending in ENDINGS {
            let text = format!("{}{}", body, ending);
            // Which newline a text of one line has is not said by it.
            if ending.contains('\n') {
                all.push((address, text.replace('\n', "\r\n")));
            }
            all.push((address, text));
        }
    }
    all
}

fn written(text: &str) -> String {
    let (_rest, mut nodes) = parse_document(text).expect("parse");
    resolve_document(&mut nodes);
    FileOperations::serialize_nodes(&nodes).expect("serialize")
}

/// The document after `qty` was set to each of `values`, one write each.
fn after_setting(tag: &str, text: &str, address: &str, values: &[i64]) -> String {
    let root = std::env::temp_dir().join(format!("overseer_ending_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    std::fs::write(root.join("d.os"), text).expect("write");
    for value in values {
        let service = DocumentRoot::new(&root).expect("open the root");
        service
            .set_at("d.os", address, overseer::types::OverseerValue::Integer(*value))
            .expect("the write was refused");
        overseer::app_api::forget_baseline();
    }
    let after = std::fs::read_to_string(root.join("d.os")).expect("read");
    let _ = std::fs::remove_dir_all(&root);
    after
}

/// `qty = 1` is the last of its kind in each document: the template's is 0.
fn with_qty(text: &str, value: i64) -> String {
    text.replace("qty = 1", &format!("qty = {}", value)).replace("(mutable=true) = 1", &format!("(mutable=true) = {}", value))
}

#[test]
fn an_unchanged_document_is_written_as_it_was_read() {
    let _serial = serial();
    let wrong: Vec<_> = cases()
        .into_iter()
        .map(|(_, text)| (written(&text), text))
        .filter(|(after, text)| after != text)
        .collect();
    assert!(wrong.is_empty(), "written, then as read: {:#?}", wrong);
}

#[test]
fn a_field_of_an_entry_set_twice_changes_nothing_but_the_field() {
    set_twice_changes_nothing_else("t/Rows/[a]/qty");
}

#[test]
fn a_field_of_a_tab_set_twice_changes_nothing_but_the_field() {
    set_twice_changes_nothing_else("t/qty");
}

#[test]
fn a_field_that_ends_the_document_set_twice_changes_nothing_but_the_field() {
    set_twice_changes_nothing_else("qty");
}

fn set_twice_changes_nothing_else(field: &str) {
    let _serial = serial();
    let of_the_field: Vec<_> = cases().into_iter().filter(|(address, _)| *address == field).collect();
    assert!(!of_the_field.is_empty(), "no document has {}", field);
    let wrong: Vec<_> = of_the_field
        .into_iter()
        .map(|(address, text)| (after_setting("set", &text, address, &[5, 7]), with_qty(&text, 7)))
        .filter(|(after, expected)| after != expected)
        .collect();
    assert!(wrong.is_empty(), "written, then expected: {:#?}", wrong);
}

#[test]
fn a_closing_comment_stays_last_when_the_last_node_goes_or_another_comes() {
    let _serial = serial();
    let text = format!("{}\n\n// one\n// two\n", WITH_A_LIST);
    let parsed = |text: &str| {
        let (_rest, mut nodes) = parse_document(text).expect("parse");
        resolve_document(&mut nodes);
        nodes
    };

    let mut fewer = parsed(&text);
    fewer.retain(|node| node.name != "t");
    let after = FileOperations::serialize_nodes(&fewer).expect("serialize");
    assert!(after.ends_with("    }\n}\n\n// one\n// two\n"), "{}", after);

    let mut more = parsed(&text);
    let mut added = parsed("int extra = 3\n").remove(0);
    added.source_snapshot = None;
    added.set_source_id(None);
    added.set_source_fingerprint(None);
    more.push(added);
    let after = FileOperations::serialize_nodes(&more).expect("serialize");
    assert!(after.ends_with("}\n\nint extra = 3\n\n// one\n// two\n"), "{}", after);
}

#[test]
fn a_line_that_could_not_be_read_is_not_lost_nor_the_comment_above_it() {
    let _serial = serial();
    for text in [
        "int a = 1\n\n// above\n)) not a node\n\nint b = 2\n\n// one\n// two\n",
        "int a = 1\n\n// above\n)) not a node\n// below\n",
    ] {
        assert_eq!(written(text), text);
    }
}
