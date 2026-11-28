//! A line break written inside a quoted string is a line break, `\n`, whichever line ending the
//! document is saved with: the writer turns `\n` into the document's own break when it writes, so
//! reading it back the same way makes the value the same in a CRLF copy as in an LF one, and a
//! save writes only the breaks the document had.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::PathBuf;

const DOC: &str = "tab notes (mutable=true) {\n    text plain = \"one\n\ntwo\"\n    text single = \"a\\r\\nb\"\n}\n";

fn crlf() -> String {
    DOC.replace('\n', "\r\n")
}

fn text(s: &str) -> OverseerValue {
    OverseerValue::String(s.to_string())
}

fn value_of(source: &str, name: &str) -> Option<OverseerValue> {
    let nodes = overseer::parser::parse_document(source).expect("parse").1;
    let node = nodes[0].children.iter().find(|c| c.name == name).expect("the field");
    node.parameters.get("value").cloned()
}

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_crlf_text_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("notes.os"), crlf()).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn on_disk(sandbox: &Sandbox) -> String {
    std::fs::read_to_string(sandbox.0.join("notes.os")).unwrap()
}

#[test]
fn a_crlf_documents_text_over_several_lines_reads_with_plain_line_breaks() {
    let _guard = serial();
    assert_eq!(value_of(&crlf(), "plain"), Some(text("one\n\ntwo")));
    assert_eq!(value_of(&crlf(), "plain"), value_of(DOC, "plain"));
}

#[test]
fn an_escaped_carriage_return_still_reads_as_itself() {
    let _guard = serial();
    assert_eq!(value_of(&crlf(), "single"), Some(text("a\r\nb")));
}

#[test]
fn a_value_given_with_crlf_is_written_with_the_documents_own_breaks() {
    let _guard = serial();
    let (sandbox, documents) = sandbox("set");
    documents.open("notes.os").expect("open");
    documents.set_at("notes.os", "notes/plain", text("one\r\n\r\ntwo more")).expect("the first set");
    let expected = crlf().replace("two\"", "two more\"");
    assert_eq!(on_disk(&sandbox), expected);
    assert_eq!(value_of(&on_disk(&sandbox), "plain"), Some(text("one\n\ntwo more")));

    documents.set_at("notes.os", "notes/plain", text("one\r\n\r\ntwo more!")).expect("the second set");
    assert_eq!(on_disk(&sandbox), crlf().replace("two\"", "two more!\""));
}

#[test]
fn a_value_given_with_plain_breaks_is_written_with_the_documents_own_breaks() {
    let _guard = serial();
    let (sandbox, documents) = sandbox("plain");
    documents.open("notes.os").expect("open");
    documents.set_at("notes.os", "notes/plain", text("one\n\ntwo more")).expect("the set");
    assert_eq!(on_disk(&sandbox), crlf().replace("two\"", "two more\""));
}
