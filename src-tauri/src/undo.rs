//! What each document said before the last few writes.
//!
//! Undo here is not reversing operations. A document is text, so taking a write back is putting
//! the previous text where it was - which costs the same whether the write set one field, added
//! an entry, moved one between lists or changed the shape entirely. Nothing has to understand
//! what happened, which is the whole reason this is small.
//!
//! Kept on disk rather than in memory, because the process restarts on every deployment and a
//! history that does not survive that is a history nobody can rely on. Kept beside the documents
//! but not among them: the snapshots end in `.undo`, so `Service::list` does not mistake them for
//! documents and the backup - which stages `*.os`, `*.md` and the journal - never commits them.
//!
//! Bounded, because otherwise a document written to every five minutes fills a volume. What sits
//! behind the bound is git: `backup.py` commits every fifteen minutes, so this is for the last
//! few minutes and the repository is for the last few months.

use std::path::{Path, PathBuf};

/// How many steps back one document keeps.
///
/// Enough to undo a run of presses, few enough that a large document's history stays a few
/// megabytes. A deeper history is what the git backup is.
const KEPT: usize = 20;

/// The directory a document's snapshots live in.
///
/// Named after the document so it can be read by a person, and salted with a hash of the full
/// name so two documents cannot share one - `a/b.os` and `a__b.os` would otherwise collide.
fn store(root: &Path, document: &str) -> PathBuf {
    let readable: String = document
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in document.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    root.join(".undo").join(format!("{}.{:08x}", readable, hash as u32))
}

/// Where the history of the document at `path` is kept: beside the file, under the file's own
/// name - the `root` and `document` every function here takes.
///
/// One rule for every writer. The server named a document by its path under the root and kept
/// its history at the root; a page's press, written through `app_api`, knows only the file and
/// kept it beside the file. For a document at the root those are one place. For one in a folder -
/// every project - they were two: a press recorded its step where Undo never looked, and Undo on a
/// project said there was nothing to take back.
pub fn beside(path: &Path) -> Option<(PathBuf, String)> {
    Some((path.parent()?.to_path_buf(), path.file_name()?.to_string_lossy().into_owned()))
}

/// The snapshots for one document, oldest first.
fn snapshots(root: &Path, document: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(store(root, document)) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("undo"))
        .collect();
    // Named by the moment they were taken, so sorting by name sorts by age.
    found.sort();
    found
}

/// What is known of a step beside the text it puts back, kept in a `.left` file next to it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Left {
    /// The version of the text the write left in the file - see `app_api::version_of`.
    version: String,
    /// The write made the file, so taking it back takes the file away.
    made: bool,
}

/// Keep what the document says now, before something writes `leaves` over it. `text` is nothing
/// when there is no file yet, and the write makes it.
///
/// Answers with the step's name, which `Along` holds it by. Failures are silent on purpose: not
/// being able to save an undo point is a reason to lose the ability to undo, not a reason to
/// refuse the write the person asked for.
pub fn remember(root: &Path, document: &str, text: Option<&str>, leaves: &str) -> Option<String> {
    let directory = store(root, document);
    std::fs::create_dir_all(&directory).ok()?;
    hide_from_git(root);
    // Nanoseconds, because two writes in one millisecond are ordinary - a button that appends
    // and then sets is two writes, and they must not land on one name. And never before the step
    // already newest, which a clock set back would make this one: the newest is what undo takes.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let last = snapshots(root, document)
        .pop()
        .and_then(|newest| newest.file_stem()?.to_str()?.parse::<u128>().ok());
    let at = last.map_or(now, |last| now.max(last + 1));
    let step = directory.join(format!("{:039}.undo", at));
    std::fs::write(&step, text.unwrap_or_default()).ok()?;
    let left = Left { version: crate::app_api::version_of(leaves), made: text.is_none() };
    if let Ok(said) = serde_json::to_string(&left) {
        let _ = std::fs::write(step.with_extension("left"), said);
    }
    let held = snapshots(root, document);
    for stale in held.iter().take(held.len().saturating_sub(KEPT)) {
        forget_file(stale);
    }
    Some(name_of(&step))
}

fn name_of(step: &Path) -> String {
    step.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
}

