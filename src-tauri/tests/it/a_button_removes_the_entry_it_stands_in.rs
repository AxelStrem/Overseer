//! `remove (path="..")` in a button of an entry takes away that entry, and only it.
//!
//! The keyed form, `remove (list, key-field, key-value)`, finds the entry by a field it holds, and
//! cannot tell apart entries that hold the same - a food log with five plain apples on one day,
//! say. A press stands in one entry, so a path from the button names it whatever its neighbours
//! hold, and whether or not its list has a key.

use crate::common::serial;
use overseer::server::DocumentRoot;

const DOCUMENT: &str = r#"tab f (label="Food", mutable=true) {
    div (hidden=true) {
        div Part {
            string name = ""
            button del (label="x") {
                on click {
                    remove (path="..")
                }
            }
        }
        div Meal {
            string food = ""
            int n = 0
            div (layout="horizontal") {
                button del (label="x") {
                    on click {
                        remove (path="..")
                        set (path="/f/last") = $(../food)
                    }
                }
            }
            button self (label="?") {
                on click {
                    remove (path=".")
                }
            }
            button both (label="!") {
                on click {
                    remove (path="..", list="/f/log", key-value="apple")
                }
            }
            list parts (entry=<Part>) {
            }
        }
    }
    string last = ""
    list log (entry=<Meal>) {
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
            - parts {
                - {
                    - name = "carrot"
                }
                - {
                    - name = "leek"
                }
            }
        }
    }
}
"#;

/// Presses `button` of the `at`th entry of the log - or, with `part`, of that entry's part - in a
/// copy of the document; gives back what the press answered, the file it left, and the file after
/// one undo.
fn press(at: usize, part: Option<usize>, button: &str) -> (Result<(), String>, String, String) {
    let _guard = serial();
    let root = std::env::temp_dir().join(format!(
        "overseer_remove_here_{}_{:?}_{}_{}",
        at,
        part,
        button,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOCUMENT).unwrap();
    overseer::app_api::forget_baseline();
    let service = DocumentRoot::new(&root).unwrap();
    let mut entry = service.read_at("d.os", "f/log").unwrap().child_addresses[at].clone();
    if let Some(part) = part {
        entry = service.read_at("d.os", &format!("{}/parts", entry)).unwrap().child_addresses[part].clone();
    }
    let outcome = service
        .run_event("d.os", &format!("{}/{}", entry, button), "click")
        .map(|_| ())
        .map_err(|e| format!("{:?}", e));
    let after = std::fs::read_to_string(root.join("d.os")).unwrap();
    let undone = if outcome.is_ok() {
        service.undo("d.os").unwrap();
        std::fs::read_to_string(root.join("d.os")).unwrap()
    } else {
        after.clone()
    };
    let _ = std::fs::remove_dir_all(&root);
    (outcome, after, undone)
}

fn held(text: &str, line: &str) -> usize {
    text.matches(line).count()
}

#[test]
fn the_second_of_two_identical_entries_leaves_and_the_first_stays() {
    let (outcome, after, _) = press(1, None, "del");
    assert!(outcome.is_ok(), "the press was refused: {:?}", outcome.err());
    assert_eq!(held(&after, "- food = \"apple\""), 1, "not exactly one apple left:\n{}", after);
    assert_eq!(held(&after, "- food = \"soup\""), 1, "another entry went with it:\n{}", after);
}

#[test]
fn the_press_goes_on_reading_the_entry_it_removed() {
    let (outcome, after, _) = press(2, None, "del");
    assert!(outcome.is_ok(), "the press was refused: {:?}", outcome.err());
    assert_eq!(held(&after, "- food = \"soup\""), 0, "the entry is still there:\n{}", after);
    assert_eq!(held(&after, "- food = \"apple\""), 2, "another entry went with it:\n{}", after);
    assert!(after.contains("string last = \"soup\""), "the press read another entry:\n{}", after);
}

#[test]
fn an_entry_of_a_list_inside_an_entry_leaves_its_own_list_only() {
    let (outcome, after, _) = press(2, Some(0), "del");
    assert!(outcome.is_ok(), "the press was refused: {:?}", outcome.err());
    assert_eq!(held(&after, "- name = \"carrot\""), 0, "the part is still there:\n{}", after);
    assert_eq!(held(&after, "- name = \"leek\""), 1, "the other part went with it:\n{}", after);
    assert_eq!(held(&after, "- food = \"soup\""), 1, "the dish went with its part:\n{}", after);
}

#[test]
fn one_undo_brings_the_entry_back() {
    let (outcome, _, undone) = press(1, None, "del");
    assert!(outcome.is_ok(), "the press was refused: {:?}", outcome.err());
    assert_eq!(undone, DOCUMENT, "the undo did not give the document back as it was");
}

#[test]
fn a_path_naming_no_entry_of_a_list_refuses_the_press() {
    let (outcome, after, _) = press(0, None, "self");
    assert!(outcome.is_err(), "a button took itself away:\n{}", after);
    assert_eq!(after, DOCUMENT, "a refused press wrote something");
}

#[test]
fn a_path_with_a_key_beside_it_refuses_the_press() {
    let (outcome, after, _) = press(0, None, "both");
    assert!(outcome.is_err(), "a remove with a path and a key was taken:\n{}", after);
    assert_eq!(after, DOCUMENT, "a refused press wrote something");
}
