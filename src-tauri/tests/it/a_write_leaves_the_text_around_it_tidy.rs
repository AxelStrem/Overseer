//! What a write makes or takes away leaves the text beside it where it was: comments stay on the
//! line and in the block they were written in, and what is new stands at the depth it is at.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::OverseerValue;

const HEAD: &str = r#"div (hidden=true) {
    div Item {
        string k = ""
        string n = ""
        list Subs (entry=<Item>, key="k") { }
    }
    string Word (color="red") = ""
}

tab t (mutable=true) {
"#;

/// A document whose tab holds `body`, and beside it a field to write to afterwards.
fn document(body: &str) -> String {
    format!("tab other (mutable=true) {{\n    int z = 1\n}}\n\n{HEAD}{body}}}\n")
}

enum Do<'a> {
    Set(&'a str, &'a str),
    /// Press a button that runs these actions.
    Press(&'a str),
}
use Do::*;

fn after(text: &str, what: &Do) -> String {
    let root = std::env::temp_dir().join(format!("overseer_tidy_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    let file = root.join("d.os");
    std::fs::write(&file, text).expect("write");
    let open = || {
        overseer::app_api::forget_baseline();
        overseer::viewstate::forget_all();
        DocumentRoot::new(&root).expect("open the root")
    };
    match what {
        Set(address, value) => {
            open().set_at("d.os", address, OverseerValue::String(value.to_string())).map(|_| ()).expect("the write");
        }
        Press(_) => {
            open().run_event("d.os", "t/go", "click").map(|_| ()).expect("the press");
        }
    }
    let once = std::fs::read_to_string(&file).expect("read");
    // Read afresh and written again, it changes in nothing but what is written: by a patch of the
    // field, and by one more write that gives the block back from what was read.
    open().set_at("d.os", "other/z", OverseerValue::Integer(2)).map(|_| ()).expect("the second write");
    let twice = std::fs::read_to_string(&file).expect("read");
    assert_eq!(twice, once.replace("int z = 1", "int z = 2"));
    let _ = std::fs::remove_dir_all(&root);
    once
}

#[track_caller]
fn becomes(before: &str, what: Do, expected: &str) {
    let _serial = serial();
    let button = match what {
        Press(actions) => format!("    button go {{\n        on click {{\n            {actions}\n        }}\n    }}\n"),
        Set(..) => String::new(),
    };
    // The button first, so that `before` is what ends the tab.
    let text = |body: &str| document(&format!("{button}{body}"));
    assert_eq!(after(&text(before), &what), text(expected));
    let crlf = |body: &str| text(body).replace('\n', "\r\n");
    assert_eq!(after(&crlf(before), &what), crlf(expected), "with CRLF");
}

const SET_K: Do = Set("t/c/k", "a");

#[test]
fn a_comment_beside_an_instance_stays_beside_its_new_block() {
    stays_beside_the_new_block(&[
        ("    <Item> c { }  // kept\n", "  // kept"),
        ("    <Item> c  // kept\n", "  // kept"),
        ("    <Item> c // kept\n", " // kept"),
    ]);
}

#[test]
fn a_block_comment_beside_an_instance_stays_beside_its_new_block() {
    stays_beside_the_new_block(&[
        ("    <Item> c /* kept */\n", " /* kept */"),
        ("    <Item> c { } /* one */ // two\n", " /* one */ // two"),
        ("    <Item> c { } /* over\n       two lines */\n", " /* over\n       two lines */"),
    ]);
}

/// Each instance, before a write gives it a block, and the comment beside it.
fn stays_beside_the_new_block(instances: &[(&str, &str)]) {
    for (before, comment) in instances {
        for next in ["", "    int y = 1\n", "\n    int y = 1\n", "    // about y\n    int y = 1\n", "\n    // about y\n\n    int y = 1\n"] {
            becomes(
                &format!("{before}{next}"),
                SET_K,
                &format!("    <Item> c {{\n        - k = \"a\"\n    }}{comment}\n{next}"),
            );
        }
    }
}

#[test]
fn a_comment_beside_a_block_that_grows_stays_beside_it() {
    for next in ["", "    int y = 1\n"] {
        becomes(
            &format!("    <Item> c {{  // open\n        - n = \"x\"  // why\n    }}  // kept\n{next}"),
            SET_K,
            &format!("    <Item> c {{  // open\n        - k = \"a\"\n        - n = \"x\"  // why\n    }}  // kept\n{next}"),
        );
    }
}

#[test]
fn comments_before_a_closing_brace_stay_there() {
    for end in ["    // own line\n", "\n    // one\n\n    // two\n", "    /* over\n       two */\n"] {
        for before in ["    <Item> c\n", "    <Item> c { }\n"] {
            becomes(
                &format!("{before}{end}"),
                SET_K,
                &format!("    <Item> c {{\n        - k = \"a\"\n    }}\n{end}"),
            );
        }
        let within = end.replace("    ", "        ");
        becomes(
            &format!("    div d {{  // open\n        <Item> c // kept\n{within}    }}\n    int y = 1\n"),
            Set("t/d/c/k", "a"),
            &format!("    div d {{  // open\n        <Item> c {{\n            - k = \"a\"\n        }} // kept\n{within}    }}\n    int y = 1\n"),
        );
        becomes(
            &format!("    list L (entry=<Item>) {{  // open\n        - {{ }}  // kept\n{within}    }}\n"),
            Set("t/L/Item__1/k", "a"),
            &format!("    list L (entry=<Item>) {{  // open\n        - {{\n            - k = \"a\"\n        }}  // kept\n{within}    }}\n"),
        );
    }
}

/// `L` with these entries, `a` first.
fn list(entries: &str) -> String {
    format!("    list L (entry=<Item>, key=\"k\") {{\n{entries}    }}\n")
}

/// The same list without a key, whose entries may be left without a `k`.
fn keyless(entries: &str) -> String {
    format!("    list L (entry=<Item>) {{\n{entries}    }}\n")
}

#[test]
fn an_entry_taken_out_takes_its_own_comments_and_no_others() {
    let a = "        // above a\n        - { - k = \"a\" }  // beside a\n";
    let b = "        // above b\n        - { - k = \"b\" }  // beside b\n";
    let c = "        // above c\n        - { - k = \"c\" }  // beside c\n";
    let end = "        // the end\n";
    for (key, left) in [("a", [b, c]), ("b", [a, c]), ("c", [a, b])] {
        becomes(
            &list(&[a, b, c, end].concat()),
            Press(&format!("remove (list=\"/t/L\", key-field=\"k\", key-value=\"{key}\")")),
            &list(&[left[0], left[1], end].concat()),
        );
    }
    becomes(&list(&[a, end].concat()), Press("remove (list=\"/t/L\", key-field=\"k\", key-value=\"a\")"), &list(end));
    becomes(
        &list(&[a, b, c, end].concat()),
        Press("move (from=\"/t/L\", to=\"/t/L\", at=-1, key-field=\"k\", key-value=\"a\")"),
        &list(&[b, c, a, end].concat()),
    );
}

#[test]
fn the_same_holds_for_a_list_an_entry_holds() {
    let deep = |entries: &str| {
        let entries: String = entries.lines().map(|line| format!("        {line}\n")).collect();
        list(&format!("        - {{\n            - k = \"o\"\n            list Subs {{\n{entries}            }}\n        }}\n"))
    };
    let a = "        // above a\n        - { - k = \"a\" }  // beside a\n";
    let b = "        // above b\n        - { - k = \"b\" }  // beside b\n";
    let c = "        // above c\n        - { - k = \"c\" }  // beside c\n";
    let end = "        // the end\n";
    for (key, left) in [("a", [b, c]), ("b", [a, c]), ("c", [a, b])] {
        becomes(
            &deep(&[a, b, c, end].concat()),
            Press(&format!("remove (list=\"/t/L/[o]/Subs\", key-field=\"k\", key-value=\"{key}\")")),
            &deep(&[left[0], left[1], end].concat()),
        );
    }
    becomes(
        &deep(&[a, b, c, end].concat()),
        Press("move (from=\"/t/L/[o]/Subs\", to=\"/t/L/[o]/Subs\", at=-1, key-field=\"k\", key-value=\"a\")"),
        &deep(&[b, c, a, end].concat()),
    );
    becomes(
        &deep(&[a, b, end].concat()),
        Press("append (list=\"/t/L/[o]/Subs\") { - k = \"z\" }"),
        &deep(&[a, b, "        - {\n            - k = \"z\"\n        }\n", end].concat()),
    );
}

const INTO_B: Do = Press("move (from=\"/t/L\", to=\"/t/L/[b]/Subs\", key-field=\"k\", key-value=\"a\")");

#[test]
fn an_entry_moved_into_a_list_not_written_until_now_stands_at_its_depth() {
    let b = "        - {\n            - k = \"b\"\n        }\n";
    becomes(
        &list(&format!("        - {{ - k = \"a\" }}\n{b}")),
        INTO_B,
        &list("        - {\n            - k = \"b\"\n            list Subs {\n                - { - k = \"a\" }\n            }\n        }\n"),
    );
    becomes(
        &list(&format!("        // about a\n        - {{\n            - k = \"a\"\n            - n = \"m\"\n        }}  // beside a\n{b}")),
        INTO_B,
        &list("        - {\n            - k = \"b\"\n            list Subs {\n                // about a\n                - {\n                    - k = \"a\"\n                    - n = \"m\"\n                }  // beside a\n            }\n        }\n"),
    );
}

#[test]
fn a_block_on_one_line_given_something_new_is_opened_up() {
    becomes(
        &list("        - { - k = \"b\" }  // kept\n"),
        Press("set (path=\"/t/L/[b]/n\") = \"x\""),
        &list("        - {\n            - k = \"b\"\n            - n = \"x\"\n        }  // kept\n"),
    );
    becomes(
        &list("        - { - k = \"a\" }\n        - { - k = \"b\" }\n"),
        INTO_B,
        &list("        - {\n            - k = \"b\"\n            list Subs {\n                - { - k = \"a\" }\n            }\n        }\n"),
    );
    becomes(
        &keyless("        - { - k = \"b\" }\n"),
        Press("append (list=\"/t/L/Item__1/Subs\") { - k = \"z\" }\n            clear (path=\"/t/L/Item__1/k\")"),
        &keyless("        - {\n            list Subs {\n                - {\n                    - k = \"z\"\n                }\n            }\n        }\n"),
    );
    becomes(
        &list("        - { - k = \"b\" list Subs { - { - k = \"c\" } - { - k = \"d\" } } }\n"),
        Press("set (path=\"/t/L/[b]/Subs/[d]/n\") = \"x\""),
        &list("        - {\n            - k = \"b\"\n            list Subs {\n                - { - k = \"c\" }\n                - {\n                    - k = \"d\"\n                    - n = \"x\"\n                }\n            }\n        }\n"),
    );
    becomes("    <Item> c { - n = \"x\" }\n", SET_K, "    <Item> c {\n        - k = \"a\"\n        - n = \"x\"\n    }\n");
}

#[test]
fn a_block_on_one_line_stays_on_it_when_only_a_value_changes() {
    becomes("    <Item> c { - k = \"b\" - n = \"x\" }  // kept\n", SET_K, "    <Item> c { - k = \"a\" - n = \"x\" }  // kept\n");
}

#[test]
fn a_field_cleared_leaves_no_gap_and_its_comment_where_it_was() {
    for (field, left) in [("k", "- { - n = \"x\" }"), ("n", "- { - k = \"b\" }")] {
        becomes(
            &keyless("        - { - k = \"b\" - n = \"x\" }\n"),
            Press(&format!("clear (path=\"/t/L/Item__1/{field}\")")),
            &keyless(&format!("        {left}\n")),
        );
    }
    let subs = "            list Subs {\n                - { - k = \"c\" }\n            }\n        }\n";
    let clear = "clear (path=\"/t/L/[b]/n\")";
    becomes(
        &list(&format!("        - {{\n            - k = \"b\"\n            - n = \"x\"  // why\n{subs}")),
        Press(clear),
        &list(&format!("        - {{\n            - k = \"b\"\n            // why\n{subs}")),
    );
    becomes(
        &list(&format!("        - {{\n            - k = \"b\"\n            - n = \"x\"\n{subs}")),
        Press(clear),
        &list(&format!("        - {{\n            - k = \"b\"\n{subs}")),
    );
}

#[test]
fn a_field_added_after_one_with_a_comment_leaves_the_comment_beside_it() {
    becomes(
        &list("        - {\n            - k = \"b\"  // why\n        }\n"),
        Press("set (path=\"/t/L/[b]/n\") = \"x\""),
        &list("        - {\n            - k = \"b\"  // why\n            - n = \"x\"\n        }\n"),
    );
}

#[test]
fn a_calendar_or_a_grid_given_its_first_cell_keeps_the_comment_beside_it() {
    for (header, cell, address) in [
        ("calendar Days (entry=<Item>, from=\"2026-01-01\", to=\"2026-01-03\")", "2026-01-02", "t/Days/2026-01-02/n"),
        ("grid G (entry=<Item>, rows=2, columns=2)", "A1", "t/G/A1/n"),
    ] {
        for next in ["", "    int y = 1\n", "    // own line\n"] {
            becomes(
                &format!("    {header}  // kept\n{next}"),
                Set(address, "x"),
                &format!("    {header} {{\n        - {cell} {{\n            - n = \"x\"\n        }}\n    }}  // kept\n{next}"),
            );
        }
    }
}

#[test]
fn a_comment_beside_a_top_level_node_stays_beside_it() {
    let _serial = serial();
    let text = |card: &str| format!("{HEAD}    <Item> c{card}\n}}  // beside t\n\n// about u\ntab u (mutable=true) {{  // open\n    int y = 1\n}}\n\ntab other (mutable=true) {{\n    int z = 1\n}}  // the last\n");
    assert_eq!(after(&text(""), &SET_K), text(" {\n        - k = \"a\"\n    }"));
}

#[test]
fn entries_that_are_values_or_write_nothing_keep_their_comments() {
    for (entry, first, second) in [("string", "- \"a\"", "- \"b\""), ("<Item>", "- { }", "- { - k = \"b\" }")] {
        let entries = |more: &str| {
            format!("    list L (entry={entry}) {{\n        {first}  // one\n\n        // about b\n        {second}  // two\n{more}        // the end\n    }}\n")
        };
        let (append, written) = match entry {
            "string" => ("append (list=\"/t/L\", value=\"z\")", "        - \"z\"\n"),
            _ => ("append (list=\"/t/L\") { - k = \"z\" }", "        - {\n            - k = \"z\"\n        }\n"),
        };
        becomes(&entries(""), Press(append), &entries(written));
    }
    let words = |second: &str| format!("    list L (entry=<Word>) {{\n        - \"a\"  // one\n        - \"{second}\"  // two\n    }}\n");
    becomes(&words("b"), Set("t/L/Word__2", "z"), &words("z"));
}

const NEW_K: &str = "        - {\n            - k = \"z\"\n        }\n";

#[test]
fn a_list_with_entries_on_the_line_of_its_brace_is_opened_up_by_a_write() {
    const ADD: &str = "append (list=\"/t/L\") { - k = \"z\" }";
    const LIST: &str = "    list L (entry=<Item>, key=\"k\") {";
    for (body, opened, beside) in [
        (" - { - k = \"a\" } }", "        - { - k = \"a\" }\n", ""),
        (" - { - k = \"a\" } }", "        - { - k = \"a\" }\n", "  // kept"),
        (" - { - k = \"a\" } - { - k = \"b\" } }", "        - { - k = \"a\" }\n        - { - k = \"b\" }\n", ""),
        (
            " /* one */ - { - k = \"a\" } /* two */ - { - k = \"b\" } /* three */ }",
            "        /* one */ - { - k = \"a\" }\n        /* two */ - { - k = \"b\" } /* three */\n",
            "",
        ),
        (
            " - { - k = \"a\" } /* over\n  two */ - { - k = \"b\" } }",
            "        - { - k = \"a\" }\n        /* over\n  two */ - { - k = \"b\" }\n",
            "",
        ),
        (
            " - { - k = \"a\" } // one\n        - { - k = \"b\" }\n    }",
            "        - { - k = \"a\" } // one\n        - { - k = \"b\" }\n",
            "",
        ),
        (" - {\n            - k = \"a\"\n        } }", "        - {\n            - k = \"a\"\n        }\n", ""),
    ] {
        for next in ["", "    int y = 1\n"] {
            becomes(
                &format!("{LIST}{body}{beside}\n{next}"),
                Press(ADD),
                &format!("{LIST}\n{opened}{NEW_K}    }}{beside}\n{next}"),
            );
        }
    }
}

#[test]
fn text_that_cannot_be_read_stays_beside_the_entry_it_follows() {
    const ADD: &str = "append (list=\"/t/L\") { - k = \"z\" }";
    const LIST: &str = "    list L (entry=<Item>, key=\"k\") {\n";
    for beside in [" ?? note", " ?? !!! // why", " /* one */ ?? a note", " ?? { a } note"] {
        for next in ["", "        - { - k = \"b\" }\n", "        ?? below\n"] {
            // A line of its own at the end of a list stays at its end.
            let (above, below) = if next.contains("??") { ("", next) } else { (next, "") };
            becomes(
                &format!("{LIST}        - {{ - k = \"a\" }}{beside}\n{next}    }}\n"),
                Press(ADD),
                &format!("{LIST}        - {{ - k = \"a\" }}{beside}\n{above}{NEW_K}{below}    }}\n"),
            );
        }
    }
}

#[test]
fn a_list_of_values_on_the_line_of_its_brace_is_opened_up_by_a_write() {
    const ADD: &str = "append (list=\"/t/L\", value=\"z\")";
    const LIST: &str = "    list L (entry=<Word>) {";
    for (body, opened) in [
        (" - \"a\" }", "        - \"a\"\n"),
        (" - \"a\" /* one */ - \"b\" // two\n        - \"c\"\n    }", "        - \"a\"\n        /* one */ - \"b\" // two\n        - \"c\"\n"),
        (" - \"a\" - \"b\" }", "        - \"a\"\n        - \"b\"\n"),
        (" - \"a\" - \"b\"\n        - \"c\"\n    }", "        - \"a\"\n        - \"b\"\n        - \"c\"\n"),
        // A value with more than an entry after it cannot be read, and what follows the dash stays there.
        (" - \"a\" \"b\" }", "        - \"a\" \"b\"\n"),
    ] {
        becomes(&format!("{LIST}{body}\n"), Press(ADD), &format!("{LIST}\n{opened}        - \"z\"\n    }}\n"));
    }
}

#[test]
fn one_value_of_several_on_a_line_is_written_or_taken_out_alone() {
    let line = |entry: &str| format!("    list L (entry={entry}) {{ - \"a\" - \"b\" - \"c\" }}\n    int y = 1\n");
    let opened = |entry: &str, values: &str| format!("    list L (entry={entry}) {{\n{values}    }}\n    int y = 1\n");
    becomes(&line("string"), Set("t/L/string__2", "x"), &line("string").replace("\"b\"", "\"x\""));
    // Made from a field, an entry is written afresh, on a line of its own.
    becomes(
        &line("<Word>"),
        Set("t/L/Word__2", "x"),
        &opened("<Word>", "        - \"a\"\n        - \"x\"\n        - \"c\"\n"),
    );
    for (entry, second) in [("string", "string__2"), ("<Word>", "Word__2")] {
        becomes(
            &line(entry),
            Press(&format!("remove (path=\"/t/L/{second}\")")),
            &opened(entry, "        - \"a\"\n        - \"c\"\n"),
        );
    }
}

#[test]
fn an_entry_goes_from_a_list_written_on_one_line() {
    becomes(
        "    list L (entry=<Item>, key=\"k\") { - { - k = \"a\" } - { - k = \"b\" } }\n    int y = 1\n",
        Press("remove (path=\"/t/L/[a]\")"),
        "    list L (entry=<Item>, key=\"k\") {\n        - { - k = \"b\" }\n    }\n    int y = 1\n",
    );
}

#[test]
fn a_block_with_fields_on_the_line_of_its_brace_is_opened_up_when_a_list_in_it_grows() {
    const ADD: &str = "append (list=\"/t/d/L\") { - k = \"z\" }";
    const SET_AND_ADD: &str = "set (path=\"/t/d/a\") = \"x\"\n            append (list=\"/t/d/L\") { - k = \"z\" }";
    const LIST: &str = "list L (entry=<Item>, key=\"k\") {";
    let grown = |fields: &str, had: &str| {
        format!("    div d {{\n{fields}        {LIST}\n{had}            - {{\n                - k = \"z\"\n            }}\n        }}\n    }}\n")
    };
    let below = format!("\n        {LIST} }}\n    }}\n");
    let two = |a: &str| format!("        string a = \"{a}\"\n        string b = \"2\"\n");
    for (before, actions, expected) in [
        (format!("string a = \"1\" string b = \"2\"{below}"), ADD, grown(&two("1"), "")),
        (format!("string a = \"1\" string b = \"2\"{below}"), SET_AND_ADD, grown(&two("x"), "")),
        (
            format!("string a = \"1\" /* one */ string b = \"2\" // two{below}"),
            ADD,
            grown("        string a = \"1\"\n        /* one */ string b = \"2\" // two\n", ""),
        ),
        (
            format!("string a = \"1\" {LIST} - {{ - k = \"a\" }} }} }}\n"),
            ADD,
            grown("        string a = \"1\"\n", "            - { - k = \"a\" }\n"),
        ),
        (
            format!("div e {{ string q = \"1\" int r = 2 }} {LIST} }} }}\n"),
            ADD,
            grown("        div e { string q = \"1\" int r = 2 }\n", ""),
        ),
    ] {
        becomes(&format!("    div d {{ {before}"), Press(actions), &expected);
    }
}

#[test]
fn a_block_on_one_line_stays_on_it_when_nothing_is_added_to_it() {
    let block = |a: &str| format!("    div d {{ string a = \"{a}\" /* one */ string b = \"2\" }}\n");
    becomes(&block("1"), Set("t/d/a", "x"), &block("x"));
    becomes(
        &format!("{}    <Item> c {{ }}\n", block("1")),
        SET_K,
        &format!("{}    <Item> c {{\n        - k = \"a\"\n    }}\n", block("1")),
    );
}
