//! Whatever a document says, reading it and working it out ends, and takes a moment: a stack that
//! runs out ends the whole server, and with it every document it holds.

use crate::common::shared;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::types::*;
use std::time::{Duration, Instant};

fn open(text: &str) -> Vec<OverseerNode> {
    let started = Instant::now();
    let nodes = app_api::load_document(text.to_string()).expect("it opens");
    // What it guards against took minutes, or doubled with each line.
    assert!(started.elapsed() < Duration::from_secs(20), "took {:?}", started.elapsed());
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), text, "and is given back");
    nodes
}

fn said(nodes: &[OverseerNode], parameter: &str) -> Vec<String> {
    let mut found = Vec::new();
    for node in nodes {
        if let Some(OverseerValue::String(why)) = node.parameters.get(parameter) {
            found.push(why.clone());
        }
        found.extend(said(&node.children, parameter));
    }
    found
}

fn deepest(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|node| 1 + deepest(&node.children)).max().unwrap_or(0)
}

fn answer(nodes: &[OverseerNode], name: &str) -> String {
    let node = nodes.iter().find(|node| node.name == name).expect("the field");
    format!("{:?}", node.parameters.get("_computed_value").or(node.parameters.get("value")).unwrap())
}

#[test]
fn braces_that_never_close_are_read_past_once() {
    let _shared = shared();
    for text in ["div a {\n".repeat(3000), "int a = 1 {\n".repeat(3000)] {
        let nodes = open(&text);
        assert!(said(&nodes, "_parse_error").iter().any(|why| why.contains("The { on line 3000 is never closed")));
    }
}

#[test]
fn much_text_that_cannot_be_read_takes_no_longer_a_line_than_little() {
    let _shared = shared();
    for line in ["?\n", "}\n", "/*\n", "a = $(\n", "a (b=\n"] {
        open(&format!("int first = 1\n{}", line.repeat(20_000)));
    }
}

#[test]
fn a_block_inside_too_many_others_is_not_read_and_stays_in_the_file() {
    let _shared = shared();
    let nested = |deep: usize| format!("{}int x = 1 // \" }} {{\n{}", "div a {\n".repeat(deep), "}\n".repeat(deep));
    let nodes = open(&nested(200));
    assert_eq!((deepest(&nodes), said(&nodes, "_parse_error")), (201, vec![]));
    for deep in [201, 20_000] {
        let nodes = open(&nested(deep));
        assert_eq!(deepest(&nodes), 201);
        assert_eq!(
            said(&nodes, "_parse_error"),
            ["The { on line 201 stands inside 200 others, and nothing in it is read"]
        );
    }
}

#[test]
fn what_is_added_to_a_block_too_deep_to_read_leaves_its_text() {
    let _shared = shared();
    let list = |entries: &str| {
        let button = format!("button add {{\non click {{\nappend (list=\"../{}L\") {{ - v = 3 }}\n}}\n}}\n", "a/".repeat(200));
        let kind = "div (hidden=true) {\ndiv E {\nint v = 0\n}\n}\n";
        format!("{kind}{button}{}list L (entry=<E>) {{\n{entries}}}\n{}", "div a {\n".repeat(200), "}\n".repeat(200))
    };
    let unread = "- {\n- v = 1\n}\n- {\n- v = 2\n}\n";
    let now = app_api::execute_event_on_text(list(unread), vec!["add".into()], "click".into()).unwrap().text;
    assert!(now.contains("- v = 1\n}\n- {\n- v = 2\n}\n"), "{now}");
    assert_eq!(now.matches("v = 3").count(), 2, "{now}");
}

#[test]
fn a_formula_too_deep_or_too_long_is_an_invalid_one() {
    let _shared = shared();
    let brackets = |n: usize| format!("int a = $({}1{})\n", "(".repeat(n), ")".repeat(n));
    let sum = |n: usize| format!("int a = $(1{})\n", " + 1".repeat(n));
    assert_eq!(answer(&open(&brackets(100)), "a"), "Integer(1)");
    assert_eq!(answer(&open(&sum(1000)), "a"), "Integer(1001)");
    let long = [brackets(101), brackets(50_000), sum(1001), sum(50_000), format!("int a = $({}(1))\n", "-".repeat(50_000))];
    for text in long {
        assert_eq!(answer(&open(&text), "a"), "String(\"invalid formula error\")");
    }
}

#[test]
fn a_fallback_inside_a_fallback_is_worked_out_once() {
    let _shared = shared();
    let text = format!("int b = 0\nint a = $({}b{})\n", "(".repeat(60), " ?: 0)".repeat(59) + " ?: 7)");
    assert_eq!(answer(&open(&text), "a"), "Integer(7)");
}

