//! A formula of an entry that reads beyond itself finds its entry from an index of the list, and
//! reads what walking to it read.
//!
//! The formula's ancestors are found by stepping down from the top, and the step to the entry -
//! `Item#150` - counted the namesakes from the first, so each such read cost the length of its
//! list: a catalogue of ten thousand foods spent thirteen seconds of its open counting. While a
//! pass holds the document still the steps into a long level are answered from an index of it; a
//! level holding a wrapper is walked as before, and nothing indexed outlives the pass, so an entry
//! appended by a press is found where it now stands.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;

const ENTRIES: usize = 150;

fn long_list() -> String {
    let mut text = String::from(
        r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Item {
            int n = 0
            div inner {
                int x = 2
            }
            int y = $(inner/x * n)
        }
    }
    list Items (entry=<Item>) {
"#,
    );
    for n in 1..=ENTRIES {
        text.push_str(&format!("        - {{\n            - n = {n}\n        }}\n"));
    }
    text.push_str(
        r#"    }
    button add (label="Add") {
        on click {
            append (list="../Items") {
                - n = 1000
            }
        }
    }
}
"#,
    );
    text
}

/// Eighty cells at one level, the second forty of them in a row: a level holding a wrapper.
fn cells_in_a_row() -> String {
    let cell = |n: usize| {
        format!(
            "        div Cell {{\n            int v = {n}\n            div inner {{\n                int x = 1\n            }}\n            int w = $(inner/x + v)\n        }}\n"
        )
    };
    let mut text = String::from("tab t (label=\"T\") {\n");
    for n in 0..40 {
        text.push_str(&cell(n));
    }
    text.push_str("    div (layout=\"horizontal\") {\n");
    for n in 40..80 {
        text.push_str(&cell(n));
    }
    text.push_str("    }\n}\n");
    text
}

fn number(nodes: &[OverseerNode], path: &str) -> Option<f64> {
    let node = overseer::addressing::node_at_path(nodes, path).or_else(|| overseer::addressing::find(nodes, path))?;
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value"))? {
        OverseerValue::Integer(i) => Some(*i as f64),
        OverseerValue::Float(f) => Some(*f),
        _ => None,
    }
}

/// The address of the entry `k` counted from 0.
fn entry(k: usize) -> String {
    format!("t/Items/Item__{}", k + 1)
}

#[test]
fn every_entry_of_a_long_list_reads_its_own_fields() {
    let _serial = serial();
    let before = overseer::addressing::step_index_answers();
    let nodes = overseer::app_api::load_document(long_list()).expect("load");
    for k in 0..ENTRIES {
        let n = (k + 1) as f64;
        assert_eq!(number(&nodes, &format!("{}/y", entry(k))), Some(2.0 * n), "entry {k}");
    }
    let answered = overseer::addressing::step_index_answers() - before;
    assert!(
        answered >= ENTRIES as u64,
        "only {answered} of the {ENTRIES} steps to an entry were answered by the index"
    );
}

#[test]
fn a_long_level_holding_a_wrapper_is_walked_and_reads_the_same() {
    let _serial = serial();
    let nodes = overseer::app_api::load_document(cells_in_a_row()).expect("load");
    for k in [0usize, 39, 40, 41, 79] {
        let at = if k == 0 { "t/Cell/w".to_string() } else { format!("t/Cell#{k}/w") };
        assert_eq!(number(&nodes, &at), Some(k as f64 + 1.0), "cell {k}");
    }
}

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_entry_appended_to_a_long_list_reads_its_own_fields() {
    let _serial = serial();
    let root = std::env::temp_dir().join(format!("overseer_long_list_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("items.os"), long_list()).unwrap();
    let _sandbox = Sandbox(root.clone());
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    documents.open("items.os").expect("open");
    documents.run_event("items.os", "t/add", "click").expect("press");
    let nodes = documents.open("items.os").expect("open again");
    assert_eq!(number(&nodes, &format!("{}/y", entry(ENTRIES))), Some(2000.0));
    assert_eq!(number(&nodes, &format!("{}/y", entry(ENTRIES - 1))), Some(2.0 * ENTRIES as f64));
}
