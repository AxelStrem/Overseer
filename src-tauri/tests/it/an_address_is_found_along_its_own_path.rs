//! An address and the child indices that reach it are found along the one path between them, and
//! agree with what naming the whole document gives.
//!
//! A press that opens a field, folds a div or narrows a list names one node, and its answer says
//! where that node is. Both used to be found by naming every node of the document and keeping the
//! one wanted, which on a large tracker cost as much as the rest of the press. Found along the path
//! instead, they must still say exactly what the whole map says, for every address of real
//! documents: keyed entries, entries by position, same-named siblings, wrappers and contexts.

use crate::common::shared;
use overseer::app_api;
use overseer::delta;
use std::collections::HashMap;

const DOCUMENTS: &[&str] = &[
    "../examples/projects/project.os",
    "../examples/tasks/tasks.os",
    "../examples/weight_tracker/tracker_v2.os",
    "../examples/shopping/shopping.os",
    "../library/projects/project_template.os",
];

#[test]
fn every_address_of_real_documents_is_found_along_its_path() {
    let _shared = shared();
    let mut checked = 0;
    for document in DOCUMENTS {
        let Ok(text) = std::fs::read_to_string(document) else { continue };
        let nodes = app_api::load_document(text).unwrap_or_else(|e| panic!("{} does not load: {:?}", document, e));
        let every = delta::index_paths(&nodes);
        // An address two nodes share names the later one in the whole map, and is left out here:
        // the earlier one has no address of its own to agree on.
        let mut by_place: HashMap<&Vec<usize>, &String> = HashMap::new();
        for (address, path) in &every {
            by_place.insert(path, address);
        }
        for (address, path) in &every {
            assert_eq!(
                delta::indices_of(&nodes, address).as_ref(),
                Some(path),
                "{}: the indices of {}",
                document,
                address
            );
            assert_eq!(
                delta::address_at(&nodes, path).as_ref(),
                by_place.get(path).copied(),
                "{}: the address at {:?}",
                document,
                path
            );
            checked += 1;
        }
        assert_eq!(delta::indices_of(&nodes, "no/such/address"), None);
    }
    assert!(checked > 1000, "only {} addresses were checked", checked);
}

#[test]
fn an_address_that_goes_past_a_node_finds_nothing() {
    let _shared = shared();
    let nodes = app_api::load_document(
        r#"div a {
    int b = 1
    int bc = 2
    int b = 3
}
list L (entry=<E>, key="k") {
    - {
        - k = "x/y"
        - v = 1
    }
}
div (hidden=true) {
    div E {
        string k = ""
        int v = 0
    }
}
"#
        .to_string(),
    )
    .unwrap();
    assert_eq!(delta::indices_of(&nodes, "a/b/c"), None);
    assert_eq!(delta::indices_of(&nodes, "a/b"), Some(vec![0, 0]));
    assert_eq!(delta::indices_of(&nodes, "a/bc"), Some(vec![0, 1]));
    assert_eq!(delta::indices_of(&nodes, "a/b#1"), Some(vec![0, 2]));
    assert_eq!(delta::address_at(&nodes, &[0, 2]).as_deref(), Some("a/b#1"));
    assert_eq!(delta::indices_of(&nodes, "L/[x\\/y]/v"), Some(vec![1, 0, 1]));
    assert_eq!(delta::address_at(&nodes, &[1, 0, 1]).as_deref(), Some("L/[x\\/y]/v"));
}