fn forget_file(step: &Path) {
    for kept in [step.to_path_buf(), step.with_extension("along"), step.with_extension("left")] {
        let _ = std::fs::remove_file(kept);
    }
}

/// Another file a write changed along with the document - one it mounts, written through the
/// mount - and the text it left there.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Along {
    pub file: String,
    pub wrote: String,
    /// The step the write left with that file, by name: that one is taken back, and no other.
    /// Empty when it could not be kept, and nothing in a step written before steps were named.
    #[serde(default)]
    pub step: Option<String>,
}

/// Say that the document's newest step changed these files too, so taking it back takes them back.
///
/// A press in one document that adds to a list another file holds writes that file, and its
/// step is kept with that file. Undo in the document the person pressed in has to find it, or it
/// takes back whatever that document did before - see `app_api::take_back_along`.
pub fn along_with_newest(root: &Path, document: &str, along: &[Along]) {
    if along.is_empty() {
        return;
    }
    let Some(newest) = snapshots(root, document).pop() else { return };
    if let Ok(said) = serde_json::to_string(along) {
        let _ = std::fs::write(newest.with_extension("along"), said);
    }
}

/// One write that can be taken back: what the document said before it.
///
/// Only read from the history. Whoever puts `text` back calls `forget` once it is there: taken
/// off first, a step whose text could not be written - a full disk - was gone for good.
pub struct Step {
    file: PathBuf,
    pub text: String,
    /// The files that write changed along with the document.
    pub along: Vec<Along>,
    left: Option<Left>,
}

impl Step {
    pub fn name(&self) -> String {
        name_of(&self.file)
    }

    /// Whether the write made the file. A step kept before this was noted says so by being empty.
    pub fn made_the_file(&self) -> bool {
        self.left.as_ref().map_or(self.text.is_empty(), |left| left.made)
    }

    /// Whether the file, saying `now`, stands as this write left it, so that putting back what it
    /// said before loses nothing else. A file saying what the step puts back is one the write
    /// never reached, and loses nothing either; a step kept before this was noted is trusted.
    pub fn stands(&self, now: &str) -> bool {
        self.text == now
            || self.left.as_ref().is_none_or(|left| left.version == crate::app_api::version_of(now))
    }

    /// Take this step off the history, now that it is taken back.
    ///
    /// Taken off rather than kept: undoing twice should walk back two writes, not swap between
    /// the same two states forever.
    pub fn forget(self) {
        forget_file(&self.file);
    }
}

/// The step the most recent write left.
pub fn newest(root: &Path, document: &str) -> Option<Step> {
    let file = snapshots(root, document).pop()?;
    let text = std::fs::read_to_string(&file).ok()?;
    let beside = |extension: &str| std::fs::read_to_string(file.with_extension(extension)).ok();
    let along = beside("along").and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default();
    let left = beside("left").and_then(|said| serde_json::from_str(&said).ok());
    Some(Step { file, text, along, left })
}

/// Take a step off the history without anything having been put back: the write it was kept for
/// did not happen.
pub fn forget_named(root: &Path, document: &str, step: &str) {
    forget_file(&store(root, document).join(format!("{}.undo", step)));
}

/// The text before the most recent write, taken off the history. The caller writes it, and does
/// not record an undo point for that write - otherwise the step it just took back would
/// immediately be the newest one.
pub fn take(root: &Path, document: &str) -> Option<String> {
    let step = newest(root, document)?;
    let text = step.text.clone();
    step.forget();
    Some(text)
}

/// How many writes can still be taken back.
pub fn depth(root: &Path, document: &str) -> usize {
    snapshots(root, document).len()
}

/// Keep the store out of the backup's way.
///
/// The backup stages `*.os`, `*.md` and the journal, so nothing here is ever committed - but it
/// would still be reported as untracked on every cycle, which is noise in a repository whose
/// whole job is to be a clean record of the documents. A `.gitignore` holding `*` covers the
/// snapshots and itself, so git sees a directory with nothing in it to report.
///
/// Written rather than required of anyone: the store is the server's, and a document set cloned
/// onto a fresh volume should not need someone to remember this.
fn hide_from_git(root: &Path) {
    let marker = root.join(".undo").join(".gitignore");
    if marker.exists() {
        return;
    }
    let _ = std::fs::write(marker, "*
");
}
