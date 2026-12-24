//! What each computed value was worked out from.
//!
//! Replaces a graph that tried to predict dependencies by reading formulas. That one got the easy
//! cases right - a field naming a sibling - and missed the two that matter in a real document:
//! an aggregate over a list contributed no edges at all, and an absolute path contributed none
//! either, so a day's totals looked independent of the meals they add up and every day's target
//! looked independent of the target it reads. A graph that is confidently incomplete is worse
//! than none, because what it misses is not recomputed and nobody is told.
//!
//! So this does not predict. It **records**: while a formula is being worked out, every path the
//! evaluator resolves on its behalf is noted against it. What comes out is what was actually read,
//! including the things no static reading could know - which entry of a keyed list a lookup
//! landed on, which branch of a conditional was taken.
//!
//! The recording is deliberately coarse in one direction and never in the other. Resolving
//! `intake` to run an aggregate over it records a dependency on the list, not on the particular
//! entries the aggregate touched: so a change anywhere in that list recomputes the aggregate,
//! which is more work than strictly needed and never less. Erring that way is the whole point -
//! recomputing something that did not need it costs time, and failing to recompute something that
//! did costs a wrong number that nothing reports.
//!
//! A list read only through what a lambda is handed is the one exception, and an exact one.
//! `cells().filter(|x| x/mine).count()` reads which entries the list holds - `Field#_entries` -
//! and the `mine` of each, recorded once for all of them as `Field/*/mine`. A change to a cell's
//! flag reaches neither, where a read of the whole board was reached by it, and on the
//! minesweeper board that was every cell's mine and neighbour count worked out again for a flag.
//! One cell of a grid named by its place, `Board.at(x, y)`, is exact too: which cells the grid
//! holds, `Board#_entries`, and the cell - or, for `Board.at(x, y)/alive`, only the field read
//! below it. Whatever reads an entry any other way - its own value, a lookup by key, an index -
//! reads the list whole, as before.
//!
//! # A path is a number while this is running
//!
//! Reads happen tens of millions of times in one resolve of a large document, and the first
//! version of this built a string for each, then cloned it into a set and again into every
//! enclosing frame. Recording cost four times the resolve it was watching.
//!
//! A path is now hashed straight from its segments - no string built - and carried as a number.
//! Its text is kept once, the first time that path is seen. The graph handed out at the end keeps
//! each path's text once too, and numbers of its own for the edges - see `Paths` - but it is
//! asked and answers in names: everything that reads a graph would rather have names than numbers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

/// A path, as it is carried while recording.
type PathId = u64;

thread_local! {
    /// The value currently being worked out, if any, and what it has read so far.
    ///
    /// A stack, because working one value out can require working out another - a formula read
    /// through a node whose own value is a formula. What the inner one read is settled when its
    /// frame closes rather than on every read - see `close_frame` and `reads_while`.
    static BEING_WORKED_OUT: RefCell<Vec<(PathId, Vec<PathId>)>> =
        const { RefCell::new(Vec::new()) };

    /// What each value read while it was worked out.
    static RECORDED: RefCell<HashMap<PathId, HashSet<PathId>>> = RefCell::new(HashMap::new());

    /// The text of every path seen, kept once.
    static NAMES: RefCell<HashMap<PathId, String>> = RefCell::new(HashMap::new());

    /// Whether to record at all. Off by default: evaluation happens in places that have nothing
    /// to do with building a graph, and paying for it there would be waste.
    static RECORDING: RefCell<bool> = const { RefCell::new(false) };
}

/// The same number for the same path, whether it arrives in segments or already joined.
///
/// Fed the bytes a joined path would have, so `["a", "b"]` and `"a/b"` cannot disagree - and they
/// must not, because a value is recorded under a joined name and looked up by the segments
/// something else resolved.
fn hash_segments(segments: &[String]) -> PathId {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (i, segment) in segments.iter().enumerate() {
        if i > 0 {
            hasher.write_u8(b'/');
        }
        hasher.write(segment.as_bytes());
    }
    hasher.finish()
}

fn hash_path(path: &str) -> PathId {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hasher.write(path.as_bytes());
    hasher.finish()
}

/// Remember a path's text against its number, the first time it is seen.
fn name_it(id: PathId, text: impl FnOnce() -> String) {
    NAMES.with(|names| {
        names.borrow_mut().entry(id).or_insert_with(text);
    });
}

/// What a name looked for at a document's top is called in the graph: `@top/me`. Not a path any
/// node can have.
///
/// Noted only while a mounted file is recorded on its own - see `recorded_apart`. A name a formula
/// finds nowhere above it is looked for at the top, and a host mounting the file has its contexts
/// beside that top: `me/handle` finds nothing in the file and the host's `me` in the host. So a
/// value that looked a name up there may read differently in a host, and one that never did reads
/// the same - see `Graph::reading_from_outside`.
pub const AT_THE_TOP: &str = "@top";

