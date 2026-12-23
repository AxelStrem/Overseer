//! A project tracker's closed items are rated from 1 to 5, and 4 is what an item has with nothing
//! written: an item closed before there was a rating has it too. Only another rating is in the
//! file, and an item opened again leaves its rating behind.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::OverseerValue;
use serde_json::json;
use std::path::{Path, PathBuf};

const TRACKER: &str = r#"<projects/project_template.os/project> project {
    - name = "Rated"
}
"#;

const WEEK: &str = r#"list History {
    - {
        - handle = "old"
        - title = "Closed before there were ratings"
        - finished_at = "2026-10-27T08:00:00Z"
    }
}
"#;

const PART: &str = "p.parts/History/2026-W44.os";
const RATING: &str = "project/History/[old]/rating";

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_rating_{}_{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("p.parts/History")).unwrap();
    std::fs::write(root.join("p.os"), TRACKER).unwrap();
    std::fs::write(root.join(PART), WEEK).unwrap();
    root
}

fn rating(service: &DocumentRoot) -> Option<OverseerValue> {
    service.read_at("p.os", RATING).ok()?.node.parameters.get("value").cloned()
}

fn part(root: &Path) -> String {
    std::fs::read_to_string(root.join(PART)).unwrap()
}

#[test]
fn an_item_closed_before_there_were_ratings_has_four_with_nothing_written() {
    let _serial = serial();
    let root = folder("old");
    let service = DocumentRoot::new(&root).unwrap();
    assert_eq!(rating(&service), Some(OverseerValue::Integer(4)));
    assert_eq!(part(&root), WEEK);
}

/// Press a star as the page does: the number goes with the field's `on change`, as one change.
fn rate(service: &DocumentRoot, stars: i64) {
    let nodes = service.open("p.os").expect("open the tracker");
    let path = overseer::addressing::name_path(&nodes, RATING).expect("no rating");
    service
        .command_for(
            "alice",
            Some("p.os"),
            "run_overseer_event",
            &json!({
                "node_path": path,
                "event_name": "change",
                "writing": [{ "node_path": path, "value": { "Integer": stars } }],
            }),
        )
        .expect("the rating was refused");
}

#[test]
fn a_rating_is_one_number_in_the_file_and_undo_takes_it_back() {
    let _serial = serial();
    let root = folder("set");
    let service = DocumentRoot::new(&root).unwrap();
    rate(&service, 5);
    assert_eq!(rating(&service), Some(OverseerValue::Integer(5)));
    let rated = WEEK.replace("        - finished_at", "        - rating = 5\n        - finished_at");
    assert_eq!(part(&root), rated);

    service.undo("p.os").expect("nothing to undo");
    assert_eq!(part(&root), WEEK);
    assert_eq!(rating(&service), Some(OverseerValue::Integer(4)));
}

#[test]
fn the_default_chosen_again_leaves_no_line() {
    let _serial = serial();
    let root = folder("again");
    let service = DocumentRoot::new(&root).unwrap();
    rate(&service, 2);
    assert!(part(&root).contains("- rating = 2"));
    rate(&service, 4);
    assert_eq!(rating(&service), Some(OverseerValue::Integer(4)));
    assert_eq!(part(&root), WEEK);
}

#[test]
fn an_item_opened_again_leaves_its_rating_behind() {
    let _serial = serial();
    let root = folder("reopened");
    let service = DocumentRoot::new(&root).unwrap();
    rate(&service, 2);
    service.run_event("p.os", "project/History/[old]/reopen", "click").expect("the press was refused");
    let text = std::fs::read_to_string(root.join("p.os")).unwrap();
    assert!(text.contains("- handle = \"old\""), "{}", text);
    assert!(!text.contains("- rating"), "{}", text);
}
