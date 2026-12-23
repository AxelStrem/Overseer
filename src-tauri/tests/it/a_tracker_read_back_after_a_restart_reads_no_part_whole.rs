//! A document the cache wrote to disk carries the templates its lists with parts make their
//! entries from. Those are held in memory only, so a server that read the document back after a
//! restart knew none of them: the first formula over such a list read every part whole, the
//! document was worked out again with all of them held, and what went back on disk was the whole
//! history.

use crate::common::serial;
use chrono::{TimeZone, Utc};
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::PathBuf;

const DOCUMENT: &str = r#"tab log (label="Log", mutable=true) {
    div (hidden=true) {
        div Done (layout="horizontal") {
            string handle = ""
            string status = "done"
            timestamp done_at = "2026-11-02T10:00:00Z"
            int points = 1
        }
    }
    int points (mutable=false) = $(History.sum(|x| x/points))
    int today (mutable=false) = $(day_of_month(now()) * 1000 + History.filter(|x| x/status != "cancelled").map(|x| x/points).sum())

    list History (entry=<Done>, key="handle", window=1, parts=$(|x| week(x/done_at)),
                  sort-by=$(|x| 0 - millis_since_epoch(x/done_at))) { }
}
"#;

const OLDEST: &str = r#"list History {
    - {
        - handle = "a"
        - done_at = "2026-10-20T08:00:00Z"
        - points = 3
    }
    - {
        - handle = "d"
        - status = "cancelled"
        - done_at = "2026-10-21T08:00:00Z"
        - points = 8
    }
}
"#;

const OLDER: &str = r#"list History {
    - {
        - handle = "c"
        - done_at = "2026-10-27T08:00:00Z"
        - points = 4
    }
}
"#;

const THIS_WEEK: &str = r#"list History {
    - {
        - handle = "b"
        - points = 5
    }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        overseer::document_disk::settled();
        overseer::document_disk::set_override(None);
        overseer::document_cache::set_budget_override(None);
        FormulaEvaluator::set_time_override(None);
        overseer::app_api::forget_baseline();
        overseer::app_api::forget_dependencies();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder of documents and a disk cache beside it.
fn sandbox(tag: &str) -> Sandbox {
    let root = std::env::temp_dir().join(format!("overseer_restart_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let documents = root.join("documents");
    std::fs::create_dir_all(documents.join("log.parts/History")).unwrap();
    std::fs::write(documents.join("log.os"), DOCUMENT).unwrap();
    std::fs::write(documents.join("log.parts/History/2026-W43.os"), OLDEST).unwrap();
    std::fs::write(documents.join("log.parts/History/2026-W44.os"), OLDER).unwrap();
    std::fs::write(documents.join("log.parts/History/2026-W45.os"), THIS_WEEK).unwrap();
    std::fs::write(documents.join("other.os"), "int n = 1\n").unwrap();
    overseer::document_disk::set_override(Some(Some((root.join("cache"), 64 * 1024 * 1024))));
    Sandbox(root)
}

/// Opened by a server that has just started, at this minute: nothing held in memory but what the
/// disk cache gives back. Then pushed out to disk, as a document too large for the cache is.
fn open_after_a_restart(sandbox: &Sandbox, minute: u32) -> Vec<OverseerNode> {
    overseer::document_disk::settled();
    overseer::partsums::forget_in_memory();
    overseer::partsums::forget_templates();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    FormulaEvaluator::set_time_override(Some(Utc.with_ymd_and_hms(2026, 11, 4, 12, minute, 0).unwrap()));
    let documents = DocumentRoot::new(sandbox.0.join("documents")).unwrap();
    overseer::document_cache::set_budget_override(Some(64 * 1024 * 1024));
    let nodes = documents.open("log.os").expect("open");
    overseer::document_cache::set_budget_override(Some(1));
    documents.open("other.os").expect("open");
    overseer::document_disk::settled();
    nodes
}

fn value(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let params = &overseer::addressing::find(nodes, address)?.parameters;
    params.get("_computed_value").or_else(|| params.get("value")).cloned()
}

fn history_held(nodes: &[OverseerNode]) -> Vec<String> {
    let list = overseer::addressing::find(nodes, "log/History").expect("History");
    list.children.iter().map(|entry| entry.name.to_string()).collect()
}

/// The files the tracker is kept in: not `other.os`'s, which is too large for a budget of one byte
/// and is kept on disk as well.
fn cache_files(sandbox: &Sandbox) -> Vec<PathBuf> {
    let of_other = |file: &PathBuf| {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|stored| stored["text"] == "int n = 1\n")
    };
    std::fs::read_dir(sandbox.0.join("cache"))
        .map(|listing| {
            listing
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .filter(|p| !of_other(p))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_tracker_read_back_after_a_restart_reads_no_part_it_did_not_read_before() {
    let _guard = serial();
    let sandbox = sandbox("parts");
    let cold = open_after_a_restart(&sandbox, 0);
    let held = history_held(&cold);
    assert_eq!(value(&cold, "log/points"), Some(OverseerValue::Integer(20)));
    assert_eq!(value(&cold, "log/today"), Some(OverseerValue::Integer(4012)));
    let kept = cache_files(&sandbox);
    assert_eq!(kept.len(), 1, "the document is written to disk as it leaves memory");
    let size = std::fs::metadata(&kept[0]).unwrap().len();

    // A minute on, so what reads the clock is worked out again over the list.
    for minute in [2, 4] {
        let again = open_after_a_restart(&sandbox, minute);
        assert_eq!(value(&again, "log/points"), Some(OverseerValue::Integer(20)));
        assert_eq!(value(&again, "log/today"), Some(OverseerValue::Integer(4012)));
        assert_eq!(history_held(&again), held, "the parts left unread stay unread");
        let kept = cache_files(&sandbox);
        assert_eq!(kept.len(), 1);
        let now = std::fs::metadata(&kept[0]).unwrap().len();
        assert!(now <= size + size / 10, "the file grew from {} to {} bytes", size, now);
    }
}
