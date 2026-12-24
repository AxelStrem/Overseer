//! Unit tests of the evaluator.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::{EvaluationContext, FormulaEvaluator};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;
    use crate::resolver::resolve_document;

    #[test]
    fn test_pipeline_map_sum() {
        let input = r#"
        div Root {
            div Items {
                string a = 10
                string b = 20
                string c = 5
            }
            string total = $(Items.map(|x| x/value).sum())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let total = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total")
            .unwrap();
        let computed = total.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(35));
    }

    #[test]
    fn test_pipeline_filter_map_first_lookup_by_key() {
        let input = r#"
        div Root {
            list Exercises (entry=<Exercise>) {
                - { string id = "a" string description = "Push Ups" }
                - { string id = "b" string description = "Squats" }
            }
            div Record {
                string exercise_id = "b"
                string description = $(/Exercises.filter(|x| x/id == ../exercise_id).map(|x| x/description).first(""))
            }
            div Exercise (hidden=true) {
                string id = ""
                string description = ""
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        // Navigate to Record/description
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        let computed = desc.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Squats".to_string()));
    }

    #[test]
    fn test_find_method_uses_list_key_and_path_follow() {
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                string id = ""
                string description = ""
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { string id = "a" string description = "Push Ups" }
                - { string id = "b" string description = "Squats" }
            }
            div Record {
                string id = "b"
                string desc = $(/Exercises.find(../id)/description)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "desc")
            .unwrap();
        let computed = desc.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Squats".to_string()));
    }

    #[test]
    fn test_sum_with_projection_over_template_list() {
        let input = r#"
        div Root {
            div MealRecord (hidden=true) {
                string description = ""
                int calories = 0
            }
            div WeightRecord (hidden=true) {
                list intake (entry=<MealRecord>)
                int total_calories = $(intake.sum(calories))
            }
            list History (entry=<WeightRecord>) {
                - {
                    list intake {
                        - { string description = "a" int calories = 100 }
                        - { string description = "b" int calories = 200 }
                    }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let history = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "History")
            .unwrap();
        let day = history
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "WeightRecord")
            .unwrap();
        let total = day
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let computed = total.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(300));
    }

    #[test]
    fn test_find_with_integer_keys_and_string_lookup() {
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                int id = 0
                string description = ""
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { int id = 1 string description = "One" }
                - { int id = 2 string description = "Two" }
            }
            div Record {
                // Lookup id provided as a string; should match integer id via relaxed equality
                string id = "2"
                string desc = $(/Exercises.find(../id)/description)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "desc")
            .unwrap();
        let computed = desc.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Two".to_string()));
    }

    #[test]
    fn test_absolute_path_with_tab_and_find() {
        let input = r#"
        tab exercise_tracker {
            div ExerciseRecord {
                int eid = 2
                string description = $(/exercise_tracker/Exercises.find(eid)/description)
            }
            div (hidden=true) {
                div Exercise {
                    int id = 0
                    string description = ""
                }
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { int id = 1 string description = "A" }
                - { int id = 2 string description = "B" }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let tab = &nodes[0];
        let record = tab
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "ExerciseRecord")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        let computed = desc.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("B".to_string()));
    }

    #[test]
    fn test_pipeline_filter_count() {
        let input = r#"
        div Root {
            div Items {
                string a (ok=true) = 1
                string b (ok=false) = 2
                string c (ok=true) = 3
            }
            string ok_count = $(Items.filter(|x| x/ok).count())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let ok_count = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "ok_count")
            .unwrap();
        let computed = ok_count.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(2));
    }

    #[test]
    fn test_pipeline_reduce_sum() {
        let input = r#"
        div Root {
            div Items {
                string a = 4
                string b = 6
            }
            string total = $(Items.reduce(0, |acc, x| acc + x/value))
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let total = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total")
            .unwrap();
        let computed = total.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(10));
    }

    #[test]
    fn test_pipeline_count_only() {
        let input = r#"
        div Root {
            div Items {
                string a = 1
                string b = 2
                string c = 3
            }
            string cnt = $(Items.count())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let cnt = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "cnt")
            .unwrap();
        let computed = cnt.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(3));
    }

    #[test]
    fn test_weight_tracker_total_calories_in_history_entries() {
        // Mirrors examples/weight_tracker/weight_tracker.os semantics for History entries
        let input = r#"
        tab weight {
            div (hidden=true) {
                div MealRecord {
                    string description = ""
                    float calories = 100
                }
                div WeightRecord {
                    timestamp date
                    float weight = 108.3
                    int total_calories = $(intake.sum(calories))
                    list intake (entry=<MealRecord>)
                    text commentary = ""
                }
            }
            list History (entry=<WeightRecord>) {
                - {
                    list intake {
                        - { string description = "a" float calories = 300 }
                        - { string description = "b" float calories = 150 }
                    }
                }
                - {
                    // no intake -> total_calories should be 0
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let tab = &nodes[0];
        let history = tab
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "History")
            .unwrap();
        let mut items = history
            .get_accessible_children()
            .into_iter()
            .filter(|c| c.node_type == "WeightRecord");
        let first = items.next().unwrap();
        let first_total = first
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let v1 = first_total
            .parameters
            .get(marks::COMPUTED_VALUE)
            .cloned()
            .unwrap();
        assert_eq!(v1, OverseerValue::Integer(450));
        let second = items.next().unwrap();
        let second_total = second
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let v2 = second_total
            .parameters
            .get(marks::COMPUTED_VALUE)
            .cloned()
            .unwrap();
        assert_eq!(v2, OverseerValue::Integer(0));
    }

    #[test]
    fn test_template_instance_formulas_per_instance() {
        // Verify that formulas defined inside a template (Step) are evaluated per instance
        // after instantiation, so each Step gets its own complete/total task counts.
        let input = r#"
        div Task (hidden=true) {
            string task_description = ""
            checkbox complete = false
        }

        div Step (hidden=true) {
            string name = ""
            list StepTasks (entry=<../Task>)
            int complete_tasks = $(StepTasks.filter(|x| x/complete).count())
            int total_tasks = $(StepTasks.count())
        }

        list Steps (entry=<Step>) {
            - {
                string name = "Step A"
                list StepTasks (entry=<../Task>) {
                    - { string task_description = "A1" checkbox complete = true }
                    - { string task_description = "A2" checkbox complete = false }
                }
            }
            - {
                string name = "Step B"
                list StepTasks (entry=<../Task>) {
                    - { string task_description = "B1" checkbox complete = true }
                    - { string task_description = "B2" checkbox complete = true }
                    - { string task_description = "B3" checkbox complete = false }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the Steps list among top-level nodes
        let steps = nodes
            .iter()
            .find(|n| n.name == "Steps")
            .expect("Steps list not found at root");
        assert_eq!(steps.node_type, "list");
        assert_eq!(steps.name, "Steps");
        assert_eq!(steps.children.len(), 2);

        // First step instance should have 2 StepTasks
        let step_a = &steps.children[0];
        let a_steptasks = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "StepTasks")
            .unwrap();
        assert_eq!(a_steptasks.children.len(), 2);
        assert_eq!(a_steptasks.get_accessible_children().len(), 2);
        let a_complete = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete_tasks")
            .unwrap();
        let a_total = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_tasks")
            .unwrap();
        assert_eq!(
            a_complete.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Integer(1))
        );
        assert_eq!(
            a_total.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Integer(2))
        );

        // Second step instance should have 3 StepTasks
        let step_b = &steps.children[1];
        let b_steptasks = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "StepTasks")
            .unwrap();
        assert_eq!(b_steptasks.children.len(), 3);
        assert_eq!(b_steptasks.get_accessible_children().len(), 3);
        let b_complete = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete_tasks")
            .unwrap();
        let b_total = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_tasks")
            .unwrap();
        assert_eq!(
            b_complete.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Integer(2))
        );
        assert_eq!(
            b_total.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Integer(3))
        );
    }

    #[test]
    fn test_pipeline_filter_count_with_wrapper_div() {
        // A field under an unnamed div is the entry's own, `x/complete`; one under a named div is
        // read through it, `x/card/complete`.
        let input = r#"
        div Root {
            list Items {
                - { div card { checkbox complete = true } }
                - { div { checkbox complete = false } }
                - { div card { checkbox complete = true } }
            }
            int done = $(Items.filter(|x| x/card/complete).count())
            int open = $(Items.filter(|x| x/complete == false).count())
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let done = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "done")
            .unwrap();
        let computed = done.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(2));
        let open = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "open")
            .unwrap();
        assert_eq!(open.parameters.get(marks::COMPUTED_VALUE).cloned(), Some(OverseerValue::Integer(1)));
    }

    #[test]
    fn test_latest_timestamp_via_history_filter_map_max() {
        // Verify that max() works on timestamps to compute latest record time for an exercise id
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                int id = 2
                timestamp last_done = $(/History.filter(|x| x/eid == ../id).map(|x| x/time).max())
            }
            div ExerciseRecord (hidden=true) {
                int eid = 0
                timestamp time = now()
            }
            list History (entry=<ExerciseRecord>) {
                - { int eid = 1 timestamp time = "2025-08-10T19:33:55.706634+00:00" }
                - { int eid = 2 timestamp time = "2025-08-12T09:20:47.374048300+00:00" }
                - { int eid = 2 timestamp time = "2025-08-12T10:53:02.760779800+00:00" }
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let ex = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Exercise")
            .unwrap();
        let last_done = ex
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "last_done")
            .unwrap();
        let computed = last_done
            .parameters
            .get(marks::COMPUTED_VALUE)
            .cloned()
            .unwrap();
        assert_eq!(
            computed,
            OverseerValue::String("2025-08-12T10:53:02.760779800+00:00".to_string())
        );
    }

    #[test]
    fn test_circular_dependency_yields_null() {
        let input = r#"
        div Root {
            int a = $(b)
            int b = $(a)
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let a = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "a")
            .unwrap();
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        // Both should resolve to Null due to cycle
        assert_eq!(
            a.parameters.get(marks::COMPUTED_VALUE).cloned(),
            Some(OverseerValue::Null)
        );
        assert_eq!(
            b.parameters.get(marks::COMPUTED_VALUE).cloned(),
            Some(OverseerValue::Null)
        );
    }

    #[test]
    fn test_fallback_used_when_value_null() {
        let input = r#"
        div Root {
            string name (fallback="Untitled") = null
            string shown = $(name)
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let name = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "name")
            .unwrap();
        // Effective value should use fallback
        let eff = name
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| name.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned();
        assert_eq!(eff, Some(OverseerValue::String("Untitled".to_string())));
        // And the dependent should see the same string
        let shown = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "shown")
            .unwrap();
        assert_eq!(
            shown.parameters.get(marks::COMPUTED_VALUE).cloned(),
            Some(OverseerValue::String("Untitled".to_string()))
        );
    }

    #[test]
    fn test_elvis_operator_shortcut() {
        let input = r#"
        div Root {
            string a = null
            string b = $(a ?: "x")
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        assert_eq!(
            b.parameters.get(marks::COMPUTED_VALUE).cloned(),
            Some(OverseerValue::String("x".to_string()))
        );
    }

    #[test]
    fn test_elvis_with_false_boolean_falls_back() {
        let content = r#"
        div Root {
            bool a = false
            string b = $(a ?: "x")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| b.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "x"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_zero_integer_falls_back() {
        let content = r#"
        div Root {
            int a = 0
            int b = $(a ?: 42)
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| b.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned();
        match eff {
            Some(OverseerValue::Integer(i)) => assert_eq!(i, 42),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_empty_string_falls_back() {
        let content = r#"
        div Root {
            string a = ""
            string b = $(a ?: "fallback")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| b.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "fallback"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_nonempty_string_keeps_value() {
        let content = r#"
        div Root {
            string a = "hello"
            string b = $(a ?: "fallback")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| b.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "hello"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_top_level_reference_and_path_multiplication() {
        // Verifies: int a1 = $(b1*D/c1) resolves at the document root
        let input = r#"
        div Root {
            int a1 = $(b1*D/c1)
            int b1 = 2
            div D { int c1 = 10 }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let a1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "a1")
            .unwrap();
        let v = a1.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(v, OverseerValue::Integer(20));
    }

    #[test]
    fn test_mealcalc_calories_fallback_uses_nested_path() {
        // Minimal repro of weight_tracker MealCalc scenario
        let input = r#"
        div MealCalc {
            float calories (fallback=$(item*per_item/cal)) = null
            int item = 1
            div per_item {
                int cal (fallback=$(weight)) = null
                float weight = 100
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let meal = &nodes[0];
        let calories = meal
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "calories")
            .unwrap();
        // Effective value should come from fallback: item(1) * per_item/cal(100) = 100
        let eff = calories
            .parameters
            .get(marks::COMPUTED_VALUE)
            .or_else(|| calories.parameters.get(marks::COMPUTED_FALLBACK))
            .cloned()
            .unwrap();
        match eff {
            OverseerValue::Integer(i) => assert_eq!(i, 100),
            OverseerValue::Float(f) => assert!((f - 100.0).abs() < 1e-9),
            other => panic!("unexpected value for calories: {:?}", other),
        }
    }

    #[test]
    fn test_top_level_roots_field_and_path_resolution() {
        // Reproduce examples/basic/fallback_formulas.os top-level case (no enclosing container)
        let input = r#"
        int a1 = $(b1*D/c1)
        int b1 = 2
        div D { int c1 = 10 }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        // Find the 'a1' node among top-level roots
        let a1 = nodes
            .iter()
            .find(|n| n.name == "a1")
            .expect("a1 not found at root");
        let v = a1.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap();
        assert_eq!(v, OverseerValue::Integer(20));
    }

    #[test]
    fn test_date_add_days_on_date_and_timestamp() {
        let input = r#"
        div Root {
            date d1 = $(date_add_days("2024-08-10", 2))
            timestamp t1 = $(date_add_days("2024-08-10T05:30:00Z", 1))
            date d2 = $(date_add_days("2024-08-10", -10))
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let d1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "d1")
            .unwrap();
        let t1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "t1")
            .unwrap();
        let d2 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "d2")
            .unwrap();
        assert_eq!(
            d1.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Date("2024-08-12".to_string()))
        );
        match t1.parameters.get(marks::COMPUTED_VALUE).cloned().unwrap() {
            OverseerValue::Timestamp(s) => assert!(s.starts_with("2024-08-11T")),
            other => panic!("unexpected: {:?}", other),
        }
        assert_eq!(
            d2.parameters.get(marks::COMPUTED_VALUE),
            Some(&OverseerValue::Date("2024-07-31".to_string()))
        );
    }
}

#[cfg(test)]
mod documented {
    use super::super::functions::FUNCTIONS;
    use super::super::methods::METHODS;
    use std::collections::BTreeSet;

    const SPECIFICATION: &str = include_str!("../../../overseer_syntax_specification.md");
    const REFERENCE: &str = include_str!("../../../.claude/skills/overseer-documents/reference.md");

    /// The names called in the first column of the table that starts at the first row of `text`.
    fn names_in_the_table(text: &str) -> BTreeSet<&str> {
        let rows = text.lines().map(str::trim).skip_while(|line| !line.starts_with('|'));
        rows.take_while(|line| line.starts_with('|'))
            .filter_map(|row| row.split(" | ").next())
            // What stands in backticks is every second piece.
            .flat_map(|column| column.split('`').skip(1).step_by(2))
            .filter_map(|call| call.split_once('(').map(|(name, _)| name))
            .collect()
    }

    fn after<'t>(text: &'t str, heading: &str) -> &'t str {
        text.split_once(heading).unwrap_or_else(|| panic!("no {heading:?}")).1
    }

    #[test]
    fn every_function_is_in_the_documentation_and_nothing_else_is() {
        let functions: BTreeSet<&str> = FUNCTIONS.iter().map(|function| function.name).collect();
        assert_eq!(functions.len(), FUNCTIONS.len(), "two functions have one name");
        assert_eq!(names_in_the_table(after(SPECIFICATION, "#### Functions:")), functions, "the specification");
        assert_eq!(names_in_the_table(after(REFERENCE, "## Formula functions")), functions, "the skill's reference");
    }

    #[test]
    fn every_list_method_is_in_the_documentation_and_nothing_else_is() {
        let names = || METHODS.iter().flat_map(|method| method.names.iter().copied());
        let methods: BTreeSet<&str> = names().collect();
        assert_eq!(methods.len(), names().count(), "two methods have one name");
        // The lists' own, the grid's and the calendar's.
        let specified: BTreeSet<&str> = SPECIFICATION
            .match_indices("| method | |")
            .flat_map(|(at, _)| names_in_the_table(&SPECIFICATION[at..]))
            .collect();
        assert_eq!(specified, methods, "the specification");
        assert_eq!(names_in_the_table(after(REFERENCE, "## List methods")), methods, "the skill's reference");
    }
}

#[cfg(test)]
mod passes {
    use super::*;
    use super::super::pass::enter;
    use super::super::{EvaluationContext, Pass, Reads};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    /// `int n = $(<formula>)` beside `int x = 7`, in `div a`.
    fn document(formula: &str) -> Vec<OverseerNode> {
        let text = format!("div a {{\n    int x = 7\n    int n = $({formula})\n}}\n");
        crate::parser::parse_document(&text).unwrap().1
    }

    fn path(name: &str) -> [String; 2] {
        ["a".to_string(), name.to_string()]
    }

    #[test]
    fn a_pass_begun_in_the_middle_of_another_leaves_it_its_answers_and_its_document() {
        let (outer, inner) = (document("../x + 1"), document("../x + 2"));
        let pass = Pass::over(&outer);
        let reads = Reads::of(&pass, &outer);
        let field = &outer[0].children[1];
        let key = ("a/n".to_string(), "../x + 1".to_string());
        assert!(matches!(FormulaEvaluator::value_of_node(field, &reads), Some(OverseerValue::Integer(8))));
        assert!(FormulaEvaluator::memo_lookup(&reads, &key).is_some(), "nothing was kept to begin with");
        {
            let other = Pass::over(&inner);
            let theirs = Reads::of(&other, &inner);
            let value = FormulaEvaluator::value_of_node(&inner[0].children[1], &theirs);
            assert!(matches!(value, Some(OverseerValue::Integer(9))), "{value:?}");
            assert!(FormulaEvaluator::memo_lookup(&theirs, &key).is_none(), "the inner pass sees the outer's answer");
        }
        assert!(FormulaEvaluator::memo_lookup(&reads, &key).is_some(), "the inner pass took the outer's answers");
        let found = FormulaEvaluator::path_in_pass(field, &reads).map(|(_, path)| path);
        assert_eq!(found, Some(path("n").to_vec()), "the inner pass took the outer's document");
    }

    #[test]
    fn the_same_path_and_formula_in_a_document_worked_out_meanwhile_is_no_circle() {
        let (outer, inner) = (document("../x + 1"), document("../x + 1"));
        let pass = Pass::over(&outer);
        let reads = Reads::of(&pass, &outer);
        let context = EvaluationContext::at_path(path("n").to_vec(), &outer, reads.clone());
        let key = FormulaEvaluator::guard_key(&context.node_path, "../x + 1");
        let _under_way = enter(&reads.under_way().formulas, &key).unwrap();
        let read = FormulaEvaluator::work_out_once(&path("n"), "value", &reads, || {
            // A circle in its own pass, and an answer in the other's.
            assert!(matches!(FormulaEvaluator::evaluate_formula("../x + 1", &context), Ok(OverseerValue::Null)));
            assert!(FormulaEvaluator::work_out_once(&path("n"), "value", &reads, || Ok(OverseerValue::Null)).is_none());
            let other = Pass::over(&inner);
            let theirs = Reads::of(&other, &inner);
            Ok(FormulaEvaluator::value_of_node(&inner[0].children[1], &theirs).unwrap_or(OverseerValue::Null))
        });
        assert!(matches!(read, Some(OverseerValue::Integer(8))), "{read:?}");
    }

    #[test]
    fn a_circle_ends_with_no_pass_to_say_so() {
        let nodes = crate::parser::parse_document("div a {\n    int x = $(../n + 1)\n    int n = $(../x + 1)\n}\n").unwrap().1;
        let value = FormulaEvaluator::get_effective_value_for_node(&nodes[0].children[1], &path("n"), &nodes);
        assert!(value.is_ok(), "{value:?}");
    }

    #[test]
    fn a_value_whose_working_out_panicked_is_no_circle_afterwards() {
        let reads = Reads::alone();
        let path = path("b");
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            FormulaEvaluator::work_out_once(&path, "value", &reads, || panic!("on purpose"))
        }));
        assert!(outcome.is_err());
        let again = FormulaEvaluator::work_out_once(&path, "value", &reads, || Ok(OverseerValue::Integer(7)));
        assert!(matches!(again, Some(OverseerValue::Integer(7))), "{again:?}");
    }
}

/// The same numbers on every run and every machine.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.roll(all.len())]
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.roll(n) == 0
    }
}