thread_local! {
    /// Whether to note the names looked for at the top - see `AT_THE_TOP`.
    static NOTING_THE_TOP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Note that the value being worked out looked for this name at the top of its document.
pub fn note_read_at_the_top(name: &str) {
    if !NOTING_THE_TOP.get() || !is_recording() {
        return;
    }
    note_read(&[AT_THE_TOP.to_string(), name.to_string()]);
}

/// Work something out on a recording of its own, and take it, whatever was being recorded around
/// it - which goes on afterwards as it stood. The names looked for at the top are noted in it.
///
/// For a mounted file read in the middle of a host's resolve, which a host's recording may be
/// around: what the file's formulas read is the file's, and the host records its own.
pub fn recorded_apart<T>(work: impl FnOnce() -> T) -> (T, Graph) {
    struct Outer {
        recording: bool,
        noting: bool,
        recorded: HashMap<PathId, HashSet<PathId>>,
        names: HashMap<PathId, String>,
        stack: Vec<(PathId, Vec<PathId>)>,
    }
    fn swap(outer: &mut Outer) {
        RECORDING.with(|on| std::mem::swap(&mut *on.borrow_mut(), &mut outer.recording));
        outer.noting = NOTING_THE_TOP.replace(outer.noting);
        RECORDED.with(|r| std::mem::swap(&mut *r.borrow_mut(), &mut outer.recorded));
        NAMES.with(|n| std::mem::swap(&mut *n.borrow_mut(), &mut outer.names));
        BEING_WORKED_OUT.with(|s| std::mem::swap(&mut *s.borrow_mut(), &mut outer.stack));
    }
    // Put back on the way out of a panic too, or the host's recording is lost and this one goes on.
    struct PutBack(Outer);
    impl Drop for PutBack {
        fn drop(&mut self) {
            swap(&mut self.0);
        }
    }
    let mut outer = Outer {
        recording: true,
        noting: true,
        recorded: HashMap::new(),
        names: HashMap::new(),
        stack: Vec::new(),
    };
    swap(&mut outer);
    let put_back = PutBack(outer);
    let out = work();
    let graph = take_recording();
    drop(put_back);
    (out, graph)
}

/// Start recording. Anything previously recorded is discarded.
pub fn start_recording() {
    RECORDING.with(|on| *on.borrow_mut() = true);
    RECORDED.with(|r| r.borrow_mut().clear());
    NAMES.with(|n| n.borrow_mut().clear());
    BEING_WORKED_OUT.with(|s| s.borrow_mut().clear());
}

/// Stop, and take what was recorded, as names.
pub fn take_recording() -> Graph {
    RECORDING.with(|on| *on.borrow_mut() = false);
    BEING_WORKED_OUT.with(|s| s.borrow_mut().clear());
    let recorded = RECORDED.with(|r| std::mem::take(&mut *r.borrow_mut()));
    let names = NAMES.with(|n| std::mem::take(&mut *n.borrow_mut()));

    // Back to names once, here, rather than millions of times while recording - and each name
    // once, however many values read it: putting a path together from its steps costs a look-up
    // a step - see `Paths`.
    let mut graph = Graph::default();
    let mut ids: HashMap<PathId, u32, std::hash::BuildHasherDefault<AlreadyHashed>> = HashMap::default();
    let mut id_of = |graph: &mut Graph, path: &PathId| -> Option<u32> {
        if let Some(&id) = ids.get(path) {
            return Some(id);
        }
        let id = graph.intern(names.get(path)?);
        ids.insert(*path, id);
        Some(id)
    };
    for (target, sources) in &recorded {
        let Some(target) = id_of(&mut graph, target) else { continue };
        graph.mark_value(target);
        let mut read: Vec<u32> = sources.iter().filter_map(|s| id_of(&mut graph, s)).collect();
        read.sort_unstable();
        read.dedup();
        graph.reads[target as usize] = read;
    }
    graph.finish();
    graph
}

/// A `PathId` is a hash already, so it is its own place in a table.
#[derive(Default)]
struct AlreadyHashed(u64);

impl std::hash::Hasher for AlreadyHashed {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ b as u64;
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Work something out and take what it read, as names.
pub fn recorded<T>(work: impl FnOnce() -> T) -> (T, Graph) {
    // Stopped on the way out of a panic too, or this thread goes on recording whatever it runs next.
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            if std::thread::panicking() {
                take_recording();
            }
        }
    }
    let _stop = Stop;
    start_recording();
    let out = work();
    (out, take_recording())
}

/// The same when `record` says so, and only the work otherwise.
pub fn recorded_if<T>(record: bool, work: impl FnOnce() -> T) -> (T, Option<Graph>) {
    if !record {
        return (work(), None);
    }
    let (out, graph) = recorded(work);
    (out, Some(graph))
}

pub fn is_recording() -> bool {
    RECORDING.with(|on| *on.borrow())
}

/// Note that a value is about to be worked out. The returned guard closes it.
pub struct WorkingOut(bool);

impl WorkingOut {
    pub fn value(path: &str) -> Self {
        if !is_recording() {
            return WorkingOut(false);
        }
        let id = hash_path(path);
        name_it(id, || path.to_string());
        BEING_WORKED_OUT.with(|s| s.borrow_mut().push((id, Vec::new())));
        // Recorded even when it reads nothing, so that "this value exists and depends on
        // nothing" can be told apart from "this value was never looked at".
        RECORDED.with(|r| {
            r.borrow_mut().entry(id).or_default();
        });
        WorkingOut(true)
    }
}

impl Drop for WorkingOut {
    fn drop(&mut self) {
        if self.0 {
            close_frame();
        }
    }
}

/// Note that the value being worked out read this path.
///
/// The hot one. No string is built unless this path has never been seen before.
pub fn note_read(segments: &[String]) {
    if !is_recording() || segments.is_empty() {
        return;
    }
    let id = hash_segments(segments);
    let first_time = BEING_WORKED_OUT.with(|stack| {
        let mut stack = stack.borrow_mut();
        let Some((target, reads)) = stack.last_mut() else {
            return false;
        };
        if *target == id {
            return false; // reading itself says nothing
        }
        reads.push(id);
        true
    });
    if first_time {
        name_it(id, || segments.join("/"));
    }
}

/// The step that stands for every entry of a list: `meals/*/kcal` is the `kcal` of each meal.
pub const EVERY_ENTRY: &str = "*";

/// What is read of a list whose entries are only reached one by one: which entries it holds,
/// `meals#_entries`, and nothing of what is in them.
pub const ENTRIES: &str = "#_entries";

/// Note that the value being worked out read the same path below every entry of a list:
/// `list/*/below`, or `list/*` for the entry itself.
///
/// For a lambda run over a list. Each entry it is handed is read through the same steps, so
/// one path says it for all of them, and a change to one entry's field reaches what read that
/// field and not whatever read anything else in the list - see `Graph::cascade`.
pub fn note_read_of_every_entry(list: &[String], below: &[String]) {
    if !is_recording() || list.is_empty() {
        return;
    }
    let tail = std::iter::once(EVERY_ENTRY).chain(below.iter().map(String::as_str));
    note_read_of(list, tail, "");
}

/// Note that the value being worked out read which entries a list holds - see `ENTRIES`.
pub fn note_read_of_entries(list: &[String]) {
    if !is_recording() || list.is_empty() {
        return;
    }
    note_read_of(list, std::iter::empty(), ENTRIES);
}

/// `note_read` for a path given in pieces, hashed as the joined path would be.
fn note_read_of<'s>(head: &'s [String], tail: impl Iterator<Item = &'s str> + Clone, suffix: &str) {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (i, segment) in head.iter().map(String::as_str).chain(tail.clone()).enumerate() {
        if i > 0 {
            hasher.write_u8(b'/');
        }
        hasher.write(segment.as_bytes());
    }
    hasher.write(suffix.as_bytes());
    let id = hasher.finish();
    let first_time = BEING_WORKED_OUT.with(|stack| {
        let mut stack = stack.borrow_mut();
        let Some((_, reads)) = stack.last_mut() else {
            return false;
        };
        reads.push(id);
        true
    });
    if first_time {
        name_it(id, || {
            let mut text = head.iter().map(String::as_str).chain(tail).collect::<Vec<_>>().join("/");
            text.push_str(suffix);
            text
        });
    }
}

