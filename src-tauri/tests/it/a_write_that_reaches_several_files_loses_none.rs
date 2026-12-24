//! A change that writes other files along with its document - ones it mounts, the parts of a list -
//! loses nothing written to them at the same moment, and writes all of them or none.
//!
//! Such a file was written whole, from what the document had read of it earlier, holding only the
//! document's own lock and without asking whether the file had moved on: a press in one document
//! and a write to the file it mounts both answered success, and one of them was gone. Two mounts
//! of one file changed by one press lost the first of the two with nobody else about.

use crate::common::{serialised, shared};
use overseer::app_api;
use overseer::server::DocumentRoot;
use overseer::types::OverseerValue;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

const ROUNDS: usize = 25;

const SIDE: &str = r#"tab s (mutable=true) {
    div (hidden=true) {
        div Item {
            string name = ""
            string stage = "ready"
        }
    }
    list One (entry=<Item>, key="name") {
        - {
            - name = "a"
        }
    }
    list Two (entry=<Item>, key="name") {
        - {
            - name = "b"
        }
    }
}
"#;

/// Mounts both lists of a file, with a button that adds to one and one that adds to both.
fn host(side: &str) -> String {
    r#"tab t (mutable=true) {
    mount m1 (lazy=false, mutable=true, source="SIDE/s/One") { }
    mount m2 (lazy=false, mutable=true, source="SIDE/s/Two") { }

    button add {
        on click {
            append (list="../m1/One") {
                - name = "new1"
            }
        }
    }

    button both {
        on click {
            append (list="../m1/One") {
                - name = "new1"
            }
            append (list="../m2/Two") {
                - name = "new2"
            }
        }
    }
}
"#
    .replace("SIDE", side)
}

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Sandbox {
    fn new(tag: &str, files: &[(&str, String)]) -> (Sandbox, DocumentRoot) {
        let root = std::env::temp_dir().join(format!("overseer_several_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let sandbox = Sandbox(root.clone());
        for (name, text) in files {
            sandbox.write(name, text);
        }
        (sandbox, DocumentRoot::new(&root).unwrap())
    }

    fn write(&self, name: &str, text: &str) {
        let file = self.0.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn says(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap()
    }
}

fn text(s: &str) -> OverseerValue {
    OverseerValue::String(s.into())
}

/// Two pieces of work let go at the same moment, both of which must succeed.
fn together(a: impl FnOnce() -> Result<(), String> + Send, b: impl FnOnce() -> Result<(), String> + Send) {
    let start = Barrier::new(2);
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            start.wait();
            a()
        });
        let b = scope.spawn(|| {
            start.wait();
            b()
        });
        (a.join().expect("the first panicked"), b.join().expect("the second panicked"))
    });
    assert_eq!((a, b), (Ok(()), Ok(())), "both are answered");
}

fn press(documents: &DocumentRoot, name: &str, address: &str) -> Result<(), String> {
    documents.run_event(name, address, "click").map(|_| ()).map_err(|e| format!("{:?}", e))
}

fn set(documents: &DocumentRoot, name: &str, address: &str, value: &str) -> Result<(), String> {
    documents.set_at(name, address, text(value)).map(|_| ()).map_err(|e| format!("{:?}", e))
}

#[test]
fn a_press_through_a_mount_and_a_write_to_the_mounted_file_both_land() {
    let _shared = shared();
    let (sandbox, documents) = Sandbox::new("direct", &[("host.os", host("side.os"))]);
    for round in 0..ROUNDS {
        sandbox.write("side.os", SIDE);
        together(
            || press(&documents, "host.os", "t/add"),
            || set(&documents, "side.os", "s/One/[a]/stage", "done"),
        );
        let says = sandbox.says("side.os");
        assert!(says.contains("new1") && says.contains("done"), "round {}:\n{}", round, says);
    }
}

#[test]
fn two_documents_writing_through_mounts_of_one_file_both_land() {
    let _shared = shared();
    let (sandbox, documents) =
        Sandbox::new("hosts", &[("one.os", host("side.os")), ("two.os", host("side.os"))]);
    for round in 0..ROUNDS {
        sandbox.write("side.os", SIDE);
        together(
            || press(&documents, "one.os", "t/add"),
            || set(&documents, "two.os", "t/m2/Two/[b]/stage", "done"),
        );
        let says = sandbox.says("side.os");
        assert!(says.contains("new1") && says.contains("done"), "round {}:\n{}", round, says);
    }
}

