//! An agent loop takes a quick-add request of a project by pressing its hidden `claim`, as it takes
//! an item, and another loop pressing it afterwards is refused.
//!
//! Loops sharing one key read the inbox side by side, and two of them filing one request make two
//! items of it. A press is one write, so the check and the set happen together and only the first
//! press gets the request, whatever account the loops share.

use crate::common::serial;
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;

const EXAMPLE: &str = include_str!("../../../examples/projects/project.os");

const FIRST: &str = "2026-12-14T17:00:00+00:00";
const SECOND: &str = "2026-12-14T17:05:00+00:00";

fn serialised<T>(body: impl FnOnce() -> T) -> T {
    let guard = serial();
    let out = body();
    drop(guard);
    FormulaEvaluator::set_time_override(None);
    out
}

/// The example project with two requests waiting in its inbox, in a file of its own.
fn written(tag: &str) -> String {
    let inbox = format!(
        "    - name = \"Editor\"\n    - Inbox {{\n        - {{\n            - added = \"{}\"\n            - text = \"fix the save button\"\n        }}\n        - {{\n            - added = \"{}\"\n            - text = \"add a dark theme\"\n        }}\n    }}\n",
        FIRST, SECOND
    );
    // A Windows checkout may give the example CRLF endings, which the spliced lines would miss.
    let example = EXAMPLE.replace("\r\n", "\n");
    let document = example.replacen("    - name = \"Editor\"\n", &inbox, 1);
    assert_ne!(document, example,"the example no longer names its project as expected");
    let root = std::env::temp_dir().join(format!("overseer_request_claim_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("p.os");
    std::fs::write(&file, document).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    file.to_string_lossy().to_string()
}

fn press_claim(file: &str, added: &str) -> overseer::types::Result<app_api::ResolvedUpdate> {
    let nodes = app_api::load_document(std::fs::read_to_string(file).unwrap()).expect("open");
    let button = overseer::addressing::name_path(&nodes, &format!("project/Inbox/[{}]/claim", added))
        .expect("the claim button");
    app_api::run_event_at(file, "p.os", button, "click".into(), "s", Vec::new(), Vec::new())
}

#[test]
fn the_first_claim_takes_the_request_and_the_second_is_refused() {
    serialised(|| {
        let file = written("twice");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("- working = true"));

        let first = press_claim(&file, FIRST).expect("the first claim");
        assert!(first.wrote, "claiming wrote nothing");
        let claimed = std::fs::read_to_string(&file).unwrap();
        assert_eq!(claimed.matches("- working = true").count(), 1, "{}", claimed);

        let second = press_claim(&file, FIRST);
        let refusal = format!("{:?}", second.err().expect("a second claim went through"));
        assert!(refusal.contains("another agent is working on it"), "{}", refusal);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), claimed, "the refused claim wrote something");
    });
}

#[test]
fn claiming_one_request_leaves_the_others_free() {
    serialised(|| {
        let file = written("others");
        press_claim(&file, FIRST).expect("the claim");
        let other = press_claim(&file, SECOND).expect("another request's claim");
        assert!(other.wrote);
        assert_eq!(std::fs::read_to_string(&file).unwrap().matches("- working = true").count(), 2);
    });
}

#[test]
fn a_claim_records_the_account_that_pressed_it() {
    serialised(|| {
        let root = std::env::temp_dir().join(format!("overseer_request_claim_account_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bot")).unwrap();
        let file = root.join("bot/p.os");
        std::fs::copy(written("source"), &file).unwrap();
        app_api::forget_baseline();
        let file = file.to_string_lossy().to_string();

        let asker = overseer::access::Asker::Person("bot".into());
        overseer::access::within(asker, &root.canonicalize().unwrap(), || press_claim(&file, FIRST)).expect("the claim");
        let claimed = std::fs::read_to_string(&file).unwrap();
        assert!(claimed.contains("- working = true"), "{}", claimed);
        assert_eq!(claimed.matches("- worker_by = \"bot\"").count(), 1, "{}", claimed);
    });
}
