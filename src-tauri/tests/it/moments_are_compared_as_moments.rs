//! Two moments are compared by when they are, not by how they are written: `10:00Z` and
//! `12:00+02:00` are one moment. `now()` writes an offset of zero and a person writes their own, so
//! one document holds both, and compared as text the later of two could come first.
//!
//! The same holds wherever a comparison is answered some other way: from an index of a list, from
//! the summaries of its parts, and in the order a list is sorted by.

use crate::common::{serialised, shared};
use overseer::app_api;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};

fn value(nodes: &[OverseerNode], address: &str) -> OverseerValue {
    let node = overseer::addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {address}"));
    let of = |key: &str| node.parameters.get(key).cloned();
    of("_computed_value").or_else(|| of("value")).unwrap_or(OverseerValue::Null)
}

fn as_text(value: &OverseerValue) -> String {
    match value {
        OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => s.clone(),
        other => panic!("not text: {other:?}"),
    }
}

/// What a formula gives in a document with nothing else in it.
fn worked_out(formula: &str) -> OverseerValue {
    let source = format!("tab t (label=\"T\") {{\n    string answer = $({formula})\n}}\n");
    value(&app_api::load_document(source).expect("open"), "t/answer")
}

fn holds(formula: &str) -> bool {
    match worked_out(formula) {
        OverseerValue::Boolean(b) => b,
        other => panic!("{formula} gave {other:?}"),
    }
}

/// Pairs in the order they happened, written so that their texts are in the other.
const EARLIER_THEN_LATER: &[(&str, &str)] = &[
    ("2026-01-01T01:00:00+02:00", "2025-12-31T23:30:00Z"),
    ("2026-01-01T10:00:00Z", "2026-01-01T10:00:00.5Z"),
    ("2026-01-01T10:00:00.25Z", "2026-01-01T10:00:00.5+00:00"),
    ("2026-01-02T01:00:00+04:00", "2026-01-01T22:00:00Z"),
    // No offset is UTC, and a bare date is its midnight.
    ("2026-01-01T10:00:00", "2026-01-01T07:00:00-04:00"),
    ("2026-01-02T01:00:00+04:00", "2026-01-02"),
];

const THE_SAME: &[(&str, &str)] = &[
    ("2026-01-01T12:00:00+02:00", "2026-01-01T10:00:00Z"),
    ("2026-01-01T10:00:00Z", "2026-01-01T10:00:00.000+00:00"),
    ("2026-01-01T10:00:00.50Z", "2026-01-01T10:00:00.5Z"),
    ("2026-01-01T10:00:00", "2026-01-01 10:00"),
    ("2026-01-01T00:00:00Z", "2026-01-01"),
];

#[test]
fn moments_written_with_different_offsets_are_ordered_by_when_they_are() {
    let _shared = shared();
    for (a, b) in EARLIER_THEN_LATER {
        // As text, and as the timestamps a function gives.
        assert!(holds(&format!("\"{a}\" < \"{b}\"")), "{a} < {b}");
        assert!(holds(&format!("\"{b}\" > \"{a}\"")), "{b} > {a}");
        assert!(!holds(&format!("\"{a}\" >= \"{b}\"")), "{a} >= {b}");
        assert!(holds(&format!("\"{a}\" != \"{b}\"")), "{a} != {b}");
        assert!(holds(&format!("date_add_hours(\"{a}\", 0) <= \"{b}\"")), "typed {a} <= {b}");
    }
}

#[test]
fn one_moment_written_two_ways_is_equal() {
    let _shared = shared();
    for (a, b) in THE_SAME {
        assert!(holds(&format!("\"{a}\" == \"{b}\"")), "{a} == {b}");
        assert!(holds(&format!("\"{b}\" == \"{a}\"")), "{b} == {a}");
        assert!(!holds(&format!("\"{a}\" != \"{b}\"")), "{a} != {b}");
        assert!(!holds(&format!("\"{a}\" < \"{b}\"")), "{a} < {b}");
        assert!(holds(&format!("date_add_hours(\"{a}\", 0) == \"{b}\"")), "typed {a} == {b}");
    }
}

