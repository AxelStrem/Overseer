//! A document made from another one's node writes its entries into the base's list as `- History
//! { - { ... } }`. An entry out of the list's window is held as written, without the template, and
//! when something inside it was edited in the same save that took out an entry before it, the
//! entry came out as `- Day__2 { ... }`: its place in the list, written as a name, which reads back
//! as an override of an entry called `Day__2` rather than as the entry it was.
//!
//! Only a caller holding the whole tree reaches inside an entry out of view - a press's actions
//! see the entries in view, and each request to the server is saved and read back before the next
//! - so the edits are made here through the executor, at the places the entries hold.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::docmgr::manager::DocumentManager;
use std::path::{Path, PathBuf};

const BASE: &str = r##"tab days (label="Days", mutable=true) {
    div (hidden=true) {
        div Meal {
            string food = ""
            int portions = 1
        }
        div Day {
            date date = "2026-01-01"
            list intake (entry=<Meal>) { }
        }
    }

    list History (entry=<Day>, key="date", key-precision="day", window=2, sort-by=$(|x| 0 - millis_since_epoch(x/date))) { }
}
"##;

const DERIVED: &str = r##"<base.os/days> days {
    - History {
        - {
            - date = "2026-08-01"
            list intake {
                - {
                    - food = "bread"
                }
            }
        }
        - {
            - date = "2026-08-02"
            list intake {
                - {
                    - food = "milk"
                }
                - {
                    - food = "apple"
                    - portions = 2
                }
            }
        }
        - {
            - date = "2026-08-03"
            list intake {
                - {
                    - food = "pear"
                }
            }
        }
        - {
            - date = "2026-08-04"
            list intake {
                - {
                    - food = "plum"
                }
            }
        }
    }
}
"##;

/// What a save holding both edits should write: the first day gone, the second without its first
/// meal, and every day still an unnamed entry.
const EXPECTED: &str = r##"<base.os/days> days {
    - History {
        - {
            - date = "2026-08-02"
            list intake {
                - {
                    - food = "apple"
                    - portions = 2
                }
            }
        }
        - {
            - date = "2026-08-03"
            list intake {
                - {
                    - food = "pear"
                }
            }
        }
        - {
            - date = "2026-08-04"
            list intake {
                - {
                    - food = "plum"
                }
            }
        }
    }
}
"##;

fn folder(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_window_names_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("base.os"), BASE).unwrap();
    std::fs::write(root.join("d.os"), DERIVED).unwrap();
    root
}

/// The document as the resolver works it out from the text, written out again.
fn saved_again(root: &Path, content: &str) -> String {
    let nodes = DocumentManager::with_document(Some(root.to_path_buf()), || {
        let (_rest, mut nodes) = overseer::parser::parse_document(content).unwrap();
        overseer::resolver::resolve_document(&mut nodes);
        nodes
    });
    overseer::FileOperations::serialize_nodes(&nodes).unwrap()
}

#[test]
fn an_entry_out_of_view_edited_in_the_save_that_took_one_before_it_is_written_unnamed() {
    let _guard = serial();
    let root = folder("executor");
    let saved = DocumentManager::with_document(Some(root.clone()), || {
        let mut nodes = overseer::app_api::load_document(DERIVED.to_string()).unwrap();
        ActionExecutor::remove_entry(&mut nodes, "/days/History/Day__1").unwrap();
        ActionExecutor::remove_entry(&mut nodes, "/days/History/Day__2/intake/-").unwrap();
        overseer::FileOperations::serialize_nodes(&nodes).unwrap()
    });
    assert_eq!(saved, EXPECTED, "{}", saved);
    assert_eq!(saved_again(&root, &saved), saved);
}
