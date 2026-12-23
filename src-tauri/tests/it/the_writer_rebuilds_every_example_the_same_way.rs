//! Every example and library document, edited the same way each time and saved: the text the
//! writer rebuilds, kept in `tests/fixtures/writer_golden/` and compared byte for byte.
//!
//! An untouched save is mostly the text as it was read, so the round trip alone leaves the part
//! of the writer that rebuilds a node from its value nearly unexercised. Here every plain field
//! gets a new value of its type, every list an entry more and its first entry fewer, and what the
//! writer makes of that is recorded. A change to the writer that changes any of these texts shows
//! up as a diff to read; `UPDATE_GOLDEN=1` writes them afresh, once the diff is meant.

use crate::common::{first_difference, serial, shipped_documents};
use chrono::{Local, TimeZone, Utc};
use overseer::actions::ActionExecutor;
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::FileOperations;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::{OverseerNode, OverseerValue};
use std::path::Path;

const FIELDS: &[&str] = &["string", "text", "int", "float", "bool", "date", "timestamp", "enum", "tags"];

/// A new value of the field's type, worked out from the one it has, or none where there is
/// nothing sensible to write.
fn next_value(node: &OverseerNode) -> Option<OverseerValue> {
    let value = node.parameters.get("value");
    Some(match (node.node_type.as_str(), value) {
        (_, Some(OverseerValue::Formula(_))) => return None,
        ("string" | "text", Some(OverseerValue::String(s))) => OverseerValue::String(format!("{s} (golden)")),
        ("string" | "text", None | Some(OverseerValue::Null)) => OverseerValue::String("golden".into()),
        ("int", Some(OverseerValue::Integer(i))) => OverseerValue::Integer(i + 1),
        ("int", None | Some(OverseerValue::Null)) => OverseerValue::Integer(1),
        ("float", Some(OverseerValue::Float(f))) => OverseerValue::Float(f + 0.5),
        ("float", Some(OverseerValue::Integer(i))) => OverseerValue::Float(*i as f64 + 0.5),
        ("float", None | Some(OverseerValue::Null)) => OverseerValue::Float(0.5),
        ("bool", Some(OverseerValue::Boolean(b))) => OverseerValue::Boolean(!b),
        ("bool", None | Some(OverseerValue::Null)) => OverseerValue::Boolean(true),
        ("date", Some(OverseerValue::Date(d) | OverseerValue::String(d))) => {
            match chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d") {
                Ok(day) => OverseerValue::Date((day + chrono::Duration::days(1)).to_string()),
                Err(_) => OverseerValue::Date("2026-01-02".into()),
            }
        }
        ("date", None | Some(OverseerValue::Null)) => OverseerValue::Date("2026-01-02".into()),
        ("timestamp", Some(OverseerValue::Timestamp(t) | OverseerValue::String(t))) => {
            match chrono::DateTime::parse_from_rfc3339(t) {
                Ok(at) => OverseerValue::Timestamp((at + chrono::Duration::hours(1)).to_rfc3339()),
                Err(_) => OverseerValue::Timestamp("2026-01-02T12:00:00+00:00".into()),
            }
        }
        ("timestamp", None | Some(OverseerValue::Null)) => {
            OverseerValue::Timestamp("2026-01-02T12:00:00+00:00".into())
        }
        // One of a vocabulary, or several: emptied where it holds something, which is a value of
        // its type whatever the vocabulary says.
        ("enum" | "tags", Some(OverseerValue::String(s))) if !s.is_empty() => OverseerValue::String(String::new()),
        _ => return None,
    })
}

/// What the walk found to do: values to write, lists to append to, entries to take out.
#[derive(Default)]
struct Edits {
    writes: Vec<(String, OverseerValue)>,
    /// Each list, with the field it is keyed by if it is.
    lists: Vec<(String, Option<String>)>,
    first_entries: Vec<String>,
}

/// Templates, kept in hidden divs, what a mount brings in and the contexts the host lends a
/// document (`host`, `me`) are left alone: none of them is the document's own data.
fn left_alone(node: &OverseerNode) -> bool {
    let hidden = matches!(node.parameters.get("hidden"), Some(OverseerValue::Boolean(true)));
    (hidden && matches!(node.node_type.as_str(), "div" | "tab"))
        || node.parameters.contains_key("_mount_status")
        || node.parameters.contains_key("_context_copy")
}

fn walk(nodes: &[OverseerNode], at: &str, edits: &mut Edits) {
    for node in nodes {
        if left_alone(node) {
            continue;
        }
        let path = if node.name.is_empty() || node.is_hierarchy_transparent {
            at.to_string()
        } else {
            format!("{at}/{}", node.name)
        };
        if FIELDS.contains(&node.node_type.as_str()) {
            if let Some(value) = next_value(node) {
                edits.writes.push((path.clone(), value));
            }
        }
        if node.node_type == "list" {
            let key = match node.parameters.get("key") {
                Some(OverseerValue::String(key)) if !key.is_empty() => Some(key.clone()),
                _ => None,
            };
            edits.lists.push((path.clone(), key));
            if let Some(first) = node.children.iter().find(|c| !c.name.is_empty() && !left_alone(c)) {
                edits.first_entries.push(format!("{path}/{}", first.name));
            }
        }
        walk(&node.children, &path, edits);
    }
}

/// How many of each edit the document took.
struct Applied {
    writes: usize,
    appends: usize,
    removes: usize,
}

