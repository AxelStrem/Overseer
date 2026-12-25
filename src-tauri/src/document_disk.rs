//! What the document cache lets go of, kept on disk until it is asked for again.
//!
//! The cache in memory is bounded, and on the server tightly: at 64 MB it holds about two of the
//! documents in use, each a worked-out tree of 14 to 20 MB and a graph of 5 to 11 beside it. Being
//! asked about a third meant working out again whichever went, every time the bot moved between
//! them. So what leaves memory is written here, and a document missing from memory is looked for
//! here before it is worked out.
//!
//! Measured through the server on the real documents, moving between four of them at the default
//! 64 MB: an open that had to work its document out again took 360 to 650 ms, and one read back
//! from here 230 to 360, against 165 to 250 for one still held in memory - which is mostly the
//! answer being written out. A file is 12 to 15 MB: the tree, the graph, and the snapshots the
//! writer needs to give back the bytes it was given.
//!
//! A file is moved rather than copied: read back, it is deleted, and the document lives in memory
//! again until it is let go of once more. There is then one copy of each, and never an older one
//! on disk that a newer one in memory has moved past. Only a server being stopped writes what it
//! still holds - see `document_cache::keep_for_the_next_start` - and it is about to hold nothing.
//!
//! What it must never do is hand back something worked out differently from what working it out
//! now would give. So a file is named by the text, the folder it was worked out in and what worked
//! it out - see `made_by` - and holds all three to be checked against; a server built from other
//! sources finds none of the old files, since the rules they were worked out by may have changed. The files the
//! document's mounts and bases were read from, and the library folders its bases were looked for
//! in, are checked as they are for a document held in memory.

use crate::dependencies::Graph;
use crate::source_registry::SourceRegistry;
use crate::snapshot::PIECES;
use crate::types::{NodeSourceSnapshot, OverseerNode, SnapshotOrigin};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A document as the cache held it: the tree, the graph it was worked out by, the stamps of the
/// files its mounts and bases read, the library folders its bases were looked for in, and the
/// minute what reads the clock was worked out in.
pub struct Held {
    pub nodes: Vec<OverseerNode>,
    pub graph: Graph,
    pub mounts: Vec<(String, String)>,
    pub libraries: Option<String>,
    pub clock_minute: Option<i64>,
}

/// Where the files go and how many bytes of them to keep, in place of the build's own.
static OVERRIDE: parking_lot::Mutex<Option<Option<(PathBuf, usize)>>> = parking_lot::Mutex::new(None);

/// A folder and a budget for the duration of a test, or `Some(None)` for no disk at all. `None`
/// hands it back to the build.
pub fn set_override(setting: Option<Option<(PathBuf, usize)>>) {
    *OVERRIDE.lock() = setting;
}

/// Where the files go, and how many bytes of them to keep - or nothing, when nothing is kept.
///
/// `OVERSEER_DISK_CACHE` names the folder, and set empty turns this off. Otherwise a folder of its
/// own under the system's temporary one - never beside the documents, which are synced by commits.
/// `OVERSEER_DISK_CACHE_MB` is the budget, 512 unless it says otherwise. On for integration tests
/// built with `server` too, so a test that checks what is held in memory turns it off with
/// `set_override(Some(None))`: a document coming back from a file - one it let go a moment ago, or
/// one another test left - would answer for it.
pub(crate) fn setting() -> Option<(PathBuf, usize)> {
    if let Some(asked) = OVERRIDE.lock().clone() {
        return asked;
    }
    static SETTING: std::sync::OnceLock<Option<(PathBuf, usize)>> = std::sync::OnceLock::new();
    SETTING
        .get_or_init(|| {
            let folder = match std::env::var("OVERSEER_DISK_CACHE") {
                Ok(named) if named.trim().is_empty() => return None,
                Ok(named) => PathBuf::from(named.trim()),
                Err(_) if cfg!(feature = "server") || cfg!(feature = "desktop") => {
                    std::env::temp_dir().join("overseer-cache")
                }
                Err(_) => return None,
            };
            let mb = std::env::var("OVERSEER_DISK_CACHE_MB")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(512);
            (mb > 0).then(|| (folder, mb * 1024 * 1024))
        })
        .clone()
}

