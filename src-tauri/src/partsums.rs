//! What an aggregate over a list with parts reads of the parts it has not read: a summary of each.
//!
//! A windowed list with parts reads only its newest parts - see `parts::bring_in`. A total over the
//! whole history, `History.filter(|x| x/status != "cancelled").map(|x| x/points).sum()`, still has
//! to count the rest. Reading them for it would read the whole history on every open, which is
//! what the parts were for. So such a chain is answered from the entries the list holds, and from
//! a summary of each part it does not: what the chain makes of that part's entries, before its
//! last step - the points to be summed, the dates of which the latest is wanted.
//!
//! A summary is made once for a part as it stands, and kept while it goes on being asked for - see
//! `let_go_of_idle_summaries` - and on disk after that: an
//! append to this week's part changes how that part stands, and leaves the older ones' summaries as
//! they were. It holds what the chain made of each entry, so a summary is exactly what reading the
//! part and running the chain over it would have counted.
//!
//! Which chains can be answered so, and what is made of an entry, is `formula_evaluator`'s:
//! `FormulaEvaluator::summarised`. What is kept here is the summaries, and the template the
//! entries of a part are made from.

use crate::types::{OverseerNode, OverseerValue};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

pub use crate::marks::PARTS_TEMPLATE as TEMPLATE;
pub use on_disk::{text, Text};

/// The templates the entries of lists with unread parts are made from, by a hash of the template.
///
/// Kept apart from the document and named on its list, since a formula is worked out over the
/// document as it stands, where the template a list from another file's template names is no
/// node of the tree.
static TEMPLATES: LazyLock<Mutex<HashMap<String, Arc<OverseerNode>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Say on a list with parts not read which template its entries are made from, as the resolver
/// makes the entries it holds.
pub fn keep_template(list: &mut OverseerNode, template: &OverseerNode) {
    if !crate::parts::leaves_parts_unread(list) {
        list.parameters.remove(TEMPLATE);
        return;
    }
    // Without the ids of the parse it came from, which differ from one reading of the document
    // to the next: the key is the template as written, and summaries on disk are kept by it. Kept
    // so too: with its snapshots it would hold those of the whole file it is from.
    let mut written = template.clone();
    without_parse_ids(&mut written);
    let Ok(text) = serde_json::to_string(&written) else { return };
    let mut hasher = twox_hash::XxHash64::with_seed(0);
    std::hash::Hasher::write(&mut hasher, text.as_bytes());
    let key = format!("{:016x}", std::hash::Hasher::finish(&hasher));
    if let Ok(mut kept) = TEMPLATES.lock() {
        // A server meets few templates; one that met many would only lose some to make again.
        if kept.len() > 256 {
            kept.clear();
        }
        kept.entry(key.clone()).or_insert_with(|| Arc::new(written));
    }
    list.parameters.insert(TEMPLATE.to_string(), OverseerValue::String(key));
}

/// The template kept under this key, for a document written to disk with the lists that name it -
/// see `document_disk`.
pub fn template_kept(key: &str) -> Option<Arc<OverseerNode>> {
    TEMPLATES.lock().ok()?.get(key).cloned()
}

/// Keep a template under the key a document read back from disk names it by.
///
/// The templates live in this process only. A tree read back after a restart names them on its
/// lists, and without them every formula over such a list read each of its parts whole: the open
/// that should have taken a second or two worked out the whole history in 28 s, and wrote back a
/// file four times the size of the one it read.
pub fn keep_template_as(key: &str, template: OverseerNode) {
    let mut template = template;
    without_parse_ids(&mut template);
    if let Ok(mut kept) = TEMPLATES.lock() {
        if kept.len() > 256 {
            kept.clear();
        }
        kept.entry(key.to_string()).or_insert_with(|| Arc::new(template));
    }
}

/// Let go of every template kept, as a server that has just started holds none. For tests.
pub fn forget_templates() {
    if let Ok(mut kept) = TEMPLATES.lock() {
        kept.clear();
    }
}

/// Take from a tree what ties it to the text it was read from, for one no save writes.
pub(crate) fn without_parse_ids(node: &mut OverseerNode) {
    node.set_source_id(None);
    node.source_snapshot = None;
    node.children.iter_mut().for_each(without_parse_ids);
}

