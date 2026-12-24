//! How deep a document may go, and the stack to go there.
//!
//! A stack that runs out ends the whole process, and with it every document the server holds. How
//! deep the work goes is up to the document: blocks in blocks, brackets in brackets, a balance that
//! reads the one of the entry after it down a list of thousands. What is nested on purpose has a
//! limit, said where it is met. What is only long, as such a chain is, has none: it is given more
//! stack as it needs it.

/// How many blocks may stand one inside another. What is deeper is not read, and stays in the file.
pub const BLOCKS_DEEP: usize = 200;

/// How many nodes may stand one inside another, those made from templates or brought in by mounts
/// too. What would go deeper is not made.
pub const NODES_DEEP: usize = 2 * BLOCKS_DEEP;

/// How many brackets, calls and lambdas of a formula may stand one inside another.
pub const BRACKETS_DEEP: usize = 100;

/// How many operators a formula may join. They make a tree as deep as they are many, and what walks
/// it - to copy it, to look in it for a name, to let it go - has only the stack it was called with.
pub const OPERATORS: usize = 1000;

/// More than what runs between one call of `with_room` and the next takes, in a build without
/// optimisation too.
const ROOM: usize = 384 * 1024;
const GROW_BY: usize = 4 * 1024 * 1024;

/// Do `work`, on a stack that has room for it.
#[inline]
pub fn with_room<R>(work: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(ROOM, GROW_BY, work)
}
