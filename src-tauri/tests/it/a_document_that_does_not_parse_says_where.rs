//! Text the parser cannot read is reported where it is, with its line.
//!
//! The parser recovers from what it cannot read - a top-level line is passed over, and inside a
//! block the rest of the line is - so that one stray line does not lose a whole document. It used to do so without a word: a document with an unterminated string and a
//! missing brace opened as a few empty fields, and nothing said why. Now each passage it passes
//! over is left in `_parse_error` on the node nearest to it - the one it follows on its line,
//! else the next one, else the block it is in - and the page draws it there.

use crate::common::shared;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::types::*;
use std::path::Path;

const PARSE_ERROR: &str = "_parse_error";

fn errors_in(nodes: &[OverseerNode], out: &mut Vec<(String, String)>) {
    for node in nodes {
        if let Some(OverseerValue::String(why)) = node.parameters.get(PARSE_ERROR) {
            out.push((node.name.to_string(), why.clone()));
        }
        errors_in(&node.children, out);
    }
}

fn errors_of(text: &str) -> Vec<(String, String)> {
    let nodes = app_api::load_document(text.to_string()).expect("a document that recovers opens");
    let mut out = Vec::new();
    errors_in(&nodes, &mut out);
    out
}

#[test]
fn an_unterminated_string_and_a_missing_brace_are_both_reported() {
    let _shared = shared();
    let errors = errors_of("div Page {\n    string name = \"A page\n    int x = \n");
    let said = |name: &str| {
        errors
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, why)| why.clone())
            .unwrap_or_else(|| panic!("nothing said on {name}: {errors:?}"))
    };
    let page = said("Page");
    assert!(page.contains("line 1") && page.contains("never closed"), "{page}");
    let name = said("name");
    assert!(name.contains("line 2") && name.contains("closing quote"), "{name}");
    let x = said("x");
    assert!(x.contains("line 3"), "{x}");
}

