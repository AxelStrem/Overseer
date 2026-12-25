//! Following the node a press was made on through the press, for the answer to say where it is.
//!
//! A press can give the entry its button is in another key, sort it elsewhere in its list, or take
//! it out - and another entry may then stand at the address the press was asked for. Neither that
//! address nor the path of names says which happened: the entries of a list without a key are
//! named by their places. So the node itself carries a mark while the actions run, and so does
//! what surrounds it.
//!
//! A value set at an address needs no mark, for it neither moves nor removes an entry. But it can
//! change the key in that address, so its node is followed through the settle the same way.

use crate::addressing::{effective_children, effective_roots, segments_for};
use crate::marks::PRESSED;
use crate::types::{OverseerNode, OverseerValue};

/// One step of the way to a node.
#[derive(Debug, Clone)]
struct Step {
    segment: String,
    /// For an entry of a list: how many entries stand before it, and how many after.
    among: Option<(usize, usize)>,
}

/// The way to a node as the actions left it, to be followed once the document has settled.
///
/// The settle can name an entry anew, by a key worked out from what was set or a place that moved
/// up. So an entry is found by its place in its list, and any other node by its name.
#[derive(Debug, Clone)]
pub struct Way(Vec<Step>);

/// Where a press left what it was made on, and what surrounds that. `None` for what it removed.
#[derive(Debug, Clone, Default)]
pub struct Left {
    pub pressed: Option<Way>,
    pub around: Option<Way>,
}

/// Marks the node at `address`, about to be pressed, and the one at `around`.
pub fn mark(nodes: &mut [OverseerNode], address: &str, around: &str) {
    // The surroundings first: for a node with nothing above it the two are one, and it counts as
    // the pressed one.
    for (address, pressed) in [(around, false), (address, true)] {
        let Some(at) = indices_of(nodes, address) else { continue };
        if let Some(node) = crate::addressing::node_at_indices_mut(nodes, &at) {
            node.parameters.insert(PRESSED, OverseerValue::Boolean(pressed));
        }
    }
}

/// Takes the marks off, and says where they were.
///
/// To be called whether or not the press went through: a refused one can leave the document held.
pub fn take_off(nodes: &mut [OverseerNode], address: &str, around: &str) -> Left {
    fn look(nodes: &mut [OverseerNode], trail: &mut Vec<usize>, found: &mut Vec<(bool, Vec<usize>)>) {
        for (index, node) in nodes.iter_mut().enumerate() {
            trail.push(index);
            if let Some(mark) = node.parameters.remove(PRESSED) {
                found.push((mark == OverseerValue::Boolean(true), trail.clone()));
            }
            look(&mut node.children, trail, found);
            trail.pop();
        }
    }
    let mut found = Vec::new();
    look(nodes, &mut Vec::new(), &mut found);
    let left = |pressed: bool| {
        found.iter().find(|(which, _)| *which == pressed).and_then(|(_, at)| way_to(nodes, at))
    };
    let pressed = left(true);
    let around = if address == around { pressed.clone() } else { left(false) };
    Left { pressed, around }
}

/// Takes the marks off a node that is not, or no longer, what was pressed: an entry copied from
/// one that was, or moved out of the list it was pressed in.
pub(crate) fn let_go(node: &mut OverseerNode) {
    if node.parameters.contains_key(PRESSED) {
        node.parameters.remove(PRESSED);
    }
    node.children.iter_mut().for_each(let_go);
}

/// The child indices that reach the node at an address.
fn indices_of(nodes: &[OverseerNode], address: &str) -> Option<Vec<usize>> {
    let mut at = Vec::new();
    let mut parent: Option<&OverseerNode> = None;
    let mut rest = address;
    loop {
        let children = parent.map_or_else(|| effective_roots(nodes), effective_children);
        let segments = segments_for(parent, &children);
        let (last, (path, node), after) = segments.iter().zip(&children).find_map(|(segment, child)| {
            let after = rest.strip_prefix(segment.as_str())?;
            match after.strip_prefix('/') {
                Some(after) => Some((false, child, after)),
                None => after.is_empty().then_some((true, child, after)),
            }
        })?;
        at.extend(path);
        if last {
            return Some(at);
        }
        parent = Some(node);
        rest = after;
    }
}

/// The way to the node these child indices reach.
pub(crate) fn way_to(nodes: &[OverseerNode], at: &[usize]) -> Option<Way> {
    let mut steps = Vec::new();
    let mut parent: Option<&OverseerNode> = None;
    let mut rest = at;
    while !rest.is_empty() {
        let children = parent.map_or_else(|| effective_roots(nodes), effective_children);
        let place = children.iter().position(|(path, _)| rest.starts_with(path))?;
        let (path, node) = &children[place];
        steps.push(Step {
            segment: crate::addressing::segment_of(parent, &children, place),
            among: parent
                .is_some_and(|parent| parent.node_type == "list")
                .then(|| (place, children.len() - place - 1)),
        });
        rest = &rest[path.len()..];
        parent = Some(node);
    }
    Some(Way(steps))
}

impl Way {
    /// The node this leads to, and its address now.
    pub fn follow<'a>(&self, nodes: &'a [OverseerNode]) -> Option<(String, &'a OverseerNode)> {
        let mut address = String::new();
        let mut parent: Option<&OverseerNode> = None;
        for step in &self.0 {
            let children = parent.map_or_else(|| effective_roots(nodes), effective_children);
            let mut segments = segments_for(parent, &children);
            let place = match step.among {
                Some((before, after)) if before + after + 1 == children.len() => before,
                // Read again from its text, a list can hold other entries than it did: only the
                // newest of its parts, which takes a key to find an entry among, or one more from
                // its template, and those stand first.
                Some((_, after)) if !step.segment.starts_with('[') => children.len().checked_sub(after + 1)?,
                _ => segments.iter().position(|segment| *segment == step.segment)?,
            };
            if !address.is_empty() {
                address.push('/');
            }
            address.push_str(&segments.swap_remove(place));
            parent = Some(children[place].1);
        }
        parent.map(|node| (address, node))
    }
}
