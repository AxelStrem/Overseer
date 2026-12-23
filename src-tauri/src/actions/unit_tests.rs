//! Tests of what only the actions themselves can reach.

use super::*;

mod tests {
    use super::*;
    use crate::parser::parse_document;
    use crate::resolver::resolve_document;

    #[test]
    fn test_mount_load_same_document_path() {
        let input = r#"
        div Root {
            div Target { string v = "hello" }
            mount M (source="/Root/Target") { }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        // Initial resolve populates mount defaults
        resolve_document(&mut nodes);
        // Fire implicit load on mount M
        let path = vec!["Root".to_string(), "M".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "load");
        assert!(res.is_ok());
        // Verify mount now has embedded Target and status loaded
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let m = root.children.iter().find(|c| c.name == "M").unwrap();
        assert_eq!(m.node_type, "mount");
        assert_eq!(
            m.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("loaded".to_string()))
        );
        assert_eq!(m.children.len(), 1);
        let embedded = &m.children[0];
        assert_eq!(embedded.name, "Target");
        let v = embedded.children.iter().find(|c| c.name == "v").unwrap();
        assert_eq!(
            v.parameters.get("value"),
            Some(&OverseerValue::String("hello".to_string()))
        );
    }

    #[test]
    fn test_mount_load_and_unload_external_file() {
        // Create a temporary external .os file with a simple structure
        let temp_dir = std::env::temp_dir();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file_path = temp_dir.join(format!("overseer_mount_test_{}.os", ts));
        let file_path_str = file_path.to_string_lossy().to_string();
        let ext_content = r#"
div Ext {
  div Data { string v = "hi" }
}
"#;
        std::fs::write(&file_path, ext_content).expect("write temp file");

        // Mount pointing to external file path + internal path
        let source_str = format!("{}/Ext/Data", file_path_str);
        let doc = format!("div Root {{ mount M (source=\"{}\") {{ }} }}", source_str);
        let mut nodes = parse_document(&doc).unwrap().1;
        resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "M".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "load");
        assert!(res.is_ok());
        // Verify loaded
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let m = root.children.iter().find(|c| c.name == "M").unwrap();
        assert_eq!(
            m.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("loaded".to_string()))
        );
        assert_eq!(m.children.len(), 1);
        assert_eq!(m.children[0].name, "Data");
        let v = m.children[0]
            .children
            .iter()
            .find(|c| c.name == "v")
            .unwrap();
        assert_eq!(
            v.parameters.get("value"),
            Some(&OverseerValue::String("hi".to_string()))
        );

        // Now unload
        let res2 = ActionExecutor::execute_event(&mut nodes, &path, "unload");
        assert!(res2.is_ok());
        let root2 = nodes.iter().find(|n| n.name == "Root").unwrap();
        let m2 = root2.children.iter().find(|c| c.name == "M").unwrap();
        assert_eq!(
            m2.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("unloaded".to_string()))
        );
        assert!(m2.children.is_empty());

        // Cleanup
        let _ = std::fs::remove_file(&file_path);
    }

    #[test]
    fn test_mount_load_missing_file_sets_error_status() {
        // Point to a non-existent file; expect _mount_status = error and _mount_error populated
        let bogus = format!(
            "{}\\\\no_such_dir\\\\no_such_file_{}.os",
            std::env::temp_dir().to_string_lossy(),
            123456789
        );
        let source_str = format!("{}/Ext", bogus);
        let doc = format!("div Root {{ mount M (source=\"{}\") {{ }} }}", source_str);
        let mut nodes = parse_document(&doc).unwrap().1;
        resolve_document(&mut nodes);
        let res =
            ActionExecutor::execute_event(&mut nodes, &["Root".into(), "M".into()], "load");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let m = root.children.iter().find(|c| c.name == "M").unwrap();
        assert_eq!(
            m.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("error".to_string()))
        );
        let err = m.parameters.get(marks::MOUNT_ERROR);
        assert!(
            matches!(err, Some(OverseerValue::String(s)) if s.contains("Failed to read mount file"))
        );
    }

    #[test]
    fn test_mount_load_bad_internal_path_sets_error_status() {
        // Create valid temp file but request a bad internal path
        let file_path = std::env::temp_dir().join("overseer_mount_tmp_ok.os");
        let content = "div A { div B { } }";
        std::fs::write(&file_path, content).unwrap();
        let source_str = format!("{}/A/NOPE", file_path.to_string_lossy());
        let doc = format!("div Root {{ mount M (source=\"{}\") {{ }} }}", source_str);
        let mut nodes = parse_document(&doc).unwrap().1;
        resolve_document(&mut nodes);
        let res =
            ActionExecutor::execute_event(&mut nodes, &["Root".into(), "M".into()], "load");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let m = root.children.iter().find(|c| c.name == "M").unwrap();
        assert_eq!(
            m.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("error".to_string()))
        );
        let err = m.parameters.get(marks::MOUNT_ERROR);
        assert!(
            matches!(err, Some(OverseerValue::String(s)) if s.contains("path not found: A/NOPE"))
        );
        let _ = std::fs::remove_file(&file_path);
    }

    #[test]
    fn test_toggle_under_transparent_wrapper_persists() {
        // Template with a transparent unnamed div containing a bool field; list of instances and a button to toggle.
        let script = r#"
        div R {
            div Item { div { bool flag = false } }
            list L (entry=<Item>) { - { } }
            button B { on click { toggle(path="/R/L/Item/flag") } }
        }
        "#;
        let mut nodes = parse_document(script).unwrap().1;
        resolve_document(&mut nodes);
        // Fire click on B -> should toggle the first item's flag to true and persist as explicit override
        let path_btn = vec!["R".into(), "B".into()];
        let res = ActionExecutor::execute_event(&mut nodes, &path_btn, "click");
        assert!(res.is_ok());
        // Verify now true and marked as override
        // Find node (transparency-aware and tolerant of instance suffixes like Item__1)
        fn find<'a>(nodes: &'a [OverseerNode], path: &[&str]) -> Option<&'a OverseerNode> {
            fn eff_name(n: &OverseerNode) -> &str {
                if !n.name.is_empty() {
                    &n.name
                } else {
                    &n.node_type
                }
            }
            fn matches_base(effective: &str, base: &str) -> bool {
                effective == base || effective.starts_with(&format!("{}__", base))
            }
            fn find_from<'a>(node: &'a OverseerNode, segs: &[&str]) -> Option<&'a OverseerNode> {
                if segs.is_empty() {
                    return Some(node);
                }
                let base = segs[0];
                // Try direct children with base-name matching
                for ch in &node.children {
                    if matches_base(eff_name(ch), base) {
                        return find_from(ch, &segs[1..]);
                    }
                }
                // Traverse through transparent wrappers without consuming the segment
                for ch in &node.children {
                    if ch.is_hierarchy_transparent {
                        if let Some(found) = find_from(ch, segs) {
                            return Some(found);
                        }
                    }
                }
                None
            }
            if path.is_empty() {
                return None;
            }
            // Start from roots
            for n in nodes {
                if matches_base(eff_name(n), path[0]) {
                    if let Some(found) = find_from(n, &path[1..]) {
                        return Some(found);
                    }
                }
            }
            None
        }
        let flag = find(&nodes, &["R", "L", "Item", "flag"]).unwrap();
        assert_eq!(
            flag.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );
        assert_eq!(
            flag.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
            Some(&OverseerValue::Boolean(true))
        );
        // Round-trip through serialization + parse + resolve and ensure value stays true
        let ser = crate::file_ops::FileOperations::serialize_nodes(&nodes).unwrap();
        let (_rem, mut n3) = parse_document(&ser).unwrap();
        resolve_document(&mut n3);
        let flag2 = find(&n3, &["R", "L", "Item", "flag"]).unwrap();
        assert_eq!(
            flag2.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );
    }
    #[test]
    fn test_inc_action_on_click() {
        let input = r#"
        div Root {
            int counter = 1
            button Increment {
                on click { inc(path="../counter", by=2) }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);

        let path = vec!["Root".to_string(), "Increment".to_string()];

        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());

        // Verify counter incremented to 3
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let counter = root.children.iter().find(|c| c.name == "counter").unwrap();
        assert_eq!(
            counter.parameters.get("value"),
            Some(&OverseerValue::Integer(3))
        );
    }

    #[test]
    fn test_toggle_action() {
        let input = r#"
        div Root {
            bool done = false
            button Toggle {
                on click { toggle(path="../done") }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Toggle".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let done = root.children.iter().find(|c| c.name == "done").unwrap();
        assert_eq!(
            done.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );
    }

    #[test]
    fn test_ensure_in_list_creates_item() {
        let input = r#"
        div Root {
            div Task {
                string id = ""
                string title = ""
            }
            list Tasks (entry=<Task>, key="id") {
            }
            button Add {
                on click { ensure_in_list(list="/Root/Tasks", key-field="id", key-value="a1", template="<Task>") }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Add".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        // Verify a child exists with id == "a1"
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        assert_eq!(list.node_type, "list");
        assert!(list
            .children
            .iter()
            .any(|it| it.children.iter().any(|f| f.name == "id"
                && f.parameters.get("value") == Some(&OverseerValue::String("a1".to_string())))));
    }

    #[test]
    fn test_ensure_in_list_with_key_precision_day() {
        // Ensure that two timestamps on the same day are treated equal when key-precision="day"
        let input = r#"
    div Record (hidden=true) {
            timestamp date = "2024-08-12T10:53:02+00:00"
        }
        list History (entry=<Record>, key="date", key-precision="day") {}
        div Owner {
            on mount { ensure_in_list(list="/History", key-field="date", key-value="2024-08-12", template="<Record>") }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        // Execute via direct helper calls (bypassing event executor)
        let owner_path: Vec<String> = vec!["Owner".to_string()];
        // Run ensure_in_list via direct call to avoid building a full runtime action executor for tests
        // Instead, simulate call by invoking ensure_in_list
        ActionExecutor::ensure_in_list(
            &mut nodes,
            &owner_path,
            "/History",
            "<Record>",
            "date",
            OverseerValue::String("2024-08-12".to_string()),
            WhereItGoes::Last,
        )
        .unwrap();
        // Now try to ensure with a timestamp on the same day; should no-op (no duplicate)
        ActionExecutor::ensure_in_list(
            &mut nodes,
            &owner_path,
            "/History",
            "<Record>",
            "date",
            OverseerValue::String("2024-08-12T23:10:00Z".to_string()),
            WhereItGoes::Last,
        )
        .unwrap();
        // Verify History has exactly 1 child
        let history = nodes.iter().find(|n| n.name == "History").unwrap();
        assert_eq!(history.children.len(), 1);
    }

    #[test]
    fn test_remove_from_list_by_key() {
        let input = r#"
        div Root {
            div Task {
                string id = ""
                string title = ""
            }
            list Tasks (entry=<Task>, key="id") {
                - Task { id = "x1" title = "Old" }
            }
            button Remove {
                on click { remove(list="/Root/Tasks", key-field="id", key-value="x1") }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Remove".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        assert!(list
            .children
            .iter()
            .all(|it| it.children.iter().all(|f| !(f.name == "id"
                && f.parameters.get("value") == Some(&OverseerValue::String("x1".to_string()))))));
    }

    #[test]
    fn test_set_in_list_updates_item_field_by_key() {
        let input = r#"
        div Root {
            div Task { string id = "" string title = "" }
            list Tasks (entry=<Task>, key="id") {
                - Task { id = "a1" title = "Old" }
                - Task { id = "b2" title = "Other" }
            }
            button UpdateA1 { on click { set_in_list(list="/Root/Tasks", key-field="id", key-value="a1", field="title", value="New Title") } }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "UpdateA1".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        let a1 = list
            .children
            .iter()
            .find(|it| {
                it.children.iter().any(|f| {
                    f.name == "id"
                        && f.parameters.get("value") == Some(&OverseerValue::String("a1".into()))
                })
            })
            .unwrap();
        let title = a1
            .children
            .iter()
            .find(|f| f.name == "title")
            .and_then(|f| f.parameters.get("value"));
        assert_eq!(title, Some(&OverseerValue::String("New Title".to_string())));
    }

    #[test]
    fn test_append_to_template_list() {
        let input = r#"
        div Root {
            div Task { string id = "" string title = "" }
            list Tasks (entry=<Task>, key="id") { }
            button Add { on click { append(list="/Root/Tasks", template="<Task>") { - id = "t1" } } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Add".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        assert_eq!(list.node_type, "list");
        assert_eq!(list.children.len(), 1);
        assert_eq!(list.children[0].node_type, "Task");
    }

    #[test]
    fn test_append_to_simple_list() {
        let input = r#"
        div Root {
            list Names (entry=string) { }
            button Add { on click { append(list="/Root/Names", value="Alice") } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Add".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Names").unwrap();
        assert_eq!(list.node_type, "list");
        assert_eq!(list.children.len(), 1);
        assert_eq!(list.children[0].node_type, "string");
        assert_eq!(
            list.children[0].parameters.get("value"),
            Some(&OverseerValue::String("Alice".to_string()))
        );
    }

    #[test]
    fn test_prepend_to_template_list() {
        let input = r#"
        div Root {
            div Task { string id = "" }
            list Tasks (entry=<Task>, key="id") {
                - Task { id = "b" }
            }
            button AddFirst { on click { prepend(list="/Root/Tasks", template="<Task>") { - id = "a" } } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "AddFirst".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        let first_id = list.children[0]
            .children
            .iter()
            .find(|f| f.name == "id")
            .and_then(|f| f.parameters.get("value"));
        assert_eq!(first_id, Some(&OverseerValue::String("a".to_string())));
    }

    #[test]
    fn test_prepend_to_simple_list() {
        let input = r#"
        div Root {
            list Names (entry=string) {
                - "Bob"
            }
            button AddFirst { on click { prepend(list="/Root/Names", value="Alice") } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "AddFirst".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Names").unwrap();
        let first = &list.children[0];
        assert_eq!(first.node_type, "string");
        assert_eq!(
            first.parameters.get("value"),
            Some(&OverseerValue::String("Alice".to_string()))
        );
    }

    #[test]
    fn test_move_within_list_by_key() {
        let input = r#"
        div Root {
            div Task { string id = "" }
            list Tasks (entry=<Task>, key="id") {
                - Task { id = "a" }
                - Task { id = "b" }
                - Task { id = "c" }
            }
            button Move { on click { move(from="/Root/Tasks", key-field="id", key-value="b", at=0) } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Move".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        let ids: Vec<String> = list
            .children
            .iter()
            .map(|it| {
                it.children
                    .iter()
                    .find(|f| f.name == "id")
                    .and_then(|f| f.parameters.get("value"))
                    .and_then(|v| {
                        if let OverseerValue::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(ids, vec!["b".to_string(), "a".to_string(), "c".to_string()]);
    }

    #[test]
    fn test_sort_list_by_number_desc() {
        let input = r#"
        div Root {
            div Task { string id = "" int priority = 0 }
            list Tasks (entry=<Task>, key="id") {
                - Task { id = "a" priority = 1 }
                - Task { id = "b" priority = 3 }
                - Task { id = "c" priority = 2 }
            }
            button Sort { on click { sort(list="/Root/Tasks", by="$(x/priority)", order="desc") } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Sort".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|c| c.name == "Tasks").unwrap();
        let ids: Vec<String> = list
            .children
            .iter()
            .map(|it| {
                it.children
                    .iter()
                    .find(|f| f.name == "id")
                    .and_then(|f| f.parameters.get("value"))
                    .and_then(|v| {
                        if let OverseerValue::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(ids, vec!["b".to_string(), "c".to_string(), "a".to_string()]);
    }


    #[test]
    fn test_inherited_background_not_persisted_after_action_and_save() {
        use crate::file_ops::FileOperations;
        // Simulate an Exercise with inherited background-color and a Done button that sets a timestamp
        let input = r#"
        div Exercise (background-color=#ffcccc) {
            div History {
                list items(entry=div) {
                    div Entry1 { string when = "2024-01-01" }
                }
            }
            timestamp last_done (format="elapsed")
            button Done { on click { set_now_ts(path="../last_done") } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        // Click Done
        let path = vec!["Exercise".to_string(), "Done".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        // Re-resolve after mutation (mimic UI loop)
        resolver::resolve_document(&mut nodes);
        // Serialize and ensure children of History do not persist inherited background-color
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // Only the parent Exercise should carry background-color param
        assert!(out.contains("div Exercise (background-color=#ffcccc)"));
        let mentions = out.matches("background-color").count();
        assert_eq!(
            mentions, 1,
            "inherited background-color must not be written on children after actions"
        );
    }





    #[test]
    fn done_button_appends_under_unnamed_wrappers_with_ordinals() {
        let input = r#"
        div Root {
            div (hidden=true) { div ExerciseRecord { int eid = 0 timestamp time = "" } }
            div (hidden=true) {
                div Exercise {
                    int id = 0
                    button done { on click { append(list="/Root/History", template="<ExerciseRecord>") { - eid = $(../id) - time = "2026-01-02T03:04:05Z" } } }
                }
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { int id = 1 }
                - { int id = 2 }
            }
            list History (entry=<ExerciseRecord>, key="time") { }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        // Click the Done button on the second Exercise instance (name is Exercise__2)
        let path = vec![
            "Root".into(),
            "Exercises".into(),
            "Exercise__2".into(),
            "done".into(),
        ];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        // Verify that one History entry was appended
        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let hist = root.children.iter().find(|c| c.name == "History").unwrap();
        assert_eq!(hist.node_type, "list");
        assert_eq!(
            hist.children.len(),
            1,
            "History should have one appended item"
        );
        // And the eid should match the clicked item's id (2)
        let item = &hist.children[0];
        let eid = item
            .children
            .iter()
            .find(|f| f.name == "eid")
            .and_then(|f| f.parameters.get("value"))
            .cloned();
        assert_eq!(eid, Some(OverseerValue::Integer(2)));
    }
}

// Additional tests for helpers
mod tests_clone_from_template {
    use super::*;
    use crate::file_ops::FileOperations;
    use crate::parser::parse_document;

    #[test]
    fn preserves_original_type_when_cloning_instance_template() {
        // Create a pseudo instance-like template with node_type "ComponentName" but _original_type "div"
        let mut t = OverseerNode {
            name: "ComponentName".into(),
            node_type: crate::types::Name::new("ComponentName"),
            parameters: Default::default(),
            ..Default::default()
        };
        t.parameters.insert(
            marks::ORIGINAL_TYPE.to_string(),
            OverseerValue::String("div".to_string()),
        );
        let cloned = ActionExecutor::clone_from_template(&t);
        assert_eq!(
            cloned.parameters.get(marks::ORIGINAL_TYPE),
            Some(&OverseerValue::String("div".to_string()))
        );
        // node_type should remain the component name for consistency with instances
        assert_eq!(cloned.node_type, "ComponentName");
    }

    #[test]
    fn append_with_overrides_serializes_as_object_not_primitive() {
        let input = r#"
        div T { int i = 10 int ii = $(2*i) }
list L (entry=<T>, key="i") { }
button B { on click { append (template="<T>", list="/L") { - i = 20 } } }
button C { on click { append (template="<T>", list="/L") { - i = 30 } } }
int x = 50
button D (label="button 3") {
    on click { append (template="<T>", list="/L") { - i = $(x) } }
}
"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolver::resolve_document(&mut nodes);
        // Click B, C, D to append three items
        assert!(ActionExecutor::execute_event(&mut nodes, &["B".into()], "click").is_ok());
        assert!(ActionExecutor::execute_event(&mut nodes, &["C".into()], "click").is_ok());
        assert!(ActionExecutor::execute_event(&mut nodes, &["D".into()], "click").is_ok());
        // Serialize and verify list entries are objects with named field overrides
        let s = FileOperations::serialize_nodes(&nodes).unwrap();
        assert!(s.contains("list L ("));
        assert!(s.contains("entry=<T>"));
        assert!(s.contains("key=\"i\""));
        // Ensure we do not emit primitive entries like "- 20"/"- 30"/"- 50"
        assert!(
            !s.contains("\n    - 20\n"),
            "Should not serialize primitive '- 20' entries.\n{}",
            s
        );
        assert!(
            !s.contains("\n    - 30\n"),
            "Should not serialize primitive '- 30' entries.\n{}",
            s
        );
        assert!(
            !s.contains("\n    - 50\n"),
            "Should not serialize primitive '- 50' entries.\n{}",
            s
        );
        // Should contain object block entries with named override lines
        // Check entries have object blocks and named overrides without relying on exact whitespace
        let dash_block_count = s.matches("\n        - {").count() + s.matches("\n    - {").count();
        assert!(
            dash_block_count >= 3,
            "Expected at least three '- {{ ... }}' blocks.\n{}",
            s
        );
        assert!(
            s.contains("- i = 20"),
            "Expected an override '- i = 20'.\n{}",
            s
        );
        assert!(
            s.contains("- i = 30"),
            "Expected an override '- i = 30'.\n{}",
            s
        );
        assert!(
            s.contains("- i = 50"),
            "Expected an override '- i = 50'.\n{}",
            s
        );
    }
}

mod tests_append_naming_and_transparency {
    use super::*;
    use crate::parser::parse_document;

    #[test]
    fn append_assigns_unique_names() {
        let input = r#"div T { int i = 10 int ii = $(2*i) }
list L (entry=<T>) { }
button B { on click { append (template="<T>", list="/L") { - i = 20 } } }
button B2 { on click { append (template="<T>", list="/L") { - i = 25 } } }
"#;
        let mut nodes = parse_document(input).unwrap().1;
        // Click B then B2
        assert!(ActionExecutor::execute_event(&mut nodes, &["B".into()], "click").is_ok());
        assert!(ActionExecutor::execute_event(&mut nodes, &["B2".into()], "click").is_ok());
        // Find list L
        let l = nodes.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(l.children.len(), 2);
        assert_eq!(l.children[0].name, "T__1");
        assert_eq!(l.children[1].name, "T__2");
        // Values should be set on their own children
        let i1 = l.children[0]
            .children
            .iter()
            .find(|c| c.name == "i")
            .unwrap();
        let i2 = l.children[1]
            .children
            .iter()
            .find(|c| c.name == "i")
            .unwrap();
        assert_eq!(
            i1.parameters.get("value"),
            Some(&OverseerValue::Integer(20))
        );
        assert_eq!(
            i2.parameters.get("value"),
            Some(&OverseerValue::Integer(25))
        );
    }

    #[test]
    fn transparent_unnamed_nodes_in_paths() {
        // Unnamed div should be transparent for path resolution when targeting L and buttons
        let input = r#"div (hidden=true) {
    div ExerciseRecord { int x = 1 }
    div ExerciseRecordSample { int y = 2 }
}
list L (entry=<ExerciseRecord>) { }
button Add { on click { append (template="<ExerciseRecord>", list="/L") { - x = 3 } } }
"#;
        let mut nodes = parse_document(input).unwrap().1;
        // Should be able to click Add even though templates are under unnamed div
        assert!(ActionExecutor::execute_event(&mut nodes, &["Add".into()], "click").is_ok());
        let l = nodes.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(l.children.len(), 1);
        let x = l.children[0]
            .children
            .iter()
            .find(|c| c.name == "x")
            .unwrap();
        assert_eq!(x.parameters.get("value"), Some(&OverseerValue::Integer(3)));
    }
}

mod tests_append_with_inline_overrides {
    use super::*;
    use crate::file_ops::FileOperations;
    use crate::parser::parse_document;

    #[test]
    fn append_persists_overrides_in_serialization() {
        let input = r#"
div T { string a = "" int b = 0 timestamp c = $(now()) }
list L (entry=<T>) { }
button Add { on click { append (template="<T>", list="/L") { - a = "hello" - b = 42 } } }
"#;
        let mut nodes = parse_document(input).unwrap().1;
    assert!(ActionExecutor::execute_event(&mut nodes, &["Add".into()], "click").is_ok());
        let s = FileOperations::serialize_nodes(&nodes).unwrap();
        assert!(s.contains("list L ("));
        assert!(s.contains("- {"));
        assert!(s.contains("- a = \"hello\""));
        assert!(s.contains("- b = 42"));
    }

    #[test]
    fn append_with_nested_container_overrides_preserved_on_save() {
        // Mirrors the weight_tracker scenario: list of MealRecord with a nested per_item container.
        // Appending an item with overrides under per_item should preserve the per_item container in serialization.
        let input = r#"
div MealRecord {
    string description = ""
    int amount = 1
    float calories = $(amount*per_item/calories)
    div per_item { float calories = 100 float weight = 50 }
}
list Intake (entry=<MealRecord>) { }
button Add { on click {
    append (list="/Intake", template="<MealRecord>") {
        - description = "coffee"
        - amount = 2
        - per_item {
            - calories = 120
            - weight = 60
        }
    }
} }
"#;
        let mut nodes = parse_document(input).unwrap().1;
        // Click Add
        assert!(ActionExecutor::execute_event(&mut nodes, &["Add".into()], "click").is_ok());
        // Verify structure in memory
        let intake = nodes.iter().find(|n| n.name == "Intake").unwrap();
        assert_eq!(intake.children.len(), 1);
        let item = &intake.children[0];
        // Ensure per_item container exists and has overrides
        let per_item = item
            .children
            .iter()
            .find(|c| c.name == "per_item")
            .expect("per_item missing");
        let cal = per_item
            .children
            .iter()
            .find(|c| c.name == "calories")
            .unwrap();
        assert_eq!(
            cal.parameters.get("value"),
            Some(&OverseerValue::Float(120.0))
        );
        let wt = per_item
            .children
            .iter()
            .find(|c| c.name == "weight")
            .unwrap();
        assert_eq!(
            wt.parameters.get("value"),
            Some(&OverseerValue::Float(60.0))
        );
        // Serialize and check that the per_item block is emitted with nested overrides
    let s = FileOperations::serialize_nodes(&nodes).unwrap();
        assert!(s.contains("list Intake (entry=<MealRecord>)"), "{}", s);
        // Must have a nested per_item override block, not flattened fields
        assert!(
            s.contains("per_item {"),
            "expected per_item block in serialization\n{}",
            s
        );
        // Accept either concise "- name = value" overrides or typed field lines inside per_item
        let has_calories = s.contains("- calories = 120") || s.contains("float calories = 120");
        let has_weight = s.contains("- weight = 60") || s.contains("float weight = 60");
        assert!(
            has_calories,
            "missing nested calories override/value in per_item\n{}",
            s
        );
        assert!(
            has_weight,
            "missing nested weight override/value in per_item\n{}",
            s
        );
        // Round-trip parse and ensure structure remains
        let (_rem, mut nodes2) = parse_document(&s).unwrap();
        crate::resolver::resolve_document(&mut nodes2);
        let intake2 = nodes2.iter().find(|n| n.name == "Intake").unwrap();
        let item2 = &intake2.children[0];
        let per_item2 = item2
            .children
            .iter()
            .find(|c| c.name == "per_item")
            .expect("per_item missing after roundtrip");
        let cal2 = per_item2
            .children
            .iter()
            .find(|c| c.name == "calories")
            .unwrap();
        assert_eq!(
            cal2.parameters.get("value"),
            Some(&OverseerValue::Float(120.0))
        );
        let wt2 = per_item2
            .children
            .iter()
            .find(|c| c.name == "weight")
            .unwrap();
        assert_eq!(
            wt2.parameters.get("value"),
            Some(&OverseerValue::Float(60.0))
        );
    }
}

mod tests_if_action {
    use super::*;
    use crate::parser::parse_document;
    use crate::resolver::resolve_document;

    #[test]
    fn test_if_cond_true_executes_children() {
        let input = r#"
        div Root {
            int A = 0
            button B { on click {
                if (cond=$(true)) { set(path="/Root/A", mode="value") = 42 }
            } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "B".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        // Verify A updated
        fn find<'a>(nodes: &'a [OverseerNode], path: &[&str]) -> Option<&'a OverseerNode> {
            if path.is_empty() {
                return None;
            }
            let mut cur: Option<&OverseerNode> = None;
            for (i, seg) in path.iter().enumerate() {
                let list = if i == 0 {
                    nodes
                } else {
                    &cur.unwrap().children
                };
                cur = list.iter().find(|n| n.name == *seg);
                cur?;
            }
            cur
        }
        let a = find(&nodes, &["Root", "A"]).unwrap();
        assert_eq!(a.parameters.get("value"), Some(&OverseerValue::Integer(42)));
    }

    #[test]
    fn test_if_cond_false_skips_children() {
        let input = r#"
        div Root {
            int A = 0
            button B { on click {
                if (cond=$(false)) { set(path="/Root/A", mode="value") = 42 }
            } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "B".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());
        // Verify A unchanged
        fn find<'a>(nodes: &'a [OverseerNode], path: &[&str]) -> Option<&'a OverseerNode> {
            if path.is_empty() {
                return None;
            }
            let mut cur: Option<&OverseerNode> = None;
            for (i, seg) in path.iter().enumerate() {
                let list = if i == 0 {
                    nodes
                } else {
                    &cur.unwrap().children
                };
                cur = list.iter().find(|n| n.name == *seg);
                cur?;
            }
            cur
        }
        let a = find(&nodes, &["Root", "A"]).unwrap();
        assert_eq!(a.parameters.get("value"), Some(&OverseerValue::Integer(0)));
    }

    #[test]
    fn test_if_executes_multiple_children_when_true() {
        let input = r#"
        div Root {
            int A = 0
            list L (entry=int) { }
            button Btn { on click {
                if (cond=$(1 == 1)) {
                    append (list="/Root/L", value=7)
                    inc (path="/Root/A", by=5)
                }
            } }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let path = vec!["Root".to_string(), "Btn".to_string()];
        let res = ActionExecutor::execute_event(&mut nodes, &path, "click");
        assert!(res.is_ok());

        // Verify A incremented
        fn find<'a>(nodes: &'a [OverseerNode], path: &[&str]) -> Option<&'a OverseerNode> {
            if path.is_empty() {
                return None;
            }
            let mut cur: Option<&OverseerNode> = None;
            for (i, seg) in path.iter().enumerate() {
                let list = if i == 0 {
                    nodes
                } else {
                    &cur.unwrap().children
                };
                cur = list.iter().find(|n| n.name == *seg);
                cur?;
            }
            cur
        }
        let a = find(&nodes, &["Root", "A"]).unwrap();
        assert_eq!(a.parameters.get("value"), Some(&OverseerValue::Integer(5)));

        // Verify list L has one item with value 7
        let l = find(&nodes, &["Root", "L"]).unwrap();
        assert_eq!(l.children.len(), 1, "Expected one item appended to list L");
        let entry = &l.children[0];
        let val = entry
            .parameters
            .get("value")
            .cloned()
            .unwrap_or(OverseerValue::Integer(-1));
        assert_eq!(val, OverseerValue::Integer(7));
    }
}