#[test]
fn a_balance_kept_newest_first_is_worked_out_down_the_whole_list() {
    let _shared = shared();
    let entries = 1500;
    let text = format!(
        "div (hidden=true) {{\n    div Move {{\n        int nth = 0\n        int balance = $(nth == {entries} ? 1 : L.find(nth + 1)/balance + 1)\n    }}\n}}\nlist L (entry=<Move>, key=\"nth\") {{\n{}}}\nint a = $(L.first()/balance)\n",
        (1..=entries).map(|nth| format!("    - {{\n        - nth = {nth}\n    }}\n")).collect::<String>()
    );
    assert_eq!(answer(&open(&text), "a"), format!("Integer({entries})"));
}

const ERROR: &str = overseer::bases::ERROR;

#[test]
fn a_template_that_makes_entries_of_itself_is_refused() {
    let _shared = shared();
    let made = |inside: &str, list: &str| format!("div (hidden=true) {{\n    div Part {{\n        int v = 1\n        {inside}\n    }}\n}}\n{list}\n");
    let list = "list Parts (entry=<Part>) {\n            - {\n                - v = 2\n            }\n        }";
    let cases = [
        (list, "list 'Parts'"),
        ("list Parts (entry=<Part>) {\n            - { }\n        }", "list 'Parts'"),
        ("grid G (entry=<Part>, columns=2, rows=2) { }", "grid 'G'"),
        ("calendar C (entry=<Part>, period=\"day\", at=\"2026-12-01\") { }", "calendar 'C'"),
    ];
    for (inside, what) in cases {
        let nodes = open(&made(inside, "list L (entry=<Part>) {\n    - { }\n}"));
        let why = format!("'Part' holds {what}, which makes one 'Part' inside another without end");
        let found = said(&nodes, ERROR);
        assert!(!found.is_empty() && found.iter().all(|said| *said == why), "{found:?}");
    }
}

#[test]
fn two_templates_that_make_entries_of_each_other_are_refused() {
    let _shared = shared();
    let text = "div (hidden=true) {\n    div A {\n        list Bs (entry=<B>) {\n            - { }\n        }\n    }\n    div B {\n        list As (entry=<A>) {\n            - { }\n        }\n    }\n}\nlist L (entry=<A>) {\n    - { }\n}\n";
    assert!(said(&open(text), ERROR).iter().any(|why| why.contains("inside another without end")));
}

#[test]
fn entries_the_document_writes_inside_one_another_are_made() {
    let _shared = shared();
    // `Other` gives a `Part`, and `Part` gives a list of `Other`s the document fills: it ends where
    // the document stops writing.
    let text = "div (hidden=true) {\n    div Part {\n        int v = 1\n        list Others (entry=<Other>) { }\n    }\n    div Other {\n        list Parts (entry=<Part>) {\n            - { }\n        }\n    }\n}\nlist L (entry=<Part>) {\n    - {\n        - Others {\n            - {\n                - Parts {\n                    - {\n                        - Others {\n                            - { }\n                        }\n                    }\n                }\n            }\n        }\n    }\n}\n";
    let nodes = open(text);
    assert_eq!(said(&nodes, ERROR), Vec::<String>::new());
    let inmost = "L/Part__1/Others/Other__1/Parts/Part__2/Others/Other__1/Parts/Part__1/v";
    assert!(overseer::addressing::find(&nodes, inmost).is_some());
}

#[test]
fn a_template_holding_itself_twice_does_not_grow_with_each_pass() {
    let _shared = shared();
    // The template that is not there has the document walked again.
    let text = "div (hidden=true) {\n    div S {\n        <Missing> m\n        <S> a\n        <S> b\n    }\n}\n<S> x\n";
    let nodes = open(text);
    assert!(deepest(&nodes) < 6);
    assert!(said(&nodes, ERROR).iter().any(|why| why == "'S' holds an instance of itself"));
}

#[test]
fn templates_each_holding_the_one_before_go_so_deep_and_no_deeper() {
    let _shared = shared();
    let mut text = String::from("div (hidden=true) {\n    div T0 {\n        int v = 1\n    }\n");
    for n in 1..450 {
        text += &format!("    div T{n} {{\n        <T{}> c\n    }}\n", n - 1);
    }
    text += "}\n<T449> x\n";
    let nodes = open(&text);
    assert!(deepest(&nodes) <= 400, "{}", deepest(&nodes));
    assert!(said(&nodes, ERROR).iter().any(|why| why.contains("would stand inside too many others: at most 400 may")));
}
