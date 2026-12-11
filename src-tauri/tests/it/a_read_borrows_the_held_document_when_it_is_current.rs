//! A read of one part of a document - `/v1/node`, `/v1/search` - reads the document where it is
//! held, without a copy, when what is held is current: worked out as the reader sees it, and up
//! to the minute. Otherwise it is worked out as an open works it out.
//!
//! Every read used to copy the whole document first. With a catalogue of ten thousand foods held,
//! a search for one of them spent most of its time on that copy.

use crate::common::shared;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row {
            string name = ""
            int size = 0
            int doubled = $(size * 2)
        }
    }
    int day (mutable="guarded") = 1
    int shown = $(day * 10)
    int at = $(millis_since_epoch(now()))
    list Rows (entry=<Row>, key="name") {
        - {
            - name = "a"
            - size = 1
        }
        - {
            - name = "b"
            - size = 2
        }
    }
}
"#;

fn root(test: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_borrow_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(format!("{test}.os")), DOCUMENT).unwrap();
    root
}

fn number(node: &OverseerNode) -> i64 {
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::Integer(i)) => *i,
        Some(OverseerValue::Float(f)) => *f as i64,
        other => panic!("not a number: {:?}", other),
    }
}

fn read(service: &DocumentRoot, name: &str, address: &str) -> i64 {
    number(&service.read_at(name, address).expect("read").node)
}

/// Whether two reads of the document, the second made while the first is still reading, read the
/// same tree - which they do only when both are lent the one held. Copies would be two trees.
fn reads_the_held_tree(service: &DocumentRoot, session: &str, name: &str) -> bool {
    service
        .with_opened_for(session, name, |outer| {
            let inner = service.with_opened_for(session, name, |inner| inner.as_ptr()).expect("inner read");
            outer.as_ptr() == inner
        })
        .expect("outer read")
}

fn at_minute(minute: i64) {
    let when = chrono::DateTime::from_timestamp(1_786_000_000 + minute * 60, 0).unwrap();
    FormulaEvaluator::set_time_override(Some(when));
}

#[test]
fn a_read_of_a_held_document_answers_as_an_open_does() {
    let _shared = shared();
    at_minute(0);
    let name = "held.os";
    let service = DocumentRoot::new(root("held")).unwrap();
    let opened = service.open(name).expect("open");
    let doubled = number(overseer::addressing::find(&opened, "t/Rows/[b]/doubled").unwrap());

    assert!(reads_the_held_tree(&service, "", name), "a read of a current document copied it");
    assert_eq!(read(&service, name, "t/Rows/[b]/doubled"), doubled);
    let found = service.search(name, "t/Rows", "b", None, None).expect("searched");
    assert_eq!(found.entries.len(), 1);
    assert_eq!(found.entries[0].address, "t/Rows/[b]");
    FormulaEvaluator::set_time_override(None);
}

#[test]
fn a_document_held_from_an_earlier_minute_is_read_up_to_the_minute() {
    let _shared = shared();
    let name = "clock.os";
    let service = DocumentRoot::new(root("clock")).unwrap();
    at_minute(10);
    service.open(name).expect("open");
    assert_eq!(read(&service, name, "t/at"), (1_786_000_000 + 600) * 1000);

    at_minute(70);
    assert_eq!(
        read(&service, name, "t/at"),
        (1_786_000_000 + 70 * 60) * 1000,
        "a read was answered from the document as it was held an hour before"
    );
    // Brought up to the minute where it is held by that read, so the next one borrows it.
    assert!(reads_the_held_tree(&service, "", name));
    FormulaEvaluator::set_time_override(None);
}

#[test]
fn a_viewer_with_a_view_of_their_own_is_read_as_they_see_it() {
    let _shared = shared();
    at_minute(0);
    let name = "viewed.os";
    let service = DocumentRoot::new(root("viewed")).unwrap();
    service.open(name).expect("open");
    overseer::viewstate::set("borrow-viewer", name, "t/day", OverseerValue::Integer(5));

    let shown = |session: &str| {
        service
            .with_opened_for(session, name, |nodes| number(overseer::addressing::find(nodes, "t/shown").unwrap()))
            .expect("read")
    };
    assert_eq!(shown("borrow-viewer"), 50, "the viewer was answered from the tree as anyone sees it");
    assert_eq!(shown(""), 10);
    overseer::viewstate::forget("borrow-viewer", name);
    FormulaEvaluator::set_time_override(None);
}

#[test]
fn a_write_while_a_read_holds_the_document_lands() {
    let _shared = shared();
    at_minute(0);
    let name = "written.os";
    let service = DocumentRoot::new(root("written")).unwrap();
    service.open(name).expect("open");

    service
        .with_opened_for("", name, |nodes| {
            service.set_at(name, "t/Rows/[a]/size", OverseerValue::Integer(7)).expect("written");
            // What the read was lent is the document as it was when the read began.
            assert_eq!(number(overseer::addressing::find(nodes, "t/Rows/[a]/doubled").unwrap()), 2);
        })
        .expect("read");

    assert_eq!(read(&service, name, "t/Rows/[a]/doubled"), 14);
    assert!(reads_the_held_tree(&service, "", name));
    FormulaEvaluator::set_time_override(None);
}
