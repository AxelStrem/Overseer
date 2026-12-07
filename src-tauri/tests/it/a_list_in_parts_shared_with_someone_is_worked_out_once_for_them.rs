//! A document whose list keeps its entries in parts is held for someone it is shared with, as it
//! is for its owner. The list's folder of parts is among the files the document is held from, so
//! that a new part is noticed; a refusal of that folder kept the tracker from being held for
//! anyone but its owner, and every open of it by someone else was worked out whole.

use crate::common::serial;
use overseer::access::{self, Asker, Need};
use overseer::accounts::Accounts;
use overseer::server::DocumentRoot;
use std::path::{Path, PathBuf};

const LOG: &str = r#"div (hidden=true) {
    div Done (layout="horizontal") {
        string handle = ""
        timestamp done_at = "2026-11-02T10:00:00Z"
        int points = 1
    }
}

tab log (mutable=true) {
    int total (mutable=false) = $(History.sum(|x| x/points))

    list History (entry=<Done>, key="handle", parts=$(|x| week(x/done_at))) { }
}
"#;

const OLD_WEEK: &str = r#"list History {
    - {
        - handle = "a"
        - done_at = "2026-10-27T08:00:00Z"
        - points = 3
    }
}
"#;

const THIS_WEEK: &str = r#"list History {
    - {
        - handle = "b"
        - points = 5
    }
}
"#;

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "read"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "log.os"
        - with = "bob"
    }
}
"#;

fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn served(test: &str) -> (DocumentRoot, PathBuf) {
    let root = std::env::temp_dir().join(format!("overseer-shared-parts-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bob")).unwrap();
    write(&root, "ap31/log.os", LOG);
    write(&root, "ap31/log.parts/History/2026-W44.os", OLD_WEEK);
    write(&root, "ap31/log.parts/History/2026-W45.os", THIS_WEEK);
    write(&root, "ap31/secret.os", LOG);
    write(&root, "ap31/secret.parts/History/2026-W44.os", OLD_WEEK);
    write(&root, "ap31/sharing.os", SHARING);
    let accounts = Accounts::open(root.join("accounts.json"))
        .and_then(|a| a.with_directory(&root))
        .unwrap();
    let now = chrono::Utc::now();
    for (username, name) in [("ap31", "Dmitrii"), ("bob", "Bob")] {
        let invite = accounts.invite(None, false, now).unwrap();
        accounts.join(&invite, username, name, "a long password", now).unwrap();
    }
    overseer::app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root)
        .unwrap()
        .with_accounts(|name| name == "ap31" || name == "bob");
    access::shared_by(&documents.path().join("ap31"));
    overseer::people::read(documents.path());
    (documents, root)
}

/// How many times this thread has worked a document out whole by the end of an open as `who`, and
/// whether the open was refused anything.
fn open(documents: &DocumentRoot, who: &str) -> (usize, bool) {
    documents.as_asker(Asker::Person(who.into()), || {
        documents.open("ap31/log.os").unwrap();
        (overseer::resolver::times_worked_out_whole(), access::refused_any())
    })
}

#[test]
fn a_list_in_parts_shared_with_someone_is_worked_out_once_for_them() {
    let _serial = serial();
    let (documents, _) = served("once");
    let (worked, refused) = open(&documents, "bob");
    assert!(!refused, "bob's open of the log was refused one of the files it is held from");

    let (again, refused) = open(&documents, "bob");
    assert_eq!(again, worked, "bob's second open worked the log out whole again");
    assert!(!refused);

    let (mine, refused) = open(&documents, "ap31");
    assert_eq!(mine, worked, "the owner's open worked the log out again");
    assert!(!refused);
}

#[test]
fn the_parts_of_a_document_not_shared_stay_unreadable() {
    let _serial = serial();
    let (_, root) = served("kept");
    let bob = Asker::Person("bob".into());
    let read = |name: &str| access::allows(&root, &bob, Path::new(name), Need::Read);
    assert!(read("ap31/log.parts/History"), "the folder of a shared list's parts");
    assert!(read("ap31/log.parts/History/2026-W44.os"));
    assert!(!read("ap31/secret.parts/History"), "the folder of a list of a document not shared");
    assert!(!read("ap31/secret.parts/History/2026-W44.os"));
    assert!(!read("ap31/secret.parts"));
    assert!(
        !access::allows(&root, &bob, Path::new("ap31/log.parts/History"), Need::Edit),
        "the folder is read, never written, by whoever the document is shared with"
    );
}
