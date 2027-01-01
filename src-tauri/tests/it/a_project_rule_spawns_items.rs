//! A rule of a project tracker is what new items are made from. A press copies it, with all its
//! comments, on top of the open items, and leaves the rule its first comment. An agent loop
//! presses `spawn_due`, which is refused until the rule's interval has passed, or the rule is
//! marked as wanted and no item is being worked.

use crate::common::serial;
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::*;

const BARE: &str = "<projects/project_template.os/project> project {\n}\n";

fn now_is(moment: &str) {
    let instant = chrono::DateTime::parse_from_rfc3339(moment).unwrap().with_timezone(&chrono::Utc);
    FormulaEvaluator::set_time_override(Some(instant));
}

/// Runs `body` on a document of this text, at noon on 5 October 2026.
fn with_project(tag: &str, text: &str, body: impl FnOnce(&str)) {
    let guard = serial();
    let root = std::env::temp_dir().join(format!("overseer_rules_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("p.os");
    std::fs::write(&file, text).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    now_is("2026-10-05T12:00:00Z");
    body(&file.to_string_lossy());
    FormulaEvaluator::set_time_override(None);
    drop(guard);
}

fn on_disk(file: &str) -> String {
    std::fs::read_to_string(file).unwrap()
}

fn event(file: &str, address: &str, event: &str, typed: &[(&str, &str)]) -> std::result::Result<(), String> {
    let nodes = app_api::load_document(on_disk(file)).expect("open");
    let path_of = |address: &str| {
        overseer::addressing::name_path(&nodes, address).unwrap_or_else(|| panic!("no {}", address))
    };
    let typed = typed
        .iter()
        .map(|(at, value)| app_api::ValueWrite {
            node_path: path_of(at),
            value: OverseerValue::String(value.to_string()),
        })
        .collect();
    app_api::run_event_at(file, "p.os", path_of(address), event.into(), "s", typed, Vec::new())
        .map(|_| ())
        .map_err(|e| format!("{:?}", e))
}

fn press(file: &str, address: &str) -> std::result::Result<(), String> {
    event(file, address, "click", &[])
}

fn value_of(node: &OverseerNode) -> String {
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::String(s) | OverseerValue::Timestamp(s)) => s.clone(),
        Some(OverseerValue::Integer(i)) => i.to_string(),
        other => format!("{:?}", other),
    }
}

/// What a field reads as, or None where the document has no such node.
fn read(file: &str, address: &str) -> Option<String> {
    let nodes = app_api::load_document(on_disk(file)).expect("open");
    overseer::addressing::find(&nodes, address).map(value_of)
}

/// One field of every entry of a list, in order.
fn each_reads(file: &str, list: &str, field: &str) -> Vec<String> {
    let nodes = app_api::load_document(on_disk(file)).expect("open");
    let list = overseer::addressing::find(&nodes, list).expect("no such list");
    list.children
        .iter()
        .map(|entry| {
            let found = entry.get_accessible_children().into_iter().find(|child| child.name == field);
            value_of(found.expect("no such field"))
        })
        .collect()
}

fn handles(file: &str, list: &str) -> Vec<String> {
    each_reads(file, list, "handle")
}

fn bodies(file: &str, entry: &str) -> Vec<String> {
    each_reads(file, &format!("{}/Talk/Comments", entry), "body")
}

/// A tracker with one open item, `editor`, and one rule, `weekly`, with these fields and comments.
fn a_rule(fields: &str, comments: &[&str]) -> String {
    let comments: String = comments
        .iter()
        .map(|body| format!("                    - {{\n                        - at = \"2026-10-01T09:00:00Z\"\n                        - body = \"{}\"\n                    }}\n", body))
        .collect();
    format!(
        r#"<projects/project_template.os/project> project {{
    - Items {{
        - {{
            - handle = "editor"
        }}
    }}
    - Rules {{
        - {{
            - handle = "weekly"
            - owner = "ann"
            - title = "Look over the open items"
            - points = 3
{fields}
            div Talk {{
                list Comments {{
{comments}                }}
            }}
        }}
    }}
}}
"#
    )
}

