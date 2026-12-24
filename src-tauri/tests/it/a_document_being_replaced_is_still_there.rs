//! A document looked for while it is being replaced is found, and is as private as ever.
//!
//! A write puts a new file in the old one's place. On Windows, working out the real path of a
//! file at that moment can answer that there is none, that it may not be looked at, or name the place deleted files are kept,
//! though the file can be read throughout. A read that met a write was told the document does not
//! exist, the check of who may read it took it for a missing file, which anyone may ask for, and
//! two writers of one document could each hold a lock of their own.

use crate::common::shared;
use overseer::access::{Asker, Need};
use overseer::server::{DocumentRoot, RequestError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const READERS: usize = 4;
const READS: usize = 1500;

const TEXT: &str = "int hits (mutable=true) = 1\n";

fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_replaced_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("ap31")).expect("make the root");
    std::fs::write(root.join("ap31/b.os"), TEXT).expect("write");
    root.canonicalize().expect("the root")
}

/// `look`, many times over from several threads, while `file` is replaced without a pause. What
/// it finds wrong is returned.
fn while_replaced(file: &Path, look: impl Fn() -> Result<(), String> + Sync) -> Vec<String> {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                overseer::writelock::replace(file, TEXT.as_bytes()).expect("replace");
            }
        });
        let readers: Vec<_> = (0..READERS)
            .map(|_| scope.spawn(|| (0..READS).filter_map(|_| look().err()).collect::<Vec<_>>()))
            .collect();
        let wrong: Vec<Vec<String>> = readers.into_iter().map(|r| r.join().unwrap_or_else(|_| vec!["a reader panicked".into()])).collect();
        done.store(true, Ordering::Relaxed);
        writer.join().expect("the writer");
        wrong.into_iter().flatten().collect()
    })
}

#[test]
fn a_read_that_meets_a_write_finds_the_document() {
    let _shared = shared();
    let root = folder("found");
    let service = DocumentRoot::new(&root).expect("a root");
    let wrong = while_replaced(&root.join("ap31/b.os"), || {
        service.source("ap31/b.os").map(|_| ()).map_err(|e| format!("{:?}", e))
    });
    assert!(wrong.is_empty(), "{} reads failed, the first with {}", wrong.len(), wrong[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_document_has_one_real_path_while_it_is_replaced() {
    let root = folder("one_path");
    let file = root.join("ap31/b.os");
    // What a lock, a watcher and a held mount are each known by.
    let wrong = while_replaced(&file, || match overseer::writelock::real_path(&file) {
        Ok(real) if real == file => Ok(()),
        other => Err(format!("{:?}", other)),
    });
    assert!(wrong.is_empty(), "{} times {}", wrong.len(), wrong[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_document_not_shared_is_refused_while_it_is_replaced() {
    let _shared = shared();
    let root = folder("private");
    let file = root.join("ap31/b.os");
    let wrong = while_replaced(&file, || {
        let allowed = overseer::access::within(Asker::Person("bob".into()), &root, || {
            overseer::access::may(&file, Need::Read)
        });
        if allowed { Err("bob was allowed to read it".to_string()) } else { Ok(()) }
    });
    assert!(wrong.is_empty(), "{} times {}", wrong.len(), wrong[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_document_that_is_not_there_is_still_missing() {
    let _shared = shared();
    let root = folder("missing");
    let service = DocumentRoot::new(&root).expect("a root");
    assert!(matches!(service.source("ap31/none.os"), Err(RequestError::NotFound(_))));
    let _ = std::fs::remove_dir_all(&root);
}
