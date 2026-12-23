//! `host/icons` lists the names of the library's icons, keyed by `tag`, each with its `icon`, so
//! that any field holding an icon's name can pick one from them. It is there only for a document
//! that names it: the others are worked out, and sent, without some 7,700 entries. One that names
//! it only as a vocabulary is sent the names as the vocabulary's records, and no entries - one whose
//! picker a template made too, as the drawer's is.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use std::path::PathBuf;

const PICKER: &str = r#"tab profile (mutable=true) {
    enum icon (vocabulary="/host/icons") = "carrot"
    int offered = $(host/icons.count())
    string found = $(host/icons.find(icon)/icon)
}
"#;

const PICKS_ONLY: &str = r#"tab profile (mutable=true) {
    enum icon (vocabulary="/host/icons") = "carrot"
}
"#;

const MENTIONS: &str = r#"tab notes (mutable=true) {
    context vocabulary = "/host/icons"
    tags marks = ""
}
"#;

const MARKED: &str = r#"tab notes (mutable=true) {
    context vocabulary {
        - icons = ":/host/icons"
    }
    tags marks = ""
}
"#;

const FROM_A_TEMPLATE: &str = r#"div (hidden=true) {
    div Profile {
        enum icon (vocabulary="/host/icons") = "carrot"
    }
}

tab account (mutable=true) {
    <Profile> mine { }
}
"#;

const TALKS_ABOUT_THEM: &str = r#"div (hidden=true) {
    div Comment {
        string author = ""
        text body = "nothing yet about host/icons"
    }
}

tab notes (mutable=true) {
    string topic (label="The host/icons list") = "host/icons is long"
    text summary = "Read `/host/icons` only where a picker needs it."
    list Comments (entry=<Comment>) {
        - {
            - author = "owner"
            - body = "Every open sends all of host/icons."
        }
        - { }
    }
}
"#;

const PLAIN: &str = "tab notes (mutable=true) {\n    string kind = $(host/kind)\n}\n";

fn names() -> Vec<String> {
    ["apple", "carrot", "sparkles"].iter().map(|s| s.to_string()).collect()
}

