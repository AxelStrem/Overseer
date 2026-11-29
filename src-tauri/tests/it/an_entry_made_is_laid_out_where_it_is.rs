//! A followed change lays out what it made, where it was made, and nothing else.
//!
//! Layout alternates down the hierarchy - a vertical container lays its children out across, and
//! a horizontal one down - and every container and field holds what it came to. After a change,
//! the only nodes without it are the entries just made and the ones a window just brought into
//! view, so only those are laid out, from the layout of the container above them. Each case ends
//! with every node's layout as a fresh open of the file has it.

use crate::common::serialised;
use overseer::app_api;
use overseer::resolver::times_worked_out_whole;
use overseer::types::*;

const DOCUMENT: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Card (alignment="center") {
            context tone {
                string shade = "light"
            }
            string title = ""
            div {
                int size = 1
                string note = $(title + " " + size)
                div (layout="opposite") {
                    bool done = false
                }
            }
        }
    }

    div (layout="vertical") {
        div {
            list cards (entry=<Card>, key="title", layout="horizontal") {
                - {
                    - title = "a"
                }
            }
            int count = $(cards.count())
        }
        list recent (entry=<Card>, key="title", window=1) {
            - {
                - title = "x"
            }
            - {
                - title = "y"
            }
        }
    }

    button add (label="add") {
        on click {
            append (list="/t/cards") {
                - title = $("n" + (/t/cards.count() + 1))
            }
        }
    }
}
"#;

fn opened(tag: &str) -> (String, Vec<OverseerNode>) {
    let root = std::env::temp_dir().join(format!("overseer_laid_out_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, DOCUMENT).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    let nodes = app_api::load_document(DOCUMENT.to_string()).expect("open");
    (file.to_string_lossy().to_string(), nodes)
}

fn take(page: &mut Vec<OverseerNode>, answer: app_api::ResolvedUpdate) {
    if let Some(whole) = answer.nodes {
        *page = whole;
        return;
    }
    overseer::delta::apply(page, answer.changes.expect("an answer describes something"));
}

fn name_path(page: &[OverseerNode], address: &str) -> Vec<String> {
    overseer::addressing::name_path(page, address).unwrap_or_else(|| panic!("nothing at {}", address))
}

fn press(path: &str, page: &mut Vec<OverseerNode>, address: &str) {
    let button = name_path(page, address);
    take(page, app_api::run_event_at(path, "d.os", button, "click".into(), "s", Vec::new(), Vec::new()).expect("the press"));
}

/// Every node's layout, by its place in the tree - unnamed divs have no address of their own -
/// leaving out what is under an entry out of view, which neither an open nor a change lays out.
fn layouts(nodes: &[OverseerNode]) -> Vec<String> {
    fn walk(nodes: &[OverseerNode], at: &str, out: &mut Vec<String>) {
        for (index, node) in nodes.iter().enumerate() {
            let here = format!("{}/{}:{}", at, index, node.name);
            for key in ["_effective_layout", "_label_layout", "_effective_alignment"] {
                if let Some(value) = node.parameters.get(key) {
                    out.push(format!("{}#{} = {:?}", here, key, value));
                }
            }
            if !overseer::resolver::out_of_view(node) {
                walk(&node.children, &here, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, "", &mut out);
    out
}

fn laid_out_as_a_fresh_open(path: &str, page: &[OverseerNode]) {
    app_api::forget_baseline();
    app_api::forget_dependencies();
    let fresh = app_api::load_document(std::fs::read_to_string(path).unwrap()).expect("a fresh open");
    let (held, fresh) = (layouts(page), layouts(&fresh));
    let only_held: Vec<_> = held.iter().filter(|l| !fresh.contains(l)).collect();
    let only_fresh: Vec<_> = fresh.iter().filter(|l| !held.contains(l)).collect();
    assert!(
        only_held.is_empty() && only_fresh.is_empty(),
        "the page and a fresh open lay out differently:\nheld only: {:#?}\nfresh only: {:#?}",
        only_held,
        only_fresh
    );
}

#[test]
fn an_entry_appended_is_laid_out_as_an_open_lays_it_out() {
    serialised(|| {
        let (path, mut page) = opened("append");
        let whole = times_worked_out_whole();
        press(&path, &mut page, "t/add");
        press(&path, &mut page, "t/add");
        assert_eq!(times_worked_out_whole(), whole, "worked out whole");
        let made = overseer::addressing::find(&page, "t/cards/[n3]/done").expect("the entry made");
        assert_eq!(
            made.parameters.get("_label_layout"),
            Some(&OverseerValue::String("horizontal".into())),
            "a field in a horizontal row of a vertical entry of a horizontal list"
        );
        laid_out_as_a_fresh_open(&path, &page);
    });
}

#[test]
fn an_entry_brought_into_view_is_laid_out_as_an_open_lays_it_out() {
    serialised(|| {
        let (path, mut page) = opened("window");
        let first = name_path(&page, "t/recent/[x]");
        take(&mut page, app_api::remove_entry_at(&path, "d.os", first, "s").unwrap());
        assert!(overseer::addressing::find(&page, "t/recent/[y]/size").is_some(), "brought into view");
        laid_out_as_a_fresh_open(&path, &page);
    });
}

#[test]
fn a_change_of_value_leaves_every_layout_as_it_was() {
    serialised(|| {
        let (path, mut page) = opened("value");
        let before = layouts(&page);
        let w: app_api::ValueWrite = serde_json::from_value(serde_json::json!({
            "node_path": name_path(&page, "t/cards/[a]/size"),
            "value": OverseerValue::Integer(3),
        }))
        .unwrap();
        take(&mut page, app_api::write_values_at(&path, "d.os", vec![w], "s").expect("the write"));
        assert_eq!(layouts(&page), before);
        laid_out_as_a_fresh_open(&path, &page);
    });
}