/// A formula out of names, numbers, operators and calls, most of them about nothing.
fn formula(dice: &mut Dice, names: &[&str], deep: usize) -> String {
    if deep == 0 || dice.one_in(4) {
        return dice.of(names).to_string();
    }
    let inner = |dice: &mut Dice| formula(dice, names, deep - 1);
    match dice.roll(8) {
        0..=2 => format!("{} {} {}", inner(dice), dice.of(&["+", "-", "*", "/", "%"]), inner(dice)),
        3 => format!("({} {} {})", inner(dice), dice.of(&["==", "<", ">=", "!=", "&&", "||"]), inner(dice)),
        4 => format!("({} ? {} : {})", inner(dice), inner(dice), inner(dice)),
        5 => format!("({} ?: {})", inner(dice), inner(dice)),
        6 => format!("{}({})", dice.of(&["-", "!", "round", "abs", "floor", ""]), inner(dice)),
        _ => format!("{}({}, {})", dice.of(&["round", "date_add", "replace", "left", "random", "days_since"]), inner(dice), inner(dice)),
    }
}

#[test]
fn any_formula_has_an_answer_or_says_what_is_wrong() {
    let source = "div d {\n    int i = 3\n    string s = \"añb\"\n    float f = 1.5\n    bool b = true\n    date day = 2026-02-28\n    list L {\n        - 1\n        - 2\n    }\n}\n";
    let nodes = crate::app_api::load_document(source.to_string()).unwrap();
    let names = [
        "i", "s", "f", "b", "day", "L", "0", "-1", "2.5", "\"\"", "\"é%\"", "true", "inf", "nan", "9223372036854775807", "1e308",
        "L.count()", "L.sum()", "L.at(-1)", "L.first()", "L.map(|x| x / 0)", "L.filter(|x| x > 1)", "L.at(9223372036854775807)",
        "s.left(-1)", "s.length()", "L.reduce(|a, x| a + x, 0)", "../nothing", "L.join(s)", "today()", "now()",
    ];
    let functions: Vec<&str> = super::functions::FUNCTIONS.iter().map(|f| f.name).collect();
    let methods: Vec<&str> = super::methods::METHODS.iter().flat_map(|m| m.names).copied().collect();
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let context = EvaluationContext::new_with_current(&nodes[0], vec!["d".to_string()], &nodes);
    for _ in 0..20_000 {
        let deep = 1 + dice.roll(4);
        let mut text = formula(&mut dice, &names, deep);
        let arguments = |dice: &mut Dice| (0..dice.roll(4)).map(|_| dice.of(&names)).collect::<Vec<_>>().join(", ");
        match dice.roll(3) {
            0 => text = format!("{}({})", dice.of(&functions), arguments(&mut dice)),
            1 => text = format!("{}.{}({})", dice.of(&["L", "s", "i", "day"]), dice.of(&methods), arguments(&mut dice)),
            _ => {}
        }
        // An answer or an error; a panic fails the test, and says which formula it was.
        let asked = std::panic::AssertUnwindSafe(|| FormulaEvaluator::evaluate_formula(&text, &context));
        assert!(std::panic::catch_unwind(asked).is_ok(), "panicked: {}", text);
    }
}
