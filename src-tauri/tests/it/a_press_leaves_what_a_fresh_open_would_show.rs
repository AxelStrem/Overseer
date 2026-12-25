//! Whatever is pressed or written, the page's document with the answer applied to it is the
//! document a fresh open of the new text gives, and one undo puts back every file's exact bytes.
//!
//! Tried on every document that ships, with presses, writes and drags picked at random from a fixed seed:
//! each of these documents has buttons no test of its own presses, in orders nobody thought of. A
//! failure names the document, what was done and what differs, and is the same on every run.

use crate::common::{serial, shipped_documents};
use overseer::docmgr::manager::DocumentManager;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::*;
use overseer::{addressing, app_api, delta};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const STEPS: usize = 6;

/// The shipped documents are dealt out among this many tests, which can run side by side.
const HANDS: usize = 8;

/// The hand a document is dealt to, by the letters of its name: one more document changes what is
/// tried in its own hand and no other.
fn hand_of(document: &Path) -> usize {
    let name = document.file_name().unwrap().to_string_lossy();
    name.bytes().map(usize::from).sum::<usize>() % HANDS
}

/// The same numbers on every run and every machine.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

fn is(node: &OverseerNode, parameter: &str, wanted: bool) -> bool {
    node.parameters.get(parameter) == Some(&OverseerValue::Boolean(wanted))
}

/// Not drawn, and so not worked out unless something else needed it: a page that has just stepped
/// away from a day may hold more of it than one that never showed it.
fn undrawn(node: &OverseerNode) -> bool {
    is(node, "_out_of_view", true) || is(node, "_in_view", false) || node.parameters.contains_key("_not_worked_out")
}

/// Where a document keeps its templates: what a template's own fields come to is shown nowhere.
fn holds_templates(node: &OverseerNode) -> bool {
    is(node, "hidden", true) && addressing::is_wrapper(node)
}

fn handles(node: &OverseerNode, event: &str) -> bool {
    node.children.iter().any(|c| c.node_type == "on" && c.name == event)
}

/// What a page shows of a value: a date is its text, whichever kind it is held as.
fn plain(node: &OverseerNode) -> String {
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s)) => format!("{:?}", s),
        Some(other) => format!("{:?}", other),
        None => String::new(),
    }
}

fn differences(fresh: &[OverseerNode], held: &[OverseerNode], at: &str, out: &mut Vec<String>) {
    let names = |nodes: &[OverseerNode]| nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
    if names(fresh) != names(held) {
        out.push(format!("{} holds {:?}, and afresh {:?}", at, names(held), names(fresh)));
        return;
    }
    for (a, b) in fresh.iter().zip(held) {
        if (undrawn(a) && undrawn(b)) || (holds_templates(a) && holds_templates(b)) {
            continue;
        }
        let at = format!("{}/{}", at, a.name);
        if a.node_type != b.node_type {
            out.push(format!("{} is a {}, and afresh a {}", at, b.node_type, a.node_type));
        }
        if plain(a) != plain(b) {
            out.push(format!("{} says {}, and afresh {}", at, plain(b), plain(a)));
        }
        differences(&a.children, &b.children, &at, out);
    }
}

/// What a person could do to the document as it is drawn: press a node, give a field another value
/// of its kind, or drag an entry of a list - one of those named here - to another place in it.
#[derive(Default)]
struct CouldDo {
    presses: Vec<String>,
    writes: Vec<(String, OverseerValue)>,
    lists: Vec<String>,
}

