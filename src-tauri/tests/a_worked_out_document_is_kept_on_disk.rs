//! What the cache lets go of is written to disk, and read back rather than worked out again.
//!
//! The server's cache holds about two of the documents in use, and working out one that was let go
//! again was most of what moving between them cost. Read back from a file it is about a third of
//! that. What matters more than the time is that what comes back is the same document: the same values, the same file when it is written, and never a document worked
//! out against a mounted file that has since changed.
//!
//! The memory budget is set to hold one copy of the tasks example and a half, so opening two other
//! copies of it, in folders of their own, pushes out whatever else was held - as moving between the
//! documents does on the server.

use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::FileOperations;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::server::DocumentRoot;
use overseer::source_registry::SourceRegistry;
use overseer::types::*;
use overseer::{app_api, document_cache, document_disk, resolver};
use std::path::{Path, PathBuf};

const HOST: &str = r#"tab t (label="T", mutable=true) {
    mount CATALOG (hidden=true, lazy=false, mutable=false, source="side.os/s/Things") { }

    div (hidden=true) {
        div Use (layout="horizontal") {
            string thing = ""
            float worth = $(/t/CATALOG/Things.filter(|x| x/handle == ../thing).map(|x| x/worth).sum())
        }
    }

    list uses (entry=<Use>) {
        - {
            - thing = "a"
        }
    }
}
"#;

const SIDE: &str = r#"tab s (label="S", mutable=true) {
    div (hidden=true) {
        div Thing (layout="horizontal") {
            string handle = ""
            int worth = 0
        }
    }

    list Things (entry=<Thing>, key="handle") {
        - {
            - handle = "a"
            - worth = 1
        }
    }
}
"#;

const TASKS: &str = "../examples/tasks/tasks.os";
const TASKS_TEMPLATE: &str = "../library/tasks/tasks_template.os";

