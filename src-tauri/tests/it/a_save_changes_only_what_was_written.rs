//! A save writes what was changed and gives the rest back, whatever stands around it: lines that
//! cannot be read, comments that look like others, entries and cells a template gives.

use crate::common::{serial, shared};
use crate::a_press_leaves_what_a_fresh_open_would_show::{try_out, Dice, Tried};
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::parser::parse_document;
use overseer::types::*;

fn saved(text: &str) -> String {
    app_api::save_document_from_text(text.to_string(), Vec::new()).unwrap()
}

fn pressed(text: &str, button: &str) -> Result<String> {
    let path = button.split('/').map(str::to_string).collect();
    app_api::execute_event_on_text(text.to_string(), path, "click".to_string()).map(|done| done.text)
}

#[test]
fn comments_and_broken_lines_come_back_as_they_were() {
    let _shared = shared();
    for text in [
        "int a = 1 // see /* below\nint b = 2\n",
        "int a = 1 // beside\n?? a stray line\n",
        "int a = 1 /* over\ntwo lines */ }\n",
        "\n// after an empty line\nint a = 1\n",
        "int a = 1 int b = 2\n",
        "tab a (label=\"A\") {\n    int b = 1\n",
        "tab films (label=\n",
        "// only a comment\n",
        "}\n",
    ] {
        assert_eq!(saved(text), text);
        let crlf = text.replace('\n', "\r\n");
        assert_eq!(saved(&crlf), crlf);
    }
}

#[test]
fn a_broken_line_below_a_comment_does_not_make_nodes_of_its_words() {
    let _shared = shared();
    let nodes = parse_document("int a = 1\n/* once\nint old = 2\n*/ }\nint b = 3\n").unwrap().1;
    assert_eq!(nodes.iter().map(|node| node.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
}

#[test]
fn a_grid_written_without_a_block_leaves_the_block_around_it_alone() {
    let _shared = shared();
    for made in ["grid G (entry=int, columns=2, rows=1)", "array A (entry=int, length=3)", "calendar C (entry=int, at=\"2026-12-01\", period=\"day\")"] {
        for text in [format!("div k {{ {made} }}\n"), format!("div k {{\n  int a = 1\n    {made}   \n\n    int b = 2\n}}\n")] {
            assert_eq!(saved(&text), text);
        }
    }
}

#[test]
fn a_document_keeps_its_line_ends_whatever_its_base_has() {
    let _serial = serial();
    let folder = std::env::temp_dir().join(format!("overseer_line_ends_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let base = "div (hidden=true) {\n    div Sub {\n        int m = 1\n    }\n}\ndiv Card {\n    list L (entry=<Sub>) {\n        - {\n            - m = 3\n        }\n    }\n}\n";
    std::fs::write(folder.join("base.os"), base.replace('\n', "\r\n")).unwrap();
    // `c` is never closed, and what it holds from the base came first.
    let text = "<base.os/Card> c {\n    - L {\n        - {\n    }\n}\ntab t { <base.os/Card> k }\n";
    DocumentManager::with_document(Some(folder.clone()), || assert_eq!(saved(text), text));
    let _ = std::fs::remove_dir_all(&folder);
}

const GIVEN: &str = "div (hidden=true) {
    div E {
        int v = 1
    }
    div Card {
        list L (entry=<E>) {
            - { }
        }
        button add {
            on click {
                append (list=\"../L\") { - v = 9 }
            }
        }
        button drop {
            on click {
                remove (path=\"../L/E__1\")
            }
        }
    }
}
<Card> c
";

#[test]
fn an_empty_entry_the_template_gives_stays_the_templates() {
    let _shared = shared();
    let added = GIVEN.to_string().replace(
        "<Card> c\n",
        "<Card> c {\n    - L {\n        - {\n            - v = 9\n        }\n    }\n}\n",
    );
    assert_eq!(pressed(GIVEN, "c/add").unwrap().trim_end(), added.trim_end());
    let refused = pressed(GIVEN, "c/drop").unwrap_err().to_string();
    assert!(refused.contains("is an entry the template gives"), "{refused}");
}

#[test]
fn what_follows_a_broken_line_keeps_its_name_and_takes_a_value() {
    let _shared = shared();
    // The broken line takes the word after it for a name, so `Other` stands in the middle of a line,
    // and `q` is a field of no type.
    let text = "tab main (mutable=true) {
    list Rows (entry=int) {
    }
    button add {
        on click {
            append (list=\"../Rows\", value=1)
            set (path=\"../q\") = 5
        }
    }
    ?? one.
    list Other (entry=int) {
    }
    ?? two.
    int q = 1
}
";
    let now = pressed(text, "main/add").unwrap();
    assert!(now.contains("    ?? one.\n    list Other (entry=int) {\n"), "{now}");
    assert!(now.contains("    ?? two.\n") && now.contains(" q = 5\n"), "{now}");
}

#[test]
fn a_press_reaches_a_node_inside_one_of_the_same_name() {
    let _shared = shared();
    let text = "div a (mutable=true) {
    int n = 1
    div a {
        int n = 1
    }
    button both {
        on click {
            set (path=\"/a/n\") = 2
            set (path=\"/a/a/n\") = 3
        }
    }
}
";
    let now = pressed(text, "a/both").unwrap();
    assert_eq!(now, text.replacen("int n = 1", "int n = 2", 1).replacen("int n = 1", "int n = 3", 1));
}

#[test]
fn entries_of_stacked_templates_are_named_by_their_place_after_a_press() {
    let _serial = serial();
    let text = "div (hidden=true) {
    div Card {
        int n = 0
    }
    div Fancy {
        - n = 7
    }
}
tab main (mutable=true) {
    list L (entry=<Card, Fancy>) {
        - {
            - n = 1
        }
    }
    button first {
        on click {
            prepend (list=\"../L\") { - n = 2 }
        }
    }
}
";
    let folder = std::env::temp_dir().join(format!("overseer_stacked_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("stacked.os");
    std::fs::write(&file, text).unwrap();
    let (mut dice, mut tried) = (Dice(7), Tried::default());
    DocumentManager::with_document_file(Some(file.clone()), || {
        for _ in 0..5 {
            try_out(&file, &folder, "stacked", &mut dice, &mut tried);
        }
    });
    let _ = std::fs::remove_dir_all(&folder);
    assert!(tried.wrong.is_empty() && tried.done > 10, "{} done: {}", tried.done, tried.wrong.join("\n"));
}