#[test]
fn the_pages_writes_through_a_mount_land_beside_the_others() {
    let _shared = shared();
    let (sandbox, documents) = Sandbox::new("page", &[("host.os", host("side.os"))]);
    let host = sandbox.0.join("host.os").to_string_lossy().into_owned();
    for round in 0..ROUNDS {
        sandbox.write("side.os", SIDE);
        together(
            || {
                overseer::docmgr::manager::DocumentManager::with_document(Some(sandbox.0.clone()), || {
                    app_api::run_event_at(&host, "host.os", vec!["t".into(), "add".into()], "click".into(), "", vec![], vec![])
                })
                .map(|_| ())
                .map_err(|e| e.to_string())
            },
            || set(&documents, "side.os", "s/Two/[b]/stage", "done"),
        );
        let says = sandbox.says("side.os");
        assert!(says.contains("new1") && says.contains("done"), "round {}:\n{}", round, says);
    }
}

#[test]
fn one_press_through_two_mounts_of_one_file_writes_both_and_is_one_step() {
    let _shared = shared();
    let (sandbox, documents) = Sandbox::new("both", &[("host.os", host("side.os")), ("side.os", SIDE.into())]);
    press(&documents, "host.os", "t/both").expect("the press");
    let says = sandbox.says("side.os");
    assert!(says.contains("new1") && says.contains("new2"), "{}", says);
    documents.undo("host.os").expect("the undo");
    assert_eq!(sandbox.says("side.os"), SIDE, "one undo takes both back");
}

#[test]
fn documents_that_mount_each_other_are_pressed_at_once_and_neither_waits_forever() {
    let (sandbox, documents) = Sandbox::new("each_other", &[]);
    let each = |other: &str| {
        format!(
            r#"tab s (mutable=true) {{
    div (hidden=true) {{
        div Item {{
            string name = ""
        }}
    }}
    list One (entry=<Item>, key="name") {{
    }}
    mount m (lazy=false, mutable=true, source="{}/s/One") {{ }}

    button add {{
        on click {{
            append (list="../m/One") {{
                - name = "from the other"
            }}
            append (list="../One") {{
                - name = "from itself"
            }}
        }}
    }}
}}
"#,
            other
        )
    };
    let (done, finished) = std::sync::mpsc::channel();
    // On a thread of its own, so that a deadlock fails the test rather than hanging it.
    let work = std::thread::spawn(move || {
        let _shared = shared();
        for round in 0..ROUNDS {
            sandbox.write("a.os", &each("b.os"));
            sandbox.write("b.os", &each("a.os"));
            together(|| press(&documents, "a.os", "s/add"), || press(&documents, "b.os", "s/add"));
            for name in ["a.os", "b.os"] {
                let says = sandbox.says(name);
                // The entries, past which the button writes the same words.
                let entries = says.split("mount m").next().unwrap();
                let landed = entries.matches("- name = \"from").count();
                assert_eq!(landed, 2, "round {}, {}:\n{}", round, name, says);
            }
        }
        let _ = done.send(());
    });
    match finished.recv_timeout(std::time::Duration::from_secs(120)) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("the two are waiting for each other"),
        _ => work.join().expect("every press landed"),
    }
}

#[test]
fn an_undo_through_a_mount_leaves_a_write_made_meanwhile() {
    let _shared = shared();
    let (sandbox, documents) = Sandbox::new("undo", &[("host.os", host("side.os"))]);
    for round in 0..ROUNDS {
        sandbox.write("side.os", SIDE);
        press(&documents, "host.os", "t/add").expect("the press");
        together(
            || documents.undo("host.os").map(|_| ()).map_err(|e| format!("{:?}", e)),
            || set(&documents, "side.os", "s/Two/[b]/stage", "done"),
        );
        let says = sandbox.says("side.os");
        assert!(says.contains("done"), "round {}: the write is lost:\n{}", round, says);
    }
}