/// The budgets, the cache and the registry are all process-wide.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Sandbox {
    root: PathBuf,
    documents: PathBuf,
    cache: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        document_disk::settled();
        document_disk::set_override(None);
        document_cache::set_budget_override(None);
        app_api::forget_baseline();
        app_api::forget_dependencies();
        FormulaEvaluator::set_time_override(None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn sandbox(tag: &str) -> Sandbox {
    let root = std::env::temp_dir().join(format!("overseer_on_disk_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let documents = root.join("documents");
    let cache = root.join("cache");
    for folder in ["documents", "other", "another"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::copy(TASKS, root.join(folder).join("tasks.os")).unwrap();
    }
    std::fs::write(documents.join("host.os"), HOST).unwrap();
    std::fs::write(documents.join("side.os"), SIDE).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    // The tasks show the minute of the day, and an open holds the clock still only for itself: two
    // opens compared whole would differ whenever the minute turned between them.
    FormulaEvaluator::set_time_override(Some("2026-08-12T12:00:00Z".parse().unwrap()));
    // Measured rather than guessed, so the documents can grow without the tests going wrong.
    document_cache::set_budget_override(Some(512 * 1024 * 1024));
    document_disk::set_override(Some(None));
    let documents = documents.canonicalize().unwrap();
    open(&root.join("another"), "tasks.os");
    let one = document_cache::held().1;
    app_api::forget_baseline();
    app_api::forget_dependencies();
    document_cache::set_budget_override(Some(one * 3 / 2));
    document_disk::set_override(Some(Some((cache.clone(), 512 * 1024 * 1024))));
    Sandbox { root, documents, cache }
}

/// Opened as the server opens it, in its own folder.
fn open(folder: &Path, name: &str) -> Vec<OverseerNode> {
    let folder = folder.canonicalize().unwrap();
    let text = std::fs::read_to_string(folder.join(name)).unwrap();
    DocumentManager::with_document(Some(folder), || {
        app_api::load_document_with_dependencies(text).expect("open")
    })
}

/// The folder served as the server serves it, its settings the process's own: what is looked up
/// outside a request, as `kept` does, sees the documents through them.
fn served(folder: &Path) -> DocumentRoot {
    let root = DocumentRoot::new(folder).unwrap();
    overseer::environment::set_file(Some(root.settings_file()));
    root
}

/// Open two other copies of the tasks, which leaves room in memory for nothing else.
fn push_out(sandbox: &Sandbox) {
    open(&sandbox.root.join("other"), "tasks.os");
    open(&sandbox.root.join("another"), "tasks.os");
    document_disk::settled();
}

/// The file the document in this folder was written to, if it was.
fn kept(folder: &Path, name: &str) -> Option<PathBuf> {
    document_disk::settled();
    let folder = folder.canonicalize().unwrap();
    let text = std::fs::read_to_string(folder.join(name)).unwrap();
    document_disk::where_kept(&text, &Some(folder))
}

/// A document with the ids of its snapshots taken off. They name a parse in the registry, and a
/// document read back is given a parse of its own - see `SourceRegistry::restore`.
fn without_ids(nodes: &[OverseerNode]) -> Vec<OverseerNode> {
    fn strip(nodes: &mut [OverseerNode]) {
        for node in nodes {
            node.set_source_id(None);
            strip(&mut node.children);
        }
    }
    let mut nodes = nodes.to_vec();
    strip(&mut nodes);
    nodes
}

fn worth(nodes: &[OverseerNode], address: &str) -> Option<f64> {
    match overseer::addressing::find(nodes, address)?.parameters.get("_computed_value") {
        Some(OverseerValue::Integer(i)) => Some(*i as f64),
        Some(OverseerValue::Float(f)) => Some(*f),
        _ => None,
    }
}

#[test]
fn a_document_let_go_comes_back_from_disk_as_it_was() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("same");
    let first = open(&sandbox.documents, "tasks.os");
    assert!(kept(&sandbox.documents, "tasks.os").is_none(), "written down while still held");
    push_out(&sandbox);
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "what was let go was not written down");

    // As after a restart: nothing the parse registered is left.
    SourceRegistry::reset();
    let whole = resolver::times_worked_out_whole();
    let again = open(&sandbox.documents, "tasks.os");
    assert_eq!(
        resolver::times_worked_out_whole(),
        whole,
        "the document was worked out again rather than read back"
    );
    assert!(kept(&sandbox.documents, "tasks.os").is_none(), "read back and still on disk");
    assert_eq!(without_ids(&again), without_ids(&first), "what came back is not what was let go");
    assert_eq!(
        serde_json::to_string(&without_ids(&again)).unwrap(),
        serde_json::to_string(&without_ids(&first)).unwrap(),
        "the same, but not in the same order"
    );
    let text = std::fs::read_to_string(sandbox.documents.join("tasks.os")).unwrap();
    assert_eq!(
        FileOperations::serialize_nodes(&again).unwrap(),
        text,
        "written out after coming back from disk, the document is not the file it came from"
    );
}

/// A document is put in memory in two steps, the graph and then the tree, and only the two together
/// are written down. Too large for memory, each half was let go on its own, and nothing ever was.
#[test]
fn a_document_too_large_for_memory_is_kept_on_disk() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("too_large");
    document_cache::set_budget_override(Some(1024));
    let first = open(&sandbox.documents, "tasks.os");
    assert_eq!(document_cache::held(), (0, 0), "held in memory over its budget");
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "too large for memory, and not written down");

    let whole = resolver::times_worked_out_whole();
    let again = open(&sandbox.documents, "tasks.os");
    assert_eq!(
        resolver::times_worked_out_whole(),
        whole,
        "the document was worked out again rather than read back"
    );
    assert_eq!(without_ids(&again), without_ids(&first), "what came back is not what was let go");
    assert_eq!(document_cache::held(), (0, 0), "held in memory over its budget once read back");
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "read back, and not written down again");

    // Read back on every open, it holds its snapshots once, not once for every open.
    let scopes = SourceRegistry::held().0;
    open(&sandbox.documents, "tasks.os");
    open(&sandbox.documents, "tasks.os");
    assert_eq!(SourceRegistry::held().0, scopes, "each read back holds its snapshots over again");
}

