//! Every mount holds a copy of what it names, so a mount in each cell of a grid, or files that each
//! mount the next several times, bring in one file any number of times. What mounts bring in has
//! the same room as what templates make: a mount that would go past it says so, and holds nothing.

use crate::common::serial;
use overseer::actions::ActionExecutor;
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::FileOperations;
use overseer::resolver::make_at_most;
use overseer::types::*;
use std::path::{Path, PathBuf};

const WHY: &str = "past 1000 nodes made from templates or brought in by mounts";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, String)]) -> Self {
        let folder = std::env::temp_dir().join(format!("overseer-mount-room-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for (file, text) in files {
            let file = folder.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        Folder(folder)
    }

    fn within<T>(&self, body: impl FnOnce() -> T) -> T {
        DocumentManager::with_document(Some(self.0.clone()), body)
    }

    /// The document worked out with room for 1000 nodes, having saved as it was written.
    fn open(&self, text: &str) -> Vec<OverseerNode> {
        let _most = make_at_most(1000);
        let nodes = self.within(|| app_api::load_document(text.to_string())).unwrap();
        let two = overseer::addressing::find(&nodes, "t/two").expect("the field beside it");
        assert_eq!(two.parameters.get("_computed_value"), Some(&OverseerValue::Integer(2)));
        assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), text);
        nodes
    }

    /// One mount or more is refused, one or more is not, and the document stays within its room.
    fn refused(&self, text: &str) -> Vec<OverseerNode> {
        let nodes = self.open(text);
        let mut said = errors(&nodes);
        // A template that leaves the source to its entries has none of its own.
        said.retain(|why| !why.contains("missing required 'source'"));
        assert!(!said.is_empty() && said.iter().all(|why| why.contains(WHY)), "{said:?}");
        assert!(loaded(&nodes) > 0);
        assert!(count(&nodes) < 1300, "{} nodes", count(&nodes));
        nodes
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(Path::new(&self.0));
    }
}

fn errors(nodes: &[OverseerNode]) -> Vec<String> {
    let mut found = Vec::new();
    for node in nodes {
        if let Some(OverseerValue::String(why)) = node.parameters.get("_mount_error") {
            assert!(node.children.is_empty(), "a refused mount holds nothing");
            found.push(why.clone());
        }
        found.extend(errors(&node.children));
    }
    found
}

fn loaded(nodes: &[OverseerNode]) -> usize {
    nodes
        .iter()
        .map(|node| usize::from(node.node_type == "mount" && !node.children.is_empty()) + loaded(&node.children))
        .sum()
}

fn count(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|node| 1 + count(&node.children)).sum()
}

/// A file whose node `d` is `size` nodes, itself among them.
fn file_of(size: usize) -> String {
    let fields: String = (1..size).map(|n| format!("    int f{n} = {n}\n")).collect();
    format!("div d {{\n{fields}}}\n")
}

fn doc(body: &str) -> String {
    format!("tab t (label=\"T\", mutable=true) {{\n{body}    int one = 1\n    int two = $(one + 1)\n}}\n")
}

fn mounts(times: usize, source: &str) -> String {
    (0..times).map(|n| format!("    mount m{n} (source=\"{source}\", lazy=false) {{ }}\n")).collect()
}

#[test]
fn a_mount_in_every_cell_of_a_grid_whose_template_is_another_files() {
    let _guard = serial();
    let folder = Folder::new(
        "grid",
        &[
            ("m.os", file_of(100)),
            ("cells.os", "div Cell {\n    mount m (source=\"m.os/d\", lazy=false) { }\n}\n".to_string()),
        ],
    );
    let nodes = folder.refused(&doc("    grid G (entry=<cells.os/Cell>, columns=5, rows=5) { }\n"));
    // 25 cells, each a div and its mount, leave room for nine of the files.
    assert_eq!(loaded(&nodes), 9);
}

#[test]
fn a_list_whose_entries_each_name_the_file() {
    let _guard = serial();
    let folder = Folder::new("list", &[("m.os", file_of(100))]);
    let entries = "        - {\n            - m (source=\"m.os/d\")\n        }\n".repeat(20);
    folder.refused(&doc(&format!(
        "    div (hidden=true) {{\n        div Entry {{\n            mount m (lazy=false) {{ }}\n        }}\n    }}\n    list L (entry=<Entry>) {{\n{entries}    }}\n"
    )));
}

#[test]
fn files_that_each_mount_the_next_several_times() {
    let _guard = serial();
    let next = |name: &str| format!("div d {{\n{}}}\n", mounts(6, &format!("{name}/d")));
    let folder = Folder::new(
        "chain",
        &[("a.os", file_of(5)), ("b.os", next("a.os")), ("c.os", next("b.os")), ("d.os", next("c.os"))],
    );
    folder.refused(&doc(&mounts(6, "d.os/d")));
}

#[test]
fn a_document_that_mounts_what_the_mounts_are_in() {
    let _guard = serial();
    let folder = Folder::new("itself", &[]);
    folder.refused(&doc(&mounts(3, "t")));
}

#[test]
fn a_document_within_its_room_is_counted_once_however_often_it_is_worked_out() {
    let _guard = serial();
    let folder = Folder::new("within", &[("m.os", file_of(100))]);
    let mut nodes = folder.open(&doc(&mounts(9, "m.os/d")));
    assert_eq!((loaded(&nodes), errors(&nodes)), (9, Vec::new()));
    let _most = make_at_most(1000);
    for _ in 0..3 {
        folder.within(|| overseer::resolver::resolve_document(&mut nodes));
        // And one read again takes the place of what it held.
        folder.within(|| ActionExecutor::execute_event(&mut nodes, &["t".into(), "m0".into()], "load")).unwrap();
    }
    assert_eq!((loaded(&nodes), errors(&nodes)), (9, Vec::new()));
}

#[test]
fn a_mount_a_press_loads() {
    let _guard = serial();
    let folder = Folder::new("press", &[("m.os", file_of(100))]);
    let lazy = "    mount late (source=\"m.os/d\") { }\n";
    let mut nodes = folder.open(&doc(&format!("{}{lazy}", mounts(10, "m.os/d"))));
    assert_eq!((loaded(&nodes), errors(&nodes)), (10, Vec::new()));
    let _most = make_at_most(1000);
    let load = |nodes: &mut Vec<OverseerNode>| {
        folder.within(|| ActionExecutor::execute_event(nodes, &["t".into(), "late".into()], "load")).unwrap();
    };
    load(&mut nodes);
    let said = errors(&nodes);
    assert!(said.len() == 1 && said[0].contains("mount 'late'") && said[0].contains(WHY), "{said:?}");
    // Given more room, the same press brings it in.
    let _more = make_at_most(2000);
    load(&mut nodes);
    assert_eq!((loaded(&nodes), errors(&nodes)), (11, Vec::new()));
}

#[test]
fn a_mount_its_own_file_could_not_bring_in_is_not_looked_for_beside_the_host() {
    let _guard = serial();
    let folder = Folder::new(
        "beside",
        &[
            ("m.os", file_of(3)),
            ("sub/a.os", "div d {\n    mount inner (source=\"m.os/d\", lazy=false) { }\n}\n".to_string()),
        ],
    );
    let nodes = folder.open(&doc(&mounts(1, "sub/a.os/d")));
    assert_eq!(loaded(&nodes), 1, "the file `sub/a.os` names is `sub/m.os`, which is not there");
}
