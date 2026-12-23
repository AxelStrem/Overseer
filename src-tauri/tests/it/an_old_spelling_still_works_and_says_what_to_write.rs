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
    list Camel (entry=<Item>, key="name", keyPrecision="day") {}
    list Kept (entry=<Item>, key="name", key-precision="day") {}
    list Sorted (entry=<Item>, key="name", sort_by=$(|x| x/name)) {
        - { - name = "b" }
        - { - name = "a" }
    }
    list SortedKept (entry=<Item>, key="name", sort-by=$(|x| x/name)) {
        - { - name = "b" }
        - { - name = "a" }
    }
    list Emptied (entry=<Item>, key="name") {
        - { - name = "e" }
    }
    list EmptiedKept (entry=<Item>, key="name") {
        - { - name = "e" }
    }
    div copied {
        string name = ""
    }
    div source {
        string name = "s"
    }
    string lifted (on_top=true) = ""
    string lifted_kept (on-top=true) = ""
    list Items (entry=<Item>, key="name") {
        - { - name = "a" }
        - { - name = "b" }
    }

    timestamp later = null
    timestamp stamped = null
    date dated = null
    bool watched = false {
        on toggle {
            set (path="../toggles") = $(../toggles + 1)
        }
    }
    bool ticked_on = false {
        on check {
            set (path="../toggles") = $(../toggles + 1)
        }
        on uncheck {
            set (path="../toggles") = $(../toggles + 1)
        }
    }
    bool watched_kept = false {
        on change {
            set (path="../toggles") = $(../toggles + 1)
        }
    }
    int toggles = 0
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
    string swatch (kind="color") = "teal"
    string swatch_kept (view="color") = "teal"
    textbox code (kind="secret") = ""
    textbox code_kept (view="secret") = ""
    timestamp since (mode="elapsed", format="long") = "2026-11-01T10:00:00Z"
    timestamp since_kept (format="elapsed", clock="long") = "2026-11-01T10:00:00Z"
    timestamp until_kept (format="remaining") = "2026-12-01T10:00:00Z"

    button stamp {
        on click {
            set_now_ts (path="../later", offsetSeconds=3600)
        }
    }
    button stamp_now {
        on click {
            set_now_ts (path="../stamped")
        }
    }
    button date_now {
        on click {
            set_now (path="../dated")
        }
    }
    button stamp_kept {
        on click {
            set (path="../stamped") = $(date_add_hours(now(), 3600 / 3600))
        }
    }
    button add_any {
        on click {
            ensure_in_list (list="../Items", key-value="w")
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
            ensure_in_list (list="../Items", key-field="name", key-value="y", template="<Item>", position="first")
        }
    }
    button take_from {
        on click {
            remove (from="../Items", key-field="name", key-value="b")
        }
    }
    button empty {
        on click {
            clear_list (path="../Emptied")
        }
    }
    button empty_kept {
        on click {
            clear_list (list="../EmptiedKept")
        }
    }
    button move_kept {
        on click {
            move (from="../Items", key-field="name", key-value="a", to="../Emptied")
        }
    }
    button copy_from_kept {
        on click {
            append (list="../Items", from="../source")
        }
    }
    button copy {
        on click {
            set (path="../copied", fromList="../Items", keyField="name", keyValue="b")
        }
    }
    button copy_path {
        on click {
            set (path="../copied", fromPath="../source")
        }
    }
    button copy_kept {
        on click {
            set (path="../copied", from-list="../Items", key-field="name", key-value="b")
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
    says(&nodes, "Days", "key_precision=", "key-precision");
    says(&nodes, "Camel", "keyPrecision=", "key-precision");
    says(&nodes, "Sorted", "sort_by=", "sort-by");
    says(&nodes, "lifted", "on_top=", "on-top");
    says(&nodes, "take", "keyField=", "key-field");
    says(&nodes, "take", "keyValue=", "key-value");
    says(&nodes, "copy", "fromList=", "from-list");
    says(&nodes, "take", "from=", "list");
    says(&nodes, "take_from", "from=", "list");
    says(&nodes, "empty", "path=", "list");
    says(&nodes, "copy_path", "fromPath=", "from-path");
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
    says(&nodes, "stamp", "set_now_ts", "set (path=...) = $(now())");
    says(&nodes, "stamp_now", "set_now_ts", "set (path=...) = $(now())");
    says(&nodes, "date_now", "set_now", "set (path=...) = $(today())");
    says(&nodes, "watched", "on toggle", "on change");
    says(&nodes, "ticked_on", "on check", "on change");
    says(&nodes, "ticked_on", "on uncheck", "on change");
    says(&nodes, "swatch", "kind=", "view");
    says(&nodes, "code", "kind=", "view");
    says(&nodes, "since", "mode=", "format=\"elapsed\" or \"remaining\", with a clock style in clock=");
}

#[test]
fn a_secret_by_either_spelling_is_a_secret() {
    let _guard = serial();
    let nodes = document();
    assert!(overseer::actions::is_secret_box(node(&nodes, "code")));
    assert!(overseer::actions::is_secret_box(node(&nodes, "code_kept")));
    assert!(!overseer::actions::is_secret_box(node(&nodes, "swatch_kept")));
}

#[test]
fn an_old_calendar_spelling_draws_the_same_range() {
    let _guard = serial();
    let nodes = document();
    let days = |name: &str| node(&nodes, name).children.iter().map(|d| d.name.to_string()).collect::<Vec<_>>();
    assert_eq!(days("Old"), days("Current"));
    assert!(days("Old").contains(&"2026-11-05".to_string()), "the day is missing: {:?}", days("Old"));
    assert!(days("Old").len() == 1, "more than the day: {:?}", days("Old"));
}

#[test]
fn the_spellings_kept_carry_no_problem() {
    let _guard = serial();
    let nodes = document();
    for name in ["Kept", "Items", "add_list", "front_kept", "SortedKept", "lifted_kept", "copy_kept", "empty_kept", "move_kept", "copy_from_kept", "kept_tick", "bold_one", "kept_mount", "later", "Current", "wide_cell", "stamp_kept", "add_any", "watched_kept", "swatch_kept", "code_kept", "since_kept", "until_kept"] {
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

    press(&mut nodes, "date_now");
    assert!(
        matches!(node(&nodes, "dated").parameters.get("value"), Some(OverseerValue::Date(_))),
        "set_now set no date: {:?}",
        node(&nodes, "dated").parameters.get("value")
    );
}

/// How many seconds from now the moment `stamped` holds is.
fn stamped_ahead(nodes: &[OverseerNode]) -> i64 {
    let at = match node(nodes, "stamped").parameters.get("value") {
        Some(OverseerValue::Timestamp(s)) | Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("no moment was set: {:?}", other),
    };
    let at = chrono::DateTime::parse_from_rfc3339(&at).expect("a moment");
    at.signed_duration_since(chrono::Utc::now()).num_seconds()
}

#[test]
fn set_with_now_does_what_set_now_ts_did() {
    let _guard = serial();
    let mut nodes = document();
    press(&mut nodes, "stamp_now");
    assert!(stamped_ahead(&nodes).abs() < 60, "set_now_ts is {} seconds off", stamped_ahead(&nodes));
    press(&mut nodes, "stamp_kept");
    assert!((3590..=3610).contains(&stamped_ahead(&nodes)), "the offset is {} seconds", stamped_ahead(&nodes));
}

#[test]
fn ensure_in_list_without_a_template_takes_the_lists_own() {
    let _guard = serial();
    let mut nodes = document();
    press(&mut nodes, "add_any");
    assert_eq!(names(&nodes), ["a", "b", "w"]);
    press(&mut nodes, "add_any");
    assert_eq!(names(&nodes), ["a", "b", "w"]);
}

#[test]
fn an_old_event_is_said_on_its_field_alone() {
    let _guard = serial();
    let nodes = document();
    let watched = node(&nodes, "watched");
    assert!(watched.children.iter().filter(|c| c.node_type == "on").all(|on| on.parameters.get(PROBLEM).is_none()));
}

/// The sort key each entry of a list was given, in the order the entries are written.
fn sort_keys(nodes: &[OverseerNode], list: &str) -> Vec<String> {
    node(nodes, list)
        .children
        .iter()
        .map(|e| format!("{:?}", e.parameters.get("_ui_sort_key")))
        .collect()
}

#[test]
fn a_list_sorted_by_the_old_spelling_is_sorted_the_same() {
    let _guard = serial();
    let nodes = document();
    assert!(sort_keys(&nodes, "SortedKept").iter().all(|k| k != "None"), "no keys: {:?}", sort_keys(&nodes, "SortedKept"));
    assert_eq!(sort_keys(&nodes, "Sorted"), sort_keys(&nodes, "SortedKept"));
}

/// The name the copied node holds.
fn copied(nodes: &[OverseerNode]) -> String {
    let name = node(nodes, "copied").children.iter().find(|c| c.name == "name").expect("its name");
    match name.parameters.get("value").or_else(|| name.parameters.get("_computed_value")) {
        Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("no name: {:?}", other),
    }
}

#[test]
fn a_copy_by_the_old_spellings_copies_the_same_entry() {
    let _guard = serial();
    let mut nodes = document();
    press(&mut nodes, "copy");
    assert_eq!(copied(&nodes), "b");
    press(&mut nodes, "copy_path");
    assert_eq!(copied(&nodes), "s");
    let mut kept = document();
    press(&mut kept, "copy_kept");
    assert_eq!(copied(&kept), "b");
}

#[test]
fn remove_and_clear_list_by_their_old_spellings_take_the_same_entries() {
    let _guard = serial();
    let mut nodes = document();
    press(&mut nodes, "take_from");
    assert_eq!(names(&nodes), ["a"]);
    press(&mut nodes, "empty");
    press(&mut nodes, "empty_kept");
    assert!(node(&nodes, "Emptied").children.is_empty(), "clear_list (path=) left entries");
    assert!(node(&nodes, "EmptiedKept").children.is_empty(), "clear_list (list=) left entries");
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
