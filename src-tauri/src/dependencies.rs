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
//! Its text is kept once, the first time that path is seen, and the graph handed out at the end is
//! made of names again: the saving belongs on the hot path, and everything that reads a graph
//! would rather have names than numbers.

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
    let mut reads: HashMap<String, HashSet<String>> = HashMap::with_capacity(recorded.len());
    for (target, sources) in recorded {
        let Some(target_name) = names.get(&target) else {
            continue;
        };
        let named: HashSet<String> = sources
            .into_iter()
            .filter_map(|s| names.get(&s).cloned())
            .collect();
        reads.insert(target_name.clone(), named);
    }
    Graph::from_reads(reads)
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
/// A step ends where the next one starts, where a worked-out value is named, or where a formula's
/// text begins - that text can hold slashes of its own. An entry's name holds none of these.
pub fn entry_step<'a>(path: &'a str, list: &str) -> Option<(&'a str, &'a str)> {
    let below = path.strip_prefix(list)?.strip_prefix('/')?;
    let end = below.find(['/', '#', '$']).unwrap_or(below.len());
    Some((&below[..end], &below[end..]))
}

/// What was read by what, and the other way round.
#[derive(Debug, Default, Clone)]
pub struct Graph {
    /// value -> everything it read
    reads: HashMap<String, HashSet<String>>,
    /// path -> every value that read it
    read_by: HashMap<String, HashSet<String>>,
    /// Every list something read below each of its entries, `list/*/...` - see `cascade`.
    every_entry_of: HashSet<String>,
    /// What `measured` gave when the graph was made, and what each graph merged into it added
    /// since - see `footprint`.
    bytes: usize,
}

impl Graph {
    fn from_reads(reads: HashMap<String, HashSet<String>>) -> Self {
        let mut graph = Graph {
            reads,
            read_by: HashMap::new(),
            every_entry_of: HashSet::new(),
            bytes: 0,
        };
        graph.index();
        graph.bytes = graph.measured();
        graph
    }

    /// The graph as it is stored: what each value read, and nothing else, since the other
    /// direction is cheaper to work out again than to store and read back.
    pub fn into_reads(self) -> HashMap<String, HashSet<String>> {
        self.reads
    }

    /// A graph stored with `into_reads`, as it was.
    pub fn from_stored(reads: HashMap<String, HashSet<String>>) -> Self {
        Self::from_reads(reads)
    }

    fn index(&mut self) {
        let mut read_by: HashMap<String, HashSet<String>> = HashMap::new();
        for (target, sources) in &self.reads {
            for source in sources {
                read_by
                    .entry(source.clone())
                    .or_default()
                    .insert(target.clone());
            }
        }
        self.read_by = read_by;
        self.find_reads_of_every_entry();
    }

    /// The list a read of `list/*/...` is below, if it is one.
    fn every_entry_read_of(path: &str) -> Option<&str> {
        // Asked of every key of a graph, and almost none holds one.
        path.find("/*")?;
        let node = Self::node_of(path);
        let at = node.find("/*")?;
        let after = &node[at + 2..];
        (after.is_empty() || after.starts_with('/')).then(|| &node[..at])
    }

    fn find_reads_of_every_entry(&mut self) {
        self.every_entry_of = self
            .read_by
            .keys()
            .filter_map(|path| Self::every_entry_read_of(path))
            .map(str::to_string)
            .collect();
    }

    pub fn is_empty(&self) -> bool {
        self.reads.is_empty()
    }

    /// How many values were recorded.
    pub fn len(&self) -> usize {
        self.reads.len()
    }

    /// Every value that was recorded, for looking around a graph rather than asking it about a
    /// path you already knew.
    pub fn values(&self) -> Vec<&String> {
        self.reads.keys().collect()
    }

