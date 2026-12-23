//! With accounts, the root holds a folder per person, and what is in it is theirs: others reach
//! it only as its owner's `sharing.os` says, and that is asked of every file a request reaches -
//! the document named, what it mounts, the bases its templates come from.
//!
//! The answers over HTTP are in `strangers_are_asked_to_sign_in`; this is the rule itself.

use crate::common::shared;
use overseer::access::Asker;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::{OverseerNode, OverseerValue};
use std::path::{Path, PathBuf};

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "read"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "foods.os"
        - with = "bob"
    }
    - {
        - document = "notes.os"
        - with = "bob"
        - can = "edit"
    }
    - {
        - document = "recipes.os"
        - with = "everyone"
    }
    - {
        - document = "guestbook.os"
        - with = "everyone"
        - can = "edit"
    }
    - {
        - document = "sharing.os"
        - with = "everyone"
    }
}
"#;

const BOBS_SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        string can = "read"
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "peeks.os"
        - with = "ap31"
    }
    - {
        - document = "card.os"
        - with = "ap31"
    }
}
"#;

fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// Two people's folders, and a document of the server's own at the root.
fn people(test: &str) -> (DocumentRoot, PathBuf) {
    let root = std::env::temp_dir().join(format!("overseer-access-{}-{}", test, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write(&root, "journal.os", "string said = \"the server's\"\n");
    write(&root, "ap31/sharing.os", SHARING);
    write(&root, "ap31/weight.os", "int kg = 70\n");
    write(&root, "ap31/foods.os", "div Catalog {\n    string apple = \"Apple\"\n}\n");
    write(&root, "ap31/notes.os", "tab notes (mutable=true) {\n    string note = \"hello\"\n}\n");
    write(&root, "ap31/recipes.os", concat!(
        "tab recipes (mutable=true) {\n",
        "    string soup = \"lentil\"\n",
        "    button change {\n",
        "        on click {\n",
        "            set (path=\"../soup\") = \"tomato\"\n",
        "        }\n",
        "    }\n",
        "}\n",
    ));
    write(&root, "ap31/guestbook.os", "tab guestbook (mutable=true) {\n    string last = \"\"\n}\n");
    write(&root, "ap31/private.os", "div Diary {\n    string entry = \"a secret\"\n}\n");
    write(&root, "ap31/templates.os", "div Card {\n    string colour = \"red\"\n}\n");
    write(&root, "ap31/projects/plan.os", "string step = \"first\"\n");
    write(&root, "bob/sharing.os", BOBS_SHARING);
    write(&root, "bob/weight.os", concat!(
        "int kg = 80\n",
        "mount FOODS (source=\"../ap31/foods.os/Catalog\", lazy=false, hidden=true) { }\n",
    ));
    write(&root, "bob/peeks.os", concat!(
        "string mine = \"bob's\"\n",
        "mount PRIVATE (source=\"../ap31/private.os/Diary\", lazy=false) { }\n",
    ));
    write(&root, "bob/card.os", "<../ap31/templates.os/Card> card { }\n");
    let documents = DocumentRoot::new(&root)
        .unwrap()
        .with_accounts(|name| name == "ap31" || name == "bob");
    (documents, root)
}

fn person(name: &str) -> Asker {
    Asker::Person(name.into())
}

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    nodes
        .iter()
        // The environment's contexts are left out: `me/colour` is no field of the document's.
        .filter(|n| n.node_type != "context")
        .find_map(|n| if n.name == name { Some(n) } else { find(&n.children, name) })
}

fn value(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    let node = find(nodes, name)?;
    node.parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
        .cloned()
}

fn missing(name: &str) -> RequestError {
    RequestError::NotFound(format!("no document '{}'", name))
}

fn read_only() -> RequestError {
    RequestError::ReadOnly(overseer::access::READ_ONLY.into())
}

#[test]
fn a_bare_name_is_the_askers_own() {
    let _shared = shared();
    let (documents, _) = people("bare");
    let kg = |who: &str| {
        documents.as_asker(person(who), || value(&documents.open("weight.os").unwrap(), "kg"))
    };
    assert_eq!(kg("ap31"), Some(OverseerValue::Integer(70)));
    assert_eq!(kg("bob"), Some(OverseerValue::Integer(80)));
    // A subfolder of one's own is one's own, and the full name is the same document.
    documents.as_asker(person("ap31"), || {
        assert!(documents.open("projects/plan.os").is_ok());
        assert!(documents.open("ap31/projects/plan.os").is_ok());
        assert_eq!(documents.named("projects/plan.os"), "ap31/projects/plan.os");
        assert_eq!(documents.named("bob/weight.os"), "bob/weight.os");
    });
}

#[test]
fn another_persons_document_is_as_missing_until_they_share_it() {
    let _shared = shared();
    let (documents, root) = people("shared");
    documents.as_asker(person("bob"), || {
        assert_eq!(documents.open("ap31/private.os").err(), Some(missing("ap31/private.os")));
        assert_eq!(documents.open("ap31/nothing.os").err(), Some(missing("ap31/nothing.os")));
        // The server's own files are no one's.
        assert_eq!(documents.open("journal.os").err(), Some(missing("journal.os")));

        assert!(documents.open("ap31/foods.os").is_ok(), "shared to read");
        assert_eq!(
            documents
                .set_at("ap31/foods.os", "Catalog/apple", OverseerValue::String("Pear".into()))
                .err(),
            Some(read_only())
        );
        assert!(documents
            .set_at("ap31/notes.os", "notes/note", OverseerValue::String("from bob".into()))
            .is_ok());
    });
    assert!(std::fs::read_to_string(root.join("ap31/notes.os")).unwrap().contains("from bob"));
    assert!(std::fs::read_to_string(root.join("ap31/foods.os")).unwrap().contains("Apple"));
}

#[test]
fn sharing_os_is_its_owners_alone() {
    let _shared = shared();
    let (documents, _) = people("sharing");
    documents.as_asker(person("bob"), || {
        assert_eq!(documents.open("ap31/sharing.os").err(), Some(missing("ap31/sharing.os")));
    });
    documents.as_asker(Asker::Stranger, || {
        assert_eq!(documents.open("ap31/sharing.os").err(), Some(RequestError::SignIn));
    });
    documents.as_asker(person("ap31"), || assert!(documents.open("sharing.os").is_ok()));
}

#[test]
fn what_is_shared_with_everyone_needs_nobody_signed_in() {
    let _shared = shared();
    let (documents, root) = people("everyone");
    documents.as_asker(Asker::Stranger, || {
        assert!(documents.open("ap31/recipes.os").is_ok());
        // Not shared and not there are the same answer.
        assert_eq!(documents.open("ap31/private.os").err(), Some(RequestError::SignIn));
        assert_eq!(documents.open("ap31/nothing.os").err(), Some(RequestError::SignIn));

        assert!(documents
            .set_at("ap31/guestbook.os", "guestbook/last", OverseerValue::String("hi".into()))
            .is_ok());
        assert_eq!(
            documents
                .set_at("ap31/recipes.os", "recipes/soup", OverseerValue::String("pea".into()))
                .err(),
            Some(read_only())
        );
        // A press that would change a document shared to be read changes nothing.
        assert_eq!(
            documents.run_event("ap31/recipes.os", "recipes/change", "click").err(),
            Some(read_only())
        );
    });
    assert!(std::fs::read_to_string(root.join("ap31/guestbook.os")).unwrap().contains("hi"));
    assert!(std::fs::read_to_string(root.join("ap31/recipes.os")).unwrap().contains("lentil"));
}

#[test]
fn a_mount_reaches_only_what_its_reader_may_read() {
    let _shared = shared();
    let (documents, _) = people("mounts");
    let secret = |who: &str| {
        documents.as_asker(person(who), || {
            let nodes = documents.open("bob/peeks.os").unwrap();
            assert_eq!(value(&nodes, "mine"), Some(OverseerValue::String("bob's".into())));
            value(&nodes, "entry")
        })
    };
    let told = Some(OverseerValue::String("a secret".into()));
    // Either way round: what one was shown is not kept for the other.
    assert_eq!(secret("ap31"), told);
    assert_eq!(secret("bob"), None);
    assert_eq!(secret("ap31"), told);
    assert_eq!(secret("bob"), None);

    // A catalogue shared to be read is mounted whole.
    documents.as_asker(person("bob"), || {
        let nodes = documents.open("weight.os").unwrap();
        assert_eq!(value(&nodes, "apple"), Some(OverseerValue::String("Apple".into())));
    });
}

#[test]
fn a_base_in_another_folder_is_read_on_the_same_terms() {
    let _shared = shared();
    let (documents, _) = people("bases");
    let colour = |who: Asker| {
        documents.as_asker(who, || value(&documents.open("bob/card.os").unwrap(), "colour"))
    };
    let red = Some(OverseerValue::String("red".into()));
    assert_eq!(colour(Asker::Anyone), red);
    assert_eq!(colour(person("bob")), None, "ap31's templates are not shared with bob");
    assert_eq!(colour(person("ap31")), red);
}

#[test]
fn a_save_writes_the_document_named_and_nothing_it_mounts() {
    let _shared = shared();
    let (documents, root) = people("saves");
    let foods = std::fs::read(root.join("ap31/foods.os")).unwrap();
    documents.as_asker(person("bob"), || {
        let text = std::fs::read_to_string(root.join("bob/weight.os")).unwrap();
        let saved = documents.command(
            Some("weight.os"),
            "save_overseer_file_from_text",
            &serde_json::json!({ "path": "weight.os", "content": text.replace("80", "79") }),
        );
        assert!(saved.is_ok(), "{:?}", saved);
        let refused = documents.command(
            Some("ap31/foods.os"),
            "save_overseer_file_from_text",
            &serde_json::json!({ "path": "ap31/foods.os", "content": "div Catalog { }\n" }),
        );
        assert_eq!(refused.err(), Some(read_only()));
    });
    assert!(std::fs::read_to_string(root.join("bob/weight.os")).unwrap().contains("79"));
    assert_eq!(std::fs::read(root.join("ap31/foods.os")).unwrap(), foods);
}

#[test]
fn the_list_is_mine_shared_and_public() {
    let _shared = shared();
    let (documents, _) = people("list");
    let bobs = documents.as_asker(person("bob"), || documents.listing());
    assert_eq!(
        bobs.mine,
        ["bob/card.os", "bob/peeks.os", "bob/sharing.os", "bob/weight.os"]
    );
    assert_eq!(
        bobs.shared.get("ap31").cloned().unwrap_or_default(),
        ["ap31/foods.os", "ap31/guestbook.os", "ap31/notes.os", "ap31/recipes.os"]
    );
    assert_eq!(bobs.public, ["ap31/guestbook.os", "ap31/recipes.os"]);
    assert_eq!(bobs.documents.len(), 8);
    assert!(!bobs.documents.contains(&"journal.os".to_string()));

    let strangers = documents.as_asker(Asker::Stranger, || documents.listing());
    assert_eq!(strangers.documents, ["ap31/guestbook.os", "ap31/recipes.os"]);
    assert!(strangers.mine.is_empty() && strangers.shared.is_empty());
}

#[test]
fn the_service_reaches_the_whole_root() {
    let _shared = shared();
    let (documents, _) = people("service");
    let all = documents.list();
    assert!(all.contains(&"journal.os".to_string()));
    assert!(all.contains(&"ap31/sharing.os".to_string()));
    assert!(documents.open("ap31/private.os").is_ok());
    assert!(documents.open("bob/weight.os").is_ok());
}

/// Every text a tree holds, its marks included.
fn said(nodes: &[OverseerNode]) -> String {
    serde_json::to_string(nodes).unwrap()
}

#[test]
fn what_a_shared_file_mounts_or_is_made_from_is_its_readers_only_if_they_may_read_it() {
    let _shared = shared();
    for (n, private) in [
        "mount INSIDE (source=\"private.os/Diary\", lazy=false) { }\nstring copied = $(INSIDE/Diary/entry)\n",
        "<private.os/Diary> d { }\nstring copied = $(d/entry)\n",
    ]
    .into_iter()
    .enumerate()
    {
        let (documents, root) = people(&format!("nested-{}", n));
        // Shared with bob, unlike what it reads.
        write(&root, "ap31/foods.os", &format!("div Catalog {{\n    string apple = \"Apple\"\n    {}\n}}\n", private.trim().replace('\n', "\n    ")));
        let mount = "mount ALL (source=\"../ap31/foods.os/Catalog\", lazy=false) { }\nstring again = $(ALL/Catalog/copied)\n";
        write(&root, "ap31/looks.os", mount);
        write(&root, "bob/looks.os", mount);
        let sees = |who: &str| {
            documents.as_asker(person(who), || said(&documents.open("looks.os").unwrap()).contains("a secret"))
        };
        assert!(sees("ap31"), "{}: ap31 sees what is theirs", n);
        assert!(!sees("bob"), "{}: bob does not, though ap31 had it read", n);
        assert!(sees("ap31"), "{}: what bob was refused is not kept for ap31", n);
        assert!(!sees("bob"), "{}", n);

        // Once it is shared with him too he sees it, though no file it was read from has changed.
        write(&root, "ap31/sharing.os", &SHARING.replace("\"foods.os\"", "\"foods.os, private.os\""));
        assert!(sees("bob"), "{}: shared since", n);
        write(&root, "ap31/sharing.os", SHARING);
        assert!(!sees("bob"), "{}: and no more once it is not", n);
    }
}

#[test]
fn a_file_outside_the_documents_is_nobodys_to_mount_or_be_made_from() {
    let _shared = shared();
    let (documents, root) = people("outside");
    let beside = format!("{}-beside", root.file_name().unwrap().to_string_lossy());
    let outside = root.with_file_name(&beside);
    write(&outside, "out.os", "div Diary (mutable=true) {\n    string entry = \"a secret\"\n}\n");
    let there = outside.join("out.os").to_string_lossy().replace('\\', "/");
    let climbing = format!("../../{}/out.os", beside);
    for file in [&there, &climbing] {
        let mounts = format!("mount OUT (source=\"{}/Diary\", lazy=false, mutable=true) {{ }}\n", file);
        let made = format!("<{}/Diary> d {{ }}\n", file);
        for text in [&mounts, &made] {
            for asker in [person("bob"), Asker::Stranger, Asker::Visitor] {
                let answer = documents.as_asker(asker.clone(), || {
                    let args = serde_json::json!({ "content": text });
                    documents.command(Some("ap31/recipes.os"), "parse_overseer_content", &args)
                });
                assert!(!answer.unwrap().to_string().contains("a secret"), "{:?} read {}", asker, text);
            }
        }
        write(&root, "bob/out.os", &mounts);
        documents.as_asker(person("bob"), || {
            let set = documents.set_at("out.os", "OUT/Diary/entry", OverseerValue::String("bob's".into()));
            assert!(set.is_err());
        });
        // The token, and a server without accounts, mount what they like.
        documents.as_asker(Asker::Anyone, || {
            assert!(said(&documents.open("bob/out.os").unwrap()).contains("a secret"));
        });
    }
    assert!(std::fs::read_to_string(outside.join("out.os")).unwrap().contains("a secret"));
    // The templates that ship with Overseer are outside too, and every document's to be made from.
    write(&root, "bob/project.os", "<projects/project_template.os/project> project { }\n");
    documents.as_asker(person("bob"), || {
        assert!(find(&documents.open("project.os").unwrap(), "Items").is_some());
    });
}

#[test]
fn an_answer_names_no_file_a_mount_was_read_from() {
    let _shared = shared();
    let (documents, _) = people("paths");
    documents.as_asker(person("bob"), || {
        let page = documents.command(Some("weight.os"), "open_overseer_document", &serde_json::json!({})).unwrap();
        let node = serde_json::to_string(&documents.read_at("weight.os", "FOODS").unwrap()).unwrap();
        for answer in [page.to_string(), node] {
            assert!(answer.contains("Apple"), "{}", answer);
            for mark in ["_mount_file", "_mount_stamp", "_mount_within"] {
                assert!(!answer.contains(mark), "{} in {}", mark, answer);
            }
        }
    });
}

/// What is held of one person's mounts is tidied as any page is worked out. A file of theirs asked
/// about then is not one refused to whoever opened the page, whose own document is kept.
#[test]
fn a_mount_of_someone_elses_does_not_keep_a_document_from_being_held() {
    let _serial = crate::common::serial();
    let (documents, root) = people("unrelated");
    write(&root, "ap31/base.os", "tab w (mutable=true) {\n    mount FOOD (source=\"none.os/food/Days\", hidden=true) { }\n    div (hidden=true) {\n        div Day {\n            float kcal = $(FOOD/Days.at(date())/kcal)\n        }\n    }\n    calendar Days (entry=<Day>, period=\"month\", at=\"2026-08-03\", view=\"month\") { }\n}\n");
    write(&root, "ap31/days.os", "div (hidden=true) {\n    div Record {\n        int kcal = 0\n    }\n}\ntab food {\n    calendar Days (entry=<Record>, period=\"day\", at=\"2026-08-03\", view=\"day\") {\n        - 2026-08-03 {\n            - kcal = 1500\n        }\n    }\n}\n");
    write(&root, "ap31/plan.os", "<base.os/w> w {\n    - FOOD (source=\"days.os/food/Days\", lazy=false)\n}\n");
    write(&root, "bob/own.os", "tab own {\n    int one = 1\n    int two = $(one + 1)\n}\n");
    documents.as_asker(person("ap31"), || documents.open("plan.os").unwrap());
    assert!(overseer::formula_evaluator::FormulaEvaluator::frames_held().0 > 0, "the mount has a frame to tidy");
    documents.as_asker(person("bob"), || {
        documents.open("own.os").unwrap();
        let worked = overseer::resolver::times_worked_out_whole();
        documents.open("own.os").unwrap();
        assert_eq!(overseer::resolver::times_worked_out_whole(), worked, "bob's own document was worked out again");
    });
}

/// A `sharing.os` may be made from a template of its owner's, whose terms are that same file: it
/// is worked out from what is the owner's own and the libraries, and asks nobody's sharing.
#[test]
fn a_sharing_document_made_from_its_owners_template_is_worked_out() {
    let _shared = shared();
    let (documents, root) = people("sharing-made");
    let canonical = root.canonicalize().unwrap();
    let there = |file: &str| canonical.join(file).to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    write(&root, "ap31/terms.os", "div Share {\n    string document = \"\"\n    string with = \"\"\n    bool edit = false\n}\n");
    write(&root, "bob/terms.os", "div Share {\n    string document = \"\"\n    string with = \"\"\n    bool edit = true\n}\n");
    let shares = |from: &str| {
        format!("list Shares (entry=<{}/Share>) {{\n    - {{\n        - document = \"foods.os\"\n        - with = \"bob\"\n    }}\n}}\n", there(from))
    };
    let bob_reads = || documents.as_asker(person("bob"), || documents.open("ap31/foods.os").is_ok());
    write(&root, "ap31/sharing.os", &shares("ap31/terms.os"));
    assert!(bob_reads());
    // A name beside it is found beside it, whichever document is open, and a change to it is seen.
    let own = shares("ap31/terms.os").replace(&there("ap31/terms.os"), "terms.os");
    let writes = |to: &str| {
        documents.as_asker(person("bob"), || documents.set_at("ap31/foods.os", "Catalog/apple", OverseerValue::String(to.into())).is_ok())
    };
    write(&root, "ap31/sharing.os", &own);
    assert!(bob_reads() && !writes("Pear"));
    write(&root, "ap31/terms.os", &std::fs::read_to_string(root.join("bob/terms.os")).unwrap());
    assert!(writes("Apple"), "the template lets its shares be edited since");
    // Another's template is another's, whoever happens to ask first.
    write(&root, "ap31/sharing.os", &shares("bob/terms.os"));
    assert!(!writes("Pear"));
}
