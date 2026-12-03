//! A document made from a base can give one of the base's lists another entry template,
//! `- Items (entry=<...>)`, and a write to the list keeps it.
//!
//! The base's `entry=` came into the document marked as the base's, and the document's own took
//! its place without the mark going, so the writer left it out as the base's to say: the first
//! write saved `- Items  {`, and the document was read from the base's template again.

use crate::common::serial;
use overseer::server::DocumentRoot;
use std::path::{Path, PathBuf};

const BASE: &str = r##"tab base (mutable=true) {
    div (hidden=true) {
        div Card { string name = "" }
        div Other {
            string name = ""
            string extra = "other"
        }
    }
    list Items (entry=<Card>) { }
    button add {
        on click {
            append (list="/base/Items") {
                - name = "b"
            }
        }
    }
}
"##;

const DASHED: &str = r##"<base.os/base> base {
    - Items (entry=<base.os/base/Other>) {
        - {
            - name = "a"
        }
    }
}
"##;

const DECLARED: &str = r##"<base.os/base> base {
    list Items (entry=<base.os/base/Other>) {
        - {
            - name = "a"
        }
    }
}
"##;

fn folder(test: &str, document: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_entry_param_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("base.os"), BASE).unwrap();
    std::fs::write(root.join("d.os"), document).unwrap();
    root
}

/// Whether every entry of the document's list was made from `Other`, which alone has `extra`.
fn made_from_other(root: &Path) -> bool {
    let service = DocumentRoot::new(root).unwrap();
    let list = service.read_at("d.os", "base/Items").expect("the list").node;
    !list.children.is_empty()
        && list.children.iter().all(|entry| entry.children.iter().any(|c| c.name == "extra"))
}

fn pressed_and_saved(test: &str, document: &str, header: &str) {
    let _guard = serial();
    let root = folder(test, document);
    assert!(made_from_other(&root), "the entries are made from the document's template");
    DocumentRoot::new(&root).unwrap().run_event("d.os", "base/add", "click").expect("the press");

    let saved = std::fs::read_to_string(root.join("d.os")).unwrap();
    assert!(saved.contains(header), "the list keeps the template it was given:\n{}", saved);
    assert!(saved.contains("- name = \"b\""), "the new entry is written:\n{}", saved);
    assert!(made_from_other(&root), "read again, the entries are made from the document's template:\n{}", saved);
}

#[test]
fn a_write_keeps_the_entry_template_given_to_a_dashed_list() {
    pressed_and_saved("dashed", DASHED, "- Items (entry=<base.os/base/Other>) {");
}

#[test]
fn a_write_keeps_the_entry_template_given_to_a_declared_list() {
    pressed_and_saved("declared", DECLARED, "list Items (entry=<base.os/base/Other>) {");
}
