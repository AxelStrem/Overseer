//! A mount a base declares belongs to the base: a document made from it has the mounted file
//! brought in on open, and writes none of what came in. The calorie tracker is the case - its
//! template mounts the food catalogue beside it, and the catalogue is itself made from a
//! template, so what the mount brings in is a document's own overrides; the first meal logged
//! wrote the whole catalogue into the tracker as `- FOODS { - Catalog { ... } }`.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::collections::HashMap;
use std::path::PathBuf;

const CATALOGUE_BASE: &str = r#"div (hidden=true) {
    div Food {
        string handle = ""
        float kcal = 100
    }
}

tab catalogue (mutable=true) {
    list Catalog (entry=<Food>, key="handle") { }
}
"#;

const CATALOGUE: &str = r#"<catalogue_base.os/catalogue> catalogue {
    - Catalog {
        - {
            - handle = "apple"
            - kcal = 52
        }
    }
}
"#;

const TRACKER_BASE: &str = r#"div (hidden=true) {
    div Meal {
        string food = ""
        float kcal = $(FOODS/Catalog.filter(|x| x/handle == ../food)/kcal)
    }
}

tab tracker (mutable=true) {
    mount FOODS (hidden=true, lazy=false, mutable=false, source="foods.os/catalogue/Catalog") { }
    string draft = ""
    list Meals (entry=<Meal>) { }
}
"#;

const TRACKER: &str = r#"<tracker_base.os/tracker> tracker {
    - Meals {
        - {
            - food = "apple"
        }
    }
}
"#;

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_bases_mount_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (name, text) in [
        ("catalogue_base.os", CATALOGUE_BASE),
        ("foods.os", CATALOGUE),
        ("tracker_base.os", TRACKER_BASE),
        ("tracker.os", TRACKER),
    ] {
        std::fs::write(root.join(name), text).unwrap();
    }
    root
}

fn opened(root: &PathBuf) -> DocumentRoot {
    overseer::document_disk::settled();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(root).unwrap();
    documents.open("tracker.os").expect("open");
    documents
}

#[test]
fn an_entry_appended_to_a_document_whose_base_mounts_a_derived_file_writes_only_the_entry() {
    let _guard = serial();
    let root = folder("append");
    let documents = opened(&root);
    let fields: HashMap<String, OverseerValue> =
        [("food".to_string(), OverseerValue::String("apple".into()))].into_iter().collect();
    documents.append_at("tracker.os", "tracker/Meals", &fields).expect("append");

    let written = std::fs::read_to_string(root.join("tracker.os")).unwrap();
    assert!(!written.contains("FOODS"), "what the mount brought in was written into the document:\n{written}");
    assert_eq!(
        written,
        TRACKER.replace(
            "            - food = \"apple\"\n        }\n",
            "            - food = \"apple\"\n        }\n        - {\n            - food = \"apple\"\n        }\n",
        ),
    );
    assert_eq!(std::fs::read_to_string(root.join("foods.os")).unwrap(), CATALOGUE);
    let _ = std::fs::remove_dir_all(&root);
}