#[test]
fn a_tracker_that_never_names_rules_has_none() {
    with_project("bare", BARE, |file| {
        assert!(handles(file, "project/Rules").is_empty());
        assert_eq!(on_disk(file), BARE);
    });
}

#[test]
fn a_rule_is_added_with_when_and_an_id_nothing_else_has() {
    with_project("add", &a_rule("", &[]), |file| {
        let add = |row: &str, handle: &str| {
            event(file, &format!("project/{}/add", row), "click", &[(&format!("project/{}/handle", row), handle)])
        };
        add("NewRule", "monthly").expect("the add was refused");
        assert_eq!(handles(file, "project/Rules"), ["monthly", "weekly"]);
        assert!(read(file, "project/Rules/[monthly]/added").unwrap().starts_with("2026-10-05"));
        assert!(add("NewRule", "editor").is_err(), "a rule took an item's id");
        assert!(add("NewRule", "weekly").is_err(), "a rule took a rule's id");
        assert!(add("NewTask", "weekly").is_err(), "an item took a rule's id");
        assert!(add("NewTopic", "weekly").is_err(), "a topic took a rule's id");
    });
}

#[test]
fn a_spawned_item_has_all_the_comments_and_the_rule_keeps_the_first() {
    with_project("spawn", &a_rule("            - stage = \"ready\"", &["every time", "this time", "and this"]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert_eq!(handles(file, "project/Items"), ["weekly-1", "editor"]);
        let item = |field: &str| read(file, &format!("project/Items/[weekly-1]/{}", field)).unwrap();
        assert_eq!(item("title"), "Look over the open items");
        assert_eq!(item("owner"), "ann");
        assert_eq!(item("points"), "3");
        assert_eq!(item("stage"), "ready");
        assert!(item("added").starts_with("2026-10-05T12:00"));
        assert!(item("touched_at").starts_with("2026-10-05T12:00"));
        assert_eq!(bodies(file, "project/Items/[weekly-1]"), ["every time", "this time", "and this"]);
        assert_eq!(bodies(file, "project/Rules/[weekly]"), ["every time"]);

        press(file, "project/Rules/[weekly]/spawn").expect("the second spawn was refused");
        assert_eq!(handles(file, "project/Items"), ["weekly-2", "weekly-1", "editor"]);
        assert_eq!(bodies(file, "project/Items/[weekly-2]"), ["every time"]);
    });
}

#[test]
fn a_rule_without_comments_spawns_too() {
    with_project("silent", &a_rule("", &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert!(bodies(file, "project/Items/[weekly-1]").is_empty());
        assert_eq!(read(file, "project/Items/[weekly-1]/stage").unwrap(), "filed");
    });
}

#[test]
fn a_spawn_is_one_change_that_one_undo_takes_back() {
    with_project("undo", &a_rule("            - every = 7", &["every time", "this time"]), |file| {
        let before = on_disk(file);
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert_ne!(on_disk(file), before);
        app_api::undo_document(file).expect("no undo");
        assert_eq!(on_disk(file), before);
    });
}

#[test]
fn a_taken_id_gives_way_to_a_free_one() {
    let text = a_rule("", &[]).replace("handle = \"editor\"", "handle = \"weekly-1\"");
    with_project("taken", &text, |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        let items = handles(file, "project/Items");
        assert_eq!(items.len(), 2);
        assert_eq!(items[1], "weekly-1");
        assert!(items[0] != "weekly-1" && !items[0].is_empty(), "{:?}", items);
    });
}

