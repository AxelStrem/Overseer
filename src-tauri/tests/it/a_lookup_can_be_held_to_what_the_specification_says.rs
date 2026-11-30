//! A lookup by path reaches further than the specification says in several ways, each a named
//! fallback - see `lookup`. Each is noted where it is taken, and once turned off, the lookup does
//! only what the specification says: `../x` is one step up, a bare name is the node's own or an
//! ancestor's, a template's path says where it is, and a child is read before a parameter of the
//! same name.
//!
//! `every_shipped_document_measured_against_a_strict_lookup` measures the shipped documents
//! against each fallback in turn; it is ignored, and run by name with `--ignored --nocapture`.

use crate::common::{documents_under, serial, shipped_documents};
use overseer::actions::ActionExecutor;
use overseer::docmgr::manager::DocumentManager;
use overseer::lookup::{self, Fallback, Taken};
use overseer::parser::parse_document;
use overseer::resolver;
use overseer::types::{OverseerNode, OverseerValue};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn resolved(text: &str, off: &[Fallback]) -> (Vec<OverseerNode>, Vec<Taken>) {
    lookup::watch(off, || {
        let mut nodes = parse_document(text).expect("parse").1;
        resolver::resolve_document(&mut nodes);
        nodes
    })
}

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address)?;
    node.parameters
        .get("_computed_value")
        .or_else(|| node.parameters.get("value"))
        .cloned()
}

fn took(taken: &[Taken], fallback: Fallback) -> bool {
    taken.iter().any(|t| t.fallback == fallback)
}

#[test]
fn a_climb_past_one_step_is_noted_and_once_off_finds_nothing_there() {
    let _guard = serial();
    let text = r#"tab t {
    div rec {
        int has = 5
        div inner {
            int read = $(../has)
        }
    }
}
"#;
    let (nodes, taken) = resolved(text, &[]);
    assert_eq!(value_at(&nodes, "t/rec/inner/read"), Some(OverseerValue::Integer(5)));
    assert!(took(&taken, Fallback::ClimbPastOneStep), "{:?}", taken);

    let (nodes, _) = resolved(text, &[Fallback::ClimbPastOneStep, Fallback::BelowAncestors]);
    assert_ne!(value_at(&nodes, "t/rec/inner/read"), Some(OverseerValue::Integer(5)));
}

#[test]
fn a_bare_name_below_an_ancestor_is_noted_and_once_off_is_not_read() {
    let _guard = serial();
    let text = r#"tab t {
    div box {
        int deep = 3
    }
    int read = $(deep)
}
"#;
    let (nodes, taken) = resolved(text, &[]);
    assert_eq!(value_at(&nodes, "t/read"), Some(OverseerValue::Integer(3)));
    assert!(took(&taken, Fallback::BelowAncestors), "{:?}", taken);

    let (nodes, _) = resolved(text, &[Fallback::BelowAncestors, Fallback::AnywhereByName]);
    assert_ne!(value_at(&nodes, "t/read"), Some(OverseerValue::Integer(3)));
}

#[test]
fn a_bare_name_found_only_elsewhere_in_the_document_is_noted_and_once_off_is_not_read() {
    let _guard = serial();
    let text = r#"tab a {
    int x = 4
}
tab b {
    int read = $(x)
}
"#;
    let (nodes, taken) = resolved(text, &[]);
    assert_eq!(value_at(&nodes, "b/read"), Some(OverseerValue::Integer(4)));
    assert!(took(&taken, Fallback::AnywhereByName), "{:?}", taken);

    let (nodes, _) = resolved(text, &[Fallback::AnywhereByName]);
    assert_ne!(value_at(&nodes, "b/read"), Some(OverseerValue::Integer(4)));
}

#[test]
fn a_template_path_once_strict_finds_the_template_where_it_says() {
    let _guard = serial();
    let text = r#"div (hidden=true) {
    div lib {
        div Card {
            string kind = "lib"
        }
    }
    div other {
        div Card {
            string kind = "other"
        }
    }
}
tab t {
    <other/Card> c { }
}
"#;
    let (nodes, taken) = resolved(text, &[]);
    assert_eq!(value_at(&nodes, "t/c/kind"), Some(OverseerValue::String("lib".into())));
    assert!(took(&taken, Fallback::TemplateByLastStep), "{:?}", taken);

    let (nodes, _) = resolved(text, &[Fallback::TemplateByLastStep]);
    assert_eq!(value_at(&nodes, "t/c/kind"), Some(OverseerValue::String("other".into())));
}

#[test]
fn a_child_once_strict_is_read_before_a_parameter_of_its_name() {
    let _guard = serial();
    let text = r#"tab t {
    div box (size=1) {
        int size = 2
        int read = $(../size)
    }
}
"#;
    let (nodes, taken) = resolved(text, &[]);
    assert_eq!(value_at(&nodes, "t/box/read"), Some(OverseerValue::Integer(1)));
    assert!(took(&taken, Fallback::ParamBeforeChild), "{:?}", taken);

    let (nodes, _) = resolved(text, &[Fallback::ParamBeforeChild]);
    assert_eq!(value_at(&nodes, "t/box/read"), Some(OverseerValue::Integer(2)));
}

