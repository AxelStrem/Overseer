//! What an edit reaches is worked out by visiting the nodes on the way to it, not the document.
//!
//! A selective pass works out its targets and what lies above them, and nothing below. It used to
//! go into every node anyway to compare its path with every target, so that a comment edited in a
//! large tracker cost a walk of tens of thousands of nodes to work out three. The answers are the
//! same either way; the count of nodes visited is what tells the two apart.

use crate::common::serialised;
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::types::*;

fn document(entries: usize) -> String {
    let mut text = String::from(
        r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Book {
            string title = ""
            int pages = 100
            int read = 10
            int left = $(pages - read)
        }
    }
    list Books (entry=<Book>, key="title") {
"#,
    );
    for i in 0..entries {
        text.push_str(&format!("        - {{\n            - title = \"b{}\"\n        }}\n", i));
    }
    text.push_str(
        r#"    }
    int k = 1
    div x {
        int v = $(/t/k)
    }
    div (layout="horizontal") {
        div x {
            int v = $(/t/k * 2)
        }
    }
    div x {
        int v = $(/t/k * 3)
    }
}
"#,
    );
    text
}

fn resolved(text: &str) -> Vec<OverseerNode> {
    let mut nodes = parse_document(text).expect("parses").1;
    resolver::resolve_document(&mut nodes);
    nodes
}

fn value(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {}", address));
    node.parameters.get("_computed_value").cloned()
}

fn write(nodes: &mut [OverseerNode], address: &str, to: i64) {
    let indices = overseer::addressing::indices_at_path(nodes, address).expect("the field is there");
    let mut node = &mut nodes[indices[0]];
    for i in &indices[1..] {
        node = &mut node.children[*i];
    }
    node.parameters.insert("value".to_string(), OverseerValue::Integer(to));
}

fn targets(paths: &[&str]) -> std::collections::HashSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn count(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|n| 1 + count(&n.children)).sum()
}

#[test]
fn a_selective_pass_visits_the_targets_paths_and_not_the_document() {
    serialised(|| {
        let mut nodes = resolved(&document(2000));
        assert!(count(&nodes) > 8000, "the document is meant to be large");
        write(&mut nodes, "t/k", 4);
        let before = resolver::selective_visits();
        resolver::resolve_specific_fields(&mut nodes, &targets(&["t/x/v"]));
        let visited = resolver::selective_visits() - before;
        assert_eq!(value(&nodes, "t/x/v"), Some(OverseerValue::Integer(4)));
        // The target, the nodes above it and their children, and the hidden templates beside the
        // tab - a few dozen at most, never the two thousand entries.
        assert!(visited < 50, "visited {} nodes to work out one", visited);
    });
}

#[test]
fn a_node_after_a_skipped_one_of_the_same_name_is_still_numbered_as_the_text_has_it() {
    serialised(|| {
        let mut nodes = resolved(&document(3));
        assert_eq!(value(&nodes, "t/x#1/v"), Some(OverseerValue::Integer(2)));
        write(&mut nodes, "t/k", 5);
        resolver::resolve_specific_fields(&mut nodes, &targets(&["t/x#2/v"]));
        assert_eq!(value(&nodes, "t/x#2/v"), Some(OverseerValue::Integer(15)), "the third x, worked out");
        assert_eq!(value(&nodes, "t/x/v"), Some(OverseerValue::Integer(1)), "the first x, not a target");
        assert_eq!(value(&nodes, "t/x#1/v"), Some(OverseerValue::Integer(2)), "the x in a row, not a target");
    });
}