fn edit(nodes: &mut Vec<OverseerNode>) -> Applied {
    let mut edits = Edits::default();
    walk(nodes, "", &mut edits);
    let mut applied = Applied { writes: 0, appends: 0, removes: 0 };
    // A write the document refuses - a value its rules turn away, a path through a view - is
    // passed over: what is recorded is what the writer made of the ones it took.
    //
    // The keys 1, 2, 3 each go one up, and the first would take the second's before it has moved
    // on: those refused are tried again from the last, when the one after each has gone.
    let mut refused = Vec::new();
    for (path, value) in edits.writes {
        match ActionExecutor::assign_value(nodes, &path, value.clone()) {
            Ok(()) => applied.writes += 1,
            Err(_) => refused.push((path, value)),
        }
    }
    for (path, value) in refused.into_iter().rev() {
        if ActionExecutor::assign_value(nodes, &path, value).is_ok() {
            applied.writes += 1;
        }
    }
    // A keyed list refuses an entry without its key, or with one that is not of the key's type, so
    // the new one is given the first it takes of a text, a day and a number no example uses; an
    // unkeyed list gets an entry of nothing but its template.
    let keys = [
        OverseerValue::String("golden".into()),
        OverseerValue::Date("2001-02-03".into()),
        OverseerValue::Integer(987654),
    ];
    for (list, key) in edits.lists {
        let took = keys.iter().any(|value| {
            let fields: std::collections::HashMap<String, OverseerValue> =
                key.iter().map(|k| (k.clone(), value.clone())).collect();
            ActionExecutor::append_entry(nodes, &list, &app_api::entry_overrides(&fields)).is_ok()
        });
        if took {
            applied.appends += 1;
        }
    }
    for entry in edits.first_entries {
        if ActionExecutor::remove_entry(nodes, &entry).is_ok() {
            applied.removes += 1;
        }
    }
    applied
}

fn golden_name(document: &Path) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let relative = document.strip_prefix(&root).unwrap_or(document);
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("__")
}

/// The document rebuilt, what was done to it, and whether the text it was read from ends its lines
/// with CRLF.
fn rebuilt(document: &Path) -> Result<(String, Applied, bool), String> {
    let original = std::fs::read_to_string(document).map_err(|e| format!("could not read: {e}"))?;
    let crlf = original.contains("\r\n") && !original.replace("\r\n", "").contains('\n');
    let directory = document.parent().map(|d| d.to_path_buf());
    DocumentManager::with_document(directory, || {
        let mut nodes = app_api::load_document(original).map_err(|e| format!("could not load: {e:?}"))?;
        let applied = edit(&mut nodes);
        let saved = FileOperations::serialize_nodes(&nodes).map_err(|e| format!("could not serialize: {e}"))?;
        app_api::load_document(saved.clone()).map_err(|e| format!("the rebuilt text does not load: {e:?}"))?;
        Ok((saved, applied, crlf))
    })
}

/// A golden text with the line endings of the document it was made from.
///
/// Goldens are kept with LF, as git keeps every document. In a working tree each file has the
/// endings it was last written with - CRLF when git checked it out on Windows, LF when a tool
/// wrote it since - and the writer gives back the endings it was given, so the golden is put in
/// the document's. A writer that dropped or added a carriage return still differs from it.
fn in_the_endings_of(golden: &str, crlf: bool) -> String {
    let lf = golden.replace("\r\n", "\n");
    if crlf {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

#[test]
fn every_shipped_document_edited_the_same_way_is_written_as_it_was_last_time() {
    // Alone, and from nothing held: a document another test worked out at the real time and left
    // held would be handed back brought up to the pinned minute, and what is brought up is only
    // what the graph says reads the clock - a calendar's cells for days since are still there.
    let _serial = serial();
    overseer::document_cache::forget_nodes();
    overseer::document_cache::forget_graphs();
    // Days made written, `set_now_ts` and `today()` all read the clock: held at one moment, the
    // texts are the same whenever the test runs. Noon where the test runs, so that the day a
    // calendar makes written is the same day in every time zone.
    let noon = Local.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap().with_timezone(&Utc);
    FormulaEvaluator::set_time_override(Some(noon));
    let update = std::env::var_os("UPDATE_GOLDEN").is_some_and(|v| v == "1");
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/writer_golden");

    let documents = shipped_documents();
    assert!(!documents.is_empty(), "no documents found, so this checked nothing");
    let mut failed = Vec::new();
    let mut written = Vec::new();
    for document in &documents {
        let name = golden_name(document);
        let (saved, applied, crlf) = match rebuilt(document) {
            Ok(done) => done,
            Err(why) => {
                failed.push(format!("  {name}: {why}"));
                continue;
            }
        };
        let golden = goldens.join(&name);
        match std::fs::read_to_string(&golden) {
            Ok(expected) if !update => {
                let expected = in_the_endings_of(&expected, crlf);
                if expected != saved {
                    failed.push(format!(
                        "  {name} ({} writes, {} appends, {} removes): {}",
                        applied.writes,
                        applied.appends,
                        applied.removes,
                        first_difference(&expected, &saved)
                    ));
                }
            }
            _ => {
                std::fs::create_dir_all(&goldens).expect("make the golden folder");
                std::fs::write(&golden, in_the_endings_of(&saved, false)).expect("write a golden text");
                written.push(name);
            }
        }
    }
    FormulaEvaluator::set_time_override(None);

    if !written.is_empty() {
        eprintln!("wrote {} golden texts: {written:?}", written.len());
    }
    assert!(
        failed.is_empty(),
        "{} of {} documents were written differently (UPDATE_GOLDEN=1 rewrites them, once the \
         difference is meant):\n{}",
        failed.len(),
        documents.len(),
        failed.join("\n")
    );
}

