//! What an action on a list does lands in the list it names and in the file, whichever entries it
//! moves on the way, and what a template gives is left to the template.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::app_api;
use overseer::types::*;

const TEMPLATES: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Item {
            string k = ""
            int n = 0
            int seen (mutable="guarded") = 0
            list Subs (entry=<Item>, key="k", movable=true)
        }
        div Box {
            list Items (entry=<Item>, key="k") {
                - { - k = "given" }
            }
        }
    }
"#;

const ITEMS: &str = r#"
    list Items (entry=<Item>, key="k", movable="anywhere") {
        - { - k = "a" }
        - { - k = "b" }
        - {
            - k = "c"
            list Subs {
                - { - k = "s" }
            }
        }
    }
"#;

const BOX: &str = r#"
    <Box> box {
        list Items {
            - { - k = "own" }
        }
    }
"#;

/// The document after a press of a button doing `action`, as its file says, or why it was refused.
/// What the press leaves held is what the file reads as.
fn pressed(body: &str, action: &str) -> std::result::Result<Vec<OverseerNode>, String> {
    let text = format!("{TEMPLATES}{body}\n    button x {{\n        on click {{\n            {action}\n        }}\n    }}\n}}\n");
    let file = std::env::temp_dir().join(format!("overseer_list_actions_{}.os", std::process::id()));
    std::fs::write(&file, &text).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    let path = file.to_string_lossy().into_owned();
    let answer = app_api::run_event_at(&path, "d.os", vec!["t".into(), "x".into()], "click".into(), "page", vec![], vec![]);
    let now = std::fs::read_to_string(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    if let Err(refused) = answer {
        assert_eq!(now, text, "a refused press wrote");
        return Err(format!("{refused:?}"));
    }
    app_api::forget_baseline();
    Ok(app_api::load_document(now).unwrap())
}

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    nodes.iter().find(|n| n.name == name).or_else(|| nodes.iter().find_map(|n| find(&n.children, name)))
}

/// The keys of a list's entries, each followed by those of its own `Subs`: `a b(c)`.
fn keys(list: &OverseerNode) -> String {
    let of = |entry: &OverseerNode| {
        let key = match entry.children.iter().find(|c| c.name == "k").and_then(|c| c.parameters.get("value")) {
            Some(OverseerValue::String(k)) => k.clone(),
            other => format!("{other:?}"),
        };
        match entry.children.iter().find(|c| c.name == "Subs").map(keys).filter(|inner| !inner.is_empty()) {
            Some(inner) => format!("{key}({inner})"),
            None => key,
        }
    };
    list.children.iter().map(of).collect::<Vec<_>>().join(" ")
}

/// The list shown, not the one a template holds.
fn items(nodes: &[OverseerNode]) -> &OverseerNode {
    let tab = &nodes[0].children;
    tab.iter().skip(1).find_map(|n| find(std::slice::from_ref(n), "Items")).expect("the list")
}

