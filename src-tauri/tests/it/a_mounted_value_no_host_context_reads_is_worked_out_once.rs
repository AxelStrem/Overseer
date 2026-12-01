//! A mounted file's value that no context of its host can change is worked out once, in the file.
//!
//! A host takes such a value as the mount brought it in. Only the values that look a name up at
//! the file's top, where the host's contexts are, or read the clock - and whatever is worked out
//! from them - are worked out again in the file's frame. Either way the host shows what it showed
//! when every mounted value was worked out again.

use crate::common::serial;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::*;

const HOST: &str = r#"context accent = "host blue"
tab weight (label="Weight") {
    mount CAL (lazy=false, mutable=false, hidden=true, source="side.os/s") { }
    float whole = $(CAL/total)
    string today_here = $(today())
}
"#;

const SIDE: &str = r#"bool flag = true
div (hidden=true) {
    div Day {
        string day = ""
        float grams = 0
        float kcal = $(grams * /s/per_gram)
        bool shown = $(flag)
        string seen = $(accent)
        string shout = $(seen + "!")
        string who = $(me/handle)
        string on = $(today())
    }
}
tab s (label="S") {
    float per_gram = 2
    float total = $(History.sum(|d| d/kcal))
    list History (entry=<Day>, key="day") {
        - {
            - day = "d1"
            - grams = 10
        }
        - {
            - day = "d2"
            - grams = 20
        }
    }
}
"#;

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_worked_out_once_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("host.os"), HOST).unwrap();
    std::fs::write(root.join("side.os"), SIDE).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address)?;
    node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")).cloned()
}

fn number_at(nodes: &[OverseerNode], address: &str) -> Option<f64> {
    match value_at(nodes, address)? {
        OverseerValue::Integer(i) => Some(i as f64),
        OverseerValue::Float(f) => Some(f),
        _ => None,
    }
}

/// Every value worked out under the mount, by address and parameter.
fn worked_out_under_the_mount(nodes: &[OverseerNode]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    overseer::addressing::walk(nodes, &mut |address, node| {
        if !address.starts_with("weight/CAL/") {
            return;
        }
        for (key, value) in node.parameters.iter() {
            if key.starts_with("_computed_") {
                out.push((address.to_string(), key.to_string(), format!("{:?}", value)));
            }
        }
    });
    out.sort();
    out
}

/// Turns keeping back on when the test is over, however it ends.
struct KeepAgain;

impl Drop for KeepAgain {
    fn drop(&mut self) {
        overseer::resolver::keep_mounted_values(true);
    }
}

#[test]
fn a_value_that_reads_no_context_is_taken_as_the_file_worked_it_out() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("kept");
    let before = overseer::resolver::mounted_nodes_kept();
    let host = documents.open("host.os").expect("open");
    assert!(overseer::resolver::mounted_nodes_kept() > before, "no mounted node was kept");
    assert_eq!(number_at(&host, "weight/CAL/s/History/[d2]/kcal"), Some(40.0));
    assert_eq!(number_at(&host, "weight/whole"), Some(60.0));
}

#[test]
fn a_value_that_reads_a_context_of_the_host_reads_the_hosts() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("context");
    let host = documents.open("host.os").expect("open");
    assert_eq!(
        value_at(&host, "weight/CAL/s/History/[d1]/seen"),
        Some(OverseerValue::String("host blue".to_string()))
    );
}

#[test]
fn a_host_shows_the_same_whether_it_keeps_the_mounted_values_or_works_them_out_again() {
    let _serial = serial();
    let _keep_again = KeepAgain;
    let (_kept, documents) = sandbox("same_kept");
    let kept = documents.open("host.os").expect("open");
    overseer::resolver::keep_mounted_values(false);
    let (_again, documents) = sandbox("same_again");
    let again = documents.open("host.os").expect("open");
    let kept = worked_out_under_the_mount(&kept);
    assert!(!kept.is_empty());
    assert_eq!(kept, worked_out_under_the_mount(&again));
}

#[test]
fn a_mounted_value_that_reads_the_clock_reads_it_when_the_host_is_worked_out() {
    let _serial = serial();
    struct LetGoOfTheClock;
    impl Drop for LetGoOfTheClock {
        fn drop(&mut self) {
            FormulaEvaluator::set_time_override(None);
        }
    }
    let _let_go = LetGoOfTheClock;
    let (_sandbox, documents) = sandbox("clock");
    let first = chrono::DateTime::parse_from_rfc3339("2026-03-01T10:00:00Z").unwrap().with_timezone(&chrono::Utc);
    FormulaEvaluator::set_time_override(Some(first));
    let host = documents.open("host.os").expect("open");
    let then = value_at(&host, "weight/today_here");
    assert_eq!(value_at(&host, "weight/CAL/s/History/[d1]/on"), then);
    // The file has not changed, so the host takes it as it was read on the first day.
    FormulaEvaluator::set_time_override(Some(first + chrono::Duration::days(1)));
    let host = documents.open("host.os").expect("open again");
    let now = value_at(&host, "weight/today_here");
    assert_ne!(now, then);
    assert_eq!(value_at(&host, "weight/CAL/s/History/[d1]/on"), now);
}
