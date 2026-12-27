//! An agent loop takes an item of a project by pressing its hidden `claim`, and another loop
//! pressing it afterwards is refused.
//!
//! Loops run side by side on one tracker, and two of them must never work the same item. Reading
//! `working` and then setting it would let two loops both see it free; a press is one write, so the
//! check and the set happen together and only the first press gets the item.
//!
//! The press also records whose key made it, in `worker_by`, so the tracker can draw the account
//! at work as its chip without the loop writing it separately.

use crate::common::serial;
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;

const EXAMPLE: &str = include_str!("../../../examples/projects/project.os");


fn serialised<T>(body: impl FnOnce() -> T) -> T {
    let guard = serial();
    let out = body();
    drop(guard);
    FormulaEvaluator::set_time_override(None);
    out
}

/// The example project in a file of its own.
fn written(tag: &str) -> String {
    let root = std::env::temp_dir().join(format!("overseer_project_claim_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("p.os");
    std::fs::write(&file, EXAMPLE).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    file.to_string_lossy().to_string()
}

fn press_claim(file: &str, handle: &str) -> overseer::types::Result<app_api::ResolvedUpdate> {
    let nodes = app_api::load_document(std::fs::read_to_string(file).unwrap()).expect("open");
    let button = overseer::addressing::name_path(&nodes, &format!("project/Items/[{}]/claim", handle))
        .expect("the claim button");
    app_api::run_event_at(file, "p.os", button, "click".into(), "s", Vec::new(), Vec::new())
}

#[test]
fn the_first_claim_takes_the_item_and_the_second_is_refused() {
    serialised(|| {
        let file = written("twice");
        assert!(!EXAMPLE.contains("- working = true"));

        let first = press_claim(&file, "brace").expect("the first claim");
        assert!(first.wrote, "claiming wrote nothing");
        let claimed = std::fs::read_to_string(&file).unwrap();
        assert!(claimed.contains("- working = true"), "{}", claimed);

        let second = press_claim(&file, "brace");
        let refusal = format!("{:?}", second.err().expect("a second claim went through"));
        assert!(refusal.contains("another agent is working on it"), "{}", refusal);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), claimed, "the refused claim wrote something");
    });
}

#[test]
fn claiming_one_item_leaves_the_others_free() {
    serialised(|| {
        let file = written("others");
        press_claim(&file, "brace").expect("the claim");
        let other = press_claim(&file, "editor").expect("another item's claim");
        assert!(other.wrote);
        assert_eq!(std::fs::read_to_string(&file).unwrap().matches("- working = true").count(), 2);
    });
}

#[test]
fn a_claim_records_the_account_that_pressed_it() {
    serialised(|| {
        let root = std::env::temp_dir().join(format!("overseer_project_claim_by_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bot")).unwrap();
        let file = root.join("bot/p.os");
        std::fs::write(&file, EXAMPLE).unwrap();
        app_api::forget_baseline();
        app_api::forget_dependencies();
        overseer::viewstate::forget_all();
        let file = file.to_string_lossy().to_string();

        let asker = overseer::access::Asker::Person("bot".into());
        overseer::access::within(asker, &root.canonicalize().unwrap(), || press_claim(&file, "brace")).expect("the claim");
        let claimed = std::fs::read_to_string(&file).unwrap();
        assert!(claimed.contains("- working = true"), "{}", claimed);
        assert_eq!(claimed.matches("- worker_by = \"bot\"").count(), 1, "{}", claimed);
    });
}

/// A loop that stopped before its work was finished keeps the item, marked `halted`; a person frees
/// it for any loop with one press.
#[test]
fn a_halted_item_is_freed_with_one_press() {
    serialised(|| {
        let file = written("halted");
        press_claim(&file, "brace").expect("the claim");
        let halted = std::fs::read_to_string(&file).unwrap()
            .replace("- working = true", "- working = true\n            - loop = \"one\"\n            - halted = \"2026-09-14T10:00:00+00:00\"");
        std::fs::write(&file, halted).unwrap();
        assert!(press_claim(&file, "brace").is_err(), "a halted item is still its loop's");

        let nodes = app_api::load_document(std::fs::read_to_string(&file).unwrap()).expect("open");
        let button = overseer::addressing::name_path(&nodes, "project/Items/[brace]/let_go").expect("the button");
        app_api::run_event_at(&file, "p.os", button, "click".into(), "s", Vec::new(), Vec::new()).expect("the press");
        let freed = std::fs::read_to_string(&file).unwrap();
        assert!(!freed.contains("- working = true") && !freed.contains("\"one\"") && !freed.contains("2026-09-14T10"), "{}", freed);
        press_claim(&file, "brace").expect("a claim once it is free");
    });
}
