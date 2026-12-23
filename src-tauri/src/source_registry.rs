#[cfg(test)]
use parking_lot::ReentrantMutex;
use parking_lot::RwLock;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    LazyLock,
};

use crate::types::NodeSourceSnapshot;

/// Everything retained for one parse of one document.
struct ScopeData {
    /// The same snapshots the parsed nodes hold, not copies of them.
    snapshots: HashMap<u64, std::sync::Arc<NodeSourceSnapshot>>,
    /// What follows the last top-level node's own text, to the end of that file: blank lines,
    /// comments, the newline that ends it. None until a parse has come to the end.
    trailing: Option<String>,
    /// The highest number given to a snapshot registered outside any parse.
    node_counter: u64,
    /// When a parse last began or ended in it, or gave it back from disk - see `let_go_idle`.
    used: std::time::Instant,
}

impl Default for ScopeData {
    fn default() -> Self {
        ScopeData {
            snapshots: HashMap::new(),
            trailing: None,
            node_counter: 0,
            used: std::time::Instant::now(),
        }
    }
}

impl ScopeData {
    /// Whether a tree still holds nodes of this parse.
    ///
    /// Such a tree holds its snapshots itself, but the comments after the document's last node are
    /// only here: let go of while the document cache held the tree, they were missing from the
    /// file the next write made. Every tree of a parse shares the registry's own snapshots - see
    /// `register` and `restore` - so one held anywhere else says there is one.
    fn needed(&self) -> bool {
        self.snapshots.values().any(|snapshot| std::sync::Arc::strong_count(snapshot) > 1)
    }
}

/// Scope reused for a given source text, keyed by its hash.
///
/// Without this, every parse takes a fresh scope, and a mounted document is re-parsed on
/// every preload - which is once per edit. Scopes then churn fast enough to evict the host
/// document's own snapshots while it is still open, and the next save reformats every node
/// whose snapshot has gone: braces, comments, indentation and parameter order all lost.
/// Identical text yields identical snapshots, so it can share one scope no matter how often
/// it is parsed.
static SCOPE_BY_TEXT: LazyLock<RwLock<HashMap<u64, u64>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

fn text_hash(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

/// Scope a parse's snapshots were restored under, keyed by what they hold - see `restore`.
static SCOPE_BY_SNAPSHOTS: LazyLock<RwLock<HashMap<u64, u64>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

static SCOPES: LazyLock<RwLock<HashMap<u64, ScopeData>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));
/// Creation order, used to evict the oldest scopes once too many are retained.
static SCOPE_ORDER: LazyLock<RwLock<VecDeque<u64>>> = LazyLock::new(|| RwLock::new(VecDeque::new()));
/// Scopes with a parse still in progress somewhere, and how many; never evicted.
static ACTIVE_SCOPES: LazyLock<RwLock<HashMap<u64, usize>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

static SCOPE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// One parse in progress on this thread.
struct Parsing {
    scope: u64,
    /// Counted by the parse rather than by its scope, so that two threads parsing the same text at
    /// once each number its nodes alike.
    nodes: u64,
    /// How the document ends, once the parse has come to it - see `ScopeData::trailing`.
    trailing: Option<String>,
}

thread_local! {
    /// The parse that `register` and `set_document_trailing` write into. A stack, so a parse
    /// triggered while another is in progress restores the outer one when it finishes.
    static CURRENT_SCOPE: RefCell<Vec<Parsing>> = const { RefCell::new(Vec::new()) };
}

/// How many parsed documents to keep snapshots for. A document is re-parsed on every edit,
/// so this only needs to cover the documents that are live at once - a host plus whatever it
/// mounts - with room to spare. Those a tree is still held of are kept however many there are.
const MAX_RETAINED_SCOPES: usize = 32;

#[cfg(test)]
pub static REGISTRY_TEST_MUTEX: LazyLock<ReentrantMutex<()>> =
    LazyLock::new(|| ReentrantMutex::new(()));

/// Registry of source snapshots, partitioned by document.
///
/// Nodes only carry snapshots in-process (they are skipped during serde), so a snapshot is
/// registered here and the node keeps an opaque id that can travel over the wire. Later
/// stages - the serializer above all - fetch the snapshot by id to replay original trivia.
///
/// Ids are scoped per parse. They have to be: a document that mounts another one has both
/// live simultaneously, and when the registry was a single flat map keyed by a global
/// counter, parsing the mounted file re-issued the same ids over the host's entries. Saving
/// the host then replayed the *mounted* document's text - its comments, its indentation, its
/// nodes - over the host's own. Scoping also makes concurrent parses independent, which
/// matters for tests running in one process.
pub struct SourceRegistry;