/// The template a list's entries are made from, and the key it is kept under.
pub fn template_of(list: &OverseerNode) -> Option<(&str, Arc<OverseerNode>)> {
    let Some(OverseerValue::String(key)) = list.parameters.get(TEMPLATE) else { return None };
    let template = TEMPLATES.lock().ok()?.get(key)?.clone();
    Some((key.as_str(), template))
}

/// What a chain made of one part's entries.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Summary {
    /// What each entry gave, for a chain that compares no field with its reader.
    pub values: Vec<OverseerValue>,
    /// For a chain whose filter compares a field with its reader, `x/parent == ../handle`: what
    /// each entry gave, by the string that field holds.
    pub by_key: HashMap<String, Vec<OverseerValue>>,
    /// The same, for entries holding something other than a string there, which are compared
    /// one by one - equality across types is not something a map can stand in for.
    pub odd: Vec<(OverseerValue, OverseerValue)>,
    /// For a chart's plot over the list: the `x` and `y` each entry the chain keeps gives, in the
    /// order of the part - see `FormulaEvaluator::plot_from_summaries`.
    #[serde(default)]
    pub points: Vec<(OverseerValue, OverseerValue)>,
    /// Why the part cannot be summarised: a field the chain reads is worked out by a formula,
    /// which only the document can work out.
    pub cannot: Option<String>,
}

/// Summaries by the chain and the template they were made for, then by the part and how it stood.
type Kept = HashMap<String, HashMap<String, Held<Arc<Summary>>>>;

/// Something kept, and when it was last put in or asked for.
struct Held<T> {
    value: T,
    used: std::time::Instant,
}

impl<T: Clone> Held<T> {
    fn new(value: T) -> Self {
        Held { value, used: std::time::Instant::now() }
    }

    /// What is kept, counted as a use.
    fn read(&mut self) -> T {
        self.used = std::time::Instant::now();
        self.value.clone()
    }

    fn idle(&self, limit: std::time::Duration) -> bool {
        self.used.elapsed() >= limit
    }
}

impl Summary {
    /// About how many bytes the summary is.
    fn bytes(&self) -> usize {
        fn of(value: &OverseerValue) -> usize {
            std::mem::size_of::<OverseerValue>()
                + match value {
                    OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => s.capacity(),
                    _ => 0,
                }
        }
        let pairs = |pairs: &[(OverseerValue, OverseerValue)]| pairs.iter().map(|(a, b)| of(a) + of(b)).sum::<usize>();
        std::mem::size_of::<Summary>()
            + self.values.iter().map(of).sum::<usize>()
            + self
                .by_key
                .iter()
                .map(|(key, values)| {
                    std::mem::size_of::<(String, Vec<OverseerValue>)>()
                        + key.capacity()
                        + values.iter().map(of).sum::<usize>()
                })
                .sum::<usize>()
            + pairs(&self.odd)
            + pairs(&self.points)
    }
}

static SUMMARIES: LazyLock<Mutex<Kept>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// How many summaries are made: a part not read is summarised once for each chain, and never
/// again until it changes.
static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn summaries_made() -> usize {
    MADE.load(std::sync::atomic::Ordering::Relaxed)
}

/// How many summaries were found on disk rather than made: what an open after a restart reads in
/// place of the parts.
static FROM_DISK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn summaries_from_disk() -> usize {
    FROM_DISK.load(std::sync::atomic::Ordering::Relaxed)
}

