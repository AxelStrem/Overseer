//! The dependency graph, and the three things the one it replaced could not see.
//!
//! The old graph read formulas and guessed. It found a field naming a sibling and missed an
//! aggregate over a list, an absolute path, and a lookup into a keyed list - which between them
//! are most of what a real document is made of. Measured on the food tracker it reported six
//! dependents for a meal's weight, none of them the day's totals, and *zero* dependents for the
//! standing target that every day reads.
//!
//! This one records instead: while a value is being worked out, every path resolved on its behalf
//! is noted against it. So it cannot miss a kind of reference, only a kind of *read*.
//!
//! And there is more than one kind of read. The evaluator resolves a reference to a node in
//! several places - a value read, the list an aggregate runs over, a bare name found on an
//! ancestor - and they used to answer "here is the node" while throwing away the path walked to
//! reach it. They all carry it now, which is what lets any of them be recorded.
//!
//! The direction of error matters and is asserted here. Recording the list an aggregate ran over,
//! rather than the entries it touched, means a change to any entry recomputes the aggregate: more
//! work than needed, never less. A graph that recomputes too much is slow; one
//! that recomputes too little is wrong and says nothing about it.

use crate::common::shared;
use overseer::dependencies;
use overseer::parser;
use overseer::resolver;

/// Resolve a document while recording what everything was worked out from.
fn graph_of(source: &str) -> dependencies::Graph {
    let (_rest, mut nodes) = parser::parse_document(source).expect("parse");
    dependencies::start_recording();
    resolver::resolve_document(&mut nodes);
    dependencies::take_recording()
}

const DOC: &str = r#"
tab shop (label="Shop") {
    float vat (label="VAT") = 0.2

    div (hidden=true) {
        div Line (layout="horizontal") {
            string item (label="") = ""
            float price (label="") = 0
            float taxed (label="") = $(price * (1 + /shop/vat))
        }
    }

    list Lines (entry=<Line>, key="item") {
        - {
            - item = "bread"
            - price = 100
        }
        - {
            - item = "milk"
            - price = 50
        }
    }

    // An aggregate over the list: what the old graph contributed no edges for at all.
    float total (label="Total") = $(/shop/Lines.map(|x| x/taxed).sum())

    // A lookup into a keyed list, which lands on one entry decided by data.
    string looking_at (label="") = "milk"
    float that_price (label="") = $(/shop/Lines.filter(|x| x/item == /shop/looking_at).map(|x| x/price).sum())
}
"#;

/// Whether `value` read this, itself or through its formula, which is recorded under a name of its
/// own.
fn depends_on(graph: &dependencies::Graph, value: &str, wanted: &str) -> bool {
    graph.reads(value).iter().any(|read| {
        read == wanted || (read.contains('$') && depends_on(graph, read, wanted))
    })
}

/// A list where each entry's balance is the one before or after it plus one.
fn chain(length: usize, newest_first: bool) -> String {
    let formula = if newest_first {
        format!("nth == {length} ? 1 : L.find(nth + 1)/balance + 1")
    } else {
        "nth == 1 ? 1 : L.find(nth - 1)/balance + 1".to_string()
    };
    let entries: String = (1..=length).map(|nth| format!("    - {{\n        - nth = {nth}\n    }}\n")).collect();
    format!(
        "div (hidden=true) {{\n    div Move {{\n        int nth = 0\n        int balance = $({formula})\n    }}\n}}\nlist L (entry=<Move>, key=\"nth\") {{\n{entries}}}\n"
    )
}

fn edges(graph: &dependencies::Graph) -> usize {
    graph.values().iter().map(|value| graph.reads(value).len()).sum()
}

