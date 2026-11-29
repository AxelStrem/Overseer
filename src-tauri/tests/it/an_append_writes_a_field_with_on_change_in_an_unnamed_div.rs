//! An append that sets a field the template gives an `on change` body, inside an unnamed div,
//! keeps the value in the file.
//!
//! The writer hoists the values set inside an unnamed wrapper onto the entry, and took a field
//! with any children for more than a value, so the entry was written as `- { }`.

use crate::common::serial;
use overseer::server::DocumentRoot;

const BASE: &str = r##"tab log (mutable=true) {
    div (hidden=true) {
        div Meal {
            div (layout="horizontal") {
                int grams = 0 {
                    on change {
                        set (path="../other") = 1
                    }
                }
            }
            int other = 0
        }
    }
    list meals (entry=<Meal>)
    button add (label="Add") {
        on click {
            append (list="/log/meals") {
                - grams = 150
            }
        }
    }
}
"##;

#[test]
fn a_value_set_on_a_field_with_on_change_inside_an_unnamed_div_is_written() {
    let _guard = serial();
    let root = std::env::temp_dir().join(format!("overseer_append_on_change_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), BASE).unwrap();

    DocumentRoot::new(&root).unwrap().run_event("d.os", "log/add", "click").expect("the press");

    let saved = std::fs::read_to_string(root.join("d.os")).unwrap();
    assert!(
        saved.contains("list meals (entry=<Meal>) {\n        - {\n            - grams = 150\n        }\n    }"),
        "the entry keeps its value:\n{}",
        saved
    );
}
