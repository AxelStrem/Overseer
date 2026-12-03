//! A press that steps the day a calendar shows moves its range, and the days in view are others.
//! The calendar is made again where it is, the days that came into view are made from its
//! template, and only what reads the calendar or those days is worked out - not the whole
//! document, which cost a food tracker as much as opening it. What comes out is what working the
//! whole document out gives, and what a fresh open of the stepped day reads.

use crate::common::serial;
use overseer::resolver;
use overseer::server::DocumentRoot;
use overseer::types::{OverseerNode, OverseerValue};
use serde_json::json;

/// Twenty written days and a calendar showing one; a row of the seven days from `first`, which
/// reads each day and marks the one shown, as the food tracker's grid of weeks does; a view of the
/// four days up to the one shown; a summer of squares coloured by what each day logged; and
/// buttons stepping the day shown by one, and the day and the row together by a week.
fn doc(showing: &str, first: &str) -> String {
    let mut days = String::new();
    for n in 1..=20 {
        days.push_str(&format!(
            "        - 2026-07-{n:02} {{\n            - logged = {logged}\n            list intake {{\n                - {{\n                    - calories = {logged}\n                }}\n            }}\n        }}\n",
            logged = n * 100
        ));
    }
    format!(
        r##"tab t (label="T", mutable=true) {{
    div (hidden=true) {{
        div Meal {{
            int calories = 0
        }}
        div Day {{
            int logged = 0
            list intake (entry=<Meal>) {{ }}
            int eaten = $(intake.sum(|m| m/calories))
            bool shown = $(same_day(date(), /t/showing))
        }}
        <Day> Square (background-color=$(logged > 1000 ? "#e5534b" : "#30a14e")) {{
            context theme {{
                - backdrop (base=none) {{
                    - mark {{
                        - kind = "icon"
                        - source = $(logged > 1500 ? "star" : "")
                    }}
                }}
            }}
        }}
        div Around {{
            string when = $(day(date_add_days(/t/first, column())))
            int eaten = $(/t/Days.at(when)/eaten)
            bool chosen = $(same_day(when, /t/showing))
        }}
    }}

    date showing (mutable="guarded") = "{showing}"
    date first (mutable="guarded") = "{first}"

    calendar Days (entry=<Day>, period="day", at=$(/t/showing), view="day") {{
{days}    }}

    int in_view = $(Days.cells().sum(|d| d/eaten))
    int counted = $(Days.cells().count())

    grid Row (entry=<Around>, columns=7, rows=1) {{ }}

    calendar Recent (of="/t/Days", from=$(date_add_days(/t/showing, -3)), to=$(/t/showing), view="agenda")
    calendar Summer (of="/t/Days", entry=<Square>, from="2026-06-01", to="2026-08-31", view="year")

    button Prev (label="Prev") {{
        on click {{
            set (path="/t/showing") = $(date_add_days(/t/showing, -1))
        }}
    }}
    button Next (label="Next") {{
        on click {{
            set (path="/t/showing") = $(date_add_days(/t/showing, 1))
        }}
    }}
    button Back (label="A week back") {{
        on click {{
            set (path="/t/showing") = $(date_add_days(/t/showing, -7))
            set (path="/t/first") = $(date_add_days(/t/first, -7))
        }}
    }}
}}
"##
    )
}