#[test]
fn an_item_goes_under_the_rules_parent_only_while_that_is_open() {
    with_project("under", &a_rule("            - parent = \"editor\"", &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert_eq!(read(file, "project/Items/[weekly-1]/parent").unwrap(), "editor");
    });
    with_project("orphan", &a_rule("            - parent = \"closed\"", &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert_eq!(read(file, "project/Items/[weekly-1]/parent").unwrap(), "");
    });
}

#[test]
fn a_loop_spawns_a_rule_once_its_date_has_come() {
    let due = "            - every = 7\n            - next_at = \"2026-10-05T11:59:00Z\"";
    with_project("due", &a_rule(due, &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn_due").expect("a due rule was refused");
        assert!(read(file, "project/Rules/[weekly]/next_at").unwrap().starts_with("2026-10-12T12:00"));
        let after = on_disk(file);
        let refused = press(file, "project/Rules/[weekly]/spawn_due").expect_err("spawned twice");
        assert!(refused.contains("not due yet"), "{}", refused);
        assert_eq!(on_disk(file), after, "a refused press wrote something");

        // Several intervals missed are one item, and the next date is counted from now.
        now_is("2026-11-20T12:00:00Z");
        press(file, "project/Rules/[weekly]/spawn_due").expect("a due rule was refused");
        assert!(read(file, "project/Rules/[weekly]/next_at").unwrap().starts_with("2026-11-27T12:00"));
        assert!(press(file, "project/Rules/[weekly]/spawn_due").is_err());
        assert_eq!(handles(file, "project/Items"), ["weekly-2", "weekly-1", "editor"]);
    });
}

#[test]
fn a_rule_with_no_interval_is_never_due_but_is_spawned_by_hand() {
    with_project("off", &a_rule("", &[]), |file| {
        assert!(press(file, "project/Rules/[weekly]/spawn_due").is_err());
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert!(!on_disk(file).contains("next_at"), "a rule never spawned by itself has a date");
    });
}

const WANTED: &str = "            - wanted = true";
const LATER: &str = "            - every = 7\n            - next_at = \"2026-10-09T12:00:00Z\"";

/// The tracker of `a_rule`, its open item with these fields too.
fn beside_an_item(item: &str, rule: &str) -> String {
    a_rule(rule, &["every time", "asked for"])
        .replace("- handle = \"editor\"", &format!("- handle = \"editor\"\n            {}", item))
}

#[test]
fn a_wanted_rule_is_spawned_once_when_nothing_is_worked() {
    with_project("wanted", &a_rule(WANTED, &["every time", "asked for"]), |file| {
        let before = on_disk(file);
        press(file, "project/Rules/[weekly]/spawn_due").expect("a wanted rule was refused");
        assert_eq!(handles(file, "project/Items"), ["weekly-1", "editor"]);
        assert_eq!(bodies(file, "project/Items/[weekly-1]"), ["every time", "asked for"]);
        assert_eq!(bodies(file, "project/Rules/[weekly]"), ["every time"]);
        let after = on_disk(file);
        assert!(!after.contains("wanted = true"), "{}", after);
        assert!(!after.contains("next_at"), "a rule with no interval was given a date");
        let refused = press(file, "project/Rules/[weekly]/spawn_due").expect_err("spawned twice");
        assert!(refused.contains("not due yet"), "{}", refused);
        assert_eq!(on_disk(file), after, "a refused press wrote something");
        app_api::undo_document(file).expect("no undo");
        assert_eq!(on_disk(file), before);
    });
}

#[test]
fn a_wanted_rule_waits_while_an_item_is_worked() {
    with_project("worked", &beside_an_item("- working = true", WANTED), |file| {
        let before = on_disk(file);
        let refused = press(file, "project/Rules/[weekly]/spawn_due").expect_err("spawned beside a worked item");
        assert!(refused.contains("not due yet"), "{}", refused);
        assert_eq!(on_disk(file), before, "a refused press wrote something");
    });
}

