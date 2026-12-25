//! `delta::diff` walks both documents together. This file keeps the earlier version as a
//! reference, which matched every node by its address through maps of both whole documents. For
//! any two trees the two must describe the same changes in the same order: the page applies them
//! in that order, and a walk that skipped something would leave the page showing what is no longer
//! there.

use crate::common::{serial, shared};
use overseer::addressing;
use overseer::app_api;
use overseer::delta::{self, DocumentChange, Entry};
use overseer::docmgr::manager::DocumentManager;
use overseer::types::*;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

mod reference {
    use super::*;

    fn join(prefix: &str, segment: &str) -> String {
        if prefix.is_empty() {
            segment.to_string()
        } else {
            format!("{}/{}", prefix, segment)
        }
    }

    fn index_paths(nodes: &[OverseerNode]) -> HashMap<String, Vec<usize>> {
        fn go(
            parent: Option<&OverseerNode>,
            children: &[(Vec<usize>, &OverseerNode)],
            prefix: &str,
            path: &[usize],
            out: &mut HashMap<String, Vec<usize>>,
        ) {
            for (segment, (relative, node)) in addressing::segments_for(parent, children).iter().zip(children) {
                let address = join(prefix, segment);
                let mut here = path.to_vec();
                here.extend(relative.iter().copied());
                out.insert(address.clone(), here.clone());
                go(Some(node), &addressing::drawn_children(node), &address, &here, out);
            }
        }
        let mut out = HashMap::new();
        go(None, &addressing::drawn_roots(nodes), "", &[], &mut out);
        out
    }

