//! The cross on a tag's or a milestone's card on the Definition tab takes it out of the project's
//! list, but only once no open item carries it: an open item left holding a tag the project no
//! longer has would name nothing in the pickers and in the tools that read the tracker. Stages,
//! complexities and flags, made from the same card, are the same in every project and have no
//! cross. Checked against the example project, made from the template every project is.

use crate::common::serial;
use overseer::app_api;
use overseer::types::*;

const EXAMPLE: &str = include_str!("../../../examples/projects/project.os");

/// The text with an entry no item carries put first in one of its lists, written with the line
/// ends the example was checked out with.
fn with_spare(text: &str, list: &str, tag: &str) -> String {
    let end = if EXAMPLE.contains("\r\n") { "\r\n" } else { "\n" };
    let head = format!("    - {} {{{}", list, end);
    let entry = format!("{h}        - {{{e}            - tag = \"{t}\"{e}        }}{e}", h = head, e = end, t = tag);
    assert!(text.contains(&head), "the example has no {}", list);
    text.replacen(&head, &entry, 1)
}

/// The example, with a tag and a milestone that no item carries.
fn with_spares() -> String {
    with_spare(&with_spare(EXAMPLE, "Labels", "spare"), "Milestones", "someday")
}

fn a_file(tag: &str, text: &str) -> String {
    let root = std::env::temp_dir().join(format!("overseer_droptag_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("p.os");
    std::fs::write(&file, text).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    file.to_string_lossy().to_string()
}

/// Presses a card's cross: what it was refused with, if anything, and the file afterwards.
fn dropped(card: &str) -> (Option<String>, String) {
    let _guard = serial();
    let text = with_spares();
    let file = a_file(&card.replace(['/', '[', ']'], "_"), &text);
    let nodes = app_api::load_document(text).expect("open");
    let button = overseer::addressing::name_path(&nodes, &format!("project/{}/drop", card)).expect("the cross");
    let said = match app_api::run_event_at(&file, "p.os", button, "click".into(), "s", Vec::new(), Vec::new()) {
        Err(OverseerError::Refused(said)) => Some(said),
        Err(other) => panic!("the press failed: {:?}", other),
        Ok(_) => None,
    };
    (said, std::fs::read_to_string(&file).unwrap())
}

#[test]
fn a_tag_no_open_item_carries_is_dropped() {
    let (said, after) = dropped("Labels/[spare]");
    assert_eq!(said, None);
    assert_eq!(after, with_spare(EXAMPLE, "Milestones", "someday"));
}

#[test]
fn a_milestone_no_open_item_carries_is_dropped() {
    let (said, after) = dropped("Milestones/[someday]");
    assert_eq!(said, None);
    assert_eq!(after, with_spare(EXAMPLE, "Labels", "spare"));
}

#[test]
fn a_tag_an_open_item_carries_is_kept() {
    let (said, after) = dropped("Labels/[bug]");
    assert_eq!(said.as_deref(), Some("open items still carry this tag"));
    assert_eq!(after, with_spares());
}

#[test]
fn a_milestone_an_open_item_carries_is_kept() {
    let (said, after) = dropped("Milestones/[alpha]");
    assert_eq!(said.as_deref(), Some("open items still carry this milestone"));
    assert_eq!(after, with_spares());
}

#[test]
fn stages_complexities_and_flags_have_no_cross() {
    let _guard = serial();
    let nodes = app_api::load_document(EXAMPLE.to_string()).expect("open");
    for card in ["Stages/[filed]", "Complexities/[low]", "Flags/[manual]"] {
        assert!(overseer::addressing::name_path(&nodes, &format!("project/{}", card)).is_some(), "no {}", card);
        assert!(overseer::addressing::name_path(&nodes, &format!("project/{}/drop", card)).is_none(), "{} has a cross", card);
    }
}
