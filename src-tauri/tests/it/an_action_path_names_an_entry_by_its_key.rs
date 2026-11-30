//! An action path can name an entry of a keyed list by its key, `../Modules/[Oscillator]/inputs`,
//! as an address does: the page, the API and a formula's reader all name entries that way, and a
//! button written with the address it was copied from has to reach the same entry.

use crate::common::serialised;
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::*;

const THEME_KEYS: &str = include_str!("../../../examples/basic/theme_keys.os");

const DOCUMENT: &str = r#"div (hidden=true) {
    div Item {
        string handle = ""
        int x = 0
    }
}

tab t (label="T", mutable=true) {
    list Items (entry=<Item>, key="handle") {
        - {
            - handle = "a"
            - x = 1
        }
        - {
            - handle = "b/c"
            - x = 2
        }
    }
    button slashed (label="slashed") {
        on click {
            set (path="../Items/[b\\/c]/x") = 7
        }
    }
    button nobody (label="nobody") {
        on click {
            set (path="../Items/[z]/x") = 9
        }
    }
}
"#;

fn opened(tag: &str, text: &str) -> (String, Vec<OverseerNode>) {
    let root = std::env::temp_dir().join(format!("overseer_key_step_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, text).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    FormulaEvaluator::set_time_override(None);
    let nodes = app_api::load_document(text.to_string()).expect("open");
    (file.to_string_lossy().to_string(), nodes)
}

fn press(path: &str, nodes: &[OverseerNode], button: &str) -> overseer::Result<app_api::ResolvedUpdate> {
    let node_path = overseer::addressing::name_path(nodes, button).expect("the button");
    app_api::run_event_at(path, "d.os", node_path, "click".into(), "s", Vec::new(), Vec::new())
}

#[test]
fn the_theme_keys_reset_reaches_the_entry_its_key_names() {
    serialised(|| {
        let (path, nodes) = opened("reset", THEME_KEYS);
        press(&path, &nodes, "catalogue/reset").expect("the press was refused");
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("- inputs = 2"), "the Oscillator's inputs were not reset:\n{}", written);
        assert!(written.contains("- inputs = 3"), "the Filter's inputs were touched:\n{}", written);
    });
}

#[test]
fn a_key_with_an_escaped_slash_names_its_entry() {
    serialised(|| {
        let (path, nodes) = opened("slashed", DOCUMENT);
        press(&path, &nodes, "t/slashed").expect("the press was refused");
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("- x = 7"), "nothing was set:\n{}", written);
        assert!(written.contains("- x = 1"), "the wrong entry was set:\n{}", written);
        assert!(!written.contains("- x = 2"), "the entry keyed b/c was not the one set:\n{}", written);
    });
}

#[test]
fn a_key_no_entry_holds_is_refused() {
    serialised(|| {
        let (path, nodes) = opened("nobody", DOCUMENT);
        let Err(refused) = press(&path, &nodes, "t/nobody") else { panic!("a key nobody holds was accepted") };
        assert!(refused.to_string().contains("Target not found"), "refused as {}", refused);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DOCUMENT);
    });
}
