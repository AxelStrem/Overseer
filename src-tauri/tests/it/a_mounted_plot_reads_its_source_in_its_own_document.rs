//! A plot a mount brought in reads its `source=` and its lambdas in the file it comes from.
//!
//! A chart's bars are worked out after the formulas, and were worked out in the host: a
//! catalogue's `source=$(/cat/Kinds)` was looked for at the host's top, and a mount bringing in
//! only part of the catalogue drew its charts empty while its formulas read the same list fine.

use crate::common::serial;
use overseer::server::DocumentRoot;
use overseer::types::*;

const CATALOGUE: &str = r##"tab cat {
    div (hidden=true) {
        div Kind {
            string tag = ""
            string name = ""
            string color = ""
        }
    }
    list Kinds (entry=<Kind>, key="tag") {
        - {
            - tag = "A"
            - name = "Alpha"
            - color = "#22c55e"
        }
    }
    list Things (key="n") {
        - {
            string n = "x"
            string kind = "A"
        }
        - {
            string n = "y"
            string kind = "A"
        }
    }
    div box {
        int kinds = $(/cat/Kinds.count())
        chart named (kind="bar") {
            plot p (source=$(/cat/Kinds), label=$(|k| k/name), amount=1)
        }
        chart counted (kind="bar") {
            plot p (source=$(/cat/Kinds), label=$(|k| k/name), amount=$(|k| /cat/Things.filter(|t| t/kind == k/tag).count()), color=$(|k| k/color))
        }
        chart said (kind="bar") {
            plot p (source="/cat/Kinds", label=$(|k| k/name), amount=1)
        }
    }
}
"##;

const PART: &str = r#"tab host {
    tab Cat {
        mount cat (source="cat.os/cat/box", lazy=false, mutable=true) { }
    }
}
"#;

const WHOLE: &str = r#"tab host {
    tab Cat {
        mount cat (source="cat.os/cat", lazy=false, mutable=true) { }
    }
}
"#;

struct Sandbox(std::path::PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sandbox(tag: &str, host: &str) -> (Sandbox, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_mounted_plot_{}_{}", tag, std::process::id()));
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

fn bars(nodes: &[OverseerNode], address: &str) -> Option<serde_json::Value> {
    let plot = overseer::addressing::find(nodes, address)?;
    match plot.parameters.get("_computed_bars")? {
        OverseerValue::String(json) => serde_json::from_str(json).ok(),
        _ => None,
    }
}

fn one_bar(label: &str, amount: f64) -> serde_json::Value {
    serde_json::json!([{ "amount": amount, "label": label }])
}

#[test]
fn a_plot_in_a_mounted_part_reads_a_list_outside_it_from_its_own_files_top() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("part", PART);
    let host = documents.open("host.os").expect("open");
    assert_eq!(bars(&host, "host/Cat/cat/box/named/p"), Some(one_bar("Alpha", 1.0)));
    assert_eq!(bars(&host, "host/Cat/cat/box/said/p"), Some(one_bar("Alpha", 1.0)));
}

#[test]
fn a_mounted_plots_lambdas_read_its_own_files_lists() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("lambdas", PART);
    let host = documents.open("host.os").expect("open");
    assert_eq!(
        bars(&host, "host/Cat/cat/box/counted/p"),
        Some(serde_json::json!([{ "amount": 2.0, "color": "#22c55e", "label": "Alpha" }]))
    );
}

#[test]
fn a_plot_in_a_whole_mounted_tab_draws_as_in_its_own_file() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("whole", WHOLE);
    let cat = documents.open("cat.os").expect("open");
    let host = documents.open("host.os").expect("open");
    for chart in ["named", "counted", "said"] {
        let own = bars(&cat, &format!("cat/box/{chart}/p"));
        assert!(own.is_some(), "{chart} draws in its own file");
        assert_eq!(bars(&host, &format!("host/Cat/cat/cat/box/{chart}/p")), own, "{chart}");
    }
}

#[test]
fn a_write_to_the_mounted_list_reaches_the_bars_in_the_host() {
    let _serial = serial();
    let (_sandbox, documents) = sandbox("write", WHOLE);
    documents.open("host.os").expect("open");
    documents
        .set_at("host.os", "host/Cat/cat/cat/Kinds/[A]/name", OverseerValue::String("Beta".into()))
        .expect("set");
    let host = documents.open("host.os").expect("open");
    assert_eq!(bars(&host, "host/Cat/cat/cat/box/named/p"), Some(one_bar("Beta", 1.0)));
}
