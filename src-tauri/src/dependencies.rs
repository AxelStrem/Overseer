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
    /// through a node whose own value is a formula, or an answer taken from the memo. What the
    /// inner one reads the outer one reads too, and that is settled when a frame closes rather
    /// than on every read.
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

    // Back to names once, here, rather than millions of times while recording.
    Graph::from_named(recorded.iter().filter_map(|(target, sources)| {
        let target = names.get(target)?;
        Some((target.as_str(), sources.iter().filter_map(|s| names.get(s).map(String::as_str)).collect()))
    }))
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
/// the frame above.
///
/// The handing up is the propagation - working one value out can require working out another, and
/// what the inner one read the outer one read too. Done here, in bulk, rather than on every read.
fn close_frame() -> Vec<String> {
    let Some((target, reads)) = BEING_WORKED_OUT.with(|s| s.borrow_mut().pop()) else {
        return Vec::new();
    };
    RECORDED.with(|r| {
        let mut recorded = r.borrow_mut();
        recorded.entry(target).or_default().extend(reads.iter().copied());
    });
    BEING_WORKED_OUT.with(|s| {
        if let Some((_, above)) = s.borrow_mut().last_mut() {
            above.extend(reads.iter().copied());
        }
    });
    // Named for the one caller that keeps them: the memo, which hands the same reads back every
    // later time it answers from its cache.
    NAMES.with(|names| {
        let names = names.borrow();
        reads
            .into_iter()
            .filter_map(|id| names.get(&id).cloned())
            .collect()
    })
}

