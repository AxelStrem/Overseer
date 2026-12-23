//! A press answers with what it was made on, wherever the press left it.
//!
//! The answer used to be looked up at the address the press was asked for. An entry given another
//! key was reported as gone, and one that removed or moved itself was answered with whichever
//! entry had come to stand at its old address.

use crate::common::shared;
use overseer::server::{DocumentRoot, EventOutcome};
use overseer::types::*;

const DOC: &str = r#"div (hidden=true) {
    div It {
        string k = ""
        string t = ""
        string c = "plain"
        string made (mutable=false) = $("x-" + t)
        button ren { on click { set (path="../k", value="pressed") } }
        button swap { on click {
            set (path="../k", value="pressed")
            append (list="/t/Items") { - k = "a" }
        } }
        button rem { on click { remove (path="..") } }
        button remadd { on click {
            remove (path="..")
            append (list="/t/Items") { - k = "a" }
        } }
        button order { on click { sort (list="/t/Plain", by=$(|x| x/t), order="desc") } }
        button last { on click { move (from="/t/Items", to="/t/Items", key-value=$(../k), index=9) } }
        button go { on click { move (from="/t/Items", to="/t/Other", key-value=$(../k)) } }
        button late { on click { set (path="../t", value="z") } }
        button restyle { on click {
            set (path="../k", value="pressed")
            set (path="/It/c", value="changed")
        } }
        button from_old { on click { set (path="../k") = $(../../../Old/It__1/made + ../../../Old/It__2/made) } }
        button no { on click { refuse = "not now" } }
        button renno { on click {
            set (path="../k", value="pressed")
            refuse = "not now"
        } }
        button again { on click {
            append (list="/t/Items", with=$("Items/[" + ../k + "]")) { - k = "copy" }
            set (path="../k", value="pressed")
        } }
    }
    div Day {
        int n = 0
        button more { on click { inc (path="../n") } }
    }
    div Self {
        string k = ""
        on click { set (path="k", value="pressed") }
    }
    div Bye {
        string k = ""
        on click { remove (path="../[a]") }
    }
    div Out {
        string k = ""
        list Subs (entry=<Sub>, key="k") { }
    }
    div Sub {
        string k = ""
        button up { on click { set (path="../../../k", value="pressed") } }
        button both { on click {
            set (path="../../../k", value="pressed")
            remove (path="..")
        } }
    }
}

tab t (mutable=true) {
    int hits = 0
    button hit { on click { inc (path="../hits") } }
    list Items (entry=<It>, key="k") {
        - {
            - k = "a"
            - t = "1"
        }
        - {
            - k = "b"
            - t = "2"
        }
    }
    list Other (entry=<It>, key="k") { }
    list Made (entry=<It>, key="made") {
        - {
            - t = "1"
        }
    }
    list Plain (entry=<It>) {
        - {
            - t = "1"
        }
        - {
            - t = "2"
        }
        - {
            - t = "3"
        }
    }
    list Old (entry=<It>, key="k", window=1) {
        - {
            - k = "o1"
            - t = "p"
        }
        - {
            - k = "o2"
            - t = "q"
        }
    }
    calendar Days (entry=<Day>, from="2026-11-02", to="2026-11-08") { }
    list Selves (entry=<Self>, key="k") {
        - {
            - k = "a"
        }
    }
    list Byes (entry=<Bye>, key="k") {
        - {
            - k = "a"
        }
        - {
            - k = "b"
        }
    }
    list Outs (entry=<Out>, key="k") {
        - {
            - k = "a"
            list Subs {
                - {
                    - k = "x"
                }
                - {
                    - k = "y"
                }
            }
        }
    }
}
"#;