#[test]
fn an_action_step_naming_a_wrapper_is_noted_and_once_off_finds_nothing() {
    let _guard = serial();
    let text = r#"tab t (mutable=true) {
    div (layout="horizontal") {
        int n = 0
    }
    button b { on click { set (path="../div/n") = 1 } }
}
"#;
    let path: Vec<String> = vec!["t".into(), "b".into()];
    let ((nodes, result), taken) = lookup::watch(&[], || {
        let mut nodes = parse_document(text).expect("parse").1;
        resolver::resolve_document(&mut nodes);
        let result = ActionExecutor::execute_event(&mut nodes, &path, "click");
        (nodes, result)
    });
    assert!(result.is_ok(), "{:?}", result);
    assert_eq!(value_at(&nodes, "t/n"), Some(OverseerValue::Integer(1)));
    assert!(took(&taken, Fallback::WrapperStep), "{:?}", taken);

    let (result, _) = lookup::watch(&[Fallback::WrapperStep], || {
        let mut nodes = parse_document(text).expect("parse").1;
        resolver::resolve_document(&mut nodes);
        ActionExecutor::execute_event(&mut nodes, &path, "click")
    });
    assert!(result.is_err(), "the step `div` finds nothing");
}

#[test]
fn nothing_is_noted_when_nothing_is_watching() {
    let _guard = serial();
    let (_, taken) = lookup::watch(&[], || ());
    assert!(taken.is_empty());
    assert!(lookup::may(Fallback::AnywhereByName, || unreachable!("not asked unwatched")));
}

/// Every parameter of every node, by the path of names to it, as text: what a fallback turned off
/// changes is told by comparing two of these.
fn flattened(nodes: &[OverseerNode]) -> BTreeMap<String, String> {
    fn walk(nodes: &[OverseerNode], at: &str, out: &mut BTreeMap<String, String>) {
        for (i, node) in nodes.iter().enumerate() {
            let here = format!("{}/{}#{}", at, node.name, i);
            for (key, value) in node.parameters.iter() {
                out.insert(format!("{}.{}", here, key), format!("{:?}", value));
            }
            walk(&node.children, &here, out);
        }
    }
    let mut out = BTreeMap::new();
    walk(nodes, "", &mut out);
    out
}

fn measured_documents() -> Vec<PathBuf> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = shipped_documents();
    all.extend(
        documents_under(&here.join("tests/fixtures"))
            .into_iter()
            .filter(|p| !p.to_string_lossy().replace('\\', "/").contains("/writer_golden/")),
    );
    all
}

fn resolve_file(document: &Path, off: &[Fallback]) -> Option<(BTreeMap<String, String>, Vec<Taken>)> {
    let text = std::fs::read_to_string(document).ok()?;
    let directory = document.parent().map(|d| d.to_path_buf());
    overseer::source_registry::SourceRegistry::reset();
    let (nodes, taken) = DocumentManager::with_document(directory, || {
        lookup::watch(off, || {
            let mut nodes = parse_document(&text).ok()?.1;
            resolver::resolve_document(&mut nodes);
            Some(nodes)
        })
    });
    Some((flattened(&nodes?), taken))
}

#[test]
#[ignore]
fn every_shipped_document_measured_against_a_strict_lookup() {
    let _guard = serial();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let name = |p: &Path| {
        p.strip_prefix(&root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    };
    // For each fallback: the documents that took it, how often, a few of what it found, and how
    // many values each document worked out differently once it was off.
    let mut report: BTreeMap<Fallback, Vec<(String, usize, BTreeSet<String>, usize)>> = BTreeMap::new();
    let documents = measured_documents();
    for document in &documents {
        let Some((base, taken)) = resolve_file(document, &[]) else { continue };
        for fallback in Fallback::ALL {
            let here: Vec<&Taken> = taken.iter().filter(|t| t.fallback == fallback).collect();
            if here.is_empty() {
                continue;
            }
            let examples: BTreeSet<String> = here.iter().map(|t| t.what.clone()).collect();
            let changed = match resolve_file(document, &[fallback]) {
                Some((strict, _)) => base
                    .iter()
                    .filter(|(k, v)| strict.get(*k) != Some(*v))
                    .count()
                    + strict.keys().filter(|k| !base.contains_key(*k)).count(),
                None => usize::MAX,
            };
            report
                .entry(fallback)
                .or_default()
                .push((name(document), here.len(), examples, changed));
        }
    }
    // And every fallback off at once, as going strict would leave them: one can hide another,
    // a `..` that climbs too far being found again by the search below the ancestors.
    let mut all_off: Vec<(String, usize, Vec<String>)> = Vec::new();
    for document in &documents {
        let (Some((base, _)), Some((strict, _))) =
            (resolve_file(document, &[]), resolve_file(document, &Fallback::ALL))
        else {
            continue;
        };
        let changed = base.iter().filter(|(k, v)| strict.get(*k) != Some(*v)).count()
            + strict.keys().filter(|k| !base.contains_key(*k)).count();
        if changed > 0 {
            let some: Vec<String> = base
                .iter()
                .filter(|(k, v)| strict.get(*k) != Some(*v))
                .take(3)
                .map(|(k, v)| format!("`{}` {} -> {}", k, v, strict.get(k).map_or("nothing", |s| s.as_str())))
                .collect();
            all_off.push((name(document), changed, some));
        }
    }
    println!("measured {} documents", documents.len());
    println!("\n## every fallback off - {} documents differ", all_off.len());
    for (document, changed, some) in &all_off {
        println!("- {} - {} values differ; {}", document, changed, some.join("; "));
    }
    for fallback in Fallback::ALL {
        let rows = report.get(&fallback).cloned().unwrap_or_default();
        let taken: usize = rows.iter().map(|r| r.1).sum();
        let changed: usize = rows.iter().map(|r| r.3).sum();
        println!(
            "\n## {} - {} documents, taken {} times, {} values differ once off",
            fallback.name(),
            rows.len(),
            taken,
            changed
        );
        for (document, count, examples, changed) in rows {
            let shown: Vec<&String> = examples.iter().take(4).collect();
            println!(
                "- {} - {} taken, {} differ once off; {}",
                document,
                count,
                changed,
                shown.iter().map(|s| format!("`{}`", s)).collect::<Vec<_>>().join(", ")
            );
        }
    }
}
