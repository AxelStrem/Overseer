//! What a change reaches is worked out in one pass, as an open is: the nodes that read something
//! in doubt are worked out once more, and the passes over everything the change reached go on
//! only if one of those moved. And the charts are worked out once, at the end of that, wherever
//! the change came from - an edit, a press, an entry added, a step of a calendar - with what they
//! read past a window brought in.

use crate::common::serial;
use overseer::app_api;
use overseer::resolver;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::json;

fn root_with(text: &str, tag: &str) -> (std::path::PathBuf, DocumentRoot) {
    let root = std::env::temp_dir().join(format!("overseer_settle_once_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), text).unwrap();
    let service = DocumentRoot::new(&root).expect("open the root");
    (root, service)
}

fn forget_everything() {
    overseer::viewstate::forget_all();
    app_api::forget_baseline();
    resolver::forget_guesses();
}

fn number(nodes: &[OverseerNode], address: &str) -> Option<f64> {
    let node = overseer::addressing::find(nodes, address).unwrap_or_else(|| panic!("nothing at {}", address));
    match node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")) {
        Some(OverseerValue::Integer(i)) => Some(*i as f64),
        Some(OverseerValue::Float(f)) => Some(*f),
        _ => None,
    }
}

/// The points a plot was drawn with, as `[x, y]` pairs.
fn series(nodes: &[OverseerNode], plot: &str) -> Vec<(f64, f64)> {
    let node = overseer::addressing::find(nodes, plot).unwrap_or_else(|| panic!("nothing at {}", plot));
    let Some(OverseerValue::String(json)) = node.parameters.get("_computed_series") else {
        panic!("{} was drawn with no series", plot);
    };
    let points: Vec<serde_json::Value> = serde_json::from_str(json).expect("a series is JSON");
    points
        .iter()
        .map(|p| match p {
            serde_json::Value::Array(xy) => (xy[0].as_f64().unwrap(), xy[1].as_f64().unwrap()),
            serde_json::Value::Object(xy) => (xy["x"].as_f64().unwrap(), xy["y"].as_f64().unwrap()),
            other => panic!("a point is {:?}", other),
        })
        .collect()
}

/// `early` reads `holder`'s `cap` before the pass gets to it: the read is in doubt, and works the
/// parameter's formula out where `early` is - which comes to what it comes to in `holder`, so
/// nothing moves when `early` is worked out again.
const DOUBTED: &str = r#"tab t (label="T", mutable=true) {
    int base = 2
    list Rows {
        - {
            - int n = $(/t/base * 1)
        }
        - {
            - int n = $(/t/base * 2)
        }
        - {
            - int n = $(/t/base * 3)
        }
    }
    int early = $(holder/cap + base)
    div holder (cap=$(base + 1)) {
        string note = "held"
    }
    int total = $(Rows.sum(|r| r/n))
}
"#;

#[test]
fn an_edit_whose_reads_in_doubt_held_takes_one_pass() {
    let _serial = serial();
    forget_everything();
    let (root, _service) = root_with(DOUBTED, "doubt");
    let file = root.join("d.os");
    let nodes = app_api::load_document(DOUBTED.to_string()).expect("open");
    assert_eq!(number(&nodes, "t/early"), Some(5.0));

    let doubts = overseer::formula_evaluator::FormulaEvaluator::doubts();
    let field = overseer::addressing::name_path(&nodes, "t/base").unwrap();
    let w: app_api::ValueWrite =
        serde_json::from_value(json!({ "node_path": field, "value": OverseerValue::Integer(5) })).unwrap();
    app_api::write_values_at(&file.to_string_lossy(), "d.os", vec![w], "s").expect("the write");
    assert!(
        overseer::formula_evaluator::FormulaEvaluator::doubts() > doubts,
        "nothing read in doubt, so this says nothing about what a doubt costs"
    );
    assert_eq!(resolver::passes_taken(), 1, "the edit went over everything it reached twice");

    let after = app_api::load_document(std::fs::read_to_string(&file).unwrap()).expect("open after");
    assert_eq!(number(&after, "t/early"), Some(11.0), "cap's 6 and base's 5");
    assert_eq!(number(&after, "t/total"), Some(30.0));
}

/// The same, but `holder` has a `base` of its own, so the formula worked out where `early` is
/// comes to something else than in `holder`: the passes go on, and `early` comes out as a fresh
/// open gives it.
#[test]
fn an_edit_whose_reads_in_doubt_moved_is_settled_by_more_passes() {
    let _serial = serial();
    forget_everything();
    let text = DOUBTED.replace("string note = \"held\"", "int base = 100");
    let (root, service) = root_with(&text, "doubtmoved");
    let nodes = service.open_for("someone", "d.os").expect("open");
    assert_eq!(number(&nodes, "t/early"), Some(103.0), "holder's 101 and base's 2");

    let doubts = overseer::formula_evaluator::FormulaEvaluator::doubts();
    let field = overseer::addressing::name_path(&nodes, "t/base").unwrap();
    let w: app_api::ValueWrite =
        serde_json::from_value(json!({ "node_path": field, "value": OverseerValue::Integer(5) })).unwrap();
    app_api::write_values_at(&root.join("d.os").to_string_lossy(), "d.os", vec![w], "s").expect("the write");
    assert!(overseer::formula_evaluator::FormulaEvaluator::doubts() > doubts, "nothing read in doubt");
    let after = service.open_for("someone", "d.os").expect("open after");
    assert_eq!(number(&after, "t/early"), Some(106.0), "holder's 101 and base's 5");
}

