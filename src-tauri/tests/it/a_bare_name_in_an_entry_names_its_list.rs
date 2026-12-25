//! `- intake` alone in an entry's block names the list its template gives, though the parser reads
//! it as it reads `- milk` in a list of plain values. Taken for a value, it landed on the template's
//! unnamed div, and an append into the list was lost or written inside `div = "intake" { ... }`.
//! The writer does not leave such a line itself: a list emptied is written `- intake { }`.

use crate::common::serialised;
use overseer::server::DocumentRoot;
use overseer::types::*;
use std::path::PathBuf;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Sandbox {
    fn new(tag: &str, text: &str) -> (Sandbox, DocumentRoot) {
        let root = std::env::temp_dir().join(format!("overseer_bare_name_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("d.os"), text).unwrap();
        overseer::app_api::forget_baseline();
        overseer::app_api::forget_dependencies();
        overseer::viewstate::forget_all();
        let documents = DocumentRoot::new(&root).unwrap();
        (Sandbox(root), documents)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.0.join("d.os")).unwrap()
    }
}

const DAY: &str = "t/Days/2026-12-11";

/// A document whose day writes `lines`, its list `wrapped` in so many unnamed divs of the template.
fn document(days: &str, wrapped: usize, lines: &str) -> String {
    let list = format!("{}list intake (entry=<Rec>){}", "div { ".repeat(wrapped), " }".repeat(wrapped));
    format!(
        r#"tab t (mutable=true) {{
    <div> Rec {{
        string name = ""
    }}
    <div> Day {{
        int n = 0
        int m = 0
        {list}
        button passing {{
            on click {{
                append (list="../intake") {{
                    - name = "gone"
                }}
                remove (path="../intake/Rec__1")
            }}
        }}
    }}
    {days} Days (entry=<Day>) {{
        - 2026-12-11 {{
{lines}
        }}
    }}
}}
"#
    )
}

fn append(documents: &DocumentRoot, name: &str) {
    let fields = [("name".to_string(), OverseerValue::String(name.to_string()))].into_iter().collect();
    documents.append_at("d.os", &format!("{}/intake", DAY), &fields).expect("the append");
}

const ONE_ENTRY: &str = r#"            - intake {
                - {
                    - name = "y"
                }
            }"#;

/// In a calendar and a list, with the list in no unnamed div of the template, in one and in two.
fn everywhere(check: impl Fn(&str, usize)) {
    serialised(|| {
        for days in ["calendar", "list"] {
            for wrapped in 0..3 {
                check(days, wrapped);
            }
        }
    });
}

#[test]
fn an_append_opens_the_bare_line_up() {
    everywhere(|days, wrapped| {
        let (sandbox, documents) = Sandbox::new("append", &document(days, wrapped, "            - n = 1\n            - intake\n            - m = 3"));
        append(&documents, "y");
        let expected = document(days, wrapped, &format!("            - n = 1\n{}\n            - m = 3", ONE_ENTRY));
        assert_eq!(sandbox.text(), expected);

        let nodes = overseer::app_api::load_document(sandbox.text()).expect("the file reads back");
        let list = overseer::addressing::find(&nodes, &format!("{}/intake", DAY)).expect("the list");
        assert_eq!(list.children.len(), 1);
    });
}

#[test]
fn a_value_set_on_a_field_named_alone_is_written_on_its_line() {
    everywhere(|days, wrapped| {
        let (sandbox, documents) = Sandbox::new("set", &document(days, wrapped, "            - n // how many\n            - m = 3"));
        documents.set_at("d.os", &format!("{}/n", DAY), OverseerValue::Integer(5)).expect("the write");
        assert_eq!(sandbox.text(), document(days, wrapped, "            - n = 5 // how many\n            - m = 3"));
    });
}

#[test]
fn a_value_that_names_nothing_stays_as_it_was_written() {
    everywhere(|days, wrapped| {
        for stray in ["- \"intake\"", "- \"stray\"", "- stray"] {
            let (sandbox, documents) = Sandbox::new("stray", &document(days, wrapped, &format!("            {}", stray)));
            append(&documents, "y");
            let block = match days {
                "calendar" => ONE_ENTRY.to_string(),
                _ => ONE_ENTRY.replace("- intake", "list intake"),
            };
            assert_eq!(sandbox.text(), document(days, wrapped, &format!("{}\n            {}", block, stray)));
        }
    });
}

#[test]
fn a_bare_line_beside_the_lists_own_block_takes_nothing_from_it() {
    everywhere(|days, wrapped| {
        let lines = "            - intake { }\n            - intake";
        let (sandbox, documents) = Sandbox::new("beside", &document(days, wrapped, lines));
        append(&documents, "y");
        assert_eq!(sandbox.text(), document(days, wrapped, &format!("{}\n            - intake", ONE_ENTRY)));
    });
}

#[test]
fn a_press_that_empties_the_list_leaves_a_line_that_names_it() {
    everywhere(|days, wrapped| {
        let (sandbox, documents) = Sandbox::new("press", &document(days, wrapped, "            - n = 1"));
        documents.run_event("d.os", &format!("{}/passing", DAY), "click").expect("the press");
        let line = if days == "calendar" { "- intake { }" } else { "list intake" };
        assert_eq!(sandbox.text(), document(days, wrapped, &format!("            - n = 1\n            {}", line)));

        append(&documents, "y");
        let block = if days == "calendar" { ONE_ENTRY.to_string() } else { ONE_ENTRY.replace("- intake", "list intake") };
        assert_eq!(sandbox.text(), document(days, wrapped, &format!("            - n = 1\n{}", block)));
    });
}

#[test]
fn a_bare_line_is_given_back_as_it_was_read() {
    everywhere(|days, wrapped| {
        let text = document(days, wrapped, "            - n\n            - intake  // nothing yet");
        let nodes = overseer::app_api::load_document(text.clone()).expect("open");
        assert_eq!(overseer::file_ops::FileOperations::serialize_nodes(&nodes).expect("save"), text);
    });
}