/// Marks a parse as in progress. Dropping it restores the previously current scope; the
/// scope's snapshots outlive it, since serialization happens after the parse has finished.
pub struct DocumentScope {
    id: u64,
}

impl Drop for DocumentScope {
    fn drop(&mut self) {
        CURRENT_SCOPE.with(|s| {
            let mut stack = s.borrow_mut();
            let parsing = stack.iter().rposition(|x| x.scope == self.id).map(|pos| stack.remove(pos));
            if let Some(data) = SCOPES.write().get_mut(&self.id) {
                // A parse that never came to the end says nothing about how the text ends.
                if let Some(trailing) = parsing.and_then(|parsing| parsing.trailing) {
                    data.trailing = Some(trailing);
                }
                data.used = std::time::Instant::now();
            }
        });
        let mut active = ACTIVE_SCOPES.write();
        if let Some(parses) = active.get_mut(&self.id) {
            *parses -= 1;
            if *parses == 0 {
                active.remove(&self.id);
            }
        }
    }
}

fn format_id(scope: u64, node: u64) -> String {
    format!("s{}n{}", scope, node)
}

fn parse_id(id: &str) -> Option<(u64, u64)> {
    let body = id.strip_prefix('s')?;
    let (scope, node) = body.split_once('n')?;
    Some((scope.parse().ok()?, node.parse().ok()?))
}

#[cfg_attr(not(test), allow(dead_code))]
impl SourceRegistry {
    /// Begin a parse of `source`. Snapshots registered until the returned guard drops belong
    /// to this document and cannot be confused with any other's.
    ///
    /// Parsing the same text again reuses its scope rather than taking a new one, so a
    /// document that is re-read on every edit - a mounted catalog, say - does not push other
    /// documents' snapshots out of the registry.
    pub fn begin_document(source: &str) -> DocumentScope {
        let hash = text_hash(source);
        let existing = SCOPE_BY_TEXT.read().get(&hash).copied();
        let id = existing.unwrap_or_else(|| SCOPE_COUNTER.fetch_add(1, Ordering::Relaxed));

        // Marked as in use before it is looked at, so that no other thread's parse or sweep lets go
        // of it in between; one that went already is put back under its number. The snapshots it
        // holds are of the same text, and `register` hands them to the nodes of this parse too.
        *ACTIVE_SCOPES.write().entry(id).or_insert(0) += 1;
        {
            let mut order = SCOPE_ORDER.write();
            order.retain(|x| *x != id);
            order.push_back(id);
        }
        SCOPES.write().entry(id).or_default().used = std::time::Instant::now();
        SCOPE_BY_TEXT.write().insert(hash, id);
        CURRENT_SCOPE.with(|s| s.borrow_mut().push(Parsing { scope: id, nodes: 0, trailing: None }));
        Self::evict_old_scopes();
        DocumentScope { id }
    }

    fn evict_old_scopes() {
        let mut order = SCOPE_ORDER.write();
        let active = ACTIVE_SCOPES.read();
        let mut scopes = SCOPES.write();
        while order.len() > MAX_RETAINED_SCOPES {
            // The oldest scope no parse is using and no tree is held of.
            let unneeded = |id: &u64| !active.contains_key(id) && !scopes.get(id).is_some_and(ScopeData::needed);
            let Some(pos) = order.iter().position(unneeded) else {
                break;
            };
            if let Some(id) = order.remove(pos) {
                scopes.remove(&id);
                SCOPE_BY_TEXT.write().retain(|_, scope| *scope != id);
                SCOPE_BY_SNAPSHOTS.write().retain(|_, scope| *scope != id);
            }
        }
    }

    /// Forget the snapshots of the last parse of `source`, unless a parse is using them now or a
    /// tree of it is still held.
    ///
    /// The registry holds snapshots strongly, as a node that comes back from the page carries
    /// only its id: so a tree let go of leaves its snapshots here until 32 newer parses push them
    /// out. For a parse nothing was ever drawn from - a part read only to be summarised - the
    /// page can name none of its ids, and they can go with the tree.
    pub fn forget_text(source: &str) {
        let hash = text_hash(source);
        let Some(id) = SCOPE_BY_TEXT.read().get(&hash).copied() else {
            return;
        };
        // Taken in the order `evict_old_scopes` takes them.
        let mut order = SCOPE_ORDER.write();
        let active = ACTIVE_SCOPES.read();
        let mut scopes = SCOPES.write();
        if active.contains_key(&id) || scopes.get(&id).is_some_and(ScopeData::needed) {
            return;
        }
        scopes.remove(&id);
        order.retain(|x| *x != id);
        SCOPE_BY_TEXT.write().retain(|_, scope| *scope != id);
        SCOPE_BY_SNAPSHOTS.write().retain(|_, scope| *scope != id);
    }

