//! An undo lets go of the document held for the text it took back.
//!
//! A write keeps what it worked out under the text it wrote. An undo writes the text before back,
//! and nothing works from the text it took back again, so what was held for it only sat in the
//! cache pushing out what was still wanted, and was written to the disk cache when it went. It is
//! kept now only as a write keeps the text it replaced: for a page listening for the document,
//! which still shows it and catches up from it.

use crate::common::serial;
use overseer::app_api;
use overseer::document_cache;
use overseer::types::*;

const DOCUMENT: &str = r#"tab t (mutable=true) {
    int qty = 2
    int twice = $(qty * 2)
}
"#;

fn a_file(tag: &str) -> String {
    let root = std::env::temp_dir().join(format!("overseer_undo_lets_go_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOCUMENT).unwrap();
    app_api::forget_baseline();
    overseer::viewstate::forget_all();
    file.to_string_lossy().to_string()
}

fn sets(path: &str, qty: i64) -> String {
    let w: app_api::ValueWrite = serde_json::from_value(serde_json::json!({
        "node_path": ["t", "qty"], "value": OverseerValue::Integer(qty)
    }))
    .unwrap();
    app_api::write_values_at(path, "d.os", vec![w], "bot").expect("the write");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn nothing_is_held_for_the_text_an_undo_took_back() {
    let _serial = serial();
    let path = a_file("alone");
    app_api::load_document_for(DOCUMENT.to_string(), "d.os", "page").expect("open");
    let written = sets(&path, 7);
    assert!(document_cache::nodes_for(&written).is_some(), "the write held nothing for what it wrote");

    app_api::undo_document(&path).expect("the undo");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), DOCUMENT, "the undo did not put the text back");
    assert!(document_cache::nodes_for(&written).is_none(), "the text the undo took back is still held");
    assert!(
        document_cache::superseded_for(&written, None).is_none(),
        "a tree was kept for catching up though nobody listened"
    );
}

#[test]
fn a_page_that_listens_catches_up_from_an_undo_by_its_changes() {
    let _serial = serial();
    let path = a_file("listens");
    let (_, _listening) = overseer::watch::listen(std::path::Path::new(&path));
    app_api::load_document_for(DOCUMENT.to_string(), "d.os", "page").expect("open");
    let written = sets(&path, 7);

    app_api::undo_document(&path).expect("the undo");
    assert!(document_cache::nodes_for(&written).is_none(), "the text the undo took back is still in the cache");

    let update = {
        let _showing = app_api::describing_for(Some(app_api::version_of(&written)));
        app_api::catch_up_at(&path, "d.os", "page").expect("the catch-up")
    };
    assert!(update.nodes.is_none(), "the page was sent the whole document");
    assert!(update.changes.is_some(), "the page was told nothing");
}

#[test]
fn the_servers_undo_lets_go_of_the_text_it_took_back() {
    let _serial = serial();
    let path = std::path::PathBuf::from(a_file("server"));
    let service = overseer::server::DocumentRoot::new(path.parent().unwrap()).expect("open the root");
    service
        .command(
            Some("d.os"),
            "save_overseer_file_from_text",
            &serde_json::json!({ "path": "d.os", "content": DOCUMENT.replace("qty = 2", "qty = 7"), "guarded": [] }),
        )
        .expect("the save");
    service.open("d.os").expect("the read");
    let before = document_cache::held().0;
    assert!(before > 0, "nothing was held for the text written");

    service.undo("d.os").expect("the undo");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), DOCUMENT, "the undo did not put the text back");
    assert_eq!(document_cache::held().0, before - 1, "the text the undo took back is still held");
}
