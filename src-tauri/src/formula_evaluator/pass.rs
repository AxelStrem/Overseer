//! What one pass over a document keeps: the clock, the pressed entry, the document it reads, what it has
//! worked out and its doubts.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use chrono::{DateTime, Utc};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;
use crate::dependencies::FormulaRead;
use super::frames::Boundary;
use super::indexes::EqualityIndex;
use super::{CLOCK, FormulaEvaluator, PRESSED_ENTRY};

/// What a pass has worked out already: each formula, by where it stands and what it says, with its
/// value and the name it was recorded under, if it was - see `Pass::memo`.
type Memo = HashMap<(String, String), (OverseerValue, Option<FormulaRead>)>;

/// The indexes a pass has built, by the list's address in memory and the field it is keyed on;
/// `None` for a list that cannot be indexed - see `Pass::indexes`.
type Indexes = HashMap<(usize, String), Option<EqualityIndex>>;

/// The depths a pass has worked out for trees by a parent field: for a list, by its address in
/// memory, its `tree=` field and its key field, the depth of each entry by the entry's own
/// address - see `FormulaEvaluator::depth_by_parent`.
type TreeDepths = HashMap<(usize, String, String), HashMap<usize, i64>>;

thread_local! {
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

/// What one pass over a document keeps while it works out the document's formulas.
///
/// A value of its own rather than the thread's, handed to everything the pass reads through - see
/// `Reads` - so a document worked out in the middle of another's pass, such as a `sharing.os` read
/// to answer who may read a file, has one of its own, and neither sees or ends the other's.
///
/// It holds no reference into the document, because the document is written between the nodes a
/// pass works out: nodes are told apart by where they are in memory, which stays the same for as
/// long as the pass lasts, and the document is lent anew for each reading of it.
pub struct Pass {
    /// Whether a node reached without its path is looked for in the document - see
    /// `FormulaEvaluator::path_in_pass`.
    finds_nodes: bool,
    /// The document, by where its top is and how many nodes are there.
    document: (usize, usize),
    /// The answers so far, for a pass whose document cannot give one formula two of them.
    ///
    /// Only for the passes over the formulas: an action's formulas are read between its writes,
    /// where a kept answer would be a stale one.
    memo: Option<RefCell<Memo>>,
    /// The indexes built during this pass, by the list they describe and the field they key on.
    ///
    /// `None` while nothing holds the document still, for the same reason the memo is: an index is
    /// only sound while no node is added, removed or moved, and the addresses keying it belong to
    /// the document as it stands.
    ///
    /// A stored `None` is a verdict rather than a gap - it records that this list cannot be
    /// indexed, so a list of numbers is examined once instead of on each of thousands of calls.
    indexes: RefCell<Option<Indexes>>,
    /// The depths of the trees measured during this pass, held for exactly as long as the indexes
    /// and for the same reason.
    depths: RefCell<Option<TreeDepths>>,
    /// The same for the levels steps are taken into, held exactly as long.
    steps: crate::addressing::StepIndexes,
    /// Where every node is, gathered the first time one is asked for.
    paths: OnceCell<HashMap<usize, Vec<String>>>,
    /// Where the nodes mounts brought in are - see `Boundary`.
    pub(super) boundaries: OnceCell<Vec<Boundary>>,
    /// The boundaries whose frames share a reading, one for each frame handed out - where
    /// `copies_beside` finds the copies beside a top.
    pub(super) shared: RefCell<Vec<usize>>,
    /// Whether `shared` holds any, asked first: most passes hand out no such frame.
    pub(super) any_shared: Cell<bool>,
    under_way: UnderWay,
}

impl Pass {
    fn new(document: &[OverseerNode]) -> Pass {
        Pass {
            finds_nodes: true,
            document: (document.as_ptr() as usize, document.len()),
            memo: None,
            indexes: RefCell::default(),
            depths: RefCell::default(),
            steps: Default::default(),
            paths: OnceCell::new(),
            boundaries: OnceCell::new(),
            shared: RefCell::default(),
            any_shared: Cell::new(false),
            under_way: UnderWay::default(),
        }
    }

    /// A pass over the formulas of `document`, which keeps every answer and every index until it
    /// is dropped. What the pass writes meanwhile is only what it worked out.
    pub fn over(document: &[OverseerNode]) -> Pass {
        let pass = Pass { memo: Some(RefCell::default()), ..Pass::new(document) };
        pass.index_from_here();
        FormulaEvaluator::let_go_of_stale_frames(false);
        pass
    }

    /// For an action's formulas, read between its writes: `document` is known, so that a node
    /// reached without its path is found in it, and nothing is kept of what is worked out.
    ///
    /// Without it a field nobody had worked out yet read as nothing when reached that way - a
    /// square's own fields are worked out only where they are read, and a press writing
    /// `$(Days.at("2026-10-27")/twice)` wrote 0 where a formula of the document had 3000.
    pub fn reading(document: &[OverseerNode]) -> Pass {
        Pass::new(document)
    }

    /// For the charts, whose series are worked out after the passes: a plot in a mounted node
    /// reads its `source=` and its lambdas in its own file, as its formulas do, or
    /// `/items/Rarities` was looked for at the host's top. A document that mounts nothing has no
    /// node looked for in it: what a chart reads there is what the passes stored.
    pub fn of_the_charts(document: &[OverseerNode]) -> Pass {
        let boundaries = FormulaEvaluator::boundaries_in(document);
        Pass { finds_nodes: !boundaries.is_empty(), boundaries: OnceCell::from(boundaries), ..Pass::new(document) }
    }

    /// Indexes for as long as the guard is held: for reading a document that nothing writes until
    /// it is dropped.
    ///
    /// A chart's series is worked out outside the passes, after them, and each point of a plot
    /// whose `y` filters a list walked the whole list: drums.os's history, two and a half thousand
    /// records, for each of hundreds of points. Its series is written only once it is worked out,
    /// so for that long the document holds still, as it does through a pass. Only the indexes, not
    /// the memo: a plot's `x` and `y` are one formula worked out for many points.
    pub fn indexes_while_unchanged(&self) -> IndexesHeld<'_> {
        self.index_from_here();
        IndexesHeld { pass: self }
    }

    fn index_from_here(&self) {
        *self.indexes.borrow_mut() = Some(HashMap::new());
        *self.depths.borrow_mut() = Some(HashMap::new());
        self.steps.hold();
    }

    /// Work on the indexes, if any are kept - never while a formula is worked out, which may ask
    /// for one itself.
    pub(super) fn with_indexes<R>(&self, f: impl FnOnce(&mut Indexes) -> R) -> Option<R> {
        self.indexes.borrow_mut().as_mut().map(f)
    }

    fn is_over(&self, document: &[OverseerNode]) -> bool {
        self.document == (document.as_ptr() as usize, document.len())
    }
}

