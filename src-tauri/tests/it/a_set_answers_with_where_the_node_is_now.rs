//! Setting a value answers with the node and the address it has afterwards.
//!
//! An entry of a keyed list is addressed by its key, so setting the key, or a field the key is
//! worked out from, moves the entry to another address. The write landed and was answered 500, as
//! though it had not: a caller told so tries again, at an address nothing is at any more.

use crate::common::shared;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::*;
use std::path::PathBuf;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Inner {
            string k = ""
        }
        div Thing {
            div (layout="horizontal") {
                string k = ""
                int n = 0
            }
            list Subs (entry=<Inner>, key="k") { }
        }
        div Derived {
            string name = ""
            string k = $("x-" + name)
        }
        div Day {
            string note = ""
        }
    }

    list Things (entry=<Thing>, key="k") {
        - {
            - k = "a"
            list Subs {
                - {
                    - k = "s"
                }
            }
        }
        - {
            - k = "b"
        }
    }

    list Named (entry=<Derived>, key="k") {
        - {
            - name = "one"
        }
        - {
            - name = "two"
        }
    }

    list Recent (entry=<Thing>, key="k", window=1) {
        - {
            - k = "new"
        }
        - {
            - k = "old"
        }
        - {
            - k = "oldest"
        }
    }

    list Sorted (entry=<Thing>, key="k", sort-by="n") {
        - {
            - k = "low"
            - n = 1
        }
        - {
            - k = "high"
            - n = 5
        }
    }

    list Unkeyed (entry=<Thing>, sort-by="n") {
        - {
            - k = "low"
            - n = 1
        }
        - {
            - k = "high"
            - n = 5
        }
    }

    calendar Days (entry=<Day>, from="2026-11-02", to="2026-11-08") { }

    mount SIDE (lazy=false, mutable=true, source="side.os/s/Things") { }
}
"#;

const SIDE: &str = r#"tab s (label="S", mutable=true) {
    div (hidden=true) {
        div Thing {
            string k = ""
        }
    }

    list Things (entry=<Thing>, key="k") {
        - {
            - k = "m"
        }
    }
}
"#;

const IN_PARTS: &str = r#"tab log (label="Log", mutable=true) {
    div (hidden=true) {
        div Done {
            string name = ""
            timestamp done_at = "2026-11-02T10:00:00Z"
            string k = $(name + "-" + week(done_at))
        }
    }

    list History (entry=<Done>, key="k", window=1, sort-by="done_at", sort-order="desc", parts=$(|x| week(x/done_at))) { }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_set_answers_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOCUMENT).unwrap();
    std::fs::write(root.join("side.os"), SIDE).unwrap();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn text(value: &str) -> OverseerValue {
    OverseerValue::String(value.into())
}

/// Set it, and check that the answer names `now`, that a read there finds the value, and that
/// `file` was written with `line`.
fn sets(tag: &str, asked: &str, value: OverseerValue, now: &str, file: &str, line: &str) {
    let _shared = shared();
    // From nothing held, and again from a document already read, which a write settles another way.
    for read_first in [false, true] {
        let (root, documents) = sandbox(&format!("{}_{}", tag, read_first));
        if read_first {
            documents.read_at("d.os", "t").unwrap();
        }
        let outcome = documents
            .set_at("d.os", asked, value.clone())
            .unwrap_or_else(|e| panic!("{} (read first: {}): {:?}", asked, read_first, e));
        assert_eq!(outcome.address, now);
        assert_eq!(outcome.node.parameters.get("value"), Some(&value));
        let read = documents.read_at("d.os", &outcome.address).expect("the answer's address should read back");
        assert_eq!(read.node.parameters.get("value"), Some(&value));
        let written = std::fs::read_to_string(root.0.join(file)).unwrap();
        assert!(written.contains(line), "{} was not written:\n{}", line, written);
    }
}

#[test]
fn a_key_set_answers_at_the_new_key() {
    sets("key", "t/Things/[a]/k", text("fresh"), "t/Things/[fresh]/k", "d.os", "- k = \"fresh\"");
}

#[test]
fn a_key_set_in_a_list_inside_an_entry_answers_at_the_new_key() {
    sets("nested", "t/Things/[a]/Subs/[s]/k", text("z"), "t/Things/[a]/Subs/[z]/k", "d.os", "- k = \"z\"");
}

