//! A document stores a person by their username and shows them by their display name, read
//! from the server's `people.os`: `$(me/name)` is whoever is looking, and a vocabulary mounted
//! from the directory draws everyone else. A new name is seen everywhere, and no document is
//! written for it.

use crate::common::shared;
use overseer::access::Asker;
use overseer::accounts::Accounts;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::{OverseerNode, OverseerValue};
use std::path::{Path, PathBuf};

const CARD: &str = r#"mount people (source="../people.os/People", lazy=false, hidden=true, mutable=false) { }

tab card (mutable=true) {
    string viewer = $(me/name)
    string handle = $(me/handle)
    enum author (vocabulary="/people/People") = "ap31"
    string written_by = $(/people/People.find(author)/name)
    string author_icon = $(/people/People.find(author)/icon)
    string author_shape = $(/people/People.find(author)/shape)

    button sign {
        on click {
            set (path="../author") = $(me/handle)
        }
    }
}
"#;

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "read"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "card.os"
        - with = "everyone"
        - can = "edit"
    }
}
"#;

fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// ap31 and bob, with accounts, and a card of ap31's that anyone may read and change.
fn served(test: &str) -> (DocumentRoot, Accounts, PathBuf) {
    let root = std::env::temp_dir().join(format!("overseer-people-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write(&root, "ap31/card.os", CARD);
    write(&root, "ap31/sharing.os", SHARING);
    std::fs::create_dir_all(root.join("bob")).unwrap();
    let accounts = Accounts::open(root.join("accounts.json"))
        .and_then(|a| a.with_directory(&root))
        .unwrap();
    let now = chrono::Utc::now();
    for (username, name) in [("ap31", "Dmitrii"), ("bob", "Bob")] {
        let invite = accounts.invite(None, false, now).unwrap();
        accounts.join(&invite, username, name, "a long password", now).unwrap();
    }
    let documents = DocumentRoot::new(&root)
        .unwrap()
        .with_accounts(|name| name == "ap31" || name == "bob");
    (documents, accounts, root)
}

fn person(name: &str) -> Asker {
    Asker::Person(name.into())
}

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    nodes
        .iter()
        .find_map(|n| if n.name == name { Some(n) } else { find(&n.children, name) })
}

fn text(nodes: &[OverseerNode], name: &str) -> String {
    let node = find(nodes, name).unwrap_or_else(|| panic!("no {}", name));
    match node
        .parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
    {
        Some(OverseerValue::String(s)) => s.clone(),
        other => panic!("{} is {:?}", name, other),
    }
}

#[test]
fn the_directory_is_written_from_the_accounts() {
    let _shared = shared();
    let (_, _, root) = served("directory");
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("- tag = \"ap31\"\r\n        - name = \"Dmitrii\""), "{}", directory);
    assert!(directory.contains("- tag = \"bob\""));
    assert_eq!(
        overseer::people::read(&root),
        vec![("ap31".to_string(), "Dmitrii".to_string()), ("bob".to_string(), "Bob".to_string())]
    );
}

#[test]
fn me_is_whoever_is_looking_and_nobody_for_a_stranger() {
    let _shared = shared();
    let (documents, _, _) = served("me");
    let seen = |asker: Asker| {
        documents.as_asker(asker, || {
            let nodes = documents.open("ap31/card.os").unwrap();
            (text(&nodes, "viewer"), text(&nodes, "handle"))
        })
    };
    assert_eq!(seen(person("ap31")), ("Dmitrii".to_string(), "ap31".to_string()));
    // The same document, straight after: what ap31 was shown is not what bob is.
    assert_eq!(seen(person("bob")), ("Bob".to_string(), "bob".to_string()));
    assert_eq!(seen(person("ap31")), ("Dmitrii".to_string(), "ap31".to_string()));
    assert_eq!(seen(Asker::Stranger), (String::new(), String::new()));
    assert_eq!(seen(Asker::Anyone), (String::new(), String::new()));
}

