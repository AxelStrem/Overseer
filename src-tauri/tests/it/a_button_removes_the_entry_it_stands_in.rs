//! `remove (path="..")` in a button takes away the entry the button is in, with no key.
//!
//! A log whose entries hold nothing unique - five plain apples on one day - cannot say which
//! entry `remove (list, key-value)` is to take, and refuses the press when two hold the key. The
//! press itself stands in exactly one entry, so the path to it names the entry whatever its
//! neighbours hold.

use crate::common::serial;
use overseer::server::DocumentRoot;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row (layout="vertical") {
            string food = ""
            int n = 0
            div (layout="horizontal") {
                button del (label="Remove") {
                    on click {
                        remove (path="..")
                        set (path="/t/last") = $(../food)
                    }
                }
            }
        }
        div Part (layout="horizontal") {
            string name = ""
            button del (label="Remove") {
                on click {
                    remove (path="..")
                }
            }
        }
        div Dish (layout="vertical") {
            string title = ""
            list parts (entry=<Part>) {
            }
        }
        div Mistaken (layout="vertical") {
            string food = ""
            button here (label="Here") {
                on click {
                    remove (path=".")
                }
            }
            button both (label="Both") {
                on click {
                    remove (path="..", list="/t/log", key-field="food", key-value="apple")
                }
            }
        }
    }
    string last = ""
    list log (entry=<Row>) {
        - {
            - food = "apple"
            - n = 1
        }
        - {
            - food = "apple"
            - n = 1
        }
        - {
            - food = "soup"
            - n = 2
        }
    }
    list dishes (entry=<Dish>) {
        - {
            - title = "stew"
            list parts {
                - {
                    - name = "beef"
                }
                - {
                    - name = "carrot"
                }
            }
        }
    }
    list oops (entry=<Mistaken>) {
        - {
            - food = "apple"
        }
    }
}
"#;

struct Press {
    outcome: Result<(), String>,
    before: String,
    after: String,
    root: std::path::PathBuf,
    service: DocumentRoot,
}

/// Presses `button` of the entry of `list` at `at`, in a copy of the document.
fn press(list: &str, at: usize, button: &str) -> Press {
    let root = std::env::temp_dir().join(format!("overseer_button_removes_{}_{}_{}_{}", list.replace('/', "_"), at, button, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOCUMENT).unwrap();
    overseer::app_api::forget_baseline();
    let service = DocumentRoot::new(&root).unwrap();
    let entry = service.read_at("d.os", &format!("t/{}", list)).unwrap().child_addresses[at].clone();
    let outcome = service
        .run_event("d.os", &format!("{}/{}", entry, button), "click")
        .map(|_| ())
        .map_err(|e| format!("{:?}", e));
    let after = std::fs::read_to_string(root.join("d.os")).unwrap();
    Press { outcome, before: DOCUMENT.to_string(), after, root, service }
}

impl Drop for Press {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn lines_of(text: &str) -> Vec<&str> {
    text.lines().collect()
}

#[test]
fn a_button_takes_away_its_own_entry_though_a_neighbour_holds_the_same_values() {
    let _guard = serial();
    let pressed = press("log", 1, "del");
    pressed.outcome.as_ref().expect("the press was refused");
    // One in the log, one in `oops`.
    assert_eq!(pressed.after.matches("- food = \"apple\"").count(), 2, "{}", pressed.after);
    assert_eq!(pressed.after.matches("- food = \"soup\"").count(), 1, "{}", pressed.after);
    // The file lost the second entry's four lines and gained none: `last` was already a line.
    let before = lines_of(&pressed.before);
    let after = lines_of(&pressed.after);
    assert_eq!(before.len() - after.len(), 4, "an entry is `- {{`, two fields and `}}`");
}

#[test]
fn a_press_goes_on_reading_the_entry_it_took_away() {
    let _guard = serial();
    let pressed = press("log", 2, "del");
    pressed.outcome.as_ref().expect("the press was refused");
    assert!(pressed.after.contains("string last = \"soup\""), "{}", pressed.after);
    assert!(!pressed.after.contains("- food = \"soup\""), "{}", pressed.after);
}

#[test]
fn a_button_of_an_entry_nested_in_an_entry_takes_away_that_inner_entry_only() {
    let _guard = serial();
    let pressed = press("dishes/Dish__1/parts", 0, "del");
    pressed.outcome.as_ref().expect("the press was refused");
    assert!(!pressed.after.contains("beef"), "{}", pressed.after);
    assert!(pressed.after.contains("carrot"), "{}", pressed.after);
    assert!(pressed.after.contains("stew"), "{}", pressed.after);
}

#[test]
fn one_undo_gives_the_entry_back_in_its_place() {
    let _guard = serial();
    let pressed = press("log", 0, "del");
    pressed.outcome.as_ref().expect("the press was refused");
    assert_ne!(pressed.after, pressed.before);
    pressed.service.undo("d.os").expect("undo");
    let back = std::fs::read_to_string(pressed.root.join("d.os")).unwrap();
    assert_eq!(back, pressed.before);
}

#[test]
fn a_path_naming_no_entry_of_a_list_refuses_the_press_and_writes_nothing() {
    let _guard = serial();
    let pressed = press("oops", 0, "here");
    assert!(pressed.outcome.is_err(), "the press was not refused");
    assert_eq!(pressed.after, pressed.before);
}

#[test]
fn a_path_given_with_a_key_refuses_the_press_and_writes_nothing() {
    let _guard = serial();
    let pressed = press("oops", 0, "both");
    let refusal = pressed.outcome.clone().expect_err("the press was not refused");
    assert!(refusal.contains("either a path or a list"), "{}", refusal);
    assert_eq!(pressed.after, pressed.before);
}
