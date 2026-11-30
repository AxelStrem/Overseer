//! Wherever a parameter picks a value from each entry, it takes a field name or a lambda, and the
//! two say the same: `sort-by="qty"` is `sort-by=$(|x| x/qty)`. Where the page writes the field
//! back - a board's lanes, a canvas, a tree - a lambda must read one field, and one that works
//! something out is said on the list. The `sort` action's old `by="$(x/qty)"` still sorts, and
//! says what to write instead.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::types::{OverseerNode, OverseerValue};

const DOC: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Row {
            string id = ""
            int qty = 0
            string stage = "todo"
            string parent = ""
            int d = $(depth())
        }
    }

    list ByName (entry=<Row>, key="id", sort-by="qty") {
        - { - id = "a"  - qty = 3 }
        - { - id = "b"  - qty = 1 }
        - { - id = "c"  - qty = 2 }
    }
    list ByLambda (entry=<Row>, key="id", sort-by=$(|x| x/qty)) {
        - { - id = "a"  - qty = 3 }
        - { - id = "b"  - qty = 1 }
        - { - id = "c"  - qty = 2 }
    }

    list TreeByName (entry=<Row>, key="id", tree="parent") {
        - { - id = "a" }
        - { - id = "b"  - parent = "a" }
    }
    list TreeByLambda (entry=<Row>, key="id", tree=$(|x| x/parent)) {
        - { - id = "a" }
        - { - id = "b"  - parent = "a" }
    }

    list Lanes (entry=<Row>, key="id", view="board", by=$(|x| x/stage)) {}
    list Worked (entry=<Row>, key="id", view="board", by=$(|x| x/qty > 3 ? "big" : "small")) {}

    chart c {
        plot named (source=$(/t/ByName), x="qty", y="qty")
        plot lambda (source=$(/t/ByName), x=$(|x| x/qty), y=$(|x| x/qty))
    }

    list Sorted (entry=<Row>, key="id") {
        - { - id = "a"  - qty = 3 }
        - { - id = "b"  - qty = 1 }
        - { - id = "c"  - qty = 2 }
    }
    button by_name {
        on click { sort (list="/t/Sorted", by="qty") }
    }
    button by_lambda {
        on click { sort (list="/t/Sorted", by=$(|x| x/qty), order="desc") }
    }
    button by_old {
        on click { sort (list="/t/Sorted", by="$(x/qty)") }
    }
}
"#;

fn document() -> Vec<OverseerNode> {
    overseer::source_registry::SourceRegistry::reset();
    let mut nodes = parse_document(DOC).expect("parse").1;
    resolver::resolve_document(&mut nodes);
    nodes
}

fn node<'a>(nodes: &'a [OverseerNode], name: &str) -> &'a OverseerNode {
    fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        nodes.iter().find_map(|n| if n.name == name { Some(n) } else { find(&n.children, name) })
    }
    find(nodes, name).unwrap_or_else(|| panic!("no `{}`", name))
}

fn field<'a>(entry: &'a OverseerNode, name: &str) -> Option<&'a OverseerValue> {
    let f = entry.children.iter().find(|c| c.name == name)?;
    f.parameters.get("_computed_value").or_else(|| f.parameters.get("value"))
}

fn id(entry: &OverseerNode) -> String {
    match field(entry, "id") {
        Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("an entry without an id: {:?}", other),
    }
}

fn sort_keys(nodes: &[OverseerNode], list: &str) -> Vec<(String, Option<OverseerValue>)> {
    node(nodes, list)
        .children
        .iter()
        .map(|e| (id(e), e.parameters.get("_ui_sort_key").cloned()))
        .collect()
}

fn ids(nodes: &[OverseerNode], list: &str) -> Vec<String> {
    node(nodes, list).children.iter().map(id).collect()
}

fn press(nodes: &mut Vec<OverseerNode>, button: &str) {
    ActionExecutor::execute_event(nodes, &["t".to_string(), button.to_string()], "click")
        .unwrap_or_else(|e| panic!("`{}` was refused: {:?}", button, e));
    resolver::resolve_document(nodes);
}

fn says(node: &OverseerNode, mark: &str) -> Option<String> {
    match node.parameters.get(mark) {
        Some(OverseerValue::String(s)) => Some(s.clone()),
        _ => None,
    }
}

#[test]
fn sort_by_a_field_name_sorts_as_the_lambda_reading_it() {
    let _guard = serial();
    let nodes = document();
    let named = sort_keys(&nodes, "ByName");
    assert_eq!(named, sort_keys(&nodes, "ByLambda"));
    assert_eq!(named[0].1, Some(OverseerValue::Integer(3)), "sort-by=\"qty\" did not read the entry's qty");
}

#[test]
fn a_tree_by_a_field_name_is_the_tree_by_the_lambda_reading_it() {
    let _guard = serial();
    let nodes = document();
    let depths = |list: &str| -> Vec<Option<OverseerValue>> {
        node(&nodes, list).children.iter().map(|e| field(e, "d").cloned()).collect()
    };
    assert_eq!(depths("TreeByName"), vec![Some(OverseerValue::Integer(0)), Some(OverseerValue::Integer(1))]);
    assert_eq!(depths("TreeByName"), depths("TreeByLambda"));
}

#[test]
fn a_plot_by_field_names_draws_what_the_lambdas_draw() {
    let _guard = serial();
    let nodes = document();
    let series = |plot: &str| node(&nodes, plot).parameters.get("_computed_series").cloned();
    assert!(series("named").is_some(), "a plot by field names drew nothing");
    assert_eq!(series("named"), series("lambda"));
}

#[test]
fn the_sort_action_takes_a_field_name_and_a_lambda() {
    let _guard = serial();
    let mut nodes = document();
    press(&mut nodes, "by_name");
    assert_eq!(ids(&nodes, "Sorted"), ["b", "c", "a"]);
    press(&mut nodes, "by_lambda");
    assert_eq!(ids(&nodes, "Sorted"), ["a", "c", "b"]);
}

#[test]
fn the_sort_actions_old_quoted_formula_still_sorts_and_says_what_to_write() {
    let _guard = serial();
    let mut nodes = document();
    let said = says(node(&nodes, "by_old"), overseer::spellings::PROBLEM).expect("the old form says nothing");
    assert!(said.contains("by=\"$(x/qty)\"") && said.contains("by=$(|x| x/title)"), "it says: {}", said);
    assert_eq!(says(node(&nodes, "by_lambda"), overseer::spellings::PROBLEM), None);
    press(&mut nodes, "by_old");
    assert_eq!(ids(&nodes, "Sorted"), ["b", "c", "a"]);
}

#[test]
fn a_lambda_reading_one_field_is_that_field_where_the_page_writes_it_back() {
    let _guard = serial();
    let nodes = document();
    assert_eq!(says(node(&nodes, "Lanes"), overseer::entry_picker::PROBLEM), None);
    assert_eq!(says(node(&nodes, "TreeByLambda"), overseer::entry_picker::PROBLEM), None);
    let said = says(node(&nodes, "Worked"), overseer::entry_picker::PROBLEM)
        .expect("a board by a worked-out lambda says nothing");
    assert!(said.starts_with("by=:"), "it says: {}", said);
}
