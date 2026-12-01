//! An entry of a list holds no context declaration it took unchanged from the list's template.
//!
//! Every comment of a tracker used to carry its own copy of the `context theme` its template
//! writes. The copies the entries are drawn with are worked out from the template's declaration
//! instead, and an entry keeps a declaration only where it changed it. A write into the context of
//! an entry that holds none gives the entry its own again, as it had before.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;

const DOCUMENT: &str = r#"div (hidden=true) {
    div Note {
        context theme {
            - accent = "blue"
            - mark {
                - source = $(author)
            }
        }
        string author = ""
        string tint = $(theme/accent)
        string signed = $(theme/mark/source)
        button paint (label="Paint") {
            on click {
                set (path="../theme/accent") = "pink"
            }
        }
    }
}
tab t (label="T", mutable=true) {
    list notes (entry=<Note>, key="author") {
        - {
            - author = "ann"
        }
        - {
            - author = "bob"
            context theme {
                - accent = "red"
            }
        }
    }
    button add (label="Add") {
        on click {
            append (list="../notes") {
                - author = "cy"
            }
        }
    }
}
"#;

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_entry_contexts_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("doc.os"), DOCUMENT).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn resolved() -> Vec<OverseerNode> {
    overseer::source_registry::SourceRegistry::reset();
    let mut nodes = overseer::parser::parse_document(DOCUMENT).expect("parse").1;
    overseer::resolver::resolve_document(&mut nodes);
    nodes
}

fn text_at(nodes: &[OverseerNode], address: &str) -> String {
    let node = overseer::addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {}", address));
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::String(s)) => s.clone(),
        other => format!("{:?}", other),
    }
}

/// Each child of the entry at `address`, as its type and name, the copies marked.
fn shape(nodes: &[OverseerNode], address: &str) -> Vec<String> {
    overseer::addressing::find(nodes, address)
        .unwrap_or_else(|| panic!("nothing at {}", address))
        .children
        .iter()
        .map(|child| {
            let copy = if overseer::contexts::is_copy(child) { " (copy)" } else { "" };
            format!("{} {}{}", child.node_type, child.name, copy)
        })
        .collect()
}

fn declarations_in(nodes: &[OverseerNode], address: &str) -> usize {
    overseer::addressing::find(nodes, address)
        .unwrap()
        .children
        .iter()
        .filter(|child| overseer::contexts::is_declaration(child))
        .count()
}

#[test]
fn an_entry_that_changed_nothing_holds_no_declaration_and_reads_its_templates() {
    let _serial = serial();
    let nodes = resolved();
    assert_eq!(declarations_in(&nodes, "t/notes/[ann]"), 0, "{:?}", shape(&nodes, "t/notes/[ann]"));
    assert_eq!(text_at(&nodes, "t/notes/[ann]/tint"), "blue");
    // The template's formula, worked out where the entry is.
    assert_eq!(text_at(&nodes, "t/notes/[ann]/signed"), "ann");
}

#[test]
fn an_entry_that_changed_its_context_keeps_its_declaration_and_its_siblings_do_not_see_it() {
    let _serial = serial();
    let nodes = resolved();
    assert_eq!(declarations_in(&nodes, "t/notes/[bob]"), 1);
    assert_eq!(text_at(&nodes, "t/notes/[bob]/tint"), "red");
    // What it did not change is still the template's.
    assert_eq!(text_at(&nodes, "t/notes/[bob]/signed"), "bob");
    assert_eq!(text_at(&nodes, "t/notes/[ann]/tint"), "blue");
}

#[test]
fn working_the_contexts_out_again_gives_the_same_tree() {
    let _serial = serial();
    let mut nodes = resolved();
    let once = nodes.clone();
    overseer::resolver::see_contexts_as_asked(&mut nodes);
    assert_eq!(shape(&nodes, "t/notes/[ann]"), shape(&once, "t/notes/[ann]"));
    assert_eq!(shape(&nodes, "t/notes/[bob]"), shape(&once, "t/notes/[bob]"));
    assert_eq!(text_at(&nodes, "t/notes/[ann]/signed"), "ann");
    assert_eq!(text_at(&nodes, "t/notes/[bob]/tint"), "red");
}