/// What a document is worked out by, besides what `file_for` is told of it: the program's sources
/// and how they were compiled, the time zone its local days are counted in, and the library's
/// icons, whose names a worked-out document holds.
///
/// The sources by their contents, `sources::key`, which `build.rs` works out - rather than by a
/// version number someone is meant to raise when the way documents are worked out changes. The one
/// way a stored document could go on being handed out wrong without anybody noticing is a change
/// nobody thought to raise it for. Nor by the program's own file, which every release makes anew:
/// a release that changes only the page or the guides finds the documents the last one kept. The
/// package's version is left out of the key, so nothing a document shows may come from it.
///
/// The summaries of the parts of a list are kept otherwise, by `partsums::SUMMARY_VERSION`: they
/// are a far smaller piece of work, checked as they are read, and keeping them by the sources
/// would make most releases read every tracker's History whole on its first open.
pub(crate) fn made_by() -> String {
    let sources = PRETENDED_BUILD.lock().unwrap_or(env!("OVERSEER_SOURCES"));
    format!("{} {} {:016x}", sources, crate::partsums::zone(), crate::environment::icons_key())
}

static PRETENDED_BUILD: parking_lot::Mutex<Option<&'static str>> = parking_lot::Mutex::new(None);

/// Run as a program built from these sources would, or as itself with `None`. For tests of what a
/// release keeps: a changed program finds no document worked out by the old one.
#[doc(hidden)]
pub fn pretend_build(build: Option<&'static str>) {
    *PRETENDED_BUILD.lock() = build;
}

/// The file a document worked out from this text in this folder goes in.
fn file_for(folder: &Path, build: &str, base: &Option<PathBuf>, seen: &str, text: &str) -> PathBuf {
    use std::hash::Hasher;
    let mut hasher = twox_hash::XxHash64::with_seed(0);
    hasher.write(build.as_bytes());
    hasher.write(&[0]);
    if let Some(base) = base {
        hasher.write(base.to_string_lossy().as_bytes());
    }
    hasher.write(&[0]);
    hasher.write(seen.as_bytes());
    hasher.write(&[0]);
    hasher.write(text.as_bytes());
    folder.join(format!("{:016x}.json", hasher.finish()))
}

#[derive(Serialize, Deserialize)]
struct Stored {
    build: String,
    base: Option<PathBuf>,
    /// The environment it was worked out in - see `environment::key`.
    #[serde(default)]
    seen: String,
    text: String,
    mounts: Vec<(String, String)>,
    #[serde(default)]
    libraries: Option<String>,
    clock_minute: Option<i64>,
    /// Every text a snapshot is a view into, once each - the document's own and its mounts'.
    sources: Vec<String>,
    snapshots: Vec<StoredSnapshot>,
    /// What the registry held for each parse the nodes came from - see `SourceRegistry::restore`.
    scopes: Vec<StoredScope>,
    /// Each node's own snapshot, in the order a walk down the tree meets the nodes.
    held: Vec<Option<usize>>,
    nodes: Vec<OverseerNode>,
    reads: HashMap<String, HashSet<String>>,
    /// The templates the lists with parts left unread make their entries from, by the key they
    /// name them by - see `partsums::keep_template`. Held only in memory otherwise, so a server
    /// that read this back after a restart would know none of them.
    #[serde(default)]
    templates: Vec<(String, OverseerNode)>,
}

#[derive(Serialize, Deserialize)]
struct StoredScope {
    scope: u64,
    trailing: Option<String>,
    snapshots: Vec<(u64, usize)>,
}