const CHARTED: &str = r#"tab t (label="T", mutable=true) {
    div (hidden=true) {
        div Row {
            int n = 0
            int v = 0
        }
    }
    int scale = 1
    list Rows (entry=<Row>) {
        - {
            - n = 1
            - v = 10
        }
        - {
            - n = 2
            - v = 20
        }
    }
    chart Line (kind="line") {
        plot values (source="/t/Rows", x=$(|r| r/n), y=$(|r| r/v * /t/scale))
    }
    button Double (label="Double") {
        on click {
            set (path="/t/scale") = $(/t/scale * 2)
        }
    }
    button Add (label="Add") {
        on click {
            append (list="/t/Rows") {
                - n = $(/t/Rows.count() + 1)
                - v = 30
            }
        }
    }
}
"#;

fn press(service: &DocumentRoot, nodes: &[OverseerNode], button: &str) {
    let path = overseer::addressing::name_path(nodes, button).expect("the button");
    service
        .command_for("someone", Some("d.os"), "run_overseer_event", &json!({ "node_path": path, "event_name": "click" }))
        .expect("the press was refused");
}

#[test]
fn a_chart_is_drawn_with_what_an_edit_wrote() {
    let _serial = serial();
    forget_everything();
    let (root, service) = root_with(CHARTED, "chartedit");
    let nodes = service.open_for("someone", "d.os").expect("open");
    assert_eq!(series(&nodes, "t/Line/values"), vec![(1.0, 10.0), (2.0, 20.0)]);

    let field = overseer::addressing::name_path(&nodes, "t/scale").unwrap();
    let w: app_api::ValueWrite =
        serde_json::from_value(json!({ "node_path": field, "value": OverseerValue::Integer(3) })).unwrap();
    app_api::write_values_at(&root.join("d.os").to_string_lossy(), "d.os", vec![w], "s").expect("the write");
    let after = service.open_for("someone", "d.os").expect("open after");
    assert_eq!(series(&after, "t/Line/values"), vec![(1.0, 30.0), (2.0, 60.0)]);
}

#[test]
fn a_chart_is_drawn_with_what_a_press_wrote() {
    let _serial = serial();
    forget_everything();
    let (_root, service) = root_with(CHARTED, "chartpress");
    let nodes = service.open_for("someone", "d.os").expect("open");
    press(&service, &nodes, "t/Double");
    let after = service.open_for("someone", "d.os").expect("open after");
    assert_eq!(series(&after, "t/Line/values"), vec![(1.0, 20.0), (2.0, 40.0)]);
}

#[test]
fn a_chart_is_drawn_with_an_entry_a_press_added() {
    let _serial = serial();
    forget_everything();
    let (_root, service) = root_with(CHARTED, "chartadd");
    let nodes = service.open_for("someone", "d.os").expect("open");
    press(&service, &nodes, "t/Add");
    let after = service.open_for("someone", "d.os").expect("open after");
    assert_eq!(series(&after, "t/Line/values"), vec![(1.0, 10.0), (2.0, 20.0), (3.0, 30.0)]);
}

/// A calendar showing one day of twenty, and a chart of the three days up to the one shown: its
/// series reads days out of the calendar's window, which a step changes.
fn trend(showing: &str) -> String {
    let mut days = String::new();
    for n in 1..=20 {
        days.push_str(&format!("        - 2026-07-{n:02} {{\n            - logged = {}\n        }}\n", n * 100));
    }
    format!(
        r##"tab t (label="T", mutable=true) {{
    div (hidden=true) {{
        div Day {{
            int logged = 0
        }}
        div Back {{
            int n = 0
        }}
    }}
    date showing (mutable="guarded") = "{showing}"
    calendar Days (entry=<Day>, period="day", at=$(/t/showing), view="day") {{
{days}    }}
    list Offsets (entry=<Back>) {{
        - {{
            - n = 0
        }}
        - {{
            - n = 1
        }}
        - {{
            - n = 2
        }}
    }}
    chart Trend (kind="line") {{
        plot logged (source="/t/Offsets", x=$(|o| o/n), y=$(|o| /t/Days.at(date_add_days(/t/showing, 0 - o/n))/logged))
    }}
    button Prev (label="Prev") {{
        on click {{
            set (path="/t/showing") = $(date_add_days(/t/showing, -1))
        }}
    }}
}}
"##
    )
}

#[test]
fn a_chart_reading_past_a_calendars_window_is_drawn_with_the_days_a_step_brings_in() {
    let _serial = serial();
    forget_everything();
    let (_root, service) = root_with(&trend("2026-07-10"), "charttrend");
    service.open_for("someone", "d.os").expect("open");
    let nodes = service.open_for("someone", "d.os").expect("open again");
    assert_eq!(series(&nodes, "t/Trend/logged"), vec![(0.0, 1000.0), (1.0, 900.0), (2.0, 800.0)]);
    for _ in 0..3 {
        let nodes = service.open_for("someone", "d.os").expect("open");
        press(&service, &nodes, "t/Prev");
    }
    let after = service.open_for("someone", "d.os").expect("open after");
    assert_eq!(series(&after, "t/Trend/logged"), vec![(0.0, 700.0), (1.0, 600.0), (2.0, 500.0)]);

    forget_everything();
    let (_root, fresh) = root_with(&trend("2026-07-07"), "charttrendfresh");
    let fresh = fresh.open_for("someone else", "d.os").expect("open");
    assert_eq!(series(&after, "t/Trend/logged"), series(&fresh, "t/Trend/logged"));
}