/// Work something out under its own name, and say what it read.
///
/// For a memoised answer: the reads belong to the answer, so the next thing handed that answer can
/// be told the same ones. Gives back nothing when not recording, and does not build the name.
pub fn reads_while<T>(name: impl FnOnce() -> String, work: impl FnOnce() -> T) -> (T, Vec<String>) {
    if !is_recording() {
        return (work(), Vec::new());
    }
    let named = name();
    let id = hash_path(&named);
    name_it(id, || named);
    BEING_WORKED_OUT.with(|s| s.borrow_mut().push((id, Vec::new())));
    let out = work();
    (out, close_frame())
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

/// Attribute reads that something else made earlier to whatever is being worked out now.
pub fn replay_reads(reads: &[String]) {
    if !is_recording() || reads.is_empty() {
        return;
    }
    for read in reads {
        let id = hash_path(read);
        let first_time = BEING_WORKED_OUT.with(|stack| {
            let mut stack = stack.borrow_mut();
            let Some((target, collected)) = stack.last_mut() else {
                return false;
            };
            if *target == id {
                return false;
            }
            collected.push(id);
            true
        });
        if first_time {
            name_it(id, || read.clone());
        }
    }
}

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
/// 30 MB of graph for 5 MB of distinct paths. The text is held here once, all of it in one
/// string, and everything else holds the path's number.
///
/// A path is never taken out: an entry followed out leaves its text behind, with nothing reading
/// it and nothing it reads, and the next graph worked out from the text starts without it.
#[derive(Debug, Default, Clone)]
struct Paths {
    text: String,
    /// Where each path's text is in `text`: its start and its length.
    spans: Vec<(u32, u32)>,
    /// Every path's number, found by its text.
    ids: hashbrown::HashTable<u32>,
}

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

impl Paths {
    fn len(&self) -> usize {
        self.spans.len()
    }

    fn get(&self, id: u32) -> &str {
        text_of(&self.text, &self.spans, id)
    }

    fn find(&self, path: &str) -> Option<u32> {
        self.ids
            .find(hash_text(path), |&id| text_of(&self.text, &self.spans, id) == path)
            .copied()
    }

    fn intern(&mut self, path: &str) -> u32 {
        let Paths { text, spans, ids } = self;
        let hash = hash_text(path);
        if let Some(&id) = ids.find(hash, |&id| text_of(text, spans, id) == path) {
            return id;
        }
        let id = spans.len() as u32;
        spans.push((text.len() as u32, path.len() as u32));
        text.push_str(path);
        ids.insert_unique(hash, id, |&other| hash_text(text_of(text, spans, other)));
        id
    }

    fn bytes(&self) -> usize {
        // A table of `n` buckets holds a number per bucket, a control byte per bucket and one
        // group's width more; it holds up to seven eighths of its buckets before it grows.
        let capacity = self.ids.capacity();
        let buckets = if capacity == 0 { 0 } else { (capacity * 8 / 7).next_power_of_two() };
        self.text.capacity()
            + self.spans.capacity() * std::mem::size_of::<(u32, u32)>()
            + if buckets == 0 { 0 } else { buckets * (std::mem::size_of::<u32>() + 1) + 16 }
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
        if id as usize == self.reads.len() {
            self.is_value.push(false);
            self.reads.push(Vec::new());
            self.read_by.push(Vec::new());
        }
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
        self.paths.text.shrink_to_fit();
        self.paths.spans.shrink_to_fit();
        let Paths { text, spans, ids } = &mut self.paths;
        ids.shrink_to_fit(|&id| hash_text(text_of(text, spans, id)));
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
                let read = self.reads[id as usize].iter().map(|&s| self.paths.get(s).to_string()).collect();
                (self.paths.get(id).to_string(), read)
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
            .filter(|&id| !self.read_by[id as usize].is_empty())
            .filter_map(|id| Self::every_entry_read_of(self.paths.get(id)))
            .map(str::to_string)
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
    pub fn values(&self) -> Vec<&str> {
        (0..self.reads.len() as u32)
            .filter(|&id| self.is_value[id as usize])
            .map(|id| self.paths.get(id))
            .collect()
    }

    /// What this value was worked out from.
    pub fn reads(&self, value: &str) -> Vec<String> {
        self.paths
            .find(value)
            .map(|id| self.reads[id as usize].iter().map(|&s| self.paths.get(s).to_string()).collect())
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
    /// is the theme's as much as one of `theme/text`.
    pub fn names_read_from_outside(&self, names: &[String]) -> Vec<String> {
        let under = |key: &str| -> Option<usize> {
            Self::node_of(key).split('/').find_map(|step| {
                let step = step.split('#').next().unwrap_or(step);
                names.iter().position(|name| name == step)
            })
        };
        // Asked once a path rather than once an edge.
        let mut seen: Vec<Option<Option<usize>>> = vec![None; self.paths.len()];
        let mut under_id = |id: u32| *seen[id as usize].get_or_insert_with(|| under(self.paths.get(id)));
        let mut found = vec![false; names.len()];
        for value in 0..self.reads.len() as u32 {
            if !self.is_value[value as usize] || under_id(value).is_some() {
                continue;
            }
            for &source in &self.reads[value as usize] {
                if let Some(at) = under_id(source) {
                    found[at] = true;
                }
            }
            if found.iter().all(|f| *f) {
                break;
            }
        }
        names.iter().zip(found).filter(|(_, f)| *f).map(|(name, _)| name.clone()).collect()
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
        let ids: Vec<u32> = (0..newer.paths.len() as u32).map(|id| self.intern(newer.paths.get(id))).collect();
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
            if let Some(list) = Self::every_entry_read_of(self.paths.get(source)) {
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
            .map(str::to_string)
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
        let mut within_id = |id: u32| *seen[id as usize].get_or_insert_with(|| within(self.paths.get(id)));
        let mut found: Vec<String> = Vec::new();
        let mut named: HashSet<&str> = HashSet::new();
        for value in 0..self.reads.len() as u32 {
            if !self.is_value[value as usize] || within_id(value) {
                continue;
            }
            if self.reads[value as usize].iter().any(|&source| within_id(source)) {
                let node = Self::node_of(self.paths.get(value));
                if named.insert(node) {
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
            .map(str::to_string)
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
            let Some((step, rest)) = entry_step(self.paths.get(id), list) else {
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
        let mut queue: VecDeque<&str> = changed.iter().map(String::as_str).collect();
        let mut taken: HashSet<&str> = HashSet::new();
        // The same for what read which entries a list holds, by the list's step.
        let mut taken_entries: HashSet<&str> = HashSet::new();

        while let Some(path) = queue.pop_front() {
            // The path, the node it belongs to, then that node's containers. A formula's key
            // carries its text, which has slashes of its own, so its containers are those of its
            // node.
            //
            // The node, because a value to be worked out again is a node's value, and what read
            // the node read it. Its key - `t/total#_computed_value` - is what the cascade holds,
            // while a reader records the node, `t/total`. This used to be reached anyway, and only
            // by accident: every read of a formula found it not yet worked out and worked it out
            // on the spot, which handed what that read up to the reader, so `share` was recorded
            // as reading the list `total` adds up as well as `total`. A read that finds the value
            // already stored records `total` alone, and the chain stopped at it.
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
                if taken_entries.insert(step) {
                    reach(&format!("{}{}", step, ENTRIES));
                }
            }
            for (at, step) in steps.iter().enumerate() {
                if !taken.insert(step) {
                    break;
                }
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
        order.into_iter().map(|id| self.paths.get(id).to_string()).collect()
    }
}