/// Close the innermost frame: write what it read against its own name, and hand the same reads to
/// the frame above - a plot's to the chart it is drawn on, whose bounds are worked out from them.
fn close_frame() {
    if let Some(reads) = settle_frame() {
        BEING_WORKED_OUT.with(|s| {
            if let Some((_, above)) = s.borrow_mut().last_mut() {
                above.extend(reads);
            }
        });
    }
}

/// Take the innermost frame off, write what it read against its own name, and give the reads back.
fn settle_frame() -> Option<Vec<PathId>> {
    let (target, reads) = BEING_WORKED_OUT.with(|s| s.borrow_mut().pop())?;
    RECORDED.with(|r| {
        r.borrow_mut().entry(target).or_default().extend(reads.iter().copied());
    });
    Some(reads)
}

/// Work a formula out under a name of its own, its `formula_key`, and note that name as read by
/// whatever asked. Gives the name back for a memo to keep with the answer and note again, with
/// `note_read_of_formula`, each time it hands the answer out. Gives nothing when not recording,
/// and does not build the name.
///
/// Only the name goes up, and not what the formula read: `Graph::cascade` goes from what changed
/// to the formula and from the formula to what asked for it. Handed the reads themselves, the
/// first of a chain of values was recorded as reading everything the rest of it read, and a
/// running balance kept newest first had as many edges as the square of its length.
pub fn reads_while<T>(name: impl FnOnce() -> String, work: impl FnOnce() -> T) -> (T, Option<FormulaRead>) {
    if !is_recording() {
        return (work(), None);
    }
    let named = name();
    let id = hash_path(&named);
    name_it(id, || named);
    BEING_WORKED_OUT.with(|s| s.borrow_mut().push((id, Vec::new())));
    let out = work();
    settle_frame();
    let read = FormulaRead(id);
    note_read_of_formula(read);
    (out, Some(read))
}

/// A formula worked out while recording, as a memo holds it. It names something only in the
/// recording it was made in, which the pass that keeps the memo is inside of.
#[derive(Clone, Copy, Debug)]
pub struct FormulaRead(PathId);

/// Note that the value being worked out read this formula's answer.
pub fn note_read_of_formula(FormulaRead(id): FormulaRead) {
    if !is_recording() {
        return;
    }
    BEING_WORKED_OUT.with(|stack| {
        if let Some((target, reads)) = stack.borrow_mut().last_mut() {
            // Reading itself says nothing.
            if *target != id {
                reads.push(id);
            }
        }
    });
}

/// Work something out without anything it reads counting as read by what is being worked out.
///
/// For an entry of a list worked out because an aggregate over the list read it before the
/// resolver got to it. The aggregate has read the list, which covers every entry in it, and the
/// entry is recorded under its own name as it is worked out - so handing its reads up as well
/// only made the aggregate depend on the whole of what every entry depends on, and the food
/// tracker's graph half as big again for no edge the cascade did not already have.
pub fn apart<T>(work: impl FnOnce() -> T) -> T {
    if !is_recording() {
        return work();
    }
    BEING_WORKED_OUT.with(|s| s.borrow_mut().push((APART, Vec::new())));
    let out = work();
    // Taken off unrecorded: what is inside kept its own reads under its own names.
    BEING_WORKED_OUT.with(|s| {
        s.borrow_mut().pop();
    });
    out
}

/// Work something out with nothing recorded, whatever was being recorded around it: work done
/// for another purpose in the middle of a recording - see `resolver::see_contexts_as_asked`.
pub fn unrecorded<T>(work: impl FnOnce() -> T) -> T {
    let was = RECORDING.with(|on| std::mem::replace(&mut *on.borrow_mut(), false));
    let out = work();
    RECORDING.with(|on| *on.borrow_mut() = was);
    out
}

/// The frame `apart` opens. Named by no path, so nothing is ever recorded against it.
const APART: PathId = 0;

/// The step a path takes below `list`, and the rest of it: `list/Task__3/title#_computed_value` is
/// `Task__3` and `/title#_computed_value`. Nothing when the path is not under `list`.
///
/// A step ends where the next one starts, where a worked-out value is named, or where a formula is
/// named - see `formula_key`. An entry's name holds none of these.
pub fn entry_step<'a>(path: &'a str, list: &str) -> Option<(&'a str, &'a str)> {
    let below = path.strip_prefix(list)?.strip_prefix('/')?;
    let end = below.find(['/', '#', '$']).unwrap_or(below.len());
    Some((&below[..end], &below[end..]))
}

/// A graph's paths, each held once and known by its place in the table.
///
/// The same path is read by many values and reads many itself, and a graph used to keep its text
/// once for every edge in each direction: on a generated tracker of a few hundred items that was
/// 30 MB of graph for 5 MB of distinct paths. Everything else holds the path's number.
///
/// A path is held as the path above it and its last step, and each step's text once: the paths of
/// a list's entries are the same few dozen steps below each entry's own, and held whole they were
/// most of the graph - 71 MB of a catalogue of 10,000 foods, whose every path is
/// `food_catalog/Catalog/[food_n]/...`. Steps are what a path holds between its slashes, so taking
/// a path apart at them and joining the steps back gives the same text whatever it says.
///
/// A path is never taken out: an entry followed out leaves its text behind, with nothing reading
/// it and nothing it reads, and the next graph worked out from the text starts without it.
#[derive(Debug, Default, Clone)]
struct Paths {
    /// Every step's text, all in one string.
    step_text: String,
    /// Where each step's text is in `step_text`: its start and its length.
    step_spans: Vec<(u32, u32)>,
    /// Every step's number, found by its text.
    step_ids: hashbrown::HashTable<u32>,
    /// Each path: the number of the path above it - `TOP` for a path of one step - and of its
    /// last step.
    nodes: Vec<(u32, u32)>,
    /// Every path's number, found by what it is made of.
    ids: hashbrown::HashTable<u32>,
}

/// What a path of one step has above it.
const TOP: u32 = u32::MAX;

