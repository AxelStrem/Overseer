//! `depth()`, in a formula inside an entry of a list drawn with `tree=`, gives how deep the entry
//! stands in its tree, 0 at the top. In a tree whose entries hold their children, that is how
//! many lists of the tree the entry is nested in; in a tree by a field naming each entry's parent,
//! how many parents up the chain goes before it meets one not in the list, or a cycle.

use crate::common::serial;
use overseer::app_api;
use overseer::dependencies;
use overseer::file_ops::FileOperations;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::parser;
use overseer::resolver;
use overseer::types::*;

const DOC: &str = r#"div (hidden=true) {
    div Part {
        string name = ""
        int d = $(depth())
        list Parts (entry=<Part>, key="name") { }
    }

    div Task (margin-left=$(depth() * 12)) {
        string handle = ""
        string parent = ""
        int d = $(depth())
    }
}

tab t (mutable=true) {
    list Parts (entry=<Part>, key="name", tree="Parts") {
        - {
            - name = "Car"
            list Parts {
                - {
                    - name = "Engine"
                    list Parts {
                        - {
                            - name = "Pistons"
                        }
                    }
                }
            }
        }
    }

    list Tasks (entry=<Task>, key="handle", tree="parent") {
        - {
            - handle = "site"
        }
        - {
            - handle = "pages"
            - parent = "site"
        }
        - {
            - handle = "about"
            - parent = "pages"
        }
        - {
            - handle = "lost"
            - parent = "nowhere"
        }
        - {
            - handle = "ping"
            - parent = "pong"
        }
        - {
            - handle = "pong"
            - parent = "ping"
        }
        - {
            - handle = "below"
            - parent = "ping"
        }
    }

    int outside = 0
}
"#;

// Saving consults a process-wide registry of parsed sources, so two of these running at once
// see each other's document.

fn int_at(nodes: &[OverseerNode], address: &str) -> Option<i64> {
    let node = overseer::addressing::find(nodes, address)?;
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::Integer(i)) => Some(*i),
        Some(OverseerValue::Float(f)) if f.fract() == 0.0 => Some(*f as i64),
        _ => None,
    }
}

#[test]
fn a_nested_entry_counts_the_lists_it_is_in() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(int_at(&nodes, "t/Parts/[Car]/d"), Some(0));
    assert_eq!(int_at(&nodes, "t/Parts/[Car]/Parts/[Engine]/d"), Some(1));
    assert_eq!(int_at(&nodes, "t/Parts/[Car]/Parts/[Engine]/Parts/[Pistons]/d"), Some(2));
}

#[test]
fn an_entry_by_parent_counts_its_parents() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(int_at(&nodes, "t/Tasks/[site]/d"), Some(0));
    assert_eq!(int_at(&nodes, "t/Tasks/[pages]/d"), Some(1));
    assert_eq!(int_at(&nodes, "t/Tasks/[about]/d"), Some(2));
}

#[test]
fn a_parent_not_in_the_list_or_a_cycle_is_the_top() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(int_at(&nodes, "t/Tasks/[lost]/d"), Some(0));
    assert_eq!(int_at(&nodes, "t/Tasks/[ping]/d"), Some(0));
    assert_eq!(int_at(&nodes, "t/Tasks/[pong]/d"), Some(0));
    assert_eq!(int_at(&nodes, "t/Tasks/[below]/d"), Some(1));
}

#[test]
fn a_parameter_of_the_entry_reads_its_depth() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    let about = overseer::addressing::find(&nodes, "t/Tasks/[about]").expect("the entry");
    let margin = about
        .parameters
        .get("_computed_margin-left")
        .or_else(|| about.parameters.get("margin-left"));
    assert!(
        matches!(margin, Some(OverseerValue::Integer(24)))
            || matches!(margin, Some(OverseerValue::Float(f)) if *f == 24.0),
        "{:?}",
        about.parameters
    );
}