#[test]
fn a_part_written_by_its_own_name_keeps_what_its_document_writes_there() {
    let _shared = shared();
    let log = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Done {
            string handle = ""
            string week = ""
            string note = ""
        }
    }
    list History (entry=<Done>, key="handle", parts=$(|x| x/week)) { }
}
"#;
    let part = r#"list History {
    - {
        - handle = "a"
        - week = "w1"
        - note = "first"
    }
}
"#;
    let (sandbox, documents) = Sandbox::new("parts", &[("log.os", log.into())]);
    let name = "log.parts/History/w1.os";
    for round in 0..ROUNDS * 4 {
        sandbox.write(name, part);
        let fields = [("handle".to_string(), text("b")), ("week".to_string(), text("w1"))].into_iter().collect();
        together(
            || documents.append_at("log.os", "t/History", &fields).map(|_| ()).map_err(|e| format!("{:?}", e)),
            || {
                // A little later each round, to fall anywhere in the time the other takes.
                std::thread::sleep(std::time::Duration::from_micros(round as u64 * 100));
                // As a program edits a file: read, change, and write if it is still that version.
                loop {
                    let source = documents.source(name).map_err(|e| format!("{:?}", e))?;
                    let now = source.text.replace("first", "second");
                    let expect = overseer::server::Expect::Version(vec![source.version]);
                    match documents.put_source(name, &now, expect) {
                        Ok(_) => return Ok(()),
                        Err(overseer::server::RequestError::Stale(_)) => continue,
                        Err(e) => return Err(format!("{:?}", e)),
                    }
                }
            },
        );
        let says = sandbox.says(name);
        assert!(says.contains("\"b\"") && says.contains("second"), "round {}:\n{}", round, says);
    }
}

#[test]
fn a_file_that_cannot_be_written_leaves_the_ones_before_it_as_they_were() {
    let _shared = shared();
    // Long enough that the file written beside it, to be put in its place, has a name no file
    // system here takes, while the file itself can be read.
    let long = format!("{}.os", "x".repeat(247));
    let host = format!(
        r#"tab t (mutable=true) {{
    int n = 0
    mount m1 (lazy=false, mutable=true, source="side.os/s/One") {{ }}
    mount m2 (lazy=false, mutable=true, source="{}/s/Two") {{ }}

    button both {{
        on click {{
            set (path="../n") = 1
            append (list="../m1/One") {{
                - name = "new1"
            }}
            append (list="../m2/Two") {{
                - name = "new2"
            }}
        }}
    }}
}}
"#,
        long
    );
    let (sandbox, documents) =
        Sandbox::new("half", &[("host.os", host.clone()), ("side.os", SIDE.into()), (&long, SIDE.into())]);
    press(&documents, "host.os", "t/both").expect_err("the second file cannot be written");
    for (name, was) in [("side.os", SIDE), (long.as_str(), SIDE), ("host.os", host.as_str())] {
        assert_eq!(sandbox.says(name), was, "{}", name);
    }
    assert_eq!(overseer::undo::depth(&sandbox.0, "side.os"), 0, "nothing is left to take back");
}

#[test]
fn two_mounts_of_one_node_that_were_changed_apart_are_refused() {
    let _shared = shared();
    let host = host("side.os").replace("side.os/s/Two", "side.os/s/One").replace("../m2/Two", "../m2/One");
    let (sandbox, documents) = Sandbox::new("clash", &[("host.os", host), ("side.os", SIDE.into())]);
    let refused = press(&documents, "host.os", "t/both").expect_err("one of the two would be lost");
    assert!(refused.contains("in two places"), "{}", refused);
    assert_eq!(sandbox.says("side.os"), SIDE);
}

#[test]
fn a_file_replaced_never_carries_the_time_it_had_before() {
    serialised(|| {
        let (sandbox, _) = Sandbox::new("stamps", &[("a.os", "int a = 1\n".into())]);
        let file: &Path = &sandbox.0.join("a.os");
        let when = || std::fs::metadata(file).unwrap().modified().unwrap();
        // A clock set back, as well as two writes within one tick of it.
        let ahead = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(file).unwrap().set_modified(ahead).unwrap();
        for n in 0..200 {
            let before = when();
            overseer::writelock::replace(file, format!("int a = {}\n", n % 10).as_bytes()).unwrap();
            assert!(when() > before, "write {} is told from the one before it", n);
        }
    });
}