/// Half a document waits for its other half only until something else is put.
#[test]
fn half_a_document_too_large_for_memory_is_not_held_past_the_next() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("half");
    document_cache::set_budget_override(Some(1024));
    let text = std::fs::read_to_string(sandbox.documents.join("tasks.os")).unwrap();
    document_cache::put_graph(&text, overseer::dependencies::Graph::default());
    assert_eq!(document_cache::held().0, 1, "half a document was not waited for");
    open(&sandbox.root.join("other"), "tasks.os");
    assert_eq!(document_cache::held(), (0, 0), "half a document held past the next");
}

#[test]
fn a_write_to_a_document_read_back_from_disk_writes_what_it_always_did() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let header = || OverseerValue::String("# Today".into());
    // The same write made twice: once to a document held in memory, and once to one let go and
    // read back after a restart.
    let expected = {
        let sandbox = sandbox("write_held");
        let root = served(&sandbox.documents);
        root.open("tasks.os").expect("open");
        root.set_at("tasks.os", "tasks/header", header()).expect("a write");
        std::fs::read_to_string(sandbox.documents.join("tasks.os")).unwrap()
    };
    let sandbox = sandbox("write_disk");
    let root = served(&sandbox.documents);
    root.open("tasks.os").expect("open");
    push_out(&sandbox);
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "what was let go was not written down");
    SourceRegistry::reset();
    let whole = resolver::times_worked_out_whole();
    root.set_at("tasks.os", "tasks/header", header()).expect("a write");
    assert_eq!(
        resolver::times_worked_out_whole(),
        whole,
        "the write worked the document out again rather than starting from the one on disk"
    );
    let written = std::fs::read_to_string(sandbox.documents.join("tasks.os")).unwrap();
    assert!(written.contains("# Today"), "the write did not reach the file");
    assert_eq!(written, expected, "starting from disk, the write wrote something else");
}

#[test]
fn a_change_to_a_mounted_file_is_not_read_past() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("mount");
    let before = open(&sandbox.documents, "host.os");
    assert_eq!(worth(&before, "t/uses/Use__1/worth"), Some(1.0));
    push_out(&sandbox);
    assert!(kept(&sandbox.documents, "host.os").is_some(), "what was let go was not written down");

    // A different length, so the stamp moves however coarse the clock on the file is.
    std::fs::write(sandbox.documents.join("side.os"), SIDE.replace("- worth = 1", "- worth = 17")).unwrap();
    let after = open(&sandbox.documents, "host.os");
    assert_eq!(
        worth(&after, "t/uses/Use__1/worth"),
        Some(17.0),
        "handed back as worked out against the mounted file before it changed"
    );
}

#[test]
fn the_same_text_in_another_folder_is_not_read_back() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("folder");
    open(&sandbox.documents, "tasks.os");
    push_out(&sandbox);
    assert!(kept(&sandbox.documents, "tasks.os").is_some());

    let elsewhere = sandbox.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::copy(TASKS, elsewhere.join("tasks.os")).unwrap();
    let whole = resolver::times_worked_out_whole();
    open(&elsewhere, "tasks.os");
    assert!(
        resolver::times_worked_out_whole() > whole,
        "a document worked out in one folder was handed out in another"
    );
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "another folder's file was taken");
}

#[test]
fn a_damaged_file_is_worked_out_again_and_not_kept() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("damaged");
    let first = open(&sandbox.documents, "tasks.os");
    push_out(&sandbox);
    let file = kept(&sandbox.documents, "tasks.os").expect("written down");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();

    let whole = resolver::times_worked_out_whole();
    let again = open(&sandbox.documents, "tasks.os");
    assert!(resolver::times_worked_out_whole() > whole, "half a file was read as a document");
    assert_eq!(without_ids(&again), without_ids(&first));
    assert!(kept(&sandbox.documents, "tasks.os").is_none(), "the damaged file was left behind");
}