/// Lets go of the indexes `Pass::indexes_while_unchanged` began, when dropped.
#[must_use = "the indexes are let go of as soon as this is dropped"]
pub struct IndexesHeld<'p> {
    pass: &'p Pass,
}

impl Drop for IndexesHeld<'_> {
    fn drop(&mut self) {
        *self.pass.indexes.borrow_mut() = None;
        *self.pass.depths.borrow_mut() = None;
        self.pass.steps.let_go();
    }
}

/// What a formula is worked out by, beside where it stands: the pass it is worked out in, or on
/// its own. Every context made while a formula is worked out has its reader's.
#[derive(Clone)]
pub enum Reads<'a> {
    /// In a pass, which is over `document`. A context inside a mounted file's frame has the frame
    /// for its root, and this one all the same.
    In { pass: &'a Pass, document: &'a [OverseerNode] },
    /// With no pass: nothing is kept, but for what is under way, or a circle would never end.
    Alone(Rc<UnderWay>),
}

impl std::fmt::Debug for Reads<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if matches!(self, Reads::In { .. }) { "In" } else { "Alone" })
    }
}

impl<'a> Reads<'a> {
    /// What `pass` keeps, with the document it is over lent to it: for as long as nothing writes
    /// the document.
    pub fn of(pass: &'a Pass, document: &'a [OverseerNode]) -> Reads<'a> {
        assert!(pass.is_over(document), "a pass is lent the document it was begun over");
        Reads::In { pass, document }
    }

    pub fn alone() -> Reads<'a> {
        Reads::Alone(Rc::default())
    }

    pub(super) fn pass(&self) -> Option<&'a Pass> {
        match self {
            Reads::In { pass, .. } => Some(pass),
            Reads::Alone(_) => None,
        }
    }

    /// The pass and its document, when nodes are looked for in it.
    pub(super) fn found_in(&self) -> Option<(&'a Pass, &'a [OverseerNode])> {
        match self {
            Reads::In { pass, document } if pass.finds_nodes => Some((pass, document)),
            _ => None,
        }
    }

    pub(super) fn under_way(&self) -> &UnderWay {
        match self {
            Reads::In { pass, .. } => &pass.under_way,
            Reads::Alone(under_way) => under_way,
        }
    }

    /// The indexes of the levels a path steps into, when there are any.
    pub(super) fn steps(&self) -> Option<&'a crate::addressing::StepIndexes> {
        self.pass().map(|pass| &pass.steps)
    }
}

