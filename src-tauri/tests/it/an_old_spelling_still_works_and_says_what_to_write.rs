//! A spelling read for a while still does what it did, and the node that writes it carries a
//! problem naming the spelling to write instead - on the button or field that holds it, when it is
//! written in an action. The spelling kept carries none, and a save keeps the bytes of the rest.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::server::DocumentRoot;
use overseer::spellings::PROBLEM;
use overseer::types::{OverseerNode, OverseerValue};

const DOC: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Item {
            string name = ""
        }
    }

    list Days (entry=<Item>, key="name", key_precision="day") {}
    list Kept (entry=<Item>, key="name", keyPrecision="day") {}
    list Items (entry=<Item>, key="name") {
        - { - name = "a" }
        - { - name = "b" }
    }

    timestamp later = null
    checkbox ticked = false
    bool kept_tick = false
    string wide (horizontal-size="10em") = ""
    string boxed (border="1px solid red") = ""
    string heavier (font-weight="bolder") = ""
    string lighter_one (font-weight="lighter") = ""
    string bold_one (font-weight="bold", width="10em") = ""
    mount m (source="nowhere.os", preload=true)
    mount kept_mount (source="nowhere.os", lazy=false)
    calendar Old (entry=int, span="day", at="2026-11-05", layout="day") {}
    calendar Current (entry=int, period="day", at="2026-11-05", view="day") {}
    string wide_cell (span="row") = ""

    button stamp {
        on click {
            set_now_ts (path="../later", offsetSeconds=3600)
        }
    }
    button add_to {
        on click {
            append (to="../Items") { - name = "c" }
        }
    }
    button add_list {
        on click {
            append (list="../Items") { - name = "d" }
        }
    }
    button take {
        on click {
            remove_from_list (from="../Items", keyField="name", keyValue="a")
        }
    }
    button front {
        on click {
            ensure_in_list (list="../Items", keyField="name", keyValue="z", template="<Item>", position="prepend")
        }
    }
    button front_kept {
        on click {
            ensure_in_list (list="../Items", keyField="name", keyValue="y", template="<Item>", position="first")
        }
    }
}
"#;

fn document() -> Vec<OverseerNode> {
    overseer::source_registry::SourceRegistry::reset();
    let mut nodes = parse_document(DOC).expect("parse").1;
    resolver::resolve_document(&mut nodes);
    nodes
}

fn node<'a>(nodes: &'a [OverseerNode], name: &str) -> &'a OverseerNode {
    nodes[0].children.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no `{}`", name))
}

fn problem(nodes: &[OverseerNode], name: &str) -> Option<String> {
    match node(nodes, name).parameters.get(PROBLEM) {
        Some(OverseerValue::String(s)) => Some(s.clone()),
        _ => None,
    }
}

fn says(nodes: &[OverseerNode], name: &str, old: &str, write: &str) {
    let said = problem(nodes, name).unwrap_or_else(|| panic!("`{}` carries no problem", name));
    assert!(said.contains(old) && said.contains(&format!("write {}", write)), "`{}` says: {}", name, said);
}

fn press(nodes: &mut Vec<OverseerNode>, button: &str) {
    ActionExecutor::execute_event(nodes, &["t".to_string(), button.to_string()], "click")
        .unwrap_or_else(|e| panic!("`{}` was refused: {:?}", button, e));
    resolver::resolve_document(nodes);
}