    struct Walk<'a> {
        seen: &'a mut HashSet<String>,
        changes: &'a mut Vec<DocumentChange>,
        left_out: &'a mut Vec<String>,
    }

    pub fn diff(before: &[OverseerNode], after: &[OverseerNode]) -> Vec<DocumentChange> {
        let mut previous: HashMap<String, &OverseerNode> = HashMap::new();
        addressing::walk_drawn(before, &mut |address, node| {
            previous.insert(address.to_string(), node);
        });
        let previous_paths = index_paths(before);

        let mut changes = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut left_out: Vec<String> = Vec::new();
        compare_wrappers(
            before,
            after,
            "",
            &[],
            &mut Walk { seen: &mut seen, changes: &mut changes, left_out: &mut left_out },
        );
        compare(
            None,
            &addressing::drawn_roots(after),
            "",
            &[],
            &previous,
            &mut Walk { seen: &mut seen, changes: &mut changes, left_out: &mut left_out },
        );
        let replaced: Vec<&str> = changes
            .iter()
            .filter(|c| matches!(c, DocumentChange::Subtree { .. }))
            .map(|c| c.address())
            .collect();
        let mut gone: Vec<&String> = previous
            .keys()
            .filter(|address| !seen.contains(*address))
            .filter(|address| !replaced.iter().any(|parent| address.starts_with(&format!("{}/", parent))))
            .filter(|address| {
                !left_out
                    .iter()
                    .any(|entry| *address == entry || address.starts_with(&format!("{}/", entry)))
            })
            .collect();
        gone.sort();
        for address in gone {
            let Some(path) = previous_paths.get(address) else {
                continue;
            };
            changes.push(DocumentChange::Removed { address: address.clone(), path: path.clone() });
        }
        changes
    }

    fn compare(
        parent: Option<&OverseerNode>,
        children: &[(Vec<usize>, &OverseerNode)],
        prefix: &str,
        path: &[usize],
        previous: &HashMap<String, &OverseerNode>,
        walk: &mut Walk,
    ) {
        let segments = addressing::segments_for(parent, children);
        for (segment, (relative, node)) in segments.iter().zip(children) {
            let mut here = path.to_vec();
            here.extend(relative.iter().copied());
            compare_one(join(prefix, segment), here, node, previous, walk);
        }
    }

    fn compare_one(
        address: String,
        here: Vec<usize>,
        node: &OverseerNode,
        previous: &HashMap<String, &OverseerNode>,
        walk: &mut Walk,
    ) {
        walk.seen.insert(address.clone());
        let Some(was) = previous.get(&address) else {
            walk.changes.push(DocumentChange::Subtree { address, path: here, node: node.clone() });
            return;
        };
        // An entry a window leaves out, on either side, is never described inside: the page holds
        // it cut down to its own fields. It goes whole when anything in it differs.
        if overseer::resolver::out_of_view(was) || overseer::resolver::out_of_view(node) {
            if !same(was, node) {
                walk.changes.push(DocumentChange::Subtree { address: address.clone(), path: here, node: node.clone() });
            }
            walk.left_out.push(address);
            return;
        }
        let before_children = addressing::drawn_child_segments(was);
        let after_children = addressing::drawn_child_segments(node);
        if repeats(&before_children) || repeats(&after_children) {
            walk.changes.push(DocumentChange::Subtree { address, path: here, node: node.clone() });
            return;
        }
        if before_children != after_children {
            if let Some((entries, kept, left_out)) = entries_of(was, node, &before_children, &after_children) {
                if was.parameters != node.parameters {
                    walk.changes.push(DocumentChange::Parameters {
                        address: address.clone(),
                        path: here.clone(),
                        parameters: node.parameters.clone(),
                    });
                }
                walk.changes.push(DocumentChange::Entries { address: address.clone(), path: here.clone(), entries });
                walk.left_out.extend(left_out.iter().map(|segment| join(&address, segment)));
                for at in kept {
                    let mut inside = here.clone();
                    inside.push(at);
                    compare_one(join(&address, &after_children[at]), inside, &node.children[at], previous, walk);
                }
                return;
            }
            walk.changes.push(DocumentChange::Subtree { address, path: here, node: node.clone() });
            return;
        }
        if was.parameters != node.parameters {
            walk.changes.push(DocumentChange::Parameters {
                address: address.clone(),
                path: here.clone(),
                parameters: node.parameters.clone(),
            });
        }
        compare_wrappers(&was.children, &node.children, &address, &here, walk);
        compare(Some(node), &addressing::drawn_children(node), &address, &here, previous, walk);
    }

    fn compare_wrappers(
        before: &[OverseerNode],
        after: &[OverseerNode],
        address: &str,
        here: &[usize],
        walk: &mut Walk,
    ) {
        for (index, node) in after.iter().enumerate() {
            if !addressing::is_wrapper(node) {
                continue;
            }
            let Some(was) = before.get(index).filter(|w| addressing::is_wrapper(w)) else {
                continue;
            };
            let mut at = here.to_vec();
            at.push(index);
            if was.parameters != node.parameters {
                walk.changes.push(DocumentChange::Parameters {
                    address: address.to_string(),
                    path: at.clone(),
                    parameters: node.parameters.clone(),
                });
            }
            compare_wrappers(&was.children, &node.children, address, &at, walk);
        }
    }

    fn same(a: &OverseerNode, b: &OverseerNode) -> bool {
        a.node_type == b.node_type
            && a.name == b.name
            && a.is_hierarchy_transparent == b.is_hierarchy_transparent
            && a.parameters == b.parameters
            && a.children.len() == b.children.len()
            && a.children.iter().zip(&b.children).all(|(a, b)| same(a, b))
    }

    fn repeats(segments: &[String]) -> bool {
        let mut seen = HashSet::with_capacity(segments.len());
        segments.iter().any(|s| !seen.insert(s.as_str()))
    }

    fn entries_of(
        was: &OverseerNode,
        node: &OverseerNode,
        before: &[String],
        after: &[String],
    ) -> Option<(Vec<Entry>, Vec<usize>, Vec<String>)> {
        let plain = |n: &OverseerNode| !n.children.iter().any(addressing::is_wrapper);
        if !plain(was) || !plain(node) || before.len() != was.children.len() || after.len() != node.children.len() {
            return None;
        }
        let stood: HashMap<&str, usize> = before.iter().enumerate().map(|(at, s)| (s.as_str(), at)).collect();
        let mut entries = Vec::with_capacity(after.len());
        let mut kept = Vec::new();
        let mut taken: HashSet<usize> = HashSet::new();
        for (at, segment) in after.iter().enumerate() {
            match stood.get(segment.as_str()) {
                Some(&from) => {
                    taken.insert(from);
                    kept.push(at);
                    entries.push(Entry::Kept { kept: from, name: node.children[at].name.to_string() });
                }
                None => entries.push(Entry::New { node: node.children[at].clone() }),
            }
        }
        if kept.is_empty() {
            return None;
        }
        let left_out = before
            .iter()
            .enumerate()
            .filter(|(at, _)| !taken.contains(at))
            .map(|(_, segment)| segment.clone())
            .collect();
        Some((entries, kept, left_out))
    }
}

/// A small generator that gives the same sequence every run, so a failure can be found again.
struct Steps(u64);

impl Steps {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % below.max(1)
    }
}