fn served(test: &str) -> (DocumentRoot, PathBuf) {
    let root = std::env::temp_dir().join(format!("overseer-icons-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("profile.os"), PICKER).unwrap();
    std::fs::write(root.join("notes.os"), PLAIN).unwrap();
    std::fs::write(root.join("picks.os"), PICKS_ONLY).unwrap();
    std::fs::write(root.join("mentions.os"), MENTIONS).unwrap();
    std::fs::write(root.join("marked.os"), MARKED).unwrap();
    std::fs::write(root.join("templated.os"), FROM_A_TEMPLATE).unwrap();
    std::fs::write(root.join("talks.os"), TALKS_ABOUT_THEM).unwrap();
    // The names are the process's, as the server sets them from the page it serves when it starts.
    overseer::environment::set_icons(names());
    (DocumentRoot::new(&root).unwrap(), root)
}

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    nodes.iter().find_map(|n| {
        if n.name == name && n.node_type != "context" {
            Some(n)
        } else {
            find(&n.children, name)
        }
    })
}

fn value(nodes: &[OverseerNode], name: &str) -> OverseerValue {
    let node = find(nodes, name).unwrap_or_else(|| panic!("no {}", name));
    assert!(!node.parameters.contains_key(overseer::bases::ERROR), "{}: {:?}", name, node.parameters);
    node.parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
        .cloned()
        .unwrap_or_else(|| panic!("{} has no value", name))
}

fn host(nodes: &[OverseerNode]) -> &OverseerNode {
    nodes
        .iter()
        .find(|n| n.node_type == "context" && n.name == "host")
        .expect("the host's context at the top")
}

#[test]
fn a_document_that_names_host_icons_picks_from_them() {
    let _serial = serial();
    let (documents, _) = served("picker");
    let nodes = documents.open("profile.os").unwrap();
    assert_eq!(value(&nodes, "offered"), OverseerValue::Integer(3));
    assert_eq!(value(&nodes, "found"), OverseerValue::String("carrot".into()));
    let icons = host(&nodes).children.iter().find(|n| n.name == "icons").expect("host/icons");
    assert_eq!(icons.parameters.get("key"), Some(&OverseerValue::String("tag".into())));
    assert_eq!(icons.children.len(), 3);
}

fn records(icons: &OverseerNode) -> serde_json::Value {
    match icons.parameters.get(overseer::resolver::UNREAD_VOCABULARY) {
        Some(OverseerValue::String(text)) => serde_json::from_str(text).unwrap(),
        other => panic!("no records: {:?}", other),
    }
}

#[test]
fn a_document_that_picks_from_them_is_sent_their_names_and_no_entries() {
    let _serial = serial();
    let (documents, _) = served("picks");
    for name in ["picks.os", "mentions.os", "marked.os", "templated.os"] {
        let nodes = documents.open(name).unwrap();
        let icons = host(&nodes).children.iter().find(|n| n.name == "icons").expect("host/icons");
        assert!(icons.children.is_empty(), "{}: {} entries", name, icons.children.len());
        assert_eq!(
            records(icons),
            serde_json::json!([
                { "key": "apple", "icon": "apple" },
                { "key": "carrot", "icon": "carrot" },
                { "key": "sparkles", "icon": "sparkles" },
            ]),
            "{}",
            name
        );
    }
}

#[test]
fn a_document_that_reads_them_in_a_formula_is_sent_the_entries_alone() {
    let _serial = serial();
    let (documents, _) = served("formula");
    let nodes = documents.open("profile.os").unwrap();
    let icons = host(&nodes).children.iter().find(|n| n.name == "icons").expect("host/icons");
    assert!(!icons.parameters.contains_key(overseer::resolver::UNREAD_VOCABULARY));
}

#[test]
fn a_document_that_does_not_name_them_is_worked_out_without_them() {
    let _serial = serial();
    let (documents, _) = served("plain");
    let nodes = documents.open("notes.os").unwrap();
    assert_eq!(value(&nodes, "kind"), OverseerValue::String("browser".into()));
    assert!(host(&nodes).children.iter().all(|n| n.name != "icons"));
}

#[test]
fn the_names_are_read_from_where_the_page_was_built() {
    let _serial = serial();
    let page = std::env::temp_dir().join(format!("overseer-icons-page-{}", std::process::id()));
    std::fs::create_dir_all(page.join("icons")).unwrap();
    std::fs::write(page.join("icons").join("index.json"), r#"["a-b","zoom-in"]"#).unwrap();
    assert_eq!(overseer::environment::icon_names_in(&page), vec!["a-b", "zoom-in"]);
    assert!(overseer::environment::icon_names_in(&page.join("nowhere")).is_empty());
}

#[test]
fn a_picked_icon_is_written_and_nothing_of_the_list_with_it() {
    let _serial = serial();
    let (documents, root) = served("pick");
    documents
        .set_at("profile.os", "profile/icon", OverseerValue::String("sparkles".into()))
        .expect("the pick");
    assert_eq!(
        std::fs::read_to_string(root.join("profile.os")).unwrap(),
        PICKER.replace("= \"carrot\"", "= \"sparkles\"")
    );
    let nodes = documents.open("profile.os").unwrap();
    assert_eq!(value(&nodes, "found"), OverseerValue::String("sparkles".into()));
}

#[test]
fn a_document_whose_text_only_mentions_them_is_worked_out_without_them() {
    let _serial = serial();
    let (documents, _) = served("talks");
    let nodes = documents.open("talks.os").unwrap();
    assert!(host(&nodes).children.iter().all(|n| n.name != "icons"));
    let nodes = overseer::app_api::load_document(TALKS_ABOUT_THEM.to_string()).unwrap();
    assert!(host(&nodes).children.iter().all(|n| n.name != "icons"));
}

#[test]
fn a_viewer_opening_it_again_is_not_sent_them_either() {
    let _serial = serial();
    let (_documents, _) = served("talks-again");
    // As the page opens it again: what this viewer is looking at is kept by then, and the open
    // starts from it.
    let opened = || {
        overseer::app_api::load_document_for(TALKS_ABOUT_THEM.to_string(), "talks.os", "icons-viewer")
            .expect("the open")
    };
    let first = opened();
    assert!(host(&first).children.iter().all(|n| n.name != "icons"));
    overseer::viewstate::set("icons-viewer", "talks.os", "notes/topic", OverseerValue::String("host/icons".into()));
    let again = opened();
    assert!(host(&again).children.iter().all(|n| n.name != "icons"));
    assert_eq!(value(&again, "topic"), OverseerValue::String("host/icons".into()));
    overseer::viewstate::forget_all();
}

#[test]
fn the_list_of_icons_is_held_only_while_documents_read_it() {
    let _serial = serial();
    let (documents, _) = served("idle");
    assert_eq!(overseer::environment::icons_held().0, 0, "nothing has read it yet");
    documents.open("picks.os").unwrap();
    assert_eq!(overseer::environment::icons_held().0, 0, "a vocabulary reads the names alone");
    for _ in 0..2 {
        overseer::app_api::forget_baseline();
        let nodes = documents.open("profile.os").unwrap();
        assert_eq!(value(&nodes, "offered"), OverseerValue::Integer(3));
        assert_eq!(value(&nodes, "found"), OverseerValue::String("carrot".into()));
        assert_eq!(overseer::environment::icons_held().0, 3);
        assert_eq!(overseer::environment::let_go_of_idle_icons(std::time::Duration::ZERO), 1);
        assert_eq!(overseer::environment::icons_held().0, 0);
        assert_eq!(overseer::environment::icons(), names());
    }
}
