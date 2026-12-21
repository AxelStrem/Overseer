//! A page writes by the address of what it writes, and the server finds that address in the file
//! as the file is then. While a field is open the page does not catch up with writes made
//! elsewhere, so the file may have moved on: an item filed above the one being commented on, or
//! one taken away. A step `[key]` names the same entry wherever it now stands, and no entry once
//! it has gone - the write is refused then, and lands on no other entry.

use crate::common::serialised;
use overseer::app_api;
use overseer::types::*;

const ITEM: &str = r#"tab project (mutable=true) {
    div (hidden=true) {
        div Item {
            string handle = ""
            timestamp touched (hidden=true) = "2026-01-01T00:00:00Z"
            text body = "" {
                on change {
                    set (path="../touched") = "2026-12-21T12:00:00Z"
                }
            }
        }
    }
    list Items (entry=<Item>, key="handle") {
ENTRIES    }
}
"#;

fn document(entries: &[(&str, &str)]) -> String {
    let written: String = entries
        .iter()
        .map(|(handle, body)| {
            let body = if body.is_empty() { String::new() } else { format!("            - body = \"{}\"\n", body) };
            format!("        - {{\n            - handle = \"{}\"\n{}        }}\n", handle, body)
        })
        .collect();
    ITEM.replace("ENTRIES", &written)
}

fn file(tag: &str, text: &str) -> String {
    let root = std::env::temp_dir().join(format!("overseer_write_by_key_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, text).unwrap();
    app_api::forget_baseline();
    file.to_string_lossy().to_string()
}

/// The comment typed and saved, as the page sends it: the change with the text it writes.
fn save(path: &str, node_path: &[&str], text: &str) -> overseer::Result<app_api::ResolvedUpdate> {
    let node_path: Vec<String> = node_path.iter().map(|s| s.to_string()).collect();
    let writing: app_api::ValueWrite = serde_json::from_value(serde_json::json!({
        "node_path": node_path, "value": OverseerValue::String(text.into())
    }))
    .unwrap();
    app_api::run_event_at(path, "d.os", node_path, "change".into(), "s", Vec::new(), vec![writing])
}

/// What an entry's body says in the file, read from its text: the lines of the entry that
/// holds that handle.
fn body_of(path: &str, handle: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let entry = text
        .split("        - {")
        .find(|entry| entry.contains(&format!("- handle = \"{}\"", handle)))
        .unwrap_or_else(|| panic!("no entry {} in\n{}", handle, text));
    entry
        .lines()
        .find_map(|line| line.trim().strip_prefix("- body = \"").map(|rest| rest.trim_end_matches('"').to_string()))
        .unwrap_or_default()
}

#[test]
fn an_entry_named_by_its_key_is_written_after_one_was_filed_above_it() {
    serialised(|| {
        let path = file("above", &document(&[("editor", "first said"), ("parser", "")]));
        // Filed by the bot while the comment on `parser` was being typed, on top of the list:
        // `parser` is the third entry now, where the page still has it second.
        std::fs::write(&path, document(&[("new", "the bot's"), ("editor", "first said"), ("parser", "")])).unwrap();

        save(&path, &["project", "Items", "[parser]", "body"], "a long comment").expect("the save was refused");

        assert_eq!(body_of(&path, "parser"), "a long comment");
        assert_eq!(body_of(&path, "editor"), "first said", "the text landed on the item next to it");
        assert_eq!(body_of(&path, "new"), "the bot's");
    });
}

#[test]
fn an_entry_named_by_its_key_is_refused_once_it_has_gone() {
    serialised(|| {
        let path = file("gone", &document(&[("editor", ""), ("parser", ""), ("brace", "said before")]));
        // Finished and moved away while the comment was typed.
        let moved = document(&[("editor", ""), ("brace", "said before")]);
        std::fs::write(&path, &moved).unwrap();

        let saved = save(&path, &["project", "Items", "[parser]", "body"], "a long comment");

        assert!(saved.is_err(), "a write to an entry that has gone was taken");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), moved, "the file was written");
    });
}

#[test]
fn a_key_holding_a_slash_is_named_escaped() {
    serialised(|| {
        let path = file("slash", &document(&[("a/b", ""), ("c", "")]));
        save(&path, &["project", "Items", "[a\\/b]", "body"], "said").expect("the save was refused");
        assert_eq!(body_of(&path, "a/b"), "said");
        assert_eq!(body_of(&path, "c"), "");
    });
}
