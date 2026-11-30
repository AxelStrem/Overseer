//! A lookup by path finds what the specification says and nothing further: `../x` is one step up,
//! a bare name is the node's own or an ancestor's, `/a/x` is where it says, `x/field` from a
//! lambda's bound node is its child, a template's path says where the template is, `[n]` counts a
//! list's entries, a wrapper is no step, and a child is read before a parameter of its name.
//!
//! Each of these used to reach further when what was asked for was not there - climbing past one
//! step, searching below every ancestor, taking the first node of that name anywhere - which
//! turned a misspelt or moved name into some other node's value. Now such a name is a problem.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::types::{OverseerNode, OverseerValue};

fn resolved(text: &str) -> Vec<OverseerNode> {
    let mut nodes = parse_document(text).expect("parse").1;
    resolver::resolve_document(&mut nodes);
    nodes
}

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address)?;
    node.parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
        .cloned()
}

fn is_a_problem(value: Option<OverseerValue>) -> bool {
    matches!(value, Some(OverseerValue::String(s)) if s == "invalid formula error")
}

#[test]
fn a_parent_step_not_finding_the_name_one_step_up_is_a_problem() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div rec {
        int has = 5
        div inner {
            int read = $(../has)
            int meant = $(../../has)
        }
    }
}
"#,
    );
    assert!(is_a_problem(value_at(&nodes, "t/rec/inner/read")), "{:?}", value_at(&nodes, "t/rec/inner/read"));
    assert_eq!(value_at(&nodes, "t/rec/inner/meant"), Some(OverseerValue::Integer(5)));
}

#[test]
fn a_bare_name_is_not_read_from_below_an_ancestor() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div box {
        int deep = 3
    }
    int read = $(deep)
    int meant = $(box/deep)
}
"#,
    );
    assert!(is_a_problem(value_at(&nodes, "t/read")), "{:?}", value_at(&nodes, "t/read"));
    assert_eq!(value_at(&nodes, "t/meant"), Some(OverseerValue::Integer(3)));
}

#[test]
fn a_bare_name_is_not_read_from_elsewhere_in_the_document() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab a {
    int x = 4
}
tab b {
    int read = $(x)
    int meant = $(/a/x)
}
"#,
    );
    assert!(is_a_problem(value_at(&nodes, "b/read")), "{:?}", value_at(&nodes, "b/read"));
    assert_eq!(value_at(&nodes, "b/meant"), Some(OverseerValue::Integer(4)));
}

#[test]
fn a_bare_name_at_the_top_of_the_document_is_in_scope() {
    let _guard = serial();
    let nodes = resolved(
        r#"int a = 2
div {
    int b = 3
}
tab t {
    int read = $(a + b)
}
"#,
    );
    assert_eq!(value_at(&nodes, "t/read"), Some(OverseerValue::Integer(5)));
}

#[test]
fn an_absolute_path_is_only_where_it_says() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div standing {
        int calories = 1800
    }
    int read = $(/t/calories)
    int meant = $(/t/standing/calories)
}
"#,
    );
    assert!(is_a_problem(value_at(&nodes, "t/read")), "{:?}", value_at(&nodes, "t/read"));
    assert_eq!(value_at(&nodes, "t/meant"), Some(OverseerValue::Integer(1800)));
}

#[test]
fn a_field_of_a_bound_entry_is_its_child_and_not_anything_below_it() {
    let _guard = serial();
    let nodes = resolved(
        r#"div (hidden=true) {
    div Item {
        string name = ""
        div box {
            int size = 0
        }
    }
}
tab t {
    list Items (entry=<Item>, key="name") {
        - {
            - name = "a"
            div box {
                - size = 7
            }
        }
    }
    int read = $(Items.sum(|x| x/size))
    int meant = $(Items.sum(|x| x/box/size))
}
"#,
    );
    assert_ne!(value_at(&nodes, "t/read"), Some(OverseerValue::Integer(7)));
    assert_eq!(value_at(&nodes, "t/meant"), Some(OverseerValue::Integer(7)));
}

#[test]
fn a_template_path_finds_the_template_where_it_says() {
    let _guard = serial();
    let nodes = resolved(
        r#"div (hidden=true) {
    div lib {
        div Card {
            string kind = "lib"
        }
    }
    div other {
        div Card {
            string kind = "other"
        }
    }
}
tab t {
    <other/Card> c { }
}
"#,
    );
    assert_eq!(value_at(&nodes, "t/c/kind"), Some(OverseerValue::String("other".into())));
}

#[test]
fn a_child_is_read_before_a_parameter_of_its_name() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div box (size=1) {
        int size = 2
        int read = $(../size)
    }
}
"#,
    );
    assert_eq!(value_at(&nodes, "t/box/read"), Some(OverseerValue::Integer(2)));
}

