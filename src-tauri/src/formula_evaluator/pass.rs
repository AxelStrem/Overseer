//! What one pass over a document keeps: the clock, the pressed entry, the document it reads, what it has
//! worked out and its doubts.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use chrono::{DateTime, Utc};
use std::cell::RefCell;
use super::frames::{ANY_SHARED_IN_PASS, Boundary, SHARED_IN_PASS};
use super::indexes::EqualityIndex;
use super::{CLOCK, FormulaEvaluator, PRESSED_ENTRY};

/// What a pass has worked out already: each formula, by where it stands and what it says, with its
/// value and the name it was recorded under, if it was - see `FormulaEvaluator::with_memo`.
type Memo = std::collections::HashMap<(String, String), (OverseerValue, Option<crate::dependencies::FormulaRead>)>;

/// The indexes a pass has built, by the list's address in memory and the field it is keyed on;
/// `None` for a list that cannot be indexed - see `FormulaEvaluator::with_index_cache`.
type Indexes = std::collections::HashMap<(usize, String), Option<EqualityIndex>>;

/// The depths a pass has worked out for trees by a parent field: for a list, by its address in
/// memory, its `tree=` field and its key field, the depth of each entry by the entry's own
/// address - see `FormulaEvaluator::depth_by_parent`.
type TreeDepths = std::collections::HashMap<(usize, String, String), std::collections::HashMap<usize, i64>>;

thread_local! {
    /// The depths of this pass, held for exactly as long as its indexes and for the same reason -
    /// see `FormulaEvaluator::with_index_cache`. `None` when nothing holds the document still.
    static TREE_DEPTHS: RefCell<Option<TreeDepths>> = const { RefCell::new(None) };
    /// See `FormulaEvaluator::trees_measured`.
    static TREES_MEASURED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// See `FormulaEvaluator::circles_cut`.
    pub(super) static CIRCLES_CUT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// See `FormulaEvaluator::doubts`.
    static DOUBTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// See `FormulaEvaluator::index_answers`.
    pub(super) static INDEX_ANSWERS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static DOUBTS_SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// See `FormulaEvaluator::keep_the_pressed_entry`: where the entry stood, and the entry.
    static PRESSED_TAKEN: RefCell<Option<(Vec<String>, Box<OverseerNode>)>> = const { RefCell::new(None) };
}

/// The press an entry taken away is kept for - see `FormulaEvaluator::keep_the_pressed_entry`.
/// Gives back what an outer press kept, if there is one, when it goes.
pub struct PressScope {
    outer: Option<(Vec<String>, Box<OverseerNode>)>,
}

impl Drop for PressScope {
    fn drop(&mut self) {
        let outer = self.outer.take();
        PRESSED_TAKEN.with(|cell| *cell.borrow_mut() = outer);
    }
}

/// The clock held still - see `FormulaEvaluator::pin_the_clock`. Let go when dropped, by the pin
/// that took the reading and by no other.
pub struct ClockPin {
    owned: bool,
    /// The disk is asked once per path for the same piece of work - see `bases::pin_the_disk`.
    _disk: crate::bases::DiskPin,
}

impl Drop for ClockPin {
    fn drop(&mut self) {
        if self.owned {
            FormulaEvaluator::set_time_override(None);
        }
    }
}

/// The document a pass reads from - see `FormulaEvaluator::with_pass_root`.
pub(super) struct PassRoot {
    pub(super) root: *const OverseerNode,
    pub(super) len: usize,
    paths: Option<std::collections::HashMap<usize, Vec<String>>>,
    /// Where the nodes mounts brought in are - see `Boundary`.
    pub(super) boundaries: Option<Vec<Boundary>>,
}

thread_local! {
    /// See `FormulaEvaluator::with_pass_root`.
    static PASS_ROOT: RefCell<Option<PassRoot>> = const { RefCell::new(None) };
}

/// A pass over a document - see `FormulaEvaluator::begin_pass_over`. What it kept and the document
/// it read are let go of when this is dropped.
#[must_use]
pub struct PassHeld;

impl Drop for PassHeld {
    fn drop(&mut self) {
        FormulaEvaluator::end_pass_memo();
    }
}

/// Keeps the indexes `FormulaEvaluator::indexes_while_unchanged` began, and lets them go when
/// dropped - unless a pass already kept them, which lets them go itself.
pub struct IndexesHeld {
    mine: bool,
}

