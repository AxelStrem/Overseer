//! Writes to one document, one after another.
//!
//! An addressed write reads the file, works the change out and writes the whole text back. Two
//! of those at once on one document both started from the same text, and the second to finish
//! wrote over the first: it answered success and the first write was gone. A page's save has the
//! same gap between asking whether the file moved on and writing. `lock` is held from the read
//! to the end of the write, by everything that writes a document, so each write starts from the
//! text the one before it left.
//!
//! A change can write other files along with its document - what it mounts, the parts of its lists -
//! and two documents can mount each other. So nobody waits for a file while holding another: the
//! others are asked for with `try_lock`, and when one is busy everything is let go of and the
//! change is made again from `lock_all`, which takes them in one order whoever asks - see
//! `app_api::until_nothing_moved`.
//!
//! The lock is the process's, not a `DocumentRoot`'s: two roots over one folder still write one
//! file.

use parking_lot::{Condvar, Mutex, RwLock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// One document's: whether someone is writing it, and where the next writer waits.
#[derive(Default)]
struct Slot {
    busy: Mutex<bool>,
    free: Condvar,
}

type Slots = Mutex<HashMap<PathBuf, Arc<Slot>>>;

fn slots() -> &'static Slots {
    static SLOTS: OnceLock<Slots> = OnceLock::new();
    SLOTS.get_or_init(Default::default)
}

/// Held while a document is read, changed and written; dropping it lets the next writer in.
pub struct Held(Arc<Slot>);

impl Drop for Held {
    fn drop(&mut self) {
        *self.0.busy.lock() = false;
        self.0.free.notify_one();
    }
}

/// What a file is locked under. Two names for one file share a lock; a file not yet there is known
/// by its name in the folder it is to be made in, which is what it is called once it is there.
pub fn known_by(path: &Path) -> PathBuf {
    real_path(path).unwrap_or_else(|_| match (path.parent().and_then(|dir| dir.canonicalize().ok()), path.file_name()) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => path.to_path_buf(),
    })
}

fn slot(key: PathBuf) -> Arc<Slot> {
    let mut all = slots().lock();
    // A document nobody is writing or waiting on has nothing to keep, so the map stays the
    // size of what is being written rather than of everything ever written.
    all.retain(|_, slot| Arc::strong_count(slot) > 1);
    all.entry(key).or_default().clone()
}

/// Wait until nothing else is writing the document at `path`, and hold it.
///
/// Not reentrant, and only for whoever holds no other: see `lock_all` for several.
pub fn lock(path: &Path) -> Held {
    wait_for(slot(known_by(path)))
}

/// Hold the document at `path` if nobody else does, waiting for nothing.
pub fn try_lock(path: &Path) -> Option<Held> {
    let slot = slot(known_by(path));
    let mut busy = slot.busy.lock();
    if *busy {
        return None;
    }
    *busy = true;
    drop(busy);
    Some(Held(slot))
}

/// Wait for each of these files, and hold them all. Taken in the order of their names, each once,
/// so two who want some of the same files never each hold what the other waits for.
pub fn lock_all<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Held> {
    let files: std::collections::BTreeSet<PathBuf> = paths.into_iter().map(known_by).collect();
    files.into_iter().map(|file| wait_for(slot(file))).collect()
}

fn wait_for(slot: Arc<Slot>) -> Held {
    let mut busy = slot.busy.lock();
    while *busy {
        slot.free.wait(&mut busy);
    }
    *busy = true;
    drop(busy);
    Held(slot)
}

/// Held alone while a file is put in another's place, on Windows only - see `settled`.
static REPLACING: RwLock<()> = RwLock::new(());

