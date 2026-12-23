//! The calendar's header and its next two weeks read days the shown month may not hold: today when
//! another month is shown, and the days after the month's last week. A day nothing holds has
//! nothing on it, so they said `**** on today` and left out the events of the new year.

use crate::common::serial;
use overseer::docmgr::manager::DocumentManager;
use overseer::formula_evaluator::FormulaEvaluator;
use overseer::types::*;
use overseer::{addressing, app_api};

fn says(nodes: &[OverseerNode], address: &str) -> OverseerValue {
    let node = addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {address}"));
    node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")).cloned().unwrap_or(OverseerValue::Null)
}

#[test]
fn the_days_ahead_are_counted_whichever_month_is_shown() {
    let _serial = serial();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/calendar/calendar.os");
    let text = std::fs::read_to_string(&file).unwrap();
    // The month shown is the viewer's, never the file's: said here as their view would say it.
    let another_month = text.replacen("{\n", "{\n    - showing = \"2027-06-01\"\n", 1);
    FormulaEvaluator::set_time_override(Some("2026-12-23T12:00:00Z".parse().unwrap()));
    for text in [text, another_month] {
        app_api::forget_baseline();
        let nodes = DocumentManager::with_document_file(Some(file.clone()), || app_api::load_document(text).unwrap());
        let counts: Vec<OverseerValue> =
            (1..=14).map(|n| says(&nodes, &format!("schedule/Ahead/[{}]/count", n - 1))).collect();
        assert!(counts.iter().all(|count| matches!(count, OverseerValue::Integer(_))), "{counts:?}");
        // Rent, on the first of the month.
        assert_eq!(counts[9], OverseerValue::Integer(1));
        let OverseerValue::String(today) = says(&nodes, "schedule/today_line") else { panic!("no line for today") };
        assert!(today.ends_with("**1** on today"), "{today}");
    }
    FormulaEvaluator::set_time_override(None);
}
