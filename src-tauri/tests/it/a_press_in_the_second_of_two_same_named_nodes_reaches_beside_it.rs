//! Two nodes of one name, each in a layout row of its own, and a press in the second.
//!
//! A repeated name is numbered among everything its level holds, with the unnamed wrappers looked
//! through - the second card is `t/card#1`, though each card is the only one in its row. The
//! press's own path was numbered that way, but a numbered step was read back among direct children
//! only, and the server's address was turned into a path that wrote the rows as steps. So the
//! second card's button was found, if at all, as the first card's, and every path its actions
//! named relative to it reached nothing.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::server::DocumentRoot;
use std::path::PathBuf;

const CARDS: &str = r##"tab t (mutable=true) {
    div (hidden=true) {
        div Item { string name = "" }
    }
    div (layout="horizontal") {
        div card {
            int n = 0
            list Items (entry=<Item>, key="name") {
                - {
                    - name = "a"
                }
            }
            button b { on click { set (path="../n") = 1 } }
            button add { on click { append (list="../Items") { - name = "new" } } }
            button drop { on click { remove (list="../Items", key-value="a") } }
        }
    }
    div (layout="horizontal") {
        div card {
            int n = 0
            list Items (entry=<Item>, key="name") {
                - {
                    - name = "a"
                }
            }
            button b { on click { set (path="../n") = 2 } }
            button add { on click { append (list="../Items") { - name = "new" } } }
            button drop { on click { remove (list="../Items", key-value="a") } }
        }
    }
}
"##;

const BOARD: &str = r##"tab t (mutable=true) {
    div (hidden=true) {
        div Task {
            string name = ""
            int n = 0
            button b { on click { set (path="../n") = 1 } }
        }
    }
    div (layout="horizontal") {
        list Tasks (entry=<Task>, key="name") {
            - {
                - name = "x"
            }
            - {
                - name = "y"
            }
        }
    }
}
"##;

fn folder(test: &str, text: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_same_named_rows_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), text).unwrap();
    root
}

fn press(test: &str, text: &str, address: &str) -> String {
    let root = folder(test, text);
    DocumentRoot::new(&root).unwrap().run_event("d.os", address, "click").expect("the press");
    std::fs::read_to_string(root.join("d.os")).unwrap()
}

/// The text of the second card, from its row on.
fn second_card(text: &str) -> &str {
    let at = text.rfind("div (layout=\"horizontal\")").expect("a second row");
    &text[at..]
}

fn first_card(text: &str) -> &str {
    &text[..text.rfind("div (layout=\"horizontal\")").expect("a second row")]
}

#[test]
fn a_set_in_the_second_card_writes_its_own_field() {
    let _guard = serial();
    let saved = press("set", CARDS, "t/card#1/b");
    assert!(second_card(&saved).contains("int n = 2"), "the second card's n is set:\n{}", saved);
    assert_eq!(first_card(&saved), first_card(CARDS), "the first card is untouched:\n{}", saved);
}

#[test]
fn a_set_in_the_first_card_still_writes_its_own_field() {
    let _guard = serial();
    let saved = press("set_first", CARDS, "t/card/b");
    assert!(first_card(&saved).contains("int n = 1"), "the first card's n is set:\n{}", saved);
    assert_eq!(second_card(&saved), second_card(CARDS), "the second card is untouched:\n{}", saved);
}

#[test]
fn an_append_in_the_second_card_writes_into_its_own_list() {
    let _guard = serial();
    let saved = press("append", CARDS, "t/card#1/add");
    assert!(second_card(&saved).contains("- name = \"new\""), "the entry is in the second card:\n{}", saved);
    assert_eq!(first_card(&saved), first_card(CARDS), "the first card is untouched:\n{}", saved);
}

#[test]
fn a_remove_in_the_second_card_takes_from_its_own_list() {
    let _guard = serial();
    let saved = press("remove", CARDS, "t/card#1/drop");
    assert!(!second_card(&saved).contains("- name = \"a\""), "the entry left the second card:\n{}", saved);
    assert_eq!(first_card(&saved), first_card(CARDS), "the first card is untouched:\n{}", saved);
}

#[test]
fn a_press_by_the_path_of_names_reaches_the_second_card() {
    let _guard = serial();
    let (_, mut nodes) = parse_document(CARDS).expect("parse");
    resolver::resolve_document(&mut nodes);
    let path: Vec<String> = ["t", "card#1", "b"].iter().map(|s| s.to_string()).collect();
    ActionExecutor::execute_event(&mut nodes, &path, "click").expect("the press");
    let value = overseer::addressing::find(&nodes, "t/card#1/n")
        .and_then(|n| n.parameters.get("value").cloned());
    assert_eq!(value, Some(overseer::types::OverseerValue::Integer(2)));
    let first = overseer::addressing::find(&nodes, "t/card/n").and_then(|n| n.parameters.get("value").cloned());
    assert_eq!(first, Some(overseer::types::OverseerValue::Integer(0)));
}

#[test]
fn a_press_on_an_entry_of_a_keyed_list_in_a_row_writes_that_entry() {
    let _guard = serial();
    let saved = press("keyed", BOARD, "t/Tasks/[y]/b");
    let y = saved.find("- name = \"y\"").expect("y");
    assert!(saved[y..].contains("- n = 1"), "y's n is set:\n{}", saved);
    let x = saved.find("- name = \"x\"").unwrap();
    assert!(!saved[x..y].contains("- n = 1"), "x is untouched:\n{}", saved);
}
