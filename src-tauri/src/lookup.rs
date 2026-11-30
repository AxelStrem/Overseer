//! The ways a lookup by path reaches further than the specification says, each one named, so it
//! can be counted and turned off.
//!
//! A path is followed by several walks - a formula's for a value and for a node, an action's, a
//! template reference's - and each carries fallbacks of its own: a `..` that climbs further than
//! one step when it finds nothing there, a bare name found deep below an ancestor or anywhere in
//! the document. They hide a misspelt or moved name, which reads some other node of that name
//! instead of failing, and some documents may rely on them. Before deciding which to keep, each is
//! measured: a test watches a piece of work, learns every fallback it took and where, and can turn
//! any of them off to see what then breaks.
//!
//! Nothing is watched or turned off unless a test asks, and then only on its own thread; the one
//! exception is `OVERSEER_STRICT_LOOKUP`, read once, which turns the named fallbacks off for the
//! whole process - `all`, or their names separated by commas - so a whole test suite can be run
//! strict and what fails counted.

use std::cell::RefCell;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fallback {
    /// `../x` not found one step up is looked for among the children of every higher ancestor.
    ClimbPastOneStep,
    /// `../x`, `/a/x` or a bare `x` not found where it was meant is searched for below the
    /// ancestors - anywhere under them, at any depth.
    BelowAncestors,
    /// A bare name found nowhere in scope is the first node of that name anywhere.
    AnywhereByName,
    /// `x/field` from a name bound in a lambda, `field` not a child of `x`, is searched for at
    /// any depth below it.
    BelowBoundNode,
    /// A template reference with a path, `<lib/Task>`, is the first `Task` anywhere, wherever the
    /// path says it is.
    TemplateByLastStep,
    /// `[n]` in an action's path counts every child of the list, not only its entries.
    PositionCountsEveryChild,
    /// A step `div` or `tab` finds an unnamed wrapper, which is no step of any path.
    WrapperStep,
    /// A name read on a node is its parameter when it has a child of that name too.
    ParamBeforeChild,
}

impl Fallback {
    pub const ALL: [Fallback; 8] = [
        Fallback::ClimbPastOneStep,
        Fallback::BelowAncestors,
        Fallback::AnywhereByName,
        Fallback::BelowBoundNode,
        Fallback::TemplateByLastStep,
        Fallback::PositionCountsEveryChild,
        Fallback::WrapperStep,
        Fallback::ParamBeforeChild,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Fallback::ClimbPastOneStep => "climb-past-one-step",
            Fallback::BelowAncestors => "below-ancestors",
            Fallback::AnywhereByName => "anywhere-by-name",
            Fallback::BelowBoundNode => "below-bound-node",
            Fallback::TemplateByLastStep => "template-by-last-step",
            Fallback::PositionCountsEveryChild => "position-counts-every-child",
            Fallback::WrapperStep => "wrapper-step",
            Fallback::ParamBeforeChild => "param-before-child",
        }
    }
}

/// One fallback taken: which, and what was being looked up where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub fallback: Fallback,
    pub what: String,
}

struct Watch {
    off: HashSet<Fallback>,
    taken: Vec<Taken>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

fn off_for_the_process() -> &'static HashSet<Fallback> {
    static OFF: std::sync::OnceLock<HashSet<Fallback>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| {
        let Ok(named) = std::env::var("OVERSEER_STRICT_LOOKUP") else { return HashSet::new() };
        named
            .split(',')
            .map(str::trim)
            .flat_map(|one| {
                Fallback::ALL
                    .into_iter()
                    .filter(move |f| one == "all" || one == f.name())
            })
            .collect()
    })
}

/// Whether anything is watching, so a check that costs something to make - is there a child of
/// that name too? - is made only then.
pub fn watched() -> bool {
    WATCH.with(|w| w.borrow().is_some()) || !off_for_the_process().is_empty()
}

/// Whether the fallback may be taken here, noting that it was when a test is watching.
pub fn may(fallback: Fallback, what: impl FnOnce() -> String) -> bool {
    let process_off = off_for_the_process().contains(&fallback);
    WATCH.with(|w| match w.borrow_mut().as_mut() {
        None => !process_off,
        Some(watch) => {
            watch.taken.push(Taken { fallback, what: what() });
            !process_off && !watch.off.contains(&fallback)
        }
    })
}

/// Run `body` watched, with the fallbacks in `off` turned off, and say every fallback it took -
/// or would have, for one turned off.
pub fn watch<T>(off: &[Fallback], body: impl FnOnce() -> T) -> (T, Vec<Taken>) {
    let before = WATCH.with(|w| {
        w.borrow_mut()
            .replace(Watch { off: off.iter().copied().collect(), taken: Vec::new() })
    });
    struct Restore(Option<Option<Watch>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(before) = self.0.take() {
                WATCH.with(|w| *w.borrow_mut() = before);
            }
        }
    }
    let mut restore = Restore(Some(before));
    let out = body();
    let taken = WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let now = std::mem::replace(&mut *w, restore.0.take().unwrap_or(None));
        now.map(|watch| watch.taken).unwrap_or_default()
    });
    (out, taken)
}