#[test]
fn a_halted_item_does_not_hold_a_wanted_rule_back() {
    let halted = "- working = true\n            - halted = \"2026-10-04T12:00:00Z\"";
    with_project("halted", &beside_an_item(halted, WANTED), |file| {
        press(file, "project/Rules/[weekly]/spawn_due").expect("a halted item held the rule back");
        assert_eq!(handles(file, "project/Items"), ["weekly-1", "editor"]);
    });
}

#[test]
fn a_wanted_rule_is_spawned_before_its_date_which_then_moves_on() {
    with_project("early", &a_rule(&format!("{}\n{}", LATER, WANTED), &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn_due").expect("a wanted rule was refused");
        assert!(read(file, "project/Rules/[weekly]/next_at").unwrap().starts_with("2026-10-12T12:00"));
    });
}

#[test]
fn a_rule_due_by_its_date_does_not_wait_for_items_being_worked() {
    let due = LATER.replace("10-09", "10-04");
    with_project("dated", &beside_an_item("- working = true", &format!("{}\n{}", due, WANTED)), |file| {
        press(file, "project/Rules/[weekly]/spawn_due").expect("a due rule was refused");
        assert!(!on_disk(file).contains("wanted = true"));
    });
}

#[test]
fn a_spawn_by_hand_answers_the_mark_and_leaves_no_trace_without_one() {
    with_project("by_hand", &a_rule(WANTED, &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert!(!on_disk(file).contains("wanted = true"));
        assert!(press(file, "project/Rules/[weekly]/spawn_due").is_err());
    });
    with_project("unmarked", &a_rule("", &[]), |file| {
        press(file, "project/Rules/[weekly]/spawn").expect("the spawn was refused");
        assert!(!on_disk(file).contains("wanted"));
    });
}

#[test]
fn the_button_marks_a_rule_and_takes_the_mark_back() {
    with_project("button", &a_rule("", &[]), |file| {
        press(file, "project/Rules/[weekly]/want").expect("the press was refused");
        assert!(on_disk(file).contains("- wanted = true"));
        assert!(read(file, "project/Rules/[weekly]/touched_at").unwrap().starts_with("2026-10-05T12:00"));
        press(file, "project/Rules/[weekly]/want").expect("the press was refused");
        assert!(!on_disk(file).contains("wanted = true"));
    });
}

/// Writes a field as the page does when a person picks or types it, then runs its `on change`.
fn change(file: &str, field: &str, from: &str, to: &str) {
    let text = on_disk(file);
    assert!(text.contains(from), "no {}", from);
    std::fs::write(file, text.replace(from, to)).unwrap();
    event(file, &format!("project/Rules/[weekly]/{}", field), "change", &[]).expect("the change was refused");
}

#[test]
fn setting_the_interval_or_its_unit_sets_the_next_date() {
    with_project("interval", &a_rule("            - every = 0", &[]), |file| {
        let next = || read(file, "project/Rules/[weekly]/next_at").unwrap();
        change(file, "every", "- every = 0", "- every = 2");
        assert!(next().starts_with("2026-10-07T12:00"), "{}", next());
        change(file, "unit", "- every = 2", "- every = 2\n            - unit = \"weeks\"");
        assert!(next().starts_with("2026-10-19T12:00"), "{}", next());
        change(file, "unit", "\"weeks\"", "\"months\"");
        assert!(next().starts_with("2026-12-05T"), "{}", next());
        let before = next();
        change(file, "every", "- every = 2", "- every = 0");
        assert_eq!(next(), before);
    });
}

#[test]
fn a_tag_a_rule_carries_cannot_be_removed() {
    let text = a_rule("            - labels = \"chore\"", &[]).replacen(
        "    - Items {",
        "    - Labels {\n        - {\n            - tag = \"chore\"\n        }\n    }\n    - Items {",
        1,
    );
    with_project("tag", &text, |file| {
        let refused = press(file, "project/Labels/[chore]/drop").expect_err("the tag was removed");
        assert!(refused.contains("a rule still carries this tag"), "{}", refused);
    });
}