/// A `NodeSourceSnapshot` with its texts named by where they lie in `Stored::sources` - the
/// snapshots of a document are views into one copy of it, and are stored that way.
#[derive(Serialize, Deserialize)]
struct StoredSnapshot {
    text: usize,
    own: Option<usize>,
    pieces: [(u32, u32); PIECES],
    fingerprint: u64,
    origin: SnapshotOrigin,
}

/// Snapshots and the texts they view, each written once however many nodes share it.
#[derive(Default)]
struct Snapshots {
    sources: Vec<String>,
    source_at: HashMap<usize, usize>,
    stored: Vec<StoredSnapshot>,
    stored_at: HashMap<usize, usize>,
    /// Kept alive while being written, so an address taken of one is never reused by another.
    kept: Vec<Arc<NodeSourceSnapshot>>,
}

impl Snapshots {
    /// Where `text` lies in `sources`, written there the first time it is met.
    fn source(&mut self, text: &Arc<str>) -> usize {
        let key = Arc::as_ptr(text) as *const u8 as usize;
        let next = self.sources.len();
        let at = *self.source_at.entry(key).or_insert(next);
        if at == next {
            self.sources.push(text.to_string());
        }
        at
    }

    fn add(&mut self, snapshot: &Arc<NodeSourceSnapshot>) -> usize {
        let key = Arc::as_ptr(snapshot) as usize;
        if let Some(&at) = self.stored_at.get(&key) {
            return at;
        }
        let (text, own) = snapshot.backing();
        let text = self.source(text);
        let own = own.map(|own| self.source(own));
        self.stored.push(StoredSnapshot {
            text,
            own,
            pieces: snapshot.pieces(),
            fingerprint: snapshot.fingerprint,
            origin: snapshot.origin.clone(),
        });
        self.kept.push(snapshot.clone());
        self.stored_at.insert(key, self.stored.len() - 1);
        self.stored.len() - 1
    }
}

fn stored(text: String, base: Option<PathBuf>, seen: String, build: &str, held: Held) -> Stored {
    let mut snapshots = Snapshots::default();
    let mut on_nodes = Vec::new();
    // What the registry holds under each id the tree carries: the writer looks there for a node
    // that has lost its own, and for the comments after a document's last node.
    let mut scopes: HashMap<u64, StoredScope> = HashMap::new();
    let mut templates: Vec<(String, OverseerNode)> = Vec::new();
    fn walk(
        nodes: &[OverseerNode],
        snapshots: &mut Snapshots,
        on_nodes: &mut Vec<Option<usize>>,
        scopes: &mut HashMap<u64, StoredScope>,
        templates: &mut Vec<(String, OverseerNode)>,
    ) {
        for node in nodes {
            on_nodes.push(node.source_snapshot.as_ref().map(|s| snapshots.add(s)));
            // A key whose template is not held any more is left out: that list reads its parts
            // whole when next worked out, as it would have without this.
            if let Some(crate::types::OverseerValue::String(key)) =
                node.parameters.get(crate::partsums::TEMPLATE)
            {
                if !templates.iter().any(|(kept, _)| kept == key) {
                    if let Some(template) = crate::partsums::template_kept(key) {
                        templates.push((key.clone(), template.as_ref().clone()));
                    }
                }
            }
            if let Some(id) = node.source_id() {
                if let Some((scope, number)) = node.source_id_parts() {
                    let entry = scopes.entry(scope).or_insert_with(|| StoredScope {
                        scope,
                        trailing: SourceRegistry::document_trailing_for_id(&id),
                        snapshots: Vec::new(),
                    });
                    if let Some(registered) =
                        SourceRegistry::get(&id).or_else(|| node.source_snapshot.clone())
                    {
                        entry.snapshots.push((number, snapshots.add(&registered)));
                    }
                }
            }
            walk(&node.children, snapshots, on_nodes, scopes, templates);
        }
    }
    walk(&held.nodes, &mut snapshots, &mut on_nodes, &mut scopes, &mut templates);
    for scope in scopes.values_mut() {
        scope.snapshots.sort_unstable();
        scope.snapshots.dedup();
    }
    let mut scopes: Vec<StoredScope> = scopes.into_values().collect();
    scopes.sort_unstable_by_key(|s| s.scope);
    Stored {
        build: build.to_string(),
        base,
        seen,
        text,
        mounts: held.mounts,
        libraries: held.libraries,
        clock_minute: held.clock_minute,
        sources: snapshots.sources,
        snapshots: snapshots.stored,
        scopes,
        held: on_nodes,
        nodes: held.nodes,
        reads: held.graph.into_reads(),
        templates,
    }
}

