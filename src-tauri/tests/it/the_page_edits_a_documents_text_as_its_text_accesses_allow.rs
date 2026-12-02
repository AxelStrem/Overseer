//! The page's source editor reads and writes a document's whole text, and the text accesses
//! guard it, not editing in the page: the page is told, in `access` and in `host/open/source`,
//! whether the text may be written (`edit`), only read (`read`) or neither, and the commands it
//! reads and writes with refuse the same. A write lands only on the version it was read at, never
//! on text the parser would pass over, and one undo takes it back.
//!
//!   cargo test --features server --test it the_page_edits_a_documents_text_as_its_text_accesses_allow::

use crate::common::shared;
use overseer::access::Asker;
use overseer::server::{DocumentRoot, RequestError};
use serde_json::{json, Value};

const SHARING: &str = "div (hidden=true) {\r\n    div Share {\r\n        string document = \"\"\r\n        string with = \"\"\r\n        bool edit = false\r\n        bool read_source = false\r\n        bool edit_source = false\r\n    }\r\n}\r\n\r\nlist Shares (entry=<Share>) {\r\n    - {\r\n        - document = \"seen.os\"\r\n        - with = \"bob\"\r\n    }\r\n    - {\r\n        - document = \"edited.os\"\r\n        - with = \"bob\"\r\n        - edit = true\r\n    }\r\n    - {\r\n        - document = \"read.os\"\r\n        - with = \"bob\"\r\n        - read_source = true\r\n    }\r\n    - {\r\n        - document = \"written.os\"\r\n        - with = \"bob\"\r\n        - edit_source = true\r\n    }\r\n}\r\n";

const TEXT: &str = "// kept as written\r\ntab weight (mutable=true) {\r\n    int kg = 70\r\n}\r\n";

fn documents(name: &str) -> (DocumentRoot, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("overseer-source-editor-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("documents");
    for (file, text) in [
        ("ap31/sharing.os", SHARING),
        ("ap31/seen.os", TEXT),
        ("ap31/edited.os", TEXT),
        ("ap31/read.os", TEXT),
        ("ap31/written.os", TEXT),
        ("ap31/private.os", TEXT),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let documents = DocumentRoot::new(&root).unwrap().with_accounts(|n| n == "ap31" || n == "bob");
    (documents, root)
}

fn bob() -> Asker {
    Asker::Person("bob".into())
}

fn owner() -> Asker {
    Asker::Person("ap31".into())
}

fn command(documents: &DocumentRoot, asker: Asker, document: &str, cmd: &str, args: Value) -> Result<Value, RequestError> {
    documents.as_asker(asker, || documents.command(Some(document), cmd, &args))
}

fn source_access(documents: &DocumentRoot, asker: Asker, document: &str) -> Value {
    command(documents, asker, document, "access", json!({})).unwrap()["source"].clone()
}

#[test]
fn the_page_is_told_what_it_may_do_with_the_text_by_the_text_accesses() {
    let _shared = shared();
    let (documents, _) = documents("told");
    assert_eq!(source_access(&documents, bob(), "ap31/seen.os"), Value::Null);
    assert_eq!(source_access(&documents, bob(), "ap31/edited.os"), Value::Null, "editing in the page is not the text");
    assert_eq!(source_access(&documents, bob(), "ap31/read.os"), json!("read"));
    assert_eq!(source_access(&documents, bob(), "ap31/written.os"), json!("edit"));
    assert_eq!(source_access(&documents, owner(), "ap31/seen.os"), json!("edit"));
}

#[test]
fn a_drawer_reads_the_same_in_host_open() {
    let _shared = shared();
    let (documents, _) = documents("open");
    let open = |asker: Asker, name: &str| documents.as_asker(asker, || documents.open_beside(name)).source;
    assert_eq!(open(bob(), "ap31/seen.os"), "");
    assert_eq!(open(bob(), "ap31/edited.os"), "");
    assert_eq!(open(bob(), "ap31/read.os"), "read");
    assert_eq!(open(bob(), "ap31/written.os"), "edit");
    assert_eq!(open(owner(), "ap31/private.os"), "edit");
    assert_eq!(open(bob(), "ap31/private.os"), "", "a document not shared tells nothing");
}

#[test]
fn the_text_is_read_by_whoever_may_read_it_as_it_is_written() {
    let _shared = shared();
    let (documents, _) = documents("read");
    let read = command(&documents, bob(), "ap31/read.os", "read_overseer_source", json!({ "path": "ap31/read.os" })).unwrap();
    assert_eq!(read["text"], json!(TEXT));
    assert_eq!(read["version"], json!(overseer::app_api::version_of(TEXT)));
    let refused = command(&documents, bob(), "ap31/edited.os", "read_overseer_source", json!({ "path": "ap31/edited.os" }));
    assert!(matches!(refused, Err(RequestError::ReadOnly(_))), "{:?}", refused.err());
}

#[test]
fn the_text_is_written_only_by_whoever_may_write_it() {
    let _shared = shared();
    let (documents, root) = documents("write");
    let version = overseer::app_api::version_of(TEXT);
    let changed = TEXT.replace("70", "72");
    for name in ["ap31/edited.os", "ap31/read.os"] {
        let refused = command(
            &documents,
            bob(),
            name,
            "write_overseer_source",
            json!({ "path": name, "text": changed, "version": version }),
        );
        assert!(matches!(refused, Err(RequestError::ReadOnly(_))), "{}: {:?}", name, refused.err());
        assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), TEXT);
    }
    let written = command(
        &documents,
        bob(),
        "ap31/written.os",
        "write_overseer_source",
        json!({ "path": "ap31/written.os", "text": changed, "version": version }),
    )
    .unwrap();
    assert_eq!(written["version"], json!(overseer::app_api::version_of(&changed)));
    assert_eq!(std::fs::read_to_string(root.join("ap31/written.os")).unwrap(), changed, "the bytes as sent");
}

#[test]
fn a_write_onto_a_version_that_moved_on_or_of_text_that_cannot_be_read_is_refused() {
    let _shared = shared();
    let (documents, root) = documents("refused");
    let file = root.join("ap31/written.os");
    let stale = command(
        &documents,
        owner(),
        "ap31/written.os",
        "write_overseer_source",
        json!({ "path": "ap31/written.os", "text": TEXT.replace("70", "1"), "version": "0-0" }),
    );
    assert!(matches!(stale, Err(RequestError::Stale(_))), "{:?}", stale.err());
    let version = overseer::app_api::version_of(TEXT);
    let unreadable = command(
        &documents,
        owner(),
        "ap31/written.os",
        "write_overseer_source",
        json!({ "path": "ap31/written.os", "text": "tab weight {\r\n    int kg = = 70\r\n}\r\n", "version": version }),
    );
    match unreadable {
        Err(RequestError::Rejected(said)) => assert!(said.starts_with("nothing was written"), "{}", said),
        other => panic!("text that cannot be read was not refused: {:?}", other),
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), TEXT);
}

#[test]
fn one_undo_takes_a_written_text_back() {
    let _shared = shared();
    let (documents, root) = documents("undo");
    let version = overseer::app_api::version_of(TEXT);
    let changed = TEXT.replace("70", "72");
    command(
        &documents,
        owner(),
        "ap31/written.os",
        "write_overseer_source",
        json!({ "path": "ap31/written.os", "text": changed, "version": version }),
    )
    .unwrap();
    command(&documents, owner(), "ap31/written.os", "undo_overseer_file", json!({ "path": "ap31/written.os" })).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("ap31/written.os")).unwrap(), TEXT);
}
