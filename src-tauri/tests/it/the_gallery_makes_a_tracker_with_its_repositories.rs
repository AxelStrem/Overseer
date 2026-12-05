//! The tracker card of the templates gallery names the project's repositories right away: the
//! rows filled in are written into the definition it makes, as its `Repos`, and with none filled
//! the definition is made as empty as it always was.
//!
//! The rows are textboxes, whose text reaches nothing but a press: it is sent along with the
//! press, as the page sends it, and the press is checked by the `new_document` it hands the page.

use crate::common::serialised;
use overseer::app_api;
use overseer::types::*;

const GALLERY: &str = include_str!("../../../library/gallery/templates.os");

fn opened(tag: &str) -> (String, Vec<OverseerNode>) {
    let root = std::env::temp_dir().join(format!("overseer_gallery_repos_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, GALLERY).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let nodes = app_api::load_document(GALLERY.to_string()).expect("open");
    (file.to_string_lossy().to_string(), nodes)
}

/// Presses "Make my own" with this text typed into the boxes at these addresses.
fn make(path: &str, nodes: &[OverseerNode], typed: &[(&str, &str)]) -> overseer::Result<app_api::ResolvedUpdate> {
    let typed = typed
        .iter()
        .map(|(address, text)| app_api::ValueWrite {
            node_path: overseer::addressing::name_path(nodes, address).expect(address),
            value: OverseerValue::String(text.to_string()),
        })
        .collect();
    let node_path = overseer::addressing::name_path(nodes, "gallery/tracker/make").expect("the make button");
    app_api::run_event_at(path, "d.os", node_path, "click".into(), "s", typed, Vec::new())
}

/// The text of the definition the press asks for.
fn definition(answer: &app_api::ResolvedUpdate) -> String {
    let call = answer
        .calls
        .iter()
        .find(|c| c.args["path"].as_str().is_some_and(|p| p.ends_with(".project.os")))
        .expect("the definition is made");
    call.args["text"].as_str().expect("its text").to_string()
}

#[test]
fn the_definition_holds_the_repositories_named_on_the_card() {
    serialised(|| {
        let (path, nodes) = opened("named");
        let answer = make(
            &path,
            &nodes,
            &[
                ("gallery/tracker/name", "Editor"),
                ("gallery/tracker/Repos/[1]/name", "editor"),
                ("gallery/tracker/Repos/[1]/url", "https://example.com/editor.git"),
                ("gallery/tracker/Repos/[3]/name", "site \"www\""),
            ],
        )
        .expect("the press was refused");
        assert_eq!(
            definition(&answer),
            "<projects/project_definition.os/definition> definition {\n    - Repos {\n        - {\n            - name = \"editor\"\n            - url = \"https://example.com/editor.git\"\n        }\n        - {\n            - name = \"site \\\"www\\\"\"\n        }\n    }\n}\n"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), GALLERY, "the gallery was written");

        // And the text is a definition the template reads, each repository under its name.
        let made = app_api::load_document(definition(&answer)).expect("the definition reads");
        let repos = made[0].children.iter().find(|c| c.name == "Repos").expect("its Repos");
        let names: Vec<_> = repos.children.iter().map(|e| e.name.clone()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
    });
}

#[test]
fn with_no_repositories_the_definition_is_made_empty() {
    serialised(|| {
        let (path, nodes) = opened("none");
        let answer = make(&path, &nodes, &[("gallery/tracker/name", "Editor")]).expect("the press was refused");
        assert_eq!(definition(&answer), "<projects/project_definition.os/definition> definition {\n}\n");
    });
}

#[test]
fn two_repositories_of_one_name_are_refused() {
    serialised(|| {
        let (path, nodes) = opened("twice");
        let typed = [
            ("gallery/tracker/name", "Editor"),
            ("gallery/tracker/Repos/[1]/name", "editor"),
            ("gallery/tracker/Repos/[2]/name", "editor"),
        ];
        let Err(said) = make(&path, &nodes, &typed) else { panic!("two repositories of one name were let through") };
        assert!(said.to_string().contains("share a name"), "{said}");
    });
}

#[test]
fn an_address_without_a_name_is_refused() {
    serialised(|| {
        let (path, nodes) = opened("unnamed");
        let typed = [("gallery/tracker/name", "Editor"), ("gallery/tracker/Repos/[1]/url", "https://example.com/editor.git")];
        let Err(said) = make(&path, &nodes, &typed) else { panic!("a repository without a name was let through") };
        assert!(said.to_string().contains("Name each repository"), "{said}");
    });
}