#[test]
fn a_changed_parent_moves_the_depth_below_it() {
    let _guard = serial();
    let (_rest, mut nodes) = parser::parse_document(DOC).expect("parse");
    dependencies::start_recording();
    resolver::resolve_document(&mut nodes);
    let graph = dependencies::take_recording();
    let reached = graph.nodes_to_work_out_again(&["t/Tasks/Task__2/parent".to_string()]);
    assert!(reached.contains(&"t/Tasks/Task__3/d".to_string()), "{:?}", reached);

    let moved = DOC.replace("- parent = \"site\"", "- parent = \"below\"");
    let nodes = app_api::load_document(moved).unwrap();
    assert_eq!(int_at(&nodes, "t/Tasks/[pages]/d"), Some(2));
    assert_eq!(int_at(&nodes, "t/Tasks/[about]/d"), Some(3));
}

#[test]
fn depth_outside_an_entry_of_a_tree_is_an_error() {
    let _guard = serial();
    let doc = DOC.replace("int outside = 0", "int outside = $(depth())");
    let nodes = app_api::load_document(doc).unwrap();
    assert_eq!(int_at(&nodes, "t/outside"), None);
}

#[test]
fn a_tree_with_depths_saves_as_it_was_written() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), DOC);
}

/// A list of tasks, each with its handle and its parent; an empty parent is left out.
fn tasks(entries: &[(String, String)]) -> String {
    let start = DOC.find("    list Tasks").expect("the list");
    let mut doc = DOC[..start].to_string();
    doc.push_str("    list Tasks (entry=<Task>, key=\"handle\", tree=\"parent\") {\n");
    for (handle, parent) in entries {
        doc.push_str(&format!("        - {{\n            - handle = \"{}\"\n", handle));
        if !parent.is_empty() {
            doc.push_str(&format!("            - parent = \"{}\"\n", parent));
        }
        doc.push_str("        }\n");
    }
    doc.push_str("    }\n}\n");
    doc
}

fn named(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries.iter().map(|(h, p)| (h.to_string(), p.to_string())).collect()
}

#[test]
fn a_long_chain_counts_every_step_whichever_end_is_written_first() {
    let _guard = serial();
    let mut chain: Vec<(String, String)> = (0..300)
        .map(|i| (format!("k{}", i), if i == 0 { String::new() } else { format!("k{}", i - 1) }))
        .collect();
    for _ in 0..2 {
        let nodes = app_api::load_document(tasks(&chain)).unwrap();
        for i in 0..300 {
            assert_eq!(int_at(&nodes, &format!("t/Tasks/[k{}]/d", i)), Some(i));
        }
        chain.reverse();
    }
}

#[test]
fn a_chain_into_a_cycle_counts_its_steps_to_it() {
    let _guard = serial();
    let mut entries = named(&[
        ("far", "near"), ("near", "a"), ("a", "b"), ("b", "c"), ("c", "a"), ("beside", "c"), ("self", "self"),
    ]);
    for _ in 0..2 {
        let nodes = app_api::load_document(tasks(&entries)).unwrap();
        for (handle, depth) in [("far", 2), ("near", 1), ("a", 0), ("b", 0), ("c", 0), ("beside", 1), ("self", 0)] {
            assert_eq!(int_at(&nodes, &format!("t/Tasks/[{}]/d", handle)), Some(depth), "{}", handle);
        }
        entries.reverse();
    }
}

#[test]
fn a_repeated_key_is_the_first_entry_that_has_it() {
    let _guard = serial();
    let entries = named(&[("top", ""), ("twice", "top"), ("twice", "below"), ("below", "twice")]);
    let nodes = app_api::load_document(tasks(&entries)).unwrap();
    // Read by place: an address by key could not tell the two apart.
    let list = overseer::addressing::find(&nodes, "t/Tasks").expect("the list");
    let depths: Vec<_> = list.children.iter().map(|entry| int_at(&entry.children, "d")).collect();
    assert_eq!(depths, [Some(0), Some(1), Some(3), Some(2)]);
}

#[test]
fn the_depths_of_a_list_are_worked_out_once_a_pass() {
    let _guard = serial();
    let measured = |count: usize| {
        let entries: Vec<_> = (0..count).map(|i| (format!("k{}", i), String::new())).collect();
        let before = FormulaEvaluator::trees_measured();
        app_api::load_document(tasks(&entries)).unwrap();
        FormulaEvaluator::trees_measured() - before
    };
    let few = measured(3);
    assert!(few > 0);
    assert_eq!(measured(200), few, "as often for a long list as for a short one");
}
