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

/// Opening a document costs far more than looking at a file, and with the fault back even
/// thousands of opens did not always meet it.
/// `a_document_mounting_a_file_refused_for_a_moment_finds_it` meets it every time.
const OPENS: usize = 200;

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
fn while_replaced(file: &Path, times: usize, look: impl Fn() -> Result<(), String> + Sync) -> Vec<String> {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                overseer::writelock::replace(file, TEXT.as_bytes()).expect("replace");
            }
        });
        let readers: Vec<_> = (0..READERS)
            .map(|_| scope.spawn(|| (0..times).filter_map(|_| look().err()).collect::<Vec<_>>()))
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
    let wrong = while_replaced(&root.join("ap31/b.os"), READS, || {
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
    let wrong = while_replaced(&file, READS, || match overseer::writelock::real_path(&file) {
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
    let wrong = while_replaced(&file, READS, || {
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

#[test]
fn a_file_being_replaced_can_be_read() {
    use overseer::writelock;
    let root = folder("read");
    let file = root.join("ap31/b.os");
    let wrong = while_replaced(&file, READS, || {
        let said = |what: &str, e: std::io::Error| format!("{}: {}", what, e);
        let text = writelock::read_to_string(&file).map_err(|e| said("the text", e))?;
        let bytes = writelock::read(&file).map_err(|e| said("the bytes", e))?;
        writelock::metadata(&file).map_err(|e| said("the stamp", e))?;
        writelock::open(&file).map_err(|e| said("opening it", e))?;
        if text == TEXT && bytes == TEXT.as_bytes() { Ok(()) } else { Err(format!("it said {:?}", text)) }
    });
    assert!(wrong.is_empty(), "{} reads failed, the first with {}", wrong.len(), wrong[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_document_mounting_a_file_being_replaced_finds_it() {
    let _shared = shared();
    let root = folder("mounted");
    std::fs::write(root.join("ap31/a.os"), "mount held (source=\"b.os\", lazy=false) { }\n").expect("write");
    let service = DocumentRoot::new(&root).expect("a root");
    let wrong = while_replaced(&root.join("ap31/b.os"), OPENS, || {
        let nodes = service.open_for("", "ap31/a.os").map_err(|e| format!("{:?}", e))?;
        let brought = nodes[0].children.iter().any(|child| child.name == "hits");
        if brought { Ok(()) } else { Err(format!("{:?}", nodes[0])) }
    });
    assert!(wrong.is_empty(), "{} opens failed, the first with {}", wrong.len(), wrong[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_that_cannot_be_read_says_so_without_a_wait() {
    use overseer::writelock;
    let root = folder("refused");
    // The quickest of many, which a busy machine does not slow down: a wait is in every one.
    let quickest = (0..50)
        .map(|_| {
            let began = std::time::Instant::now();
            let missing = writelock::read_to_string(root.join("ap31/none.os")).expect_err("there is none");
            assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
            assert!(writelock::read(root.join("ap31")).is_err(), "a folder is no file");
            began.elapsed()
        })
        .min();
    assert!(quickest < Some(std::time::Duration::from_millis(50)), "it took {:?}", quickest);
    let _ = std::fs::remove_dir_all(&root);
}

/// A file on its way out, which Windows refuses to open though it is still listed: what a reader
/// meets for an instant while the file is replaced, held for as long as a test needs it.
#[cfg(windows)]
mod going {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::path::Path;
    use std::time::Duration;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(file: *mut std::ffi::c_void, class: i32, info: *const u8, size: u32) -> i32;
    }

    pub struct Going(std::fs::File);

    impl Going {
        pub fn mark(file: &Path) -> Going {
            const DELETE: u32 = 0x0001_0000;
            let going = Going(std::fs::File::options().access_mode(DELETE).open(file).expect("open to delete"));
            going.set(true);
            let refused = std::fs::File::open(file).expect_err("it is on its way out");
            assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
            going
        }

        fn set(&self, delete: bool) {
            const DISPOSITION: i32 = 4;
            let done = unsafe { SetFileInformationByHandle(self.0.as_raw_handle().cast(), DISPOSITION, &u8::from(delete), 1) };
            assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
        }
    }

    impl Drop for Going {
        fn drop(&mut self) {
            self.set(false);
        }
    }

    /// `look`, begun while `file` is refused and going on as it comes back.
    pub fn while_refused<R>(file: &Path, look: impl FnOnce() -> R) -> R {
        let going = Going::mark(file);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                drop(going);
            });
            look()
        })
    }
}

#[cfg(windows)]
#[test]
fn a_file_refused_for_a_moment_is_read_once_it_is_back() {
    use going::while_refused;
    use overseer::writelock;
    let root = folder("refused_for_a_moment");
    let file = root.join("ap31/b.os");
    assert_eq!(while_refused(&file, || writelock::read_to_string(&file)).expect("the text"), TEXT);
    assert_eq!(while_refused(&file, || writelock::read(&file)).expect("the bytes"), TEXT.as_bytes());
    assert_eq!(while_refused(&file, || writelock::metadata(&file)).expect("the stamp").len(), TEXT.len() as u64);
    while_refused(&file, || writelock::open(&file)).expect("opening it");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn a_document_mounting_a_file_refused_for_a_moment_finds_it() {
    let _shared = shared();
    let root = folder("mount_refused");
    std::fs::write(root.join("ap31/a.os"), "mount held (source=\"b.os\", lazy=false) { }\n").expect("write");
    let service = DocumentRoot::new(&root).expect("a root");
    let nodes = going::while_refused(&root.join("ap31/b.os"), || service.open_for("", "ap31/a.os")).expect("open");
    assert!(nodes[0].children.iter().any(|child| child.name == "hits"), "{:?}", nodes[0]);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn what_is_shared_and_who_is_listed_are_read_from_a_file_refused_for_a_moment() {
    use going::while_refused;
    use overseer::{access, people};
    let _shared = shared();
    let root = folder("directories");
    let sharing = root.join("ap31").join(access::SHARING);
    std::fs::write(
        &sharing,
        "div (hidden=true) {\n    div Share {\n        string document = \"\"\n        string with = \"\"\n    }\n}\n\
         list Shares (entry=<Share>) {\n    - {\n        - document = \"b.os\"\n        - with = \"bob\"\n    }\n}\n",
    )
    .expect("write");
    let shares = while_refused(&sharing, || access::shared_by(&root.join("ap31")));
    assert_eq!(shares.len(), 1, "what ap31 shares");

    let bob = people::Person { tag: "bob".into(), name: "Bob".into(), colour: None, icon: None, shape: None, bot: false };
    people::write(&root, &[bob]).expect("write the directory");
    let listed = while_refused(&root.join(people::FILE), || people::read(&root));
    assert_eq!(listed, [("bob".to_string(), "Bob".to_string())]);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn a_change_the_watcher_could_not_read_is_told_once_it_can() {
    let _shared = shared();
    let root = folder("watched");
    let file = root.join("ap31/b.os");
    let (before, mut heard) = overseer::watch::listen(&file);
    std::fs::write(&file, "int hits (mutable=true) = 20\n").expect("write");
    let going = going::Going::mark(&file);
    overseer::watch::wrote(&file);
    assert!(heard.try_recv().is_err(), "it could not be read yet");
    drop(going);
    overseer::watch::wrote(&file);
    let after = heard.try_recv().expect("the change is told");
    assert_ne!(after.version, before.version);
    let _ = std::fs::remove_dir_all(&root);
}
