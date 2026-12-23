//! `clear` takes away what an entry wrote in a field, and what its template gives the field stands
//! again - in the answer to the press, not only once the document is opened afresh.
//!
//! The field was left holding nothing: it drew empty, and what read it said "invalid formula
//! error" until the page was loaded again.

use crate::common::serialised;
use overseer::app_api;
use overseer::types::*;

const DOCUMENT: &str = r#"div (hidden=true) {
    div Row {
        string id = ""
        int five = 5
        int twice = $(five * 2)
        int six = $(five + 1)
        int tenfold = $(six * 10)
        button clear_five {
            on click {
                clear (path="../five")
            }
        }
        button clear_six {
            on click {
                clear (path="../six")
            }
        }
    }
}

tab t (mutable=true) {
    list Rows (entry=<Row>, key="id") {
        - {
            - id = "a"
            - five = 8
            - six = 1
        }
    }
}
"#;

fn reads(nodes: &[OverseerNode], field: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, &format!("t/Rows/[a]/{}", field)).expect("the field");
    node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")).cloned()
}

#[test]
fn a_cleared_field_holds_what_its_template_gives_it_at_once() {
    serialised(|| {
        let root = std::env::temp_dir().join(format!("overseer_cleared_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("d.os");
        std::fs::write(&file, DOCUMENT).unwrap();
        let path = file.to_string_lossy().into_owned();
        app_api::forget_baseline();
        overseer::viewstate::forget_all();

        let mut page = app_api::load_document(DOCUMENT.to_string()).expect("open");
        let mut press = |button: &str| {
            let at = overseer::addressing::name_path(&page, &format!("t/Rows/[a]/{}", button)).unwrap();
            let answer = app_api::run_event_at(&path, "d.os", at, "click".into(), "s", vec![], vec![]).expect("the press");
            match (answer.changes, answer.nodes) {
                (Some(changes), _) => overseer::delta::apply(&mut page, changes),
                (None, Some(nodes)) => page = nodes,
                (None, None) => panic!("an answer with neither changes nor a document"),
            }
            ["five", "twice", "six", "tenfold"].map(|field| reads(&page, field))
        };
        let ints = |all: [i64; 4]| all.map(|n| Some(OverseerValue::Integer(n)));
        assert_eq!(press("clear_five"), ints([5, 10, 1, 10]));
        assert_eq!(press("clear_six"), ints([5, 10, 6, 60]), "a formula the template gives stands again too");

        let written = std::fs::read_to_string(&file).unwrap();
        assert_eq!(written, DOCUMENT.replace("            - five = 8\n            - six = 1\n", ""));
        let _ = std::fs::remove_dir_all(&root);
    });
}
