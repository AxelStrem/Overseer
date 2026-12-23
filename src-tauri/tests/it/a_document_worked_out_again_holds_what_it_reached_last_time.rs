//! A document whose formulas reach days its calendar's window leaves out is worked out once to
//! find out which, and again with them held. What it reached is kept, and the next working out of
//! the same document holds it from the start: once is enough when the guess is right, and when it
//! is not - the days read are others now - the answer is still the one a fresh open gives.

use crate::common::serial;
use overseer::resolver;
use overseer::types::{OverseerNode, OverseerValue};

/// Twenty written days, a calendar showing one of them, and a row of five cells reading the five
/// days from `first` - as the food tracker's grid of five weeks reads the weeks up to the day shown,
/// and a step to another day of the same week reads the same days.
fn doc(selected: &str, first: &str) -> String {
    let mut days = String::new();
    for n in 1..=20 {
        days.push_str(&format!(
            "        - 2026-07-{n:02} {{\n            list intake {{\n                - {{\n                    - calories = {}\n                }}\n            }}\n        }}\n",
            n * 100
        ));
    }
    format!(
        r#"tab week_grid (label="Week", mutable=true) {{
    div (hidden=true) {{
        div Meal {{
            int calories = 0
        }}
        div Day {{
            list intake (entry=<Meal>) {{ }}
            int eaten = $(intake.sum(|m| m/calories))
        }}
        div Around {{
            string when = $(day(date_add_days(/week_grid/first, column())))
            int eaten = $(/week_grid/Days.at(when)/eaten)
        }}
    }}

    timestamp selected (precision="day") = "{selected}"
    timestamp first (precision="day") = "{first}"

    calendar Days (entry=<Day>, period="day", at=$(/week_grid/selected), view="day") {{
{days}    }}

    grid Row (entry=<Around>, columns=5, rows=1) {{ }}
}}
"#
    )
}

fn resolved(text: &str) -> Vec<OverseerNode> {
    let (_rest, mut nodes) = overseer::parser::parse_document(text).expect("parse");
    resolver::resolve_document(&mut nodes);
    nodes
}

/// What the grid read, cell by cell.
fn row(nodes: &[OverseerNode]) -> Vec<Option<OverseerValue>> {
    ["A1", "B1", "C1", "D1", "E1"]
        .iter()
        .map(|cell| {
            let node = overseer::addressing::find(nodes, &format!("week_grid/Row/{cell}/eaten")).expect("the cell");
            node.parameters.get("_computed_value").cloned()
        })
        .collect()
}

/// The days the calendar keeps as written, nothing of them worked out.
fn kept_as_written(nodes: &[OverseerNode]) -> Vec<String> {
    let days = overseer::addressing::find(nodes, "week_grid/Days").expect("the calendar");
    days.children.iter().filter(|d| resolver::not_worked_out(d)).map(|d| d.name.to_string()).collect()
}

fn as_json(nodes: &[OverseerNode]) -> serde_json::Value {
    serde_json::to_value(nodes).expect("as json")
}

fn hundreds(of: &[i64]) -> Vec<Option<OverseerValue>> {
    of.iter().map(|n| Some(OverseerValue::Integer(n * 100))).collect()
}

#[test]
fn worked_out_again_it_is_worked_out_once() {
    let _serial = serial();
    resolver::forget_guesses();
    let text = doc("2026-07-10", "2026-07-08");
    let first = resolved(&text);
    assert_eq!(row(&first), hundreds(&[8, 9, 10, 11, 12]));

    let whole = resolver::times_worked_out_whole();
    let again = resolved(&text);
    assert_eq!(resolver::times_worked_out_whole() - whole, 1, "worked out more than once");
    assert_eq!(as_json(&again), as_json(&first), "worked out again it is not what it was");
}

#[test]
fn a_guess_of_days_no_longer_read_gives_what_a_fresh_open_gives() {
    let _serial = serial();
    resolver::forget_guesses();
    resolved(&doc("2026-07-10", "2026-07-08"));

    // Five days on, the grid reads other days than the guess holds.
    let text = doc("2026-07-15", "2026-07-13");
    let guessed = resolved(&text);
    resolver::forget_guesses();
    let fresh = resolved(&text);
    assert_eq!(row(&fresh), hundreds(&[13, 14, 15, 16, 17]));
    assert_eq!(row(&guessed), row(&fresh));
    assert_eq!(kept_as_written(&guessed), kept_as_written(&fresh), "a day held for nothing was worked out");
    assert!(kept_as_written(&guessed).contains(&"2026-07-08".to_string()), "{:?}", kept_as_written(&guessed));
    assert_eq!(as_json(&guessed), as_json(&fresh));
}

#[test]
fn a_step_of_a_day_takes_the_day_shown_before_into_the_guess() {
    let _serial = serial();
    resolver::forget_guesses();
    resolved(&doc("2026-07-10", "2026-07-08"));

    // The day shown before is one the grid reads now, out of the calendar's window: a guess made
    // only of the days out of it would miss it, and work the document out a second time.
    let text = doc("2026-07-09", "2026-07-08");
    let whole = resolver::times_worked_out_whole();
    let stepped = resolved(&text);
    assert_eq!(resolver::times_worked_out_whole() - whole, 1, "worked out more than once");
    resolver::forget_guesses();
    let fresh = resolved(&text);
    assert_eq!(row(&stepped), hundreds(&[8, 9, 10, 11, 12]));
    assert_eq!(as_json(&stepped), as_json(&fresh));
}

#[test]
fn a_document_saves_as_it_was_read_whatever_its_guess_held() {
    let _serial = serial();
    resolver::forget_guesses();
    let text = doc("2026-07-10", "2026-07-08");
    resolved(&text);
    let again = resolved(&text);
    let written = overseer::file_ops::FileOperations::serialize_nodes(&again).expect("serialize");
    assert_eq!(written, text);
}