#[test]
fn a_chain_of_values_is_recorded_a_link_at_a_time_whichever_way_it_is_read() {
    let _shared = shared();
    // Counted rather than timed. Each value used to be recorded as reading all that the ones it
    // read had read, so a balance kept newest first had edges by the square of its length.
    for newest_first in [true, false] {
        let (short, long) = (edges(&graph_of(&chain(40, newest_first))), edges(&graph_of(&chain(80, newest_first))));
        assert!(long <= short * 2 + 10, "newest first {newest_first}: {short} edges for 40 entries, {long} for 80");
    }
}

#[test]
fn a_change_at_the_far_end_of_a_chain_reaches_every_link() {
    let _shared = shared();
    for (newest_first, far) in [(true, 40), (false, 1)] {
        let graph = graph_of(&chain(40, newest_first));
        let far = graph
            .values()
            .into_iter()
            .map(|value| dependencies::Graph::node_of(&value).to_string())
            .find(|node| node.starts_with("L/") && node.ends_with(&format!("__{far}/balance")))
            .expect("the far end was not recorded");
        let nth = far.replace("/balance", "/nth");
        let reached = graph.nodes_to_work_out_again(&[nth]);
        let balances = reached.iter().filter(|node| node.starts_with("L/") && node.ends_with("/balance")).count();
        assert_eq!(balances, 40, "newest first {newest_first}: {reached:?}");
    }
}

#[test]
fn a_value_that_read_the_theme_holds_what_the_theme_was_made_from() {
    let _shared = shared();
    let me = "div me {\n    string name = \"a\"\n}\n";
    let theme = "div theme {\n    string text = $(/me/name)\n}\n";
    let doc = "tab doc {\n    string title = $(/theme/text)\n}\n";
    let names = ["theme".to_string(), "me".to_string(), "mode".to_string()];
    // Whichever stands first, and so whether the theme was worked out before the title or for it.
    for source in [[me, theme, doc].concat(), [doc, theme, me].concat()] {
        assert_eq!(graph_of(&source).names_read_from_outside(&names), ["theme", "me"], "{source}");
    }
    // What the theme alone reads is no value of the document's.
    assert!(graph_of(&[me, theme].concat()).names_read_from_outside(&names).is_empty());
}

#[test]
fn an_aggregate_depends_on_the_list_it_runs_over() {
    let _shared = shared();
    // The first thing the old graph missed. Without this edge a day's totals never notice a meal.
    // Read through a lambda, the list is read as which entries it holds, and each entry as what
    // the lambda read of it.
    let graph = graph_of(DOC);
    for wanted in ["shop/Lines#_entries", "shop/Lines/*/taxed"] {
        assert!(
            depends_on(&graph, "shop/total#_computed_value", wanted),
            "the total does not depend on {} of the list it adds up: {:?}",
            wanted,
            graph.reads("shop/total#_computed_value")
        );
    }
}

#[test]
fn a_change_inside_a_list_reaches_what_aggregates_it() {
    let _shared = shared();
    // The edge has to be usable, not merely present: what changed is one line, and what was read
    // is the list it sits in. This is the conservative direction working as intended - a change
    // anywhere in the list reaches whatever adds it up.
    let graph = graph_of(DOC);
    let cascade = graph.cascade(&["shop/Lines/Line__1/price#_computed_value".to_string()]);
    assert!(
        cascade.iter().any(|c| c == "shop/total#_computed_value"),
        "changing a line's price does not reach the total: {cascade:?}"
    );
}

#[test]
fn an_absolute_path_is_a_dependency_like_any_other() {
    let _shared = shared();
    // The second thing the old graph missed: it reported zero dependents for the one field every
    // line reads. Asserted from the other end - changing the VAT must reach the lines.
    let graph = graph_of(DOC);
    let cascade = graph.cascade(&["shop/vat#_computed_value".to_string(), "shop/vat".to_string()]);
    assert!(
        !cascade.is_empty(),
        "nothing at all depends on the VAT, which every line multiplies by"
    );
}

