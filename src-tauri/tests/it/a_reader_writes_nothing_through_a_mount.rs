//! A press that writes both the document and a file it mounts is refused whole when whoever
//! pressed may only read the document - even when the mounted file is their own to change.
//!
//! The page's door used to learn that it might not write the document only when it came to write
//! it, by which time what the press put in the mount had been written: the mounted file changed,
//! and the document it was pressed in did not. The server's door asked first. Both ask first now,
//! because both go through the same write.

use crate::common::serial;
use overseer::access::Asker;
use overseer::server::{DocumentRoot, RequestError};
use std::path::{Path, PathBuf};

const BOARD: &str = "tab board (mutable=true) {
    mount NOTES (source=\"../bob/notes.os/notes/Lines\", lazy=false, mutable=true, hidden=true) { }

    string last = \"\"

    button add {
        on click {
            append (list=\"../NOTES/Lines\") {
                - text = \"from the board\"
            }
            set (path=\"../last\") = \"added\"
        }
    }
}
";

const NOTES: &str = "tab notes (mutable=true) {
    div (hidden=true) {
        div Line {
            string text = \"\"
        }
    }

    list Lines (entry=<Line>) {
        - {
            - text = \"first\"
        }
    }
}
";

const SHARING: &str = "div (hidden=true) {
    div Share {
        string document = \"\"
        string with = \"\"
        string can = \"read\"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = \"board.os\"
        - with = \"bob\"
    }
}
";

fn people(test: &str) -> (DocumentRoot, PathBuf) {
    let root = std::env::temp_dir().join(format!("overseer-reader-mount-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (name, text) in [("ap31/board.os", BOARD), ("ap31/sharing.os", SHARING), ("bob/notes.os", NOTES)] {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    overseer::app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap().with_accounts(|name| name == "ap31" || name == "bob");
    (documents, root)
}

fn on_disk(root: &Path, name: &str) -> String {
    std::fs::read_to_string(root.join(name)).unwrap()
}

#[test]
fn a_readers_press_through_the_page_writes_neither_file() {
    let _serial = serial();
    let (documents, root) = people("page");
    let refused = documents.as_asker(Asker::Person("bob".into()), || {
        let nodes = documents.open("ap31/board.os").expect("bob may read the board");
        let path = overseer::addressing::name_path(&nodes, "board/add").expect("the button");
        documents.command_for(
            "page",
            Some("ap31/board.os"),
            "run_overseer_event",
            &serde_json::json!({ "node_path": path, "event_name": "click" }),
        )
    });
    assert!(refused.is_err(), "a reader's press was written: {:?}", refused);
    assert_eq!(on_disk(&root, "bob/notes.os"), NOTES, "the mounted file was written all the same");
    assert_eq!(on_disk(&root, "ap31/board.os"), BOARD);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_readers_press_through_v1_writes_neither_file() {
    let _serial = serial();
    let (documents, root) = people("v1");
    let refused = documents.as_asker(Asker::Person("bob".into()), || {
        documents.run_event("ap31/board.os", "board/add", "click")
    });
    assert!(matches!(refused, Err(RequestError::ReadOnly(_))), "{:?}", refused.map(|_| ()));
    assert_eq!(on_disk(&root, "bob/notes.os"), NOTES, "the mounted file was written all the same");
    assert_eq!(on_disk(&root, "ap31/board.os"), BOARD);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_same_press_in_a_board_of_ones_own_writes_both() {
    let _serial = serial();
    let (documents, root) = people("owner");
    // The same press in a board of bob's own writes both files: what refuses the reader is the
    // board, not the mount.
    std::fs::write(
        root.join("bob/board.os"),
        BOARD.replace("../bob/notes.os/notes/Lines", "notes.os/notes/Lines"),
    )
    .unwrap();
    documents
        .as_asker(Asker::Person("bob".into()), || documents.run_event("board.os", "board/add", "click"))
        .expect("bob's own board");
    assert!(on_disk(&root, "bob/notes.os").contains("from the board"));
    assert!(on_disk(&root, "bob/board.os").contains("last = \"added\""));
    let _ = std::fs::remove_dir_all(&root);
}
