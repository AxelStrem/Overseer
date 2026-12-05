//! The list of documents is found by walking the folder served. What sits beside the documents -
//! a Git history kept by a sync, the undo stores, a symbolic link back to a folder above - must
//! neither be listed nor keep the walk going: one link back to an ancestor once made it walk the
//! whole tree again at every level until the system refused, and two made it never end.

use crate::common::shared;
use overseer::server::DocumentRoot;
use std::path::{Path, PathBuf};

fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer-walk-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn hidden_folders_hold_no_documents() {
    let _shared = shared();
    let root = folder("hidden");
    write(&root, "notes.os", "int n = 1\n");
    write(&root, ".git/stray.os", "int n = 2\n");
    write(&root, ".undo/notes.os", "int n = 3\n");
    write(&root, "ap31/.cache/old.os", "int n = 4\n");
    let names = DocumentRoot::new(root.clone()).unwrap().list();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(names, vec!["notes.os".to_string()]);
}

#[cfg(unix)]
#[test]
fn a_link_back_to_a_folder_above_lists_each_document_once() {
    let _shared = shared();
    let root = folder("loop");
    write(&root, "ap31/weight.os", "int kg = 70\n");
    write(&root, "ap31/deep/plan.os", "int n = 1\n");
    std::os::unix::fs::symlink(&root, root.join("ap31/deep/top")).unwrap();
    let names = DocumentRoot::new(root.clone()).unwrap().list();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(names, vec!["ap31/deep/plan.os".to_string(), "ap31/weight.os".to_string()]);
}
