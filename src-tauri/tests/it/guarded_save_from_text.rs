//! Saving from text must still write guarded fields as the document authored them.
//!
//! `mutable="guarded"` means a field can change in the open document and never reach disk.
//! The text the caller holds comes from resolving with those changes applied - that is how
//! the view updates when you navigate a day - so saving it verbatim would persist exactly
//! what guarded exists to prevent.

use crate::common::serial;
use overseer::app_api::{self, GuardedRevert};
use overseer::docmgr::manager::DocumentManager;
use overseer::types::*;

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

const DOC: &str = r#"tab tracker (mutable=true) {
    div Selected (mutable=true) {
        timestamp selected_date (precision="day", mutable="guarded") = $(today())
        int counter = 1
    }
}
"#;

#[test]
fn a_navigated_guarded_field_is_written_as_authored() {
    let _serial = serial();
    DocumentManager::set_current_document(None);

    // The text as it stands after navigating: the guarded field holds a concrete date.
    let navigated = DOC.replace("= $(today())", "= 2026-08-04");
    assert!(navigated.contains("2026-08-04"));

    let saved = app_api::save_document_from_text(
        navigated,
        vec![GuardedRevert {
            path: "tracker/Selected/selected_date".to_string(),
            value: Some(OverseerValue::Formula("today()".to_string())),
        }],
    )
    .expect("save");

    assert!(
        !saved.contains("2026-08-04"),
        "the navigated date reached the file:\n{}",
        saved
    );
    assert!(
        saved.contains("today()"),
        "the authored formula was not restored:\n{}",
        saved
    );

    // Everything else must come through untouched.
    let reopened = app_api::load_document(saved).expect("reopen");
    assert_eq!(
        find(&reopened, "counter").and_then(|n| n.parameters.get("value")),
        Some(&OverseerValue::Integer(1)),
        "an ordinary field was disturbed by the revert"
    );
}

#[test]
fn an_override_created_only_in_session_is_not_written() {
    let _serial = serial();
    DocumentManager::set_current_document(None);
    let navigated = DOC.replace("= $(today())", "= 2026-08-04");

    let saved = app_api::save_document_from_text(
        navigated,
        // No value: the override existed only while the document was open.
        vec![GuardedRevert {
            path: "tracker/Selected/selected_date".to_string(),
            value: None,
        }],
    )
    .expect("save");

    assert!(
        !saved.contains("2026-08-04"),
        "a session-only override reached the file:\n{}",
        saved
    );
}

/// Two cards of the same name, each in a row of its own. A row is an unnamed wrapper, which no
/// path names, so the second card is `card#1` across the tab - the path the page and the actions
/// both give it.
const CARDS: &str = r#"tab t (mutable=true) {
    div (layout="horizontal") {
        div card {
            int count (mutable="guarded") = 1
        }
    }
    div (layout="horizontal") {
        div card {
            int count (mutable="guarded") = 10
        }
    }
}
"#;

fn counts(text: &str) -> Vec<i64> {
    fn collect(nodes: &[OverseerNode], out: &mut Vec<i64>) {
        for n in nodes {
            if n.name == "count" {
                if let Some(OverseerValue::Integer(i)) = n.parameters.get("value") {
                    out.push(*i);
                }
            }
            collect(&n.children, out);
        }
    }
    let nodes = app_api::load_document(text.to_string()).expect("reopen");
    let mut out = Vec::new();
    collect(&nodes, &mut out);
    out
}

#[test]
fn a_guarded_value_in_the_second_of_two_namesakes_in_rows_is_written_as_authored() {
    let _serial = serial();
    DocumentManager::set_current_document(None);
    let edited = CARDS.replace("= 10", "= 42");

    let saved = app_api::save_document_from_text(
        edited,
        vec![GuardedRevert {
            path: "t/card#1/count".to_string(),
            value: Some(OverseerValue::Integer(10)),
        }],
    )
    .expect("save");

    assert_eq!(counts(&saved), vec![1, 10], "the viewer's value reached the file:\n{}", saved);
}

#[test]
fn a_viewers_write_to_the_second_of_two_namesakes_in_rows_is_taken_back_out() {
    let _serial = serial();
    DocumentManager::set_current_document(None);
    let edited = CARDS.replace("= 10", "= 42");

    let text = app_api::without_the_viewers_values(&edited, CARDS, &["t/card#1/count".to_string()])
        .expect("parses");

    assert_eq!(counts(&text), vec![1, 10], "the viewer's value reached the file:\n{}", text);
}