#[test]
fn a_line_that_cannot_be_read_inside_a_block_is_reported() {
    let _shared = shared();
    let errors = errors_of("div Page {\n    string a = \"ok\"\n    ??? junk here\n    int b = 2\n}\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (_, why) = &errors[0];
    assert!(why.contains("line 3") && why.contains("??? junk here"), "{why}");
}

#[test]
fn a_line_that_cannot_be_read_at_the_top_is_reported() {
    let _shared = shared();
    let errors = errors_of("int a = 1\n??? junk\nint b = 2\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (name, why) = &errors[0];
    assert_eq!(name, "b", "said on the line that follows it");
    assert!(why.contains("line 2") && why.contains("??? junk"), "{why}");
}

#[test]
fn what_cannot_be_read_stays_in_the_file() {
    let _shared = shared();
    let text = "div Page {\n    string a = \"ok\"\n    ??? junk here\n    int b = 2\n}\n";
    assert_eq!(app_api::canonicalize_document(text), text);
}

/// `body` with a button after it that adds one to the field at `address`, pressed and saved: all
/// that may differ is `was`, written as `now`. Saved a second time, it is what it was.
fn a_press_changes_only(body: &str, address: &str, was: &str, now: &str) {
    let text = format!(
        "{body}tab t (mutable=true) {{\n    int n = 0\n    button go {{\n        on click {{\n            \
         inc (path=\"{address}\") = 1\n        }}\n    }}\n}}\n"
    );
    assert_eq!(text.matches(was).count(), 1, "the test says which text changes: {text}");
    let mut nodes = app_api::load_document(text.clone()).expect("opens");
    app_api::execute_event(&mut nodes, &["t".to_string(), "go".to_string()], "click").expect("pressed");
    let saved = FileOperations::serialize_nodes(&nodes).expect("saved").replace("\r\n", "\n");
    assert_eq!(saved, text.replace("\r\n", "\n").replace(was, now));
    let again = app_api::load_document(saved.clone()).expect("opens again");
    assert_eq!(FileOperations::serialize_nodes(&again).expect("saved again"), saved);
}

const GRID: &str = "    grid Cells (entry=int, columns=2, rows=1) { }\n";
const BROKEN: &str = "    int broken (from=2026-12-01) = 3\n";

/// A div that is written again from its nodes, since a grid's made cells have no text.
fn beside_a_grid(lines: &str) {
    a_press_changes_only(&format!("div A {{\n{lines}}}\n"), "../n", "int n = 0", "int n = 1");
}

#[test]
fn a_line_that_cannot_be_read_is_kept_beside_a_grid() {
    let _shared = shared();
    beside_a_grid(&format!("{GRID}{BROKEN}"));
    beside_a_grid(&format!("{BROKEN}{GRID}"));
    beside_a_grid(&format!("{GRID}\n{BROKEN}\n    int b = 2\n"));
    beside_a_grid(&format!("{GRID}    calendar Cal (entry=int, from=2026-12-01, to=2026-12-05) {{ }}\n"));
    beside_a_grid(&format!("{GRID}    ??? junk here\n    int b = 2\n"));
    beside_a_grid(&format!("{GRID}\n\n    ??? junk here\n\n    int b = 2\n"));
    beside_a_grid(&format!("    ??? junk here\n{GRID}"));
    beside_a_grid(&format!("{GRID}    int b = 2 ??? !!!\n    int c = 3\n"));
    beside_a_grid(&format!("{GRID}    ??? junk here and there\n    more junk here ???\n    int c = 3\n"));
}

#[test]
fn a_line_that_cannot_be_read_is_kept_before_a_closing_brace() {
    let _shared = shared();
    beside_a_grid(&format!("{GRID}    ??? !!!\n"));
    beside_a_grid(&format!("{GRID}\n    ??? !!!\n    ??? ???\n"));
    beside_a_grid(&format!("{GRID}    int b = 2 ??? !!!\n"));
}

#[test]
fn comments_beside_text_that_cannot_be_read_are_kept_with_it() {
    let _shared = shared();
    beside_a_grid(&format!("{GRID}    ??? junk here // why\n    int b = 2\n"));
    beside_a_grid(&format!("    // above\n    ??? junk here\n    // below\n{GRID}"));
    beside_a_grid(&format!("{GRID}    ??? !!! // why\n    // last\n"));
    beside_a_grid(&format!("{GRID}    ??? junk !!! // why\n    // last\n    int b = 2\n"));
    beside_a_grid(&format!("    int b = 2 // two\n    ??? junk here\n{GRID}"));
}

#[test]
fn a_line_that_cannot_be_read_is_kept_in_a_crlf_document() {
    let _shared = shared();
    for lines in [format!("{GRID}{BROKEN}"), format!("{GRID}    ??? junk here\n    int b = 2\n    ??? !!!\n")] {
        beside_a_grid(&lines.replace('\n', "\r\n"));
    }
}

#[test]
fn lines_that_cannot_be_read_are_kept_in_and_between_a_lists_entries() {
    let _shared = shared();
    let list = "div (hidden=true) {\n    div Row {\n        int m = 0\n        int k = 0\n    }\n}\n\
                list A (entry=<Row>) {\n    - {\n        - k = 1\n        ??? junk\n        - m = 3\n    }\n    \
                ??? between\n    - {\n        - m = 5\n    }\n    ??? !!!\n}\n";
    a_press_changes_only(list, "/A/Row__1/m", "- m = 3", "- m = 4");
    a_press_changes_only(list, "/A/Row__2/m", "- m = 5", "- m = 6");
}

#[test]
fn a_moved_entry_takes_the_unread_line_above_it() {
    let _shared = shared();
    let text = "div (hidden=true) {\n    div Row {\n        string h = \"\"\n    }\n}\n\
                list A (entry=<Row>, key=\"h\") {\n    - {\n        - h = \"a\"\n    }\n    ??? !!!\n    - {\n        \
                - h = \"b\"\n    }\n}\n";
    let mut nodes = app_api::load_document(text.to_string()).expect("opens");
    let list = nodes.iter_mut().find(|n| n.name == "A").expect("the list");
    list.children.swap(0, 1);
    list.set_source_fingerprint(None);
    let saved = FileOperations::serialize_nodes(&nodes).expect("saved");
    let (head, _) = text.split_once("    - {").unwrap();
    assert_eq!(
        saved,
        format!("{head}    ??? !!!\n    - {{\n        - h = \"b\"\n    }}\n    - {{\n        - h = \"a\"\n    }}\n}}\n")
    );
}

#[test]
fn a_templates_unread_line_is_not_written_into_what_is_made_from_it() {
    let _shared = shared();
    let head = "div (hidden=true) {\n    div Row {\n        int k = 0\n        ??? !!!\n        int m = 0\n    }\n    \
                ??? !!!\n    div Other {\n        int m = 0\n    }\n}\n";
    for made in ["<Row> a", "<Other> a"] {
        a_press_changes_only(&format!("{head}{made} {{\n    - m = 7\n}}\n"), "/a/m", "- m = 7", "- m = 8");
        a_press_changes_only(&format!("{head}{made}\n"), "/a/m", &format!("{made}\n"), &format!("{made} {{\n    - m = 1\n}}\n"));
    }
}

#[test]
fn a_line_that_cannot_be_read_at_the_top_is_kept_in_one_piece() {
    let _shared = shared();
    let broken = BROKEN.trim_start();
    a_press_changes_only(&format!("int m = 0\n{broken}??? !!!\n"), "/m", "int m = 0", "int m = 1");
    a_press_changes_only(&format!("{broken}\nint m = 0\n"), "/m", "int m = 0", "int m = 1");
}

fn os_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            os_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "os") {
            out.push(path);
        }
    }
}

