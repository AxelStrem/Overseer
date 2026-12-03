//! A document made from another one's node can append into a list the base gave it without ever
//! having named the list. The append is written the way a person would write it - `- History
//! { ... }`, an override of the base's list - and the entry holds only what differs from the
//! list's template.
//!
//! It used to come out as `list History { ... }`, a declaration without the base's parameters,
//! because the list was marked as written but not as written with a dash. And a line of the
//! press's block that gave the template's own value, `- commentary = ""`, was written too: the
//! check that leaves such a line out counted a mark of the resolver as a second parameter.

use crate::common::serial;
use overseer::server::DocumentRoot;
use std::path::{Path, PathBuf};

const BASE: &str = r##"tab shop (label="Shop", mutable=true) {
    div (hidden=true) {
        div Bought {
            string handle = ""
            int amount = 1
            string commentary = ""
        }
    }

    string commentary = ""

    button buy {
        on click {
            append (list="/shop/History") {
                - handle = "milk"
                - amount = 2
                - commentary = $(commentary)
            }
        }
    }

    button first {
        on click {
            prepend (list="/shop/History") {
                - handle = "bread"
            }
        }
    }

    list History (entry=<Bought>, layout="vertical") { }
}
"##;

const DERIVED: &str = r##"<base.os/shop> shop {
    - commentary = "x"
}
"##;

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_bases_list_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("base.os"), BASE).unwrap();
    std::fs::write(root.join("d.os"), DERIVED).unwrap();
    root
}

fn on_disk(root: &Path, name: &str) -> String {
    std::fs::read_to_string(root.join(name)).unwrap()
}

/// The document as the resolver works it out from the file, written out again.
fn saved_again(root: &Path, name: &str) -> String {
    let content = on_disk(root, name);
    let nodes = overseer::docmgr::manager::DocumentManager::with_document(Some(root.to_path_buf()), || {
        let (_rest, mut nodes) = overseer::parser::parse_document(&content).unwrap();
        overseer::resolver::resolve_document(&mut nodes);
        nodes
    });
    overseer::FileOperations::serialize_nodes(&nodes).unwrap()
}

#[test]
fn an_append_into_a_list_the_document_never_named_writes_an_override_of_it() {
    let _guard = serial();
    let root = folder("append");
    let service = DocumentRoot::new(&root).unwrap();
    service.run_event("d.os", "shop/buy", "click").expect("the press");

    let saved = on_disk(&root, "d.os");
    assert_eq!(
        saved,
        "<base.os/shop> shop {\n    - commentary = \"x\"\n    - History {\n        - {\n            - handle = \"milk\"\n            - amount = 2\n            - commentary = \"x\"\n        }\n    }\n}\n",
        "{}",
        saved
    );
    assert_eq!(saved_again(&root, "d.os"), saved);

    // A second press goes into the override the first one wrote.
    service.run_event("d.os", "shop/first", "click").expect("the second press");
    let saved = on_disk(&root, "d.os");
    assert!(saved.contains("    - History {\n        - {\n            - handle = \"bread\"\n        }\n"), "{}", saved);
    assert!(!saved.contains("list History"), "{}", saved);
    assert_eq!(saved_again(&root, "d.os"), saved);
}

#[test]
fn a_prepend_into_a_list_the_document_never_named_writes_an_override_of_it() {
    let _guard = serial();
    let root = folder("prepend");
    let service = DocumentRoot::new(&root).unwrap();
    service.run_event("d.os", "shop/first", "click").expect("the press");

    let saved = on_disk(&root, "d.os");
    assert_eq!(
        saved,
        "<base.os/shop> shop {\n    - commentary = \"x\"\n    - History {\n        - {\n            - handle = \"bread\"\n        }\n    }\n}\n",
        "{}",
        saved
    );
    assert_eq!(saved_again(&root, "d.os"), saved);
}

#[test]
fn a_line_of_the_press_giving_the_templates_own_value_is_not_written() {
    let _guard = serial();
    let root = folder("default");
    let service = DocumentRoot::new(&root).unwrap();
    service.run_event("base.os", "shop/buy", "click").expect("the press");

    let saved = on_disk(&root, "base.os");
    assert!(
        saved.contains(
            "    list History (entry=<Bought>, layout=\"vertical\") {\n        - {\n            - handle = \"milk\"\n            - amount = 2\n        }\n    }\n"
        ),
        "{}",
        saved
    );
    assert_eq!(saved_again(&root, "base.os"), saved);
}
