//! `append` and `prepend` put a value into a list whose entries are values: one of plain values,
//! `entry=string`, and one whose template is a field, `string Word (color="red") = ""`.
//!
//! The second kind was given an empty entry, `- { }`, and the press answered success. A list whose
//! entries are blocks of fields has no place for a value, and refuses one.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::OverseerValue;

/// What a press of `action` makes of the entries of `/t/L`, one a line, or what it is refused with.
/// `/t/P` is a list of plain texts, `/t/f` a field and `/t/empty` an empty box.
#[track_caller]
fn pressed(template: &str, entry: &str, entries: &[&str], action: &str, newline: &str) -> Result<Vec<String>, String> {
    let lines: String = entries.iter().map(|e| format!("        {e}\n")).collect();
    let text = format!(
        r#"div (hidden=true) {{
    {template}
}}

tab t (mutable=true) {{
    int z = 1
    string f = "form"
    string worked = $(f + "!")
    textbox empty = ""

    button go {{
        on click {{
            {action}
        }}
    }}

    list P (entry=string) {{
        - "p1"
        - "p2"
    }}

    list L (entry={entry}) {{
{lines}    }}
}}
"#
    )
    .replace('\n', newline);
    let root = std::env::temp_dir().join(format!("overseer_put_value_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the root");
    let file = root.join("d.os");
    std::fs::write(&file, &text).expect("write");
    let open = || {
        overseer::app_api::forget_baseline();
        overseer::viewstate::forget_all();
        DocumentRoot::new(&root).expect("open the root")
    };
    let read = || std::fs::read_to_string(&file).expect("read");
    let result = open().run_event("d.os", "t/go", "click").map(|_| ()).map_err(|e| format!("{:?}", e));
    let once = read();
    if let Err(why) = result {
        assert_eq!(once, text, "a refused press writes nothing");
        let _ = std::fs::remove_dir_all(&root);
        return Err(why);
    }
    // Read afresh and written again, the entries are given back as they were written.
    open().set_at("d.os", "t/z", OverseerValue::Integer(2)).map(|_| ()).expect("the second write");
    assert_eq!(read(), once.replace("int z = 1", "int z = 2"));
    let _ = std::fs::remove_dir_all(&root);
    // Nothing outside the list changed.
    let head = |s: &str| s[..s.find("list L").expect("the list")].to_string();
    assert_eq!(head(&once), head(&text));
    assert_eq!(once.matches('\n').count(), once.matches(newline).count(), "one kind of line ending");
    let body = once[head(&once).len()..].to_string();
    Ok(body
        .lines()
        .filter_map(|l| l.strip_prefix("        "))
        .map(str::to_string)
        .collect())
}

const WORD: &str = r#"string Word (color="red") = """#;

#[track_caller]
fn becomes(template: &str, entries: &[&str], action: &str, expected: &[&str]) {
    let _serial = serial();
    for newline in ["\n", "\r\n"] {
        assert_eq!(pressed(template, "<Word>", entries, action, newline).expect("the press"), expected, "{action}");
    }
}

#[track_caller]
fn refused(template: &str, entry: &str, entries: &[&str], action: &str, why: &str) {
    let _serial = serial();
    let said = pressed(template, entry, entries, action, "\n").expect_err("a refusal");
    assert!(said.contains(why), "{said}");
}

#[test]
fn a_list_of_a_field_template_gets_the_value() {
    becomes(WORD, &["- \"a\""], r#"append (list="/t/L", value="z")"#, &["- \"a\"", "- \"z\""]);
    becomes(WORD, &["- \"a\""], r#"prepend (list="/t/L", value="z")"#, &["- \"z\"", "- \"a\""]);
    becomes(WORD, &[], r#"append (list="/t/L", value="z")"#, &["- \"z\""]);
    becomes("int Word = 0", &["- 4"], r#"append (list="/t/L", value=7)"#, &["- 4", "- 7"]);
    becomes("int Word = 0", &["- 4"], r#"append (list="/t/L", value="7")"#, &["- 4", "- 7"]);
}

#[test]
fn a_value_that_is_the_templates_own_is_written_too() {
    let word = r#"string Word = "d""#;
    becomes(word, &["- \"a\""], r#"append (list="/t/L", value="d")"#, &["- \"a\"", "- \"d\""]);
    becomes(word, &["- \"a\""], r#"append (list="/t/L")"#, &["- \"a\"", "- { }"]);
}

#[test]
fn a_formula_is_worked_out_where_the_press_is() {
    let action = r#"append (list="/t/L", value=$(../f + 1))"#;
    becomes(WORD, &["- \"a\""], action, &["- \"a\"", "- \"form1\""]);
    let _serial = serial();
    assert_eq!(pressed(WORD, "string", &["- \"a\""], action, "\n").expect("the press"), ["- \"a\"", "- \"form1\""]);
}

#[test]
fn a_copy_from_a_list_brings_its_values() {
    becomes(WORD, &["- \"a\""], r#"append (list="/t/L", from="/t/P")"#, &["- \"a\"", "- \"p1\"", "- \"p2\""]);
    becomes(WORD, &["- \"a\""], r#"prepend (list="/t/L", from="/t/P")"#, &["- \"p1\"", "- \"p2\"", "- \"a\""]);
    becomes(WORD, &["- \"a\"", "- \"b\""], r#"append (list="/t/L", from="/t/L")"#, &["- \"a\"", "- \"b\"", "- \"a\"", "- \"b\""]);
}

#[test]
fn a_copy_from_a_field_brings_its_value() {
    becomes(WORD, &[], r#"append (list="/t/L", from="/t/f")"#, &["- \"form\""]);
    becomes(WORD, &[], r#"append (list="/t/L", from="/t/worked")"#, &["- \"form!\""]);
    // An empty box leaves the template's own value standing, as in a form.
    becomes(WORD, &[], r#"append (list="/t/L", from="/t/empty")"#, &["- { }"]);
    let _serial = serial();
    let plain = pressed(WORD, "string", &[], r#"append (list="/t/L", from="/t/f")"#, "\n");
    assert_eq!(plain.expect("the press"), ["- \"form\""]);
}

#[test]
fn a_value_of_another_type_is_refused() {
    let action = r#"append (list="/t/L", value="no")"#;
    refused("int Word = 0", "<Word>", &["- 4"], action, "Word takes a whole number");
    refused("int Word = 0", "int", &["- 4"], action, "takes a whole number");
}

#[test]
fn a_list_of_blocks_refuses_a_value() {
    let block = r#"div Word { string k = "" }"#;
    let entries = ["- { - k = \"a\" }"];
    for action in [
        r#"append (list="/t/L", value="z")"#,
        r#"append (list="/t/L", from="/t/P")"#,
        r#"append (list="/t/L", from="/t/f")"#,
        r#"append (list="/t/L", from="/t/empty")"#,
    ] {
        refused(block, "<Word>", &entries, action, "L holds entries made from <Word>");
    }
}

#[test]
fn a_value_takes_nothing_beside_it() {
    let two = "string Word = \"\"\n    string Loud (color=\"red\") = \"\"";
    refused(two, "<Word>", &[], r#"append (list="/t/L", value="z", with=<Loud>)"#, "takes no fields and no with=");
    refused(two, "<Word>", &[], r#"append (list="/t/L", value="z") { - k = "b" }"#, "takes no fields and no with=");
}