fn every_place(nodes: &[OverseerNode]) -> Vec<Vec<usize>> {
    fn go(nodes: &[OverseerNode], path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (i, node) in nodes.iter().enumerate() {
            path.push(i);
            out.push(path.clone());
            go(&node.children, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    go(nodes, &mut Vec::new(), &mut out);
    out
}

fn siblings<'a>(nodes: &'a mut Vec<OverseerNode>, place: &[usize]) -> &'a mut Vec<OverseerNode> {
    let mut list = nodes;
    for at in &place[..place.len() - 1] {
        list = &mut list[*at].children;
    }
    list
}

/// One change to a tree of the kind a press or a settle makes, at one place: a value worked out
/// differently, a node gone, one more beside it, two swapped, one renamed, a key moved.
fn change_at(nodes: &mut Vec<OverseerNode>, place: &[usize], kind: usize) {
    let at = *place.last().unwrap();
    let list = siblings(nodes, place);
    match kind {
        0 => {
            list[at].parameters.insert("value".to_string(), OverseerValue::String("changed".to_string()));
        }
        1 => {
            list.remove(at);
        }
        2 => {
            let copy = list[at].clone();
            list.insert(at + 1, copy);
        }
        3 => {
            if at + 1 < list.len() {
                list.swap(at, at + 1);
            } else if at > 0 {
                list.swap(at, at - 1);
            }
        }
        4 => {
            list[at].name = format!("{}_renamed", list[at].name).into();
        }
        5 => {
            let mut fresh = list[at].clone();
            fresh.name = format!("{}_new", fresh.name).into();
            fresh.parameters.insert("value".to_string(), OverseerValue::String("new".to_string()));
            list.insert(at, fresh);
        }
        _ => {
            // A style handed down, as an item's colour reaches the wrappers inside it.
            list[at].parameters.insert("color".to_string(), OverseerValue::String("red".to_string()));
        }
    }
}

const KINDS: usize = 7;

fn the_same(label: &str, before: &[OverseerNode], after: &[OverseerNode]) {
    let expected = reference::diff(before, after);
    let found = delta::diff(before, after);
    assert!(
        found == expected,
        "{}: the walk described {} changes where matching by address described {}.\nfound:    {:?}\nexpected: {:?}",
        label,
        found.len(),
        expected.len(),
        found.iter().map(|c| (c.address().to_string(), c.path().to_vec())).collect::<Vec<_>>(),
        expected.iter().map(|c| (c.address().to_string(), c.path().to_vec())).collect::<Vec<_>>(),
    );
}

/// The roots, every way: they are few among thousands of places, and the one level where a node
/// can go without its parent being reported.
fn roots_changed_every_way(label: &str, nodes: &[OverseerNode]) {
    the_same(&format!("{} unchanged", label), nodes, nodes);
    for root in 0..nodes.len() {
        for kind in 0..KINDS {
            let mut after = nodes.to_vec();
            change_at(&mut after, &[root], kind);
            the_same(&format!("{} root {} kind {}", label, root, kind), nodes, &after);
            the_same(&format!("{} root {} kind {} undone", label, root, kind), &after, nodes);
        }
    }
}

/// Changes at places picked at random. The rounds before `rounds` are made too and not compared,
/// so a round is the same change whichever test it falls in.
fn places_changed_at_random(label: &str, nodes: &[OverseerNode], seed: u64, rounds: Range<usize>) {
    let places = every_place(nodes);
    let mut steps = Steps(seed);
    for round in 0..rounds.end {
        let mut after = nodes.to_vec();
        // One change most of the time, several now and then, as a press with several actions.
        let count = 1 + if steps.next(4) == 0 { steps.next(4) } else { 0 };
        let mut what = Vec::new();
        for _ in 0..count {
            let place = if what.is_empty() {
                places[steps.next(places.len())].clone()
            } else {
                let places_now = every_place(&after);
                places_now[steps.next(places_now.len())].clone()
            };
            let kind = steps.next(KINDS);
            change_at(&mut after, &place, kind);
            what.push((place, kind));
        }
        if round < rounds.start {
            continue;
        }
        the_same(&format!("{} round {} {:?}", label, round, what), nodes, &after);
        // And the other way, so whatever was added is what is taken away.
        the_same(&format!("{} round {} {:?} undone", label, round, what), &after, nodes);
    }
}

fn opened(relative: &str) -> Vec<OverseerNode> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(relative);
    let text = std::fs::read_to_string(&p).unwrap();
    DocumentManager::with_document_file(Some(p), || app_api::load_document(text).unwrap())
}

/// Every round of the changes made to one document.
const ROUNDS: usize = 120;

fn a_change_anywhere_in(document: &str, seed: u64) {
    let _shared = shared();
    let nodes = opened(document);
    roots_changed_every_way(document, &nodes);
    places_changed_at_random(document, &nodes, seed, 0..ROUNDS);
}

// Matching by address is slow on this one and the next, so each is in parts that can run side by
// side.
mod the_projects_example {
    use super::*;