/// The document a file held, its snapshots back on its nodes and in the registry.
fn unpacked(stored: Stored) -> Option<Held> {
    let sources: Vec<Arc<str>> = stored.sources.into_iter().map(Arc::from).collect();
    let mut snapshots = Vec::with_capacity(stored.snapshots.len());
    for s in stored.snapshots {
        let own = match s.own {
            Some(at) => Some(sources.get(at)?.clone()),
            None => None,
        };
        snapshots.push(Arc::new(NodeSourceSnapshot::from_pieces(
            sources.get(s.text)?.clone(),
            own,
            s.pieces,
            s.fingerprint,
            s.origin,
        )));
    }
    let mut renumbered: HashMap<u64, u64> = HashMap::new();
    // A snapshot registered twice is given to the registry as a copy the second time: held twice
    // there, it would pass for one a tree holds, and never be let go of.
    let mut given = std::collections::HashSet::new();
    for scope in stored.scopes {
        let mut held = Vec::with_capacity(scope.snapshots.len());
        let mut places = Vec::with_capacity(scope.snapshots.len());
        for (number, at) in scope.snapshots {
            let snapshot = snapshots.get(at)?;
            if given.insert(at) {
                held.push((number, snapshot.clone()));
                places.push((number, at));
            } else {
                held.push((number, Arc::new(NodeSourceSnapshot::clone(snapshot))));
            }
        }
        let (now, shared) = SourceRegistry::restore(scope.trailing, held);
        for (number, at) in places {
            if let Some(snapshot) = shared.get(&number) {
                snapshots[at] = snapshot.clone();
            }
        }
        renumbered.insert(scope.scope, now);
    }
    fn walk(
        nodes: &mut [OverseerNode],
        on_nodes: &mut std::slice::Iter<Option<usize>>,
        snapshots: &[Arc<NodeSourceSnapshot>],
        renumbered: &HashMap<u64, u64>,
    ) -> Option<()> {
        for node in nodes {
            if let Some(at) = on_nodes.next()? {
                node.source_snapshot = Some(snapshots.get(*at)?.clone());
            }
            if let Some((scope, number)) = node.source_id_parts() {
                let now = renumbered.get(&scope)?;
                node.set_source_id(Some(SourceRegistry::join_id(*now, number)));
            }
            walk(&mut node.children, on_nodes, snapshots, renumbered)?;
        }
        Some(())
    }
    let mut nodes = stored.nodes;
    let mut on_nodes = stored.held.iter();
    walk(&mut nodes, &mut on_nodes, &snapshots, &renumbered)?;
    if on_nodes.next().is_some() {
        return None;
    }
    for (key, template) in stored.templates {
        crate::partsums::keep_template_as(&key, template);
    }
    Some(Held {
        nodes,
        graph: Graph::from_stored(stored.reads),
        mounts: stored.mounts,
        libraries: stored.libraries,
        clock_minute: stored.clock_minute,
    })
}

/// How many files are being written, so a test can wait for them - see `settled`.
static WRITING: parking_lot::Mutex<usize> = parking_lot::Mutex::new(0);
static WRITTEN: parking_lot::Condvar = parking_lot::Condvar::new();

