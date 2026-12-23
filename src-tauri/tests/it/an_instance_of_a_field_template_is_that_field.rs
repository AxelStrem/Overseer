//! An instance of a template that is a field is that field wherever the engine asks what a node
//! is, though its type is its template's name.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::json;

const DOCUMENT: &str = r#"tab main (label="M", mutable=true) {
    div (hidden=true) {
        tags Kinds (options="a,b,c") = ""
        textbox Box = ""
        int Num (label="Num") = 4
        button Go (label="Go") { }
        div Thing {
            string name = ""
            <Num> size
            <Kinds> kinds
        }
    }

    <Kinds> picked = "a,b"
    int how_many = $(picked.count())
    int with_a = $(Things.filter(|x| x/kinds.filter(|k| k == "a").count() > 0).count())

    list Things (entry=<Thing>, key="name") {
        - {
            - name = "one"
            - size = 7
            - kinds = "a,c"
        }
    }

    div Form {
        <Box> name
        <Box> size
        <Box> kinds
        <Go> add {
            on click {
                append (list="/main/Things", from="..")
            }
        }
    }
}
"#;

fn service(name: &str) -> (std::path::PathBuf, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_field_instance_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    std::fs::write(root.join("d.os"), DOCUMENT).expect("write the document");
    overseer::viewstate::forget_all();
    let service = DocumentRoot::new(&root).expect("open the root");
    (root, service)
}

fn computed(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    let main = nodes.iter().find(|n| n.name == "main").expect("main");
    let field = main.children.iter().find(|n| n.name == name).expect("the field");
    field.parameters.get("_computed_value").cloned()
}

#[test]
fn a_tags_instance_is_read_as_the_tags_it_holds() {
    let _serial = serial();
    let nodes = overseer::app_api::load_document(DOCUMENT.to_string()).expect("open");
    assert_eq!(computed(&nodes, "how_many"), Some(OverseerValue::Integer(2)));
    assert_eq!(computed(&nodes, "with_a"), Some(OverseerValue::Integer(1)));
}

#[test]
fn a_form_of_instances_fills_an_entry_whose_fields_are_instances() {
    let _serial = serial();
    let (root, service) = service("form");
    let form = |field: &str| vec!["main".to_string(), "Form".into(), field.into()];
    let typed: Vec<_> = [("name", "two"), ("size", "9"), ("kinds", "b")]
        .iter()
        .map(|(field, text)| json!({ "node_path": form(field), "value": { "String": text } }))
        .collect();
    service
        .command_for(
            "alice",
            Some("d.os"),
            "run_overseer_event",
            &json!({ "node_path": form("add"), "event_name": "click", "typed": typed }),
        )
        .expect("the press was refused");
    let text = std::fs::read_to_string(root.join("d.os")).expect("read");
    for line in ["- name = \"two\"", "- size = 9", "- kinds = \"b\""] {
        assert!(text.contains(line), "no {line}:\n{text}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

const WRITTEN: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        int Num (label="Num") = 4
        enum Kind (vocabulary="a, b") = "a" {
            on change {
                inc (path="../../changes") = 1
            }
        }
        div Card {
            <Num> size
        }
    }
    int changes = 0
    <Num> plain
    <Num> labelled (label="L") // kept
    <Num> stated = 7
    <Kind> kind
    <Kind> noted (label="K") // kept

    <Card> card
    button press {
        on click {
            set (path="../plain") = 9
        }
    }
}
"#;

fn edited(address: &str, value: OverseerValue) -> String {
    let mut changed = std::collections::HashMap::new();
    changed.insert(address.to_string(), value);
    let nodes = overseer::app_api::resolve_selective(WRITTEN.to_string(), vec![address.to_string()], Some(changed))
        .expect("the edit");
    overseer::file_ops::FileOperations::serialize_nodes(&nodes).expect("save")
}

#[test]
fn a_value_set_from_the_page_is_written_on_the_instances_own_line() {
    let _serial = serial();
    for (address, from, to) in [
        ("t/plain", "<Num> plain\n", "<Num> plain = 5\n"),
        ("t/labelled", "<Num> labelled (label=\"L\") // kept\n", "<Num> labelled (label=\"L\") = 5 // kept\n"),
        ("t/stated", "<Num> stated = 7\n", "<Num> stated = 5\n"),
    ] {
        assert_eq!(edited(address, OverseerValue::Integer(5)), WRITTEN.replace(from, to), "{address}");
    }
}

#[test]
fn a_value_set_on_an_instance_whose_template_has_a_block_keeps_the_instance() {
    let _serial = serial();
    let saved = edited("t/kind", OverseerValue::String("b".into()));
    assert_eq!(saved, WRITTEN.replace("<Kind> kind\n", "<Kind> kind = \"b\"\n"));
    let saved = edited("t/noted", OverseerValue::String("b".into()));
    assert_eq!(saved, WRITTEN.replace("(label=\"K\") //", "(label=\"K\") = \"b\" //"));
}

#[test]
fn an_instance_a_template_holds_is_overridden_in_the_block_of_what_was_made() {
    let _serial = serial();
    let saved = edited("t/card/size", OverseerValue::Integer(5));
    assert_eq!(saved, WRITTEN.replace("<Card> card\n", "<Card> card {\n        - size = 5\n    }\n"));
}

#[test]
fn a_value_set_by_a_press_is_written_on_the_instances_own_line() {
    let _serial = serial();
    let mut nodes = overseer::app_api::load_document(WRITTEN.to_string()).expect("open");
    overseer::app_api::execute_event(&mut nodes, &["t".to_string(), "press".to_string()], "click").expect("press");
    let saved = overseer::file_ops::FileOperations::serialize_nodes(&nodes).expect("save");
    assert_eq!(saved, WRITTEN.replace("<Num> plain\n", "<Num> plain = 9\n"));
}
