//! `pow(x, y)`, `exp(x)` and `ln(x)`: the maths a rating, a growth or a decay is worked out with.
//! What has no real result is refused with a reason, never handed on as NaN or an infinity.

use crate::common::shared;
use overseer::app_api;
use overseer::formula_evaluator::{EvaluationContext, FormulaEvaluator};
use overseer::types::{OverseerNode, OverseerValue};

fn eval(formula: &str) -> Result<OverseerValue, String> {
    let root = vec![OverseerNode::new_with_type("tab".to_string(), Some("t".to_string()))];
    let context = EvaluationContext::new(vec!["t".to_string()], &root);
    FormulaEvaluator::evaluate_formula(formula, &context).map_err(|e| e.to_string())
}

fn num(formula: &str) -> f64 {
    match eval(formula).expect(formula) {
        OverseerValue::Integer(i) => i as f64,
        OverseerValue::Float(f) => f,
        other => panic!("{formula} is not a number: {other:?}"),
    }
}

fn refused(formula: &str, says: &str) {
    match eval(formula) {
        Err(e) => assert!(e.contains(says), "{formula}: {e} does not say {says:?}"),
        Ok(v) => panic!("{formula} gave {v:?}"),
    }
}

fn find(nodes: &[OverseerNode], name: &str) -> Option<OverseerValue> {
    for n in nodes {
        if n.name == name {
            return n
                .parameters
                .get("_computed_value")
                .or(n.parameters.get("value"))
                .cloned();
        }
        if let Some(v) = find(&n.children, name) {
            return Some(v);
        }
    }
    None
}

#[test]
fn a_whole_power_is_a_whole_number() {
    let _shared = shared();
    assert_eq!(eval("pow(10, 2)").unwrap(), OverseerValue::Integer(100));
    assert_eq!(eval("pow(2, -1)").unwrap(), OverseerValue::Float(0.5));
    assert_eq!(eval("pow(-2, 3)").unwrap(), OverseerValue::Integer(-8));
}

#[test]
fn powers_logarithms_and_exponents_give_what_maths_does() {
    let _shared = shared();
    assert!((num("pow(2, 0.5)") - 2f64.sqrt()).abs() < 1e-12);
    assert_eq!(num("exp(0)"), 1.0);
    assert!((num("exp(1)") - std::f64::consts::E).abs() < 1e-12);
    assert!((num("ln(exp(2))") - 2.0).abs() < 1e-12);
    assert_eq!(num("ln(1)"), 0.0);
    assert!((num("pow(10, 1 / 2) * 2") - 2.0 * 10f64.sqrt()).abs() < 1e-12);
}

#[test]
fn an_expected_score_is_worked_out_from_two_fields() {
    let _shared = shared();
    let text = "tab t (label=\"T\") {
    int a = 1200
    int b = 1000
    float e = $(1 / (1 + pow(10, (b - a) / 400)))
}
";
    let nodes = app_api::load_document(text.to_string()).expect("load");
    let e = match find(&nodes, "e").expect("no e") {
        OverseerValue::Float(f) => f,
        other => panic!("not a float: {other:?}"),
    };
    assert!((e - 1.0 / (1.0 + 10f64.powf(-0.5))).abs() < 1e-12, "{e}");
}

#[test]
fn what_has_no_real_result_is_refused_with_a_reason() {
    let _shared = shared();
    refused("ln(0)", "above 0");
    refused("ln(-1)", "above 0");
    refused("pow(-8, 1 / 3)", "negative");
    refused("pow(0, -1)", "negative power");
    refused("exp(1000)", "too large");
    refused("pow(10, 400)", "too large");
}

#[test]
fn a_wrong_count_or_a_word_is_refused() {
    let _shared = shared();
    refused("pow(2)", "pow(x, y) takes exactly 2 arguments");
    refused("exp(1, 2)", "exp(x) takes exactly 1 argument");
    refused("ln()", "ln(x) takes exactly 1 argument");
    refused("ln(\"10\")", "ln(x) takes one number");
}