#[test]
fn the_files_are_kept_within_their_budget() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("budget");
    open(&sandbox.documents, "tasks.os");
    push_out(&sandbox);
    let file = kept(&sandbox.documents, "tasks.os").expect("written down");
    let one = std::fs::metadata(&file).unwrap().len() as usize;

    // Room for one file of the tasks and not two: the copy let go next is written, and the one
    // written before it goes.
    document_disk::set_override(Some(Some((sandbox.cache.clone(), one * 3 / 2))));
    std::thread::sleep(std::time::Duration::from_millis(50));
    open(&sandbox.documents, "host.os");
    push_out(&sandbox);
    assert!(kept(&sandbox.documents, "tasks.os").is_none(), "the budget was not kept");
    let held: Vec<_> = std::fs::read_dir(&sandbox.cache)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .map(|e| e.metadata().unwrap().len() as usize)
        .collect();
    assert!(!held.is_empty(), "nothing was kept at all");
    assert!(held.iter().sum::<usize>() <= one * 3 / 2, "the budget was not kept");
}

const INHERITS: &str = r#"<kinds/kind.os/kind> kind {
    - name = "Mine"
}
"#;

const KIND: &str = r#"div (hidden=true) {
    tab kind (label="Kind", mutable=true) {
        string name = ""
        string origin = "first"
        string shown = $(../origin)
    }
}
"#;

/// A library holding the base `INHERITS` names, its `origin` set to this, and the tasks template:
/// the tasks example is made from it, and the copies that push the others out of memory are
/// looked for in whichever library the test has put in place.
fn library(sandbox: &Sandbox, name: &str, origin: &str) -> PathBuf {
    let library = sandbox.root.join(name);
    std::fs::create_dir_all(library.join("kinds")).unwrap();
    std::fs::write(library.join("kinds/kind.os"), KIND.replace("first", origin)).unwrap();
    std::fs::create_dir_all(library.join("tasks")).unwrap();
    std::fs::copy(TASKS_TEMPLATE, library.join("tasks/tasks_template.os")).unwrap();
    library.canonicalize().unwrap()
}

fn origin(nodes: &[OverseerNode]) -> Option<OverseerValue> {
    let params = &overseer::addressing::find(nodes, "kind/shown")?.parameters;
    params.get("_computed_value").or_else(|| params.get("value")).cloned()
}

/// `OVERSEER_LIBRARY` for the duration of a test, given back when it ends.
struct Library(Option<std::ffi::OsString>);

impl Library {
    fn at(folder: &Path) -> Library {
        let was = std::env::var_os("OVERSEER_LIBRARY");
        std::env::set_var("OVERSEER_LIBRARY", folder);
        Library(was)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        match &self.0 {
            Some(was) => std::env::set_var("OVERSEER_LIBRARY", was),
            None => std::env::remove_var("OVERSEER_LIBRARY"),
        }
    }
}

/// The document that inherits from the library, worked out with its base as it was, let go to
/// disk, and shown to come back from there while nothing has changed.
fn kept_inheriting(sandbox: &Sandbox) {
    std::fs::write(sandbox.documents.join("inherits.os"), INHERITS).unwrap();
    let before = open(&sandbox.documents, "inherits.os");
    assert_eq!(origin(&before), Some(OverseerValue::String("first".into())));
    push_out(sandbox);
    assert!(kept(&sandbox.documents, "inherits.os").is_some(), "what was let go was not written down");
    let whole = resolver::times_worked_out_whole();
    open(&sandbox.documents, "inherits.os");
    assert_eq!(
        resolver::times_worked_out_whole(),
        whole,
        "worked out again with nothing changed, so the disk was never read"
    );
    push_out(sandbox);
    assert!(kept(&sandbox.documents, "inherits.os").is_some(), "let go again and not written down");
}

#[test]
fn a_base_changed_in_its_library_is_not_read_past() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("base");
    let folder = library(&sandbox, "library", "first");
    let _library = Library::at(&folder);
    kept_inheriting(&sandbox);

    std::fs::write(folder.join("kinds/kind.os"), KIND.replace("first", "changed in place")).unwrap();
    let after = open(&sandbox.documents, "inherits.os");
    assert_eq!(
        origin(&after),
        Some(OverseerValue::String("changed in place".into())),
        "handed back as worked out against the base before it changed"
    );
}

