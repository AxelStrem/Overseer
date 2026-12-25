//! Every real document, read and written back, byte for byte.
//!
//! The strongest check available on a parser or serializer change, because these are the files
//! the change can actually damage: the ones holding two years of someone's records. A unit test
//! on a fixture proves the new construct works; this proves the old ones still do.
//!
//! The documents are not in the repository: the folders holding them are named in
//! `OVERSEER_REAL_DOCS`, separated as `PATH` is. Without it the test says so and checks nothing,
//! so the suite still runs for anyone who has only the repository; the examples and the library
//! are round-tripped by the test below either way.

use crate::common::{first_difference, shared, shipped_documents};
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::FileOperations;

/// Every `.os` file under a directory, if the directory is there at all.
fn documents(at: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(at) else {
        return Vec::new();
    };
    let mut found: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("os"))
        .collect();
    found.sort();
    found
}

/// The text a document is saved as, read and worked out in its own folder so that anything it
/// mounts resolves against that folder rather than the working directory of the test.
fn saved(text: &str, directory: Option<std::path::PathBuf>) -> Result<String, String> {
    let nodes = DocumentManager::with_document(directory, || app_api::load_document(text.to_string()))
        .map_err(|e| format!("could not load: {e:?}"))?;
    FileOperations::serialize_nodes(&nodes).map_err(|e| format!("could not serialize: {e}"))
}

/// Saved once, the document is what it was read from; saved again from that, still the same.
///
/// The second save is not the first one again: the first is read from the author's text, the
/// second from the writer's, and a writer that only gives back what it is handed by luck of the
/// first text shows up there. Where the first already differs, its first differing line is the
/// whole story - a diff of two 100 KB documents is unreadable.
fn round_trips(path: &std::path::Path) -> Result<(), String> {
    let original = std::fs::read_to_string(path).map_err(|e| format!("could not read: {e}"))?;
    let directory = path.parent().map(|d| d.to_path_buf());
    let once = saved(&original, directory.clone())?;
    if once != original {
        return Err(first_difference(&original, &once));
    }
    let twice = saved(&once, directory)?;
    if twice != once {
        return Err(format!("the second save differs from the first: {}", first_difference(&once, &twice)));
    }
    Ok(())
}

#[test]
fn the_documents_in_use_survive_a_round_trip() {
    let _shared = shared();
    let Some(named) = std::env::var_os("OVERSEER_REAL_DOCS") else {
        eprintln!("OVERSEER_REAL_DOCS names no folders of real documents; nothing to check");
        return;
    };
    let places: Vec<_> = std::env::split_paths(&named).collect();

    let mut checked = 0;
    let mut broken = Vec::new();
    for place in &places {
        for document in documents(place) {
            checked += 1;
            if let Err(why) = round_trips(&document) {
                broken.push(format!(
                    "  {}: {}",
                    document.file_name().unwrap_or_default().to_string_lossy(),
                    why
                ));
            }
        }
    }

    if checked == 0 {
        eprintln!("no documents in the folders OVERSEER_REAL_DOCS names; nothing to check");
        return;
    }
    assert!(
        broken.is_empty(),
        "{} of {} documents did not survive:\n{}",
        broken.len(),
        checked,
        broken.join("\n")
    );
    eprintln!("{checked} documents in use round-tripped unchanged");
}

/// Examples that did not round-trip before this test existed, and still do not. Listed rather
/// than quietly skipped, so the number can only go down - and so that a change which breaks one
/// has somewhere to show up.
const ALREADY_BROKEN: &[&str] = &[];

/// Every document that ships comes back as it was written.
///
/// A saved entry has its fields written in the order its template declares them, whatever order
/// they were authored in, so a document whose entries are in any other order reformats itself the
/// first time something saves it. The food catalogue was once given a tags field in the wrong
/// place in every one of its entries, and nothing showed it. The example project stands for the
/// real project trackers too, which this suite cannot reach.
#[test]
fn the_examples_survive_a_round_trip() {
    let _shared = shared();
    let mut checked = 0;
    let mut broken = Vec::new();
    let mut mended = Vec::new();
    // Found by walking the folders rather than listed, so that the next document added is checked
    // without anyone remembering to.
    for document in shipped_documents() {
        let name = document
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let known = ALREADY_BROKEN.contains(&name.as_str());
        checked += 1;
        match (round_trips(&document), known) {
            (Err(why), false) => broken.push(format!("  {name}: {why}")),
            (Ok(()), true) => mended.push(name),
            _ => {}
        }
    }

    assert!(checked > 0, "no examples found, so this checked nothing");
    assert!(
        broken.is_empty(),
        "{} of {} examples stopped surviving a round trip:\n{}",
        broken.len(),
        checked,
        broken.join("\n")
    );
    // Not a failure, but worth saying: something got fixed and the list should shrink.
    if !mended.is_empty() {
        eprintln!("these round-trip now and can leave ALREADY_BROKEN: {mended:?}");
    }
    eprintln!(
        "{} of {checked} examples round-tripped unchanged; {} known-broken",
        checked - ALREADY_BROKEN.len(),
        ALREADY_BROKEN.len()
    );
}