    /// Whether the snapshots of a parse of `source` are held.
    pub fn holds_text(source: &str) -> bool {
        let id = SCOPE_BY_TEXT.read().get(&text_hash(source)).copied();
        id.is_some_and(|id| SCOPES.read().contains_key(&id))
    }

    /// Register a snapshot in the current document's scope, and return its id and the snapshot
    /// for the node to hold: the one an earlier parse of the same text registered there, if it is
    /// still held, so that every tree of the text shares it - see `ScopeData::needed`.
    ///
    /// Registering outside any parse still works - the snapshot lands in a scope of its own -
    /// so a caller that constructs nodes directly is not silently dropped.
    pub fn register(
        snapshot: std::sync::Arc<NodeSourceSnapshot>,
    ) -> (String, std::sync::Arc<NodeSourceSnapshot>) {
        let parsing = CURRENT_SCOPE.with(|s| {
            s.borrow_mut().last_mut().map(|parsing| {
                parsing.nodes += 1;
                (parsing.scope, parsing.nodes)
            })
        });
        let (scope, node) = parsing.unwrap_or_else(|| {
            let scope = Self::begin_document("").id;
            let mut scopes = SCOPES.write();
            let data = scopes.entry(scope).or_default();
            data.node_counter += 1;
            (scope, data.node_counter)
        });
        let mut scopes = SCOPES.write();
        let Some(data) = scopes.get_mut(&scope) else {
            return (format_id(scope, node), snapshot);
        };
        let held = data
            .snapshots
            .get(&node)
            .filter(|held| held.fingerprint == snapshot.fingerprint && held.span() == snapshot.span());
        let snapshot = match held {
            Some(held) => held.clone(),
            None => {
                data.snapshots.insert(node, snapshot.clone());
                snapshot
            }
        };
        (format_id(scope, node), snapshot)
    }

    /// Retrieve a previously registered snapshot by id.
    pub fn get(id: &str) -> Option<std::sync::Arc<NodeSourceSnapshot>> {
        let (scope, node) = parse_id(id)?;
        let scopes = SCOPES.read();
        scopes.get(&scope)?.snapshots.get(&node).cloned()
    }

    /// How many parses' snapshots are held, and roughly how many bytes they hold - for the
    /// server's memory report. Counted as `document_cache::footprint` counts a tree's snapshots,
    /// each snapshot and each text it is a view of once, so a tree still held and the registry
    /// name the same bytes; what the registry holds alone is the trees already let go of.
    pub fn held() -> (usize, usize) {
        let scopes = SCOPES.read();
        let mut texts = HashSet::new();
        let mut bytes = 0;
        for data in scopes.values() {
            bytes += data.trailing.as_ref().map_or(0, String::capacity);
            for snapshot in data.snapshots.values() {
                bytes += std::mem::size_of::<NodeSourceSnapshot>();
                let (text, own) = snapshot.backing();
                for text in std::iter::once(text).chain(own) {
                    if texts.insert(std::sync::Arc::as_ptr(text) as *const u8 as usize) {
                        bytes += text.len();
                    }
                }
            }
        }
        (scopes.len(), bytes)
    }

    /// Let go of the snapshots of every parse no tree is held of, once `limit` has gone by since it
    /// was last parsed - see `document_cache::let_go_idle_everywhere`. Says how many parses went.
    ///
    /// One a tree is held of stays, however long ago it was: what a save writes back of the
    /// document is here. It goes in the first sweep after the tree does.
    pub fn let_go_idle(limit: std::time::Duration) -> usize {
        let now = std::time::Instant::now();
        let mut order = SCOPE_ORDER.write();
        let active = ACTIVE_SCOPES.read();
        let mut scopes = SCOPES.write();
        let before = scopes.len();
        scopes.retain(|id, data| active.contains_key(id) || now.duration_since(data.used) < limit || data.needed());
        order.retain(|id| scopes.contains_key(id));
        SCOPE_BY_TEXT.write().retain(|_, scope| scopes.contains_key(scope));
        SCOPE_BY_SNAPSHOTS.write().retain(|_, scope| scopes.contains_key(scope));
        before - scopes.len()
    }