/// Write a document the cache is letting go of, without making whoever let it go wait.
pub fn store(text: String, base: Option<PathBuf>, seen: String, held: Held) {
    let Some((folder, budget)) = setting() else { return };
    let made_by = made_by();
    in_background(move || {
        // A file that cannot be written is a document worked out again later, and nothing more.
        let _ = write(&folder, budget, budget, &made_by, Document { text, base, seen, held });
    });
}

/// A document to write down, with what its file is named by - see `file_for`.
pub struct Document {
    pub text: String,
    pub base: Option<PathBuf>,
    pub seen: String,
    pub held: Held,
}

/// Write these documents, the first first, one at a time on one thread: each is packed whole in
/// memory to be written, and a server doing this for several at once would need several times
/// that. Those that no longer fit the budget beside the ones before them are left out, since the
/// trim would take the first, which was written longest ago.
pub fn store_in_order(documents: impl Iterator<Item = Document> + Send + 'static) {
    let Some((folder, budget)) = setting() else { return };
    let made_by = made_by();
    in_background(move || {
        let mut room = budget;
        for document in documents {
            if let Ok(written) = write(&folder, budget, room, &made_by, document) {
                room -= written;
            }
        }
    });
}

/// Run a write on a thread of its own, counted so that `settled` waits for it.
pub fn in_background(work: impl FnOnce() + Send + 'static) {
    *WRITING.lock() += 1;
    // Counted off however the work ends: `settled` would wait for good for one that panicked.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            *WRITING.lock() -= 1;
            WRITTEN.notify_all();
        }
    }
    // Made before the thread, so one that cannot be started counts off as well.
    let done = Done;
    std::thread::spawn(move || {
        let _done = done;
        work();
    });
}

/// Write a document into the folder unless it is larger than `room`, and say how many bytes were
/// written.
fn write(
    folder: &Path,
    budget: usize,
    room: usize,
    build: &str,
    document: Document,
) -> std::io::Result<usize> {
    let Document { text, base, seen, held } = document;
    let file = file_for(folder, build, &base, &seen, &text);
    let bytes =
        serde_json::to_vec(&stored(text, base, seen, build, held)).map_err(std::io::Error::other)?;
    if bytes.len() > room {
        return Ok(0);
    }
    put(folder, &file, &bytes)?;
    trim(folder, budget);
    Ok(bytes.len())
}

