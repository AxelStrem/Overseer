//! An action that cannot do what it says refuses the press, as the specification has it, rather
//! than doing nothing without a word - and the arguments every action takes as formulas are
//! worked out in `inc`, `dec` and `move` too.
//!
//! A misspelt action name, a `remove`, `set_in_list` or `move` by a key no entry holds, and a
//! `set (mode=)` that is neither `value` nor `formula` all passed silently: a button that did
//! nothing, or something else than it said. `by=` on `inc` and `dec` refused a formula, `to=` on
//! `move` was not worked out, and a negative `at=` wrapped round to the end instead of counting
//! from it as `[-1]` does.

use crate::common::serial;
use overseer::server::DocumentRoot;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string id = ""
            int qty = 0
        }
    }

    int counter = 10
    int step = 3
    string other = "Elsewhere"

    list Rows (entry=<Row>, key="id") {
        - {
            - id = "a"
        }
        - {
            - id = "b"
        }
        - {
            - id = "c"
        }
    }

    list Elsewhere (entry=<Row>, key="id") {
    }

    button misspelt (label="x") {
        on click {
            sett (path="../counter") = 1
        }
    }

    button take_nobody (label="x") {
        on click {
            remove (list="/t/Rows", key-field="id", key-value="nobody")
        }
    }

    button set_nobody (label="x") {
        on click {
            set_in_list (list="/t/Rows", key-field="id", key-value="nobody", field="qty", value=9)
        }
    }

    button move_nobody (label="x") {
        on click {
            move (from="/t/Rows", to="/t/Elsewhere", key-field="id", key-value="nobody")
        }
    }

    button reorder_nobody (label="x") {
        on click {
            move (from="/t/Rows", key-field="id", key-value="nobody", at=0)
        }
    }

    button bad_mode (label="x") {
        on click {
            set (path="../counter", mode="formla") = 1
        }
    }

    button inc_by_formula (label="x") {
        on click {
            inc (path="../counter", by=$(../step))
        }
    }

    button dec_by_formula (label="x") {
        on click {
            dec (path="../counter", by=$(../step * 2))
        }
    }

    button a_to_last (label="x") {
        on click {
            move (from="/t/Rows", key-field="id", key-value="a", at=-1)
        }
    }

    button a_to_second_last (label="x") {
        on click {
            move (from="/t/Rows", key-field="id", key-value="a", at=-2)
        }
    }

    button c_to_first (label="x") {
        on click {
            move (from="/t/Rows", key-field="id", key-value="c", at=$(../step - 3))
        }
    }

    button b_to_named_list (label="x") {
        on click {
            move (from="/t/Rows", to=$("/t/" + ../other), key-field="id", key-value="b")
        }
    }

    button ensure_without_template (label="x") {
        on click {
            ensure_in_list (list="/t/Elsewhere", key-field="id", key-value="new")
        }
    }
}
"#;

fn a_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_cannot_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOCUMENT).unwrap();
    root
}

fn press(button: &str) -> (Result<(), String>, String) {
    let _guard = serial();
    let root = a_root(button);
    overseer::app_api::forget_baseline();
    let service = DocumentRoot::new(&root).unwrap();
    let outcome = service
        .run_event("d.os", &format!("t/{}", button), "click")
        .map(|_| ())
        .map_err(|e| format!("{:?}", e));
    (outcome, std::fs::read_to_string(root.join("d.os")).unwrap().replace("\r\n", "\n"))
}

fn refused(button: &str, because: &str) {
    let (outcome, after) = press(button);
    let why = outcome.expect_err("the press went through");
    assert!(why.contains(because), "refused for another reason: {}", why);
    assert_eq!(after, DOCUMENT, "the refused press wrote something");
}

/// The ids of a list's entries, in the order the file has them.
fn ids_of(text: &str, list: &str) -> Vec<String> {
    let start = text.find(&format!("list {} ", list)).expect("no such list");
    let body = &text[start..];
    let end = body.find("\n    }\n").unwrap_or(body.len());
    body[..end]
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- id = \""))
        .map(|rest| rest.trim_end_matches('"').to_string())
        .collect()
}

#[test]
fn an_action_of_no_known_name_is_refused() {
    refused("misspelt", "no action called sett");
}

#[test]
fn removing_by_a_key_no_entry_holds_is_refused() {
    refused("take_nobody", "no entry of /t/Rows holds id = nobody");
}

#[test]
fn changing_by_a_key_no_entry_holds_is_refused() {
    refused("set_nobody", "no entry of /t/Rows holds id = nobody");
}

#[test]
fn moving_by_a_key_no_entry_holds_is_refused() {
    refused("move_nobody", "no entry of /t/Rows holds id = nobody");
    refused("reorder_nobody", "no entry of /t/Rows holds id = nobody");
}

#[test]
fn a_set_mode_other_than_value_or_formula_is_refused() {
    refused("bad_mode", "set.mode must be value or formula");
}

#[test]
fn inc_and_dec_work_out_a_formula_in_by() {
    let (outcome, after) = press("inc_by_formula");
    outcome.unwrap();
    assert!(after.contains("int counter = 13"), "inc by $(../step) gave:\n{}", after);
    let (outcome, after) = press("dec_by_formula");
    outcome.unwrap();
    assert!(after.contains("int counter = 4"), "dec by $(../step * 2) gave:\n{}", after);
}

#[test]
fn a_negative_at_counts_from_the_end() {
    let (outcome, after) = press("a_to_last");
    outcome.unwrap();
    assert_eq!(ids_of(&after, "Rows"), ["b", "c", "a"]);
    let (outcome, after) = press("a_to_second_last");
    outcome.unwrap();
    assert_eq!(ids_of(&after, "Rows"), ["b", "a", "c"]);
}

#[test]
fn a_formula_in_at_is_worked_out() {
    let (outcome, after) = press("c_to_first");
    outcome.unwrap();
    assert_eq!(ids_of(&after, "Rows"), ["c", "a", "b"]);
}

#[test]
fn a_formula_in_to_is_worked_out() {
    let (outcome, after) = press("b_to_named_list");
    outcome.unwrap();
    assert_eq!(ids_of(&after, "Rows"), ["a", "c"]);
    assert_eq!(ids_of(&after, "Elsewhere"), ["b"]);
}

#[test]
fn ensure_in_list_without_a_template_takes_the_lists_own() {
    let (outcome, after) = press("ensure_without_template");
    outcome.unwrap();
    assert_eq!(ids_of(&after, "Elsewhere"), ["new"]);
}
