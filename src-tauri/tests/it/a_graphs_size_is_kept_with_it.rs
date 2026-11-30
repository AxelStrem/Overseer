//! What a graph occupies is kept with it rather than counted on every put into the cache.
//!
//! The cache measures an entry each time it is put back, and a press puts the graph back after
//! following it. So the graph is counted when it is made and again whenever it changes, and what
//! it keeps is the count.

use overseer::dependencies::Graph;
use std::collections::{HashMap, HashSet};

fn graph(reads: &[(&str, &[&str])]) -> Graph {
    Graph::from_stored(
        reads
            .iter()
            .map(|(value, sources)| (value.to_string(), sources.iter().map(|s| s.to_string()).collect()))
            .collect(),
    )
}

#[test]
fn a_graph_made_is_counted_exactly() {
    let g = graph(&[("t/total", &["t/list", "t/list/E__1/size"]), ("t/list/E__1/share", &["t/total"])]);
    assert_eq!(g.footprint(), g.measured());
    assert!(g.footprint() > 0);
}

#[test]
fn a_merge_keeps_it_at_the_count() {
    let mut g = graph(&[("t/total", &["t/list", "t/list/E__1/size"])]);
    g.merge(graph(&[("t/total", &["t/list/E__2/size"]), ("t/list/E__2/share", &["t/total"])]));
    g.merge(graph(&[("t/total", &["t/list/E__1/size"])]));
    assert_eq!(g.footprint(), g.measured());
}

#[test]
fn entries_followed_out_keep_it_at_the_count() {
    let mut g = graph(&[
        ("t/total", &["t/list", "t/list/E__1/size", "t/list/E__2/size", "t/list/E__9/size"]),
        ("t/list/E__9/share", &["t/total"]),
    ]);
    let gone: HashSet<String> = ["E__1".to_string()].into_iter().collect();
    let renamed: HashMap<String, String> =
        [("E__2", "E__1"), ("E__9", "E__10")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    g.follow_entries("t/list", &gone, &renamed);
    assert_eq!(g.footprint(), g.measured());
}
