//! A template is a container or a field, never one of the kinds the engine fills in by their type.
//!
//! An instance's type is its template's name, so an instance of a list, a grid or a mount was
//! made into none of them: its entries stayed as written, it had no cells, and nothing said so.
//! Such a reference is refused, saying why, wherever a template is named.

use crate::common::serial;
use overseer::docmgr::manager::DocumentManager;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::json;

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    nodes
        .iter()
        .find_map(|n| if n.name == name { Some(n) } else { find(&n.children, name) })
}

fn resolved(text: &str) -> Vec<OverseerNode> {
    let mut nodes = overseer::parser::parse_document(text).expect("parses").1;
    overseer::resolver::resolve_document(&mut nodes);
    nodes
}

fn error(nodes: &[OverseerNode], name: &str) -> Option<String> {
    let node = find(nodes, name).unwrap_or_else(|| panic!("no {name}"));
    match node.parameters.get(overseer::bases::ERROR) {
        Some(OverseerValue::String(why)) => Some(why.clone()),
        _ => None,
    }
}

fn why(name: &str, kind: &str) -> Option<String> {
    let a = if kind.starts_with('a') { "an" } else { "a" };
    Some(format!(
        "'{name}' is {a} {kind}, and cannot be a template: put it in a div, and make the div the template"
    ))
}

const KINDS: &[(&str, &str)] = &[
    ("list", "list Made (entry=<Row>) { }"),
    ("grid", "grid Made (entry=int, columns=2, rows=1) { }"),
    ("array", "array Made (entry=int, length=2) { }"),
    ("calendar", "calendar Made (entry=int, period=\"month\") { }"),
    ("chart", "chart Made (height=100) { }"),
    ("mount", "mount Made (source=\"other.os\") { }"),
    ("context", "context Made { string c = \"red\" }"),
    ("plot", "plot Made (x=\"a\", y=\"b\")"),
];

#[test]
fn a_reference_to_each_such_kind_is_refused_wherever_it_stands() {
    let _serial = serial();
    for (kind, template) in KINDS {
        let nodes = resolved(&format!(
            r#"div (hidden=true) {{
    div Row {{ string a = "" }}
    {template}
}}
tab t (label="T") {{
    <Made> one
    <Row, Made> stacked
    list many (entry=<Made>) {{ - {{ }} }}
    grid cells (entry=<Made>, columns=2, rows=1) {{ }}
}}
"#
        ));
        for name in ["one", "stacked", "many", "cells"] {
            assert_eq!(error(&nodes, name), why("Made", kind), "{kind}: {name}");
        }
        let one = find(&nodes, "one").unwrap();
        assert!(one.children.is_empty(), "{kind}: nothing is copied: {:?}", one.children);
        assert!(!one.parameters.contains_key("entry"), "{kind}: nor a parameter");
        let stacked = find(&nodes, "stacked").unwrap();
        assert!(!stacked.parameters.contains_key("entry"), "{kind}: the stack is left out");
        assert!(find(&stacked.children, "a").is_some(), "{kind}: the first is still made");
    }
}

#[test]
fn a_template_made_from_a_list_is_refused_as_the_list_is() {
    let _serial = serial();
    let nodes = resolved(
        r#"div (hidden=true) {
    div Row { string a = "" }
    list Rows (entry=<Row>) { }
    <Rows> More { }
}
tab t (label="T") {
    <More> one
}
"#,
    );
    assert_eq!(error(&nodes, "one"), why("More", "list"));
}

#[test]
fn a_list_of_another_file_is_refused() {
    let _serial = serial();
    let root = std::env::temp_dir().join(format!("overseer_kind_base_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("base.os"),
        "div Row { string a = \"\" }\nlist Rows (entry=<Row>) { }\n<Rows> More { }\n",
    )
    .unwrap();
    let doc = "tab t (label=\"T\") {\n    <base.os/Rows> one\n    <base.os/More> two\n}\n";
    let nodes = DocumentManager::with_document(Some(root.clone()), || resolved(doc));
    assert_eq!(error(&nodes, "one"), why("Rows", "list"));
    assert_eq!(error(&nodes, "two"), why("More", "list"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn containers_fields_and_buttons_are_templates_and_a_list_or_a_context_can_be_a_base() {
    let _serial = serial();
    let nodes = resolved(
        r#"div (hidden=true) {
    div Row { string a = "" }
    div Holder { list inner (entry=<Row>) { } }
    <Holder> Again { }
    tab Page { int n = 1 }
    int Num = 4
    button Go (label="Go") { }
    mark Grip (type="grip")
    context sunset { string c = "red" }
    list Start (entry=<Row>) { - { - a = "s" } }
}
tab t (label="T") {
    <Holder> holder { - inner { - { - a = "q" } } }
    <Again> again
    <Page> page
    <Num> num
    <Go> go
    <Grip> grip
    context evening (base=<sunset>) { }
    <Holder> based { - inner (base=<Start>) }
}
"#,
    );
    for name in ["holder", "again", "page", "num", "go", "grip", "evening", "based"] {
        assert_eq!(error(&nodes, name), None, "{name}");
    }
    let inner = find(&find(&nodes, "holder").unwrap().children, "inner").unwrap();
    assert_eq!(error(std::slice::from_ref(inner), "inner"), None);
    assert_eq!(inner.children[0].node_type, "Row");
    let based = find(&find(&nodes, "based").unwrap().children, "inner").unwrap();
    assert_eq!(error(std::slice::from_ref(based), "inner"), None);
}

const PRESSED: &str = r#"div (hidden=true) {
    div Row { string a = "" }
    list Rows (entry=<Row>) { }
}
tab t (label="T", mutable=true) {
    int n = 0
    <Rows> rows_1 { - { - a = "q" } }
    list many (entry=<Rows>, key="a") { }
    button add (label="Add") { on click { append (list="../many") { - a = "x" } } }
    button ensure (label="Ensure") {
        on click { ensure_in_list (list="../many", key-field="a", key-value="x") }
    }
    button into (label="Into") { on click { append (list="../rows_1") { - a = "x" } } }
    button count (label="Count") { on click { inc (path="../n") = 1 } }
}
"#;

#[test]
fn a_press_that_would_make_one_is_refused_and_a_save_keeps_the_instance() {
    let _serial = serial();
    let root = std::env::temp_dir().join(format!("overseer_kind_press_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), PRESSED).unwrap();
    overseer::viewstate::forget_all();
    let service = DocumentRoot::new(&root).expect("open the root");
    let press = |button: &str| {
        service.command_for(
            "alice",
            Some("d.os"),
            "run_overseer_event",
            &json!({ "node_path": ["t", button], "event_name": "click" }),
        )
    };
    for button in ["add", "ensure"] {
        let said = format!("{:?}", press(button).expect_err("the press is refused"));
        assert!(said.contains(&why("Rows", "list").unwrap()), "{button}: {said}");
    }
    let said = press("into");
    assert!(said.is_err(), "an append to what is no list is refused");
    assert_eq!(std::fs::read_to_string(root.join("d.os")).unwrap(), PRESSED);
    press("count").expect("the press");
    assert_eq!(
        std::fs::read_to_string(root.join("d.os")).unwrap(),
        PRESSED.replace("int n = 0", "int n = 1")
    );
    let _ = std::fs::remove_dir_all(&root);
}