/// What `look` finds out about a file that may be replaced at any moment - see `replace`.
///
/// Windows does not replace a file in one step: someone asking for it at that moment can be told
/// "not found" or "access denied", though a file is there before and after. So either answer is
/// asked for again with no replacement of this process's under way, which settles it. Something
/// outside the process may be replacing the file too, so while it is there to be seen there are
/// some more tries. A file that is not there is said to be missing at once.
///
/// Nothing when the file is there and `look` was still refused. Elsewhere a file is replaced in
/// one step, and there is nothing to ask twice. `look` must replace no file itself: it is called
/// with `REPLACING` held.
fn settled<T>(path: &Path, look: impl Fn() -> std::io::Result<T>) -> std::io::Result<Option<T>> {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    const TRIES: u32 = 100;
    let first = look();
    if !cfg!(windows) || first.is_ok() {
        return first.map(Some);
    }
    for n in 0..TRIES {
        let settled = REPLACING.read();
        match look() {
            Err(e) if matches!(e.kind(), NotFound | PermissionDenied) => {
                if std::fs::metadata(path).is_err_and(|e| e.kind() != PermissionDenied) {
                    return Err(e);
                }
            }
            answer => return answer.map(Some),
        }
        drop(settled);
        if n < 10 {
            std::thread::yield_now();
        } else {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    Ok(None)
}

/// `Path::canonicalize`, for a file that may be replaced at any moment - see `settled`.
///
/// Windows works the real path out in two steps, opening the file and then asking what the open
/// file is called, so one replaced in between can also be named where the volume keeps what is
/// deleted but still open. That is no answer either.
///
/// `WouldBlock` when the file is there and its path could still not be told.
pub fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    use std::io::ErrorKind::{NotFound, WouldBlock};
    settled(path, || {
        let real = path.canonicalize()?;
        if is_deleted(&real) { Err(NotFound.into()) } else { Ok(real) }
    })?
    .ok_or_else(|| WouldBlock.into())
}

/// `look` at a file, asked again where the file was only being replaced - see `settled`.
fn looked_at<T>(path: &Path, look: impl Fn(&Path) -> std::io::Result<T>) -> std::io::Result<T> {
    match look(path) {
        // A folder is refused as a file on its way out is, and will be however often it is asked.
        Err(e) if path.is_dir() => Err(e),
        Err(_) => settled(path, || look(path))?.map_or_else(|| look(path), Ok),
        found => found,
    }
}

/// `std::fs::read_to_string`, for a file read without its lock: one being replaced at that moment
/// is read all the same. So are the three below.
pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    looked_at(path.as_ref(), |path| std::fs::read_to_string(path))
}

/// `std::fs::read` - see `read_to_string`.
pub fn read(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    looked_at(path.as_ref(), |path| std::fs::read(path))
}

/// `std::fs::metadata` - see `read_to_string`.
pub fn metadata(path: impl AsRef<Path>) -> std::io::Result<std::fs::Metadata> {
    looked_at(path.as_ref(), |path| std::fs::metadata(path))
}

/// `std::fs::File::open` - see `read_to_string`.
pub fn open(path: impl AsRef<Path>) -> std::io::Result<std::fs::File> {
    looked_at(path.as_ref(), |path| std::fs::File::open(path))
}

/// Whether a real path is the one NTFS gives a file deleted while something still has it open:
/// `\$Extend\$Deleted\<number>` on its volume. No other file can be there.
fn is_deleted(real: &Path) -> bool {
    use std::path::Component::Normal;
    let mut names = real.components().filter(|c| matches!(c, Normal(_)));
    cfg!(windows)
        && names.next() == Some(Normal("$Extend".as_ref()))
        && names.next() == Some(Normal("$Deleted".as_ref()))
}

/// Give a file about to replace another a later time than it.
///
/// What was read from a file is known to be current by its time and length, see
/// `actions::mount_stamp`, and two writes can fall within one tick of the clock, or the clock be
/// set back between them. A length the same as well, the second write was taken for the first.
/// The steps are for file systems that keep time less finely. Nothing here is worth failing a
/// write for.
fn date_after(new: &Path, old: &Path) {
    let when = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified());
    let Ok(was) = when(old) else { return };
    for step in [1, 10_000, 2_000_000].map(std::time::Duration::from_micros) {
        if when(new).is_ok_and(|now| now > was) {
            return;
        }
        let _ = std::fs::File::options().write(true).open(new).and_then(|file| file.set_modified(was + step));
    }
}

/// Replace a file with `bytes`, so a reader never sees half of it.
///
/// Written beside it and renamed over it. The name written to is this write's alone: two writers
/// sharing one renamed it out from under each other, and the second rename found nothing there.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // The file may be a base read again later in the same piece of work.
    crate::bases::forget_disk();
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(
        "{}.{}-{}.writing",
        file,
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&temporary, bytes)?;
    date_after(&temporary, path);
    let _alone = cfg!(windows).then(|| REPLACING.write());
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}