#[test]
fn an_entry_a_press_appends_has_the_shape_of_one_opened() {
    let _serial = serial();
    let (sandbox, documents) = sandbox("append");
    documents.open("doc.os").expect("open");
    documents.run_event("doc.os", "t/add", "click").expect("press");
    let pressed = documents.open("doc.os").expect("open after the press");
    // Opened again from the file, as a fresh server would.
    overseer::app_api::forget_baseline();
    let fresh = overseer::app_api::load_document(std::fs::read_to_string(sandbox.0.join("doc.os")).unwrap())
        .expect("reopen");
    assert_eq!(shape(&pressed, "t/notes/[cy]"), shape(&fresh, "t/notes/[cy]"));
    assert_eq!(shape(&pressed, "t/notes/[cy]"), shape(&pressed, "t/notes/[ann]"));
    assert_eq!(text_at(&pressed, "t/notes/[cy]/signed"), "cy");
}

#[test]
fn a_save_gives_back_the_text_and_an_appended_entry_writes_no_context() {
    let _serial = serial();
    let (sandbox, documents) = sandbox("save");
    documents.open("doc.os").expect("open");
    documents.run_event("doc.os", "t/add", "click").expect("press");
    let written = std::fs::read_to_string(sandbox.0.join("doc.os")).unwrap();
    let appended = "        - {\n            - author = \"cy\"\n        }\n";
    let expected = DOCUMENT.replace(
        "                - accent = \"red\"\n            }\n        }\n",
        &format!("                - accent = \"red\"\n            }}\n        }}\n{}", appended),
    );
    assert_eq!(written, expected);
}

#[test]
fn a_write_into_an_entrys_context_gives_the_entry_its_own() {
    let _serial = serial();
    let (sandbox, documents) = sandbox("write");
    documents.open("doc.os").expect("open");
    documents
        .set_at("doc.os", "t/notes/[ann]/theme/accent", OverseerValue::String("green".into()))
        .expect("the write reaches the entry's context");
    let nodes = documents.open("doc.os").expect("open after the write");
    assert_eq!(text_at(&nodes, "t/notes/[ann]/tint"), "green");
    assert_eq!(text_at(&nodes, "t/notes/[bob]/tint"), "red");
    let written = std::fs::read_to_string(sandbox.0.join("doc.os")).unwrap();
    let said = "        - {
            - theme {
                - accent = \"green\"
            }
            - author = \"ann\"
        }
";
    assert!(written.contains(said), "{}", written);
    // Read back from the file, the entry changed its context and holds its own.
    overseer::app_api::forget_baseline();
    let fresh = overseer::app_api::load_document(written).expect("reopen");
    assert_eq!(text_at(&fresh, "t/notes/[ann]/tint"), "green");
    assert_eq!(text_at(&fresh, "t/notes/[ann]/signed"), "ann");
    assert_eq!(declarations_in(&fresh, "t/notes/[ann]"), 1);
}


#[test]
fn a_press_that_sets_a_key_of_its_entrys_context_gives_the_entry_its_own() {
    let _serial = serial();
    let (sandbox, documents) = sandbox("press");
    documents.open("doc.os").expect("open");
    documents.run_event("doc.os", "t/notes/[ann]/paint", "click").expect("press");
    let nodes = documents.open("doc.os").expect("open after the press");
    assert_eq!(text_at(&nodes, "t/notes/[ann]/tint"), "pink");
    assert_eq!(text_at(&nodes, "t/notes/[bob]/tint"), "red");
    overseer::app_api::forget_baseline();
    let written = std::fs::read_to_string(sandbox.0.join("doc.os")).unwrap();
    let fresh = overseer::app_api::load_document(written).expect("reopen");
    assert_eq!(text_at(&fresh, "t/notes/[ann]/tint"), "pink");
}