impl Drop for IndexesHeld {
    fn drop(&mut self) {
        if self.mine {
            FormulaEvaluator::with_index_cache(|slot| *slot = None);
            TREE_DEPTHS.with(|cell| *cell.borrow_mut() = None);
            crate::addressing::let_go_of_step_indexes();
        }
    }
}

impl FormulaEvaluator {
    // Thread-local time override used by time-based functions during evaluation
    thread_local! {
        static TIME_OVERRIDE_UTC: std::cell::RefCell<Option<DateTime<Utc>>> = const { std::cell::RefCell::new(None) };
    }

    pub fn set_time_override(dt: Option<DateTime<Utc>>) {
        Self::TIME_OVERRIDE_UTC.with(|cell| {
            *cell.borrow_mut() = dt;
        });
    }

    pub fn get_time_override() -> Option<DateTime<Utc>> {
        Self::TIME_OVERRIDE_UTC.with(|cell| *cell.borrow())
    }

    /// Opens a press, for `keep_the_pressed_entry` to keep an entry for until it is over.
    pub fn press_scope() -> PressScope {
        PressScope { outer: PRESSED_TAKEN.with(|cell| cell.borrow_mut().take()) }
    }

    /// Keeps the entry a press's button is in, as it was, when an action of the press takes it
    /// away - `path` is where it stood.
    ///
    /// Each action of a press works out its arguments when its turn comes, from the button's
    /// address, and that address runs through the entry. Once the entry was gone, `../added` in
    /// the bucket lists' trash button - three removes, one per list - found nothing, and the whole
    /// press was refused; with an entry after it, that one stood at the address in its place and
    /// was read instead. The rest of the press reads the entry from here, through the address
    /// `pressed_address` gives; writes and absolute paths go on to the document as before. The
    /// first entry kept stays for the press: nothing after it can take away the button again.
    pub fn keep_the_pressed_entry(path: Vec<String>, entry: OverseerNode) {
        PRESSED_TAKEN.with(|cell| {
            let mut kept = cell.borrow_mut();
            if kept.is_none() {
                *kept = Some((path, Box::new(entry)));
            }
        });
    }

    /// Where the press reads a node at `path`, when `path` runs through the entry it took away.
    pub fn pressed_address(path: &[String]) -> Option<Vec<String>> {
        PRESSED_TAKEN.with(|cell| {
            let kept = cell.borrow();
            let (stood, _) = kept.as_ref()?;
            if !path.starts_with(stood) {
                return None;
            }
            let mut address = vec![PRESSED_ENTRY.to_string()];
            address.extend_from_slice(&path[stood.len()..]);
            Some(address)
        })
    }

    /// The entry the press took away, for a path starting at `PRESSED_ENTRY`.
    pub(super) fn the_pressed_entry<'a>() -> Option<&'a OverseerNode> {
        // The entry is boxed and stays where it is until the press is over, and nothing outside
        // a press is given an address starting at `PRESSED_ENTRY`, so what is read from it is
        // done with before it goes.
        PRESSED_TAKEN.with(|cell| cell.borrow().as_ref().map(|(_, entry)| unsafe { &*(entry.as_ref() as *const OverseerNode) }))
    }

    /// Read the clock once, and have every `now()` answer with that reading until the pin goes.
    ///
    /// Each call used to read it afresh, so a minute could turn over halfway through working a
    /// document out, and two values in one answer disagreed about when it was: a rule's minutes
    /// since it was last done read one number and the task it opened another. Held at the start of
    /// every piece of work - a resolve, an open, a press, a write - so everything one answer says
    /// was worked out at one moment. Nested pins leave the outer one's reading alone, and a clock
    /// a test has set stays the test's.
    pub fn pin_the_clock() -> ClockPin {
        if Self::get_time_override().is_some() {
            return ClockPin { owned: false, _disk: crate::bases::pin_the_disk() };
        }
        Self::set_time_override(Some(Utc::now()));
        ClockPin { owned: true, _disk: crate::bases::pin_the_disk() }
    }

    /// What time it is for the work in hand - the pinned reading when there is one - without it
    /// counting as a formula reading the clock. For the machinery that decides what to work out
    /// again, which is not itself worked out.
    pub fn pinned_now() -> DateTime<Utc> {
        Self::get_time_override().unwrap_or_else(Utc::now)
    }