    /// Number of snapshots registered by the parse that produced `id`. This is what a test
    /// asking "did this document register everything?" actually means - a global count says
    /// nothing now that several documents are retained at once.
    pub fn len_for_document(id: &str) -> usize {
        let Some((scope, _)) = parse_id(id) else {
            return 0;
        };
        SCOPES.read().get(&scope).map_or(0, |d| d.snapshots.len())
    }

    /// Drop every scope. Only for tests that want a clean slate; normal operation relies on
    /// scoping plus eviction rather than wholesale clearing, because clearing is exactly what
    /// used to destroy a host document's snapshots when a mounted file was parsed.
    pub fn reset() {
        SCOPES.write().clear();
        SCOPE_ORDER.write().clear();
        ACTIVE_SCOPES.write().clear();
        SCOPE_BY_TEXT.write().clear();
        SCOPE_BY_SNAPSHOTS.write().clear();
        CURRENT_SCOPE.with(|s| s.borrow_mut().clear());
    }

    /// The parse an id was issued by, and its number within that parse.
    pub fn split_id(id: &str) -> Option<(u64, u64)> {
        parse_id(id)
    }

    pub fn join_id(scope: u64, node: u64) -> String {
        format_id(scope, node)
    }

    /// Give back a parse's snapshots that were stored away, under a scope of their own, and say
    /// which scope that is.
    ///
    /// Never the number the snapshots were stored under: after a restart that number has been
    /// issued again to whatever was parsed first, and even within one process the scope it named
    /// may since have been reused for other text. The nodes coming back with them are renumbered
    /// to match - see `document_disk`.
    ///
    /// The same snapshots given back again take the scope they were given back under before,
    /// while it is held: a document too large for memory is read back from disk on every open,
    /// and each took a scope of its own, which held the snapshots of a 10,000-entry catalogue -
    /// 44 MB - over again every time until 32 of them were held. What the page still holds ids
    /// of reads the same snapshots under the same numbers.
    ///
    /// Returned with it are the snapshots for the nodes to hold: those already held under that
    /// scope, so that every tree given back shares them - see `ScopeData::needed`.
    pub fn restore(
        trailing: Option<String>,
        snapshots: Vec<(u64, std::sync::Arc<NodeSourceSnapshot>)>,
    ) -> (u64, HashMap<u64, std::sync::Arc<NodeSourceSnapshot>>) {
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            trailing.hash(&mut hasher);
            for (node, snapshot) in &snapshots {
                (node, snapshot.fingerprint, snapshot.span(), snapshot.leading_trivia(), snapshot.trailing_trivia())
                    .hash(&mut hasher);
            }
            hasher.finish()
        };
        let held = SCOPE_BY_SNAPSHOTS.read().get(&key).copied();
        // Taken under one lock with what it holds, so it cannot go between the two.
        let held = held.and_then(|id| {
            let mut scopes = SCOPES.write();
            let data = scopes.get_mut(&id)?;
            data.used = std::time::Instant::now();
            Some((id, data.snapshots.clone()))
        });
        let (id, shared) = held.unwrap_or_else(|| {
            let id = SCOPE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let node_counter = snapshots.iter().map(|(node, _)| *node).max().unwrap_or(0);
            let snapshots: HashMap<_, _> = snapshots.into_iter().collect();
            let shared = snapshots.clone();
            SCOPES.write().insert(id, ScopeData { snapshots, trailing, node_counter, ..Default::default() });
            (id, shared)
        });
        {
            let mut order = SCOPE_ORDER.write();
            order.retain(|x| *x != id);
            order.push_back(id);
        }
        SCOPE_BY_SNAPSHOTS.write().insert(key, id);
        Self::evict_old_scopes();
        (id, shared)
    }

    /// Say how the document being parsed ends - see `ScopeData::trailing`. Said of the parse in
    /// progress, and kept with its scope once it is done.
    pub fn set_document_trailing(text: &str) {
        CURRENT_SCOPE.with(|s| {
            if let Some(parsing) = s.borrow_mut().last_mut() {
                parsing.trailing = Some(text.to_string());
            }
        });
    }

    /// What follows the last node of the document that owns `id`, if that document is still held.
    /// An empty text says that nothing does, not even a newline.
    ///
    /// Non-destructive: serializing a document twice must produce the same text both times,
    /// and the trailing belongs to the scope for as long as the scope is retained.
    pub fn document_trailing_for_id(id: &str) -> Option<String> {
        let (scope, _) = parse_id(id)?;
        SCOPES.read().get(&scope)?.trailing.clone()
    }
}