#[test]
fn an_entry_moves_into_the_list_of_the_entry_named() {
    let _serial = serial();
    for (from, to, key, rest, expected) in [
        ("../Items", "../Items/[b]/Subs", "a", "", "b(a) c(s)"),
        ("../Items", "../Items/[c]/Subs", "a", "", "b c(s a)"),
        ("../Items", "../Items/[a]/Subs", "b", "", "a(b) c(s)"),
        ("../Items/[c]/Subs", "../Items", "s", ", at=0", "s a b c"),
        ("../Items/[c]/Subs", "../Items/[a]/Subs", "s", "", "a(s) b c"),
    ] {
        let action = format!(r#"move (from="{from}", to="{to}", key-value="{key}"{rest})"#);
        let after = pressed(ITEMS, &action).expect(&action);
        assert_eq!(keys(items(&after)), expected, "{action}");
    }
    let into_itself = pressed(ITEMS, r#"move (from="../Items", to="../Items/[c]/Subs", key-value="c")"#);
    assert!(into_itself.unwrap_err().contains("inside the entry to move"));
}

/// The same for an entry dragged on the page.
#[test]
fn an_entry_dragged_out_of_an_inner_list_is_written_once() {
    let _serial = serial();
    app_api::forget_baseline();
    let mut nodes = app_api::load_document(format!("{TEMPLATES}{ITEMS}}}\n")).unwrap();
    ActionExecutor::move_entry(&mut nodes, "t/Items/[c]/Subs/[s]", "t/Items", Some("t/Items/[a]")).unwrap();
    let written = overseer::file_ops::FileOperations::serialize_nodes(&nodes).unwrap();
    app_api::forget_baseline();
    assert_eq!(keys(items(&app_api::load_document(written).unwrap())), "s a b c");
}

#[test]
fn what_the_template_gives_is_left_to_the_template() {
    let _serial = serial();
    let after = pressed(BOX, r#"clear_list (list="../box/Items")"#).unwrap();
    assert_eq!(keys(items(&after)), "given");

    for action in [
        r#"set_in_list (list="../box/Items", key-value="given", field="n", value=5)"#,
        r#"append (list="../box/Items/[given]/Subs") { - k = "z" }"#,
        r#"ensure_in_list (list="../box/Items/[given]/Subs", key-value="z")"#,
        r#"move (from="../box/Items", to="../box/Items/[given]/Subs", key-value="own")"#,
    ] {
        let refused = pressed(BOX, action);
        assert!(refused.as_ref().is_err_and(|why| why.contains("an entry the template gives")), "{action}: {refused:?}");
    }
}

/// `set` leaves a field that is the viewer's out of the file, and so does the other way to write it.
#[test]
fn set_in_list_writes_a_field_as_set_does() {
    let _serial = serial();
    let of = |nodes: &[OverseerNode], field: &str| {
        find(&items(nodes).children, field).unwrap().parameters.get("value").cloned()
    };
    let after = pressed(ITEMS, r#"set_in_list (list="../Items", key-value="a", field="n", value=5)"#).unwrap();
    assert_eq!(of(&after, "n"), Some(OverseerValue::Integer(5)));
    overseer::viewstate::forget_all();
    let after = pressed(ITEMS, r#"set_in_list (list="../Items", key-value="a", field="seen", value=5)"#).unwrap();
    assert_eq!(of(&after, "seen"), Some(OverseerValue::Integer(0)));
}

#[test]
fn no_entry_is_made_without_a_key() {
    let _serial = serial();
    let refused = pressed(ITEMS, r#"ensure_in_list (list="../Items", key-value="")"#);
    assert!(refused.unwrap_err().contains("has none"));
}

/// Forty entries whose `n` is given by the template for one in three, and the order of their keys.
fn many(parameters: &str, n: impl Fn(usize) -> Option<String>) -> String {
    let entries: String = (0..40)
        .map(|i| match n(i) {
            Some(n) => format!("        - {{ - k = \"k{i}\" - n = {n} }}\n"),
            None => format!("        - {{ - k = \"k{i}\" }}\n"),
        })
        .collect();
    format!("\n    list Items (entry=<Item>, key=\"k\"{parameters}) {{\n{entries}    }}\n")
}

/// An entry out of a window's view holds only what the file writes of it, and a sort was refused
/// for the first one that left the field out.
#[test]
fn a_windowed_list_is_sorted_by_a_field_its_entries_leave_to_the_template() {
    let _serial = serial();
    let n = |i: usize| (!i.is_multiple_of(3)).then(|| ((i * 7) % 60 + 1).to_string());
    let sort = r#"sort (list="../Items", by="n")"#;
    let whole = keys(items(&pressed(&many("", n), sort).unwrap()));
    assert!(whole.starts_with("k0 k3 k6 "), "{whole}");
    assert_eq!(keys(items(&pressed(&many(", window=5", n), sort).unwrap())), whole);
}

/// Numbers and texts compared pair by pair come round in a circle, and the standard sort panics on
/// one. A windowed list is sorted to be opened at all.
#[test]
fn a_column_of_numbers_texts_and_nothing_is_sorted() {
    let _serial = serial();
    let n = |i: usize| match i % 4 {
        0 => Some("\"\"".to_string()),
        1 => Some(format!("\"{}\"", (i * 7) % 60)),
        2 => Some(((i * 11) % 60).to_string()),
        _ => Some("null".to_string()),
    };
    let after = pressed(&many(", window=5, sort-by=\"n\"", n), r#"sort (list="../Items", by="n")"#).unwrap();
    let kinds: Vec<usize> = keys(items(&after)).split(' ').map(|k| k[1..].parse::<usize>().unwrap() % 4).collect();
    let expected: Vec<usize> = [0, 2, 1, 3].into_iter().flat_map(|kind| [kind; 10]).collect();
    assert_eq!(kinds, expected);
}