    /// The clock, read the way a field is.
    ///
    /// Every function that asks what time it is asks through here, so a value that depends on the
    /// hour says so in the graph exactly as one depending on a field does. That is what lets a
    /// document be told apart from one whose answers cannot go stale while nothing changes: an
    /// open list of tasks reads the clock on every row, a shopping list never does.
    pub fn now_utc() -> DateTime<Utc> {
        crate::dependencies::note_read(&[CLOCK.to_string()]);
        match Self::get_time_override() {
            Some(pinned) => pinned,
            None => Utc::now(),
        }
    }

    /// Work out one of a node's formulas on demand, unless it is already being worked out.
    ///
    /// A read that finds a formula nobody has worked out works it out, and that read can lead
    /// back to where it started: `portions` falls back to `grams / portion_weight` and `grams` to
    /// `portions * portion_weight`, and when a record states neither, each asks the other. The
    /// second time round the answer is that there is none - so the fallback in progress is not
    /// answered, the default stands, and nothing is followed forever. A failure is stored as the
    /// text the resolver stores for it, and reads the same way.
    pub(crate) fn work_out_once(
        path: &[String],
        which: &'static str,
        work: impl FnOnce() -> Result<OverseerValue, OverseerError>,
    ) -> Option<OverseerValue> {
        thread_local! {
            static IN_FLIGHT: std::cell::RefCell<std::collections::HashSet<(String, &'static str)>> =
                std::cell::RefCell::new(std::collections::HashSet::new());
        }
        let key = (path.join("/"), which);
        let Some(_in_flight) = crate::scoped::enter(&IN_FLIGHT, &key) else {
            CIRCLES_CUT.with(|c| c.set(c.get() + 1));
            Self::doubt_about(|| format!("circle at {}#{}", key.0, key.1));
            return None;
        };
        // What it reads, it reads from where it is - see `resolver::read_from_inside`.
        let reader = crate::resolver::reading_as(|| key.0.clone());
        let outcome = work();
        drop(reader);
        Some(outcome.unwrap_or_else(|_| OverseerValue::String("invalid formula error".to_string())))
    }

    /// How many times a read has come back round to something already being worked out.
    ///
    /// Counted rather than flagged, so a caller can tell whether it happened during its own
    /// evaluation by comparing before and after - see the memo in `evaluate_formula`.
    pub(super) fn circles_cut() -> u64 {
        CIRCLES_CUT.with(|c| c.get())
    }

    /// How many reads may have seen something other than what the pass will store.
    ///
    /// A pass whose reads all saw what it went on to store is finished: another would work out
    /// the same things from the same answers and move nothing - which is exactly what the second
    /// pass of every document did, at a third of the cost of opening it. So the resolver asks this
    /// instead of running one. A read is in doubt when it met a formula nobody had worked out and
    /// could not work it out where it lives - a parameter handed back as its raw formula, a value
    /// with nothing stored and no path to work it out at, a fallback skipped for its default - or
    /// when it came back round to something already being worked out. Erring towards doubt only
    /// costs the pass it would have cost anyway.
    pub fn doubts() -> u64 {
        DOUBTS.with(|d| d.get())
    }

    /// How many lookups in a list this thread has answered from an equality index rather than
    /// by walking the list - see `positions_holding`. Counted, so a caller can tell whether its
    /// own lookups were, by comparing before and after.
    pub fn index_answers() -> u64 {
        INDEX_ANSWERS.with(|n| n.get())
    }

    fn doubt() {
        DOUBTS.with(|d| d.set(d.get() + 1));
    }

    /// The same, saying what, when profiling - see `take_doubts_said`.
    pub(super) fn doubt_about(what: impl FnOnce() -> String) {
        Self::doubt();
        if crate::resolver::profile_enabled() {
            DOUBTS_SAID.with(|d| d.borrow_mut().push(what()));
        }
    }

    /// What the doubts since the last call were about, when profiling.
    pub fn take_doubts_said() -> Vec<String> {
        DOUBTS_SAID.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }

    /// The document a pass reads from, while it does. See `value_of_node`.
    ///
    /// Held as a pointer because a list's entries are handed to a lambda and to `sum` as bare
    /// nodes, far from any context that knows the document. Set by the resolver around a pass,
    /// for exactly as long as the snapshot it points into lives, and nowhere else.
    pub(super) fn with_pass_root<R>(f: impl FnOnce(&mut Option<PassRoot>) -> R) -> R {
        PASS_ROOT.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// Say which document the pass about to run reads from, until the guard is dropped: a pointer
    /// left behind by a pass that panicked would be read by the next one on this thread, once the
    /// document it points into is gone.
    ///
    /// By pointer, because it is the document being written: a reference held for the pass would
    /// be one into what the pass writes between the nodes it works out.
    pub fn begin_pass_over(root: *const [OverseerNode]) -> PassHeld {
        let held = PassHeld;
        Self::begin_pass_memo();
        Self::forget_pass_root();
        Self::with_pass_root(|slot| {
            *slot = Some(PassRoot {
                root: root as *const OverseerNode,
                len: root.len(),
                paths: None,
                boundaries: None,
            })
        });
        Self::let_go_of_stale_frames(false);
        held
    }

    /// Work out `read` with `root` as the document a node reached without its path is found in,
    /// when no pass has one: an action's formulas, read between its writes.
    ///
    /// Without it a field nobody had worked out yet read as nothing when reached that way - a
    /// square's own fields are worked out only where they are read, and a press writing
    /// `$(Days.at("2026-10-27")/twice)` wrote 0 where a formula of the document had 3000. `root`
    /// is borrowed for as long as `read` runs, so nothing writes it while the pointer is held,
    /// and the pointer is let go of before the borrow ends, a panic included. Only the root is
    /// set, not the memo: what an action reads changes between its steps.
    pub fn reading<R>(root: &[OverseerNode], read: impl FnOnce() -> R) -> R {
        struct LetGo;
        impl Drop for LetGo {
            fn drop(&mut self) {
                FormulaEvaluator::forget_pass_root();
            }
        }
        let set = Self::with_pass_root_if_free(|slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(PassRoot {
                root: root.as_ptr(),
                len: root.len(),
                paths: None,
                boundaries: None,
            });
            true
        })
        .unwrap_or(false);
        let _let_go = set.then_some(LetGo);
        read()
    }

    /// Work out `read` with `root` as the pass's document when it holds anything a mount brought
    /// in, so a context made for a node of a mounted file is made in that file's frame - see
    /// `Boundary`. For the charts, whose series are worked out after the passes: a plot in a
    /// mounted node reads its `source=` and its lambdas in its own file, as its formulas do, or
    /// `/items/Rarities` was looked for at the host's top. `root` is written only where `read`
    /// writes its results, never the nodes a boundary is made of; a document that mounts nothing
    /// is read as before, without a pass root.
    ///
    /// A pointer rather than a reference, because `read` may write into the same document through
    /// a pointer of its own, which a reference held across it would forbid.
    ///
    /// # Safety
    ///
    /// `root` must point to a live document that stays where it is until this returns, and nothing
    /// else may write to it meanwhile. `read` itself may write only what the paragraph above allows:
    /// its results, never a node a boundary is made of, nor the list `root` points to.
    pub unsafe fn reading_mounts_over<R>(root: *const [OverseerNode], read: impl FnOnce() -> R) -> R {
        struct LetGo;
        impl Drop for LetGo {
            fn drop(&mut self) {
                FormulaEvaluator::forget_pass_root();
            }
        }
        // SAFETY: the caller's document, which nothing writes while it is looked through here.
        let whole: &[OverseerNode] = unsafe { &*root };
        if Self::boundaries_in(whole).is_empty() {
            return read();
        }
        let set = Self::with_pass_root_if_free(|slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(PassRoot {
                root: whole.as_ptr(),
                len: whole.len(),
                paths: None,
                boundaries: None,
            });
            true
        })
        .unwrap_or(false);
        let _let_go = set.then_some(LetGo);
        read()
    }