    /// What this value was worked out from.
    pub fn reads(&self, value: &str) -> Vec<String> {
        self.reads
            .get(value)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Whether anything in this document was worked out from what time it is.
    ///
    /// A document that never asks cannot go stale while its text is unchanged - every answer in it
    /// is a function of the text alone - so it can be handed back as it was rather than worked out
    /// again. A list of tasks asks on every row, because a priority climbs by the day and a
    /// deadline passes; a shopping list never does.
    /// Roughly what this graph occupies, erring high.
    ///
    /// Worth knowing because it is not a rounding error beside the document it describes: on the
    /// food tracker the resolved tree is about 84 MB and this is another 66, so a cache that
    /// counted only the tree would keep half again as much as it meant to. Every path appears
    /// twice, once in each direction, which is where most of it goes.
    ///
    /// Same bias as `document_cache::footprint`, for the same reason - see the note there.
    ///
    /// Kept rather than counted: the cache measures an entry on every put, and a press puts the
    /// graph back after following it - counting it each time was most of what a press that
    /// changed only values spent after its actions. Counted when the graph is made, and grown by
    /// what each graph merged into it counted, which errs high where both name the same paths.
    /// Following entries out or to new names leaves it as it was: a little high once they are
    /// gone, a digit short at most for one renamed `__9` to `__10`, which the margin covers.
    pub fn footprint(&self) -> usize {
        self.bytes
    }

    /// What `footprint` estimates, counted path by path now.
    pub fn measured(&self) -> usize {
        fn table(entries: usize, per_entry: usize) -> usize {
            if entries == 0 {
                return 0;
            }
            (entries * 8 / 7 + 1).next_power_of_two() * (per_entry + 1)
        }
        let outer = std::mem::size_of::<(String, HashSet<String>)>();
        let inner = std::mem::size_of::<String>();
        let mut total = 0;
        for side in [&self.reads, &self.read_by] {
            total += table(side.len(), outer);
            for (path, others) in side {
                total += path.capacity() + table(others.len(), inner);
                for other in others {
                    total += other.capacity();
                }
            }
        }
        // Measured against a counting allocator in `slimtree`: 9.3 MB walked for the food
        // tracker's graph and 9.4 allocated for a copy of it. The margin is a quarter, as the
        // tree's is, rather than the three quarters both carried before either was measured.
        total * 5 / 4
    }

    pub fn reads_the_clock(&self) -> bool {
        self.read_by.contains_key(crate::formula_evaluator::CLOCK)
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
        let mut found = vec![false; names.len()];
        for (value, sources) in &self.reads {
            if under(value).is_some() {
                continue;
            }
            for source in sources {
                if let Some(at) = under(source) {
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
    /// A formula is recorded as well, under its node and its text - `path$text` - and belongs to
    /// the node its path names. No path holds a `$`, and a formula's text can hold anything.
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
        self.bytes += newer.bytes;
        for (value, sources) in newer.reads {
            for source in &sources {
                if let Some(list) = Self::every_entry_read_of(source) {
                    self.every_entry_of.insert(list.to_string());
                }
                self.read_by.entry(source.clone()).or_default().insert(value.clone());
            }
            self.reads.entry(value).or_default().extend(sources);
        }
    }

    /// Every path under this one that something read - the fields of an entry, say, which the
    /// cascade from the entry itself does not reach, since it walks up from a change and never
    /// down. For an entry taken out: whatever read one of its fields read something now gone.
    pub fn read_under(&self, at: &str) -> Vec<String> {
        self.read_by
            .keys()
            .filter(|path| entry_step(path, at).is_some())
            .cloned()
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
        // What becomes of one path: `None` when it went, the new path when it moved.
        let moved = |path: &str| -> Option<Option<String>> {
            let (step, rest) = entry_step(path, list)?;
            if gone.contains(step) {
                return Some(None);
            }
            let to = renamed.get(step)?;
            Some(Some(format!("{}/{}{}", list, to, rest)))
        };
        for side in [&mut self.reads, &mut self.read_by] {
            // The keys first, then whatever each set holds.
            let keys: Vec<String> = side.keys().filter(|k| moved(k).is_some()).cloned().collect();
            let mut carried: Vec<(String, HashSet<String>)> = Vec::with_capacity(keys.len());
            for key in keys {
                let others = side.remove(&key).unwrap_or_default();
                if let Some(Some(to)) = moved(&key) {
                    carried.push((to, others));
                }
            }
            for (key, others) in carried {
                side.entry(key).or_default().extend(others);
            }
            for others in side.values_mut() {
                if !others.iter().any(|o| moved(o).is_some()) {
                    continue;
                }
                *others = others
                    .drain()
                    .filter_map(|o| match moved(&o) {
                        None => Some(o),
                        Some(to) => to,
                    })
                    .collect();
            }
        }
        // A list inside an entry moves with it, `meals/Meal__4/parts/*/kcal` included.
        self.find_reads_of_every_entry();
    }

    /// Everything that has to be worked out again when these paths change, nearest first.
    ///
    /// A value that read a path depends on it; so does a value that read anything *under* it,
    /// because a list is read as a whole and its entries are what changed. So does one that read
    /// the same field of every entry of a list, `list/*/field`, when one entry's field changed;
    /// and one that read which entries a list holds, `list#_entries`, when the list itself is
    /// what changed. The changed paths themselves are not included - the caller already has those.
    pub fn cascade(&self, changed: &[String]) -> Vec<String> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut order: Vec<String> = Vec::new();
        let mut queue: VecDeque<String> = changed.iter().cloned().collect();
        // Every path whose readers have been taken, so that each is taken once.
        //
        // What read a path is its own readers and everything that read a container of it - the
        // second half is what makes an aggregate work: `intake.map(...).sum()` records a read of
        // the list, and what changed is one meal inside it. But a container is shared by all it
        // holds, and it was walked again for every one of them the cascade reached. The exercise
        // log's history reads the whole list of exercises on every row, so the clock ticking one
        // exercise's colour took those few hundred readers again for each of the hundreds of
        // values it reached, and that was most of a reopen. Once a container has been taken, so
        // has everything above it, and the walk up stops there.
        let mut taken: HashSet<String> = HashSet::new();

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
            let node = Self::node_of(&path);
            let mut steps: Vec<&str> = vec![path.as_str()];
            if node != path {
                steps.push(node);
            }
            let mut walk = node;
            while let Some(cut) = walk.rfind('/') {
                walk = &walk[..cut];
                steps.push(walk);
            }
            let mut reach = |key: &str| {
                let Some(readers) = self.read_by.get(key) else {
                    return;
                };
                for dependent in readers {
                    if seen.insert(dependent.clone()) {
                        order.push(dependent.clone());
                        queue.push_back(dependent.clone());
                    }
                }
            };
            // What read only which entries a list holds is reached from the list itself - an
            // entry made or taken out names it - and not from a change inside one of them, which
            // is the point: `cells().filter(|x| x/mine).count()` has nothing to do with a cell's
            // flag. Taken apart from the walk below, which can have passed the list on its way
            // up from an earlier change.
            for step in &steps[..if node != path { 2 } else { 1 }] {
                let entries = format!("{}{}", step, ENTRIES);
                if taken.insert(entries.clone()) {
                    reach(&entries);
                }
            }
            for (at, step) in steps.iter().enumerate() {
                if !taken.insert(step.to_string()) {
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
        order
    }
}
