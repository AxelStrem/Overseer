//! A share lets whoever it is with read its documents in the page, and each access beyond that is
//! a tick of its own: `edit` to change them in the page, `read_source` to read their text,
//! `edit_source` to write it - which can do anything the other two can, and so includes them. An
//! entry written before there were ticks, `can = "edit"`, still means editing in the page.

use crate::common::shared;
use overseer::access::{allows, read_shares, Asker, Need};
use std::path::{Path, PathBuf};

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        bool edit = false
        bool read_source = false
        bool edit_source = false
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "seen.os"
        - with = "bob"
    }
    - {
        - document = "edited.os"
        - with = "bob"
        - edit = true
    }
    - {
        - document = "read.os"
        - with = "bob"
        - read_source = true
    }
    - {
        - document = "written.os"
        - with = "bob"
        - edit_source = true
    }
    - {
        - document = "log.os"
        - with = "bob"
        - read_source = true
    }
}
"#;

const OLD_FORM: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "read"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "a.os"
        - with = "bob"
        - can = "edit"
    }
    - {
        - document = "b.os"
        - with = "bob"
    }
}
"#;

fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("overseer-source-shares-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (file, text) in [
        ("ap31/sharing.os", SHARING),
        ("ap31/seen.os", "int a = 1\n"),
        ("ap31/edited.os", "int a = 1\n"),
        ("ap31/read.os", "int a = 1\n"),
        ("ap31/written.os", "int a = 1\n"),
        ("ap31/log.os", "int a = 1\n"),
        ("ap31/log.parts/History/one.os", "int a = 1\n"),
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir.canonicalize().unwrap()
}

fn what_bob_may(root: &Path, file: &str) -> [bool; 4] {
    let bob = Asker::Person("bob".into());
    [Need::Read, Need::Edit, Need::ReadSource, Need::EditSource].map(|need| allows(root, &bob, Path::new(file), need))
}

#[test]
fn each_tick_grants_its_own_access_and_writing_the_text_grants_them_all() {
    let _shared = shared();
    let root = root("ticks");
    //                                          read   edit   read text  write text
    assert_eq!(what_bob_may(&root, "ap31/seen.os"), [true, false, false, false]);
    assert_eq!(what_bob_may(&root, "ap31/edited.os"), [true, true, false, false]);
    assert_eq!(what_bob_may(&root, "ap31/read.os"), [true, false, true, false]);
    assert_eq!(what_bob_may(&root, "ap31/written.os"), [true, true, true, true]);
}

#[test]
fn the_parts_of_a_document_are_read_as_text_by_whoever_reads_its_text_and_written_by_no_one() {
    let _shared = shared();
    let root = root("parts");
    assert_eq!(what_bob_may(&root, "ap31/log.parts/History/one.os"), [true, false, true, false]);
}

#[test]
fn the_owner_may_do_everything_and_anyone_else_nothing() {
    let _shared = shared();
    let root = root("owner");
    let owner = Asker::Person("ap31".into());
    let carol = Asker::Person("carol".into());
    for need in [Need::Read, Need::Edit, Need::ReadSource, Need::EditSource] {
        assert!(allows(&root, &owner, Path::new("ap31/seen.os"), need), "{:?}", need);
        assert!(!allows(&root, &carol, Path::new("ap31/written.os"), need), "{:?}", need);
    }
}

#[test]
fn an_entry_written_as_can_edit_still_means_editing_in_the_page() {
    let shares = read_shares(OLD_FORM);
    assert_eq!(shares.len(), 2);
    assert!(shares[0].edit && !shares[0].read_source && !shares[0].edit_source);
    assert_eq!(shares[0].can(), "edit");
    assert!(!shares[1].edit && !shares[1].read_source && !shares[1].edit_source);
    assert_eq!(shares[1].can(), "read");
}

#[test]
fn what_an_entry_allows_is_said_in_words() {
    let shares = read_shares(SHARING);
    let said: Vec<String> = shares.iter().map(|share| share.can()).collect();
    assert_eq!(said, ["read", "edit", "read source", "edit source", "read source"]);
}

#[test]
fn the_sharing_document_a_person_starts_with_ticks_nothing() {
    let starter = overseer::access::SHARING_STARTER;
    assert!(read_shares(starter).is_empty());
    let added = starter.replace(
        "list Shares (entry=<Share>, layout=\"vertical\") { }",
        "list Shares (entry=<Share>, layout=\"vertical\") {\r\n        - {\r\n            - document = \"x.os\"\r\n            - with = \"bob\"\r\n            - read_source = true\r\n        }\r\n    }",
    );
    let shares = read_shares(&added);
    assert_eq!(shares.len(), 1);
    assert!(!shares[0].edit && shares[0].read_source && !shares[0].edit_source);
}
