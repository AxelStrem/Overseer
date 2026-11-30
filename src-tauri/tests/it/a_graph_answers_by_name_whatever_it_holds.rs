//! A graph keeps each path once and numbers its edges, but it is asked and answers in names: what
//! a value read, what reads a path, a merge, entries followed out or renamed, and the graph as it
//! is stored all come out as they would from a graph kept as text.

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

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn reached(g: &Graph, changed: &str) -> Vec<String> {
    sorted(g.cascade(&[changed.to_string()]))
}

#[test]
fn a_stored_graph_comes_back_as_it_was() {
    let g = graph(&[("t/total", &["t/list", "t/list/E__1/size"]), ("t/empty", &[])]);
    let stored = g.clone().into_reads();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored["t/empty"], HashSet::new());
    assert_eq!(Graph::from_stored(stored.clone()).into_reads(), stored);
    assert_eq!(sorted(g.values().into_iter().map(str::to_string).collect()), vec!["t/empty", "t/total"]);
}

#[test]
fn a_path_read_by_many_values_is_held_once() {
    let long = format!("t/{}", "a".repeat(400));
    let values: Vec<String> = (0..200).map(|i| format!("t/v{}", i)).collect();
    let read = [long.as_str()];
    let reads: Vec<(&str, &[&str])> = values.iter().map(|v| (v.as_str(), &read[..])).collect();
    let g = graph(&reads);
    assert_eq!(reached(&g, &long).len(), 200);
    assert!(g.footprint() < 200 * long.len(), "{} for a path of {} read 200 times", g.footprint(), long.len());
}

#[test]
fn a_merge_adds_what_the_newer_graph_read() {
    let mut g = graph(&[("t/c", &["t/flag", "t/b"])]);
    g.merge(graph(&[("t/c", &["t/flag", "t/x"]), ("t/d", &["t/c"])]));
    assert_eq!(sorted(g.reads("t/c")), vec!["t/b", "t/flag", "t/x"]);
    assert_eq!(reached(&g, "t/b"), vec!["t/c", "t/d"]);
    assert_eq!(reached(&g, "t/x"), vec!["t/c", "t/d"]);
    assert_eq!(g.len(), 2);
}

#[test]
fn an_entry_takes_the_name_another_gave_up_in_the_same_change() {
    let mut g = graph(&[
        ("t/total", &["t/list/E__1/size", "t/list/E__2/size"]),
        ("t/list/E__1/share", &["t/total"]),
        ("t/list/E__2/share", &["t/total", "t/list/E__2/size"]),
    ]);
    let gone: HashSet<String> = ["E__1".to_string()].into_iter().collect();
    let renamed: HashMap<String, String> = [("E__2".to_string(), "E__1".to_string())].into_iter().collect();
    g.follow_entries("t/list", &gone, &renamed);

    assert_eq!(g.reads("t/total"), vec!["t/list/E__1/size"]);
    assert_eq!(sorted(g.reads("t/list/E__1/share")), vec!["t/list/E__1/size", "t/total"]);
    assert!(g.reads("t/list/E__2/share").is_empty());
    assert_eq!(g.len(), 2);
    assert_eq!(reached(&g, "t/list/E__1/size"), vec!["t/list/E__1/share", "t/total"]);
    assert!(reached(&g, "t/list/E__2/size").is_empty());
    assert!(g.read_under("t/list/E__2").is_empty());
}

#[test]
fn what_read_every_entry_is_reached_from_one_and_moves_with_it() {
    let mut g = graph(&[("t/sum", &["t/meals/M__4/parts/*/kcal"])]);
    assert_eq!(reached(&g, "t/meals/M__4/parts/P__1/kcal"), vec!["t/sum"]);
    let renamed: HashMap<String, String> = [("M__4".to_string(), "M__3".to_string())].into_iter().collect();
    g.follow_entries("t/meals", &HashSet::new(), &renamed);
    assert_eq!(reached(&g, "t/meals/M__3/parts/P__1/kcal"), vec!["t/sum"]);
    assert!(reached(&g, "t/meals/M__4/parts/P__1/kcal").is_empty());
}
