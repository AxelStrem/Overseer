//! A command the page sends is worked out once, in `page_commands`, whichever door it comes
//! through: the desktop app calls it with the window's file, the server with the document it
//! resolved for the asker.
//!
//! The two used to each write every command out, and drifted: the desktop never read what the
//! page's mounts were read from, and left what the page is showing out of some commands; a
//! failure was said in the error's Debug form. What has to hold: arguments the page sends in both
//! spellings at once are taken once; a command reads what the page is showing, the same through
//! either door; a new document with no name is worked out by the desktop and refused by the
//! server, which cannot tell what it mounts; and what a command is missing is said in words.

use crate::common::serialised;
use overseer::page_commands;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::*;
use serde_json::{json, Value};

const DOCUMENT: &str = "\
tab day (label=\"Day\", mutable=true) {
    int recorded = 0

    button record (label=\"record\") {
        on click {
            inc (path=\"/day/recorded\", by=1)
        }
    }
}
";

/// A folder holding the document, for the server to serve and the desktop to open by its path.
fn folder(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_both_doors_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the folder");
    std::fs::write(root.join("day.os"), DOCUMENT).expect("write");
    overseer::viewstate::forget_all();
    overseer::app_api::forget_baseline();
    root
}

fn recorded(root: &std::path::Path) -> String {
    std::fs::read_to_string(root.join("day.os")).expect("read")
}

#[test]
fn an_argument_sent_in_both_spellings_is_taken_once() {
    let once = page_commands::spelled_once(&json!({
        "entry_path": ["a"],
        "entryPath": ["b"],
        "shownVersion": "v1",
        "path": "day.os",
    }));
    assert_eq!(once, json!({ "entry_path": ["a"], "shown_version": "v1", "path": "day.os" }));
}

#[test]
fn a_press_sent_in_both_spellings_runs_through_either_door() {
    serialised(|| {
        let root = folder("spellings");
        let press = json!({
            "path": "day.os",
            "node_path": ["day", "record"],
            "nodePath": ["day", "record"],
            "event_name": "click",
            "eventName": "click",
            "shown_version": "none",
            "shownVersion": "none",
        });

        let file = root.join("day.os").to_string_lossy().into_owned();
        page_commands::run_event(&press, &file, &file, "desktop").expect("the desktop's press was refused");
        assert!(recorded(&root).contains("recorded = 1"), "{}", recorded(&root));

        let server = DocumentRoot::new(&root).expect("open the folder");
        server
            .command_for("alice", Some("day.os"), "run_overseer_event", &press)
            .expect("the server's press was refused");
        assert!(recorded(&root).contains("recorded = 2"), "{}", recorded(&root));
        let _ = std::fs::remove_dir_all(&root);
    });
}

/// Whether an answer says what changed, rather than sending the whole document.
fn described(answer: &Value) -> bool {
    answer.get("changes").is_some_and(|c| !c.is_null())
}

#[test]
fn a_press_is_described_against_what_the_page_shows_through_either_door() {
    serialised(|| {
        let root = folder("shown");
        let file = root.join("day.os").to_string_lossy().into_owned();
        let server = DocumentRoot::new(&root).expect("open the folder");
        let desktop = |command: &str, args: &Value| -> Value {
            assert_eq!(command, "run_overseer_event");
            let answer = page_commands::run_event(args, &file, &file, "desktop");
            serde_json::to_value(ForThePage(answer.unwrap_or_else(|e| panic!("the desktop refused {command}: {e}"))))
                .expect("encode")
        };
        let through_the_server = |command: &str, args: &Value| -> Value {
            server
                .command_for("alice", Some("day.os"), command, args)
                .unwrap_or_else(|e| panic!("the server refused {command}: {e}"))
        };
        type Door<'d> = &'d dyn Fn(&str, &Value) -> Value;
        let doors: [(&str, Door<'_>); 2] =
            [("the desktop", &desktop), ("the server", &through_the_server)];

        let press = json!({ "path": "day.os", "node_path": ["day", "record"], "event_name": "click" });
        // A page showing a text nothing keeps any longer, which a change cannot be described
        // against: it is sent the whole document, whichever door it asked through.
        let mut lost = press.clone();
        lost["shownVersion"] = json!("a text nobody kept");
        for (door, ask) in doors {
            // Showing nothing, a press is described as it always was, once there is something to
            // describe it against.
            ask("run_overseer_event", &press);
            assert!(described(&ask("run_overseer_event", &press)), "{door} sent a plain press whole");
            assert!(!described(&ask("run_overseer_event", &lost)), "{door}'s press ignored what the page shows");
        }
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn a_document_with_no_name_is_worked_out_by_the_desktop_and_refused_by_the_server() {
    serialised(|| {
        let root = folder("unnamed");
        let open = json!({ "content": DOCUMENT });
        let nodes = page_commands::open(&open, None, "desktop", |_| {}).expect("the desktop refused a new document");
        assert!(overseer::addressing::find(&nodes, "day/recorded").is_some());

        let server = DocumentRoot::new(&root).expect("open the folder");
        let refused = server.command_for("alice", None, "parse_overseer_content", &open);
        assert!(matches!(refused, Err(RequestError::Rejected(_))), "{:?}", refused);
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn what_a_command_is_missing_is_said_in_words() {
    serialised(|| {
        let root = folder("missing");
        let file = root.join("day.os").to_string_lossy().into_owned();
        let press = json!({ "path": "day.os", "node_path": ["day", "record"] });

        match page_commands::run_event(&press, &file, &file, "desktop") {
            Err(OverseerError::ValidationError(said)) => assert!(said.contains("event_name"), "{}", said),
            other => panic!("the desktop took a press with no event: {:?}", other.map(|_| ())),
        }
        let server = DocumentRoot::new(&root).expect("open the folder");
        match server.command_for("alice", Some("day.os"), "run_overseer_event", &press) {
            Err(RequestError::Rejected(said)) => assert!(said.contains("event_name"), "{}", said),
            other => panic!("the server took a press with no event: {:?}", other),
        }
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn a_failure_is_said_in_words_and_not_as_the_errors_debug_form() {
    serialised(|| {
        let root = folder("debug");
        // A folder where the document should be, which cannot be read as one.
        std::fs::create_dir_all(root.join("week.os")).expect("make the folder");
        let server = DocumentRoot::new(&root).expect("open the folder");
        let more = json!({ "path": "week.os", "list_path": ["week", "days"] });
        match server.command_for("alice", Some("week.os"), "show_more_of_overseer_list", &more) {
            Err(RequestError::Failed(said)) => {
                assert!(said.starts_with("could not show more: "), "{}", said);
                assert!(!said.contains("Error(\""), "said in its Debug form: {}", said);
            }
            other => panic!("asking more of what is not a document was not a failure: {:?}", other),
        }
        let _ = std::fs::remove_dir_all(&root);
    });
}
