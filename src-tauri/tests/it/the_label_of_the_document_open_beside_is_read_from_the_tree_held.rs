//! The drawer is told of the document open beside it with every request it makes, the label of its
//! tab among the rest. A tracker's label is a formula, `$(name)`, which only the whole document can
//! answer: it is read from the tree the cache holds for the page that opened it, not worked out
//! again. Worked out again, a large tracker cost seconds on every press in the drawer.

use crate::common::serial;
use overseer::access::{self, Asker};
use overseer::accounts::Accounts;
use overseer::server::DocumentRoot;
use std::path::{Path, PathBuf};

fn tracker(name: &str) -> String {
    format!(
        r#"tab tracker (label=$(name), mutable=true) {{
    string name = "{}"
    int open = $(Items.filter(|x| x/done == false).count())

    div (hidden=true) {{
        div Item {{
            string title = ""
            bool done = false
        }}
    }}

    list Items (entry=<Item>, key="title") {{
        - {{
            - title = "First"
        }}
        - {{
            - title = "Second"
            - done = true
        }}
    }}
}}
"#,
        name
    )
}

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "edit"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "tracker.os"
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
    let root = std::env::temp_dir().join(format!("overseer-label-beside-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bob")).unwrap();
    write(&root, "ap31/tracker.os", &tracker("The big tracker"));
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

/// As a page asks: in a scheme, as an admin or not.
fn as_page<T>(documents: &DocumentRoot, who: &str, f: impl FnOnce() -> T) -> T {
    documents.as_asker(Asker::Person(who.into()), || {
        overseer::environment::as_admin(who == "ap31", || overseer::environment::seen_as(Some("dark"), f))
    })
}

#[test]
fn the_label_of_the_document_open_beside_is_read_from_the_tree_held() {
    let _serial = serial();
    let (documents, _) = served("held");
    for who in ["ap31", "bob"] {
        let (worked, label) = as_page(&documents, who, || {
            documents.open("ap31/tracker.os").unwrap();
            let worked = overseer::resolver::times_worked_out_whole();
            let open = documents.open_beside("ap31/tracker.os");
            (overseer::resolver::times_worked_out_whole() - worked, open.label)
        });
        assert_eq!(label, "The big tracker", "the label {} is told", who);
        assert_eq!(worked, 0, "telling {} of the open tracker worked it out again", who);
    }
}

#[test]
fn the_label_of_the_document_open_beside_follows_its_text() {
    let _serial = serial();
    let (documents, root) = served("moved");
    let label = as_page(&documents, "bob", || {
        documents.open("ap31/tracker.os").unwrap();
        documents.open_beside("ap31/tracker.os").label
    });
    assert_eq!(label, "The big tracker");
    write(&root, "ap31/tracker.os", &tracker("Renamed"));
    let label = as_page(&documents, "bob", || documents.open_beside("ap31/tracker.os").label);
    assert_eq!(label, "Renamed", "a label held for the text before it changed");
}
