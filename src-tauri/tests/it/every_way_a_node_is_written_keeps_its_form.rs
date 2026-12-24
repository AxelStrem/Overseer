//! A node whose text cannot be patched is made afresh, in the form it was written in: with a
//! dash for its type, a `+`, a template that is not to be found, or at another depth.

use crate::common::serial;
use overseer::server::DocumentRoot;

const HEAD: &str = r#"div (hidden=true) {
    div Item {
        string k = ""
        string n = ""
    }
}

"#;

const EMPTY: &str = r#"list L (entry=<Item>, key="k") { }"#;

/// The list with its first entry, where the list stands `indent` in.
fn with_an_entry(indent: &str) -> String {
    format!("list L (entry=<Item>, key=\"k\") {{\n{indent}    - {{\n{indent}        - k = \"new\"\n{indent}    }}\n{indent}}}")
}

/// Press a button that runs `action` beside `body`, and compare the whole text, with both line
/// ends.
#[track_caller]
fn a_press_leaves(action: &str, body: &str, expected: &str) {
    let _serial = serial();
    let text = |body: &str| {
        format!("{HEAD}{body}\ntab other (mutable=true) {{\n    button go {{\n        on click {{\n            {action}\n        }}\n    }}\n}}\n")
    };
    let root = std::env::temp_dir().join(format!("overseer_forms_{}", std::process::id()));
    for eol in ["\n", "\r\n"] {
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("make the root");
        let file = root.join("d.os");
        std::fs::write(&file, text(body).replace('\n', eol)).expect("write");
        overseer::app_api::forget_baseline();
        overseer::viewstate::forget_all();
        let documents = DocumentRoot::new(&root).expect("open the root");
        documents.run_event("d.os", "other/go", "click").map(|_| ()).expect("the press");
        let after = std::fs::read_to_string(&file).expect("read");
        assert_eq!(after, text(expected).replace('\n', eol));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Append to the list at `address` in `body`, where `LIST` stands for it, `indent` in.
#[track_caller]
fn an_append_leaves_the_rest(address: &str, body: &str, indent: &str) {
    a_press_leaves(
        &format!("append (list=\"{address}\") {{ - k = \"new\" }}"),
        &body.replace("LIST", EMPTY),
        &body.replace("LIST", &with_an_entry(indent)),
    );
}

#[test]
fn a_block_named_with_a_dash_keeps_the_dash() {
    an_append_leaves_the_rest(
        "/t/d/q/L",
        "tab t {\n    div d {\n        - q {\n            string a = \"1\"\n            LIST\n        }\n    }\n}\n",
        "            ",
    );
}

#[test]
fn a_block_at_the_top_named_with_a_dash_keeps_the_dash() {
    an_append_leaves_the_rest("/q/L", "- q {\n    LIST\n}\n", "    ");
}

#[test]
fn a_value_named_with_a_dash_keeps_the_dash() {
    a_press_leaves("set (path=\"/q\") = 7", "- q = 5\n", "- q = 7\n");
    a_press_leaves(
        "set (path=\"/t/q\") = 7 append (list=\"/t/L\") { - k = \"new\" }",
        &format!("tab t {{\n    - q = 5\n    {EMPTY}\n}}\n"),
        &format!("tab t {{\n    - q = 7\n    {}\n}}\n", with_an_entry("    ")),
    );
}

#[test]
fn an_instance_of_a_template_not_found_keeps_its_name() {
    an_append_leaves_the_rest(
        "/t/c/L",
        "tab t {\n    <Missing> c (label=\"x\") {\n        string a = \"1\"\n        LIST\n    }\n}\n",
        "        ",
    );
}

#[test]
fn what_an_instance_adds_keeps_its_plus() {
    for plus in ["+ more", "+ div more (label=\"x\")"] {
        an_append_leaves_the_rest(
            "/t/c/more/L",
            &format!("tab t {{\n    <Item> c {{\n        - k = \"a\"\n        // about more\n        {plus} {{\n            LIST\n        }} // after\n        + string z = \"1\"\n    }}\n}}\n"),
            "            ",
        );
    }
}

#[test]
fn an_entry_of_no_template_moved_deeper_stands_at_its_new_depth() {
    let entry = |indent: &str, k: &str| {
        format!("{indent}- {{\n{indent}    string k = \"{k}\"\n{indent}    string n = \"x\"\n{indent}}}\n")
    };
    let body = |a: &str, b: &str| {
        format!("tab t {{\n    list A (key=\"k\") {{\n{a}    }}\n    div d {{\n        div e {{\n            list B (key=\"k\") {{\n{b}            }}\n        }}\n    }}\n}}\n")
    };
    let (near, far) = (" ".repeat(8), " ".repeat(16));
    a_press_leaves(
        "move (from=\"/t/A\", to=\"/t/d/e/B\", key-field=\"k\", key-value=\"a\")",
        &body(&format!("{near}// about a\n{}{}", entry(&near, "a"), entry(&near, "b")), &entry(&far, "c")),
        &body(&entry(&near, "b"), &format!("{}{far}// about a\n{}", entry(&far, "c"), entry(&far, "a"))),
    );
}