fn could_do(nodes: &[OverseerNode]) -> CouldDo {
    let places = delta::index_paths(nodes);
    let drawn = |address: &str| {
        let Some(path) = places.get(address) else { return false };
        // A context, `(me)/name`, is said about the document and is no part of it.
        if address.split('/').any(|step| step.starts_with('(')) {
            return false;
        }
        let mut level = nodes;
        path.iter().all(|&step| {
            let node = &level[step];
            level = &node.children;
            !is(node, "hidden", true) && !undrawn(node)
        })
    };
    let mut could = CouldDo::default();
    addressing::walk_drawn(nodes, &mut |address, node| {
        let another = match (node.node_type.as_str(), node.parameters.get("value")) {
            ("int", Some(OverseerValue::Integer(n))) => Some(OverseerValue::Integer(n + 1)),
            ("float", Some(OverseerValue::Float(n))) => Some(OverseerValue::Float(n + 0.5)),
            ("bool", Some(OverseerValue::Boolean(b))) => Some(OverseerValue::Boolean(!b)),
            ("string" | "text", Some(OverseerValue::String(s))) => Some(OverseerValue::String(format!("{} \"x\"", s))),
            _ => None,
        };
        let dragged = node.node_type == "list" && node.parameters.contains_key("movable") && node.children.len() > 1;
        if (another.is_some() || dragged || handles(node, "click")) && drawn(address) {
            if handles(node, "click") {
                could.presses.push(address.to_string());
            }
            if dragged {
                could.lists.push(address.to_string());
            }
            could.writes.extend(another.map(|value| (address.to_string(), value)));
        }
    });
    could
}

/// Every file of a folder but what the server keeps for itself.
fn files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
            if path.is_file() {
                found.insert(path.clone(), std::fs::read(&path).unwrap());
            } else if path.file_name().is_some_and(|n| n != ".undo") {
                folders.push(path);
            }
        }
    }
    found
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for path in std::fs::read_dir(from).unwrap().flatten().map(|e| e.path()) {
        let into = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &into);
        } else {
            std::fs::copy(&path, &into).unwrap();
        }
    }
}

#[derive(Default)]
pub struct Tried {
    pub done: usize,
    pub dragged: usize,
    pub undone: usize,
    pub wrong: Vec<String>,
}

pub fn try_out(file: &Path, folder: &Path, named: &str, dice: &mut Dice, tried: &mut Tried) {
    let path = file.to_string_lossy().into_owned();
    let read = || std::fs::read_to_string(file).unwrap();
    let afresh = |text: &str| {
        app_api::forget_baseline();
        app_api::load_document(text.to_string())
    };
    overseer::viewstate::forget_all();
    let mut shows = read();
    let Ok(mut held) = afresh(&shows) else { return };
    for _ in 0..STEPS {
        let CouldDo { presses, writes, lists } = could_do(&held);
        let drag = !lists.is_empty() && dice.roll(4) == 0;
        let write = !writes.is_empty() && (presses.is_empty() || dice.roll(3) == 0);
        let before = files(folder);
        let (what, answer) = if drag {
            let address = lists[dice.roll(lists.len())].clone();
            let (Some(list), Some(at)) = (addressing::find(&held, &address), addressing::name_path(&held, &address)) else {
                tried.wrong.push(format!("{}: nothing is found at {}, which is drawn", named, address));
                continue;
            };
            let entry = |i: usize| [at.clone(), vec![list.children[i].name.to_string()]].concat();
            let from = entry(dice.roll(list.children.len()));
            let before = Some(dice.roll(list.children.len() + 1)).filter(|&i| i < list.children.len()).map(entry);
            let what = format!("drag {} before {:?}", from.join("/"), before);
            let _showing = app_api::describing_for(Some(app_api::version_of(&shows)));
            (what, app_api::move_entry_at(&path, named, from, at.clone(), before, None, "page"))
        } else if write {
            let (address, value) = writes[dice.roll(writes.len())].clone();
            let Some(node_path) = addressing::name_path(&held, &address) else {
                tried.wrong.push(format!("{}: nothing is found at {}, which is drawn", named, address));
                continue;
            };
            let changes = addressing::find(&held, &address).is_some_and(|node| handles(node, "change"));
            let one: app_api::ValueWrite =
                serde_json::from_value(serde_json::json!({ "node_path": node_path, "value": value })).unwrap();
            let _showing = app_api::describing_for(Some(app_api::version_of(&shows)));
            let answer = if changes {
                app_api::run_event_at(&path, named, node_path, "change".into(), "page", vec![], vec![one])
            } else {
                app_api::write_values_at(&path, named, vec![one], "page")
            };
            (format!("{} = {:?}", address, value), answer)
        } else if !presses.is_empty() {
            let address = presses[dice.roll(presses.len())].clone();
            let Some(node_path) = addressing::name_path(&held, &address) else {
                tried.wrong.push(format!("{}: nothing is found at {}, which is drawn", named, address));
                continue;
            };
            let _showing = app_api::describing_for(Some(app_api::version_of(&shows)));
            let answer = app_api::run_event_at(&path, named, node_path, "click".into(), "page", vec![], vec![]);
            (format!("press {}", address), answer)
        } else {
            return;
        };
        let Ok(answer) = answer else {
            if files(folder) != before {
                tried.wrong.push(format!("{}: {}: refused, and wrote all the same", named, what));
            }
            continue;
        };
        tried.done += 1;
        tried.dragged += usize::from(drag);
        shows = answer.text;
        match (answer.changes, answer.nodes) {
            (Some(changes), _) => delta::apply(&mut held, changes),
            (None, Some(nodes)) => held = nodes,
            (None, None) => panic!("an answer with neither changes nor a document"),
        }
        let fresh = afresh(&shows).expect("what was written reads back");
        let mut differ = Vec::new();
        differences(&fresh, &held, "", &mut differ);
        if !differ.is_empty() {
            differ.truncate(3);
            tried.wrong.push(format!("{}: {}:\n    {}", named, what, differ.join("\n    ")));
        }
        held = fresh;

        if files(folder) != before && dice.roll(2) == 0 {
            tried.undone += 1;
            let left_alone = app_api::undo_document(&path).expect("a step to take back").1;
            if files(folder) != before || !left_alone.is_empty() {
                tried.wrong.push(format!("{}: {}: one undo did not put every file back", named, what));
            }
            overseer::viewstate::forget_all();
            shows = read();
            held = afresh(&shows).expect("open");
        }
    }
}

