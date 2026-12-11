//! `GET /v1/search` answers with the entries of a list that hold a text, the closest first, so a
//! client looking one food up in a large catalogue is sent that food and not the catalogue.
//!
//! Every word is looked for, case aside, in the key and the text fields, or in the fields `by`
//! names; each entry found comes as `/v1/node` would give it, at the address it reads back at.

use crate::common::serial;
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::OverseerValue;
use std::path::PathBuf;

const FOODS: &str = r#"tab food_catalog (label="Foods") {
    div (hidden=true) {
        div Food {
            string handle = "unnamed"
            string name = ""
            tags labels = ""
            div per_100g {
                float calories = 0
            }
            text notes = ""
            button eat {
                on click {
                    set (path="../notes") = "eaten"
                }
            }
        }
    }
    string title = "Foods"
    list Catalog (entry=<Food>, key="handle") {
        - {
            - handle = "roast_chicken"
            - name = "Roast Chicken"
            - labels = "meat"
            div per_100g {
                - calories = 190
            }
        }
        - {
            - handle = "chicken_wrap"
            - name = "Chicken Wrap"
            - labels = "meat"
            - notes = "from the corner shop"
        }
        - {
            - handle = "wrap"
            - name = "Wrap"
            - labels = "vegan"
        }
        - {
            - handle = "apple"
            - name = "Apple"
            - labels = "vegan, fruit"
            div per_100g {
                - calories = 52
            }
        }
    }
    list Plain (entry=<Food>) {
        - {
            - name = "Pear"
        }
        - {
            - name = "Peach"
        }
    }
}
"#;

fn root(test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("overseer_search_{}_{}", std::process::id(), test));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("foods.os"), FOODS).unwrap();
    root
}

fn keys(service: &DocumentRoot, text: &str, by: Option<&str>, limit: Option<usize>) -> Vec<String> {
    let found = service.search("foods.os", "food_catalog/Catalog", text, by, limit).expect("searched");
    found.entries.into_iter().map(|e| e.key.unwrap_or_default()).collect()
}

#[test]
fn every_word_is_found_in_any_order_case_aside() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("words")).unwrap();
    assert_eq!(keys(&service, "wrap CHICKEN", None, None), vec!["chicken_wrap"]);
    assert_eq!(keys(&service, "chick", None, None), vec!["chicken_wrap", "roast_chicken"]);
    assert!(keys(&service, "banana", None, None).is_empty());
}

#[test]
fn the_closest_match_comes_first_and_ties_keep_the_lists_order() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("ranked")).unwrap();
    // "wrap" is one entry's key and name exactly, starts another's name at a word, and nothing else.
    assert_eq!(keys(&service, "wrap", None, None), vec!["wrap", "chicken_wrap"]);
    // A field starting with the text comes before one holding it at a later word.
    assert_eq!(keys(&service, "chicken", None, None), vec!["chicken_wrap", "roast_chicken"]);
}

#[test]
fn the_key_and_every_text_field_are_searched_but_not_numbers_or_buttons() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("fields")).unwrap();
    assert_eq!(keys(&service, "roast_chicken", None, None), vec!["roast_chicken"]);
    assert_eq!(keys(&service, "fruit", None, None), vec!["apple"]);
    assert_eq!(keys(&service, "corner shop", None, None), vec!["chicken_wrap"]);
    assert!(keys(&service, "190", None, None).is_empty());
    assert!(keys(&service, "eaten", None, None).is_empty());
}

#[test]
fn by_names_the_fields_looked_in_and_a_div_named_is_searched_through() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("by")).unwrap();
    assert_eq!(keys(&service, "vegan", Some("labels"), None), vec!["wrap", "apple"]);
    assert!(keys(&service, "vegan", Some("name, handle"), None).is_empty());
    assert_eq!(keys(&service, "52", Some("per_100g"), None), vec!["apple"]);
}

#[test]
fn a_limit_shortens_the_answer_and_the_total_counts_every_match() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("limit")).unwrap();
    let found = service.search("foods.os", "food_catalog/Catalog", "a", None, Some(1)).unwrap();
    assert_eq!(found.entries.len(), 1);
    assert_eq!(found.total, 4);
    let found = service.search("foods.os", "food_catalog/Catalog", "a", None, Some(100_000)).unwrap();
    assert_eq!(found.entries.len(), 4);
}

#[test]
fn an_entry_found_is_what_reading_its_address_gives() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("node")).unwrap();
    let found = service.search("foods.os", "food_catalog/Catalog", "apple", None, None).unwrap();
    assert_eq!(found.address, "food_catalog/Catalog");
    let entry = &found.entries[0];
    assert_eq!(entry.address, "food_catalog/Catalog/[apple]");
    let read = service.read_at("foods.os", &entry.address).unwrap();
    assert_eq!(entry.child_addresses, read.child_addresses);
    let calories = service.read_at("foods.os", "food_catalog/Catalog/[apple]/per_100g/calories").unwrap();
    assert_eq!(calories.node.parameters.get("value"), Some(&OverseerValue::Float(52.0)));
    assert!(serde_json::to_string(&entry.node).unwrap().contains("52"));

    let plain = service.search("foods.os", "food_catalog/Plain", "peach", None, None).unwrap();
    let listed = service.read_at("foods.os", "food_catalog/Plain").unwrap().child_addresses;
    assert_eq!(plain.entries[0].key, None);
    assert_eq!(plain.entries[0].address, listed[1]);
}

#[test]
fn what_is_not_a_list_or_not_there_or_says_nothing_is_refused() {
    let _serial = serial();
    let service = DocumentRoot::new(&root("refused")).unwrap();
    assert!(matches!(service.search("foods.os", "food_catalog/title", "foods", None, None), Err(RequestError::Rejected(_))));
    assert!(matches!(service.search("foods.os", "food_catalog/Nothing", "foods", None, None), Err(RequestError::NotFound(_))));
    assert!(matches!(service.search("foods.os", "food_catalog/Catalog", "   ", None, None), Err(RequestError::Rejected(_))));
    assert!(service.search("absent.os", "food_catalog/Catalog", "apple", None, None).is_err());
}
