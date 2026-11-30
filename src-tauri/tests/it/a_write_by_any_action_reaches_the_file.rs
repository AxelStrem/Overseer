//! Every action that writes a value leaves it in the file, wherever a template put the node.
//!
//! A node a template gives is written out only when it carries the marks saying it was written
//! here; without them the writer takes the value for the template's and leaves it out, and the
//! press answers ok having changed nothing on disk. Each action used to set those marks with its
//! own copy of the code, and the copies drifted apart. These press each action into the three
//! places a template puts a field - an entry of a list, an instance standing alone, and an
//! instance inside an entry - and read the file.

use crate::common::serial;
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::OverseerFileHandler;
use overseer::server::DocumentRoot;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Pick {
            string name = ""
            int qty = 0
            bool on = false
            button set_it {
                on click {
                    set (path="../qty") = 7
                }
            }
            button inc_it {
                on click {
                    inc (path="../qty", by=2)
                }
            }
            button toggle_it {
                on click {
                    toggle (path="../on")
                }
            }
        }
        div Row (layout="horizontal") {
            string id = ""
            int qty = 0
            bool on = false
            <Pick> picked {
            }
            button set_it {
                on click {
                    set (path="../qty") = 7
                }
            }
            button inc_it {
                on click {
                    inc (path="../qty", by=2)
                }
            }
            button toggle_it {
                on click {
                    toggle (path="../on")
                }
            }
            button copy_it {
                on click {
                    set (path="../picked", from-list="/t/Source", key-field="name", key-value="x")
                }
            }
            button copy_path {
                on click {
                    set (path="../picked", from-path="/t/kept")
                }
            }
        }
    }

    list Rows (entry=<Row>, key="id") {
        - {
            - id = "a"
        }
        - {
            - id = "b"
        }
    }

    <Pick> single {
    }

    <Pick> kept {
        - name = "x"
        - qty = 9
    }

    list Source (entry=<Pick>, key="name") {
        - {
            - name = "x"
            - qty = 9
        }
    }

    button set_in (label="s") {
        on click {
            set_in_list (list="/t/Rows", key-field="id", key-value="b", field="qty") = 4
        }
    }

    button add (label="a") {
        on click {
            append (list="/t/Rows") {
                - id = "c"
                - qty = 3
            }
        }
    }
}
"#;

/// Presses a button and gives back the file as it is afterwards, having checked that a second
/// save of what was written gives the same text.
fn press(button: &str) -> String {
    let _guard = serial();
    let root = std::env::temp_dir().join(format!(
        "overseer_any_write_{}_{}",
        button.replace(['/', '[', ']'], "_"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOCUMENT).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let service = DocumentRoot::new(&root).unwrap();
    service
        .run_event("d.os", &format!("t/{}", button), "click")
        .unwrap_or_else(|e| panic!("{} was refused: {}", button, e));
    let after = std::fs::read_to_string(root.join("d.os")).unwrap();
    let nodes = DocumentManager::with_document(Some(root.clone()), || app_api::load_document(after.clone())).unwrap();
    assert_eq!(OverseerFileHandler::serialize_nodes(&nodes).unwrap(), after, "a second save after {} changed the file", button);
    after
}

/// The file with one block in it replaced, failing if the block is not there.
fn with(before: &str, after: &str) -> String {
    assert!(DOCUMENT.contains(before), "the document has no {:?}", before);
    DOCUMENT.replacen(before, after, 1)
}

const ENTRY_A: &str = "        - {\n            - id = \"a\"\n        }\n";
const SINGLE: &str = "    <Pick> single {\n    }\n";

fn entry_a(lines: &str) -> String {
    with(ENTRY_A, &format!("        - {{\n            - id = \"a\"\n{}        }}\n", lines))
}

fn single(lines: &str) -> String {
    with(SINGLE, &format!("    <Pick> single {{\n{}    }}\n", lines))
}

#[test]
fn a_set_into_an_entry_reaches_the_file() {
    assert_eq!(press("Rows/[a]/set_it"), entry_a("            - qty = 7\n"));
}

#[test]
fn an_inc_into_an_entry_reaches_the_file() {
    assert_eq!(press("Rows/[a]/inc_it"), entry_a("            - qty = 2\n"));
}

#[test]
fn a_toggle_into_an_entry_reaches_the_file() {
    assert_eq!(press("Rows/[a]/toggle_it"), entry_a("            - on = true\n"));
}

#[test]
fn a_set_into_an_instance_reaches_the_file() {
    assert_eq!(press("single/set_it"), single("        - qty = 7\n"));
}

#[test]
fn an_inc_into_an_instance_reaches_the_file() {
    assert_eq!(press("single/inc_it"), single("        - qty = 2\n"));
}

#[test]
fn a_toggle_into_an_instance_reaches_the_file() {
    assert_eq!(press("single/toggle_it"), single("        - on = true\n"));
}

fn picked_in_a(lines: &str) -> String {
    entry_a(&format!("            - picked {{\n{}            }}\n", lines))
}

#[test]
fn a_set_into_an_instance_inside_an_entry_reaches_the_file() {
    assert_eq!(press("Rows/[a]/picked/set_it"), picked_in_a("                - qty = 7\n"));
}

#[test]
fn an_inc_into_an_instance_inside_an_entry_reaches_the_file() {
    assert_eq!(press("Rows/[a]/picked/inc_it"), picked_in_a("                - qty = 2\n"));
}

#[test]
fn a_toggle_into_an_instance_inside_an_entry_reaches_the_file() {
    // `toggle` left no mark saying the value was edited here, and inside an instance an entry's
    // template holds that is the one mark the writer goes by.
    assert_eq!(press("Rows/[a]/picked/toggle_it"), picked_in_a("                - on = true\n"));
}

#[test]
fn a_set_in_list_reaches_the_file() {
    let entry_b = "        - {\n            - id = \"b\"\n        }\n";
    let written = "        - {\n            - id = \"b\"\n            - qty = 4\n        }\n";
    assert_eq!(press("set_in"), with(entry_b, written));
}

#[test]
fn an_append_with_overrides_reaches_the_file() {
    let last = "            - id = \"b\"\n        }\n";
    let added = "            - id = \"b\"\n        }\n        - {\n            - id = \"c\"\n            - qty = 3\n        }\n";
    assert_eq!(press("add"), with(last, added));
}

#[test]
fn a_set_from_a_list_into_an_entry_reaches_the_file() {
    // It left every mark alone, so the entry was written back as the text it was read from.
    assert_eq!(
        press("Rows/[a]/copy_it"),
        picked_in_a("                - name = \"x\"\n                - qty = 9\n")
    );
}

#[test]
fn a_set_from_a_path_into_an_entry_reaches_the_file() {
    assert_eq!(
        press("Rows/[a]/copy_path"),
        picked_in_a("                - name = \"x\"\n                - qty = 9\n")
    );
}