/// Tries every document of one hand, with dice of its own. `drags` is the fewest drags there must
/// have been: only some hands have a document with a list to drag in.
fn presses_writes_and_drags_at_random(hand: usize, seed: u64, drags: usize) {
    let _serial = serial();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let root = std::env::temp_dir().join(format!("overseer_random_{}_{}", hand, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for folder in ["examples", "library"] {
        copy(&repo.join(folder), &root.join(folder));
    }
    FormulaEvaluator::set_time_override(Some("2026-08-12T12:00:00Z".parse().unwrap()));
    let mut tried = Tried::default();
    let mut dice = Dice(seed);
    for document in shipped_documents().into_iter().filter(|document| hand_of(document) == hand) {
        let within = document.canonicalize().unwrap().strip_prefix(&repo).unwrap().to_path_buf();
        let file = root.join(&within);
        let folder = file.parent().unwrap().to_path_buf();
        DocumentManager::with_document_file(Some(file.clone()), || {
            try_out(&file, &folder, &within.to_string_lossy(), &mut dice, &mut tried)
        });
    }
    FormulaEvaluator::set_time_override(None);
    let _ = std::fs::remove_dir_all(&root);
    assert!(tried.wrong.is_empty(), "{} wrong of {}:\n{}", tried.wrong.len(), tried.done, tried.wrong.join("\n"));
    // No number is a target: they say the documents were really pressed, dragged in, and undone.
    let Tried { done, dragged, undone, .. } = tried;
    assert!(done > 15 && dragged >= drags && undone > 3, "{done} done, {dragged} of them drags, {undone} undone");
}

#[test]
fn presses_writes_and_drags_at_random_in_the_first_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(0, 6_000_018, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_second_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(1, 3_000_009, 2);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_third_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(2, 6_000_018, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_fourth_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(3, 6_000_018, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_fifth_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(4, 5_000_015, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_sixth_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(5, 2_000_006, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_seventh_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(6, 3_000_009, 0);
}

#[test]
fn presses_writes_and_drags_at_random_in_the_eighth_hand_leave_what_a_fresh_open_shows_and_can_be_undone() {
    presses_writes_and_drags_at_random(7, 3_000_009, 2);
}
