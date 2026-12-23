//! A write to a project tracker of many items, its History in weekly parts, costs no more than it
//! does now: a comment appended, an item moved a stage as the page moves it, and a comment's text
//! saved each work the document out whole no more times, take no more passes over its formulas,
//! and parse no more parts than they did when this was written.
//!
//! What a write costs in a large tracker is mostly how much of it is worked out again, and a
//! change that loses the incremental path gives the same answers, only slower - so no other test
//! notices. These counts do, where a stopwatch (`scripts/bench.mjs`) only shows it. A change that
//! lowers one lowers its budget here too, so the gain is kept.

use crate::common::serial;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::OverseerValue;
use std::collections::HashMap;
use std::path::PathBuf;

const ITEMS: usize = 40;
const COMMENTS: usize = 6;
const WEEKS: i64 = 20;
const PER_WEEK: i64 = 10;
const NOW: &str = "2026-11-18T12:00:00Z";
const TRACKER: &str = "p.os";

/// What one write may cost: how many times the document is worked out whole, the passes the last
/// resolve took, and how many parts are parsed from their files.
struct Budget {
    whole: usize,
    passes: usize,
    parts: usize,
}

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(NOW).unwrap().with_timezone(&chrono::Utc)
}

fn stamp(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// A conversation of `COMMENTS` comments from `from` on, written at `pad`.
fn talk(from: chrono::DateTime<chrono::Utc>, pad: &str) -> String {
    let comments: String = (0..COMMENTS)
        .map(|n| {
            format!(
                "{pad}        - {{\n{pad}            - at = \"{}\"\n{pad}            - author = \"{}\"\n{pad}            - body = \"Comment {} on the item, long enough to be read as a comment is.\"\n{pad}        }}\n",
                stamp(from + chrono::Duration::hours(n as i64 + 1)),
                if n % 2 == 0 { "owner" } else { "agent" },
                n
            )
        })
        .collect();
    format!("{pad}div Talk {{\n{pad}    list Comments {{\n{comments}{pad}    }}\n{pad}}}\n")
}

fn item(i: usize) -> String {
    let added = now() - chrono::Duration::days(30) + chrono::Duration::hours(i as i64);
    let mut text = format!(
        "        - {{\n            - added = \"{}\"\n            - handle = \"i{}\"\n            - title = \"Item {}\"\n",
        stamp(added),
        i,
        i
    );
    if i % 4 == 1 {
        text += &format!("            - parent = \"i{}\"\n", i - 1);
    }
    if i.is_multiple_of(3) {
        text += "            - stage = \"ready\"\n";
    }
    text += &format!("            - labels = \"{}\"\n            - points = {}\n", ["ui", "perf"][i % 2], 1 + i % 5);
    text + &talk(added, "            ") + "        }\n"
}

fn week_name(week: i64) -> String {
    let iso = chrono::Datelike::iso_week(&(now() - chrono::Duration::days(7 * week)));
    format!("{:04}-W{:02}", iso.year(), iso.week())
}

fn part(week: i64) -> String {
    let entries: String = (0..PER_WEEK)
        .map(|n| {
            let at = now() - chrono::Duration::days(7 * week) - chrono::Duration::hours(n);
            let i = week * PER_WEEK + n;
            format!(
                "    - {{\n        - finished_at = \"{}\"\n        - title = \"Done {}\"\n        - handle = \"d{}\"\n        - labels = \"perf\"\n        - points = {}\n{}    }}\n",
                stamp(at),
                i,
                i,
                1 + i % 5,
                talk(at - chrono::Duration::days(2), "        ")
            )
        })
        .collect();
    format!("list History {{\n{}}}\n", entries)
}

fn tracker() -> String {
    let items: String = (0..ITEMS).map(item).collect();
    format!(
        "<projects/project_template.os/project> project (label=\"P\") {{\n    - name = \"P\"\n    - Labels {{\n        - {{\n            - tag = \"ui\"\n        }}\n        - {{\n            - tag = \"perf\"\n        }}\n    }}\n    - Items {{\n{items}    }}\n    - History {{\n    }}\n}}\n"
    )
}

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        FormulaEvaluator::set_time_override(None);
        overseer::document_disk::set_override(None);
    }
}

/// The tracker in a folder of its own, opened once so its parts are summarised, as they are on a
/// server that has been running a while.
fn opened(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_writebudget_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sandbox = Sandbox(root);
    std::fs::create_dir_all(sandbox.0.join("p.parts/History")).unwrap();
    std::fs::write(sandbox.0.join(TRACKER), tracker()).unwrap();
    for week in 0..WEEKS {
        std::fs::write(sandbox.0.join(format!("p.parts/History/{}.os", week_name(week))), part(week)).unwrap();
    }
    overseer::document_disk::set_override(Some(None));
    FormulaEvaluator::set_time_override(Some(now()));
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&sandbox.0).unwrap();
    documents.open(TRACKER).expect("open");
    (sandbox, documents)
}