/// What is being worked out at the moment, so that coming back round to it is a circle.
#[derive(Default)]
pub struct UnderWay {
    /// Formulas, each by where it stands and what it says: `path1/path2|formula`.
    pub(super) formulas: RefCell<HashSet<String>>,
    /// Values, each by its node's path and which of its parameters it is.
    values: RefCell<HashSet<(String, &'static str)>>,
}

/// Takes a key out of the set of what is under way, when dropped.
#[must_use = "the key is taken out as soon as this is dropped"]
pub(super) struct Entered<'k, K: Eq + Hash> {
    set: &'k RefCell<HashSet<K>>,
    key: &'k K,
}

/// Have the set hold `key` for as long as the guard lives, or nothing when it is there already.
pub(super) fn enter<'k, K: Eq + Hash + Clone>(set: &'k RefCell<HashSet<K>>, key: &'k K) -> Option<Entered<'k, K>> {
    // Made only when the key is new: a guard made and dropped would take the other's key out.
    let new = set.borrow_mut().insert(key.clone());
    new.then(|| Entered { set, key })
}

impl<K: Eq + Hash> Drop for Entered<'_, K> {
    fn drop(&mut self) {
        self.set.borrow_mut().remove(self.key);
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
        reads: &Reads,
        work: impl FnOnce() -> Result<OverseerValue, OverseerError>,
    ) -> Option<OverseerValue> {
        let key = (path.join("/"), which);
        let Some(_in_flight) = enter(&reads.under_way().values, &key) else {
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

    /// Whether `root` is the document the pass reads, rather than a mounted file's frame.
    pub(super) fn is_the_pass_root(root: &[OverseerNode], reads: &Reads) -> bool {
        reads.found_in().is_some_and(|(pass, _)| pass.is_over(root))
    }

    /// Where a node of the pass's document is, named as the resolver names it.
    ///
    /// Every node's path, gathered the first time one is asked for and kept for the pass - the
    /// same walk the resolver makes, wrappers looked through and repeated names numbered, so a
    /// formula worked out here is keyed in the memo exactly as the resolver will key it.
    pub(super) fn path_in_pass<'a>(
        node: &OverseerNode,
        reads: &Reads<'a>,
    ) -> Option<(&'a [OverseerNode], Vec<String>)> {
        let (pass, root) = reads.found_in()?;
        let paths = pass.paths.get_or_init(|| {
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
    pub(super) fn value_of_node(node: &OverseerNode, reads: &Reads) -> Option<OverseerValue> {
        if Self::unworked(&node.parameters) {
            if let Some((root, path)) = Self::path_in_pass(node, reads) {
                // Not read on behalf of whatever asked: it read the list this sits in - see
                // `dependencies::apart`.
                return crate::dependencies::apart(|| {
                    Self::effective_value(node, &path, root, reads).ok()
                });
            }
        }
        Self::get_effective_param(&node.parameters, "value").cloned()
    }

    /// The answer a pass has kept, and the name it was recorded under.
    pub(super) fn memo_lookup(reads: &Reads, key: &(String, String)) -> Option<(OverseerValue, Option<FormulaRead>)> {
        reads.pass()?.memo.as_ref()?.borrow().get(key).cloned()
    }

    pub(super) fn memo_store(reads: &Reads, key: (String, String), value: OverseerValue, read: Option<FormulaRead>) {
        if let Some(memo) = reads.pass().and_then(|pass| pass.memo.as_ref()) {
            memo.borrow_mut().insert(key, (value, read));
        }
    }

    /// Whether what is worked out is kept at all.
    pub(super) fn keeps_answers(reads: &Reads) -> bool {
        reads.pass().is_some_and(|pass| pass.memo.is_some())
    }

    /// How deep an entry stands in the tree its list draws by a parent field, from the depths of
    /// the whole list: worked out by `measure` the first time a pass asks, and every time when
    /// nothing holds the document still. `None` for a node that is not one of the list's own.
    pub(super) fn depth_by_parent(
        reads: &Reads,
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
            addresses.zip(measure()).collect::<HashMap<usize, i64>>()
        };
        let mut kept = reads.pass().map(|pass| pass.depths.borrow_mut());
        match kept.as_mut().and_then(|kept| kept.as_mut()) {
            Some(kept) => kept
                .entry((list as *const OverseerNode as usize, tree.to_string(), key.to_string()))
                .or_insert_with(measured)
                .get(&entry)
                .copied(),
            None => measured().get(&entry).copied(),
        }
    }

    /// How many times on this thread the depths of a whole list were worked out: the answers are
    /// the same either way, so only a count can tell that they were kept.
    pub fn trees_measured() -> u64 {
        TREES_MEASURED.with(|n| n.get())
    }
}
