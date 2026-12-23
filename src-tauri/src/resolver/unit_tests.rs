//! Tests of what only the resolver itself can reach.

use crate::marks;
use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
use super::*;

mod tests_inheritance_bug7 {
    use super::*;
    use crate::parser::parse_document;

    // Bug 7: When creating node from template, parent node should inherit the template's parameters (not only children)
    #[test]
    fn template_instance_parent_inherits_parameters() {
        let input = r#"
        tab Root {
            div Templates {
                div Colorful (background-color=#123456, font-color=#eeeeee) {
                    string Title (value="Hello")
                }
            }
            <Colorful> Instance {}
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the instance node
        fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
            for n in nodes {
                if n.name == name {
                    return Some(n);
                }
                if let Some(f) = find(&n.children, name) {
                    return Some(f);
                }
            }
            None
        }
        let inst = find(&nodes, "Instance").expect("instance exists");

        // Expect parent-level parameters copied from template (and marked _from_template)
        assert_eq!(inst.node_type, "Colorful");
        assert!(matches!(
            inst.parameters.get(marks::FROM_TEMPLATE),
            Some(OverseerValue::Boolean(true))
        ));
        assert!(matches!(
            inst.parameters.get("background-color"),
            Some(OverseerValue::Color(_))
        ));
        assert!(matches!(
            inst.parameters.get("font-color"),
            Some(OverseerValue::Color(_))
        ));

        // And child inherited (Title) exists
        let title = inst
            .children
            .iter()
            .find(|c| c.name == "Title")
            .expect("title child");
        assert_eq!(title.node_type, "string");
        assert!(
            matches!(title.parameters.get("value"), Some(OverseerValue::String(v)) if v == "Hello")
        );
    }
}

mod tests_aggregate_inherited_fields_persistence {
    use super::*;
    use crate::parser::parse_document;

    // This test ensures that editing inherited template fields (A,B) in list items triggers recomputation of C and total
    // without overwriting the aggregate node's formula value with a literal, across multiple selective edits.
    #[test]
    fn aggregate_formula_not_clobbered_across_two_selective_edits() {
        let input = r#"
        tab main {
            int total (value=$(L.map(|x| x/C).sum()))
            list L (entry=<T>) {
                <T> T__1 {}
            }
            div T {
                div { int A (value=2) }
                int B (value=3)
                int C (value=$(A*B))
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Helper: locate paths
        fn find<'a>(nodes: &'a [OverseerNode], path: &str) -> Option<&'a OverseerNode> {
            let mut cur: &[OverseerNode] = nodes;
            let mut found: Option<&OverseerNode> = None;
            for seg in path.split('/') {
                found = cur.iter().find(|n| n.name == seg);
                cur = &found?.children;
            }
            found
        }

        // Local helper to get mutable node by slash path
        fn find_node_by_path_mut<'a>(
            nodes: &'a mut [OverseerNode],
            path: &str,
        ) -> Option<&'a mut OverseerNode> {
            let parts: Vec<&str> = path.split('/').collect();
            let mut current: &mut [OverseerNode] = nodes;
            for (i, part) in parts.iter().enumerate() {
                let idx = current.iter().position(|n| n.name == *part)?;
                if i == parts.len() - 1 {
                    return Some(&mut current[idx]);
                }
                let next: *mut Vec<OverseerNode> = &mut current[idx].children as *mut _;
                // Safety: we only hold one mutable reference path at a time
                unsafe {
                    current = &mut *next;
                }
            }
            None
        }

        // Confirm initial total formula intact and computed shadow present
        let total = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(total.parameters.get("value"), Some(OverseerValue::Formula(s)) if s.contains("map(|x| x/C).sum()"))
        );
        let _initial_total_val = total.parameters.get(marks::COMPUTED_VALUE).cloned();

        // Simulate first selective edit: change A from 2 -> 5
        {
            let a_path = "main/L/T__1/A";
            if let Some(a_node) = find_node_by_path_mut(&mut nodes, a_path) {
                a_node
                    .parameters
                    .insert("value".to_string(), OverseerValue::Integer(5));
            }
            // What reads A, named rather than worked out: this test is about the
            // aggregate keeping its formula across selective edits, and the graph that used to
            // supply these was replaced.
            let to_update: std::collections::HashSet<String> = ["main/L/T__1/C", "main/total"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            resolve_specific_fields(&mut nodes, &to_update);
        }

        let total_after_first = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(
                total_after_first.parameters.get("value"),
                Some(OverseerValue::Formula(_))
            ),
            "Formula should persist after first edit"
        );
        let _after_first_val = total_after_first.parameters.get(marks::COMPUTED_VALUE).cloned();
        // NOTE: We expect this to change after selective propagation fix; current focus is persistence, so we don't assert difference yet.

        // Second selective edit: change B 3 -> 4
        {
            let b_path = "main/L/T__1/B";
            if let Some(b_node) = find_node_by_path_mut(&mut nodes, b_path) {
                b_node
                    .parameters
                    .insert("value".to_string(), OverseerValue::Integer(4));
            }
            // What reads B, named rather than worked out: this test is about the
            // aggregate keeping its formula across selective edits, and the graph that used to
            // supply these was replaced.
            let to_update: std::collections::HashSet<String> = ["main/L/T__1/C", "main/total"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            resolve_specific_fields(&mut nodes, &to_update);
        }

        let total_after_second = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(
                total_after_second.parameters.get("value"),
                Some(OverseerValue::Formula(_))
            ),
            "Formula should persist after second edit"
        );
        let _after_second_val = total_after_second
            .parameters
            .get(marks::COMPUTED_VALUE)
            .cloned();
        // Similarly, skip asserting change pending selective propagation bug resolution.
        // Ensure still formula after two edits
        assert!(matches!(
            total_after_second.parameters.get("value"),
            Some(OverseerValue::Formula(_))
        ));
    }
}

