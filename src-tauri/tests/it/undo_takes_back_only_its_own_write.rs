//! Undo puts back what a document said before its last write, and nothing else is lost by it.
//!
//! It wrote the older text over whatever the file said by then. A change made outside - an
//! editor, a sync from another machine - left no step, so the next undo threw it away with the
//! write it took back, and answered that it had undone one change.

use crate::common::serialised;
use overseer::actions::MountWrite;
use overseer::app_api;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::OverseerValue;
use std::path::{Path, PathBuf};

const SIDE: &str = r#"tab s (label="S", mutable=true) {
    int worth = 1
}
"#;

const HOST: &str = r#"tab t (label="T", mutable=true) {
    int n = 0
    mount SIDE (lazy=false, mutable=true, source="side.os/s") { }

    button two {
        on click {
            set (path="../SIDE/s/worth") = 2
        }
    }
}
"#;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_undoown_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/host.os"), HOST).unwrap();
    std::fs::write(root.join("docs/side.os"), SIDE).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn on_disk(root: &Path, name: &str) -> String {
    std::fs::read_to_string(root.join("docs").join(name)).unwrap()
}

fn steps(root: &Path, name: &str) -> usize {
    overseer::undo::depth(&root.join("docs"), name)
}

fn set(documents: &DocumentRoot, name: &str, address: &str, value: i64) {
    documents.set_at(name, address, OverseerValue::Integer(value)).expect("the write");
}

#[test]
fn a_change_made_outside_is_not_undone_with_the_write_before_it() {
    serialised(|| {
        let (sandbox, documents) = sandbox("outside");
        set(&documents, "docs/host.os", "t/n", 5);
        let ours = on_disk(&sandbox.0, "host.os");
        let theirs = ours.replace("int n = 5", "int n = 5\n    string pulled = \"from elsewhere\"");
        std::fs::write(sandbox.0.join("docs/host.os"), &theirs).unwrap();

        let refused = documents.undo("docs/host.os").expect_err("undone over somebody's change");
        assert!(
            matches!(&refused, RequestError::Rejected(why) if why.contains("changed outside Overseer") && why.contains("docs/host.os")),
            "{:?}",
            refused
        );
        assert_eq!(on_disk(&sandbox.0, "host.os"), theirs);

        // Written here since, that write can be taken back, down to what came from outside.
        set(&documents, "docs/host.os", "t/n", 6);
        documents.undo("docs/host.os").expect("the write since");
        assert_eq!(on_disk(&sandbox.0, "host.os"), theirs);
        assert!(documents.undo("docs/host.os").is_err());

        // And the step kept is good again once the file says what it did.
        std::fs::write(sandbox.0.join("docs/host.os"), &ours).unwrap();
        documents.undo("docs/host.os").expect("nothing else is in the way");
        assert_eq!(on_disk(&sandbox.0, "host.os"), HOST);
    });
}

#[test]
fn a_run_of_writes_is_walked_back_to_the_start() {
    serialised(|| {
        let (sandbox, documents) = sandbox("run");
        for n in 1..=4 {
            set(&documents, "docs/host.os", "t/n", n);
        }
        for _ in 0..4 {
            documents.undo("docs/host.os").expect("undo");
        }
        assert_eq!(on_disk(&sandbox.0, "host.os"), HOST);
        assert_eq!(steps(&sandbox.0, "host.os"), 0);
    });
}

#[test]
fn a_step_kept_before_steps_said_what_they_left_can_still_be_taken_back() {
    serialised(|| {
        let (sandbox, documents) = sandbox("older");
        set(&documents, "docs/host.os", "t/n", 5);
        let history = std::fs::read_dir(sandbox.0.join("docs/.undo")).unwrap().flatten().map(|e| e.path());
        for file in history.filter(|p| p.is_dir()).flat_map(|p| std::fs::read_dir(p).unwrap().flatten()) {
            if file.path().extension().is_some_and(|e| e == "left") {
                std::fs::remove_file(file.path()).unwrap();
            }
        }
        documents.undo("docs/host.os").expect("undo");
        assert_eq!(on_disk(&sandbox.0, "host.os"), HOST);
    });
}

