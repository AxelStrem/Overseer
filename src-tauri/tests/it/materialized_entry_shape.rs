//! How a list entry made real from a view onto a missing key is written to disk.
//!
//! When a view shows a preview for a key the list has no entry at, editing it asks the server to
//! make sure of the entry - the same instruction the page sends. What matters here is what the
//! file then holds: an entry should record only what distinguishes it - its key, and whatever
//! was added to it - not a transcription of the template it came from.

use crate::common::serialised;
use overseer::server::DocumentRoot;
use serde_json::json;

const DOC: &str = r#"div t (mutable=true) {
    div (hidden=true) {
        div Meal (layout="vertical") {
            string food = "apple"
            float portions = null
        }

        div Day (layout="vertical") {
            timestamp date (precision="day") = "2026-01-01"
            string note = ""

            div totals (layout="horizontal") {
                float calories (label="Total kcal") = $(intake.map(|x| x/portions).sum())
            }

            list intake (entry=<Meal>, layout="vertical")

            // A comment inside the template, of the kind that used to be copied into
            // every materialized entry.
            button add (label="Add") {
                on click {
                    append (list="../intake") {
                        - portions = 1
                    }
                }
            }
        }
    }
    list History (entry=<Day>, key="date", key-precision="day") {
        - {
            - date = "2026-08-04"
        }
    }
}
"#;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_entry_shape_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    std::fs::write(root.join("day.os"), DOC).expect("write");
    overseer::viewstate::forget_all();
    root
}

fn on_disk(root: &std::path::Path) -> String {
    std::fs::read_to_string(root.join("day.os")).expect("read")
}

/// The page's side of a note written in a view onto a day the list does not have.
fn make_the_day(service: &DocumentRoot, key: &str) {
    service
        .command_for(
            "alice",
            Some("day.os"),
            "ensure_overseer_entry",
            &json!({ "wanted": {
                "list_path": ["t", "History"],
                "key_field": "date",
                "key_value": { "String": key },
                "template": "Day",
                "position": "append-on-edit",
                "fields": { "note": { "String": "lunch out" } },
            }}),
        )
        .expect("the entry was refused");
}

fn press(service: &DocumentRoot, address: &str) {
    let nodes = service.open_for("alice", "day.os").expect("open");
    let path = overseer::addressing::name_path(&nodes, address).expect("the button");
    service
        .command_for(
            "alice",
            Some("day.os"),
            "run_overseer_event",
            &json!({ "node_path": path, "event_name": "click" }),
        )
        .expect("the press was refused");
}

fn entry_text(serialized: &str, key: &str) -> String {
    let start = serialized
        .find(key)
        .unwrap_or_else(|| panic!("no entry for {} in:\n{}", key, serialized));
    let head = serialized[..start].rfind("- {").expect("entry start");
    let mut depth = 0i32;
    let mut end = serialized.len() - head;
    for (i, ch) in serialized[head..].char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                end = i + 1;
                break;
            }
        }
    }
    serialized[head..head + end].to_string()
}

#[test]
fn a_new_entry_records_only_what_differs() {
    serialised(|| {
        let root = a_root("differs");
        let service = DocumentRoot::new(&root).expect("open the root");
        make_the_day(&service, "2026-08-05");

        let out = on_disk(&root);
        let text = entry_text(&out, "2026-08-05");
        assert!(
            !text.contains("A comment inside the template"),
            "the template's comments were copied into the entry:\n{}",
            text
        );
        assert!(
            !text.contains("Total kcal"),
            "the template's totals block was copied into the entry:\n{}",
            text
        );
        assert!(
            !text.contains("button add"),
            "the template's button was copied into the entry:\n{}",
            text
        );
        assert!(text.contains("lunch out"), "the edit was not written:\n{}", text);
        assert!(
            text.lines().count() <= 6,
            "a new entry should be a handful of lines, got {}:\n{}",
            text.lines().count(),
            text
        );
    });
}

/// Whatever is added to the entry afterwards must still be written, and inside its list.
#[test]
fn a_new_entry_still_records_what_was_added_to_it() {
    serialised(|| {
        let root = a_root("added");
        let service = DocumentRoot::new(&root).expect("open the root");
        make_the_day(&service, "2026-08-05");
        press(&service, "t/History/[2026-08-05]/add");

        let out = on_disk(&root);
        let text = entry_text(&out, "2026-08-05");
        assert!(
            text.contains("portions = 1"),
            "the added record was not written:\n{}",
            text
        );
        assert!(
            text.contains("intake"),
            "the added record must be written inside its list, not a bare block:\n{}",
            text
        );

        // And the document must still read back with the record in the right place.
        let reopened = DocumentRoot::new(&root).expect("open the root again");
        let nodes = reopened.open_for("bob", "day.os").expect("reopen");
        let intake = overseer::addressing::find(&nodes, "t/History/[2026-08-05]/intake")
            .expect("the new day should survive a reload");
        assert_eq!(intake.children.len(), 1, "the new day should reload with its one record");
    });
}

/// An entry records overrides, not declarations.
///
/// The template already states each field's type and parameters, so an entry repeating them is
/// noise that also drifts out of sync the moment the template changes. Authored entries in the
/// same list write `- date = "..."` and a bare `list intake {`; an entry the app creates should
/// be indistinguishable from one written by hand.
#[test]
fn a_new_entry_does_not_restate_types_or_parameters() {
    serialised(|| {
        let root = a_root("restate");
        let service = DocumentRoot::new(&root).expect("open the root");
        make_the_day(&service, "2026-08-05");
        press(&service, "t/History/[2026-08-05]/add");

        let out = on_disk(&root);
        let text = entry_text(&out, "2026-08-05");
        assert!(
            text.contains("- date = "),
            "the key should be written in override form, as authored entries are:\n{}",
            text
        );
        assert!(
            !text.contains("timestamp date") && !text.contains("string note"),
            "a field restated its type, which the template already declares:\n{}",
            text
        );
        assert!(
            !text.contains("precision="),
            "the key restated a template parameter:\n{}",
            text
        );
        assert!(
            !text.contains("entry=<Meal>") && !text.contains("layout="),
            "the list restated template parameters:\n{}",
            text
        );
        assert!(
            text.contains("intake"),
            "the list itself should still be named:\n{}",
            text
        );
    });
}
