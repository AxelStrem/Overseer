//! A calendar with `events=` draws the entries of the list it names over its days, each from the
//! day its `start=` field says to the day its `end=` field says. The server only settles which
//! list that is, at its address, or says why there is none; the page draws the entries.

use crate::common::serial;
use overseer::app_api;
use overseer::file_ops::FileOperations;
use overseer::types::*;

const DOC: &str = r##"tab plan (label="Plan", mutable=true) {
    div (hidden=true) {
        div Day {
            string note = ""
        }
        div Trip {
            string title = ""
            date starts = ""
            date ends = ""
        }
    }

    list Trips (entry=<Trip>, key="title", start="starts", end="ends") {
        - {
            - title = "Coast"
            - starts = "2026-11-06"
            - ends = "2026-11-10"
        }
    }

    calendar Days (entry=<Day>, period="month", at="2026-11-05", view="month", events="../Trips")
    calendar Week (of="Days", period="week", at="2026-11-05", view="week", events="Trips")
    calendar Lost (entry=<Day>, period="month", at="2026-11-05", view="month", events="../Journeys")
    calendar Unsaid (entry=<Day>, period="month", at="2026-11-05", view="month", events="../Unstarted")

    list Unstarted (entry=<Trip>, key="title") { }
}
"##;

fn said(nodes: &[OverseerNode], address: &str, mark: &str) -> Option<String> {
    match overseer::addressing::find(nodes, address)?.parameters.get(mark) {
        Some(OverseerValue::String(s)) => Some(s.clone()),
        _ => None,
    }
}

#[test]
fn a_calendar_is_marked_with_the_address_of_the_list_it_draws() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(said(&nodes, "plan/Days", "_events_of").as_deref(), Some("plan/Trips"));
    assert_eq!(said(&nodes, "plan/Days", "_events_problem"), None);
    assert_eq!(said(&nodes, "plan/Week", "_events_of").as_deref(), Some("plan/Trips"));
}

#[test]
fn an_events_that_names_no_list_or_no_start_is_said_as_a_problem() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(said(&nodes, "plan/Lost", "_events_of"), None);
    assert!(said(&nodes, "plan/Lost", "_events_problem").unwrap().contains("names no list"));
    assert_eq!(said(&nodes, "plan/Unsaid", "_events_of"), None);
    assert!(said(&nodes, "plan/Unsaid", "_events_problem").unwrap().contains("start="));
}

#[test]
fn a_calendar_with_events_saves_as_it_was_written() {
    let _guard = serial();
    let nodes = app_api::load_document(DOC.to_string()).unwrap();
    assert_eq!(FileOperations::serialize_nodes(&nodes).unwrap(), DOC);
}
