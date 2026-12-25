//! A document held for its text is current for the minute it says, and no other.
//!
//! The cache is shared by every thread, and two of them can open the same text at different
//! minutes - two tests pinned to different instants, or two requests either side of a minute
//! turning over. A document was held in one step and its minute said in the next, so one thread's
//! document could end up marked with the other's minute, and was handed out as current when it
//! was a minute or an hour old.

use crate::common::shared;
use overseer::app_api;
use overseer::document_cache;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::{OverseerNode, OverseerValue};

const TEXT: &str = "tab t (label=\"T\") {
    int out = $(millis_since_epoch(now()))
}
";

fn out(nodes: &[OverseerNode]) -> Option<i64> {
    for n in nodes {
        if n.name == "out" {
            return match n.parameters.get("_computed_value").or(n.parameters.get("value")) {
                Some(OverseerValue::Integer(i)) => Some(*i),
                Some(OverseerValue::Float(f)) => Some(*f as i64),
                _ => None,
            };
        }
        if let Some(found) = out(&n.children) {
            return Some(found);
        }
    }
    None
}

/// Opened by the test of the cache alone, so that no other test puts anything in its entry.
const HELD: &str = "tab held (label=\"Held\") {
    int out = $(millis_since_epoch(now()))
}
";

const THREADS: i64 = 8;
const ROUNDS: usize = 100;

/// The race itself, with nothing worked out between one visit to the cache and the next: the
/// threads are in it together all the time, where opens are mostly busy parsing and resolving.
#[test]
fn a_tree_never_comes_out_with_a_minute_it_was_not_put_in_with() {
    let _shared = shared();
    let trees: Vec<_> = (0..THREADS)
        .map(|t| {
            let when = chrono::DateTime::from_timestamp(1_786_000_000 + t * 60, 0).unwrap();
            FormulaEvaluator::set_time_override(Some(when));
            let nodes = app_api::load_document(HELD.to_string()).expect("load");
            FormulaEvaluator::set_time_override(None);
            assert_eq!(out(&nodes), Some(when.timestamp_millis()));
            (when.timestamp().div_euclid(60), nodes)
        })
        .collect();
    let start = std::sync::Arc::new(std::sync::Barrier::new(trees.len()));
    let threads: Vec<_> = trees
        .into_iter()
        .map(|(minute, nodes)| {
            let start = start.clone();
            std::thread::spawn(move || {
                start.wait();
                let mut marked = 0;
                for round in 0..ROUNDS {
                    if round % 2 == 0 {
                        document_cache::own_nodes(HELD, nodes.clone(), Some(minute));
                    } else {
                        document_cache::put_nodes(HELD, &nodes, Some(minute));
                    }
                    let held = if round % 4 >= 2 {
                        document_cache::take_nodes(HELD)
                    } else {
                        document_cache::copy_nodes(HELD)
                    };
                    // Nothing held, or no minute said, is no fault: another thread may have taken
                    // the tree, or another test let go of all that is held.
                    if let Some((tree, Some(said))) = held {
                        let worked_out_in = out(&tree).expect("a tree without its value").div_euclid(60_000);
                        assert_eq!(worked_out_in, said, "at round {round} a tree came out with another's minute");
                        marked += 1;
                    }
                }
                marked
            })
        })
        .collect();
    let marked: usize = threads.into_iter().map(|thread| thread.join().expect("a thread failed")).sum();
    let reads = THREADS as usize * ROUNDS;
    assert!(marked > reads / 10, "only {marked} of {reads} reads came out with a minute to check");
}

/// An open says the right minute of what it puts in the cache, and works out again what is held
/// from another. Two threads crossing inside the cache is the test above's to catch.
#[test]
fn every_thread_reads_its_own_minute() {
    let _shared = shared();
    let threads: Vec<_> = (0..8)
        .map(|t| {
            std::thread::spawn(move || {
                for round in 0..50 {
                    let minutes = (t * 7 + round / 10 % 3) as i64 * 60;
                    let when = chrono::DateTime::from_timestamp(1_786_000_000 + minutes, 0).unwrap();
                    FormulaEvaluator::set_time_override(Some(when));
                    let nodes = app_api::load_document(TEXT.to_string()).expect("load");
                    FormulaEvaluator::set_time_override(None);
                    assert_eq!(
                        out(&nodes),
                        Some(when.timestamp_millis()),
                        "thread {t} at round {round} was handed a document worked out at another minute"
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("a thread failed");
    }
}