#[test]
fn text_that_is_no_moment_is_compared_as_it_is_written() {
    let _shared = shared();
    for (a, b) in [
        ("2026-01-01", "2026-01-01 notes"),
        ("2026-01-01T1", "2026-01-01Tea"),
        ("2026-13-01T10:00:00Z", "2026-13-01T12:00:00+09:00"),
        ("2026-W45", "2026-W46"),
        ("", "2026-01-01T10:00:00Z"),
        ("a", "b"),
        ("дата-день-и", "дата-день-к"),
    ] {
        assert!(holds(&format!("\"{a}\" < \"{b}\"")), "{a} < {b}");
        assert!(!holds(&format!("\"{a}\" == \"{b}\"")), "{a} == {b}");
    }
}

/// `eve` is the earliest and `late` the latest, though neither is so as text; `same` is `noon`
/// written with another offset, and `none` has no moment.
const LOG: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string id = ""
            timestamp at = ""
        }
    }

    list Rows (entry=<Row>, key="id") {
        - {
            - id = "noon"
            - at = "2026-01-01T12:00:00Z"
        }
        - {
            - id = "eve"
            - at = "2026-01-02T01:00:00+14:00"
        }
        - {
            - id = "none"
        }
        - {
            - id = "same"
            - at = "2026-01-01T16:00:00+04:00"
        }
        - {
            - id = "late"
            - at = "2026-01-01T11:30:00-02:00"
        }
    }

    timestamp wanted = "2026-01-01T07:00:00-05:00"
    int alone = $(Rows.filter(|x| x/at == ../wanted).count())
    int narrowed = $(Rows.filter(|x| x/at == ../wanted && x/id != "noon").count())
    int walked = $(Rows.filter(|x| !(x/at != "2026-01-01T07:00:00-05:00")).count())
    int unset = $(Rows.filter(|x| x/at == "").count())
    timestamp last = $(Rows.max(|x| x/at))
    timestamp first = $(Rows.map(|x| x/at).min())

    button up (label="s") {
        on click {
            sort (list="/t/Rows", by="at")
        }
    }

    button down (label="s") {
        on click {
            sort (list="/t/Rows", by=$(|x| date_add_hours(x/at == "" ? "2020-01-01" : x/at, 0)), order="desc")
        }
    }
}
"#;

#[test]
fn a_filter_by_a_moment_finds_it_however_it_is_written() {
    let _shared = shared();
    let before = FormulaEvaluator::index_answers();
    let nodes = app_api::load_document(LOG.to_string()).expect("open");
    // The entry with no moment does not keep the list from being indexed.
    assert!(FormulaEvaluator::index_answers() > before, "answered from an index");
    let count = |address: &str| value(&nodes, address);
    assert_eq!(count("t/alone"), OverseerValue::Integer(2));
    assert_eq!(count("t/narrowed"), OverseerValue::Integer(1));
    assert_eq!(count("t/walked"), OverseerValue::Integer(2));
    assert_eq!(count("t/unset"), OverseerValue::Integer(1));
}

#[test]
fn the_latest_and_the_earliest_are_given_as_they_were_written() {
    let _shared = shared();
    let nodes = app_api::load_document(LOG.to_string()).expect("open");
    let text = |address: &str| as_text(&value(&nodes, address));
    assert_eq!(text("t/last"), "2026-01-01T11:30:00-02:00");
    assert_eq!(text("t/first"), "2026-01-02T01:00:00+14:00");
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        overseer::document_disk::set_override(None);
    }
}

/// A folder of these files, served, with nothing kept from another test.
fn served(tag: &str, files: &[(&str, &str)]) -> (Folder, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_moments_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (name, text) in files {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    overseer::document_disk::set_override(Some(None));
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Folder(root), documents)
}

fn ids(text: &str) -> Vec<&str> {
    text.lines().filter_map(|l| l.trim().strip_prefix("- id = \"")).map(|l| l.trim_end_matches('"')).collect()
}

#[test]
fn a_sort_puts_moments_in_the_order_they_happened() {
    serialised(|| {
        for (button, expected) in
            [("up", ["none", "eve", "noon", "same", "late"]), ("down", ["late", "noon", "same", "eve", "none"])]
        {
            let (folder, documents) = served(button, &[("d.os", LOG)]);
            documents.run_event("d.os", &format!("t/{button}"), "click").expect("the press");
            let after = std::fs::read_to_string(folder.0.join("d.os")).unwrap();
            assert_eq!(ids(&after), expected, "{button}");
        }
    });
}

