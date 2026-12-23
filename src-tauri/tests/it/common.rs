//! What the tests share.

use overseer::types::{OverseerError, OverseerValue};
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};

/// What the crate keeps for the whole process - the snapshots of every parse, the documents held
/// worked out, the view state, the folder of the current document, the overrides of its caches -
/// is one for every module, as they run in one process.
///
/// A test that resets or sets any of it, or relies on nobody else touching it while it runs, holds
/// it on its own: `serial`. Every other test shares it: `shared`, so that one that resets what the
/// rest rely on - `SourceRegistry::reset` takes the snapshots a save writes from - waits until
/// none is running.
static PROCESS: RwLock<()> = RwLock::new(());

/// Holds the process alone until the guard is dropped.
pub fn serial() -> RwLockWriteGuard<'static, ()> {
    PROCESS.write()
}

/// Holds the process beside the other tests sharing it, until the guard is dropped.
///
/// Taken even while a test waits to hold it alone. A lock that makes the shared wait behind it
/// leaves every thread but one idle for as long as the slowest shared test runs, and the run takes
/// twice as long; the tests waiting for it alone get it once the shared ones are through.
pub fn shared() -> RwLockReadGuard<'static, ()> {
    PROCESS.read_recursive()
}

/// Runs `body` holding the process alone.
pub fn serialised<T>(body: impl FnOnce() -> T) -> T {
    let _guard = serial();
    body()
}

/// Every `.os` file under a folder, at any depth, in a fixed order.
pub fn documents_under(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("os") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The examples and the library, the documents that ship with the repository.
pub fn shipped_documents() -> Vec<std::path::PathBuf> {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = documents_under(&here.join("../examples"));
    all.extend(documents_under(&here.join("../library")));
    all
}

/// The first line two texts differ on, said so a person can see it.
pub fn first_difference(was: &str, now: &str) -> String {
    let differs = was.lines().zip(now.lines()).enumerate().find(|(_, (a, b))| a != b);
    match differs {
        Some((n, (a, b))) => format!(
            "line {} changed\n      was: {}\n      now: {}",
            n + 1,
            a.trim_end(),
            b.trim_end()
        ),
        None => format!("same lines, different length: {} bytes became {}", was.len(), now.len()),
    }
}

/// Works out each row's formula and holds it to the row's answer: a value as `Debug` writes it,
/// `Integer(3)`, or the whole text of an error. Every row that differs is said, not the first
/// alone.
pub fn every_row_holds(rows: &[(&str, &str)], eval: impl Fn(&str) -> Result<OverseerValue, OverseerError>) {
    let differ: Vec<String> = rows
        .iter()
        .filter_map(|(formula, expected)| {
            let got = match eval(formula) {
                Ok(value) => format!("{value:?}"),
                Err(error) => error.to_string(),
            };
            (got != *expected).then(|| format!("{formula}\n  expected {expected}\n  got      {got}"))
        })
        .collect();
    assert!(differ.is_empty(), "{} of {} rows differ:\n{}", differ.len(), rows.len(), differ.join("\n"));
}
