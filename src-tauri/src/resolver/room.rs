//! How many nodes one document makes from templates and brings in by mounts, and where it stops.
//!
//! A few lines can stand for any number of nodes: a grid in every cell of a grid, templates that
//! each hold several of the one before, or files that each mount the next several times. Each step
//! of that is within its own limit, and all of them together take the memory of the whole server.
//! So whatever copies a template or a mounted file asks here first whether the document has room
//! for the copies, and is refused before it makes any.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use crate::marks;
use crate::scoped::{put, put_value, Put, PutValue};
use crate::types::OverseerNode;

/// The most nodes a document makes from templates and brings in by mounts. Well past what a large
/// document comes to, and under a gigabyte at the highest moment of an open.
const MOST_MADE: usize = 200_000;

thread_local! {
    /// The nodes the document being worked out has made from templates and brought in so far.
    static MADE: Cell<usize> = const { Cell::new(0) };
    /// How many nodes the one being worked out stands inside.
    static INSIDE: Cell<usize> = const { Cell::new(0) };
    /// What mounts name that there was no room for, since anything was last given back: there is
    /// none for it still, which a document of thousands of mounts does not ask by walking it for each.
    static NO_ROOM_FOR: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static MOST: Cell<usize> = const { Cell::new(MOST_MADE) };
}

/// Has this thread stop at `most` nodes for as long as the guard lives: for a test, which then
/// goes past the limit with a small document.
pub fn make_at_most(most: usize) -> PutValue<usize> {
    put_value(&MOST, most)
}

/// Counts for a walk over `nodes`, beginning with what they already hold of these: a
/// document is worked out more than once, and what one time made the next one finds there.
pub(crate) fn counting(nodes: &[OverseerNode]) -> (PutValue<usize>, Put<HashSet<String>>) {
    (put_value(&MADE, made_in(nodes)), put(&NO_ROOM_FOR, HashSet::new()))
}

/// The nodes here that a template gave or a mount brought in. What a mount holds counts whole:
/// the file it came from was worked out with a count of its own, but the copy is this document's.
fn made_in(nodes: &[OverseerNode]) -> usize {
    nodes
        .iter()
        .map(|node| {
            let held = if node.node_type == "mount" { all_in(&node.children) } else { made_in(&node.children) };
            usize::from(node.parameters.contains_key(marks::TEMPLATE_NODE)) + held
        })
        .sum()
}

fn all_in(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|node| 1 + all_in(&node.children)).sum()
}

fn deep(node: &OverseerNode) -> usize {
    1 + node.children.iter().map(deep).max().unwrap_or(0)
}

/// Goes one node further in for as long as the guard lives.
pub(super) fn further_in() -> PutValue<usize> {
    put_value(&INSIDE, INSIDE.get() + 1)
}

/// Whether `node`, or a copy of it, may stand `inside` this many others - see `deep::NODES_DEEP`.
fn within_depth(node: &OverseerNode, inside: usize, what: &str) -> Result<(), String> {
    if inside + deep(node) > crate::deep::NODES_DEEP {
        return Err(format!("{} would stand inside too many others: at most {} may", what, crate::deep::NODES_DEEP));
    }
    Ok(())
}

/// Takes a node that is let go out of the count again, with all it holds.
pub(super) fn give_back(node: &OverseerNode) {
    MADE.set(MADE.get().saturating_sub(made_in(std::slice::from_ref(node))));
}

/// Has `mount` hold a copy of `embed`, which is what `source` names, in place of what it holds, as
/// far as the count goes, or says why it cannot. What it held is given back either way: a mount
/// that is refused holds nothing. The mount stands `inside` this many nodes.
pub(crate) fn take_for_mount(
    mount: &OverseerNode,
    source: &str,
    embed: Option<&OverseerNode>,
    inside: usize,
) -> Result<(), String> {
    if !mount.children.is_empty() {
        MADE.set(MADE.get().saturating_sub(all_in(&mount.children)));
        NO_ROOM_FOR.with(|refused| refused.borrow_mut().clear());
    }
    let Some(embed) = embed else { return Ok(()) };
    within_depth(embed, inside, &format!("mount '{}'", mount.name))?;
    let refused = NO_ROOM_FOR.with(|refused| refused.borrow().contains(source));
    let size = if refused { usize::MAX } else { all_in(std::slice::from_ref(embed)) };
    take_nodes(size, &format!("mount '{}'", mount.name)).inspect_err(|_| {
        NO_ROOM_FOR.with(|refused| refused.borrow_mut().insert(source.to_string()));
    })
}

/// Keeps what is made while the guard lives out of the count after it: for a copy that is worked
/// out only to make others from, and is let go. It stands in no other node.
pub(super) fn for_a_moment() -> (PutValue<usize>, PutValue<usize>) {
    (put_value(&MADE, MADE.get()), put_value(&INSIDE, 0))
}

/// Counts `copies` of `template`, or says why `what` cannot have them, with nothing counted.
pub(super) fn take(copies: usize, template: &OverseerNode, what: &str) -> Result<(), String> {
    if copies == 0 {
        return Ok(());
    }
    within_depth(template, INSIDE.get(), what)?;
    let size = all_in(std::slice::from_ref(template));
    take_nodes(copies.saturating_mul(size), what)
}

/// The same for this many nodes.
pub(super) fn take_nodes(nodes: usize, what: &str) -> Result<(), String> {
    let made = MADE.get().saturating_add(nodes);
    if nodes > 0 && made > MOST.get() {
        return Err(format!(
            "{} would take the document past {} nodes made from templates or brought in by mounts",
            what,
            MOST.get()
        ));
    }
    MADE.set(made);
    Ok(())
}