    /// Whether `root` is the document the pass reads - false outside a pass.
    pub(super) fn is_the_pass_root(root: &[OverseerNode]) -> bool {
        Self::with_pass_root_if_free(|slot| {
            slot.as_ref().is_some_and(|held| held.root == root.as_ptr() && held.len == root.len())
        })
        .unwrap_or(false)
    }

    /// The same as `with_pass_root`, or `None` while something further up the stack holds it.
    pub(super) fn with_pass_root_if_free<R>(f: impl FnOnce(&mut Option<PassRoot>) -> R) -> Option<R> {
        PASS_ROOT.with(|cell| cell.try_borrow_mut().ok().map(|mut slot| f(&mut slot)))
    }

    /// Let go of the pass root, and of the frames it handed out.
    fn forget_pass_root() {
        Self::with_pass_root(|slot| *slot = None);
        SHARED_IN_PASS.with(|held| held.borrow_mut().clear());
        ANY_SHARED_IN_PASS.set(false);
    }

    /// Where a node of the pass's document is, named as the resolver names it.
    ///
    /// Every node's path, gathered the first time one is asked for and kept for the pass - the
    /// same walk the resolver makes, wrappers looked through and repeated names numbered, so a
    /// formula worked out here is keyed in the memo exactly as the resolver will key it.
    pub(super) fn path_in_pass(node: &OverseerNode) -> Option<(&'static [OverseerNode], Vec<String>)> {
        Self::with_pass_root(|slot| {
            let held = slot.as_mut()?;
            // SAFETY: set by `begin_pass_over` from the document the pass reads, and cleared by
            // its guard before the pass lets go of it. Asked only while a node's formulas are
            // worked out, when nothing is written; the pass writes between, when nothing asks.
            let root: &'static [OverseerNode] =
                unsafe { std::slice::from_raw_parts(held.root, held.len) };
            let paths = held.paths.get_or_insert_with(|| {
                fn gather(
                    nodes: &[OverseerNode],
                    trail: &mut Vec<String>,
                    level: &mut crate::addressing::Level,
                    out: &mut std::collections::HashMap<usize, Vec<String>>,
                ) {
                    for n in nodes {
                        // Left out of view, nor anything under it: the resolver works out none of
                        // it, and a read works out none of it either - it reads such an entry as
                        // it always has. Nor is that in doubt, since no pass will store more.
                        if crate::resolver::not_worked_out(n) {
                            continue;
                        }
                        if crate::addressing::is_wrapper(n) {
                            out.insert(n as *const OverseerNode as usize, trail.clone());
                            gather(&n.children, trail, level, out);
                        } else {
                            trail.push(level.segment(&n.name));
                            out.insert(n as *const OverseerNode as usize, trail.clone());
                            gather(&n.children, trail, &mut crate::addressing::Level::default(), out);
                            trail.pop();
                        }
                    }
                }
                let mut out = std::collections::HashMap::new();
                // The top is a level like any other, as the resolver's walk names it.
                gather(root, &mut Vec::new(), &mut crate::addressing::Level::default(), &mut out);
                out
            });
            let path = paths.get(&(node as *const OverseerNode as usize))?.clone();
            Some((root, path))
        })
    }