    const DOCUMENT: &str = "examples/projects/project.os";

    #[test]
    fn a_changed_root_is_described_as_matching_by_address_described_it() {
        let _shared = shared();
        roots_changed_every_way(DOCUMENT, &opened(DOCUMENT));
    }

    #[test]
    fn the_first_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 1, 0..ROUNDS / 3);
    }

    #[test]
    fn the_next_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 1, ROUNDS / 3..ROUNDS * 2 / 3);
    }

    #[test]
    fn the_last_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 1, ROUNDS * 2 / 3..ROUNDS);
    }
}

mod the_project_template {
    use super::*;

    const DOCUMENT: &str = "library/projects/project_template.os";

    #[test]
    fn a_changed_root_is_described_as_matching_by_address_described_it() {
        let _shared = shared();
        roots_changed_every_way(DOCUMENT, &opened(DOCUMENT));
    }

    #[test]
    fn the_first_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 5, 0..ROUNDS / 3);
    }

    #[test]
    fn the_next_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 5, ROUNDS / 3..ROUNDS * 2 / 3);
    }

    #[test]
    fn the_last_changes_anywhere_are_described_as_matching_by_address_described_them() {
        let _shared = shared();
        places_changed_at_random(DOCUMENT, &opened(DOCUMENT), 5, ROUNDS * 2 / 3..ROUNDS);
    }
}

#[test]
fn a_change_anywhere_in_the_tasks_example_is_described_as_matching_by_address_described_it() {
    a_change_anywhere_in("examples/tasks/tasks.os", 2);
}

#[test]
fn a_change_anywhere_in_the_weight_tracker_is_described_as_matching_by_address_described_it() {
    a_change_anywhere_in("examples/weight_tracker/tracker_v2.os", 3);
}

#[test]
fn a_change_anywhere_in_the_exercise_tracker_is_described_as_matching_by_address_described_it() {
    a_change_anywhere_in("examples/exercise_tracker/exercise.os", 4);
}

#[test]
fn an_edit_worked_out_by_the_graph_is_described_as_matching_by_address_described_it() {
    let _serial = serial();
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/exercise_tracker/exercise.os");
    DocumentManager::set_current_document(Some(p.to_string_lossy().as_ref()));
    let text = std::fs::read_to_string(&p).unwrap();
    let before = app_api::load_document(text.clone()).unwrap();
    let field = "exercise_tracker/Exercises/Exercise__1/plates/p4";
    let mut m = HashMap::new();
    m.insert(field.to_string(), OverseerValue::Integer(3));
    let after = app_api::resolve_selective(text, vec![field.to_string()], Some(m)).unwrap();
    DocumentManager::set_current_document(None);
    assert!(!delta::diff(&before, &after).is_empty(), "the edit changed nothing");
    the_same("an edit", &before, &after);
}

const ROWS: &str = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Row (layout="vertical") {
            string id = ""
            int qty = 0
        }
    }
    list Rows (entry=<Row>, key="id", sort-by="qty") {
        - {
            - id = "a"
            - qty = 1
        }
        - {
            - id = "b"
            - qty = 2
        }
        - {
            - id = "c"
            - qty = 3
        }
    }
    list Plain (entry=<Row>) {
        - {
            - id = "x"
        }
        - {
            - id = "y"
        }
    }
}
"#;

#[test]
fn a_list_whose_entries_came_went_or_moved_is_described_as_matching_by_address_described_it() {
    let _serial = serial();
    DocumentManager::set_current_document(None);
    let before = app_api::load_document(ROWS.to_string()).unwrap();
    let variants = [
        ("a key repeated", ROWS.replace("- id = \"b\"", "- id = \"a\"")),
        ("an entry gone", ROWS.replace("        - {\n            - id = \"b\"\n            - qty = 2\n        }\n", "")),
        ("sorted the other way", ROWS.replace("- qty = 1", "- qty = 9")),
        ("an entry added", ROWS.replace("            - id = \"y\"\n        }\n", "            - id = \"y\"\n        }\n        - {\n            - id = \"z\"\n        }\n")),
        ("a plain entry gone", ROWS.replace("        - {\n            - id = \"x\"\n        }\n", "")),
        ("a key changed", ROWS.replace("- id = \"c\"", "- id = \"d\"")),
        ("a list gone", ROWS.replace("    list Plain (entry=<Row>) {\n        - {\n            - id = \"x\"\n        }\n        - {\n            - id = \"y\"\n        }\n    }\n", "")),
    ];
    for (label, text) in variants {
        let after = app_api::load_document(text).unwrap();
        the_same(label, &before, &after);
        the_same(&format!("{} undone", label), &after, &before);
    }
}

