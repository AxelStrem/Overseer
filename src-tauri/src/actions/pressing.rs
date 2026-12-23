//! What a press under way keeps: the document it began from, the names its loops bind, and how
//! deep one press has called another.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};

thread_local! {
    /// The tree a change began from, lent by whoever made the change while its work runs - see
    /// `holding_the_start`.
    static START: std::cell::RefCell<Option<Vec<OverseerNode>>> = const { std::cell::RefCell::new(None) };
    /// How the next press gets back to where it starts, should it have to be run again - see
    /// `restart_from`.
    pub(super) static RESTART: std::cell::RefCell<Option<Restart>> = const { std::cell::RefCell::new(None) };
}

type Restart = Box<dyn FnOnce() -> Option<Vec<OverseerNode>>>;

/// Lend the tree a change starts from to the presses it runs, until the guard is given back.
///
/// A press that may reach an entry nothing has worked out keeps where it started, to be run again
/// from there - see `ActionExecutor::execute_event`. That was a copy of the whole document before
/// every press on a tracker, whose History parts are never all read, and the server had already
/// made one: the tree a change is described against. Lent here, the press copies it only on the
/// rare run that has to start again.
pub fn holding_the_start(start: Option<Vec<OverseerNode>>) -> HeldStart {
    let before = START.with(|s| s.replace(start));
    HeldStart { before: Some(before) }
}

pub struct HeldStart {
    before: Option<Option<Vec<OverseerNode>>>,
}

impl HeldStart {
    /// The tree lent, handed back to its owner.
    pub fn give_back(mut self) -> Option<Vec<OverseerNode>> {
        let before = self.before.take().flatten();
        START.with(|s| s.replace(before))
    }
}

impl Drop for HeldStart {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            START.with(|s| *s.borrow_mut() = before);
        }
        RESTART.with(|r| r.borrow_mut().take());
    }
}

/// Whether a change's starting tree is lent - see `holding_the_start`.
pub fn holds_a_start() -> bool {
    START.with(|s| s.borrow().is_some())
}

/// A copy of the starting tree lent, for a press to be run again from.
pub fn copy_of_the_start() -> Option<Vec<OverseerNode>> {
    START.with(|s| s.borrow().clone())
}

/// How the next press gets back to where it starts: the starting tree with whatever the caller did
/// to it before pressing, done again. Taken by the next press, whether it needs it or not, so a
/// press it runs inside itself copies where it is, as every press did before.
///
/// For a caller holding a start - see `holding_the_start`. One whose way back gives nothing makes
/// the press fail rather than run again from somewhere else.
pub fn restart_from(way_back: impl FnOnce() -> Option<Vec<OverseerNode>> + 'static) {
    RESTART.with(|r| *r.borrow_mut() = Some(Box::new(way_back)));
}

/// How deep one press may press other nodes that press others - see `press`. A flood over a
/// board chains a press for each cell it opens; past this the press fails, saying so, rather than
/// running out of stack.
pub const PRESS_DEPTH_LIMIT: usize = 512;

/// How many times a press is run again for entries past a window it reached - see
/// `ActionExecutor::execute_event`.
pub(super) const PRESS_RERUN_LIMIT: usize = 8;

/// The marks that say what a node was made from, which a `set (from-*)` leaves as the target's:
/// it copies the source's values into the target, and the target is still what its own template
/// made it. A standalone instance copied into an entry's instance kept the source's
/// `_template_origin`, was written as an instance of its own, and reached the file as nothing.
pub(super) const WHAT_A_NODE_IS_MADE_FROM: [&str; 4] =
    [marks::TEMPLATE_NODE, marks::TEMPLATE_ORIGIN, marks::FROM_TEMPLATE, marks::ORIGINAL_TYPE];

/// What a write did to a node, for the marks it leaves - see `ActionExecutor::record_written`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Written {
    /// A press wrote one of its values: `set`, `inc`, `toggle`, `set_in_list`, the fields of an
    /// `append`'s block that the entry's template already has.
    Value,
    /// A value an entry was made with, on a field the press put there itself.
    Made,
    /// What the node holds changed - a list's entries, a named div's fields - not its own value.
    Holds,
}

/// A name an `each` gives the item it is on, for the formulas and paths of its block.
#[derive(Clone)]
pub(super) struct Bound {
    pub(super) name: String,
    pub(super) item: BoundItem,
}

#[derive(Clone)]
pub(super) enum BoundItem {
    /// An entry, or any node, of the document: where it is, and its address to find it again by
    /// once the document's shape has moved since - see `SHAPE_MOVES`.
    Node { address: Option<String>, indices: Vec<usize>, seen_at: u64 },
    Value(OverseerValue),
}

thread_local! {
    /// The names `each` blocks have given, innermost last. Set aside while another node's handler
    /// runs from a `press`, since a block reads only the names written around it.
    pub(super) static BOUND: std::cell::RefCell<Vec<Bound>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Counted up each time an action may have moved the document's shape, so a bound node is
    /// looked for again by its address only when its place can have changed.
    pub(super) static SHAPE_MOVES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The nodes pressed in this press, by path: none is pressed twice - see `press`.
    pub(super) static PRESSED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
    /// How many presses deep the press now is.
    pub(super) static PRESS_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn shape_moved() {
    SHAPE_MOVES.with(|m| m.set(m.get().wrapping_add(1)));
}

/// What `each` and `press` keep for the length of one press, begun empty and put back as it was
/// when the press is over - a mount loaded from inside a press runs a press of its own.
pub(super) struct PressState {
    bound: Vec<Bound>,
    pressed: std::collections::HashSet<String>,
    depth: usize,
}

impl PressState {
    pub(super) fn begin() -> Self {
        PressState {
            bound: BOUND.with(|b| std::mem::take(&mut *b.borrow_mut())),
            pressed: PRESSED.with(|p| std::mem::take(&mut *p.borrow_mut())),
            depth: PRESS_DEPTH.with(|d| d.replace(0)),
        }
    }
}

impl Drop for PressState {
    fn drop(&mut self) {
        BOUND.with(|b| *b.borrow_mut() = std::mem::take(&mut self.bound));
        PRESSED.with(|p| *p.borrow_mut() = std::mem::take(&mut self.pressed));
        PRESS_DEPTH.with(|d| d.set(self.depth));
    }
}

/// One `each` round's name, taken off again however the round ends.
pub(super) struct Binding;

impl Binding {
    pub(super) fn bind(bound: Bound) -> Self {
        BOUND.with(|b| b.borrow_mut().push(bound));
        Binding
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        BOUND.with(|b| {
            b.borrow_mut().pop();
        });
    }
}

/// One press deeper, with the names around the `press` set aside until it is done.
pub(super) struct Deeper {
    bound: Vec<Bound>,
}

impl Deeper {
    pub(super) fn enter() -> Self {
        PRESS_DEPTH.with(|d| d.set(d.get() + 1));
        Deeper { bound: BOUND.with(|b| std::mem::take(&mut *b.borrow_mut())) }
    }
}

impl Drop for Deeper {
    fn drop(&mut self) {
        PRESS_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        BOUND.with(|b| *b.borrow_mut() = std::mem::take(&mut self.bound));
    }
}