#[test]
fn a_library_put_elsewhere_is_not_read_past() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("library");
    let first = library(&sandbox, "library", "first");
    let second = library(&sandbox, "library_elsewhere", "second");
    let _first = Library::at(&first);
    kept_inheriting(&sandbox);

    let _second = Library::at(&second);
    let after = open(&sandbox.documents, "inherits.os");
    assert_eq!(
        origin(&after),
        Some(OverseerValue::String("second".into())),
        "handed back as worked out against the library it was looked for in before"
    );
}

/// As a server asked to stop does: what is still in memory is written down for the next to start,
/// and stays in memory for the requests under way.
#[test]
fn a_document_still_held_when_the_server_stops_is_there_for_the_next() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("stop");
    let first = open(&sandbox.documents, "tasks.os");
    let held = document_cache::held();
    document_cache::keep_for_the_next_start();
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "what was held was not written down");
    assert_eq!(document_cache::held(), held, "writing it down took it out of memory");

    // The next server: nothing in memory, and nothing the parse registered.
    app_api::forget_baseline();
    app_api::forget_dependencies();
    SourceRegistry::reset();
    let whole = resolver::times_worked_out_whole();
    let again = open(&sandbox.documents, "tasks.os");
    assert_eq!(resolver::times_worked_out_whole(), whole, "worked out again rather than read back");
    assert_eq!(without_ids(&again), without_ids(&first), "what came back is not what was held");
}

#[test]
fn a_document_out_being_changed_when_the_server_stops_is_passed_over() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("stop_taken");
    document_cache::set_budget_override(Some(512 * 1024 * 1024));
    open(&sandbox.documents, "host.os");
    open(&sandbox.documents, "tasks.os");
    let folder = sandbox.documents.canonicalize().unwrap();
    let text = std::fs::read_to_string(folder.join("host.os")).unwrap();
    let taken = DocumentManager::with_document(Some(folder), || document_cache::take_nodes(&text));
    assert!(taken.is_some(), "the document was not held to be taken");
    document_cache::keep_for_the_next_start();
    assert!(kept(&sandbox.documents, "host.os").is_none(), "half a document was written down");
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "the one beside it was not written down");
}

/// The trim removes the file written longest ago, which at a stop is the document used last: what
/// does not fit beside it is not written at all.
#[test]
fn at_a_stop_the_documents_used_last_are_the_ones_kept() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("stop_room");
    document_cache::set_budget_override(Some(512 * 1024 * 1024));
    open(&sandbox.root.join("other"), "tasks.os");
    open(&sandbox.documents, "tasks.os");
    document_cache::keep_for_the_next_start();
    let one = std::fs::metadata(kept(&sandbox.documents, "tasks.os").unwrap()).unwrap().len() as usize;
    let _ = std::fs::remove_dir_all(&sandbox.cache);

    document_disk::set_override(Some(Some((sandbox.cache.clone(), one * 3 / 2))));
    document_cache::keep_for_the_next_start();
    assert!(kept(&sandbox.documents, "tasks.os").is_some(), "the one used last was not kept");
    assert!(kept(&sandbox.root.join("other"), "tasks.os").is_none(), "more was kept than there is room for");
}

#[test]
fn a_program_built_from_other_sources_reads_none_of_what_was_kept() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("sources");
    open(&sandbox.documents, "tasks.os");
    document_cache::keep_for_the_next_start();
    document_disk::settled();
    document_disk::pretend_build(Some("other sources"));
    let found = kept(&sandbox.documents, "tasks.os");
    document_disk::pretend_build(None);
    assert!(found.is_none(), "a changed program would be handed what the old one worked out");
    assert!(kept(&sandbox.documents, "tasks.os").is_some());
}

/// The library's icons are written into a document that offers them, and come with the page, which
/// a release may change without changing the program.
#[test]
fn a_page_with_other_icons_reads_none_of_what_was_kept() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = sandbox("icons");
    open(&sandbox.documents, "tasks.os");
    document_cache::keep_for_the_next_start();
    document_disk::settled();
    let before = overseer::environment::icons();
    overseer::environment::set_icons(vec!["carrot".to_string()]);
    let found = kept(&sandbox.documents, "tasks.os");
    overseer::environment::set_icons(before);
    assert!(found.is_none());
    assert!(kept(&sandbox.documents, "tasks.os").is_some());
}