#[test]
fn a_lookup_depends_on_what_decided_where_it_looked() {
    let _shared = shared();
    // The third: a keyed lookup lands on an entry chosen by another field. Change that field and
    // the lookup has to be worked out again, or it keeps answering about the old entry.
    let graph = graph_of(DOC);
    let cascade = graph.cascade(&["shop/looking_at#_computed_value".to_string()]);
    assert!(
        cascade.iter().any(|c| c == "shop/that_price#_computed_value"),
        "changing which item is looked at does not reach the lookup: {cascade:?}"
    );
}

#[test]
fn recording_is_off_unless_asked_for() {
    let _shared = shared();
    // It costs something, and most evaluation has nothing to do with building a graph.
    assert!(!dependencies::is_recording());
    let (_rest, mut nodes) = parser::parse_document(DOC).expect("parse");
    resolver::resolve_document(&mut nodes);
    assert!(
        dependencies::take_recording().is_empty(),
        "a resolve recorded a graph without being asked to"
    );
}

#[test]
fn the_food_tracker_records_what_its_days_are_made_of() {
    let _shared = shared();
    // The document this was all for. The old graph found six dependents for a meal's weight and
    // not one of them was the day it belongs to.
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(here.join("../examples/weight_tracker/tracker_v2.os"))
        .expect("no tracker");
    let graph = graph_of(&source);

    assert!(!graph.is_empty(), "nothing was recorded at all");

    // A day's totals must depend on the meals inside that day. Found by looking rather than by
    // naming a path: what the materialised tree calls things is the resolver's business, and a
    // test that hard-codes it fails for the wrong reason when that changes.
    //
    // Any day rather than the first, which is no longer one of them: `History` keeps three days in
    // view and the first is the oldest. Naming it was the hard-coding this comment warns against.
    let day_totals: Vec<String> = graph
        .values()
        .into_iter()
        .filter(|v| v.contains("DayRecord__") && v.contains("totals/") && v.contains("calories"))
        .collect();
    assert!(
        !day_totals.is_empty(),
        "no day total was recorded at all; recorded values look like {:?}",
        graph.values().into_iter().take(3).collect::<Vec<_>>()
    );

    let reaches_the_meals = day_totals
        .iter()
        .any(|v| graph.reads(v).iter().any(|r| {
            r.contains("intake") || (r.contains('$') && graph.reads(r).iter().any(|r| r.contains("intake")))
        }));
    assert!(
        reaches_the_meals,
        "a day's calories do not depend on what was eaten: {:?}",
        day_totals
            .iter()
            .map(|v| (v, graph.reads(v)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_formula_is_recorded_under_its_node_and_a_short_key_whatever_its_length() {
    let _shared = shared();
    // A template's formula is on every node made from it, and its text in every key it was
    // recorded under was most of what a long formula cost the graph. The key tells it from the
    // node's other formulas; what it read is recorded as before, and a change still reaches it.
    let graph = graph_of(DOC);
    let keys: Vec<String> = graph.clone().into_reads().into_keys().filter(|k| k.contains('$')).collect();
    assert!(!keys.is_empty(), "no formula was recorded at all");
    for key in &keys {
        let (node, digest) = key.split_once('$').unwrap();
        assert!(!node.is_empty() && digest.len() == 16, "{key}");
        assert!(!digest.contains([' ', '*', '(']), "the formula's text is in its key: {key}");
    }
    let taxed: Vec<&String> = keys.iter().filter(|k| k.starts_with("shop/Lines/Line__1/taxed$")).collect();
    assert_eq!(taxed.len(), 1, "{keys:?}");
    assert!(depends_on(&graph, taxed[0], "shop/vat#_computed_value") || depends_on(&graph, taxed[0], "shop/vat"),
        "{:?}", graph.reads(taxed[0]));
    let cascade = graph.cascade(&["shop/vat#_computed_value".to_string()]);
    assert!(cascade.iter().any(|c| c == "shop/total#_computed_value"), "{cascade:?}");
}