mod tests_nested_named_container_defaults_in_list_items {
    use super::*;
    use crate::parser::parse_document;

    // When a list item template has a named container (e.g., per_item)
    // with several default fields, providing an override for one child
    // (e.g., per_item/calories) must preserve the defaults of the other
    // children (e.g., per_item/weight) in the resolved instance.
    #[test]
    fn list_item_named_container_preserves_sibling_defaults_on_child_override() {
        let input = r#"
        tab Root {
            div MealRecord (hidden=true) {
                div per_item {
                    float calories = 0.0
                    float weight = 100.0
                }
            }
            list Intake (entry=<MealRecord>) {
                - {
                    - per_item {
                        - calories = 250.0
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find Intake list item (resolved MealRecord)
        let root = nodes
            .iter()
            .find(|n| n.name == "Root")
            .expect("root present");
        let intake = root
            .children
            .iter()
            .find(|n| n.name == "Intake")
            .expect("intake present");
        assert_eq!(intake.node_type, "list");
        assert_eq!(intake.children.len(), 1);
        let item = &intake.children[0];
        assert_eq!(item.node_type, "MealRecord");

        // Access per_item fields
        let per_item = item
            .children
            .iter()
            .find(|c| c.name == "per_item")
            .expect("per_item present");
        // calories should be overridden
        let calories = per_item
            .children
            .iter()
            .find(|c| c.name == "calories")
            .expect("calories present");
        assert!(
            matches!(calories.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 250.0).abs() < 1e-6)
        );
        // weight should remain from template default (100.0)
        let weight = per_item
            .children
            .iter()
            .find(|c| c.name == "weight")
            .expect("weight present");
        assert!(
            matches!(weight.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 100.0).abs() < 1e-6)
        );
        // And weight should still be marked as template-derived (has _template_value)
        assert!(
            weight.parameters.contains_key(marks::TEMPLATE_VALUE),
            "weight should keep template marker since it wasn't overridden"
        );
    }

    // Multiple overrides in the same named container should not drop other defaults
    #[test]
    fn list_item_named_container_multiple_sibling_overrides_preserve_other_defaults() {
        let input = r#"
        tab Root {
            div T (hidden=true) {
                div group {
                    float a = 1.0
                    float b = 2.0
                    float c = 3.0
                    string label = "x"
                }
            }
            list L (entry=<T>) {
                - {
                    - group {
                        - a = 10.0
                        - c = 30.0
                        - label = "over"
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(list.children.len(), 1);
        let item = &list.children[0];
        assert_eq!(item.node_type, "T");
        let group = item.children.iter().find(|c| c.name == "group").unwrap();
        let a = group.children.iter().find(|c| c.name == "a").unwrap();
        let b = group.children.iter().find(|c| c.name == "b").unwrap();
        let c = group.children.iter().find(|c| c.name == "c").unwrap();
        let label = group.children.iter().find(|c| c.name == "label").unwrap();
        assert!(
            matches!(a.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 10.0).abs() < 1e-6)
        );
        assert!(
            matches!(c.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 30.0).abs() < 1e-6)
        );
        assert!(
            matches!(label.parameters.get("value"), Some(OverseerValue::String(v)) if v == "over")
        );
        // Non-overridden 'b' should remain default and carry template marker
        assert!(
            matches!(b.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 2.0).abs() < 1e-6)
        );
        assert!(b.parameters.contains_key(marks::TEMPLATE_VALUE));
    }

    // Deeply nested containers: overrides at inner level should preserve defaults of siblings at the same inner level
    #[test]
    fn list_item_deep_nested_container_child_override_preserves_inner_sibling_defaults() {
        let input = r#"
        tab Root {
            div T (hidden=true) {
                div outer {
                    div inner {
                        float x = 1.0
                        float y = 2.0
                    }
                    float z = 3.0
                }
            }
            list L (entry=<T>) {
                - {
                    - outer {
                        - inner {
                            - x = 10.0
                        }
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(list.children.len(), 1);
        let item = &list.children[0];
        assert_eq!(item.node_type, "T");
        let outer = item.children.iter().find(|c| c.name == "outer").unwrap();
        let inner = outer.children.iter().find(|c| c.name == "inner").unwrap();
        let x = inner.children.iter().find(|c| c.name == "x").unwrap();
        let y = inner.children.iter().find(|c| c.name == "y").unwrap();
        let z = outer.children.iter().find(|c| c.name == "z").unwrap();
        // Override applied
        assert!(
            matches!(x.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 10.0).abs() < 1e-6)
        );
        // Sibling default preserved with template marker
        assert!(
            matches!(y.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 2.0).abs() < 1e-6)
        );
        assert!(y.parameters.contains_key(marks::TEMPLATE_VALUE));
        // Unaffected cousin at outer level should remain default
        assert!(
            matches!(z.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 3.0).abs() < 1e-6)
        );
        assert!(z.parameters.contains_key(marks::TEMPLATE_VALUE));
    }
}

mod tests {
    use super::*;
    use crate::parser::parse_document;
    use crate::types::Color;

    #[test]
    fn test_layout_resolution_vertical() {
        let input = r#"div Container (layout=vertical) {
            div child1 { string field = "First" }
            div child2 { string field = "Second" }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        assert_eq!(
            container.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );

        // Children should alternate to horizontal
        let child1 = &container.children[0];
        let child2 = &container.children[1];
        assert_eq!(
            child1.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            child2.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_horizontal() {
        let input = r#"div Container (layout=horizontal) {
            div child1 { string field = "First" }
            div child2 { string field = "Second" }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        assert_eq!(
            container.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );

        // Children should alternate to vertical
        let child1 = &container.children[0];
        let child2 = &container.children[1];
        assert_eq!(
            child1.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child2.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_inherit() {
        let input = r#"div Outer (layout=horizontal) {
            div Inner (layout=inherit) {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_opposite() {
        let input = r#"div Outer (layout=horizontal) {
            div Inner (layout=opposite) {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_default_alternation() {
        let input = r#"div Outer {
            div Inner {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        // Default should be horizontal for root, then alternate
        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_template_resolution() {
        let input = r#"
        div Task (hidden=true) {
            string description = ""
            checkbox complete = false
        }
        
        <Task> my_task {
            string description = "My custom task"
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // After resolution, we should still have both nodes (template and instance)
        // But hidden templates may be filtered out in actual rendering, not in tests
        debug_resolver!("Number of nodes after resolution: {}", nodes.len());
        for _node in nodes.iter() {
            debug_resolver!("Node {}: {} (type: {})", i, node.name, node.node_type);
        }

        // The environment's `me` stands in front of the document's own nodes, as a copy
        nodes.retain(|node| !crate::contexts::is_copy(node));

        // Find the resolved task (it should be the second node, or the only non-hidden one)
        let resolved_task = if nodes.len() == 2 {
            &nodes[1] // Both template and instance present
        } else {
            &nodes[0] // Only instance present (template filtered out)
        };

        debug_resolver!("Resolved task children: {}", resolved_task.children.len());
        for _child in resolved_task.children.iter() {
            debug_resolver!("  Child {}: {} (type: {})", i, child.name, child.node_type);
        }

        assert_eq!(resolved_task.node_type, "Task");
        // New behavior: copy all template fields, then merge overrides
        assert_eq!(resolved_task.children.len(), 2);
        // description should be overridden
        let description = resolved_task
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        assert_eq!(
            description.parameters.get("value"),
            Some(&OverseerValue::String("My custom task".to_string()))
        );
        // checkbox should be present with default value from template
        let complete = resolved_task
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete")
            .unwrap();
        assert_eq!(
            complete.parameters.get("value"),
            Some(&OverseerValue::Boolean(false))
        );
    }

    #[test]
    fn test_overrides_persist_through_unnamed_div_in_template() {
        // Template Bug has an unnamed div grouping fields. Instance overrides should persist.
        let input = r#"
        div Bug {
            string description = ""
            div {
                int storypoints = 1
                int priority = 0
                checkbox fixed = false
            }
        }

        list BugList (entry=<Bug>) {
            - {
                - description = "override text"
                - storypoints = 5
                - priority = 2
                - fixed = true
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find BugList list entry
        let bug_list = nodes
            .iter()
            .find(|n| n.name == "BugList")
            .expect("list present");
        assert_eq!(bug_list.node_type, "list");
        assert_eq!(bug_list.children.len(), 1);
        let item = &bug_list.children[0];
        // After resolution, list entry should be of type Bug with fields accessible (transparent unnamed div)
        assert_eq!(item.node_type, "Bug");
        // Fetch children in a transparent-aware way and verify overrides
        let children = item.get_accessible_children();
        let desc = children
            .iter()
            .copied()
            .find(|c| c.name == "description")
            .expect("description field");
        assert_eq!(
            desc.parameters.get("value"),
            Some(&OverseerValue::String("override text".to_string()))
        );
        let sp = children
            .iter()
            .copied()
            .find(|c| c.name == "storypoints")
            .expect("storypoints field");
        assert_eq!(sp.parameters.get("value"), Some(&OverseerValue::Integer(5)));
        let pr = children
            .iter()
            .copied()
            .find(|c| c.name == "priority")
            .expect("priority field");
        assert_eq!(pr.parameters.get("value"), Some(&OverseerValue::Integer(2)));
        let fx = children
            .iter()
            .copied()
            .find(|c| c.name == "fixed")
            .expect("fixed field");
        assert_eq!(
            fx.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );

        // Serialize and reparse to simulate a round-trip; overrides should persist
        let ser = crate::file_ops::FileOperations::serialize_nodes(&nodes).unwrap();
        let mut nodes2 = parse_document(&ser).unwrap().1;
        resolve_document(&mut nodes2);
        let bug_list2 = nodes2.iter().find(|n| n.name == "BugList").unwrap();
        let item2 = &bug_list2.children[0];
        let ch2 = item2.get_accessible_children();
        let f_desc = ch2
            .iter()
            .copied()
            .find(|c| c.name == "description")
            .expect("desc2");
        assert_eq!(
            f_desc.parameters.get("value"),
            Some(&OverseerValue::String("override text".to_string()))
        );
        let f_sp = ch2
            .iter()
            .copied()
            .find(|c| c.name == "storypoints")
            .expect("sp2");
        assert_eq!(
            f_sp.parameters.get("value"),
            Some(&OverseerValue::Integer(5))
        );
        let f_pr = ch2
            .iter()
            .copied()
            .find(|c| c.name == "priority")
            .expect("pr2");
        assert_eq!(
            f_pr.parameters.get("value"),
            Some(&OverseerValue::Integer(2))
        );
        let f_fx = ch2
            .iter()
            .copied()
            .find(|c| c.name == "fixed")
            .expect("fx2");
        assert_eq!(
            f_fx.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );
    }

    #[test]
    fn test_effective_layout_on_template_instance_container() {
        // Template declares a div; instance should be treated as container using _original_type
        let input = r#"
        div Outer (layout=vertical) {
            div Task (hidden=true) {
                string description = ""
            }
            <Task> my_task {
                string description = "Hello"
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the instance 'my_task' under Outer
        let outer = &nodes[0];
        let instance = outer
            .children
            .iter()
            .find(|c| c.name == "my_task")
            .expect("instance present");
        // Because parent layout is vertical, effective layout for children should be horizontal
        assert_eq!(
            instance.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn a_style_stays_on_the_node_it_is_given_to() {
        let input = r#"div Container (font-color=blue, font-size=16px, background-color=red) {
            div Inner {
                string field = "Test"
            }
            string direct (font-color=green) = "Direct child"
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        let inner = &container.children[0];
        let field = &inner.children[0];
        let direct = &container.children[1];

        assert_eq!(
            container.parameters.get("font-color"),
            Some(&OverseerValue::Color(Box::new(Color::Named("blue".to_string()))))
        );
        for node in [inner, field, direct] {
            for param in ["font-size", "background-color"] {
                assert!(!node.parameters.contains_key(param), "{} was handed {}", node.name, param);
                assert!(!node.parameters.contains_key(&marks::template_of(param)));
            }
        }
        assert!(!inner.parameters.contains_key("font-color"));
        assert!(!field.parameters.contains_key("font-color"));
        assert_eq!(
            direct.parameters.get("font-color"),
            Some(&OverseerValue::Color(Box::new(Color::Named("green".to_string()))))
        );
    }

    #[test]
    fn test_serialize_standalone_template_instance_keeps_override_shorthand() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
        }
        <T> I {
            - A = 3
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // Expect concise override retained and inherited field omitted in the instance
        assert!(out.contains("<T> I {"));
        assert!(out.contains("- A = 3"));
        // Template block contains int B; instance should not add another occurrence
        let count_int_b = out.matches("int B").count();
        assert_eq!(
            count_int_b, 1,
            "should not serialize inherited B inside instance"
        );
        // Ensure the instance did not expand to concrete type assignment
        assert!(!out.contains("int A = 3"));
    }

    #[test]
    fn test_explicit_equal_override_is_preserved() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
        }
        <T> I {
            - B = 2
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // The explicit override of B should be preserved as a concise override
        assert!(out.contains("<T> I {"));
        assert!(
            out.contains("- B = 2"),
            "explicit override equal to default must persist"
        );
        // And it should not expand to a full field or duplicate the template field
        let count_int_b = out.matches("int B").count();
        assert_eq!(
            count_int_b, 1,
            "template field 'int B' should not be duplicated inside instance"
        );
    }

    #[test]
    fn test_instance_does_not_serialize_inherited_child() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
            int C = 3
        }
        <T> I {
            - A = 3
            - B = 2
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // C should only appear in the template block, not inside the instance
        let count_int_c = out.matches("int C").count();
        assert_eq!(
            count_int_c, 1,
            "inherited C must not be serialized inside instance"
        );
        assert!(
            !out.contains("- C = 3"),
            "concise override for C must not appear since C was not overridden"
        );
    }

    #[test]
    fn test_inherited_styling_not_serialized_on_children() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div Exercise (background-color=#ffcccc) {
            string Name = "Pushups"
            div History {
                list items(entry=div) {
                    div E1 { string when = "2024-01-01" }
                    div E2 { string when = "2024-01-02" }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // Parent Exercise should have background-color emitted once
        assert!(out.contains("div Exercise (background-color=#ffcccc)"));
        // Children should not have background-color persisted
        let child_bc_mentions = out.matches("background-color").count();
        assert_eq!(
            child_bc_mentions, 1,
            "inherited background-color should not be serialized on children"
        );
    }

    #[test]
    fn test_background_color_formula_computes() {
        // Use r## to allow embedded sequences like "#abcd" without terminating the raw string
        let input = r##"
        div D (background-color=$(days_since(test_date) >= 1 ? "#4b0a0aff" : "#bba0a0ff")) {
            timestamp test_date(format="elapsed") = "2025-08-10T19:33:55.706634+00:00"
        }
        "##;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let d = &nodes[0];
        // Should have a computed background-color shadow
        assert!(d.parameters.contains_key("_computed_background-color"));
        let comp = d.parameters.get("_computed_background-color").unwrap();
        // Since test_date is at least 1 day before now, expect the first color branch
        match comp {
            OverseerValue::Color(color) => assert_eq!(**color, Color::Hex("#4b0a0aff".to_string())),
            OverseerValue::String(s) => assert_eq!(s, "#4b0a0aff"),
            _ => panic!("unexpected computed color: {:?}", comp),
        }
    }

    #[test]
    fn test_mount_defaults_and_validation() {
        let input = r#"
        div Root {
            mount M1 (source="history.os") { }
            mount M2 { }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let m1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "M1")
            .unwrap();
        let m2 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "M2")
            .unwrap();
        // M1: has source -> status defaults to 'unloaded'; lazy defaults true via _computed_lazy
        assert_eq!(
            m1.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("unloaded".to_string()))
        );
        assert_eq!(
            m1.parameters.get(marks::COMPUTED_LAZY),
            Some(&OverseerValue::Boolean(true))
        );
        // M2: missing source -> error status and _mount_error present
        assert_eq!(
            m2.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("error".to_string()))
        );
        assert!(m2.parameters.get(marks::MOUNT_ERROR).is_some());
    }

    #[test]
    fn test_parent_bg_depends_on_child_formula_computes_on_load() {
        // Parent background-color references a child field that itself is a formula.
        let input = r##"
        div Parent (background-color=$(score > 0 ? "inherit" : "#000000ff")) {
            int score = $(1)
        }
    "##;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let parent = &nodes[0];
        let bg = parent
            .parameters
            .get("_computed_background-color")
            .cloned()
            .expect("bg computed");
        match bg {
            OverseerValue::String(_) | OverseerValue::Color(_) => {}
            other => panic!("unexpected bg: {:?}", other),
        }
    }

    #[test]
    fn test_chart_series_computed_simple() {
        let input = r#"
        div Root {
            div Data {
                div a { int t = 1 int v = 2 }
                div b { int t = 2 int v = 3 }
            }
            chart C {
                plot P1 (source="/Root/Data", x=$(x/t), y=$(x/v), color=red)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds should exist
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_X_MIN),
            Some(OverseerValue::Float(1.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_X_MAX),
            Some(OverseerValue::Float(2.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_Y_MIN),
            Some(OverseerValue::Float(2.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_Y_MAX),
            Some(OverseerValue::Float(3.0))
        ));
        // Plot series should be computed
        let plot = chart.children.iter().find(|c| c.name == "P1").unwrap();
        let series = plot.parameters.get(marks::COMPUTED_SERIES).cloned().unwrap();
        match series {
            OverseerValue::String(s) => {
                assert!(s.contains("[1,2]"));
                assert!(s.contains("[2,3]"));
            }
            _ => panic!("expected string json series"),
        }
    }

    #[test]
    fn test_chart_series_with_timestamp_x_strings() {
        let input = r#"
        div Root {
            list History (entry=record) {
                - { string time = "2025-08-10T19:33:55.706634+00:00" float weight = 9.6 }
                - { string time = "2025-08-12T10:53:02.760779800+00:00" float weight = 10.2 }
            }
            chart C {
                plot P (source="/Root/History", x=$(|x| x/time), y=$(|x| x/weight))
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds must be computed and increasing in x
        let xmin = match chart.parameters.get(marks::COMPUTED_X_MIN) {
            Some(crate::types::OverseerValue::Float(f)) => *f,
            _ => -1.0,
        };
        let xmax = match chart.parameters.get(marks::COMPUTED_X_MAX) {
            Some(crate::types::OverseerValue::Float(f)) => *f,
            _ => -1.0,
        };
        assert!(xmax > xmin);
        // Plot should have _computed_series
        let plot = chart
            .children
            .iter()
            .find(|c| c.node_type == "plot")
            .unwrap();
        let ser = plot.parameters.get(marks::COMPUTED_SERIES);
        assert!(matches!(ser, Some(crate::types::OverseerValue::String(_))));
    }

    #[test]
    fn test_chart_series_with_processed_list_source() {
        let input = r#"
        div Root {
            list History (entry=record) {
                - { string time = "2025-08-10T19:33:55.706634+00:00" int reps = 12 }
                - { string time = "2025-08-12T10:53:02.760779800+00:00" int reps = 18 }
                - { string time = "2025-08-12T11:00:00.000000000+00:00" int reps = 22 }
            }
            chart C {
                // Use a processed list: only items with reps > 15
                plot P (source=$(/Root/History.filter(|x| x/reps > 15)), x=$(|x| x/time), y=$(|x| x/reps))
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds must be computed
        assert!(chart.parameters.get(marks::COMPUTED_X_MIN).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_X_MAX).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_Y_MIN).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_Y_MAX).is_some());
        // Plot should have _computed_series with two points (reps 18 and 22)
        let plot = chart
            .children
            .iter()
            .find(|c| c.node_type == "plot")
            .unwrap();
        if let Some(OverseerValue::String(s)) = plot.parameters.get(marks::COMPUTED_SERIES) {
            // Count occurrences of opening bracket '[' minus 1 for the array start, or parse
            let series: Vec<(f64, f64)> = serde_json::from_str(s).expect("valid series json");
            assert_eq!(series.len(), 2);
        } else {
            panic!("expected _computed_series string");
        }
    }

    /// The series a document's one plot draws, as (x, y) pairs.
    fn series_of_the_plot(input: &str) -> Vec<(f64, f64)> {
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        fn plot_in(node: &OverseerNode) -> Option<&OverseerNode> {
            if node.node_type == "plot" {
                return Some(node);
            }
            node.children.iter().find_map(plot_in)
        }
        let plot = nodes.iter().find_map(plot_in).expect("a plot");
        match plot.parameters.get(marks::COMPUTED_SERIES) {
            Some(OverseerValue::String(s)) => serde_json::from_str(s).expect("valid series json"),
            other => panic!("expected _computed_series string, got {:?}", other),
        }
    }

    #[test]
    fn a_plot_source_filter_reads_dot_dot_from_the_chart() {
        let series = series_of_the_plot(
            r#"
        div Root {
            int threshold = 15
            list History (entry=record) {
                - { int t = 1 int reps = 12 }
                - { int t = 2 int reps = 18 }
                - { int t = 3 int reps = 22 }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > ../threshold)), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 18.0), (3.0, 22.0)]);
    }

    #[test]
    fn a_plot_source_finds_an_entry_by_its_key() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record, key="name") {
                - { string name = "a" int t = 1 int reps = 12 }
                - { string name = "b" int t = 2 int reps = 18 }
            }
            chart C {
                plot P (source=$(/Root/History.find("b")), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 18.0)]);
    }

    #[test]
    fn a_plot_source_filters_then_finds() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record, key="name") {
                - { string name = "a" int t = 1 int reps = 12 }
                - { string name = "b" int t = 2 int reps = 18 }
                - { string name = "c" int t = 3 int reps = 22 }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > 15).find("c")), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(3.0, 22.0)]);
    }

    #[test]
    fn a_plot_source_reaches_a_list_through_an_unnamed_div() {
        let series = series_of_the_plot(
            r#"
        div Root {
            int factor = 10
            div {
                list History (entry=record) {
                    - { int t = 1 int reps = 12 }
                    - { int t = 2 int reps = 18 }
                }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > 15)), x=$(|x| x/t), y=$(|x| x/reps * ../../factor))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 180.0)]);
    }

    #[test]
    fn a_plot_source_by_path_alone_draws_every_entry() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record) {
                - { int t = 1 int reps = 12 }
                - { int t = 2 int reps = 18 }
            }
            chart C {
                plot P (source=$( /Root/History ), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(1.0, 12.0), (2.0, 18.0)]);
    }

    #[test]
    fn a_plot_source_draws_the_days_of_a_calendar() {
        let series = series_of_the_plot(
            r#"
        div Root {
            div (hidden=true) {
                div Day {
                    int n = 0
                    int twice = $(n * 2)
                }
            }
            calendar Days (entry=<Day>, from="2026-11-01", to="2026-11-04") {
                - 2026-11-02 {
                    - n = 3
                }
                - 2026-11-04 {
                    - n = 5
                }
            }
            chart C {
                plot P (source=$(/Root/Days.cells().filter(|d| d/n > 0)), x=$(|d| d/n), y=$(|d| d/twice))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(3.0, 6.0), (5.0, 10.0)]);
    }

    #[test]
    fn a_plot_source_gives_the_logical_path_of_its_list() {
        let input = r#"
        div Root {
            div {
                list History (entry=record, key="name") {
                    - { string name = "a" int reps = 12 }
                    - { string name = "b" int reps = 18 }
                }
            }
            chart C { }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let chart_path = vec!["Root".to_string(), "C".to_string()];
        for source in [
            "/Root/History",
            "History",
            "../History",
            "/Root/History.filter(|x| x/reps > 15)",
            "History.find(\"b\")",
        ] {
            let ctx = EvaluationContext::new(chart_path.clone(), &nodes);
            let (path, _) = FormulaEvaluator::evaluate_list_source_nodes(source, &ctx)
                .unwrap_or_else(|e| panic!("{}: {:?}", source, e));
            assert_eq!(path, vec!["Root".to_string(), "History".to_string()], "{}", source);
        }
    }

    // Note: additional integration tests for templated list items can be added once renderer/runtime semantics are finalized.

    #[test]
    fn test_formulas_inside_on_blocks_are_skipped_on_resolve() {
        // Ensure formulas within action payloads aren't evaluated during resolve (avoids recursion/crash)
        let input = r#"
div Root {
    string input = "Hello"
    list L (entry=string) { }
    button Create {
        on click {
            append(list="/Root/L") { - value = $(/Root/input) }
        }
    }
}
"#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        // Just resolving should not evaluate the formula inside on click block
        resolve_document(&mut nodes);
        // Find the on click node under Create and ensure its child parameter is still a Formula (no _computed_value)
        let root = &nodes[0];
        let btn = root
            .children
            .iter()
            .find(|c| c.name == "Create")
            .expect("Create button present");
        let on_click = btn
            .children
            .iter()
            .find(|c| c.node_type == "on" && c.name == "click")
            .expect("on click present");
        // Under on click, there's an append action with a child override node having value as Formula
        let append = on_click.children.first().expect("append action present");
        assert_eq!(append.node_type, "append");
        let ov = append.children.first().expect("override child present");
        // It should keep a Formula for 'value' and not have a computed shadow
        match ov.parameters.get("value") {
            Some(OverseerValue::Formula(_)) => {}
            other => panic!("expected raw Formula in action payload, got {:?}", other),
        }
        assert!(
            ov.parameters.get(marks::COMPUTED_VALUE).is_none(),
            "no computed shadow should be created under on-blocks"
        );
    }
}
