//! Every document that ships - the examples, the library, the page's own documents - opens
//! without a problem the engine itself reports: no old spelling (`spellings`), nothing it could
//! not parse, no template or mounted file it could not have, no parts it could not read and no
//! picker naming a field that is not there. A rename that leaves an old spelling behind in one of
//! them fails here, naming the file and the node.
//!
//! A formula that fails is not looked at: a template's own definition, outside an entry or a cell,
//! and a theme's formulas, read with no viewer's theme, fail here by design. `scripts/preview.mjs`
//! opens a document as the page does, and reports those that do not belong there.

use crate::common::{documents_under, shared, shipped_documents};
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::marks;
use overseer::types::{OverseerNode, OverseerValue};
use std::path::{Path, PathBuf};

const REPORTED: &[&str] = &[
    marks::SPELLING_PROBLEM,
    marks::PARSE_ERROR,
    marks::INHERIT_ERROR,
    marks::MOUNT_ERROR,
    marks::PARTS_PROBLEM,
    marks::PARTS_READ_WHOLE,
    marks::PICKER_PROBLEM,
];

/// The examples and the library, and the documents the page shows while it loads and when
/// something went wrong.
fn every_document() -> Vec<PathBuf> {
    let mut all = shipped_documents();
    let pages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/pages");
    all.extend(documents_under(&pages));
    all
}

fn problems(nodes: &[OverseerNode], at: &str, out: &mut Vec<String>) {
    for node in nodes {
        let here = if node.name.is_empty() { at.to_string() } else { format!("{at}/{}", node.name) };
        for mark in REPORTED {
            if let Some(said) = node.parameters.get(*mark) {
                let said = match said {
                    OverseerValue::String(s) => s.clone(),
                    other => format!("{other:?}"),
                };
                out.push(format!("{here}: {mark}: {said}"));
            }
        }
        problems(&node.children, &here, out);
    }
}

#[test]
fn every_shipped_document_opens_without_a_problem_the_engine_reports() {
    // Each document is opened from its own folder, so that what it mounts beside it is found.
    let _shared = shared();
    let documents = every_document();
    assert!(documents.len() > 10, "found only {} documents, so this checked almost nothing", documents.len());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut failed = Vec::new();
    for document in &documents {
        let name = document.strip_prefix(&root).unwrap_or(document).display().to_string();
        let text = std::fs::read_to_string(document).expect("read a shipped document");
        let folder = document.parent().map(Path::to_path_buf);
        let found = DocumentManager::with_document(folder, || match app_api::load_document(text) {
            Ok(nodes) => {
                let mut found = Vec::new();
                problems(&nodes, "", &mut found);
                found
            }
            Err(e) => vec![format!("does not load: {e:?}")],
        });
        failed.extend(found.into_iter().map(|p| format!("  {name} {p}")));
    }
    assert!(failed.is_empty(), "shipped documents with problems:\n{}", failed.join("\n"));
}