/// The name a formula is recorded under: its node's path, a `$`, and a digest of its text.
///
/// It was the text itself, and a formula's text is repeated on every node made from the template
/// that has it: on the food tracker each meal recorded its Nutri-Score grade under two keys of a
/// kilobyte each, and the text after the `$` came to 15% of the whole graph. Nothing reads the
/// text back out of a key - a key only has to tell one formula of a node from another, and the
/// node is what is before the `$` - so sixteen hex digits do.
pub fn formula_key(path: &str, formula: &str) -> String {
    format!("{}${:016x}", path, hash_text(formula))
}

fn hash_text(text: &str) -> u64 {
    use std::hash::Hasher;
    let mut hasher = twox_hash::XxHash64::with_seed(0);
    hasher.write(text.as_bytes());
    hasher.finish()
}

fn text_of<'a>(text: &'a str, spans: &[(u32, u32)], id: u32) -> &'a str {
    let (start, len) = spans[id as usize];
    &text[start as usize..(start + len) as usize]
}

/// A path's place in `Paths::ids`, by the path above it and its last step.
fn hash_node(above: u32, step: u32) -> u64 {
    // The table reads the high bits as well as the low, and a multiply spreads both halves over
    // them.
    (((above as u64) << 32) | step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

impl Paths {
    fn len(&self) -> usize {
        self.nodes.len()
    }

    /// The path's text, put together from its steps.
    fn get(&self, id: u32) -> String {
        let mut out = String::new();
        self.write(id, &mut out);
        out
    }

    fn write(&self, id: u32, out: &mut String) {
        let (above, step) = self.nodes[id as usize];
        if above != TOP {
            self.write(above, out);
            out.push('/');
        }
        out.push_str(text_of(&self.step_text, &self.step_spans, step));
    }

    /// Whether a step below the first starts with `*`: whether the text holds `/*`, without
    /// putting it together.
    fn has_every_entry_step(&self, id: u32) -> bool {
        let (mut above, mut step) = self.nodes[id as usize];
        while above != TOP {
            if text_of(&self.step_text, &self.step_spans, step).starts_with('*') {
                return true;
            }
            (above, step) = self.nodes[above as usize];
        }
        false
    }

    fn find_step(&self, step: &str) -> Option<u32> {
        self.step_ids
            .find(hash_text(step), |&id| text_of(&self.step_text, &self.step_spans, id) == step)
            .copied()
    }

    fn find_node(&self, above: u32, step: u32) -> Option<u32> {
        let nodes = &self.nodes;
        self.ids.find(hash_node(above, step), |&id| nodes[id as usize] == (above, step)).copied()
    }

    fn find(&self, path: &str) -> Option<u32> {
        let mut at = TOP;
        for step in path.split('/') {
            at = self.find_node(at, self.find_step(step)?)?;
        }
        Some(at)
    }

    /// The path of the node a recorded key belongs to, as `Graph::node_of` names it, or the key
    /// itself when no path here is that node's.
    fn node_of(&self, id: u32) -> u32 {
        let (above, step) = self.nodes[id as usize];
        let text = text_of(&self.step_text, &self.step_spans, step);
        let node = Graph::node_of(text);
        if node.len() == text.len() {
            return id;
        }
        self.find_step(node).and_then(|step| self.find_node(above, step)).unwrap_or(id)
    }

    fn intern_step(&mut self, step: &str) -> u32 {
        let Paths { step_text: text, step_spans: spans, step_ids: ids, .. } = self;
        let hash = hash_text(step);
        if let Some(&id) = ids.find(hash, |&id| text_of(text, spans, id) == step) {
            return id;
        }
        let id = spans.len() as u32;
        spans.push((text.len() as u32, step.len() as u32));
        text.push_str(step);
        ids.insert_unique(hash, id, |&other| hash_text(text_of(text, spans, other)));
        id
    }

    fn intern(&mut self, path: &str) -> u32 {
        let mut at = TOP;
        for step in path.split('/') {
            at = self.intern_below(at, step);
        }
        at
    }

    /// The path that is `above` and then `step`.
    fn intern_below(&mut self, above: u32, step: &str) -> u32 {
        let step = self.intern_step(step);
        if let Some(id) = self.find_node(above, step) {
            return id;
        }
        let id = self.nodes.len() as u32;
        self.nodes.push((above, step));
        let nodes = &self.nodes;
        self.ids.insert_unique(hash_node(above, step), id, |&other| {
            let (above, step) = nodes[other as usize];
            hash_node(above, step)
        });
        id
    }

    /// This table's number for each path of `other`, by `other`'s numbers, every one of them put
    /// in here that was not. A path's own number is always above the number of the path above it,
    /// which is put in first.
    fn intern_all(&mut self, other: &Paths) -> Vec<u32> {
        let mut ids: Vec<u32> = Vec::with_capacity(other.nodes.len());
        for &(above, step) in &other.nodes {
            let above = if above == TOP { TOP } else { ids[above as usize] };
            ids.push(self.intern_below(above, text_of(&other.step_text, &other.step_spans, step)));
        }
        ids
    }

    /// Gives back the room growth left over.
    fn shrink(&mut self) {
        self.step_text.shrink_to_fit();
        self.step_spans.shrink_to_fit();
        self.nodes.shrink_to_fit();
        let Paths { step_text, step_spans, step_ids, nodes, ids } = self;
        step_ids.shrink_to_fit(|&id| hash_text(text_of(step_text, step_spans, id)));
        ids.shrink_to_fit(|&id| {
            let (above, step) = nodes[id as usize];
            hash_node(above, step)
        });
    }

    fn bytes(&self) -> usize {
        // A table of `n` buckets holds a number per bucket, a control byte per bucket and one
        // group's width more; it holds up to seven eighths of its buckets before it grows.
        let table = |capacity: usize| {
            let buckets = if capacity == 0 { 0 } else { (capacity * 8 / 7).next_power_of_two() };
            if buckets == 0 { 0 } else { buckets * (std::mem::size_of::<u32>() + 1) + 16 }
        };
        self.step_text.capacity()
            + self.step_spans.capacity() * std::mem::size_of::<(u32, u32)>()
            + self.nodes.capacity() * std::mem::size_of::<(u32, u32)>()
            + table(self.step_ids.capacity())
            + table(self.ids.capacity())
    }
}

/// Add these to a sorted list of numbers, keeping it sorted and each number in it once.
fn union_into(list: &mut Vec<u32>, mut more: Vec<u32>) {
    if more.is_empty() {
        return;
    }
    more.sort_unstable();
    more.dedup();
    if list.is_empty() {
        *list = more;
        return;
    }
    if list.last() < more.first() {
        list.extend(more);
        return;
    }
    list.extend(more);
    list.sort_unstable();
    list.dedup();
}

/// What was read by what, and the other way round.
#[derive(Debug, Default, Clone)]
pub struct Graph {
    paths: Paths,
    /// Whether each path is a value that was recorded - one that read nothing included.
    is_value: Vec<bool>,
    values: usize,
    /// For each path that is a value, everything it read, sorted.
    reads: Vec<Vec<u32>>,
    /// For each path, every value that read it, sorted.
    read_by: Vec<Vec<u32>>,
    /// Every list something read below each of its entries, `list/*/...` - see `cascade`.
    every_entry_of: HashSet<String>,
    /// What `measured` gave the last time the graph changed - see `footprint`.
    bytes: usize,
}

impl Graph {
    fn intern(&mut self, path: &str) -> u32 {
        let id = self.paths.intern(path);
        // A new path may bring the paths above it in with it, each a number of its own.
        let len = self.paths.len();
        self.is_value.resize(len, false);
        self.reads.resize_with(len, Vec::new);
        self.read_by.resize_with(len, Vec::new);
        id
    }

    fn mark_value(&mut self, id: u32) {
        if !self.is_value[id as usize] {
            self.is_value[id as usize] = true;
            self.values += 1;
        }
    }

    /// Made from what each value read, given by name.
    fn from_named<'a>(reads: impl IntoIterator<Item = (&'a str, Vec<&'a str>)>) -> Self {
        let mut graph = Graph::default();
        for (value, sources) in reads {
            let target = graph.intern(value);
            graph.mark_value(target);
            let mut read: Vec<u32> = sources.into_iter().map(|s| graph.intern(s)).collect();
            read.sort_unstable();
            read.dedup();
            graph.reads[target as usize] = read;
        }
        graph.finish();
        graph
    }

    /// Settle what is worked out from `reads`: the other direction, the lists read below every
    /// entry, and the size.
    fn finish(&mut self) {
        // Values in the order of their numbers, so every list comes out sorted.
        for target in 0..self.reads.len() {
            for at in 0..self.reads[target].len() {
                let source = self.reads[target][at];
                self.read_by[source as usize].push(target as u32);
            }
        }
        self.find_reads_of_every_entry();
        self.shrink();
        self.bytes = self.measured();
    }

    /// Give back the room the graph's growth left over. A recording grows its path text and its
    /// lists by doubling, so up to half of each was room nothing would use: on the food tracker
    /// a graph of 6 MB of paths and edges held 10, and the cache decides what to keep by the 10.
    fn shrink(&mut self) {
        self.paths.shrink();
        for list in self.reads.iter_mut().chain(self.read_by.iter_mut()) {
            list.shrink_to_fit();
        }
        self.reads.shrink_to_fit();
        self.read_by.shrink_to_fit();
        self.is_value.shrink_to_fit();
    }

    /// The graph as it is stored: what each value read, and nothing else, since the other
    /// direction is cheaper to work out again than to store and read back.
    pub fn into_reads(self) -> HashMap<String, HashSet<String>> {
        (0..self.reads.len() as u32)
            .filter(|&id| self.is_value[id as usize])
            .map(|id| {
                let read = self.reads[id as usize].iter().map(|&s| self.paths.get(s)).collect();
                (self.paths.get(id), read)
            })
            .collect()
    }

    /// A graph stored with `into_reads`, as it was.
    pub fn from_stored(reads: HashMap<String, HashSet<String>>) -> Self {
        Self::from_named(
            reads
                .iter()
                .map(|(value, sources)| (value.as_str(), sources.iter().map(String::as_str).collect())),
        )
    }

    /// The list a read of `list/*/...` is below, if it is one.
    fn every_entry_read_of(path: &str) -> Option<&str> {
        // Asked of every path of a graph, and almost none holds one.
        path.find("/*")?;
        let node = Self::node_of(path);
        let at = node.find("/*")?;
        let after = &node[at + 2..];
        (after.is_empty() || after.starts_with('/')).then(|| &node[..at])
    }

    fn find_reads_of_every_entry(&mut self) {
        self.every_entry_of = (0..self.read_by.len() as u32)
            .filter(|&id| !self.read_by[id as usize].is_empty() && self.paths.has_every_entry_step(id))
            .filter_map(|id| Self::every_entry_read_of(&self.paths.get(id)).map(str::to_string))
            .collect();
    }

    pub fn is_empty(&self) -> bool {
        self.values == 0
    }

    /// How many values were recorded.
    pub fn len(&self) -> usize {
        self.values
    }

    /// Every value that was recorded, for looking around a graph rather than asking it about a
    /// path you already knew.
    pub fn values(&self) -> Vec<String> {
        (0..self.reads.len() as u32)
            .filter(|&id| self.is_value[id as usize])
            .map(|id| self.paths.get(id))
            .collect()
    }

    /// What this value was worked out from.
    pub fn reads(&self, value: &str) -> Vec<String> {
        self.paths
            .find(value)
            .map(|id| self.reads[id as usize].iter().map(|&s| self.paths.get(s)).collect())
            .unwrap_or_default()
    }

    /// The values that read this path.
    fn readers(&self, path: &str) -> &[u32] {
        match self.paths.find(path) {
            Some(id) => &self.read_by[id as usize],
            None => &[],
        }
    }

    /// Roughly what this graph occupies.
    ///
    /// Worth knowing because it is not a rounding error beside the document it describes: a cache
    /// that counted only the tree would keep more than it meant to.
    ///
    /// Kept rather than counted on every put: the cache measures an entry on every put, and a
    /// press puts the graph back after following it. Counted again whenever the graph changes -
    /// made, merged into, or its entries followed - which costs a pass over its paths' numbers
    /// and none over their text.
    pub fn footprint(&self) -> usize {
        self.bytes
    }

    /// What `footprint` keeps, counted now: what each part of the graph holds allocated.
    pub fn measured(&self) -> usize {
        let lists = |side: &Vec<Vec<u32>>| -> usize {
            side.capacity() * std::mem::size_of::<Vec<u32>>()
                + side.iter().map(|l| l.capacity() * std::mem::size_of::<u32>()).sum::<usize>()
        };
        let every_entry = if self.every_entry_of.is_empty() {
            0
        } else {
            (self.every_entry_of.capacity() * 8 / 7).next_power_of_two() * (std::mem::size_of::<String>() + 1)
                + self.every_entry_of.iter().map(String::capacity).sum::<usize>()
        };
        self.paths.bytes() + self.is_value.capacity() + lists(&self.reads) + lists(&self.read_by) + every_entry
    }

    pub fn reads_the_clock(&self) -> bool {
        !self.readers(crate::formula_evaluator::CLOCK).is_empty()
    }

    /// The nodes of a mounted file whose values may read differently in a host that has contexts
    /// of these names beside its top: those that looked one of them up at the top, or read the
    /// clock - which a host reads later than the file was - and everything worked out from them.
    /// Every other value the file worked out on its own is what the host would work out again.
    pub fn reading_from_outside(&self, names: &[String]) -> HashSet<String> {
        let changed: Vec<String> = names
            .iter()
            .map(|name| format!("{}/{}", AT_THE_TOP, name))
            .chain(std::iter::once(crate::formula_evaluator::CLOCK.to_string()))
            .collect();
        self.nodes_to_work_out_again(&changed).into_iter().collect()
    }

    /// Which of these names something read under, from outside every one of them: the contexts
    /// of the environment - `theme`, `mode`, `me` - a document's values were worked out from.
    ///
    /// A context's copy reads the others - the theme reads `mode` - and that is no value of the
    /// document's: what is inside a copy is worked out again wherever the document is handed to
    /// someone who sees it otherwise - see `document_cache`. A value outside them that read one is
    /// worked out from it, and holds only for whoever sees it the same. A copy is a step of a path
    /// below wherever it was put, so any step counts: a read of `project/Items/Item__3/theme/text`
    /// is the theme's as much as one of `theme/text`. What the copy's value was worked out from is
    /// followed too, so a value that read the theme leans on `me` when the theme's own did.
    pub fn names_read_from_outside(&self, names: &[String]) -> Vec<String> {
        // Which name each path is under, told by its steps' numbers rather than its text: this is
        // asked after every write. A path's own number is above that of the path above it.
        let step_names: Vec<Option<usize>> = (0..self.paths.step_spans.len() as u32)
            .map(|id| {
                let step = text_of(&self.paths.step_text, &self.paths.step_spans, id);
                let step = step.split(['#', '$']).next().unwrap_or(step);
                names.iter().position(|name| name == step)
            })
            .collect();
        let mut within: Vec<Option<usize>> = Vec::with_capacity(self.paths.len());
        for &(above, step) in &self.paths.nodes {
            let above = if above == TOP { None } else { within[above as usize] };
            within.push(above.or(step_names[step as usize]));
        }
        // From each value outside to what it read, and on through what that was worked out from
        // inside the copies: a title in the theme's colour holds who is looking when the theme
        // asks who that is.
        let mut found = vec![false; names.len()];
        let mut seen = vec![false; self.paths.len()];
        let mut inside: Option<HashMap<u32, Vec<u32>>> = None;
        let mut queue: Vec<u32> = (0..self.reads.len() as u32)
            .filter(|&id| self.is_value[id as usize] && within[id as usize].is_none())
            .collect();
        while let Some(value) = queue.pop() {
            for &source in &self.reads[value as usize] {
                let Some(at) = within[source as usize] else { continue };
                if std::mem::replace(&mut seen[source as usize], true) {
                    continue;
                }
                found[at] = true;
                let inside = inside.get_or_insert_with(|| self.values_by_node(&within));
                if let Some(values) = inside.get(&self.paths.node_of(source)) {
                    queue.extend(values);
                }
            }
            if found.iter().all(|f| *f) {
                break;
            }
        }
        names.iter().zip(found).filter(|(_, f)| *f).map(|(name, _)| name.clone()).collect()
    }

    /// The values that are `within` something, by the path of their node and by every path above
    /// it that is within it too: reading a node whole reads what is under it.
    fn values_by_node(&self, within: &[Option<usize>]) -> HashMap<u32, Vec<u32>> {
        let mut by_node: HashMap<u32, Vec<u32>> = HashMap::new();
        for value in (0..self.reads.len() as u32).filter(|&id| self.is_value[id as usize]) {
            let mut at = self.paths.node_of(value);
            while at != TOP && within[at as usize].is_some() {
                by_node.entry(at).or_default().push(value);
                at = self.paths.nodes[at as usize].0;
            }
        }
        by_node
    }

    /// The node a recorded key belongs to.
    ///
    /// A key is a path and a parameter joined by `#` - but a path segment can carry a `#` of its
    /// own, because the resolver tells duplicate siblings apart that way: the second unnamed div
    /// is `div#2`. Splitting on the first `#` turns `project/div#2/points_open#_computed_value`
    /// into `project/div`, which names a different node, and an edit then recomputes the wrong
    /// thing and leaves the right thing stale. The parameter is always last and always begins
    /// `_computed`.
    ///
    /// A formula is recorded as well, under its node and a digest of its text - `path$digest`, see
    /// `formula_key` - and belongs to the node its path names. No path holds a `$`.
    pub fn node_of(key: &str) -> &str {
        let key = match key.find('$') {
            Some(at) => &key[..at],
            None => key,
        };
        match key.rfind("#_computed") {
            Some(at) => &key[..at],
            None => key,
        }
    }

    /// The nodes that have to be worked out again when these paths change.
    ///
    /// The same answer as `cascade`, with the shadow keys dropped: a node is the unit the resolver
    /// deals in, and asking it to redo one is asking it to redo all of that node's values. The
    /// changed paths are included, because whatever changed has to be reconsidered too - an edit to
    /// a field with a fallback changes which of them applies.
    pub fn nodes_to_work_out_again(&self, changed: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for key in changed.iter().cloned().chain(self.cascade(changed)) {
            let node = Self::node_of(&key).to_string();
            if seen.insert(node.clone()) {
                out.push(node);
            }
        }
        out
    }

    /// Take in what a later, smaller resolve recorded, keeping everything already known.
    ///
    /// A union. A value keeps every source it was ever seen reading and gains the ones it reads
    /// now, so a formula that has started reading something new - `flag ? b : c` once `flag` is
    /// off - is found from `c` afterwards, which it was not while the graph stayed as the open
    /// recorded it. Replacing a value's sources with the newer ones was tried and lost edges: a
    /// value reached but settled without reading again came back with fewer sources than it has,
    /// and two presses in, the cascade stopped reaching it. A source it no longer reads costs a
    /// value worked out that did not need to be, which is time and never a wrong answer.
    pub fn merge(&mut self, newer: Graph) {
        // The newer graph's numbers, as this one numbers the same paths.
        let ids = self.paths.intern_all(&newer.paths);
        let len = self.paths.len();
        self.is_value.resize(len, false);
        self.reads.resize_with(len, Vec::new);
        self.read_by.resize_with(len, Vec::new);
        let mut readers: HashMap<u32, Vec<u32>> = HashMap::new();
        for (value, read) in newer.reads.into_iter().enumerate() {
            if !newer.is_value[value] {
                continue;
            }
            let target = ids[value];
            self.mark_value(target);
            let read: Vec<u32> = read.into_iter().map(|s| ids[s as usize]).collect();
            for &source in &read {
                readers.entry(source).or_default().push(target);
            }
            union_into(&mut self.reads[target as usize], read);
        }
        for (source, values) in readers {
            let path = if self.paths.has_every_entry_step(source) { self.paths.get(source) } else { String::new() };
            if let Some(list) = Self::every_entry_read_of(&path) {
                if !self.every_entry_of.contains(list) {
                    self.every_entry_of.insert(list.to_string());
                }
            }
            union_into(&mut self.read_by[source as usize], values);
        }
        self.bytes = self.measured();
    }

    /// Every path under this one that something read - the fields of an entry, say, which the
    /// cascade from the entry itself does not reach, since it walks up from a change and never
    /// down. For an entry taken out: whatever read one of its fields read something now gone.
    pub fn read_under(&self, at: &str) -> Vec<String> {
        (0..self.read_by.len() as u32)
            .filter(|&id| !self.read_by[id as usize].is_empty())
            .map(|id| self.paths.get(id))
            .filter(|path| entry_step(path, at).is_some())
            .collect()
    }

    /// The nodes outside every one of these paths that read something at or under one of them, in
    /// one look over the graph: what reads the days a calendar holds, from outside each day.
    pub fn read_from_outside_of(&self, ats: &[String]) -> Vec<String> {
        if ats.is_empty() {
            return Vec::new();
        }
        let ats: HashSet<&str> = ats.iter().map(String::as_str).collect();
        let within = |key: &str| {
            let node = Self::node_of(key);
            ats.contains(node) || node.match_indices('/').any(|(at, _)| ats.contains(&node[..at]))
        };
        // Asked once a path rather than once an edge.
        let mut seen: Vec<Option<bool>> = vec![None; self.paths.len()];
        let mut within_id = |id: u32| *seen[id as usize].get_or_insert_with(|| within(&self.paths.get(id)));
        let mut found: Vec<String> = Vec::new();
        let mut named: HashSet<String> = HashSet::new();
        for value in 0..self.reads.len() as u32 {
            if !self.is_value[value as usize] || within_id(value) {
                continue;
            }
            if self.reads[value as usize].iter().any(|&source| within_id(source)) {
                let path = self.paths.get(value);
                let node = Self::node_of(&path);
                if !named.contains(node) {
                    named.insert(node.to_string());
                    found.push(node.to_string());
                }
            }
        }
        found
    }

    /// What `read_under` gives for each of these, in one look over the graph: asked of every day
    /// a calendar holds, one look each was most of what following a step of it cost.
    pub fn read_under_any(&self, ats: &[String]) -> Vec<String> {
        if ats.is_empty() {
            return Vec::new();
        }
        let ats: HashSet<&str> = ats.iter().map(String::as_str).collect();
        (0..self.read_by.len() as u32)
            .filter(|&id| !self.read_by[id as usize].is_empty())
            .map(|id| self.paths.get(id))
            .filter(|path| path.match_indices('/').any(|(at, _)| ats.contains(&path[..at])))
            .collect()
    }

    /// Carry what the graph knows about a list's entries to where they are now.
    ///
    /// The entries in `gone` were taken out: what they worked out goes with them, and so does every
    /// mention of them as something read, or a cascade would go on naming values that are not
    /// there - and, once a survivor takes the name, values that are somewhere else. Each entry in
    /// `renamed` is called by its new name, which a list naming its entries by place gives every
    /// entry after one taken out or put in ahead of it - see `resolver::name_entries_as_parsed`.
    /// All at once, so an entry can take the name another has just given up.
    ///
    /// Both are named by the step below `list`, as the graph knew them before the change.
    pub fn follow_entries(
        &mut self,
        list: &str,
        gone: &HashSet<String>,
        renamed: &HashMap<String, String>,
    ) {
        if gone.is_empty() && renamed.is_empty() {
            return;
        }
        // What becomes of each path that moves: `None` when it went, the new path when it moved.
        // Only paths something read or that read something: the rest are text left behind.
        let mut moves: Vec<(u32, Option<String>)> = Vec::new();
        for id in 0..self.paths.len() as u32 {
            let i = id as usize;
            if !self.is_value[i] && self.reads[i].is_empty() && self.read_by[i].is_empty() {
                continue;
            }
            let path = self.paths.get(id);
            let Some((step, rest)) = entry_step(&path, list) else {
                continue;
            };
            if gone.contains(step) {
                moves.push((id, None));
            } else if let Some(to) = renamed.get(step) {
                moves.push((id, Some(format!("{}/{}{}", list, to, rest))));
            }
        }
        if moves.is_empty() {
            return;
        }
        let moves: Vec<(u32, Option<u32>)> =
            moves.into_iter().map(|(id, to)| (id, to.map(|to| self.intern(&to)))).collect();
        let mut fate: Vec<Option<Option<u32>>> = vec![None; self.paths.len()];
        for &(id, to) in &moves {
            fate[id as usize] = Some(to);
        }
        // Every moving path's own lists taken first, then put where it went, so that one can take
        // a name another gives up in the same change.
        #[allow(clippy::type_complexity, reason = "read once, by name, in the loop below")]
        let taken: Vec<(Option<u32>, bool, Vec<u32>, Vec<u32>)> = moves
            .iter()
            .map(|&(id, to)| {
                let i = id as usize;
                let was_value = std::mem::replace(&mut self.is_value[i], false);
                if was_value {
                    self.values -= 1;
                }
                (to, was_value, std::mem::take(&mut self.reads[i]), std::mem::take(&mut self.read_by[i]))
            })
            .collect();
        for (to, was_value, read, read_by) in taken {
            let Some(to) = to else { continue };
            if was_value {
                self.mark_value(to);
            }
            union_into(&mut self.reads[to as usize], read);
            union_into(&mut self.read_by[to as usize], read_by);
        }
        // Then every mention of a moving path, wherever it is.
        for side in [&mut self.reads, &mut self.read_by] {
            for others in side.iter_mut() {
                if !others.iter().any(|&o| fate[o as usize].is_some()) {
                    continue;
                }
                let carried: Vec<u32> = others
                    .drain(..)
                    .filter_map(|o| match fate[o as usize] {
                        None => Some(o),
                        Some(to) => to,
                    })
                    .collect();
                union_into(others, carried);
            }
        }
        // A list inside an entry moves with it, `meals/Meal__4/parts/*/kcal` included.
        self.find_reads_of_every_entry();
        self.bytes = self.measured();
    }

    /// Everything that has to be worked out again when these paths change, nearest first.
    ///
    /// A value that read a path depends on it; so does a value that read anything *under* it,
    /// because a list is read as a whole and its entries are what changed. So does one that read
    /// the same field of every entry of a list, `list/*/field`, when one entry's field changed;
    /// and one that read which entries a list holds, `list#_entries`, when the list itself is
    /// what changed. The changed paths themselves are not included - the caller already has those.
    pub fn cascade(&self, changed: &[String]) -> Vec<String> {
        let mut seen = vec![false; self.paths.len()];
        let mut order: Vec<u32> = Vec::new();
        // Owned, since a path's text is put together from its steps when it is asked for - see
        // `Paths`.
        let mut queue: VecDeque<String> = changed.iter().cloned().collect();
        let mut taken: HashSet<String> = HashSet::new();
        // The same for what read which entries a list holds, by the list's step.
        let mut taken_entries: HashSet<String> = HashSet::new();

        while let Some(path) = queue.pop_front() {
            let path = path.as_str();
            // The path, the node it belongs to, then that node's containers. A formula's key
            // carries its text, which has slashes of its own, so its containers are those of its
            // node.
            //
            // The node, because a value to be worked out again is a node's value, and what read
            // the node read it. Its key - `t/total#_computed_value` - is what the cascade holds,
            // while a reader records the node, `t/total`, and stopping at the key would end the
            // chain there. A reader that had `total` worked out on the spot reads its formula's key
            // as well - see `reads_while` - and one that found it stored reads the node alone.
            let node = Self::node_of(path);
            let mut steps: Vec<&str> = vec![path];
            if node != path {
                steps.push(node);
            }
            let mut walk = node;
            while let Some(cut) = walk.rfind('/') {
                walk = &walk[..cut];
                steps.push(walk);
            }
            let mut reach = |key: &str| {
                for &dependent in self.readers(key) {
                    if !seen[dependent as usize] {
                        seen[dependent as usize] = true;
                        order.push(dependent);
                        queue.push_back(self.paths.get(dependent));
                    }
                }
            };
            // What read only which entries a list holds is reached from the list itself - an
            // entry made or taken out names it - and not from a change inside one of them, which
            // is the point: `cells().filter(|x| x/mine).count()` has nothing to do with a cell's
            // flag. Taken apart from the walk below, which can have passed the list on its way
            // up from an earlier change.
            for step in &steps[..if node != path { 2 } else { 1 }] {
                if !taken_entries.contains(*step) {
                    taken_entries.insert(step.to_string());
                    reach(&format!("{}{}", step, ENTRIES));
                }
            }
            for (at, step) in steps.iter().enumerate() {
                if taken.contains(*step) {
                    break;
                }
                taken.insert(step.to_string());
                reach(step);
                // What read the same field of every entry of a list above this step: from
                // `meals/Meal__4/kcal`, the readers of `meals/*/kcal`.
                for list in &steps[at + 1..] {
                    if self.every_entry_of.contains(*list) {
                        if let Some((_, rest)) = entry_step(step, list) {
                            reach(&format!("{}/{}{}", list, EVERY_ENTRY, rest));
                        }
                    }
                }
            }
        }
        order.into_iter().map(|id| self.paths.get(id)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_graph_of_paths_whose_ancestors_were_never_read_still_answers() {
        let graph = Graph::from_named([
            ("t/Items/[a]/total#_computed_value", vec!["t/Items/[a]/parts/x", "t/Items/[a]/parts/y"]),
            ("t/sum#_computed_value", vec!["t/Items/[a]/total"]),
        ]);
        assert_eq!(graph.len(), 2);
        let mut values = graph.values();
        values.sort();
        assert_eq!(values, vec!["t/Items/[a]/total#_computed_value", "t/sum#_computed_value"]);
        let again = graph.nodes_to_work_out_again(&["t/Items/[a]/parts/x".to_string()]);
        assert!(again.contains(&"t/Items/[a]/total".to_string()), "{:?}", again);
        assert!(again.contains(&"t/sum".to_string()), "{:?}", again);
    }

    #[test]
    fn a_path_held_as_its_steps_reads_back_as_it_was_given() {
        let given = [
            "food_catalog/Catalog/[food_1]/per_portion/calories#_computed_value",
            "food_catalog/Catalog/[food_2]/per_portion/calories#_computed_value",
            "food_catalog/Catalog/[a/b]/name",
            "food_catalog/Catalog",
            "/at/the/top",
            "trailing/",
            "two//slashes",
            "",
            "one",
            "t/total$0123456789abcdef",
        ];
        let mut paths = Paths::default();
        let ids: Vec<u32> = given.iter().map(|p| paths.intern(p)).collect();
        for (path, &id) in given.iter().zip(&ids) {
            assert_eq!(paths.get(id), *path);
            assert_eq!(paths.find(path), Some(id));
            assert_eq!(paths.intern(path), id);
        }
        assert_eq!(paths.find("food_catalog/Catalog/[food_3]"), None);
        assert_eq!(paths.find("food_catalog/Catalog/[food_1]/per_portion"), Some(paths.intern("food_catalog/Catalog/[food_1]/per_portion")));
        // The steps the entries share are held once.
        let before = paths.step_spans.len();
        paths.intern("food_catalog/Catalog/[food_3]/per_portion/calories#_computed_value");
        assert_eq!(paths.step_spans.len(), before + 1);
        paths.shrink();
        for (path, &id) in given.iter().zip(&ids) {
            assert_eq!(paths.find(path), Some(id));
        }
        let mut other = Paths::default();
        other.intern("food_catalog/Catalog/[food_9]/name");
        let mapped = other.intern_all(&paths);
        for (path, &id) in given.iter().zip(&ids) {
            assert_eq!(other.get(mapped[id as usize]), *path);
        }
    }
}
