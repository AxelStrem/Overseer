//! An action's `template=` can name a node other than the list's own template - the draft a form
//! fills in. What it makes is an entry of the list all the same: the file writes `- { ... }`,
//! which reads back as one made from the list's template.
//!
//! The entry was a copy of the draft, under the draft's name and type until the document was
//! opened again. And in a list another file gives, where an entry writes only what differs from
//! its template, the draft's values counted as its template's: adding a food to the food catalog
//! answered success and wrote no food.

use crate::common::serialised;
use overseer::app_api;
use overseer::types::*;
use std::path::PathBuf;

const BASE: &str = r#"tab shop (label="Shop", mutable=true) {
    div (hidden=true) {
        div Grade {
            int points = 0
            string letter = $(points > 5 ? "A" : "B")
        }

        div Food {
            string handle = ""
            int grams = 100
            div per_100g {
                float fat = 1
                float sugar = 2
            }
            <Grade> quality {
                - points = $(../grams / 10)
            }
            list Tags (entry="string") { }
        }
    }

    <Food> draft {
        - handle = "new"
        div per_100g {
            - sugar = 7
        }
    }

    list Foods (entry=<Food>, key="handle") { }

    button add {
        on click {
            append (list="../Foods", template="<draft>")
        }
    }
    button add_named {
        on click {
            prepend (list="../Foods", template="<draft>") {
                - handle = "named"
            }
        }
    }
    button ensure {
        on click {
            ensure_in_list (list="../Foods", key-field="handle", key-value="ensured", template="<draft>")
        }
    }
    button plain {
        on click {
            append (list="../Foods") {
                - handle = "plain"
            }
        }
    }
}
"#;

const MADE: &str = "<base.os/shop> shop {\n}\n";

struct Page {
    root: PathBuf,
    file: PathBuf,
    held: Vec<OverseerNode>,
}

impl Page {
    fn open(tag: &str, document: &str) -> Page {
        let root = std::env::temp_dir().join(format!("overseer_othertemplate_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("base.os"), BASE).unwrap();
        let file = root.join(document);
        if document != "base.os" {
            std::fs::write(&file, MADE).unwrap();
        }
        app_api::forget_dependencies();
        overseer::viewstate::forget_all();
        let mut page = Page { root, file, held: Vec::new() };
        page.held = page.fresh();
        page
    }

    fn beside<T>(&self, body: impl FnOnce() -> T) -> T {
        overseer::docmgr::manager::DocumentManager::with_document_file(Some(self.file.clone()), body)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap()
    }

    fn fresh(&self) -> Vec<OverseerNode> {
        app_api::forget_baseline();
        self.beside(|| app_api::load_document(self.text()).expect("open"))
    }

    fn press(&mut self, button: &str) {
        let at = overseer::addressing::name_path(&self.held, &format!("shop/{}", button)).expect("the button");
        let path = self.file.to_string_lossy().into_owned();
        let answer = self
            .beside(|| app_api::run_event_at(&path, "d.os", at, "click".into(), "s", vec![], vec![]))
            .expect("the press");
        match (answer.changes, answer.nodes) {
            (Some(changes), _) => overseer::delta::apply(&mut self.held, changes),
            (None, Some(nodes)) => self.held = nodes,
            (None, None) => panic!("an answer with neither changes nor a document"),
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Every node of the list, by its type and name and what it holds.
fn foods(nodes: &[OverseerNode]) -> Vec<String> {
    fn below(node: &OverseerNode, trail: &str, out: &mut Vec<String>) {
        let at = format!("{}/{}", trail, node.name);
        let value = node.parameters.get("_computed_value").or_else(|| node.parameters.get("value"));
        out.push(format!("{} {} {:?}", at, node.node_type, value));
        for child in &node.children {
            below(child, &at, out);
        }
    }
    let mut out = Vec::new();
    let list = overseer::addressing::find(nodes, "shop/Foods").expect("the list");
    list.children.iter().for_each(|entry| below(entry, "", &mut out));
    out
}

#[test]
fn an_entry_made_from_a_draft_reaches_a_list_another_file_gives() {
    serialised(|| {
        let mut page = Page::open("base", "made.os");
        page.press("add");
        assert_eq!(
            page.text(),
            r#"<base.os/shop> shop {
    - Foods {
        - {
            - handle = "new"
            div per_100g {
                - sugar = 7
            }
        }
    }
}
"#
        );
    });
}

#[test]
fn what_a_press_makes_from_a_draft_is_what_a_fresh_open_reads() {
    serialised(|| {
        for document in ["made.os", "base.os"] {
            let mut page = Page::open("agrees", document);
            for button in ["add", "add_named", "ensure"] {
                page.press(button);
                let (held, fresh) = (foods(&page.held), foods(&page.fresh()));
                assert_eq!(held, fresh, "{} after {}", document, button);
            }
            let handles = |key: &str| {
                let at = format!("shop/Foods/[{}]/per_100g/sugar", key);
                overseer::addressing::find(&page.held, &at).and_then(|n| n.parameters.get("value")).cloned()
            };
            for key in ["new", "named", "ensured"] {
                assert_eq!(handles(key), Some(OverseerValue::Float(7.0)), "{} in {}", key, document);
            }
        }
    });
}

/// The template a base's list makes entries from is read as its file is written, an instance
/// inside it still to be made. A meal logged on the food tracker showed no grade.
#[test]
fn an_instance_inside_a_new_entrys_template_is_made_with_it() {
    serialised(|| {
        let mut page = Page::open("inside", "made.os");
        page.press("plain");
        let letter = overseer::addressing::find(&page.held, "shop/Foods/[plain]/quality/letter");
        assert_eq!(
            letter.and_then(|n| n.parameters.get("_computed_value")),
            Some(&OverseerValue::String("A".into()))
        );
        assert_eq!(foods(&page.held), foods(&page.fresh()));
        assert_eq!(
            page.text(),
            "<base.os/shop> shop {\n    - Foods {\n        - {\n            - handle = \"plain\"\n        }\n    }\n}\n"
        );
    });
}
