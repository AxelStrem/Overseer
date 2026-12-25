//! An agent loop takes a quick-add request of a project by pressing its hidden `claim`, as it takes
//! an item, and another loop pressing it afterwards is refused.
//!
//! Loops sharing one key read the inbox side by side, and two of them filing one request make two
//! items of it. A press is one write, so the check and the set happen together and only the first
//! press gets the request, whatever account the loops share.
//!
//! A request made in the page starts held, for its writer to finish it, and the same press refuses
//! a held one: held again between a loop's reading and its claim, it is still not taken.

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

fn press(file: &str, address: &str) -> overseer::types::Result<app_api::ResolvedUpdate> {
    let nodes = app_api::load_document(std::fs::read_to_string(file).unwrap()).expect("open");
    let button = overseer::addressing::name_path(&nodes, address).expect("the button");
    app_api::run_event_at(file, "p.os", button, "click".into(), "s", Vec::new(), Vec::new())
}

fn press_claim(file: &str, added: &str) -> overseer::types::Result<app_api::ResolvedUpdate> {
    press(file, &format!("project/Inbox/[{}]/claim", added))
}

fn press_release(file: &str, added: &str) -> overseer::types::Result<app_api::ResolvedUpdate> {
    press(file, &format!("project/Inbox/[{}]/release", added))
}

/// Writes the first request's text line afresh, `lines` in its place.
fn rewrite_first(file: &str, lines: &str) {
    let text = std::fs::read_to_string(file).unwrap();
    let line = "            - text = \"fix the save button\"\n";
    assert!(text.contains(line));
    std::fs::write(file, text.replacen(line, lines, 1)).unwrap();
    app_api::forget_baseline();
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

#[test]
fn a_held_request_refuses_the_claim_until_it_is_released() {
    serialised(|| {
        let file = written("held");
        press_release(&file, FIRST).expect("holding a released request");
        let held = std::fs::read_to_string(&file).unwrap();
        assert_eq!(held.matches("- held = true").count(), 1, "{}", held);

        let refusal = format!("{:?}", press_claim(&file, FIRST).err().expect("a held request was claimed"));
        assert!(refusal.contains("held for editing"), "{}", refusal);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), held, "the refused claim wrote something");

        press_release(&file, FIRST).expect("the release");
        assert!(press_claim(&file, FIRST).expect("the claim after the release").wrote);
        assert!(std::fs::read_to_string(&file).unwrap().contains("- working = true"));
    });
}

#[test]
fn a_held_request_with_no_text_is_claimed() {
    serialised(|| {
        let file = written("held_empty");
        rewrite_first(&file, "            - held = true\n");
        assert!(press_claim(&file, FIRST).expect("the claim").wrote);
        assert!(std::fs::read_to_string(&file).unwrap().contains("- working = true"));
    });
}

#[test]
fn a_claimed_request_can_not_be_held_again() {
    serialised(|| {
        let file = written("late_hold");
        press_claim(&file, FIRST).expect("the claim");
        let claimed = std::fs::read_to_string(&file).unwrap();
        let refusal = format!("{:?}", press_release(&file, FIRST).err().expect("a claimed request was held"));
        assert!(refusal.contains("an agent is filing it"), "{}", refusal);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), claimed);
    });
}

#[test]
fn a_request_added_in_the_page_starts_held() {
    serialised(|| {
        let file = written("added");
        press(&file, "project/QuickAdd/add").expect("the press");
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("- held = true").count(), 1, "{}", text);
    });
}

#[test]
fn a_held_request_with_no_text_is_not_released() {
    serialised(|| {
        let file = written("release_empty");
        rewrite_first(&file, "            - held = true\n");
        let before = std::fs::read_to_string(&file).unwrap();
        let refusal = format!("{:?}", press_release(&file, FIRST).err().expect("an empty request was released"));
        assert!(refusal.contains("save it, then release it"), "{}", refusal);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    });
}
