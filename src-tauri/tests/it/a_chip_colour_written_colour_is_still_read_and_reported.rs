//! `color` is the one spelling of a chip's and a backdrop layer's colour. A list entry or a layer
//! that still writes `- colour` is read as before and carries a problem saying to write `color`;
//! a field a template declares as `colour`, a document's own name, carries none.

use overseer::parser::parse_document;
use overseer::resolver;
use overseer::spellings::PROBLEM;
use overseer::types::{OverseerNode, OverseerValue};

const DOC: &str = r##"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Label {
            string tag = ""
            string color = "#6b7280"
        }
        div Paint {
            string tag = ""
            string colour = "#6b7280"
        }
    }

    context theme {
        - backdrop {
            - mark {
                - kind = "text"
                - text = "old"
                - colour = "#22c55e"
            }
            - kept {
                - kind = "text"
                - text = "new"
                - color = "#22c55e"
            }
        }
    }

    list Labels (entry=<Label>, key="tag") {
        - {
            - tag = "old"
            - colour = "#ff0000"
        }
        - {
            - tag = "new"
            - color = "#00ff00"
        }
        - {
            - tag = "plain"
        }
    }

    list Paints (entry=<Paint>, key="tag") {
        - {
            - tag = "own"
        }
    }
}
"##;

fn document() -> Vec<OverseerNode> {
    overseer::source_registry::SourceRegistry::reset();
    let mut nodes = parse_document(DOC).expect("parse").1;
    resolver::resolve_document(&mut nodes);
    nodes
}

/// Every node named `name` anywhere under `nodes`: its value, and the problem it carries.
fn problems_of(nodes: &[OverseerNode], name: &str, found: &mut Vec<(String, Option<String>)>) {
    for node in nodes {
        if node.name == name {
            let value = match node.parameters.get("value") {
                Some(OverseerValue::String(s)) => s.clone(),
                _ => String::new(),
            };
            let problem = match node.parameters.get(PROBLEM) {
                Some(OverseerValue::String(s)) => Some(s.clone()),
                _ => None,
            };
            found.push((value, problem));
        }
        problems_of(&node.children, name, found);
    }
}

fn problems(name: &str) -> Vec<(String, Option<String>)> {
    let nodes = document();
    let mut found = Vec::new();
    problems_of(&nodes, name, &mut found);
    found
}

#[test]
fn an_entry_and_a_layer_writing_colour_say_to_write_color() {
    let found = problems("colour");
    let mut flagged: Vec<&str> = found.iter().filter(|(_, p)| p.is_some()).map(|(v, _)| v.as_str()).collect();
    flagged.sort();
    flagged.dedup();
    assert_eq!(flagged, vec!["#22c55e", "#ff0000"], "the old layer and the old entry, and nothing else: {:?}", found);
    for (_, said) in found.iter().filter(|(_, p)| p.is_some()) {
        let said = said.as_deref().unwrap();
        assert!(said.contains("- colour is an old spelling") && said.contains("- color"), "{}", said);
    }
}

#[test]
fn color_carries_no_problem() {
    let found = problems("color");
    assert!(!found.is_empty());
    assert!(found.iter().all(|(_, p)| p.is_none()), "{:?}", found);
}

#[test]
fn a_field_a_template_declares_as_colour_carries_no_problem() {
    let nodes = document();
    let tab = &nodes[0];
    let hidden = tab.children.iter().find(|c| c.children.iter().any(|t| t.name == "Paint")).expect("templates");
    let paint = hidden.children.iter().find(|c| c.name == "Paint").expect("Paint");
    let field = paint.children.iter().find(|c| c.name == "colour").expect("colour");
    assert!(field.parameters.get(PROBLEM).is_none());
    let paints = tab.children.iter().find(|c| c.name == "Paints").expect("Paints");
    let mut found = Vec::new();
    problems_of(&paints.children, "colour", &mut found);
    assert!(found.iter().all(|(_, p)| p.is_none()), "an entry given its template's colour: {:?}", found);
}
