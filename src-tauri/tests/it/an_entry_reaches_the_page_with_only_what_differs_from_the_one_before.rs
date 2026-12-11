//! An entry made from a template, after one of the same type, goes to the page with only what
//! differs from that one, and the children under it against that one's children - see `Against`.
//! The page fills it in (`fillThinned`), as `fill_thinned` does here, to what it was sent before.
//! `GET /doc/<name>`'s reader, which is not the page, is given every entry whole (`ForAReader`).

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use serde_json::json;
use std::path::PathBuf;

const DIARY: &str = r#"tab diary (label="Diary", mutable=true) {
    div (hidden=true) {
        div Day (layout="horizontal") {
            date day (label="Day") = "2026-01-01"
            int mood (label="Mood") = 3
            bool good (label="Good day", mutable=false) = $(mood > 2)
            text note = ""
        }
    }

    list Days (entry=<Day>, key="day") {
        - {
            - day = "2026-01-01"
            - mood = 4
            - note = "first"
        }
        - {
            - day = "2026-01-02"
            - mood = 1
        }
        - {
            - day = "2026-01-03"
            - mood = 1
            - note = "third"
        }
    }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_thinned_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("diary.os"), DIARY).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn find<'a>(value: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
    if value.get("name").and_then(|n| n.as_str()) == Some(name) {
        return Some(value);
    }
    let children = value.get("children").and_then(|c| c.as_array()).or_else(|| value.as_array())?;
    children.iter().find_map(|child| find(child, name))
}

fn days(answer: &serde_json::Value) -> Vec<serde_json::Value> {
    find(answer, "Days").expect("the list")["children"].as_array().expect("its entries").clone()
}

fn field<'a>(entry: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    &find(entry, name).unwrap_or_else(|| panic!("no {name} in {entry}"))["parameters"]
}

fn open(documents: &DocumentRoot) -> serde_json::Value {
    documents
        .command_for("alice", Some("diary.os"), "parse_overseer_content", &json!({ "content": DIARY, "path": "diary.os" }))
        .expect("the open was refused")
}

#[test]
fn an_entry_after_one_of_its_type_is_sent_with_what_differs() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("open");
    let answer = open(&documents);
    let days = days(&answer);
    assert_eq!(days.len(), 3);

    // The first goes whole.
    assert!(days[0].get("thin").is_none());
    assert_eq!(field(&days[0], "mood")["label"], "Mood");
    assert_eq!(days[0]["parameters"]["_from_template"], true);

    // The second only says what is its own: a value, a computed value that differs, and the note
    // it does not write, which it takes from the template, as the first did not.
    assert_eq!(days[1]["thin"], true);
    assert_eq!(days[1]["parameters"], json!({}));
    assert_eq!(field(&days[1], "day"), &json!({ "value": "2026-01-02" }));
    assert_eq!(field(&days[1], "mood"), &json!({ "value": 1 }));
    assert_eq!(field(&days[1], "good"), &json!({ "_computed_value": false }));
    assert_eq!(field(&days[1], "note"), &json!({ "value": "" }));

    // The third has the same good day as the second, and says nothing of it.
    assert_eq!(days[2]["thin"], true);
    assert_eq!(field(&days[2], "good"), &json!({}));
    assert_eq!(field(&days[2], "mood"), &json!({}));
}

#[test]
fn a_thinned_answer_filled_in_is_the_whole_answer() {
    let _guard = serial();
    let (_sandbox, documents) = sandbox("filled");
    let mut answer = open(&documents);
    fill_thinned(&mut answer);
    let days = days(&answer);
    for (day, (mood, note)) in days.iter().zip([(4, "first"), (1, ""), (1, "third")]) {
        assert!(day.get("thin").is_none());
        assert_eq!(day["parameters"]["_from_template"], true);
        assert_eq!(field(day, "mood")["label"], "Mood");
        assert_eq!(field(day, "mood")["value"], mood);
        assert_eq!(field(day, "note")["value"], note);
        assert_eq!(field(day, "good")["label"], "Good day");
        assert_eq!(field(day, "good")["mutable"], false);
        assert_eq!(field(day, "good")["_computed_value"], json!(mood > 2));
    }

    // And as a reader that is not the page has it, every entry whole: the same.
    let resolved = overseer::app_api::resolve_selective_with_text(DIARY.to_string(), vec![], None).expect("the diary");
    let whole = serde_json::to_value(ForAReader(&resolved.nodes)).unwrap();
    assert!(!whole.to_string().contains("\"thin\""), "a reader's open is thinned");
    let mut thinned = serde_json::to_value(ForThePage(&resolved.nodes)).unwrap();
    assert!(thinned.to_string().contains("\"thin\""), "the page's open is not thinned");
    fill_thinned(&mut thinned);
    assert_eq!(thinned, whole);
}

#[test]
fn a_parameter_one_entry_has_and_the_next_has_not_is_sent_as_null() {
    let entry = |n: usize, label: Option<&str>| {
        let mut field = OverseerNode::new_with_type("int".to_string(), Some("mood".to_string()));
        if let Some(label) = label {
            field.parameters.insert("label", OverseerValue::String(label.into()));
        }
        field.parameters.insert("value", OverseerValue::Integer(n as i64));
        let mut entry = OverseerNode::new_with_type("Day".to_string(), Some(format!("Day__{n}")));
        entry.parameters.insert("_from_template", OverseerValue::Boolean(true));
        entry.children.push(field);
        entry
    };
    let mut list = OverseerNode::new_with_type("list".to_string(), Some("Days".to_string()));
    list.children = vec![entry(1, Some("Mood")), entry(2, None), entry(3, Some("Mood"))];
    let page = serde_json::to_value(ForThePage(&list)).unwrap();
    assert_eq!(page["children"][1]["children"][0]["parameters"], json!({ "value": 2, "label": null }));
    assert_eq!(page["children"][2]["children"][0]["parameters"], json!({ "value": 3, "label": "Mood" }));

    let FromThePage(read): FromThePage<OverseerNode> = serde_json::from_value(page).unwrap();
    assert_eq!(read.children[1].children[0].parameters.get("label"), None);
    assert_eq!(read.children[2].children[0].parameters.get("label"), Some(&OverseerValue::String("Mood".into())));
    assert_eq!(read.children[2].children[0].parameters.get("value"), Some(&OverseerValue::Integer(3)));

    // Off the page, every entry goes whole.
    let plain = serde_json::to_value(&list).unwrap();
    assert_eq!(plain["children"][1]["children"][0]["parameters"]["value"], json!({ "Integer": 2 }));
    assert!(plain["children"][1].get("thin").is_none());
}

#[test]
fn an_entry_of_another_type_or_not_from_a_template_goes_whole() {
    let node = |ty: &str, name: &str, from_template: bool| {
        let mut n = OverseerNode::new_with_type(ty.to_string(), Some(name.to_string()));
        n.parameters.insert("label", OverseerValue::String("Same".into()));
        if from_template {
            n.parameters.insert("_from_template", OverseerValue::Boolean(true));
        }
        n
    };
    let mut list = OverseerNode::new_with_type("div".to_string(), Some("box".to_string()));
    list.children = vec![node("Day", "a", true), node("Week", "b", true), node("Week", "c", false), node("Week", "d", true)];
    let page = serde_json::to_value(ForThePage(&list)).unwrap();
    for at in 0..4 {
        assert!(page["children"][at].get("thin").is_none(), "{at} was thinned: {page}");
        assert_eq!(page["children"][at]["parameters"]["label"], "Same");
    }
}