struct Sandbox(std::path::PathBuf, DocumentRoot);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> Sandbox {
    let root = std::env::temp_dir().join(format!("overseer_pressed_now_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), DOC).unwrap();
    let documents = DocumentRoot::new(&root).unwrap();
    Sandbox(root, documents)
}

fn said(node: &OverseerNode, name: &str) -> String {
    let child = node.children.iter().find(|c| c.name == name).expect("the field");
    match child.parameters.get("_computed_value").or_else(|| child.parameters.get("value")) {
        Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("{name} holds {other:?}"),
    }
}

/// Presses on a document nothing has read yet and on one held worked out, and checks each answer.
fn pressing(tag: &str, address: &str, check: impl Fn(&EventOutcome, &DocumentRoot)) {
    let _shared = shared();
    for held in [false, true] {
        let Sandbox(_, documents) = &sandbox(&format!("{tag}_{held}"));
        if held {
            documents.open("d.os").expect("open");
        }
        let outcome = documents.run_event("d.os", address, "click").expect("the press");
        check(&outcome, documents);
        // What is said to be there is there, under the addresses it is said to have.
        if let Some(node) = &outcome.node {
            let read = documents.read_at("d.os", &outcome.address).expect("the address answered with");
            assert_eq!(read.node.name, node.name, "held: {held}");
            assert_eq!(read.child_addresses, outcome.child_addresses, "held: {held}");
        }
        let text = serde_json::to_string(&documents.open("d.os").expect("open")).unwrap();
        assert!(!text.contains("_pressed"), "the press left its mark behind");
    }
}

fn stands_at(outcome: &EventOutcome, address: &str, t: &str) {
    assert!(!outcome.gone);
    assert_eq!(outcome.address, address);
    assert_eq!(said(outcome.node.as_ref().expect("the entry"), "t"), t);
}

fn is_gone(outcome: &EventOutcome, address: &str) {
    assert!(outcome.gone);
    assert!(outcome.node.is_none(), "answered with {:?}", outcome.node.as_ref().map(|n| n.name.to_string()));
    assert_eq!(outcome.address, address);
}

#[test]
fn an_entry_given_another_key_is_answered_at_it() {
    pressing("ren", "t/Items/[a]/ren", |o, _| stands_at(o, "t/Items/[pressed]", "1"));
}

#[test]
fn an_entry_whose_key_is_worked_out_from_the_field_set_is_answered_at_the_new_one() {
    pressing("late", "t/Made/[x-1]/late", |o, _| stands_at(o, "t/Made/[x-z]", "z"));
}

#[test]
fn an_entry_made_with_the_old_key_is_not_taken_for_the_pressed_one() {
    pressing("swap", "t/Items/[a]/swap", |o, _| stands_at(o, "t/Items/[pressed]", "1"));
}

#[test]
fn an_entry_removed_is_gone_though_another_takes_its_key() {
    pressing("remadd", "t/Items/[a]/remadd", |o, _| is_gone(o, "t/Items/[a]"));
}

#[test]
fn an_entry_removed_is_gone_though_the_next_takes_its_place() {
    pressing("rem", "t/Plain/It__1/rem", |o, _| is_gone(o, "t/Plain/It__1"));
}

#[test]
fn an_entry_sorted_elsewhere_is_answered_where_it_went() {
    pressing("order", "t/Plain/It__1/order", |o, _| stands_at(o, "t/Plain/It__3", "1"));
}

#[test]
fn an_entry_moved_within_its_list_is_still_there() {
    pressing("last", "t/Items/[a]/last", |o, documents| {
        stands_at(o, "t/Items/[a]", "1");
        let list = documents.read_at("d.os", "t/Items").unwrap();
        assert_eq!(list.child_addresses, ["t/Items/[b]", "t/Items/[a]"]);
    });
}

#[test]
fn an_entry_moved_to_another_list_is_gone_from_its_own() {
    pressing("go", "t/Items/[a]/go", |o, documents| {
        is_gone(o, "t/Items/[a]");
        documents.read_at("d.os", "t/Other/[a]").expect("it is in the other list");
    });
}

#[test]
fn an_entry_pressed_itself_is_answered_with_its_list() {
    pressing("self", "t/Selves/[a]", |o, _| {
        assert!(!o.gone);
        assert_eq!(o.address, "t/Selves");
        assert_eq!(o.child_addresses, ["t/Selves/[pressed]"]);
    });
}

#[test]
fn an_entry_that_removes_itself_is_gone_from_the_list_answered() {
    pressing("bye", "t/Byes/[a]", |o, _| {
        assert!(o.gone);
        assert_eq!(o.address, "t/Byes");
        assert_eq!(o.child_addresses, ["t/Byes/[b]"]);
    });
}

#[test]
fn an_entry_of_a_list_in_an_entry_given_another_key_is_answered_through_it() {
    pressing("up", "t/Outs/[a]/Subs/[y]/up", |o, _| {
        assert!(!o.gone);
        assert_eq!(o.address, "t/Outs/[pressed]/Subs/[y]");
        assert_eq!(said(o.node.as_ref().unwrap(), "k"), "y");
    });
    pressing("both", "t/Outs/[a]/Subs/[x]/both", |o, _| is_gone(o, "t/Outs/[a]/Subs/[x]"));
}

#[test]
fn an_entry_is_found_in_a_document_read_again_for_its_template() {
    pressing("restyle", "t/Items/[a]/restyle", |o, _| {
        stands_at(o, "t/Items/[pressed]", "1");
        assert_eq!(said(o.node.as_ref().unwrap(), "c"), "changed");
    });
}

#[test]
fn an_entry_is_found_after_a_press_that_reached_out_of_view() {
    pressing("from_old", "t/Items/[a]/from_old", |o, _| stands_at(o, "t/Items/[x-px-q]", "1"));
}

#[test]
fn a_copy_made_of_the_pressed_entry_is_not_taken_for_it() {
    pressing("again", "t/Items/[a]/again", |o, documents| {
        stands_at(o, "t/Items/[pressed]", "1");
        documents.read_at("d.os", "t/Items/[copy]").expect("the copy");
    });
}

#[test]
fn a_day_a_press_is_the_first_to_write_is_still_there() {
    pressing("day", "t/Days/2026-11-04/more", |o, _| {
        assert!(!o.gone);
        assert_eq!(o.address, "t/Days/2026-11-04");
        assert!(o.node.is_some());
    });
}

#[test]
fn a_button_beside_what_it_changes_is_answered_as_before() {
    pressing("hit", "t/hit", |o, _| {
        assert!(!o.gone);
        assert_eq!(o.address, "t");
    });
}

#[test]
fn a_refused_press_leaves_nothing_of_itself_behind() {
    let _shared = shared();
    for button in ["no", "renno"] {
        let Sandbox(root, documents) = &sandbox(&format!("refused_{button}"));
        documents.open("d.os").expect("open");
        assert!(documents.run_event("d.os", &format!("t/Items/[a]/{button}"), "click").is_err());
        assert_eq!(std::fs::read_to_string(root.join("d.os")).unwrap(), DOC);
        let text = serde_json::to_string(&documents.open("d.os").expect("open")).unwrap();
        assert!(!text.contains("_pressed"), "the press left its mark behind");
        let outcome = documents.run_event("d.os", "t/Items/[a]/ren", "click").expect("the press after it");
        stands_at(&outcome, "t/Items/[pressed]", "1");
    }
}
