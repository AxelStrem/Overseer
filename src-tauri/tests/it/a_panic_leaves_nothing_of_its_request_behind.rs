//! A server catches a request that panics, answers an error, and uses the thread again. Nothing the
//! request said of itself - who asked, what their page showed, which document - may be there for
//! the next one, which may be another person's.

use crate::common::shared;
use overseer::access::{self, Asker};
use overseer::docmgr::manager::DocumentManager;
use overseer::environment::{self, Key, Open};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

/// Run `work` around a panic, as a request that fails on a thread the server goes on using.
fn failing(work: impl FnOnce(fn())) {
    let outcome = catch_unwind(AssertUnwindSafe(|| work(|| panic!("a request that fails, on purpose"))));
    assert!(outcome.is_err(), "the work was to panic");
}

fn person(name: &str) -> Asker {
    Asker::Person(name.into())
}

fn a_key(name: &str) -> Key {
    Key { name: name.into(), made: chrono::Utc::now(), used: None }
}

#[test]
fn the_next_person_is_not_an_admin_and_holds_none_of_the_last_ones_keys() {
    let _shared = shared();
    let root = std::env::temp_dir();
    failing(|fail| {
        access::within(person("alice"), &root, || {
            environment::as_admin(true, || environment::with_keys(vec![a_key("laptop")], fail))
        })
    });
    let seen = access::within(person("bob"), &root, environment::who);
    assert!(seen.starts_with("bob\n"), "{seen}");
    assert!(!seen.contains("true"), "bob is taken for an admin: {seen}");
    assert!(!seen.contains("laptop"), "bob is shown alice's keys: {seen}");
}

#[test]
fn nobody_is_asking_once_the_request_is_over() {
    let _shared = shared();
    failing(|fail| access::within(person("alice"), Path::new("somewhere"), fail));
    assert_eq!(access::asker(), Asker::Anyone);
    assert_eq!(access::root(), None);
}

#[test]
fn what_the_last_page_showed_is_not_what_the_next_one_does() {
    let _shared = shared();
    failing(|fail| {
        environment::seen_as(Some("dark"), || {
            environment::weeks_start_on(Some("sunday"), || {
                environment::beside(Some(Open { path: "alice/diary.os".into(), ..Open::default() }), fail)
            })
        })
    });
    // A caller with no page says none of these, and is not given the last page's.
    environment::seen_as(None, || {
        environment::weeks_start_on(None, || {
            environment::beside(None, || {
                assert_eq!(environment::scheme(), "light");
                assert_eq!(environment::first_weekday(), "monday");
                assert!(!environment::key().contains("diary"), "{}", environment::key());
            })
        })
    });
}

#[test]
fn the_settings_are_in_force_again_after_a_mounted_file_failed() {
    let _shared = shared();
    let file = PathBuf::from("settings-of-this-test.os");
    failing(|fail| environment::with_file(file.clone(), || environment::without(fail)));
    environment::with_file(file.clone(), || assert_eq!(environment::file(), Some(file.clone())));
}

#[test]
fn the_document_that_failed_is_not_the_one_worked_on() {
    let _shared = shared();
    failing(|fail| DocumentManager::with_document_file(Some("alice/private.os".into()), fail));
    assert_eq!(DocumentManager::scoped_base_dir(), None);
    assert_ne!(DocumentManager::document_file(), Some("alice/private.os".into()));
}

#[test]
fn a_change_that_failed_lends_its_graph_to_no_other() {
    let _shared = shared();
    failing(|fail| overseer::resolver::following_calendars_by(|_| None, fail));
    assert!(!overseer::resolver::follows_calendars(), "the graph lent is still there");
}

#[test]
fn a_recording_that_failed_is_over() {
    let _shared = shared();
    failing(|fail| {
        overseer::dependencies::recorded(fail);
    });
    assert!(!overseer::dependencies::is_recording());
}

