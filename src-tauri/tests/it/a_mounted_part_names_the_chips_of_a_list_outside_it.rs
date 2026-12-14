//! A field a mount brought in from part of a file can name a vocabulary list of that file outside
//! the part. The host does not hold that list, so the node the mount brought in carries the
//! records its chips are drawn from.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;

const CATALOGUE: &str = r##"tab cat {
    div (hidden=true) {
        div Kind {
            string tag = ""
            string name = ""
            string color = "#888888"
        }
    }
    list Kinds (entry=<Kind>, key="tag") {
        - {
            - tag = "A"
            - name = "Alpha"
            - color = "#22c55e"
        }
        - {
            - tag = "B"
            - name = "Beta"
        }
    }
    div box {
        list Inner (key="tag") {
            - {
                string tag = "i"
            }
        }
        enum kind (vocabulary="/cat/Kinds") = "A"
        tags inner (vocabulary="/cat/box/Inner") = ""
    }
}
"##;

const PART: &str = r#"tab host {
    mount cat (source="cat.os/cat/box", lazy=false, mutable=true) { }
}
"#;

const WHOLE: &str = r#"tab host {
    mount cat (source="cat.os/cat", lazy=false, mutable=true) { }
}
"#;

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str, host: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_mounted_vocabulary_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("cat.os"), CATALOGUE).unwrap();
    std::fs::write(root.join("host.os"), host).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let documents = DocumentRoot::new(&root).unwrap();
    (Sandbox(root), documents)
}

fn records(nodes: &[OverseerNode], address: &str) -> Option<serde_json::Value> {
    let node = overseer::addressing::find(nodes, address)?;
    match node.parameters.get("_mount_vocabularies")? {
        OverseerValue::String(json) => serde_json::from_str(json).ok(),
        _ => None,
    }
}

#[test]
fn a_mounted_part_carries_the_records_of_a_vocabulary_list_outside_it() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("part", PART);
    let host = documents.open("host.os").expect("open");
    assert_eq!(
        records(&host, "host/cat/box"),
        Some(serde_json::json!({
            "cat/Kinds": [
                { "key": "A", "name": "Alpha", "color": "#22c55e" },
                { "key": "B", "name": "Beta", "color": "#888888" },
            ]
        }))
    );
}

#[test]
fn a_mount_of_the_whole_tab_carries_no_records() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("whole", WHOLE);
    let host = documents.open("host.os").expect("open");
    assert_eq!(records(&host, "host/cat/cat"), None);
}

#[test]
fn a_write_to_the_mounted_part_keeps_the_records() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("write", PART);
    documents.open("host.os").expect("open");
    documents
        .set_at("host.os", "host/cat/box/kind", OverseerValue::String("B".into()))
        .expect("set");
    let host = documents.open("host.os").expect("open");
    assert_eq!(records(&host, "host/cat/box").and_then(|r| r["cat/Kinds"].as_array().map(|a| a.len())), Some(2));
}