/// Write a file into the folder, making the folder if it is not there yet.
pub(crate) fn put(folder: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    // Written beside it and moved into place, so a read never finds half a file.
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let part = file.with_extension(format!(
        "{}-{}.part",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let written = (|| {
        use std::io::Write;
        let mut out = std::fs::File::create(&part)?;
        out.write_all(bytes)?;
        // Only pages already on disk can be dropped, so the file is synced first. This runs on a
        // writer thread of its own, and no open waits for it.
        out.sync_data()?;
        let_go(&out);
        Ok(())
    })()
    .and_then(|()| std::fs::rename(&part, file));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(())
}

/// Read a whole file kept here, and tell the kernel it need not keep it cached.
pub(crate) fn read_once(file: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut opened = std::fs::File::open(file)?;
    let mut bytes = Vec::new();
    opened.read_to_end(&mut bytes)?;
    let_go(&opened);
    Ok(bytes)
}

/// Tell the kernel it need not keep this file's pages in its cache.
///
/// The files here are written once and read back at most once, by which time what they hold is in
/// memory. Left alone, the kernel keeps every page of them cached for as long as nothing else in
/// the container wants the memory - hundreds of MB with the default budget - and a host that bills
/// the container's memory counts that cache. A memory limit on the container would make the kernel
/// let go of it, but would also kill the server at its next spike of its own memory; this lets go
/// of only these files. The documents and images, read again and again, keep their cache.
///
/// Linux only; elsewhere it does nothing. On a folder in memory (tmpfs) it does nothing either:
/// there the pages are the file.
fn let_go(file: &std::fs::File) {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is open for as long as `file` is borrowed, and the call only
        // advises the kernel about it.
        unsafe {
            libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = file;
}

/// Bring the folder back within budget, the files written longest ago going first.
pub(crate) fn trim(folder: &Path, budget: usize) {
    // Every writer trims after it writes, each on a thread of its own. Two trims listing the
    // folder at once would each remove a file for the same excess, and together leave it empty.
    static TRIMMING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _trimming = TRIMMING.lock();
    let Ok(listing) = std::fs::read_dir(folder) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    let now = std::time::SystemTime::now();
    for entry in listing.filter_map(|e| e.ok()) {
        let path = entry.path();
        let Ok(about) = entry.metadata() else { continue };
        let Ok(modified) = about.modified() else { continue };
        match path.extension().and_then(|x| x.to_str()) {
            Some("json") => files.push((modified, about.len(), path)),
            Some("part") if abandoned(modified, now) => {
                let _ = std::fs::remove_file(&path);
            }
            _ => {}
        }
    }
    let_go_of_oldest(files, budget, |path| std::fs::remove_file(path));
}

/// Whether a file being written was left half done: a server stopped while writing it never moves
/// it into place, and nothing else would ever remove it. A write takes seconds; one this old is
/// nobody's.
fn abandoned(modified: std::time::SystemTime, now: std::time::SystemTime) -> bool {
    now.duration_since(modified).is_ok_and(|age| age > std::time::Duration::from_secs(60 * 60))
}

/// Things to be done in the background, on one thread for all of them: whatever is added while
/// it works is given to it together, once it is done with what it had.
pub(crate) struct InTurn<T> {
    /// What waits, and whether a thread is at work on it.
    waiting: parking_lot::Mutex<(Vec<T>, bool)>,
}

/// Says that no thread is at work any more, when a panic ends the one that was. One that ends as
/// it should has said so itself, and by then another may have started.
struct StoppedByAPanic<'a, T>(&'a parking_lot::Mutex<(Vec<T>, bool)>);

impl<T> Drop for StoppedByAPanic<'_, T> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.lock().1 = false;
        }
    }
}

impl<T: Send + 'static> InTurn<T> {
    pub const fn new() -> Self {
        InTurn { waiting: parking_lot::Mutex::new((Vec::new(), false)) }
    }

    /// Have `work` done on this and whatever else waits, without waiting for it.
    pub fn add(&'static self, one: T, work: fn(Vec<T>)) {
        {
            let mut waiting = self.waiting.lock();
            waiting.0.push(one);
            if std::mem::replace(&mut waiting.1, true) {
                return;
            }
        }
        // Work that panics ends the thread, and the next thing added starts another: left saying
        // one is at work, nothing would be done again until the server restarts. Made before the
        // thread, for one that cannot be started.
        let stopped = StoppedByAPanic(&self.waiting);
        in_background(move || {
            let _stopped = stopped;
            while let Some(taken) = self.take() {
                work(taken);
            }
        });
    }

    /// Everything that waits, or nothing, and then the thread that asked is no longer at work.
    fn take(&self) -> Option<Vec<T>> {
        let mut waiting = self.waiting.lock();
        waiting.1 = !waiting.0.is_empty();
        waiting.1.then(|| std::mem::take(&mut waiting.0))
    }
}

/// Wait for the files being written, for no longer than `limit`. Whether they were all written.
pub fn settled_within(limit: std::time::Duration) -> bool {
    let mut writing = WRITING.lock();
    let until = std::time::Instant::now() + limit;
    while *writing > 0 {
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        WRITTEN.wait_for(&mut writing, left);
    }
    true
}