/// How long making summaries took, in microseconds, and how many entries were made from their
/// template for them - what an open that reads no part spends on its parts' totals.
static MAKING_MICROS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ENTRIES_MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn making_micros() -> u64 {
    MAKING_MICROS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn entries_made() -> usize {
    ENTRIES_MADE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Count the time `make` takes towards `making_micros`.
pub fn timed_making<R>(make: impl FnOnce() -> R) -> R {
    let started = std::time::Instant::now();
    let made = make();
    MAKING_MICROS.fetch_add(started.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    made
}

/// Entries made from their template, and what the text of the part they are of was; `None` for
/// entries the document's own list holds.
pub struct Made {
    pub entries: Vec<OverseerNode>,
    pub text: Option<Text>,
}

/// Entries made from their template, by the template and the entries they were made from - see
/// `made_entries`.
///
/// Not bounded: the parse they were made from is let go of as they are made, so with room for
/// fewer than a history's parts every chain would parse them all again.
static MADE_ENTRIES: LazyLock<Mutex<HashMap<String, Held<Arc<Made>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The entries `make` makes from their template, made once for every chain over them.
///
/// Each chain over a list with parts summarises each part on its own, and making an entry from
/// its template is most of what a summary costs: a tracker's Stats ask some thirty chains of a
/// dozen parts, and made every entry of the history thirty times over. Made whole, rather than
/// cut down to what one chain reads, they serve every chain: the chains differ in the fields they
/// read nearly as often as in anything else. `key` names the template and the entries as they
/// stand - a part's file and stamp, or the entries' own fingerprints - so entries that changed
/// are made again. Held until the document that read them
/// is worked out, with the parts read for summaries - see `parts::let_go_of_summary_reads`.
pub fn made_entries(key: String, text: Option<Text>, make: impl FnOnce() -> Vec<OverseerNode>) -> Arc<Made> {
    if let Some(found) = entries_made_already(&key) {
        return found;
    }
    let made = Arc::new(Made { entries: make(), text });
    ENTRIES_MADE.fetch_add(made.entries.len(), std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut kept) = MADE_ENTRIES.lock() {
        kept.insert(key, Held::new(made.clone()));
    }
    made
}

/// The entries `made_entries` holds under this key: asked first, so that a part whose entries
/// are made is not read again for them.
pub fn entries_made_already(key: &str) -> Option<Arc<Made>> {
    MADE_ENTRIES.lock().ok()?.get_mut(key).map(Held::read)
}

/// How many parts' entries `made_entries` holds, and about how many bytes.
pub fn made_entries_held() -> (usize, usize) {
    MADE_ENTRIES.lock().map_or((0, 0), |kept| {
        (kept.len(), kept.values().map(|made| crate::document_cache::footprint(&made.value.entries)).sum())
    })
}

/// Let go of the entries nobody has asked for within `limit`, and say how many parts' went: for
/// a piece of work that never came to its end - see `parts::let_go_of_idle_parts`.
pub fn let_go_of_idle_made_entries(limit: std::time::Duration) -> usize {
    MADE_ENTRIES.lock().map_or(0, |mut kept| {
        let before = kept.len();
        kept.retain(|_, made| !made.idle(limit));
        before - kept.len()
    })
}

/// Let go of the entries `made_entries` holds, once the document that read them is worked out.
pub fn let_go_of_made_entries() {
    if let Ok(mut kept) = MADE_ENTRIES.lock() {
        kept.clear();
    }
}

/// What a summary on disk is, and how one is made: raised whenever a summary made from the same
/// entries by the same chain could come out different from one made before.
///
/// That is: a change to what `Summary` holds or means; to how `FormulaEvaluator::summarised`
/// splits a chain into what is made of each entry and what is done with all of them, or to what
/// it lets be summarised; to how the chain or its template is written into the key; or to what a
/// function or method a chain may call over an entry returns - `day`, `week`, a comparison, a
/// field read through its template. A file of another version is never read, and is trimmed away
/// as the folder fills.
///
/// Summaries are kept by this rather than by the build, as the documents worked out on disk are -
/// see `document_disk::build`. A document worked out is the whole resolver's work, which changes
/// with nearly every release; a summary is the one step of a chain over one entry's own fields,
/// checked as it is read against the part's text, the chain's text, its template and the time
/// zone. Kept by the build, every release threw all of them away, and the first open of each
/// tracker after a deploy parsed every part of its History again - seconds on a small server.
pub const SUMMARY_VERSION: u32 = 2;

static PRETENDED_VERSION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Write and read summaries as this version of the summariser would, or as this one again with
/// `None`. For tests: a release that changes the summariser must not read the old ones.
#[doc(hidden)]
pub fn pretend_version(version: Option<u32>) {
    PRETENDED_VERSION.store(version.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

fn version() -> u32 {
    match PRETENDED_VERSION.load(std::sync::atomic::Ordering::Relaxed) {
        0 => SUMMARY_VERSION,
        pretended => pretended,
    }
}

/// The summary of a part for a chain, made by `make` the first time, from the part it is given a
/// way to read. It says what the text it made the summary from was, and reads the part only if it
/// needs to: the entries another chain made of it will do - see `made_entries`.
///
/// `chain` names the chain and the template together, `file` and `stamp` the part as it stood when
/// the list was read: a part that changes is a new summary, and its old one is never asked for
/// again. `None` when the part cannot be read.
///
/// One not held in memory is looked for on disk, by the part's text, before it is made - see
/// `on_disk` - so a server that has just started reads no part a summary was kept for.
pub fn summary(
    chain: &str,
    file: &str,
    stamp: &str,
    make: impl FnOnce(&dyn Fn() -> Option<Arc<crate::parts::SummaryRead>>) -> Option<(Summary, Text)>,
) -> Option<Arc<Summary>> {
    let read = || crate::parts::summary_read(Path::new(file));
    let part = format!("{}\t{}", file, stamp);
    if let Ok(mut kept) = SUMMARIES.lock() {
        if let Some(found) = kept.get_mut(chain).and_then(|parts| parts.get_mut(&part)) {
            return Some(found.read());
        }
    }
    let made = match on_disk::folder() {
        Some(folder) => {
            let text = on_disk::text_of(file, stamp)?;
            let key = on_disk::Key::new(folder, file, chain, text);
            match key.read() {
                Some(found) => {
                    FROM_DISK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    found
                }
                None => {
                    let (made, made_from) = make(&read)?;
                    let made = Arc::new(made);
                    MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // Written down only under the text it was made from, should the part have
                    // changed between the two reads.
                    if made_from == text {
                        key.write(made.clone());
                    }
                    made
                }
            }
        }
        None => {
            let made = Arc::new(make(&read)?.0);
            MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            made
        }
    };
    if let Ok(mut kept) = SUMMARIES.lock() {
        // Bounded by what a server meets: every chain over every part of every list read, a few
        // thousand small summaries. One that met more makes them again as it reads them.
        if kept.values().map(HashMap::len).sum::<usize>() > 50_000 {
            kept.clear();
        }
        let parts = kept.entry(chain.to_string()).or_default();
        // Only the part as it stands now is kept: a part that has changed is never read as it was.
        parts.retain(|held, _| held.split_once('\t').map(|(f, _)| f) != Some(file));
        parts.insert(part, Held::new(made.clone()));
    }
    Some(made)
}

/// Let go of the summaries nobody has asked for within `limit`, and say how many went - see
/// `document_cache::let_go_idle_everywhere`. They are read back from disk when next asked for, or
/// made again where there is no disk cache.
///
/// Not bounded by bytes as the caches beside this one are: every chain over a history goes over
/// all of its parts in the same order, so with room for fewer than those each summary would be let
/// go of just before it was asked for again.
pub fn let_go_of_idle_summaries(limit: std::time::Duration) -> usize {
    let mut gone = 0;
    let mut files = std::collections::HashSet::new();
    if let Ok(mut kept) = SUMMARIES.lock() {
        for parts in kept.values_mut() {
            parts.retain(|part, summary| {
                let idle = summary.idle(limit);
                if idle {
                    gone += 1;
                    files.extend(part.split_once('\t').map(|(file, _)| file.to_string()));
                }
                !idle
            });
        }
        kept.retain(|_, parts| !parts.is_empty());
    }
    if let Ok(mut held) = HELD.lock() {
        let before = held.len();
        held.retain(|_, summary| !summary.idle(limit));
        gone += before - held.len();
    }
    gone + on_disk::let_go_idle(limit, &files)
}

/// How many summaries are held in memory, and about how many bytes - for the server's memory
/// report. One read from its part's file is held with the file's others too, and counted once.
pub fn summaries_held() -> (usize, usize) {
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0;
    let mut count = |key: &str, summary: &Arc<Summary>| {
        bytes += key.len();
        if seen.insert(Arc::as_ptr(summary) as usize) {
            bytes += summary.bytes();
        }
    };
    if let Ok(kept) = SUMMARIES.lock() {
        kept.values().flatten().for_each(|(part, summary)| count(part, &summary.value));
    }
    if let Ok(held) = HELD.lock() {
        held.iter().for_each(|(key, summary)| count(key, &summary.value));
    }
    on_disk::each_held(&mut count);
    (seen.len(), bytes)
}

/// Let go of every summary held in memory, as a server that has just started holds none. For
/// tests, which have no other way to tell a summary read from disk from one held.
pub fn forget_in_memory() {
    if let Ok(mut kept) = SUMMARIES.lock() {
        kept.clear();
    }
    if let Ok(mut held) = HELD.lock() {
        held.clear();
    }
    let_go_of_made_entries();
    on_disk::forget_in_memory();
}

/// Summaries kept on disk, beside the documents `document_disk` keeps, so that a server that has
/// just started - a deploy, a restart - does not read every part of a history again to make them.
///
/// A part has one file, named by the summariser's version - `SUMMARY_VERSION`, which a release
/// keeps unless it changes how summaries are made - the time zone, and the part's text, holding every
/// chain's summary of that text by the chain with its template - all of them checked as it is
/// read. Nothing else goes into a summary: the chain reads only its entry, through functions that
/// read no clock, though the days and weeks they count are local ones. A part edited or a server
/// whose summariser changed is another file, and the old one is never read; a template or a chain changed is
/// another chain in the file. One file for every chain over the part, rather than one for each,
/// is what lets a tracker's first open on a server just started read a dozen files instead of a
/// few hundred. A file is read without being taken, unlike a document's, since every open of every
/// document reading the part wants it; files no longer asked for go as the folder is trimmed.
mod on_disk {
    use super::{Held, Summary};
    use serde::{Deserialize, Serialize};
    use std::collections::{BTreeMap, HashMap};
    use std::hash::Hasher;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, LazyLock, Mutex};

    /// The share of the disk cache's budget summaries may take: they are small, and a document
    /// worked out again costs more than any one of them.
    const SHARE: usize = 8;

    /// How many files are written between trims of the folder: listing it is what a trim costs.
    const TRIM_EVERY: usize = 64;

    /// How many chains a part's file keeps: the ones written longest ago go first, so the chains
    /// of templates no longer used do not pile up in a part that never changes.
    const CHAINS_KEPT: usize = 64;

    #[derive(Clone)]
    pub struct Folder {
        path: PathBuf,
        budget: usize,
        version: String,
    }

    /// Where summaries go, or nothing when the disk cache is off.
    pub fn folder() -> Option<Folder> {
        let (folder, budget) = crate::document_disk::setting()?;
        Some(Folder { path: folder.join("sums"), budget: budget / SHARE, version: format!("summaries {}", super::version()) })
    }

    /// The part's text, as two hashes and its length.
    pub type Text = (u64, u64, usize);

    pub fn text(text: &str) -> Text {
        (hash(0, &[text]), hash(1, &[text]), text.len())
    }

    /// The part's text as it stood with this stamp, read and hashed once for every chain over it:
    /// an open of a tracker asks for each of its parts half a dozen times.
    pub fn text_of(file: &str, stamp: &str) -> Option<Text> {
        static HASHED: LazyLock<Mutex<HashMap<String, (String, Text)>>> = LazyLock::new(Default::default);
        if let Some((was, text)) = HASHED.lock().ok()?.get(file) {
            if was == stamp {
                return Some(*text);
            }
        }
        let hashed = text(&std::fs::read_to_string(file).ok()?);
        if let Ok(mut held) = HASHED.lock() {
            held.insert(file.to_string(), (stamp.to_string(), hashed));
        }
        Some(hashed)
    }

    #[derive(Deserialize)]
    struct Stored {
        version: String,
        zone: String,
        text: Text,
        chains: HashMap<String, StoredChain>,
    }

    #[derive(Deserialize)]
    struct StoredChain {
        summary: Summary,
    }

    /// A part's file as it is merged: the chains already in it are carried as they were written,
    /// without being read into summaries.
    #[derive(Serialize, Deserialize)]
    struct Merging {
        version: String,
        zone: String,
        text: Text,
        chains: BTreeMap<String, serde_json::Value>,
    }

    #[derive(Serialize)]
    struct StoringChain<'a> {
        /// Seconds since the epoch, for `CHAINS_KEPT`.
        written: u64,
        summary: &'a Summary,
    }

    /// The chains of each part's file read so far, by the part: the first chain over a part reads
    /// the file, and the rest find their summaries here. Only the part's text as it stands now is
    /// held, so it is bounded by the parts a server reads. A file not there is held as one with
    /// no chains: what is made meanwhile is held in memory, and written down in the background.
    type Chains = Arc<HashMap<String, Arc<Summary>>>;
    /// A part's file, and the chains read from it.
    type FileRead = (PathBuf, Chains);
    static LOADED: LazyLock<Mutex<HashMap<String, Held<FileRead>>>> = LazyLock::new(Default::default);

    /// Let go of the files read that nobody has asked for within `limit`, and of those of `parts`,
    /// which a summary was just let go of: a file read before that summary was written down would
    /// say there is none, and have it made again.
    pub fn let_go_idle(limit: std::time::Duration, parts: &std::collections::HashSet<String>) -> usize {
        let Ok(mut loaded) = LOADED.lock() else { return 0 };
        let before = loaded.len();
        loaded.retain(|part, file| !file.idle(limit) && !parts.contains(part));
        before - loaded.len()
    }

    /// Every summary the files read so far hold, with its chain.
    pub fn each_held(say: &mut impl FnMut(&str, &Arc<Summary>)) {
        let Ok(loaded) = LOADED.lock() else { return };
        for file in loaded.values() {
            file.value.1.iter().for_each(|(chain, summary)| say(chain, summary));
        }
    }

    pub fn forget_in_memory() {
        if let Ok(mut loaded) = LOADED.lock() {
            loaded.clear();
        }
    }

    pub struct Key {
        folder: Folder,
        part: String,
        chain: String,
        zone: String,
        text: Text,
        file: PathBuf,
    }

    impl Key {
        pub fn new(folder: Folder, part: &str, chain: &str, text: Text) -> Key {
            let zone = zone();
            let said = format!("{:016x}{:016x}{}", text.0, text.1, text.2);
            let name = hash(0, &[&folder.version, &zone, &said]);
            let file = folder.path.join(format!("{:016x}.json", name));
            Key { folder, part: part.to_string(), chain: chain.to_string(), zone, text, file }
        }

        /// The summary kept under this key, if there is one that will do.
        pub fn read(&self) -> Option<Arc<Summary>> {
            let held = LOADED
                .lock()
                .ok()?
                .get_mut(&self.part)
                .filter(|held| held.value.0 == self.file)
                .map(|held| held.read().1);
            let chains = match held {
                Some(chains) => chains,
                None => {
                    let chains = Arc::new(self.load().unwrap_or_default());
                    if let Ok(mut loaded) = LOADED.lock() {
                        loaded.insert(self.part.clone(), Held::new((self.file.clone(), chains.clone())));
                    }
                    chains
                }
            };
            chains.get(&self.chain).cloned()
        }

        /// Every chain the part's file holds, when it holds this part's text for this summariser.
        fn load(&self) -> Option<HashMap<String, Arc<Summary>>> {
            let bytes = crate::document_disk::read_once(&self.file).ok()?;
            let stored: Stored = serde_json::from_slice(&bytes).ok()?;
            if stored.version != self.folder.version || stored.zone != self.zone || stored.text != self.text {
                return None;
            }
            touch_later(self.file.clone());
            Some(stored.chains.into_iter().map(|(chain, kept)| (chain, Arc::new(kept.summary))).collect())
        }

        /// Write the summary down, without making the open that made it wait.
        pub fn write(self, summary: Arc<Summary>) {
            let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
            pending.0.push((self, summary));
            if pending.1 {
                return;
            }
            pending.1 = true;
            crate::document_disk::in_background(|| loop {
                let written = {
                    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
                    if pending.0.is_empty() {
                        pending.1 = false;
                        return;
                    }
                    std::mem::take(&mut pending.0)
                };
                let mut by_file: HashMap<PathBuf, Vec<Made>> = HashMap::new();
                for (key, summary) in written {
                    by_file.entry(key.file.clone()).or_default().push((key, summary));
                }
                for (_, chains) in by_file {
                    merge(chains);
                }
            });
        }
    }

    /// A summary to write, and the chain and part it is of.
    type Made = (Key, Arc<Summary>);

    /// Summaries made and not yet written, and whether a thread is writing them. One thread
    /// writes them all, a part's file once for every chain made over it meanwhile: a tracker's
    /// first open makes a few dozen chains over each part, and each written on its own would
    /// rewrite a growing file as many times.
    static PENDING: Mutex<(Vec<Made>, bool)> = Mutex::new((Vec::new(), false));

    /// Add chains to their part's file: read it, keep what it holds of the same text, add the
    /// chains, and write it back whole. Two servers writing one file at once keep the chains of
    /// the one that wrote last, and the other's are made again when next asked for.
    fn merge(chains: Vec<Made>) {
        let Some((first, _)) = chains.first() else { return };
        let (folder, file) = (first.folder.clone(), first.file.clone());
        let mut merging = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Merging>(&bytes).ok())
            .filter(|was| was.version == folder.version && was.zone == first.zone && was.text == first.text)
            .unwrap_or_else(|| Merging {
                version: folder.version.clone(),
                zone: first.zone.clone(),
                text: first.text,
                chains: BTreeMap::new(),
            });
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for (key, summary) in &chains {
            let Ok(value) = serde_json::to_value(StoringChain { written: now, summary }) else { continue };
            merging.chains.insert(key.chain.clone(), value);
        }
        while merging.chains.len() > CHAINS_KEPT {
            let written = |v: &serde_json::Value| v.get("written").and_then(|w| w.as_u64()).unwrap_or(0);
            let Some(oldest) = merging.chains.iter().min_by_key(|(_, v)| written(v)).map(|(c, _)| c.clone()) else {
                break;
            };
            merging.chains.remove(&oldest);
        }
        let Ok(bytes) = serde_json::to_vec(&merging) else { return };
        // A file that would outgrow the budget is left as it was: its other chains still do.
        if bytes.len() > folder.budget {
            return;
        }
        // A summary that cannot be written is one made again later, and nothing more.
        if crate::document_disk::put(&folder.path, &file, &bytes).is_ok() {
            trim_now_and_then(&folder.path, folder.budget);
        }
    }

    /// Files read and not yet marked as used, and whether a thread is marking them.
    static TOUCHING: Mutex<(Vec<PathBuf>, bool)> = Mutex::new((Vec::new(), false));

    /// Mark a file read as used, so a trim lets go of the files touched longest ago first - on a
    /// thread of its own, which marks every file read meanwhile. Marking one is a second opening
    /// of the file, and cost the open that read it more than reading it.
    fn touch_later(file: PathBuf) {
        let mut touching = TOUCHING.lock().unwrap_or_else(|e| e.into_inner());
        touching.0.push(file);
        if touching.1 {
            return;
        }
        touching.1 = true;
        crate::document_disk::in_background(|| loop {
            let files = {
                let mut touching = TOUCHING.lock().unwrap_or_else(|e| e.into_inner());
                if touching.0.is_empty() {
                    touching.1 = false;
                    return;
                }
                std::mem::take(&mut touching.0)
            };
            let now = std::time::SystemTime::now();
            for file in files {
                if let Ok(file) = std::fs::File::options().write(true).open(&file) {
                    let _ = file.set_modified(now);
                }
            }
        });
    }

    fn trim_now_and_then(folder: &Path, budget: usize) {
        static WRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if WRITTEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(TRIM_EVERY) {
            crate::document_disk::trim(folder, budget);
        }
    }

    fn hash(seed: u64, parts: &[&str]) -> u64 {
        let mut hasher = twox_hash::XxHash64::with_seed(seed);
        for part in parts {
            hasher.write(part.as_bytes());
            hasher.write(&[0]);
        }
        hasher.finish()
    }

    /// The machine's time zone, as far as a summary can tell: its offset at the start of 2026 and
    /// in its summer. `day`, `week` and the rest count local days.
    fn zone() -> String {
        use chrono::{Local, TimeZone};
        [1_767_225_600i64, 1_782_864_000]
            .iter()
            .filter_map(|at| Local.timestamp_opt(*at, 0).single())
            .map(|at| at.offset().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The summary of entries a list holds that nothing has worked out, made by `make` the first
/// time: the rest of the part read for a window. Kept by what the entries' text was, which is
/// what a summary of them is made from.
pub fn summary_of_held(chain: &str, entries: &[&OverseerNode], make: impl FnOnce() -> Summary) -> Arc<Summary> {
    let mut key = String::from(chain);
    for entry in entries {
        match entry.source_fingerprint() {
            Some(fingerprint) => key.push_str(&format!(" {:016x}", fingerprint)),
            None => return Arc::new(make()),
        }
    }
    if let Some(found) = HELD.lock().ok().and_then(|mut held| held.get_mut(&key).map(Held::read)) {
        return found;
    }
    let made = Arc::new(make());
    if let Ok(mut held) = HELD.lock() {
        if held.len() > 1024 {
            held.clear();
        }
        held.insert(key, Held::new(made.clone()));
    }
    made
}

static HELD: LazyLock<Mutex<HashMap<String, Held<Arc<Summary>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// An entry of a part made from its whole template, and everything the entry writes laid over it,
/// for every chain over the part to read what it reads of - see `made_entries`.
pub fn made_whole(template: &OverseerNode, entry: &OverseerNode, root: &[OverseerNode]) -> OverseerNode {
    let mut made = template.clone();
    crate::resolver::merge_node(&mut made, &entry.children, root);
    crate::resolver::hold_numbers_as_declared(std::slice::from_mut(&mut made));
    made
}