#[test]
fn the_example_documents_read_whole() {
    let _shared = shared();
    let mut files = Vec::new();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    os_files(&repo.join("examples"), &mut files);
    os_files(&repo.join("library"), &mut files);
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let (_, nodes) = overseer::parser::parse_document(&text).unwrap();
        let mut errors = Vec::new();
        errors_in(&nodes, &mut errors);
        assert!(errors.is_empty(), "{}: {errors:?}", file.display());
    }
}

#[test]
fn a_line_with_a_character_of_several_bytes_that_cannot_be_read_inside_a_block_is_reported() {
    let _shared = shared();
    let text = "div Page {\n    string naïve = \"x\"\n    int b = 2\n}\n";
    let errors = errors_of(text);
    assert!(
        errors.iter().any(|(_, why)| why.contains("line 2") && why.contains("naïve")),
        "{errors:?}"
    );
    assert_eq!(app_api::canonicalize_document(text), text);
}

#[test]
fn text_of_several_bytes_inside_a_block_is_read_whole() {
    let _shared = shared();
    let text = "div Page {\n    // ünïcode\n    string name = \"café ☕\"\n}\n";
    assert!(errors_of(text).is_empty());
    let nodes = app_api::load_document(text.to_string()).expect("opens");
    let name = nodes[0].children.iter().find(|c| c.name == "name").expect("name is read");
    assert_eq!(name.parameters.get("value"), Some(&OverseerValue::String("café ☕".to_string())));
    assert_eq!(app_api::canonicalize_document(text), text);
}

const FOOD: &str = "div (hidden=true) {\n    div Food {\n        string title = \"\"\n        int left = 5\n    }\n}\n";

/// `stray` above a list of one entry: the list is still one, its entry is made from its template,
/// and a press puts another in it. The text is given back as it was.
fn the_list_below_is_whole(stray: &str) {
    let text = format!(
        "{FOOD}tab main (mutable=true) {{\n    {stray}\n    list Foods (entry=<Food>) {{\n        - {{\n            \
         - title = \"Rice\"\n        }}\n    }}\n    button add {{\n        on click {{\n            \
         append (list=\"../Foods\") {{\n                - title = \"Oats\"\n            }}\n        }}\n    }}\n}}\n"
    );
    assert_eq!(app_api::canonicalize_document(&text), text);
    let mut nodes = app_api::load_document(text.clone()).expect("opens");
    let list = overseer::addressing::find(&nodes, "main/Foods").unwrap_or_else(|| panic!("no list under {stray}"));
    assert_eq!(list.node_type, "list", "{stray}");
    assert_eq!(list.children.len(), 1, "{stray}");
    assert!(list.children[0].children.iter().any(|c| c.name == "left"), "made from no template under {stray}");
    app_api::execute_event(&mut nodes, &["main".to_string(), "add".to_string()], "click")
        .unwrap_or_else(|e| panic!("{stray}: {e:?}"));
    assert_eq!(overseer::addressing::find(&nodes, "main/Foods").unwrap().children.len(), 2, "{stray}");
    let saved = FileOperations::serialize_nodes(&nodes).expect("saved");
    assert!(saved.contains(&format!("    {stray}\n    list Foods")), "{saved}");
}