fn names(nodes: &[OverseerNode]) -> Vec<String> {
    node(nodes, "Items")
        .children
        .iter()
        .filter_map(|e| e.children.iter().find(|c| c.name == "name"))
        .filter_map(|f| match f.parameters.get("value").or_else(|| f.parameters.get("_computed_value")) {
            Some(OverseerValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn each_old_spelling_names_the_one_to_write() {
    let _guard = serial();
    let nodes = document();
    says(&nodes, "Days", "key_precision=", "keyPrecision");
    says(&nodes, "stamp", "offsetSeconds=", "offset");
    says(&nodes, "add_to", "to=", "list");
    says(&nodes, "take", "remove_from_list", "remove");
    says(&nodes, "front", "position=\"prepend\"", "position=\"first\"");
    says(&nodes, "ticked", "checkbox", "bool");
    says(&nodes, "wide", "horizontal-size=", "width");
    says(&nodes, "boxed", "border=", "border-style");
    says(&nodes, "heavier", "font-weight=\"bolder\"", "font-weight=\"bold\"");
    says(&nodes, "lighter_one", "font-weight=\"lighter\"", "font-weight=\"normal\"");
    says(&nodes, "m", "preload=", "lazy=false");
    says(&nodes, "Old", "span=", "period");
    says(&nodes, "Old", "layout=", "view");
}

#[test]
fn an_old_calendar_spelling_draws_the_same_range() {
    let _guard = serial();
    let nodes = document();
    let days = |name: &str| node(&nodes, name).children.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
    assert_eq!(days("Old"), days("Current"));
    assert!(days("Old").contains(&"2026-11-05".to_string()), "the day is missing: {:?}", days("Old"));
    assert!(days("Old").len() == 1, "more than the day: {:?}", days("Old"));
}

#[test]
fn the_spellings_kept_carry_no_problem() {
    let _guard = serial();
    let nodes = document();
    for name in ["Kept", "Items", "add_list", "front_kept", "kept_tick", "bold_one", "kept_mount", "later", "Current", "wide_cell"] {
        assert_eq!(problem(&nodes, name), None, "`{}` carries a problem", name);
    }
}

#[test]
fn a_problem_in_an_action_is_said_on_its_button_alone() {
    let _guard = serial();
    let nodes = document();
    let stamp = node(&nodes, "stamp");
    let on = stamp.children.iter().find(|c| c.node_type == "on").expect("the event");
    assert!(on.parameters.get(PROBLEM).is_none());
    assert!(on.children.iter().all(|a| a.parameters.get(PROBLEM).is_none()));
}

#[test]
fn the_old_action_spellings_still_do_what_they_did() {
    let _guard = serial();
    let mut nodes = document();

    press(&mut nodes, "add_to");
    assert_eq!(names(&nodes), ["a", "b", "c"]);
    press(&mut nodes, "take");
    assert_eq!(names(&nodes), ["b", "c"]);
    press(&mut nodes, "front");
    assert_eq!(names(&nodes), ["z", "b", "c"]);

    press(&mut nodes, "stamp");
    let later = match node(&nodes, "later").parameters.get("value") {
        Some(OverseerValue::Timestamp(s)) | Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("no moment was set: {:?}", other),
    };
    let at = chrono::DateTime::parse_from_rfc3339(&later).expect("a moment");
    let ahead = at.signed_duration_since(chrono::Utc::now()).num_seconds();
    assert!((3500..=3700).contains(&ahead), "the moment is {} seconds ahead", ahead);
}

#[test]
fn a_checkbox_is_still_a_bool() {
    let _guard = serial();
    let nodes = document();
    let ticked = node(&nodes, "ticked");
    assert!(matches!(
        ticked.parameters.get("value").or_else(|| ticked.parameters.get("_computed_value")),
        Some(OverseerValue::Boolean(false))
    ));
}

#[test]
fn a_document_with_an_old_spelling_saves_as_it_was_written() {
    let _guard = serial();
    let root = std::env::temp_dir().join(format!("overseer_old_spellings_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOC).unwrap();
    DocumentRoot::new(&root).unwrap().run_event("d.os", "t/add_list", "click").expect("the press");
    let saved = std::fs::read_to_string(root.join("d.os")).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert!(!saved.contains("_spelling"), "the problem was written:\n{}", saved);
    let expected = DOC.replace(
        "        - { - name = \"b\" }\n    }",
        "        - { - name = \"b\" }\n        - {\n            - name = \"d\"\n        }\n    }",
    );
    assert_eq!(saved, expected);
}

fn any_problem(nodes: &[OverseerNode]) -> Option<String> {
    nodes.iter().find_map(|n| match n.parameters.get(PROBLEM) {
        Some(OverseerValue::String(s)) => Some(format!("{}: {}", n.name, s)),
        _ => any_problem(&n.children),
    })
}

#[test]
fn a_themes_checkbox_kind_is_a_look_and_no_old_spelling() {
    let _guard = serial();
    overseer::source_registry::SourceRegistry::reset();
    let text = r#"context theme {
    - checkbox {
        - style = "switch"
    }
}
tab t (mutable=true) {
    bool done = false
}
"#;
    let mut nodes = parse_document(text).expect("parse").1;
    resolver::resolve_document(&mut nodes);
    assert_eq!(any_problem(&nodes), None);
}
