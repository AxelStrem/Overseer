//! The page opens a document by naming it: one command reads the file, works it out for the
//! viewer and names the text it was worked out from.
//!
//! It used to ask for the text and send it back up to be worked out, two trips one after the
//! other. What has to hold: the answer is what those two gave, stubs and mounts included, through
//! the desktop's door as through the server's; the version is the file's, and brings its text
//! back; and a document is opened only for someone who may read it.

use crate::common::serialised;
use overseer::access::Asker;
use overseer::page_commands;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::ForThePage;
use serde_json::{json, Value};

const DOCUMENT: &str = r#"tab day (label="Day", mutable=true) {
    tab (label="Now") {
        int recorded = 2
        int double = $(recorded * 2)
        mount foods (source="foods.os", lazy=false)
    }
    tab (label="Later") {
        string note = "only when shown"
    }
}
"#;
const FOODS: &str = "string best = \"soup\"\n";

fn folder(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_one_command_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the folder");
    std::fs::write(root.join("day.os"), DOCUMENT).expect("write");
    std::fs::write(root.join("foods.os"), FOODS).expect("write");
    overseer::viewstate::forget_all();
    root
}

/// What an answer holds, without the numbers a node is given each time a text is read.
fn compared(mut nodes: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(strip),
            Value::Object(fields) => {
                fields.remove("source_id");
                fields.values_mut().for_each(strip);
            }
            _ => {}
        }
    }
    strip(&mut nodes);
    nodes
}

#[test]
fn opening_by_name_answers_what_reading_and_working_out_the_text_did() {
    serialised(|| {
        let root = folder("same");
        let server = DocumentRoot::new(&root).expect("open the folder");
        let ask = |cmd: &str, args: Value| {
            server.command_for("alice", Some("day.os"), cmd, &args).unwrap_or_else(|e| panic!("{cmd} was refused: {e}"))
        };
        for whole in [json!([]), json!([[0, 1]]), Value::Null] {
            let text = ask("load_overseer_file", json!({ "path": "day.os" }));
            let two = ask("parse_overseer_content", json!({ "content": text, "path": "day.os", "whole_tabs": whole }));
            let one = ask("open_overseer_document", json!({ "path": "day.os", "whole_tabs": whole, "wholeTabs": whole }));
            assert_eq!(compared(one["nodes"].clone()), compared(two), "whole tabs {whole}");
            assert_eq!(one["version"], json!(overseer::app_api::version_of(DOCUMENT)));
            if whole != json!([[0, 1]]) {
                assert!(one.to_string().contains("soup"), "what it mounts was not read");
            }
            assert_eq!(one.to_string().contains("only when shown"), whole != json!([]), "whole tabs {whole}");
        }
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn the_desktop_opens_a_file_as_the_server_does() {
    serialised(|| {
        let root = folder("desktop");
        let server = DocumentRoot::new(&root).expect("open the folder");
        let args = json!({ "path": "day.os", "whole_tabs": [] });
        let served = server.command_for("alice", Some("day.os"), "open_overseer_document", &args).expect("open");
        let file = root.join("day.os").to_string_lossy().into_owned();
        overseer::docmgr::manager::DocumentManager::set_current_document(Some(&file));
        let opened = page_commands::open_file(&args, &file, &file, "desktop", |_| {});
        overseer::docmgr::manager::DocumentManager::set_current_document(None);
        let opened = serde_json::to_value(ForThePage(opened.expect("the desktop refused to open"))).expect("encode");
        // The document itself; the look it is drawn in follows it, from the settings of each.
        assert_eq!(opened["nodes"][0]["name"], json!("day"));
        assert_eq!(compared(opened["nodes"][0].clone()), compared(served["nodes"][0].clone()));
        assert_eq!(opened["version"], served["version"]);
        assert!(opened.to_string().contains("soup"), "what it mounts was not read");
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn the_version_an_open_names_brings_back_its_text_until_the_file_moves_on() {
    serialised(|| {
        let root = folder("text");
        let server = DocumentRoot::new(&root).expect("open the folder");
        let ask = |cmd: &str, args: Value| server.command_for("alice", Some("day.os"), cmd, &args).expect("asked");
        let version = ask("open_overseer_document", json!({ "path": "day.os" }))["version"].clone();
        assert_eq!(ask("load_overseer_text", json!({ "path": "day.os", "version": version })), json!(DOCUMENT));

        // Changed outside the server, which kept nothing of what it was.
        std::fs::write(root.join("day.os"), DOCUMENT.replace("= 2\n", "= 3\n")).expect("write");
        assert_eq!(ask("load_overseer_text", json!({ "path": "day.os", "version": version })), Value::Null);
        assert_eq!(ask("read_overseer_tab", json!({ "path": "day.os", "tab": [0, 1], "shown_version": version })), Value::Null);
        let _ = std::fs::remove_dir_all(&root);
    });
}

#[test]
fn a_document_that_may_not_be_read_or_is_not_there_is_not_opened() {
    serialised(|| {
        let root = folder("refused");
        let server = DocumentRoot::new(&root).expect("open the folder");
        let open = |name: Option<&str>| server.command_for("alice", name, "open_overseer_document", &json!({ "path": "day.os" }));
        assert!(matches!(open(None), Err(RequestError::Rejected(_))), "opened with no name");
        assert!(matches!(open(Some("gone.os")), Err(RequestError::NotFound(_))), "opened what is not there");
        let stranger = server.as_asker(Asker::Stranger, || open(Some("day.os")).map(|_| ()));
        assert!(stranger.is_err(), "opened for a stranger");
        let _ = std::fs::remove_dir_all(&root);
    });
}