#[test]
fn a_stray_line_in_a_block_leaves_the_list_below_it_whole() {
    let _shared = shared();
    for stray in [
        "?? a note typed in haste",
        "?? a note typed in some haste",
        "a note typed in haste",
        "haste",
        "- haste ?? note typed in",
        "?? a note /* with a comment */ typed in haste",
        "?? a note // typed } in haste",
        "?? a \"note } typed\" in haste",
        "?? a note { typed in } haste",
        "?? a note {\n        int a = 1\n    }",
        "?? a note\n    ?? typed in haste",
    ] {
        the_list_below_is_whole(stray);
    }
}

/// The names of the children of `Page`, once `body` stands in it, and that a save changes nothing.
fn names_in_page(body: &str) -> Vec<String> {
    let text = format!("div Page {{{body}}}\nint after = 1\n");
    assert_eq!(app_api::canonicalize_document(&text), text);
    let nodes = app_api::load_document(text.clone()).expect("opens");
    assert!(nodes.iter().any(|n| n.name == "after"), "the block closes where its brace stands: {text}");
    let page = nodes.iter().find(|n| n.name == "Page").expect("the block");
    page.children.iter().map(|c| c.name.to_string()).collect()
}

#[test]
fn the_rest_of_a_line_that_cannot_be_read_is_not_read_as_nodes() {
    let _shared = shared();
    assert_eq!(names_in_page("\n    int a = 1\n    ?? some more junk\n    int b = 2\n"), ["a", "b"]);
    assert_eq!(names_in_page("\n    int a (from=2026-12-01) = 3\n    int b = 2\n"), ["a", "b"]);
    assert_eq!(names_in_page(" int a = 1 ?? some junk "), ["a"]);
    assert_eq!(names_in_page(" ?? some junk "), Vec::<String>::new());
    assert_eq!(names_in_page("\n    ?? see /* one\n    two */ int b = 2\n"), ["b"]);
}

#[test]
fn a_block_opened_on_a_line_that_cannot_be_read_is_passed_over_with_it() {
    let _shared = shared();
    let body = "\n    int a = 1\n    ?? junk {\n        int c = 1\n        div d { int e = 2 }\n    }\n    int b = 2\n";
    assert_eq!(names_in_page(body), ["a", "b"]);
    let errors = errors_of(&format!("div Page {{{body}}}\n"));
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (name, why) = &errors[0];
    assert_eq!(name, "b");
    assert!(why.contains("line 3") && why.contains("nothing in the block it opens is read"), "{why}");
}

#[test]
fn each_line_that_cannot_be_read_is_said() {
    let _shared = shared();
    let errors = errors_of("div Page {\n    ?? one\n    ?? two\n    int b = 2\n}\n");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].1.contains("line 2") && errors[0].1.contains("line 3"), "{errors:?}");
}

#[test]
fn a_name_stands_on_the_line_of_its_type() {
    let _shared = shared();
    let text = "a note typed in haste\nint b = 2\n";
    let nodes = app_api::load_document(text.to_string()).expect("opens");
    let b = nodes.iter().find(|n| n.name == "b").expect("b is read");
    assert_eq!(b.node_type, "int");
    assert_eq!(app_api::canonicalize_document(text), text);
    assert_eq!(names_in_page("\n    haste\n    int b = 2\n"), ["haste", "b"]);
}