#[test]
fn a_step_naming_a_wrapper_finds_nothing() {
    let _guard = serial();
    let text = r#"tab t (mutable=true) {
    div (layout="horizontal") {
        int n = 0
    }
    button wrapped { on click { set (path="../div/n") = 1 } }
    button plain { on click { set (path="../n") = 2 } }
}
"#;
    let mut nodes = resolved(text);
    let wrapped: Vec<String> = vec!["t".into(), "wrapped".into()];
    assert!(ActionExecutor::execute_event(&mut nodes, &wrapped, "click").is_err(), "the step `div` finds nothing");
    let plain: Vec<String> = vec!["t".into(), "plain".into()];
    let result = ActionExecutor::execute_event(&mut nodes, &plain, "click");
    assert!(result.is_ok(), "{:?}", result);
    assert_eq!(value_at(&nodes, "t/n"), Some(OverseerValue::Integer(2)));
}

#[test]
fn a_position_in_an_action_path_counts_only_the_entries() {
    let _guard = serial();
    let text = r#"div (hidden=true) {
    div Item {
        int n = 0
    }
}
tab t (mutable=true) {
    list Items (entry=<Item>) {
        on change { }
        - { - n = 1 }
        - { - n = 2 }
    }
    button b { on click { set (path="../Items[0]/n") = 10 } }
}
"#;
    let mut nodes = resolved(text);
    let path: Vec<String> = vec!["t".into(), "b".into()];
    let result = ActionExecutor::execute_event(&mut nodes, &path, "click");
    assert!(result.is_ok(), "{:?}", result);
    resolver::resolve_document(&mut nodes);
    let list = overseer::addressing::find(&nodes, "t/Items").expect("the list");
    let ns: Vec<Option<OverseerValue>> = list
        .children
        .iter()
        .filter(|c| c.node_type != "on")
        .map(|entry| entry.children.iter().find(|f| f.name == "n").and_then(|f| f.parameters.get("value").cloned()))
        .collect();
    assert_eq!(ns, vec![Some(OverseerValue::Integer(10)), Some(OverseerValue::Integer(2))]);
}

#[test]
fn a_template_kept_at_the_top_reads_its_siblings_by_one_parent_step() {
    let _guard = serial();
    // The unnamed div at the top is no step, so `..` from `Card/count` is `Card`, and what the
    // template's own fields work out to is what an entry made from it works out to.
    let nodes = resolved(
        r#"div (hidden=true) {
    div Card {
        int base = 2
        int count = $(../base * 2)
    }
}
tab t {
    <Card> c { }
}
"#,
    );
    assert_eq!(value_at(&nodes, "Card/count"), Some(OverseerValue::Integer(4)));
    assert_eq!(value_at(&nodes, "t/c/count"), Some(OverseerValue::Integer(4)));
}

#[test]
fn a_press_in_an_unnamed_div_at_the_top_reaches_what_is_beside_it() {
    let _guard = serial();
    // The div is no step, so the button is `add` and its `..` is the top of the document.
    let mut nodes = resolved(
        r#"div (layout="horizontal", mutable=true) {
    int count = 0
    button add { on click { inc (path="../count") = 1 } }
}
"#,
    );
    let path: Vec<String> = vec!["add".into()];
    let result = ActionExecutor::execute_event(&mut nodes, &path, "click");
    assert!(result.is_ok(), "{:?}", result);
    assert_eq!(value_at(&nodes, "count"), Some(OverseerValue::Integer(1)));
}

#[test]
fn a_list_at_the_top_in_an_unnamed_div_is_found_by_its_name_for_a_method() {
    let _guard = serial();
    // A wrapper is no step at the top either: the name is found for a value and for a list alike.
    let nodes = resolved(
        r#"div (hidden=true) {
    div Item {
        int n = 0
    }
}
div (layout="horizontal") {
    int base = 10
    list Items (entry=<Item>) {
        - { - n = 1 }
        - { - n = 2 }
    }
}
tab t {
    int count = $(Items.count())
    int total = $(base + Items.sum(|x| x/n))
}
"#,
    );
    assert_eq!(value_at(&nodes, "t/count"), Some(OverseerValue::Integer(2)));
    assert_eq!(value_at(&nodes, "t/total"), Some(OverseerValue::Integer(13)));
}

#[test]
fn an_absolute_path_starts_at_the_top_through_an_unnamed_div() {
    let _guard = serial();
    let nodes = resolved(
        r#"div (layout="horizontal") {
    div standing {
        int calories = 1800
    }
}
tab t {
    int read = $(/standing/calories)
}
"#,
    );
    assert_eq!(value_at(&nodes, "t/read"), Some(OverseerValue::Integer(1800)));
}

#[test]
fn a_parameter_is_read_the_same_by_a_bare_name_and_by_a_path() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div box (limit=$(2 + 3)) {
        int bare = $(limit)
        int up = $(../limit)
        int param = $(/t/box.limit)
    }
    int from_outside = $(box/limit)
}
"#,
    );
    for address in ["t/box/bare", "t/box/up", "t/box/param", "t/from_outside"] {
        assert_eq!(value_at(&nodes, address), Some(OverseerValue::Integer(5)), "{}", address);
    }
}

#[test]
fn parameters_that_read_each_other_end_rather_than_loop() {
    let _guard = serial();
    let nodes = resolved(
        r#"tab t {
    div box (a=$(b), b=$(a)) {
        int read = $(a)
    }
}
"#,
    );
    assert!(overseer::addressing::find(&nodes, "t/box/read").is_some());
}