/// Runs `write`, then reads the document as the page does after it, and checks what both cost
/// against `budget`.
fn within(what: &str, documents: &DocumentRoot, budget: Budget, write: impl FnOnce()) {
    let whole = overseer::resolver::times_worked_out_whole();
    let parsed = overseer::parts::parts_parsed();
    write();
    documents.open(TRACKER).expect("open after the write");
    let spent = Budget {
        whole: overseer::resolver::times_worked_out_whole() - whole,
        passes: overseer::resolver::passes_taken(),
        parts: overseer::parts::parts_parsed() - parsed,
    };
    assert!(
        spent.whole <= budget.whole && spent.passes <= budget.passes && spent.parts <= budget.parts,
        "{what} cost {} whole, {} passes, {} parts; its budget is {} whole, {} passes, {} parts",
        spent.whole, spent.passes, spent.parts, budget.whole, budget.passes, budget.parts
    );
}

#[test]
fn a_comment_appended_stays_within_its_budget() {
    let _serial = serial();
    let (_sandbox, documents) = opened("comment");
    let fields: HashMap<String, OverseerValue> = [
        ("at", OverseerValue::Timestamp(NOW.into())),
        ("author", OverseerValue::String("owner".into())),
        ("body", OverseerValue::String("One more".into())),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    within("a comment appended", &documents, Budget { whole: 0, passes: 1, parts: 0 }, || {
        documents.append_at(TRACKER, "project/Items/[i20]/Talk/Comments", &fields).expect("append");
    });
}

#[test]
fn a_stage_moved_as_the_page_moves_it_stays_within_its_budget() {
    let _serial = serial();
    let (_sandbox, documents) = opened("stage");
    let nodes = documents.open(TRACKER).expect("open");
    let path = overseer::addressing::name_path(&nodes, "project/Items/[i20]/stage").expect("a stage");
    within("a stage moved", &documents, Budget { whole: 0, passes: 1, parts: 0 }, || {
        documents
            .command(
                Some(TRACKER),
                "run_overseer_event",
                &serde_json::json!({
                    "node_path": path,
                    "event_name": "change",
                    "writing": [{ "node_path": path, "value": { "String": "planning" } }],
                }),
            )
            .expect("the press");
    });
}

#[test]
fn a_comments_text_saved_stays_within_its_budget() {
    let _serial = serial();
    let (_sandbox, documents) = opened("text");
    within("a comment's text saved", &documents, Budget { whole: 0, passes: 1, parts: 0 }, || {
        documents
            .set_at(TRACKER, "project/Items/[i20]/Talk/Comments/Comment__2/body", OverseerValue::String("Said again".into()))
            .expect("set");
    });
}

/// How many times `write` copied or walked the whole document for what it could have found from
/// what it touched - see `resolver::whole_walks`. The diff an answer is described by is a walk of
/// its own, and not counted.
fn whole_walks(write: impl FnOnce()) -> usize {
    let before = overseer::resolver::whole_walks();
    write();
    overseer::resolver::whole_walks() - before
}

fn press(documents: &DocumentRoot, args: serde_json::Value) {
    documents.command(Some(TRACKER), "run_overseer_event", &args).expect("the press");
}

#[test]
fn a_press_copies_and_measures_none_of_a_large_tracker_whole() {
    let _serial = serial();
    let (sandbox, documents) = opened("walks");
    let nodes = documents.open(TRACKER).expect("open");
    let stage = overseer::addressing::name_path(&nodes, "project/Items/[i20]/stage").expect("a stage");
    let add = overseer::addressing::name_path(&nodes, "project/Items/[i20]/Talk/add").expect("a button");

    let walked = whole_walks(|| {
        press(
            &documents,
            serde_json::json!({
                "node_path": stage,
                "event_name": "change",
                "writing": [{ "node_path": stage, "value": { "String": "planning" } }],
            }),
        )
    });
    assert_eq!(walked, 0, "a stage moved walked the tracker whole");

    // A comment made, and opened for typing: an entry made in one item's conversation.
    let walked = whole_walks(|| press(&documents, serde_json::json!({ "node_path": add, "event_name": "click" })));
    assert_eq!(walked, 0, "a comment added walked the tracker whole");

    // Held as though it had been measured whole.
    let text = std::fs::read_to_string(sandbox.0.join(TRACKER)).unwrap();
    assert!(text.contains("Comment__7") || text.matches("author = ").count() > ITEMS * COMMENTS, "no comment was made");
    // Asked as the server asks the cache for it: from the document's folder, through its settings.
    let (held, afresh) = overseer::environment::with_file(documents.settings_file(), || {
        overseer::docmgr::manager::DocumentManager::with_document_file(Some(documents.path().join(TRACKER)), || {
            overseer::document_cache::measured_and_afresh(&text)
        })
    })
    .expect("the tracker is held");
    let (held_bytes, afresh_bytes) = (held.bytes, afresh.bytes);
    assert_eq!(
        overseer::document_cache::Measures { bytes: 0, ..held },
        overseer::document_cache::Measures { bytes: 0, ..afresh }
    );
    assert!(
        held_bytes >= afresh_bytes * 9 / 10 && held_bytes <= afresh_bytes * 2,
        "held as {} bytes where it measures {}",
        held_bytes,
        afresh_bytes
    );
}