#[test]
fn a_background_write_that_failed_is_not_waited_for() {
    let _shared = shared();
    overseer::document_disk::in_background(|| panic!("a write that fails, on purpose"));
    assert!(
        overseer::document_disk::settled_within(std::time::Duration::from_secs(20)),
        "a write that panicked is waited for without end"
    );
}

#[test]
fn a_version_names_a_text_of_the_document_it_was_handed_out_for_alone() {
    let _shared = shared();
    let dir = std::env::temp_dir().join(format!("overseer-version-of-another-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mine, theirs) = (dir.join("mine.os"), dir.join("theirs.os"));
    std::fs::write(&mine, "int a = 1\n").unwrap();
    std::fs::write(&theirs, "tab t (mutable=true) {\n    string secret = \"was\"\n}\n").unwrap();
    let (mine, theirs) = (mine.to_string_lossy().to_string(), theirs.to_string_lossy().to_string());
    overseer::app_api::load_document(std::fs::read_to_string(&theirs).unwrap()).expect("open");
    let write = overseer::app_api::ValueWrite {
        node_path: vec!["t".into(), "secret".into()],
        value: overseer::types::OverseerValue::String("now".into()),
    };
    let update = overseer::app_api::write_values_at(&theirs, "theirs.os", vec![write], "").expect("the write");
    let update = overseer::app_api::for_the_page(&theirs, update);
    assert!(update.changes.is_some(), "answered whole, so nothing was handed out");
    // The file says something else by now, so only what was handed out can answer.
    std::fs::write(&theirs, "int b = 2\n").unwrap();
    assert_eq!(overseer::app_api::text_of_version(&mine, &update.version), None);
    assert!(overseer::app_api::text_of_version(&theirs, &update.version).is_some_and(|text| text.contains("now")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two people's requests at once, taking turns on threads that are used again, some of them failing.
#[test]
fn two_people_asking_at_once_each_see_their_own() {
    let _shared = shared();
    let root = std::env::temp_dir().join(format!("overseer-two-at-once-{}", std::process::id()));
    for who in ["alice", "bob"] {
        std::fs::create_dir_all(root.join(who)).unwrap();
        std::fs::write(root.join(who).join("data.os"), format!("string whose = \"{who}\"\n")).unwrap();
        std::fs::write(
            root.join(who).join("doc.os"),
            "mount DATA (source=\"data.os\", lazy=false) { }\nstring me_is = $(me/handle)\nbool runs = $(me/admin)\nstring mode_is = $(mode)\nstring other = $(DATA/whose)\n",
        )
        .unwrap();
    }
    let documents = overseer::server::DocumentRoot::new(&root).unwrap().with_accounts(|name| name == "alice" || name == "bob");
    let ask = |who: &str| {
        let (admin, scheme) = if who == "alice" { (true, Some("dark")) } else { (false, None) };
        documents.as_asker(person(who), || {
            environment::seen_as(scheme, || {
                environment::as_admin(admin, || {
                    let nodes = documents.open("doc.os").expect("the document opens");
                    serde_json::to_string(&nodes).unwrap()
                })
            })
        })
    };
    let (alices, bobs) = (ask("alice"), ask("bob"));
    assert_ne!(alices, bobs);
    assert!(alices.contains("\"alice\"") && !alices.contains("\"bob\""), "{alices}");
    assert!(bobs.contains("\"bob\"") && !bobs.contains("\"alice\""), "{bobs}");
    for threads in [1, 4] {
        std::thread::scope(|scope| {
            for thread in 0..threads {
                let (ask, alices, bobs, root) = (&ask, &alices, &bobs, &root);
                scope.spawn(move || {
                    for turn in 0..12 {
                        failing(|fail| {
                            access::within(person("alice"), root, || {
                                environment::seen_as(Some("dark"), || environment::as_admin(true, fail))
                            })
                        });
                        let (who, wanted) = if (turn + thread) % 2 == 0 { ("bob", bobs) } else { ("alice", alices) };
                        assert_eq!(&ask(who), wanted, "{who} was shown another's document");
                    }
                });
            }
        });
    }
    let _ = std::fs::remove_dir_all(&root);
}