/// The mounted file says what the press wrote, but only because it was changed and changed back:
/// its newest step holds what it said in between.
#[test]
fn undo_through_a_mount_takes_the_presss_own_step_or_none() {
    serialised(|| {
        let (sandbox, documents) = sandbox("own");
        documents.run_event("docs/host.os", "t/two", "click").expect("the press");
        set(&documents, "docs/side.os", "s/worth", 9);
        set(&documents, "docs/side.os", "s/worth", 2);

        let undone = documents.undo("docs/host.os").expect("undo in the host");
        assert_eq!(undone["left_alone"], serde_json::json!(["side.os"]));
        assert!(on_disk(&sandbox.0, "side.os").contains("int worth = 2"), "{}", on_disk(&sandbox.0, "side.os"));
        assert_eq!(steps(&sandbox.0, "side.os"), 3, "a step of the mounted file's own was used up");
    });
}

#[test]
fn undo_through_a_mount_finds_the_presss_step_again_once_later_ones_are_taken_back() {
    serialised(|| {
        let (sandbox, documents) = sandbox("again");
        documents.run_event("docs/host.os", "t/two", "click").expect("the press");
        set(&documents, "docs/side.os", "s/worth", 9);
        documents.undo("docs/side.os").expect("their own undo");
        let undone = documents.undo("docs/host.os").expect("undo in the host");
        assert_eq!(undone["left_alone"], serde_json::json!([]));
        assert_eq!(on_disk(&sandbox.0, "side.os"), SIDE);
    });
}

/// An empty step used to be how a write said it had made the file, so a file that had been there,
/// holding nothing, was taken away.
#[test]
fn a_file_that_was_there_and_empty_is_emptied_again_and_one_made_is_taken_away() {
    serialised(|| {
        let (sandbox, _documents) = sandbox("empty");
        let docs = sandbox.0.join("docs");
        let (was, made, host) = (docs.join("was.os"), docs.join("made.os"), docs.join("host.os"));
        std::fs::write(&was, "").unwrap();
        let writes = [&was, &made]
            .map(|file| MountWrite {
                mount: "SIDE".into(),
                file: file.to_string_lossy().into_owned(),
                text: SIDE.into(),
                writable: true,
                read_at: Vec::new(),
                cannot: None,
            })
            .to_vec();
        let along = app_api::write_through_mounts(&host, writes).expect("the writes");
        app_api::one_step_with(&host, false, HOST, &along.files);
        assert_eq!(on_disk(&sandbox.0, "made.os"), SIDE);

        let (_, left_alone) = app_api::undo_document(&host.to_string_lossy()).expect("undo");
        assert_eq!(left_alone, Vec::<String>::new());
        assert!(was.exists(), "a file that was there was taken away");
        assert_eq!(on_disk(&sandbox.0, "was.os"), "");
        assert!(!made.exists(), "the file the write made was left");
    });
}

/// A folder that cannot be written to for a while, as a full disk would be.
#[cfg(unix)]
#[test]
fn a_step_is_kept_when_it_could_not_be_put_back_and_let_go_when_its_write_failed() {
    use std::os::unix::fs::PermissionsExt;
    serialised(|| {
        let (sandbox, documents) = sandbox("fails");
        let docs = sandbox.0.join("docs");
        set(&documents, "docs/host.os", "t/n", 5);
        let written = on_disk(&sandbox.0, "host.os");

        let writable = |yes: bool| {
            let mode = if yes { 0o755 } else { 0o555 };
            std::fs::set_permissions(&docs, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        writable(false);
        if std::fs::write(docs.join("probe"), "").is_ok() {
            // Root writes wherever it likes, so there is no failure to be had this way.
            writable(true);
            return;
        }
        let undone = documents.undo("docs/host.os");
        let after_undo = steps(&sandbox.0, "host.os");
        let set_again = documents.set_at("docs/host.os", "t/n", OverseerValue::Integer(7));
        let after_set = steps(&sandbox.0, "host.os");
        writable(true);

        assert!(undone.is_err() && set_again.is_err(), "the folder took a write");
        assert_eq!(after_undo, 1, "an undo that failed used its step up");
        assert_eq!(after_set, 1, "a write that failed left a step that takes nothing back");
        assert_eq!(on_disk(&sandbox.0, "host.os"), written);
        documents.undo("docs/host.os").expect("undo, once it can be written");
        assert_eq!(on_disk(&sandbox.0, "host.os"), HOST);
    });
}
