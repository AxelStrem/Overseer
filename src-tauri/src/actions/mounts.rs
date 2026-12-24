//! Mounted files: each held as it was last read, brought into a document and let go, and what a
//! change wrote into them.

use crate::addressing::{node_at_indices, node_at_indices_mut};
use crate::marks;
use crate::resolver;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::{ActionExecutor, MOUNT_FILE, MOUNT_PATH, MOUNT_STAMP, MOUNT_WITHIN};
use super::report::Changed;

thread_local! {
    /// Whether bringing a mount in should resolve the document afterwards.
    ///
    /// True for a `load` that a person or a rule triggered: the actions after it in the same
    /// block have to see what arrived. False while preloading, where the caller resolves once as
    /// soon as every mount is in - there, resolving per mount is a full pass over every node in
    /// the document for an answer that is about to be computed again.
    pub(super) static RESOLVE_AFTER_MOUNT: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Restores the setting when it goes out of scope, including on the way out of an error - to what
/// it was, since a mounted file's own mounts are preloaded while its host's are.
struct MountResolveSuspended(bool);

impl Drop for MountResolveSuspended {
    fn drop(&mut self) {
        RESOLVE_AFTER_MOUNT.with(|flag| flag.set(self.0));
    }
}

/// Each mounted file as it was last parsed and resolved: how it stood then, how the files its own
/// mounts read stood, and the document - see `ActionExecutor::load_mounted_document`.
type FileStamp = (std::time::SystemTime, u64);
struct Mounted {
    stamp: FileStamp,
    /// The files it was worked out from beside its own, and how each stood: what its mounts read
    /// and the bases its templates came from.
    within: std::sync::Arc<Vec<(String, String)>>,
    /// Those of them whoever it was read for may not read, and so was not shown - see `held_for`.
    refused: std::sync::Arc<Vec<String>>,
    /// The entries its windows leave out that it was worked out with all the same, because a
    /// host read them - see `resolver::holding`.
    held: Vec<(String, String)>,
    /// Which reading of the file this is, so a frame made from an earlier one is not taken for it.
    reading: u64,
    nodes: std::sync::Arc<Vec<OverseerNode>>,
    /// What each of its values read as it was worked out - for a host to tell the values its own
    /// contexts could change from those it can take as they are, see
    /// `FormulaEvaluator::mounted_values_kept`.
    reads: std::sync::Arc<crate::dependencies::Graph>,
}

static READINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Mounted {
    /// Whether it still says what the files say: its own, and every file its mounts read.
    fn current(&self, stamp: FileStamp) -> bool {
        self.stamp == stamp && self.within.iter().all(|(file, was)| mount_stamp(file) == *was)
    }
}

/// Between a mounted file and whoever a reading of it was kept apart for - see `held_apart`.
const APART: char = '\u{1f}';

/// What a mounted file read without a file its asker may not read is held under: apart from the
/// reading that shows it whole, which is for whoever may read all of it.
fn held_apart(key: &str) -> String {
    format!("{}{}{:?}", key, APART, crate::access::asker())
}

/// Look at the reading of a mounted file that is for whoever is asking. A file one person may read
/// can mount, or be made from, one they may not: what it holds as its owner sees it is no more
/// theirs than that file is.
///
/// Who may read what is asked without the cache's lock, since a `sharing.os` is worked out for it.
fn held_for<T>(key: &str, look: impl FnOnce(&Mounted) -> T) -> Option<T> {
    if !crate::access::may_read_still(key) {
        return None;
    }
    let mut look = Some(look);
    for under in [key.to_string(), held_apart(key)] {
        let Some((reading, within, refused)) = MOUNTED
            .lock()
            .peek(&under)
            .map(|held| (held.reading, held.within.clone(), held.refused.clone()))
        else {
            continue;
        };
        // It is theirs when they may read of its files just what whoever it was read for might.
        if within.iter().all(|(file, _)| crate::access::may_read_still(file) != refused.contains(file)) {
            let mut cache = MOUNTED.lock();
            // Unless it was read again meanwhile, from files not asked about here.
            let held = cache.get(&under).filter(|held| held.reading == reading)?;
            return look.take().map(|look| look(held));
        }
    }
    None
}

/// Bounded, so every file ever mounted is not held for good - see `bounded`. One let go is read
/// again when next mounted; a frame asked of it meanwhile is worked out in the host, as for a file
/// that changed - see `formula_evaluator`'s `frame`.
static MOUNTED: std::sync::LazyLock<parking_lot::Mutex<crate::bounded::Bounded<String, Mounted>>> =
    std::sync::LazyLock::new(|| parking_lot::Mutex::new(crate::bounded::Bounded::new()));

/// How many mounted files are held worked out, and about how many bytes - for the server's
/// memory report.
pub fn mounted_held() -> (usize, usize) {
    let held = MOUNTED.lock();
    (held.len(), held.bytes())
}

/// Let go of the mounted files nobody has read within `limit` - see `document_cache::let_go_idle`.
pub fn let_go_of_idle_mounts(limit: std::time::Duration) -> usize {
    MOUNTED.lock().let_go_idle(limit)
}

thread_local! {
    /// The mounted files being read, the outermost first - see `load_mounted_document`.
    static READING: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whether a mount was refused for coming round to a file already being read.
    static CIRCLE_MET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lets go of the file being read, on the way out of an error too.
struct ReadingFile;

/// Whether a circle was met around the file being read. Once it is read, or could not be, one met
/// inside it was met around it too.
struct CircleMet(bool);

impl Drop for CircleMet {
    fn drop(&mut self) {
        CIRCLE_MET.with(|met| met.set(self.0 || met.get()));
    }
}

impl Drop for ReadingFile {
    fn drop(&mut self) {
        READING.with(|reading| reading.borrow_mut().pop());
    }
}

fn within_text(within: &[(String, String)]) -> String {
    within
        .iter()
        .map(|(file, stamp)| format!("{}\u{1f}{}", file, stamp))
        .collect::<Vec<_>>()
        .join("\u{1e}")
}

fn within_of(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.split('\u{1e}')
        .filter_map(|pair| pair.split_once('\u{1f}'))
        .map(|(file, stamp)| (file.to_string(), stamp.to_string()))
}

/// When a file was last written and how long it is: what decides whether something read from it
/// is still what it says. Anything that changes the file changes at least one of them.
fn file_stamp(path: &str) -> Option<(std::time::SystemTime, u64)> {
    crate::writelock::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok().map(|t| (t, m.len())))
}

/// How a file that is not there stands - see `mount_stamp`.
pub const NOT_THERE: &str = "absent";

/// The same, as the text a mount keeps it in. A file that is not there has a stamp of its own, so
/// a mount that failed for want of one is found stale when it appears.
pub fn mount_stamp(path: &str) -> String {
    match file_stamp(path) {
        Some((written, length)) => {
            let nanos = written
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            format!("{}:{}", nanos, length)
        }
        None => NOT_THERE.to_string(),
    }
}

/// Every file a document's mounts were read from, and how each stood then.
///
/// A document worked out and held has what its mounts brought in inside it - the food catalog,
/// inside the food tracker - and is held under its own text, which a food added to the catalog
/// does not change. So it went on being handed out with the catalog as it was: a food the bot had
/// just added could not be recorded, and every figure of the meal was an error, until something
/// changed the tracker's own text. Held with this, it is only handed out while every one of these
/// files still stands as it did - see `document_cache`.
pub fn mounts_held(nodes: &[OverseerNode]) -> Vec<(String, String)> {
    resolver::note_whole_walk();
    mounts_held_in(nodes)
}

/// The same, for part of a document: what a few lists that gained entries were read from - see
/// `document_cache::own_nodes_as_taken`.
pub fn mounts_held_in(nodes: &[OverseerNode]) -> Vec<(String, String)> {
    fn walk(nodes: &[OverseerNode], out: &mut Vec<(String, String)>) {
        for node in nodes {
            if node.node_type == "mount" {
                if let (Some(OverseerValue::String(file)), Some(OverseerValue::String(stamp))) =
                    (node.parameters.get(MOUNT_FILE), node.parameters.get(MOUNT_STAMP))
                {
                    if !out.iter().any(|(f, s)| f == file && s == stamp) {
                        out.push((file.clone(), stamp.clone()));
                    }
                }
                // What a mount brought in is a document of its own, whose mounts are worked out
                // in it - so what this one holds is only as current as the files they read too.
                if let Some(OverseerValue::String(within)) = node.parameters.get(MOUNT_WITHIN) {
                    for (file, stamp) in within_of(within) {
                        if !out.iter().any(|(f, s)| *f == file && *s == stamp) {
                            out.push((file, stamp));
                        }
                    }
                }
                continue;
            }
            // And the files a list keeps its entries in - see `parts`.
            crate::parts::held(node, out);
            walk(&node.children, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    out
}

/// What a write left inside a mount: the file it belongs to, and that file's text with it in.
///
/// A mount's children are another file's, and the writer gives a mount nothing but `{ }`, so a
/// write that landed in one used to change the copy in memory and be lost. This is what the doors
/// write instead - see `app_api::write_through_mounts`.
#[derive(Debug, Clone)]
pub struct MountWrite {
    /// The mount, as the document names it, for whoever is told the write was refused.
    pub mount: String,
    /// The file it was read from - see `MOUNT_FILE`.
    pub file: String,
    /// What that file says with the change in.
    pub text: String,
    /// Whether the mount says writes may go through it: `mutable=true`, and nothing else.
    pub writable: bool,
    /// How the file stood when each thing the text was made from was read - see `mount_stamp`. It
    /// is only written while it still stands so.
    pub read_at: Vec<String>,
    /// Why there is no text to write, when there is none.
    pub cannot: Option<Cannot>,
}

/// Why what a write left in a mount cannot be written as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cannot {
    /// The file has moved on since the mount was read, and the change is to be made again.
    Moved,
    /// Two mounts show the same place in the file, and were changed to say different things.
    Clash,
}

/// The file a mount's `source` names, if any, and the path to the node inside it.
pub(crate) fn split_mount_source(source: &str) -> (Option<String>, Vec<String>) {
    let segments = |rest: &str| -> Vec<String> {
        rest.trim_start_matches('/').split('/').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
    };
    match source.to_lowercase().find(".os") {
        Some(pos) => (Some(source[..pos + 3].to_string()), segments(&source[pos + 3..])),
        None => (None, segments(source)),
    }
}

/// Every mount a write changed what it holds, each with the text its file should now say.
///
/// Which mounts to look at is said by the report: those under an address a value moved at or a
/// list changed shape in. Every loaded mount when the shape moved some way the report cannot say,
/// or when there is no report. Each is then put back where its `source` names in its own file,
/// and the file written out; a mount whose file comes out the same was not written into. Its own
/// file, because a list there is written with that file's templates, which the host has not got.
///
/// Compared with the same file written out untouched rather than with the text on disk, so a
/// file the writer would reformat is not taken for one that was written into.
///
/// One for each file, however many mounts of it were changed: each made from the file as it was,
/// the second written would put back what the first had changed.
pub fn mounts_written(nodes: &[OverseerNode], report: Option<&Changed>) -> Vec<MountWrite> {
    /// A file with the changes of its mounts so far put in, and where they went.
    struct Gathered {
        nodes: Vec<OverseerNode>,
        places: Vec<Vec<usize>>,
        write: MountWrite,
    }
    fn moved(out: &mut Vec<Gathered>, mount: &OverseerNode, file: &str) {
        if let Some(met) = out.iter_mut().find(|met| met.write.file == file) {
            met.write.cannot = Some(Cannot::Moved);
            return;
        }
        let write = MountWrite {
            mount: mount.name.to_string(),
            file: file.to_string(),
            text: String::new(),
            writable: true,
            read_at: Vec::new(),
            cannot: Some(Cannot::Moved),
        };
        out.push(Gathered { nodes: Vec::new(), places: Vec::new(), write });
    }
    fn walk(nodes: &[OverseerNode], trail: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (at, node) in nodes.iter().enumerate() {
            trail.push(at);
            if node.node_type == "mount" {
                if node.parameters.contains_key(MOUNT_FILE) && !node.children.is_empty() {
                    out.push(trail.clone());
                }
                // What it brought in mounts nothing: a mounted file's own mounts are not loaded.
            } else {
                walk(&node.children, trail, out);
            }
            trail.pop();
        }
    }
    let mut loaded = Vec::new();
    walk(nodes, &mut Vec::new(), &mut loaded);
    if loaded.is_empty() {
        return Vec::new();
    }
    let document = nodes;
    let every_one = report.is_none_or(|changed| changed.shape_unknown);
    let mut out: Vec<Gathered> = Vec::new();
    for indices in loaded {
        let Some(mount) = node_at_indices(document, &indices) else { continue };
        if !every_one {
            let address = ActionExecutor::build_disambiguated_path(document, &indices).join("/");
            let under = |reached: &str| reached == address || reached.starts_with(&format!("{}/", address));
            let changed = report.expect("a report, or every mount is looked at");
            if !changed.fields.iter().any(|f| under(f)) && !changed.every_shape().any(|s| under(s.list())) {
                continue;
            }
        }
        let Some(OverseerValue::String(file)) = mount.parameters.get(MOUNT_FILE) else { continue };
        let source = match mount.parameters.get(marks::COMPUTED_SOURCE).or_else(|| mount.parameters.get("source")) {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => continue,
        };
        let (Some(_), inside) = split_mount_source(&source) else { continue };
        // Most writes that make the report lose track of the shape - a day added to a sorted
        // history - are nowhere near a mount, and writing out the food catalog twice to learn
        // that was a tenth of logging a meal. What was brought in is held as it was read, and a
        // mount that still holds the same is passed over without writing anything out.
        let embed = &mount.children[0];
        if every_one && ActionExecutor::with_mounted_document(file, |theirs| {
            node_at_names_ref(theirs, &inside).is_some_and(|was| same_as_written(was, embed))
        }) == Some(true)
        {
            continue;
        }
        // The mount holds the file as it was read. Put into a file that says something else by now,
        // it would take back whatever was written there since, changed here or not.
        let read_at = match mount.parameters.get(MOUNT_STAMP) {
            Some(OverseerValue::String(stamp)) => stamp.clone(),
            _ => continue,
        };
        if mount_stamp(file) != read_at {
            moved(&mut out, mount, file);
            continue;
        }
        let Ok(theirs) = ActionExecutor::load_mounted_document(file) else {
            moved(&mut out, mount, file);
            continue;
        };
        let Ok(untouched) = crate::file_ops::FileOperations::serialize_nodes(&theirs) else { continue };
        let mut changed = std::sync::Arc::unwrap_or_clone(theirs);
        let Some(trail) = trail_at_names(&changed, &inside) else {
            moved(&mut out, mount, file);
            continue;
        };
        let Some(place) = node_at_indices_mut(&mut changed, &trail) else { continue };
        *place = embed.clone();
        let Ok(text) = crate::file_ops::FileOperations::serialize_nodes(&changed) else { continue };
        if text == untouched {
            continue;
        }
        let writable = match mount.parameters.get(marks::COMPUTED_MUTABLE).or_else(|| mount.parameters.get("mutable")) {
            Some(OverseerValue::Boolean(said)) => *said,
            Some(OverseerValue::String(said)) => said.trim().eq_ignore_ascii_case("true"),
            _ => false,
        };
        let Some(met) = out.iter_mut().find(|met| met.write.file == *file) else {
            let write = MountWrite {
                mount: mount.name.to_string(),
                file: file.clone(),
                text,
                writable,
                read_at: vec![read_at],
                cannot: None,
            };
            out.push(Gathered { nodes: changed, places: vec![trail], write });
            continue;
        };
        if met.write.cannot.is_some() {
            continue;
        }
        if met.write.writable && !writable {
            met.write.writable = false;
            met.write.mount = mount.name.to_string();
        }
        met.write.read_at.push(read_at);
        if met.places.iter().any(|place| place.starts_with(&trail) || trail.starts_with(place)) {
            let the_same = met.places.contains(&trail)
                && node_at_indices(&met.nodes, &trail).is_some_and(|said| same_as_written(said, embed));
            if !the_same {
                met.write.cannot = Some(Cannot::Clash);
            }
            continue;
        }
        let Some(place) = node_at_indices_mut(&mut met.nodes, &trail) else { continue };
        *place = embed.clone();
        match crate::file_ops::FileOperations::serialize_nodes(&met.nodes) {
            Ok(text) => met.write.text = text,
            Err(_) => met.write.cannot = Some(Cannot::Moved),
        }
        met.places.push(trail);
    }
    out.into_iter().map(|met| met.write).collect()
}

/// Whether two nodes say the same in a file: their names, types, values and parameters, and the
/// same of every child. What resolving puts beside them - every parameter that starts with `_` -
/// is not written, and is worked out differently in a host than in the file on its own.
fn same_as_written(a: &OverseerNode, b: &OverseerNode) -> bool {
    fn written(n: &OverseerNode) -> impl Iterator<Item = (&crate::types::Name, &OverseerValue)> {
        n.parameters.iter().filter(|(k, _)| !k.starts_with('_'))
    }
    a.name == b.name
        && a.node_type == b.node_type
        && a.children.len() == b.children.len()
        && written(a).eq(written(b))
        && a.children.iter().zip(&b.children).all(|(x, y)| same_as_written(x, y))
}

/// Where a mount's path leads inside its file, as indices from the file's roots. An unnamed or
/// transparent container is no step of an address, so the path is looked for through it too: a
/// file may wrap what it holds in a tab for its own page without changing what mounts it read.
/// No path leads to the file's first node.
fn trail_at_names(nodes: &[OverseerNode], names: &[String]) -> Option<Vec<usize>> {
    fn walk(nodes: &[OverseerNode], names: &[String], trail: &mut Vec<usize>) -> bool {
        let Some((first, rest)) = names.split_first() else { return true };
        for (at, node) in nodes.iter().enumerate() {
            trail.push(at);
            if &node.name == first && walk(&node.children, rest, trail) {
                return true;
            }
            if (node.name.is_empty() || node.is_hierarchy_transparent) && walk(&node.children, names, trail) {
                return true;
            }
            trail.pop();
        }
        false
    }
    if names.is_empty() {
        return (!nodes.is_empty()).then(|| vec![0]);
    }
    let mut trail = Vec::new();
    walk(nodes, names, &mut trail).then_some(trail)
}

fn node_at_names_ref<'a>(nodes: &'a [OverseerNode], names: &[String]) -> Option<&'a OverseerNode> {
    let trail = trail_at_names(nodes, names)?;
    let (first, rest) = trail.split_first()?;
    rest.iter().try_fold(nodes.get(*first)?, |here, at| here.children.get(*at))
}

impl ActionExecutor {
    /// Load every mount that asks to be loaded up front.
    ///
    /// Mounted content is never serialized into the host document, so a freshly parsed
    /// document always comes back with its mounts empty. Any formula reading through a mount
    /// would fail until the user clicked Load - which makes a mounted lookup table (a food
    /// catalog, say) unusable as a data source. A mount opts in with `lazy=false` or
    /// `preload=true`; the default stays lazy, so existing documents are unaffected.
    ///
    /// Failures are recorded on the mount as `_mount_status` / `_mount_error` and are never
    /// propagated: a missing or broken side file must not stop the host document opening.
    pub fn preload_mounts(nodes: &mut Vec<OverseerNode>) -> bool {
        fn wants_preload(node: &OverseerNode) -> bool {
            let truthy = |v: Option<&OverseerValue>| match v {
                Some(OverseerValue::Boolean(b)) => Some(*b),
                Some(OverseerValue::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "yes" | "1" => Some(true),
                    "false" | "no" | "0" => Some(false),
                    _ => None,
                },
                _ => None,
            };
            let p = &node.parameters;
            if truthy(p.get("preload").or_else(|| p.get(marks::COMPUTED_PRELOAD))) == Some(true) {
                return true;
            }
            truthy(p.get("lazy").or_else(|| p.get(marks::COMPUTED_LAZY))) == Some(false)
        }

        /// The mounts to bring in: where they stand, by child indices, and by the names of an
        /// address for those that say themselves what loading does.
        #[derive(Default)]
        struct Wanting {
            names: Vec<String>,
            indices: Vec<usize>,
            plain: Vec<Vec<usize>>,
            handled: Vec<Vec<String>>,
        }

        fn collect(nodes: &[OverseerNode], out: &mut Wanting) {
            for (at, n) in nodes.iter().enumerate() {
                // A wrapper is no step of the path the mount is found by again, as of an address:
                // a mount in an unnamed tab was looked for under a node called `tab`, and never
                // brought in.
                let named = !crate::addressing::is_wrapper(n);
                out.indices.push(at);
                if named {
                    out.names.push(n.name.to_string());
                }
                let mut within = true;
                if n.node_type == "mount" {
                    let already_loaded = matches!(
                        n.parameters.get(marks::MOUNT_STATUS),
                        Some(OverseerValue::String(s)) if s == "loaded"
                    ) && !n.children.is_empty();
                    if wants_preload(n) && !already_loaded {
                        if n.children.iter().any(|c| c.node_type == "on" && c.name == "load") {
                            out.handled.push(out.names.clone());
                        } else {
                            out.plain.push(out.indices.clone());
                        }
                        // What it holds is about to be replaced.
                        within = false;
                    }
                    // The mounts of another file are that file's, read from its folder when it
                    // was: one refused there would be looked for beside this document.
                    within &= !n.parameters.contains_key(MOUNT_FILE);
                }
                if within {
                    collect(&n.children, out);
                }
                if named {
                    out.names.pop();
                }
                out.indices.pop();
            }
        }

        let mut wanting = Wanting::default();
        collect(nodes, &mut wanting);
        if wanting.plain.is_empty() && wanting.handled.is_empty() {
            return false;
        }
        let _restore_when_done = MountResolveSuspended(RESOLVE_AFTER_MOUNT.with(|flag| flag.replace(false)));
        let _counting = resolver::counting(nodes);
        // Errors are already surfaced on the node itself by the load routine.
        //
        // By its place, since finding one by its path walks the document, and there can be
        // thousands. Before those whose own actions run, which may add and remove nodes.
        if !wanting.plain.is_empty() {
            super::report::note_structural();
        }
        for indices in wanting.plain {
            let _ = Self::perform_load_mount_on_owner(nodes, &indices, &[]);
        }
        for path in wanting.handled {
            let _ = Self::execute_event(nodes, &path, "load");
        }
        // Tells the caller whether anything was brought in. A document with no mounts needs
        // no second resolve, and that resolve is a full pass over every node in it.
        true
    }

    pub(super) fn perform_load_mount_on_owner(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
    ) -> Result<(), OverseerError> {
        // Call the same logic as execute_load_mount with implicit target = owner
        let action_stub = OverseerNode {
            name: marks::IMPLICIT.into(),
            node_type: crate::types::Name::new("load_mount"),
            ..Default::default()
        };
        Self::execute_load_mount(nodes, owner_indices, owner_path, &action_stub)
    }

    pub(super) fn perform_unload_mount_on_owner(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
    ) -> Result<(), OverseerError> {
        let action_stub = OverseerNode {
            name: marks::IMPLICIT.into(),
            node_type: crate::types::Name::new("unload_mount"),
            ..Default::default()
        };
        // owner_path not needed
        Self::execute_unload_mount(nodes, owner_indices, &Vec::new(), &action_stub)
    }

    /// Look at a mounted file as it was last read, without a copy of it - `None` when it is not
    /// held as it stands now. A copy of the food catalog is most of what reading one costs.
    fn with_mounted_document<T>(path: &str, look: impl FnOnce(&[OverseerNode]) -> T) -> Option<T> {
        Self::mounted_as_held(path).map(|nodes| look(&nodes))
    }

    /// A mounted file's document as it was last read - by the name its mount keeps for it - when
    /// that is still what the files say, without a copy of it.
    pub(crate) fn mounted_as_held(path: &str) -> Option<std::sync::Arc<Vec<OverseerNode>>> {
        let stamp = file_stamp(path)?;
        held_for(path, |held| held.current(stamp).then(|| held.nodes.clone())).flatten()
    }

    /// A mounted file's document as it was last read, and which reading that was - without asking
    /// whether the file has changed since, which the mount that read it answers for.
    pub(crate) fn mounted_reading(path: &str) -> Option<(u64, std::sync::Arc<Vec<OverseerNode>>)> {
        held_for(path, |held| (held.reading, held.nodes.clone()))
    }

    /// Which readings of a mounted file are held, whoever they are for and without counting it as
    /// a use: for tidying up what was made from them. Asked as whoever's page happens to be worked
    /// out, a file they may not read would count as refused to them, and their own document, which
    /// has nothing to do with it, would be kept by no cache - see `access::refused_any`.
    pub(crate) fn readings_held(path: &str) -> Vec<u64> {
        MOUNTED
            .lock()
            .iter()
            .filter(|(key, _)| key.split(APART).next() == Some(path))
            .map(|(_, held)| held.reading)
            .collect()
    }

    /// What a mounted file's values read as they were worked out, and which reading of it that
    /// was - see `Mounted::reads`.
    pub(crate) fn mounted_reads(path: &str) -> Option<(u64, std::sync::Arc<crate::dependencies::Graph>)> {
        held_for(path, |held| (held.reading, held.reads.clone()))
    }

    /// Reads again the mounts in `nodes` of these files, as they stand with what is held now - for
    /// a host that reached past a window of one of them. See `resolver::resolve_document`.
    pub fn read_mounts_again(nodes: &mut Vec<OverseerNode>, files: &[String]) {
        fn collect(nodes: &[OverseerNode], files: &[String], trail: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            for (at, n) in nodes.iter().enumerate() {
                trail.push(at);
                if n.node_type == "mount" {
                    if let Some(OverseerValue::String(file)) = n.parameters.get(MOUNT_FILE) {
                        if files.contains(file) {
                            out.push(trail.clone());
                        }
                    }
                } else {
                    collect(&n.children, files, trail, out);
                }
                trail.pop();
            }
        }
        let mut mounts = Vec::new();
        collect(nodes, files, &mut Vec::new(), &mut mounts);
        let _restore_when_done = MountResolveSuspended(RESOLVE_AFTER_MOUNT.with(|flag| flag.replace(false)));
        let _counting = resolver::counting(nodes);
        for indices in mounts {
            let _ = Self::perform_load_mount_on_owner(nodes, &indices, &[]);
        }
    }

    /// Where each mount that has brought its file in stands in `nodes`, by child indices.
    pub(crate) fn mounts_brought_in(nodes: &[OverseerNode]) -> Vec<Vec<usize>> {
        fn collect(nodes: &[OverseerNode], trail: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            for (at, n) in nodes.iter().enumerate() {
                trail.push(at);
                if n.node_type == "mount" {
                    if n.parameters.contains_key(MOUNT_FILE) && !n.children.is_empty() {
                        out.push(trail.clone());
                    }
                } else {
                    collect(&n.children, trail, out);
                }
                trail.pop();
            }
        }
        let mut out = Vec::new();
        collect(nodes, &mut Vec::new(), &mut out);
        out
    }

    /// Brings in the mounts at these places that hold nothing yet - the ones a press opened, in a
    /// document read again from its text, which says of none of them that it was open.
    pub(crate) fn bring_in_mounts_at(nodes: &mut Vec<OverseerNode>, places: &[Vec<usize>]) {
        let _restore_when_done = MountResolveSuspended(RESOLVE_AFTER_MOUNT.with(|flag| flag.replace(false)));
        let _counting = resolver::counting(nodes);
        for indices in places {
            let mut at: &[OverseerNode] = nodes;
            let mut found = None;
            for (depth, index) in indices.iter().enumerate() {
                let Some(node) = at.get(*index) else { break };
                if depth + 1 == indices.len() {
                    found = Some(node);
                }
                at = &node.children;
            }
            if found.is_some_and(|node| node.node_type == "mount" && node.children.is_empty()) {
                let _ = Self::perform_load_mount_on_owner(nodes, indices, &[]);
            }
        }
    }

    /// The files a mounted file was worked out from beside its own, as it was last read.
    fn mounted_within(path: &str) -> Vec<(String, String)> {
        held_for(path, |held| held.within.to_vec()).unwrap_or_default()
    }

    /// Parse and resolve a mounted document, reusing the last result while the file on disk
    /// is unchanged.
    ///
    /// Mounts are preloaded after every parse, and the host document is re-parsed on every
    /// edit, so without this a mounted catalog is read, parsed and resolved from scratch for
    /// each keystroke - work that produces an identical answer every time. The file's
    /// modification time and length decide whether the cached copy still applies; anything
    /// that changed the file changes at least one of them.
    pub(crate) fn load_mounted_document(path: &str) -> std::result::Result<std::sync::Arc<Vec<OverseerNode>>, String> {
        let cache = &MOUNTED;

        // Asked before what is held is handed out: one person having read a file is no reason
        // for the next to. Refused, it fails as a file that is not there does, so that what a
        // person may not read cannot be told apart from what does not exist.
        if !crate::access::may_read(path) {
            return Err(format!(
                "Failed to read mount file '{}': {}",
                path,
                std::io::Error::from_raw_os_error(2)
            ));
        }

        let stamp = file_stamp(path);
        // Under the name a mount keeps for its file, so a write through it finds it - see
        // `with_mounted_document`.
        let key = crate::writelock::real_path(std::path::Path::new(path)).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| path.to_string());

        // Entries a host reached past a window of this file's - see `resolver::resolve_document`.
        // Those of lists it has not are the host's own, or another file's. A calendar holds the
        // days it keeps as written as a windowed list holds the entries it leaves out.
        let mut wanted = crate::resolver::held_now();
        let mut held_before: Vec<(String, String)> = Vec::new();
        if let Some(stamp) = stamp {
            let kept = held_for(&key, |held| held.current(stamp).then(|| (held.nodes.clone(), held.held.clone())));
            if let Some((nodes, held)) = kept.flatten() {
                // One walk of the file for all of them. The entries name a list or two, and
                // a walk of the whole file for each one grew with every round: for a host
                // reaching fifty days it was a quarter of the time the file took to read.
                let lists: std::collections::HashSet<&str> = wanted.iter().map(|(list, _)| list.as_str()).collect();
                // The first node at each address, as `addressing::find` would take.
                let mut found: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
                if !lists.is_empty() {
                    crate::addressing::walk(&nodes, &mut |address, n| {
                        if lists.contains(address) && !found.contains_key(address) {
                            let windowed = crate::resolver::is_windowed(n) || n.node_type == "calendar";
                            found.insert(address.to_string(), windowed);
                        }
                    });
                }
                wanted.retain(|(list, _)| found.get(list).copied().unwrap_or(false));
                if wanted.iter().all(|entry| held.contains(entry)) {
                    return Ok(nodes);
                }
                held_before = held;
            }
        }
        // Read again with what it held before as well, so a host reading a day each time does not
        // read the file again for each.
        let also: Vec<(String, String)> =
            held_before.iter().filter(|entry| !wanted.contains(entry)).cloned().collect();
        let mut held_now = wanted.clone();
        held_now.extend(also.iter().cloned());
        let _holding = crate::resolver::holding(also);

        // A file that mounts, through others, a file already being read would be read for ever.
        // The mount that comes round is refused, as a missing file is, and the rest opens.
        if READING.with(|reading| reading.borrow().contains(&key)) {
            CIRCLE_MET.with(|met| met.set(true));
            return Err(format!("Mount comes round to '{}', which is already being read", path));
        }
        READING.with(|reading| reading.borrow_mut().push(key.clone()));
        let _reading = ReadingFile;
        let circle = CircleMet(CIRCLE_MET.with(|met| met.replace(false)));

        let content = crate::writelock::read_to_string(path)
            .map_err(|e| format!("Failed to read mount file '{}': {}", path, e))?;
        let (_rem, mut ext_nodes) = crate::parser::parse_document(&content)
            .map_err(|e| format!("Failed to parse mount file '{}': {:?}", path, e))?;
        // Without the environment: what a mount brings in sits inside its host, and sees the
        // contexts of the place it is mounted at - the environment among them, through the host.
        // Its own mounts are its own, read from its folder: its formulas are worked out here, in
        // its own document, and reach the host only for the contexts - see `formula_evaluator`'s
        // `Frame`.
        //
        // Recorded as it is worked out, so a host can take what reads nothing of its own as it is
        // here rather than work it out again - see `Mounted::reads`.
        let folder = std::path::Path::new(path).parent().map(|dir| dir.to_path_buf());
        let (bases, reads) = crate::dependencies::recorded_apart(|| {
            crate::environment::without(|| {
                crate::docmgr::manager::DocumentManager::with_document(folder, || {
                    crate::docmgr::manager::DocumentManager::without_document_file(|| {
                        Self::preload_mounts(&mut ext_nodes);
                        crate::resolver::resolve_document(&mut ext_nodes);
                        crate::bases::held(&ext_nodes)
                    })
                })
            })
        });
        let mut within = mounts_held(&ext_nodes);
        for base in bases {
            if !within.contains(&base) {
                within.push(base);
            }
        }
        let refused: Vec<String> = within
            .iter()
            .map(|(file, _)| file)
            .filter(|file| !crate::access::may_read_still(file))
            .cloned()
            .collect();
        let held_under = if refused.is_empty() { key } else { held_apart(&key) };

        // Not kept when a mount inside it was refused for a circle: read from elsewhere, the same
        // file may well open whole.
        let circle_met = CIRCLE_MET.with(std::cell::Cell::get);
        drop(circle);
        // Held once, by the cache and by whoever asked: those who only look share it, and the one
        // that writes into it copies it for itself.
        let ext_nodes = std::sync::Arc::new(ext_nodes);
        if let (Some(stamp), false) = (stamp, circle_met) {
            {
                let mut cache = cache.lock();
                let reading = READINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                let bytes = crate::document_cache::footprint(&ext_nodes) + reads.footprint();
                cache.insert(
                    held_under,
                    Mounted { stamp, within: within.into(), refused: refused.into(), held: held_now, reading, nodes: ext_nodes.clone(), reads: std::sync::Arc::new(reads) },
                    bytes,
                    crate::bounded::limit(),
                );
            }
        }
        Ok(ext_nodes)
    }

    pub(super) fn execute_load_mount(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        // Determine target mount: action.parameters.path (optional). If omitted, target is owner.
        let target_indices: Vec<usize> =
            if let Some(OverseerValue::String(path_str)) = action.parameters.get("path") {
                let (segments, _explicit_param, anchored) = Self::split_path_and_param(path_str);
                Self::resolve_target_indices(nodes, owner_path, anchored, &segments).ok_or_else(
                    || OverseerError::ValidationError("load_mount target not found".to_string()),
                )?
            } else {
                owner_indices.to_vec()
            };
        // Use immutable borrow to read source before mutating
        let mount_ro = node_at_indices(nodes, &target_indices).ok_or_else(|| {
            OverseerError::ValidationError("load_mount target not found".to_string())
        })?;
        if mount_ro.node_type != "mount" {
            return Err(OverseerError::ValidationError(
                "load_mount target must be a 'mount' node".to_string(),
            ));
        }
        let source_val = mount_ro
            .parameters
            .get("source")
            .or_else(|| mount_ro.parameters.get(marks::COMPUTED_SOURCE))
            .ok_or_else(|| {
                OverseerError::ValidationError("mount missing 'source' parameter".to_string())
            })?;
        let source = match source_val {
            OverseerValue::String(s) => s.clone(),
            _ => {
                return Err(OverseerError::ValidationError(
                    "mount.source must be a string".to_string(),
                ))
            }
        };
        // Parse source into (file_path, internal_path)
        let (file_path_opt, internal_path): (Option<String>, Vec<String>) = {
            if let Some(pos) = source.to_lowercase().find(".os") {
                let end = pos + 3; // include .os
                let file = source[..end].to_string();
                let rest = source[end..].to_string();
                let segs: Vec<String> = rest
                    .trim_start_matches('/')
                    .split('/')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
                (Some(file), segs)
            } else {
                // No explicit file; treat as absolute/internal path against current document
                (
                    None,
                    source
                        .trim_start_matches('/')
                        .split('/')
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect(),
                )
            }
        };
        // Load source nodes with error capture and status updates
        let mut load_error: Option<String> = None;
        // The file read, and how it stood when it was - see `mount_stamp`.
        let mut read_from: Option<(String, String)> = None;
        // The file's document as the mount cache holds it, shared rather than copied; a mount of
        // the document itself reads it where it is. Only the node mounted is copied out of either.
        let read_file: Option<std::sync::Arc<Vec<OverseerNode>>> = if let Some(fp) = file_path_opt {
            // A mount's source is written relative to the document that declares it, not to
            // wherever the process happens to be running from.
            let fp = crate::docmgr::manager::DocumentManager::resolve_from_document(&fp)
                .to_string_lossy()
                .to_string();
            // Taken before the file is read, so a write landing in between makes the stamp older
            // than what was read, and the next look finds it stale - never the other way round.
            let file = crate::writelock::real_path(std::path::Path::new(&fp)).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| fp.clone());
            read_from = Some((file.clone(), mount_stamp(&file)));
            match Self::load_mounted_document(&fp) {
                Ok(ext_nodes) => Some(ext_nodes),
                Err(message) => {
                    load_error = Some(message);
                    Some(std::sync::Arc::new(Vec::new()))
                }
            }
        } else {
            None
        };
        let loaded_roots: &[OverseerNode] = match &read_file {
            Some(file_nodes) => file_nodes,
            None => nodes,
        };
        // Found as a write back into the file finds it - see `trail_at_names`.
        let found = node_at_names_ref(loaded_roots, &internal_path);
        if found.is_none() && load_error.is_none() && !loaded_roots.is_empty() {
            load_error = Some(format!("mount internal path not found: {}", internal_path.join("/")));
        }
        // Asked before it is copied. Those that bring in many count once for all of them.
        let _counting = RESOLVE_AFTER_MOUNT.with(|flag| flag.get()).then(|| resolver::counting(nodes));
        let named = format!("{}/{}", read_from.as_ref().map_or("", |(file, _)| file), internal_path.join("/"));
        let room = node_at_indices(nodes, &target_indices)
            .map_or(Ok(()), |mount| resolver::take_for_mount(mount, &named, found, target_indices.len()));
        let target_node_opt = match room {
            Ok(()) => found.cloned(),
            Err(why) => {
                load_error = Some(why);
                None
            }
        };
        // Mutate the mount node and set status
        let mount_node =
            node_at_indices_mut(nodes, &target_indices).ok_or_else(|| {
                OverseerError::ValidationError("load_mount target not found".to_string())
            })?;
        // Which file this came from and how it stood, whether it loaded or not: a document held
        // worked out has this mount's content inside it, and is only as current as that file.
        match &read_from {
            Some((file, stamp)) => {
                mount_node.parameters.insert(MOUNT_FILE.to_string(), OverseerValue::String(file.clone()));
                mount_node.parameters.insert(MOUNT_STAMP.to_string(), OverseerValue::String(stamp.clone()));
                let within = Self::mounted_within(file);
                if within.is_empty() {
                    mount_node.parameters.remove(MOUNT_WITHIN);
                } else {
                    mount_node.parameters.insert(MOUNT_WITHIN.to_string(), OverseerValue::String(within_text(&within)));
                }
                mount_node.parameters.insert(MOUNT_PATH.to_string(), OverseerValue::String(internal_path.join("/")));
            }
            None => {
                mount_node.parameters.remove(MOUNT_FILE);
                mount_node.parameters.remove(MOUNT_STAMP);
                mount_node.parameters.remove(MOUNT_WITHIN);
                mount_node.parameters.remove(MOUNT_PATH);
            }
        }
        if let Some(err) = load_error {
            mount_node.children.clear();
            mount_node.parameters.insert(
                marks::MOUNT_STATUS.to_string(),
                OverseerValue::String("error".to_string()),
            );
            mount_node
                .parameters
                .insert(marks::MOUNT_ERROR.to_string(), OverseerValue::String(err));
            Ok(())
        } else if let Some(embed) = target_node_opt {
            mount_node.children = vec![embed];
            mount_node.parameters.insert(
                marks::MOUNT_STATUS.to_string(),
                OverseerValue::String("loaded".to_string()),
            );
            mount_node.parameters.remove(marks::MOUNT_ERROR);
            Ok(())
        } else {
            mount_node.children.clear();
            mount_node.parameters.insert(
                marks::MOUNT_STATUS.to_string(),
                OverseerValue::String("error".to_string()),
            );
            mount_node.parameters.insert(
                marks::MOUNT_ERROR.to_string(),
                OverseerValue::String("mount source resolved to empty document".to_string()),
            );
            Ok(())
        }
    }

    pub(super) fn execute_unload_mount(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        let target_indices: Vec<usize> =
            if let Some(OverseerValue::String(path_str)) = action.parameters.get("path") {
                let (segments, _explicit_param, anchored) = Self::split_path_and_param(path_str);
                Self::resolve_target_indices(nodes, owner_path, anchored, &segments).ok_or_else(
                    || OverseerError::ValidationError("unload_mount target not found".to_string()),
                )?
            } else {
                owner_indices.to_vec()
            };
        let mount_node =
            node_at_indices_mut(nodes, &target_indices).ok_or_else(|| {
                OverseerError::ValidationError("unload_mount target not found".to_string())
            })?;
        if mount_node.node_type != "mount" {
            return Err(OverseerError::ValidationError(
                "unload_mount target must be a 'mount' node".to_string(),
            ));
        }
        mount_node.children.clear();
        mount_node.parameters.insert(
            marks::MOUNT_STATUS.to_string(),
            OverseerValue::String("unloaded".to_string()),
        );
        mount_node.parameters.remove(marks::MOUNT_ERROR);
        // Nothing of the file is held any more, so nothing depends on it.
        mount_node.parameters.remove(MOUNT_FILE);
        mount_node.parameters.remove(MOUNT_STAMP);
        Ok(())
    }
}