/// The entries of `t/Rows` as the page orders them: by the text of their keys.
fn shown(nodes: &[OverseerNode]) -> Vec<String> {
    let list = overseer::addressing::find(nodes, "t/Rows").expect("the list");
    let mut entries: Vec<(String, String)> = list
        .children
        .iter()
        .filter(|entry| !entry.parameters.contains_key("_out_of_view"))
        .map(|entry| {
            let key = match entry.parameters.get("_ui_sort_key") {
                // The page reads a key as a number or as this, and as nothing else.
                Some(OverseerValue::String(key)) => key.clone(),
                other => panic!("a sort key the page cannot read: {other:?}"),
            };
            let id = entry.children.iter().find(|c| c.name == "id").and_then(|c| c.parameters.get("value"));
            (key, as_text(id.expect("an id")))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn a_list_sorted_by_a_moment_shows_them_in_the_order_they_happened() {
    let _shared = shared();
    for by in [r#""at""#, "$(|x| x/at)", r#"$(|x| x/at == "" ? "" : date_add_hours(x/at, 0))"#] {
        let source = LOG.replace("key=\"id\")", &format!("key=\"id\", sort-by={by})"));
        let nodes = app_api::load_document(source).expect("open");
        assert_eq!(shown(&nodes), ["none", "eve", "noon", "same", "late"], "{by}");
    }
}

#[test]
fn a_window_keeps_the_earliest_moments() {
    let _shared = shared();
    let source = LOG.replace("key=\"id\")", "key=\"id\", window=2, sort-by=\"at\")");
    let nodes = app_api::load_document(source).expect("open");
    // `none` writes no moment, and a window puts such an entry after those that do.
    assert_eq!(shown(&nodes), ["eve", "noon"]);
}

const PARTED: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string id = ""
            timestamp at = "2026-11-02T10:00:00Z"
            timestamp of = ""
            tags about = ""
        }
    }

    timestamp wanted = "2026-01-01T07:00:00-05:00"
    int found = $(Rows.filter(|x| x/of == ../wanted).count())
    int tagged = $(Rows.filter(|x| x/about.filter(|t| t == ../wanted).count() > 0).count())
    timestamp last = $(Rows.max(|x| x/of))

    list Rows (entry=<Row>, key="id", WINDOW parts=$(|x| week(x/at)), sort-by=$(|x| 0 - millis_since_epoch(x/at))) { }
}
"#;

#[test]
fn a_part_not_read_is_compared_as_one_read_whole_is() {
    serialised(|| {
        let old = r#"list Rows {
    - {
        - id = "a"
        - at = "2026-10-20T08:00:00Z"
        - of = "2026-01-01T12:00:00Z"
        - about = "2026-01-01T12:00:00Z, 2026-01-01T14:00:00+02:00"
    }
    - {
        - id = "b"
        - at = "2026-10-21T08:00:00Z"
        - of = "2026-01-01T16:00:00+04:00"
        - about = "other"
    }
    - {
        - id = "c"
        - at = "2026-10-21T09:00:00Z"
        - of = "2026-01-01T11:30:00-02:00"
    }
}
"#;
        let new = "list Rows {\n    - {\n        - id = \"d\"\n    }\n}\n";
        for (tag, window, held) in [("whole", "", 4), ("window", "window=1,", 1)] {
            let host = PARTED.replace("WINDOW", window);
            let files = [("d.os", host.as_str()), ("d.parts/Rows/2026-W43.os", old), ("d.parts/Rows/2026-W45.os", new)];
            let (_folder, documents) = served(tag, &files);
            let nodes = documents.open("d.os").expect("open");
            let rows = overseer::addressing::find(&nodes, "t/Rows").unwrap();
            assert_eq!(rows.children.len(), held, "{tag}: the entries read");
            assert_eq!(value(&nodes, "t/found"), OverseerValue::Integer(2), "{tag}");
            assert_eq!(value(&nodes, "t/tagged"), OverseerValue::Integer(1), "{tag}");
            assert_eq!(as_text(&value(&nodes, "t/last")), "2026-01-01T11:30:00-02:00", "{tag}");
        }
    });
}