fn root_with(text: &str, tag: &str) -> DocumentRoot {
    let root = std::env::temp_dir().join(format!("overseer_calstep_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("d.os"), text).unwrap();
    DocumentRoot::new(&root).expect("open the root")
}

fn forget_everything() {
    overseer::viewstate::forget_all();
    overseer::app_api::forget_baseline();
    resolver::forget_guesses();
}

/// The document as `someone` sees it after opening it twice - so the second open holds what the
/// first reached, as a document a person has been looking at does - and pressing each of
/// `buttons` in turn; and how many times the presses worked the document out whole.
fn stepped(start: &str, buttons: &[&str], tag: &str) -> (Vec<OverseerNode>, usize) {
    forget_everything();
    let service = root_with(&doc(start, "2026-07-06"), tag);
    service.open_for("someone", "d.os").expect("open");
    let nodes = service.open_for("someone", "d.os").expect("open again");
    let whole = resolver::times_worked_out_whole();
    for button in buttons {
        let path = overseer::addressing::name_path(&nodes, &format!("t/{button}")).expect("the button");
        service
            .command_for("someone", Some("d.os"), "run_overseer_event", &json!({ "node_path": path, "event_name": "click" }))
            .expect("the press was refused");
    }
    let worked_out_whole = resolver::times_worked_out_whole() - whole;
    (service.open_for("someone", "d.os").expect("open after"), worked_out_whole)
}

/// The same presses, with the document worked out whole whenever the calendar moves.
fn stepped_whole(start: &str, buttons: &[&str], tag: &str) -> Vec<OverseerNode> {
    resolver::working_calendars_out_whole(|| stepped(start, buttons, tag).0)
}

/// What a fresh open of the document showing `day`, its row from `first`, gives.
fn fresh(day: &str, first: &str, tag: &str) -> Vec<OverseerNode> {
    forget_everything();
    root_with(&doc(day, first), tag).open_for("someone else", "d.os").expect("open")
}

/// The document as JSON, but for the guarded dates - a viewer's value is held otherwise than one
/// the text writes, and everything that reads them is what is compared - and for which reading
/// of a text each node came from.
fn as_json(nodes: &[OverseerNode]) -> serde_json::Value {
    fn without_sources(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("source_id");
                map.remove("source_fingerprint");
                map.values_mut().for_each(without_sources);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(without_sources),
            _ => {}
        }
    }
    let mut nodes = nodes.to_vec();
    let tab = nodes.iter_mut().find(|n| n.name == "t").expect("the tab");
    tab.children.retain(|n| n.name != "showing" && n.name != "first");
    let mut json = serde_json::to_value(&nodes).expect("as json");
    without_sources(&mut json);
    json
}

fn same(after: &[OverseerNode], whole: &[OverseerNode], tag: &str) {
    let (after, whole) = (as_json(after), as_json(whole));
    if after != whole {
        if let Ok(dir) = std::env::var("AGENT_SCRATCH") {
            let _ = std::fs::write(format!("{dir}/{tag}_stepped.json"), serde_json::to_string_pretty(&after).unwrap());
            let _ = std::fs::write(format!("{dir}/{tag}_whole.json"), serde_json::to_string_pretty(&whole).unwrap());
        }
        panic!("followed, the step is not what working the document out whole gives");
    }
}

fn value_at(nodes: &[OverseerNode], address: &str) -> Option<OverseerValue> {
    let node = overseer::addressing::find(nodes, address)?;
    node.parameters.get("_computed_value").or_else(|| node.parameters.get("value")).cloned()
}

/// Every value a formula worked out, by address: what a reader of the document sees.
fn values(nodes: &[OverseerNode]) -> Vec<(String, OverseerValue)> {
    let mut found = Vec::new();
    overseer::addressing::walk(nodes, &mut |address, node| {
        if let Some(value) = node.parameters.get("_computed_value") {
            found.push((address.to_string(), value.clone()));
        }
    });
    found.retain(|(address, _)| address != "t/showing" && address != "t/first");
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Every value read that a fresh open of the same day works out reads the same after the step.
fn reads_as_fresh(after: &[OverseerNode], fresh: &[OverseerNode]) {
    let after: std::collections::HashMap<String, OverseerValue> = values(after).into_iter().collect();
    for (address, value) in values(fresh) {
        assert_eq!(after.get(&address), Some(&value), "{} after the step", address);
    }
}

fn row(nodes: &[OverseerNode], field: &str) -> Vec<Option<OverseerValue>> {
    ["A1", "B1", "C1", "D1", "E1", "F1", "G1"]
        .iter()
        .map(|cell| value_at(nodes, &format!("t/Row/{cell}/{field}")))
        .collect()
}

fn hundreds(of: &[i64]) -> Vec<Option<OverseerValue>> {
    of.iter().map(|n| Some(OverseerValue::Integer(n * 100))).collect()
}

fn chosen(at: usize) -> Vec<Option<OverseerValue>> {
    (0..7).map(|n| Some(OverseerValue::Boolean(n == at))).collect()
}

#[test]
fn a_step_back_works_out_only_what_it_moved() {
    let _serial = serial();
    let (after, whole) = stepped("2026-07-10", &["Prev"], "prev");
    assert_eq!(whole, 0, "the step worked the document out whole");
    assert_eq!(row(&after, "eaten"), hundreds(&[6, 7, 8, 9, 10, 11, 12]));
    assert_eq!(row(&after, "chosen"), chosen(3));
    assert_eq!(value_at(&after, "t/in_view"), Some(OverseerValue::Integer(900)));
    assert_eq!(value_at(&after, "t/Days/2026-07-09/shown"), Some(OverseerValue::Boolean(true)));
    assert_eq!(value_at(&after, "t/Days/2026-07-10/shown"), Some(OverseerValue::Boolean(false)));
    same(&after, &stepped_whole("2026-07-10", &["Prev"], "prev_whole"), "prev");
    reads_as_fresh(&after, &fresh("2026-07-09", "2026-07-06", "prev_fresh"));
}

#[test]
fn steps_back_and_forth_work_out_only_what_they_moved() {
    let _serial = serial();
    let presses = ["Prev", "Prev", "Next", "Next", "Next"];
    let (after, whole) = stepped("2026-07-10", &presses, "back_and_forth");
    assert_eq!(whole, 0, "a step worked the document out whole");
    assert_eq!(row(&after, "chosen"), chosen(5));
    same(&after, &stepped_whole("2026-07-10", &presses, "back_and_forth_whole"), "back_and_forth");
    reads_as_fresh(&after, &fresh("2026-07-11", "2026-07-06", "back_and_forth_fresh"));
}

#[test]
fn a_step_onto_a_day_nobody_wrote_makes_it_from_the_template() {
    let _serial = serial();
    let (after, whole) = stepped("2026-07-20", &["Next", "Next"], "unwritten");
    assert_eq!(whole, 0, "a step worked the document out whole");
    assert_eq!(value_at(&after, "t/in_view"), Some(OverseerValue::Integer(0)));
    assert_eq!(value_at(&after, "t/counted"), Some(OverseerValue::Integer(1)));
    assert_eq!(value_at(&after, "t/Days/2026-07-22/shown"), Some(OverseerValue::Boolean(true)));
    same(&after, &stepped_whole("2026-07-20", &["Next", "Next"], "unwritten_whole"), "unwritten");
    reads_as_fresh(&after, &fresh("2026-07-22", "2026-07-06", "unwritten_fresh"));
}

#[test]
fn a_step_reading_days_nothing_worked_out_is_worked_out_with_them() {
    let _serial = serial();
    let (after, _) = stepped("2026-07-17", &["Back"], "week");
    // 29 and 30 June, which nobody wrote, then the first five days of July.
    assert_eq!(row(&after, "eaten"), hundreds(&[0, 0, 1, 2, 3, 4, 5]));
    same(&after, &stepped_whole("2026-07-17", &["Back"], "week_whole"), "week");
    reads_as_fresh(&after, &fresh("2026-07-10", "2026-06-29", "week_fresh"));
}

/// The document as `someone` sees it after the presses `stepped` makes, and as they see it when
/// they open it afresh straight after: worked out from its text, nothing it worked out before kept,
/// with the dates they stepped to - their own, which the text does not hold.
fn stepped_and_opened_again(start: &str, buttons: &[&str], tag: &str) -> (Vec<OverseerNode>, Vec<OverseerNode>) {
    forget_everything();
    let service = root_with(&doc(start, "2026-07-06"), tag);
    service.open_for("someone", "d.os").expect("open");
    let nodes = service.open_for("someone", "d.os").expect("open again");
    for button in buttons {
        let path = overseer::addressing::name_path(&nodes, &format!("t/{button}")).expect("the button");
        service
            .command_for("someone", Some("d.os"), "run_overseer_event", &json!({ "node_path": path, "event_name": "click" }))
            .expect("the press was refused");
    }
    let after = service.open_for("someone", "d.os").expect("open after");
    overseer::app_api::forget_baseline();
    resolver::forget_guesses();
    (after, service.open_for("someone", "d.os").expect("open afresh"))
}

/// The stepped document is what a fresh open of it gives, mark for mark - not only in what its
/// formulas read.
fn as_fresh(after: &[OverseerNode], fresh: &[OverseerNode], tag: &str) {
    as_fresh_but(after, fresh, tag, |_| {});
}

/// The same, but for what `leave_out` takes out of both.
fn as_fresh_but(after: &[OverseerNode], fresh: &[OverseerNode], tag: &str, leave_out: impl Fn(&mut serde_json::Value)) {
    let (mut after, mut fresh) = (as_json(after), as_json(fresh));
    leave_out(&mut after);
    leave_out(&mut fresh);
    if after != fresh {
        if let Ok(dir) = std::env::var("AGENT_SCRATCH") {
            let _ = std::fs::write(format!("{dir}/{tag}_stepped.json"), serde_json::to_string_pretty(&after).unwrap());
            let _ = std::fs::write(format!("{dir}/{tag}_fresh.json"), serde_json::to_string_pretty(&fresh).unwrap());
        }
        panic!("the stepped document is not what a fresh open of it gives");
    }
}

#[test]
fn a_step_back_gives_what_a_fresh_open_gives() {
    let _serial = serial();
    let (after, fresh) = stepped_and_opened_again("2026-07-10", &["Prev"], "prev_as_fresh");
    as_fresh(&after, &fresh, "prev_as_fresh");
}

#[test]
fn a_step_onto_a_day_nobody_wrote_gives_what_a_fresh_open_gives() {
    let _serial = serial();
    let (after, fresh) = stepped_and_opened_again("2026-07-20", &["Next", "Next"], "unwritten_as_fresh");
    as_fresh(&after, &fresh, "unwritten_as_fresh");
}

#[test]
fn a_step_bringing_written_days_into_view_gives_what_a_fresh_open_gives() {
    let _serial = serial();
    let (after, fresh) = stepped_and_opened_again("2026-07-17", &["Back"], "week_as_fresh");
    // A day the row read before the step and the summer draws as a square after it keeps the
    // meals made in its lists, set aside now, where a fresh open keeps them as written - see
    // the item calsquares in the project's tracker. Nothing reads or draws them either way.
    as_fresh_but(&after, &fresh, "week_as_fresh", without_entries_set_aside);
}

/// The entries of every list a day drawn as a square sets aside.
fn without_entries_set_aside(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let aside = map
                .get("parameters")
                .and_then(|p| p.as_object())
                .is_some_and(|p| p.contains_key("_brought_in_with") && p.contains_key("_not_worked_out"));
            if aside {
                map.remove("children");
            }
            map.values_mut().for_each(without_entries_set_aside);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(without_entries_set_aside),
        _ => {}
    }
}