    /// What a node reached without its path reads as - an entry of a list handed to a lambda, to
    /// `sum`, to `first` - worked out now if the pass has not got to it.
    ///
    /// The stored answer when there is one, exactly as before. When there is not, the entry used
    /// to read as nothing, or as its formula worked out against the path of whatever was asking,
    /// where `../food` names something else entirely: a day's total came out 0 on the first pass
    /// and right on the second, and everything read from the total a pass after that. Worked out
    /// where the entry really is, it is the answer the pass will store, and the chain is done in
    /// one pass.
    pub(super) fn value_of_node(node: &OverseerNode) -> Option<OverseerValue> {
        if Self::unworked(&node.parameters) {
            if let Some((root, path)) = Self::path_in_pass(node) {
                // Not read on behalf of whatever asked: it read the list this sits in - see
                // `dependencies::apart`.
                return crate::dependencies::apart(|| {
                    Self::get_effective_value_for_node(node, &path, root).ok()
                });
            }
        }
        Self::get_effective_param(&node.parameters, "value").cloned()
    }

    /// Evaluate a formula expression string within the given context
    /// Results cached for the duration of one evaluation pass.
    ///
    /// Off by default. The resolver switches it on around a pass, during which every read
    /// goes through an immutable snapshot of the document; outside that window the document
    /// is being mutated and a cache would serve stale values. Thread-local because passes
    /// run on whichever thread the command arrived on.
    pub(super) fn with_memo<R>(
        f: impl FnOnce(&mut Option<Memo>) -> R,
    ) -> R {
        thread_local! {
            static MEMO: std::cell::RefCell<Option<Memo>> = const { std::cell::RefCell::new(None) };
        }
        MEMO.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// Start caching. Call once per pass; the previous contents are discarded.
    fn begin_pass_memo() {
        Self::with_memo(|slot| *slot = Some(std::collections::HashMap::new()));
        Self::with_index_cache(|slot| *slot = Some(std::collections::HashMap::new()));
        TREE_DEPTHS.with(|cell| *cell.borrow_mut() = Some(std::collections::HashMap::new()));
        crate::addressing::hold_step_indexes();
    }

    /// Stop caching. Anything evaluated after this is computed fresh.
    fn end_pass_memo() {
        Self::with_memo(|slot| *slot = None);
        Self::with_index_cache(|slot| *slot = None);
        TREE_DEPTHS.with(|cell| *cell.borrow_mut() = None);
        crate::addressing::let_go_of_step_indexes();
        Self::forget_pass_root();
    }

    /// Indexes for as long as the guard is held, when no pass already keeps them: for reading a
    /// document that nothing writes until the guard is dropped.
    ///
    /// A chart's series is worked out outside the passes, after them, and each point of a plot
    /// whose `y` filters a list walked the whole list: drums.os's history, two and a half thousand
    /// records, for each of hundreds of points. Its series is written only once it is worked out,
    /// so for that long the document holds still, as it does through a pass. Only the indexes, not
    /// the formula memo: a plot's `x` and `y` are one formula worked out for many points.
    pub fn indexes_while_unchanged() -> IndexesHeld {
        let mine = Self::with_index_cache(|slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(std::collections::HashMap::new());
            true
        });
        if mine {
            TREE_DEPTHS.with(|cell| *cell.borrow_mut() = Some(std::collections::HashMap::new()));
            crate::addressing::hold_step_indexes();
        }
        IndexesHeld { mine }
    }

