//! The browser's way of writing: run the action, serialize, send the document back.
//!
//! Finer-grained writes exist for the bot, but nothing in the page speaks them - a button
//! pressed in a browser is an ordinary save of the whole document.

use crate::common::shared;
use overseer::server::{DocumentRoot, RequestError};

struct Sandbox {
    root: std::path::PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_save_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("doc.os"),
        "tab t (label=\"T\", mutable=true) {\n    int amount = 1\n}\n",
    )
    .unwrap();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox { root }, documents)
}

fn text(root: &std::path::Path) -> String {
    std::fs::read_to_string(root.join("doc.os")).unwrap()
}

const CHANGED: &str = "tab t (label=\"T\", mutable=true) {\n    int amount = 7\n}\n";

#[test]
fn a_document_can_be_saved_from_the_page() {
    let _shared = shared();
    let (sandbox, documents) = sandbox("plain");
    let original = text(&sandbox.root);
    documents
        .command(
            None,
            "save_overseer_file_from_text",
            &serde_json::json!({ "path": "doc.os", "content": CHANGED, "original": original }),
        )
        .expect("save");
    assert_eq!(text(&sandbox.root), CHANGED);
}

#[test]
fn a_stale_page_cannot_discard_what_was_written_since() {
    let _shared = shared();
    let (sandbox, documents) = sandbox("stale");
    let stale_baseline = text(&sandbox.root);

    // Something else writes - the bot recording a meal, say.
    let meanwhile = "tab t (label=\"T\", mutable=true) {\n    int amount = 2\n}\n";
    std::fs::write(sandbox.root.join("doc.os"), meanwhile).unwrap();

    let outcome = documents.command(
        None,
        "save_overseer_file_from_text",
        &serde_json::json!({ "path": "doc.os", "content": CHANGED, "original": stale_baseline }),
    );
    match outcome {
        Err(RequestError::Rejected(message)) => {
            assert!(message.contains("changed since this page loaded it"), "{}", message)
        }
        Err(other) => panic!("refused for the wrong reason: {:?}", other),
        Ok(_) => panic!("a stale save was allowed"),
    }
    assert_eq!(text(&sandbox.root), meanwhile, "the other write was lost");
}

/// A save on top of a document someone else has written since, by the command and by what the
/// page says it started from.
fn refused_on_a_moved_on_file(tag: &str, cmd: &str, started_from: fn(&str) -> serde_json::Value) {
    let (sandbox, documents) = sandbox(tag);
    let baseline = text(&sandbox.root);
    let meanwhile = "tab t (label=\"T\", mutable=true) {\n    int amount = 2\n}\n";
    std::fs::write(sandbox.root.join("doc.os"), meanwhile).unwrap();

    let mut args = started_from(&baseline);
    args["path"] = "doc.os".into();
    args["content"] = CHANGED.into();
    match documents.command(None, cmd, &args) {
        Err(RequestError::Rejected(message)) => {
            assert!(message.contains("changed since this page loaded it"), "{}", message);
            assert!(message.contains("'doc.os'"), "names the document as asked: {}", message);
            assert!(
                !message.contains(&sandbox.root.to_string_lossy().to_string()),
                "a refusal must not show where the documents live: {}",
                message
            );
        }
        Err(other) => panic!("{} refused for the wrong reason: {:?}", cmd, other),
        Ok(_) => panic!("{} allowed a stale save", cmd),
    }
    assert_eq!(text(&sandbox.root), meanwhile, "{} lost the other write", cmd);
}

#[test]
fn a_stale_save_by_version_is_refused() {
    let _shared = shared();
    refused_on_a_moved_on_file("stale_version", "save_overseer_file_from_text", |was| {
        serde_json::json!({ "original_version": overseer::app_api::version_of(was) })
    });
}

#[test]
fn a_stale_save_of_a_whole_document_is_refused() {
    let _shared = shared();
    refused_on_a_moved_on_file("stale_whole", "save_overseer_file", |was| {
        serde_json::json!({ "original": was })
    });
    refused_on_a_moved_on_file("stale_whole_version", "save_overseer_file", |was| {
        serde_json::json!({ "original_version": overseer::app_api::version_of(was) })
    });
}

#[test]
fn a_save_by_a_version_that_still_holds_is_written() {
    let _shared = shared();
    let (sandbox, documents) = sandbox("fresh_version");
    let version = overseer::app_api::version_of(&text(&sandbox.root));
    documents
        .command(
            None,
            "save_overseer_file_from_text",
            &serde_json::json!({ "path": "doc.os", "content": CHANGED, "original_version": version }),
        )
        .expect("save");
    assert_eq!(text(&sandbox.root), CHANGED);
}

#[test]
fn saving_stays_inside_the_document_root() {
    let _shared = shared();
    let (_sandbox, documents) = sandbox("escape");
    let outcome = documents.command(
        None,
        "save_overseer_file",
        &serde_json::json!({ "path": "../escaped.os", "content": CHANGED }),
    );
    assert!(matches!(outcome, Err(RequestError::Rejected(_))), "a path outside the root was accepted");
}

#[test]
fn an_unknown_save_command_is_refused() {
    let _shared = shared();
    let (_sandbox, documents) = sandbox("unknown");
    let outcome = documents.command(
        None,
        "save_everything_everywhere",
        &serde_json::json!({ "path": "doc.os" }),
    );
    assert!(matches!(outcome, Err(RequestError::Rejected(_))));
}
