//! How many nodes one document makes from templates, and where it stops.
//!
//! A few lines can stand for any number of nodes: a grid in every cell of a grid, or templates
//! that each hold several of the one before. Each step of that is within its own limit, and all
//! of them together take the memory of the whole server. So whatever copies a template asks here
//! first whether the document has room for the copies, and is refused before it makes any.

use std::cell::Cell;

use crate::marks;
use crate::scoped::{put_value, PutValue};
use crate::types::OverseerNode;

/// The most nodes a document makes from templates. Well past what a large document comes to, and
/// under a gigabyte at the highest moment of an open.
const MOST_MADE: usize = 200_000;

thread_local! {
    /// The nodes the document being worked out has made from templates so far.
    static MADE: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(MOST_MADE) };
}

/// Has this thread stop at `most` nodes for as long as the guard lives: for a test, which then
/// goes past the limit with a small document.
pub fn make_at_most(most: usize) -> PutValue<usize> {
    put_value(&MOST, most)
}

/// Counts for a walk over `nodes`, beginning with what they already hold from templates: a
/// document is worked out more than once, and what one time made the next one finds there.
pub(super) fn counting(nodes: &[OverseerNode]) -> PutValue<usize> {
    put_value(&MADE, made_in(nodes))
}

/// The nodes here that a template gave. A document a mount brought in is worked out by itself,
/// with a count of its own.
fn made_in(nodes: &[OverseerNode]) -> usize {
    nodes
        .iter()
        .filter(|node| node.node_type != "mount")
        .map(|node| usize::from(node.parameters.contains_key(marks::TEMPLATE_NODE)) + made_in(&node.children))
        .sum()
}

/// Takes a node that is let go out of the count again, with all it holds.
pub(super) fn give_back(node: &OverseerNode) {
    MADE.set(MADE.get().saturating_sub(made_in(std::slice::from_ref(node))));
}

/// Keeps what is made while the guard lives out of the count after it: for a copy that is worked
/// out only to make others from, and is let go.
pub(super) fn for_a_moment() -> PutValue<usize> {
    put_value(&MADE, MADE.get())
}

/// Counts `copies` of `template`, or says why `what` cannot have them, with nothing counted.
pub(super) fn take(copies: usize, template: &OverseerNode, what: &str) -> Result<(), String> {
    fn size(node: &OverseerNode) -> usize {
        1 + node.children.iter().map(size).sum::<usize>()
    }
    take_nodes(copies.saturating_mul(if copies == 0 { 0 } else { size(template) }), what)
}

/// The same for this many nodes.
pub(super) fn take_nodes(nodes: usize, what: &str) -> Result<(), String> {
    let made = MADE.get().saturating_add(nodes);
    if nodes > 0 && made > MOST.get() {
        return Err(format!(
            "{} would take the document past {} nodes made from templates",
            what,
            MOST.get()
        ));
    }
    MADE.set(made);
    Ok(())
}
