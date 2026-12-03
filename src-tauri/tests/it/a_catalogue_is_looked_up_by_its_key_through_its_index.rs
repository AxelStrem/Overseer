//! `find` on a keyed list is answered from the list's equality index, as a filter on the key is,
//! and finds what walking the list found.
//!
//! A food tracker holds each meal up against its food in a mounted catalogue, reading seven of the
//! food's fields through `FOODS/Catalog.find(handle)`; each of them walked the catalogue. The
//! index a filter on the key builds once a pass now answers them too, and where it cannot say -
//! a value of another kind than the keys - the walk does, as before.

use crate::common::serial;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::types::*;

const FOODS: &str = r#"tab food_catalog (label="Foods") {
    div (hidden=true) {
        div Food (layout="horizontal") {
            string handle = "unnamed"
            float kcal = 0
        }
    }
    list Catalog (entry=<Food>, key="handle") {
        - {
            - handle = "oats"
            - kcal = 389
        }
        - {
            - handle = "milk"
            - kcal = 42
        }
        - {
            - handle = "beef"
            - kcal = 250
        }
    }
}
"#;

const TRACKER: &str = r#"tab tracker (label="Tracker", mutable=true) {
    mount FOODS (hidden=true, lazy=false, mutable=false, source="foods.os/food_catalog/Catalog") { }
    div (hidden=true) {
        div Meal (layout="horizontal") {
            string food = ""
            float kcal = $(FOODS/Catalog.find(food)/kcal)
            int known = $(FOODS/Catalog.find(food).count())
            float doubled = $(FOODS/Catalog.find(food).map(|x| x/kcal * 2).sum())
        }
    }
    list Meals (entry=<Meal>) {
        - {
            - food = "milk"
        }
        - {
            - food = "beef"
        }
        - {
            - food = "oats"
        }
        - {
            - food = "kale"
        }
    }
}
"#;

const NUMBERED: &str = r#"tab t (label="T") {
    div (hidden=true) {
        div Row {
            int id = 0
            string name = ""
        }
    }
    list Rows (entry=<Row>, key="id") {
        - {
            - id = 5
            - name = "five"
        }
        - {
            - id = 7
            - name = "seven"
        }
    }
    string by_number = $(Rows.find(7)/name)
    string by_text = $(Rows.find("5")/name)
    int counted_by_text = $(Rows.find("7").count())
    int nothing = $(Rows.find(6).count())
}
"#;

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_find_by_index_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("foods.os"), FOODS).unwrap();
    std::fs::write(root.join("tracker.os"), TRACKER).unwrap();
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

#[test]
fn a_find_through_a_mount_finds_each_food_by_its_handle() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("values");
    let tracker = documents.open("tracker.os").expect("open");
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__1/kcal"), Some(42.0));
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__2/kcal"), Some(250.0));
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__3/kcal"), Some(389.0));
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__3/known"), Some(1.0));
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__2/doubled"), Some(500.0));
    // A handle the catalogue does not hold finds nothing.
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__4/known"), Some(0.0));
    assert_eq!(number_at(&tracker, "tracker/Meals/Meal__4/doubled"), Some(0.0));
}

#[test]
fn every_find_through_a_mount_is_answered_by_the_index() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("answered");
    let before = FormulaEvaluator::index_answers();
    documents.open("tracker.os").expect("open");
    // Three finds in each of four meals, the one that finds nothing among them.
    let answered = FormulaEvaluator::index_answers() - before;
    assert!(answered >= 12, "only {answered} of the twelve finds were answered by the index");
}

#[test]
fn a_find_by_a_value_of_another_kind_than_the_keys_still_finds_it() {
    let _serial = serial();
    let nodes = overseer::app_api::load_document(NUMBERED.to_string()).expect("load");
    let text = |address: &str| match value_at(&nodes, address) {
        Some(OverseerValue::String(s)) => s,
        other => panic!("`{address}` is not a string: {other:?}"),
    };
    assert_eq!(text("t/by_number"), "seven");
    // `"5"` equals `5`, which no index of numbers can say: the walk answers it.
    assert_eq!(text("t/by_text"), "five");
    assert_eq!(number_at(&nodes, "t/counted_by_text"), Some(1.0));
    assert_eq!(number_at(&nodes, "t/nothing"), Some(0.0));
}