#[test]
fn a_new_name_is_seen_without_writing_the_document() {
    let _shared = shared();
    let (documents, accounts, root) = served("rename");
    let card = root.join("ap31/card.os");
    let before = std::fs::read(&card).unwrap();
    let read = || {
        documents.as_asker(person("bob"), || {
            let nodes = documents.open("ap31/card.os").unwrap();
            (text(&nodes, "written_by"), text(&nodes, "author"))
        })
    };
    assert_eq!(read(), ("Dmitrii".to_string(), "ap31".to_string()));

    // What `POST /api/me` does.
    accounts
        .change_own("ap31", Some("Dima"), None, None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    assert!(std::fs::read_to_string(root.join("people.os")).unwrap().contains("\"Dima\""));
    assert_eq!(read(), ("Dima".to_string(), "ap31".to_string()));
    documents.as_asker(person("ap31"), || {
        assert_eq!(text(&documents.open("card.os").unwrap(), "viewer"), "Dima");
    });
    assert_eq!(std::fs::read(&card).unwrap(), before, "the document is not written");
}

#[test]
fn a_new_name_is_seen_by_a_document_that_reads_it_through_its_theme() {
    let _shared = shared();
    let (documents, accounts, root) = served("rename-theme");
    // Nothing here is read from the directory, which a new name rewrites: only the theme's own
    // reading of `me` says the document was worked out for a name.
    write(
        &root,
        "ap31/signed.os",
        "context theme {\n    - accent = $(me/name)\n}\n\ntab signed {\n    string viewer = $(theme/accent)\n}\n",
    );
    let viewer = || documents.as_asker(person("ap31"), || text(&documents.open("signed.os").unwrap(), "viewer"));
    assert_eq!(viewer(), "Dmitrii");
    accounts
        .change_own("ap31", Some("Dima"), None, None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    assert_eq!(viewer(), "Dima");
}

#[test]
fn a_styled_name_and_a_chosen_colour_reach_the_directory() {
    let _shared = shared();
    let (documents, accounts, root) = served("styled");
    let styled = "<color=#e11d48 | D><color=#2563eb | ima> <icon=bot>";
    accounts
        .change_own("ap31", Some(styled), Some("#0F766E"), None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("- color = \"#0f766e\""), "{}", directory);
    assert_eq!(directory.matches("- color = ").count(), 1, "bob chose none: {}", directory);
    documents.as_asker(person("bob"), || {
        // Read through the vocabulary as written, for the page to draw...
        assert_eq!(text(&documents.open("ap31/card.os").unwrap(), "written_by"), styled);
    });
    documents.as_asker(person("ap31"), || {
        // ...and as plain text where a formula puts it in a string.
        assert_eq!(text(&documents.open("card.os").unwrap(), "viewer"), "Dima");
    });

    // An empty colour is the default again.
    accounts
        .change_own("ap31", None, Some(""), None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(!directory.contains("- color = "), "{}", directory);
}

#[test]
fn saving_the_profile_with_the_default_colour_chooses_none() {
    let _shared = shared();
    let (_documents, accounts, root) = served("default-colour");
    // The profile starts from the colour drawn, which is the template's for an account that chose
    // none, and sends it back with whatever else changed.
    let saved = accounts
        .change_own("ap31", Some("Dima"), Some("#6B7280"), None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    assert_eq!(saved.colour, None);
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(!directory.contains("- color = "), "{}", directory);

    // An account that chose a colour can still choose the default's as its own.
    accounts
        .change_own("ap31", None, Some("#0f766e"), None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    let saved = accounts
        .change_own("ap31", None, Some("#6b7280"), None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    assert_eq!(saved.colour.as_deref(), Some("#6b7280"));
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("- color = \"#6b7280\""), "{}", directory);
}

#[test]
fn a_chosen_icon_reaches_the_directory() {
    let _shared = shared();
    let (documents, accounts, root) = served("icon");
    documents.as_asker(person("bob"), || {
        assert_eq!(text(&documents.open("ap31/card.os").unwrap(), "author_icon"), "", "none chosen");
    });
    accounts
        .change_own("ap31", None, None, Some("bot"), None, None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("- icon = \"bot\""), "{}", directory);
    assert_eq!(directory.matches("- icon = ").count(), 1, "bob chose none: {}", directory);
    documents.as_asker(person("bob"), || {
        assert_eq!(text(&documents.open("ap31/card.os").unwrap(), "author_icon"), "bot");
    });

    // An empty icon is none again, and the directory says nothing of it.
    accounts
        .change_own("ap31", None, None, Some(""), None, None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(!directory.contains("- icon = "), "{}", directory);
}

#[test]
fn a_chosen_shape_reaches_the_directory() {
    let _shared = shared();
    let (documents, accounts, root) = served("shape");
    documents.as_asker(person("bob"), || {
        assert_eq!(text(&documents.open("ap31/card.os").unwrap(), "author_shape"), "", "none chosen");
    });
    accounts
        .change_own("ap31", None, None, None, Some("chainsaw"), None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("- shape = \"chainsaw\""), "{}", directory);
    assert_eq!(directory.matches("- shape = ").count(), 1, "bob chose none: {}", directory);
    documents.as_asker(person("bob"), || {
        assert_eq!(text(&documents.open("ap31/card.os").unwrap(), "author_shape"), "chainsaw");
    });

    accounts
        .change_own("ap31", None, None, None, Some(""), None, None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(!directory.contains("- shape = "), "{}", directory);
}

#[test]
fn an_account_marked_a_bot_says_so_in_the_directory() {
    let _shared = shared();
    let (_documents, accounts, root) = served("bot");
    let marked = accounts
        .change_own("ap31", None, None, None, None, Some(true), None, None, chrono::Utc::now())
        .unwrap();
    assert!(marked.bot);
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(directory.contains("bool bot = false"), "{}", directory);
    assert_eq!(directory.matches("- bot = true").count(), 1, "bob is a person: {}", directory);
    assert!(overseer::people::person_of(&root, "ap31").unwrap().bot);
    assert!(!overseer::people::person_of(&root, "bob").unwrap().bot);

    // A change of name leaves the flag as it was.
    accounts
        .change_own("ap31", Some("Dima"), None, None, None, None, None, None, chrono::Utc::now())
        .unwrap();
    assert!(overseer::people::person_of(&root, "ap31").unwrap().bot);

    accounts
        .change_own("ap31", None, None, None, None, Some(false), None, None, chrono::Utc::now())
        .unwrap();
    let directory = std::fs::read_to_string(root.join("people.os")).unwrap();
    assert!(!directory.contains("- bot = "), "{}", directory);
}

#[test]
fn a_press_stores_the_username() {
    let _shared = shared();
    let (documents, _, root) = served("press");
    documents.as_asker(person("bob"), || {
        documents
            .command_for(
                "bob",
                Some("ap31/card.os"),
                "run_overseer_event",
                &serde_json::json!({ "node_path": ["card", "sign"], "event_name": "click" }),
            )
            .unwrap();
    });
    let card = std::fs::read_to_string(root.join("ap31/card.os")).unwrap();
    assert!(card.contains("enum author (vocabulary=\"/people/People\") = \"bob\""), "{}", card);
}

#[test]
fn the_directory_is_read_by_anyone_and_changed_by_nobody() {
    let _shared = shared();
    let (_, _, root) = served("guarded");
    let directory = root.join("people.os").canonicalize().unwrap();
    for asker in [person("bob"), Asker::Stranger, Asker::Anyone] {
        overseer::access::within(asker.clone(), &root.canonicalize().unwrap(), || {
            assert!(overseer::access::may(&directory, overseer::access::Need::Read), "{:?} reads", asker);
            assert!(!overseer::access::may(&directory, overseer::access::Need::Edit), "{:?} edits", asker);
        });
    }
}

#[test]
fn each_person_keeps_their_own_settings() {
    let _shared = shared();
    let (documents, _, root) = served("settings");
    documents.as_asker(person("bob"), || {
        documents
            .command_for("", None, "settings_choose", &serde_json::json!({ "mode": "dark" }))
            .unwrap();
    });
    let bobs = std::fs::read_to_string(root.join("bob/settings.os")).unwrap();
    assert!(bobs.contains("context mode = \"dark\""), "{}", bobs);
    assert!(!root.join("ap31/settings.os").exists());
    assert!(!root.join("settings.os").exists());
    documents.as_asker(Asker::Stranger, || {
        assert_eq!(
            documents
                .command_for("", None, "settings_choose", &serde_json::json!({ "mode": "dark" }))
                .err(),
            Some(RequestError::SignIn)
        );
    });
}
