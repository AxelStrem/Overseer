//! A list entry, `- { ... }` or `- { }`, and an instance, `<Card> one { ... }`, are made from
//! their template the same way: the template's type and parameters, each marked as the
//! template's, and copies of its children marked as the template's - so the writer leaves out
//! whatever was not written, and keeps whatever was. An entry written as a value alone,
//! `- "a"`, carries no such marks, and is written back as its value.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::{Path, PathBuf};

const DOC: &str = r##"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Card (layout="horizontal") {
            string title (width=40%) = ""
            int size = 1
        }
        div Fancy (background="#eee") {
            string ribbon = "gold"
        }
        string Tag (color="red") = ""
    }

    list Cards (entry=<Card>) {
        - {
            - title = "full"
        }
        - {
            - title (width=50%) = "styled"
        }
        - { }
        - <Fancy> { }
    }
    list Tags (entry=<Tag>) {
        - "a"
    }
    <Card> one {
        - title = "one"
    }
    <Card> two { }
    <Card> three {
        - title (width=50%) = "styled"
    }
}
"##;

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_made_alike_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOC).unwrap();
    root
}

fn on_disk(root: &Path) -> String {
    std::fs::read_to_string(root.join("d.os")).unwrap()
}

fn loaded() -> Vec<OverseerNode> {
    overseer::app_api::load_document(DOC.to_string()).unwrap()
}

fn at<'a>(nodes: &'a [OverseerNode], address: &str) -> &'a OverseerNode {
    overseer::addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {}", address))
}

fn has(node: &OverseerNode, key: &str) -> bool {
    node.parameters.contains_key(key)
}

#[test]
fn a_save_gives_back_what_was_written() {
    let _guard = serial();
    let saved = overseer::OverseerFileHandler::serialize_nodes(&loaded()).unwrap();
    assert_eq!(saved, DOC);
}

#[test]
fn every_entry_with_a_block_and_every_instance_is_marked_as_made_from_its_template() {
    let _guard = serial();
    let nodes = loaded();
    for address in ["t/Cards/Card__1", "t/Cards/Card__3", "t/Cards/Card__4", "t/one", "t/two"] {
        let made = at(&nodes, address);
        assert_eq!(made.node_type.as_str(), "Card", "{}", address);
        assert_eq!(
            made.parameters.get("_original_type"),
            Some(&OverseerValue::String("div".into())),
            "{}",
            address
        );
        assert!(has(made, "_from_template"), "{}", address);
        assert!(has(made, "_template_layout"), "{}", address);

        let size = at(&nodes, &format!("{}/size", address));
        assert!(has(size, "_template_node"), "{}/size", address);
        assert!(has(size, "_template_value"), "{}/size", address);
        assert!(!has(size, "_explicit_child_override"), "{}/size", address);
    }
}

#[test]
fn a_style_written_beside_a_value_is_the_entrys_own_in_a_list_as_in_an_instance() {
    let _guard = serial();
    let nodes = loaded();
    for address in ["t/Cards/Card__2/title", "t/three/title"] {
        assert!(!has(at(&nodes, address), "_template_width"), "{}", address);
    }
    for address in ["t/Cards/Card__1/title", "t/one/title"] {
        assert!(has(at(&nodes, address), "_template_width"), "{}", address);
    }
}

#[test]
fn an_edit_beside_a_style_an_entry_wrote_keeps_the_style() {
    let _guard = serial();
    let root = folder("style");
    let service = DocumentRoot::new(&root).unwrap();
    for address in ["t/Cards/Card__2/title", "t/three/title"] {
        service.set_at("d.os", address, OverseerValue::String("z".into())).unwrap();
    }
    let expected = DOC.replace(
        "- title (width=50%) = \"styled\"",
        "- title (width=50%) = \"z\"",
    );
    assert_eq!(on_disk(&root), expected);
}

#[test]
fn an_entry_written_as_a_value_is_written_back_as_one() {
    let _guard = serial();
    let nodes = loaded();
    let tag = at(&nodes, "t/Tags/Tag__1");
    assert_eq!(tag.parameters.get("value"), Some(&OverseerValue::String("a".into())));
    assert_eq!(tag.parameters.get("color"), Some(&OverseerValue::String("red".into())));
    assert!(!has(tag, "_from_template"));

    let root = folder("value");
    let service = DocumentRoot::new(&root).unwrap();
    service.set_at("d.os", "t/Tags/Tag__1", OverseerValue::String("z".into())).unwrap();
    assert_eq!(on_disk(&root), DOC.replace("        - \"a\"\n", "        - \"z\"\n"));
}

#[test]
fn an_empty_entry_stacked_on_another_template_has_both() {
    let _guard = serial();
    let nodes = loaded();
    let entry = at(&nodes, "t/Cards/Card__4");
    assert!(has(entry, overseer::bases::STACKED));
    assert!(has(entry, "_template_background"));
    assert_eq!(
        at(&nodes, "t/Cards/Card__4/ribbon").parameters.get("value"),
        Some(&OverseerValue::String("gold".into()))
    );

    let root = folder("stacked");
    let service = DocumentRoot::new(&root).unwrap();
    service.set_at("d.os", "t/Cards/Card__4/size", OverseerValue::Integer(9)).unwrap();
    assert_eq!(
        on_disk(&root),
        DOC.replace("        - <Fancy> { }\n", "        - <Fancy> {\n            - size = 9\n        }\n")
    );
}