#[test]
fn a_field_the_key_is_worked_out_from_answers_at_the_key_it_makes() {
    sets("derived", "t/Named/[x-one]/name", text("three"), "t/Named/[x-three]/name", "d.os", "- name = \"three\"");
}

#[test]
fn a_key_set_to_null_is_refused_and_nothing_is_written() {
    let _shared = shared();
    for read_first in [false, true] {
        let (root, documents) = sandbox(&format!("null_{}", read_first));
        if read_first {
            documents.read_at("d.os", "t").unwrap();
        }
        let refused = documents.set_at("d.os", "t/Things/[a]/k", OverseerValue::Null);
        assert!(matches!(refused, Err(RequestError::Rejected(_))), "{:?}", refused.map(|outcome| outcome.address));
        assert_eq!(std::fs::read_to_string(root.0.join("d.os")).unwrap(), DOCUMENT);
        documents.read_at("d.os", "t/Things/[a]/k").expect("the entry should be where it was");
    }
}

#[test]
fn a_key_set_on_an_entry_out_of_view_answers_at_the_new_key() {
    sets("window", "t/Recent/[oldest]/k", text("fresh"), "t/Recent/[fresh]/k", "d.os", "- k = \"fresh\"");
}

#[test]
fn a_key_set_through_a_mount_answers_at_the_new_key() {
    sets("mount", "t/SIDE/Things/[m]/k", text("fresh"), "t/SIDE/Things/[fresh]/k", "side.os", "- k = \"fresh\"");
}

#[test]
fn a_field_that_is_no_key_answers_where_it_was_asked_for() {
    sets("plain", "t/Things/[b]/n", OverseerValue::Integer(4), "t/Things/[b]/n", "d.os", "- n = 4");
}

#[test]
fn a_field_its_list_is_sorted_by_answers_where_it_was_asked_for() {
    sets("sorted", "t/Sorted/[low]/n", OverseerValue::Integer(9), "t/Sorted/[low]/n", "d.os", "- n = 9");
    sets("unkeyed", "t/Unkeyed/Thing__1/n", OverseerValue::Integer(9), "t/Unkeyed/Thing__1/n", "d.os", "- n = 9");
}

#[test]
fn a_calendar_day_nobody_wrote_answers_at_its_date() {
    for day in ["2026-11-05", "2026-10-01"] {
        let at = format!("t/Days/{}/note", day);
        sets(&format!("day_{}", day), &at, text("rain"), &at, "d.os", "\"rain\"");
    }
}

#[test]
fn an_entry_whose_part_changes_with_its_key_answers_at_the_new_key() {
    let _shared = shared();
    for read_first in [false, true] {
        let (root, documents) = sandbox(&format!("parts_{}", read_first));
        let parts = root.0.join("log.parts/History");
        std::fs::create_dir_all(&parts).unwrap();
        std::fs::write(root.0.join("log.os"), IN_PARTS).unwrap();
        let part = |entries: &[(&str, &str)]| {
            let entries: String = entries
                .iter()
                .map(|(name, at)| format!("    - {{\n        - name = \"{}\"\n        - done_at = \"{}\"\n    }}\n", name, at))
                .collect();
            format!("list History {{\n{}}}\n", entries)
        };
        std::fs::write(parts.join("2026-W43.os"), part(&[("p", "2026-10-20T08:00:00Z"), ("q", "2026-10-21T08:00:00Z")])).unwrap();
        std::fs::write(parts.join("2026-W45.os"), part(&[("a", "2026-11-03T08:00:00Z"), ("b", "2026-11-04T08:00:00Z")])).unwrap();
        if read_first {
            documents.read_at("log.os", "log/History/[b-2026-W45]").unwrap();
        }
        // Into a week the list's window has not read.
        let at = OverseerValue::Timestamp("2026-10-22T08:00:00Z".into());
        let outcome = documents.set_at("log.os", "log/History/[b-2026-W45]/done_at", at.clone()).unwrap();
        assert_eq!(outcome.address, "log/History/[b-2026-W43]/done_at");
        assert_eq!(outcome.node.parameters.get("value"), Some(&at));
        let week = std::fs::read_to_string(parts.join("2026-W43.os")).unwrap();
        assert!(week.contains("\"b\"") && week.contains("\"p\"") && week.contains("\"q\""), "{}", week);
    }
}