    /// The indexes built during this pass, by the list they describe and the field they key on.
    ///
    /// `None` outside a pass, for the same reason the formula memo is: an index is only sound
    /// while the document is read from an unchanging snapshot, and the addresses keying it belong
    /// to that snapshot. Discarded and rebuilt each pass, because each pass takes a fresh one.
    ///
    /// A stored `None` is a verdict rather than a gap - it records that this list cannot be
    /// indexed, so a list of numbers is examined once instead of on each of thousands of calls.
    pub(super) fn with_index_cache<R>(
        f: impl FnOnce(&mut Option<Indexes>) -> R,
    ) -> R {
        thread_local! {
            static INDEXES: std::cell::RefCell<Option<Indexes>> = const { std::cell::RefCell::new(None) };
        }
        INDEXES.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// How deep an entry stands in the tree its list draws by a parent field, from the depths of
    /// the whole list: worked out by `measure` the first time a pass asks, and every time when
    /// nothing holds the document still. `None` for a node that is not one of the list's own.
    pub(super) fn depth_by_parent(
        list: &OverseerNode,
        tree: &str,
        key: &str,
        entry: &OverseerNode,
        measure: impl FnOnce() -> Vec<i64>,
    ) -> Option<i64> {
        let entry = entry as *const OverseerNode as usize;
        let measured = || {
            TREES_MEASURED.with(|n| n.set(n.get() + 1));
            let addresses = list.children.iter().map(|child| child as *const OverseerNode as usize);
            addresses.zip(measure()).collect::<std::collections::HashMap<usize, i64>>()
        };
        TREE_DEPTHS.with(|cell| match cell.borrow_mut().as_mut() {
            Some(kept) => kept
                .entry((list as *const OverseerNode as usize, tree.to_string(), key.to_string()))
                .or_insert_with(measured)
                .get(&entry)
                .copied(),
            None => measured().get(&entry).copied(),
        })
    }

    /// How many times on this thread the depths of a whole list were worked out: the answers are
    /// the same either way, so only a count can tell that they were kept.
    pub fn trees_measured() -> u64 {
        TREES_MEASURED.with(|n| n.get())
    }

    /// The answer, and the name it was recorded under.
    pub(super) fn memo_lookup(
        key: &(String, String),
    ) -> Option<(OverseerValue, Option<crate::dependencies::FormulaRead>)> {
        Self::with_memo(|slot| slot.as_ref().and_then(|m| m.get(key).cloned()))
    }

    pub(super) fn memo_store(
        key: &(String, String),
        value: OverseerValue,
        read: Option<crate::dependencies::FormulaRead>,
    ) {
        Self::with_memo(|slot| {
            if let Some(m) = slot.as_mut() {
                m.insert(key.clone(), (value, read));
            }
        });
    }
}