/// Remove the files written longest ago until the rest are within the budget.
fn let_go_of_oldest(
    mut files: Vec<(std::time::SystemTime, u64, PathBuf)>,
    budget: usize,
    mut remove: impl FnMut(&Path) -> std::io::Result<()>,
) {
    files.sort_unstable();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    for (_, len, path) in files {
        if total <= budget as u64 {
            break;
        }
        // A file someone else removed since the listing is gone all the same; one that will not
        // go - open elsewhere, on Windows - is passed over for the next.
        match remove(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {}
            _ => total -= len,
        }
    }
}

/// The document worked out from this text in this folder, if it was written down - taken, so the
/// file goes with it. Nothing when there is none, or the one there will not do: from another
/// build, damaged, or for another text that happened to share its name.
pub fn take(text: &str, base: &Option<PathBuf>, seen: &str) -> Option<Held> {
    let (folder, _) = setting()?;
    let build = made_by();
    let file = file_for(&folder, &build, base, seen, text);
    let bytes = std::fs::read(&file).ok()?;
    // Deleted once read, which lets go of its pages in the kernel's cache too.
    let _ = std::fs::remove_file(&file);
    let stored: Stored = serde_json::from_slice(&bytes).ok()?;
    if stored.build != build || &stored.base != base || stored.seen != seen || stored.text != text {
        return None;
    }
    unpacked(stored)
}

/// The file the document worked out from this text in this folder is kept in, if one is. For
/// tests, which have no other way to tell which file is which.
pub fn where_kept(text: &str, base: &Option<PathBuf>) -> Option<PathBuf> {
    let (folder, _) = setting()?;
    let file = file_for(&folder, &made_by(), base, &crate::environment::key(), text);
    file.exists().then_some(file)
}

/// Wait until every file being written has been. For tests, which look for a file straight after
/// the cache let its document go.
pub fn settled() {
    let mut writing = WRITING.lock();
    while *writing > 0 {
        WRITTEN.wait(&mut writing);
    }
}

#[cfg(test)]
mod in_turn {
    use super::*;

    #[test]
    fn work_that_panicked_does_not_stop_what_is_added_after_it() {
        static WORK: InTurn<u32> = InTurn::new();
        static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let work = |numbers: Vec<u32>| {
            assert!(!numbers.contains(&0), "work that fails");
            DONE.fetch_add(numbers.iter().sum(), std::sync::atomic::Ordering::SeqCst);
        };
        WORK.add(0, work);
        assert!(settled_within(std::time::Duration::from_secs(20)));
        WORK.add(3, work);
        assert!(settled_within(std::time::Duration::from_secs(20)));
        assert_eq!(DONE.load(std::sync::atomic::Ordering::SeqCst), 3);
    }
}

#[cfg(test)]
mod trims {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_file_another_trim_removed_first_counts_as_gone() {
        let at = SystemTime::UNIX_EPOCH;
        let files = vec![
            (at, 100, PathBuf::from("old.json")),
            (at + Duration::from_secs(1), 100, PathBuf::from("new.json")),
        ];
        let mut removed = Vec::new();
        let_go_of_oldest(files, 150, |path| {
            if path == Path::new("old.json") {
                return Err(std::io::ErrorKind::NotFound.into());
            }
            removed.push(path.to_path_buf());
            Ok(())
        });
        assert!(removed.is_empty(), "removed {:?} as well", removed);
    }

