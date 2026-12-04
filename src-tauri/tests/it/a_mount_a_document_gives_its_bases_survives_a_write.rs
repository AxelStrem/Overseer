//! A document that says where its base's mount reads from keeps saying so when written to.
//!
//! A base can leave a mount's file to the documents made from it, `- FOOD (source=..., lazy=false)`.
//! What the mount brought in read to the writer as pieces added to a block the override never had,
//! and with no braces to put them in it gave up on the override and on every block around it. The
//! document was written again from what it resolved to: its root's name and the mount went, and a
//! value of the base's was written as though the document had set it.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::{Path, PathBuf};

const BASE: &str = r#"tab w (label="Weight", mutable=true) {
    mount FOOD (source="calories/calories.os/food/Days", mutable=false, hidden=true) { }
    div (hidden=true) {
        float per_kg = 7700
        div Day (layout="vertical") {
            float kg = null
            float kcal = $(FOOD/Days.at(date())/kcal)
        }
    }
    float note = 0
    calendar Days (entry=<Day>, period="month", at="2026-08-03", view="month") { }
}
"#;

const FOOD: &str = r#"div (hidden=true) {
    div Record {
        int kcal = 0
    }
}
tab food {
    calendar Days (entry=<Record>, period="day", at="2026-08-03", view="day") {
        - 2026-08-03 {
            - kcal = 1500
        }
    }
}
"#;

const DERIVED: &str = "<base.os/w> w {\n    - FOOD (source=\"food.os/food/Days\", lazy=false)\n    - Days {\n        - 2026-08-03 {\n            - kg = 80\n        }\n    }\n}\n";

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_bases_mount_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("base.os"), BASE).unwrap();
    std::fs::write(root.join("food.os"), FOOD).unwrap();
    std::fs::write(root.join("d.os"), DERIVED).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    root
}

fn on_disk(root: &Path) -> String {
    std::fs::read_to_string(root.join("d.os")).unwrap()
}

#[test]
fn a_field_written_leaves_the_mount_and_the_roots_name_as_they_were() {
    let _guard = serial();
    let root = folder("field");
    let service = DocumentRoot::new(&root).unwrap();
    service.set_at("d.os", "w/note", OverseerValue::Float(2.5)).expect("the write");
    assert_eq!(
        on_disk(&root),
        "<base.os/w> w {\n    - FOOD (source=\"food.os/food/Days\", lazy=false)\n    - note = 2.5\n    - Days {\n        - 2026-08-03 {\n            - kg = 80\n        }\n    }\n}\n"
    );
}

#[test]
fn a_day_written_leaves_the_mount_and_the_roots_name_as_they_were() {
    let _guard = serial();
    let root = folder("day");
    let service = DocumentRoot::new(&root).unwrap();
    service.set_at("d.os", "w/Days/2026-08-04/kg", OverseerValue::Float(79.5)).expect("the write");
    assert_eq!(
        on_disk(&root),
        "<base.os/w> w {\n    - FOOD (source=\"food.os/food/Days\", lazy=false)\n    - Days {\n        - 2026-08-03 {\n            - kg = 80\n        }\n        - 2026-08-04 {\n            - kg = 79.5\n        }\n    }\n}\n"
    );
    // And the mount still reads the food file.
    let nodes = DocumentRoot::new(&root).unwrap().open("d.os").expect("open");
    let kcal = overseer::addressing::find(&nodes, "w/Days/2026-08-03/kcal").expect("the day's kcal");
    let value = kcal.parameters.get("_computed_value").or_else(|| kcal.parameters.get("value"));
    assert!(matches!(value, Some(OverseerValue::Integer(1500))) || matches!(value, Some(OverseerValue::Float(f)) if *f == 1500.0), "{:?}", value);
}
