//! A template inside the node an instance brings in from a base is one of the document's own: what
//! the instance's block writes onto it is what the base's lists, instances and actions inside the
//! instance make their entries from, and what a bare reference to it names.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::{Path, PathBuf};

const BASE: &str = r##"tab base {
    div (hidden=true) {
        div Card {
            string name = ""
        }
    }
    list Items (entry=<Card>, key="name") {
    }
    button add {
        on click {
            append (list="../Items") {
                - name = "pressed"
            }
        }
    }
}
"##;

fn folder(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "overseer_base_override_{}_{}",
        std::process::id(),
        test
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

fn read(root: &Path, address: &str) -> Option<OverseerValue> {
    let service = DocumentRoot::new(root).unwrap();
    let found = service.read_at("d.os", address).ok()?;
    let params = &found.node.parameters;
    params.get("_computed_value").or_else(|| params.get("value")).cloned()
}

fn node_type(root: &Path, address: &str) -> Option<String> {
    let service = DocumentRoot::new(root).unwrap();
    let found = service.read_at("d.os", address).ok()?;
    Some(found.node.node_type.to_string())
}

fn text(value: &str) -> Option<OverseerValue> {
    Some(OverseerValue::String(value.to_string()))
}

const DERIVED: &str = r##"<base.os/base> base (mutable=true) {
    - Card {
        +string extra = "x"
    }
    - Items {
        - {
            - name = "a"
        }
        - {
            - name = "b"
            - extra = "y"
        }
    }
}
"##;

#[test]
fn the_bases_list_makes_its_entries_from_the_overridden_template() {
    let _guard = serial();
    let root = folder("entries", &[("base.os", BASE), ("d.os", DERIVED)]);
    assert_eq!(read(&root, "base/Card/extra"), text("x"));
    assert_eq!(read(&root, "base/Items/[a]/name"), text("a"));
    assert_eq!(read(&root, "base/Items/[a]/extra"), text("x"));
    assert_eq!(read(&root, "base/Items/[b]/extra"), text("y"));
    // Written onto the template's field, so typed as it is rather than kept untyped.
    assert_eq!(node_type(&root, "base/Items/[b]/extra").as_deref(), Some("string"));
}

#[test]
fn an_entry_added_to_the_bases_list_is_made_from_the_overridden_template() {
    let _guard = serial();
    let root = folder("append", &[("base.os", BASE), ("d.os", DERIVED)]);
    let service = DocumentRoot::new(&root).unwrap();
    let mut fields = std::collections::HashMap::new();
    fields.insert("name".to_string(), OverseerValue::String("c".into()));
    fields.insert("extra".to_string(), OverseerValue::String("z".into()));
    service.append_at("d.os", "base/Items", &fields).expect("the append was refused");
    assert_eq!(read(&root, "base/Items/[c]/extra"), text("z"));

    overseer::app_api::forget_baseline();
    service.run_event("d.os", "base/add", "click").expect("the press was refused");
    assert_eq!(read(&root, "base/Items/[pressed]/extra"), text("x"));

    // Nothing of where the template was found comes into the file.
    let saved = std::fs::read_to_string(root.join("d.os")).unwrap();
    assert!(!saved.contains("overseer_base_override"), "{}", saved);
    assert!(!saved.contains("entry="), "{}", saved);
    // The template's value is the entry's, and only the entries that wrote their own write it.
    assert_eq!(saved.matches("extra").count(), 3, "{}", saved);
    assert!(saved.starts_with(&DERIVED[..DERIVED.len() - "    }\n}\n".len()]), "{}", saved);
}

#[test]
fn a_bare_reference_names_the_overridden_template() {
    let _guard = serial();
    let doc = r##"<base.os/base> base {
    - Card {
        +string extra = "x"
    }
    +div (hidden=true) {
        <Card> Movie {
            +string year = ""
        }
    }
}
<Card> loose {
}
"##;
    let root = folder("bare", &[("base.os", BASE), ("d.os", doc)]);
    assert_eq!(read(&root, "base/Movie/name"), text(""));
    assert_eq!(read(&root, "base/Movie/extra"), text("x"));
    assert_eq!(read(&root, "base/Movie/year"), text(""));
    assert_eq!(read(&root, "loose/name"), text(""));
    assert_eq!(read(&root, "loose/extra"), text("x"));
}

#[test]
fn two_instances_of_one_base_keep_their_own_templates() {
    let _guard = serial();
    let doc = r##"<base.os/base> one {
    - Card {
        +string extra = "1"
    }
    - Items {
        - {
            - name = "a"
        }
    }
}
<base.os/base> two {
    - Items {
        - {
            - name = "a"
        }
    }
}
<base.os/base> three {
    - Card {
        +string other = "3"
    }
    - Items {
        - {
            - name = "a"
        }
    }
}
"##;
    let root = folder("two", &[("base.os", BASE), ("d.os", doc)]);
    assert_eq!(read(&root, "one/Items/[a]/extra"), text("1"));
    assert_eq!(read(&root, "two/Items/[a]/name"), text("a"));
    assert_eq!(read(&root, "two/Items/[a]/extra"), None);
    assert_eq!(read(&root, "three/Items/[a]/other"), text("3"));
    assert_eq!(read(&root, "three/Items/[a]/extra"), None);
}

#[test]
fn a_document_that_overrides_no_template_is_worked_out_in_one_pass() {
    let _guard = serial();
    let doc = r##"<base.os/base> base {
    - Items {
        - {
            - name = "a"
        }
    }
}
"##;
    let root = folder("one_pass", &[("base.os", BASE), ("d.os", doc)]);
    let content = std::fs::read_to_string(root.join("d.os")).unwrap();
    overseer::docmgr::manager::DocumentManager::with_document(Some(root.to_path_buf()), || {
        let (_rest, mut nodes) = overseer::parser::parse_document(&content).unwrap();
        overseer::resolver::resolve_document(&mut nodes);
        assert_eq!(overseer::resolver::template_passes_taken(), 1);
    });
    assert_eq!(read(&root, "base/Items/[a]/name"), text("a"));
}