    #[test]
    fn a_part_file_is_abandoned_only_once_it_is_an_hour_old() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10 * 60 * 60);
        assert!(!abandoned(now - Duration::from_secs(60), now));
        assert!(abandoned(now - Duration::from_secs(2 * 60 * 60), now));
        assert!(!abandoned(now + Duration::from_secs(60), now), "a clock set back is no age");
    }

    #[test]
    fn a_trim_removes_a_part_file_left_long_ago_and_keeps_a_fresh_one() {
        let folder = std::env::temp_dir().join(format!("overseer_parts_left_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let old = folder.join("a.1-0.part");
        let fresh = folder.join("b.1-1.part");
        std::fs::write(&old, b"half").unwrap();
        std::fs::write(&fresh, b"half").unwrap();
        let long_ago = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(long_ago).unwrap();
        trim(&folder, usize::MAX);
        assert!(!old.exists(), "the abandoned part file is still there");
        assert!(fresh.exists(), "a part file still being written was removed");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_will_not_go_is_passed_over_for_the_next() {
        let at = SystemTime::UNIX_EPOCH;
        let files = vec![
            (at, 100, PathBuf::from("old.json")),
            (at + Duration::from_secs(1), 100, PathBuf::from("newer.json")),
            (at + Duration::from_secs(2), 100, PathBuf::from("newest.json")),
        ];
        let mut removed = Vec::new();
        let_go_of_oldest(files, 200, |path| {
            if path == Path::new("old.json") {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            removed.push(path.to_path_buf());
            Ok(())
        });
        assert_eq!(removed, vec![PathBuf::from("newer.json")]);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_text_hashes_as_it_did_when_the_files_on_disk_were_named() {
        // Documents, summaries and fingerprints on disk are found by this hash: were it to
        // change with the library, `SUMMARY_VERSION` would have to be raised with it.
        let mut hasher = twox_hash::XxHash64::with_seed(0);
        std::hash::Hasher::write(&mut hasher, b"list Items ");
        std::hash::Hasher::write(&mut hasher, b"(entry=<Item>, key=\"handle\") { }");
        assert_eq!(std::hash::Hasher::finish(&hasher), 0xd7972e1c68399fac);
    }

    /// How many of the file's pages the kernel holds in its cache, and how many it has.
    fn resident(file: &Path) -> (usize, usize) {
        use std::os::fd::AsRawFd;
        let opened = std::fs::File::open(file).unwrap();
        let len = opened.metadata().unwrap().len() as usize;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let pages = len.div_ceil(page);
        let mut held = vec![0u8; pages];
        // SAFETY: a read-only mapping of an open file, unmapped before it is closed; `held` has a
        // byte for every page of it.
        unsafe {
            let at = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, opened.as_raw_fd(), 0);
            assert_ne!(at, libc::MAP_FAILED);
            assert_eq!(libc::mincore(at, len, held.as_mut_ptr()), 0);
            libc::munmap(at, len);
        }
        (held.iter().filter(|b| *b & 1 == 1).count(), pages)
    }

    fn in_memory(folder: &Path) -> bool {
        let name = std::ffi::CString::new(folder.as_os_str().as_encoded_bytes()).unwrap();
        let mut about: libc::statfs = unsafe { std::mem::zeroed() };
        // The number is tmpfs's. It is written bare because the field's type differs between systems.
        // SAFETY: `name` is a C string and `about` a statfs to fill.
        unsafe { libc::statfs(name.as_ptr(), &mut about) == 0 && about.f_type == 0x0102_1994 }
    }

    #[test]
    fn a_file_written_or_read_here_is_not_kept_in_the_kernels_cache() {
        let folder = std::env::temp_dir().join(format!("overseer_let_go_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        if in_memory(&folder) {
            let _ = std::fs::remove_dir_all(&folder);
            return;
        }
        let file = folder.join("kept.json");
        let bytes: Vec<u8> = (0..8 * 1024 * 1024).map(|i| (i % 251) as u8).collect();

        put(&folder, &file, &bytes).unwrap();
        let (held, pages) = resident(&file);
        assert!(held * 10 < pages, "{} of {} pages still cached after writing", held, pages);

        assert_eq!(read_once(&file).unwrap(), bytes);
        let (held, pages) = resident(&file);
        assert!(held * 10 < pages, "{} of {} pages still cached after reading", held, pages);

        let _ = std::fs::remove_dir_all(&folder);
    }
}
