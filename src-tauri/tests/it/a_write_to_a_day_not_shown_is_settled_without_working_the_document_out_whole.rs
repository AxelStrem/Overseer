//! A write to a calendar's day other than the one shown - the bot logging a meal - is settled
//! through the graph, and written without working the document out again. Two things used to
//! work it out whole: putting the viewer's own values back out of the text read the text again
//! and worked it out from nothing, on every write after a step back; and a meal appended to any
//! day was not followed, because the meals of a day drawn as a square, set aside as written, were
//! renamed as if the change had moved them.

use crate::common::serial;
use overseer::app_api;
use overseer::resolver;
use overseer::types::*;

/// Twenty written days of meals; a calendar showing one, a view of the four days up to it, a
/// summer of squares coloured by what each day logged; a step back, and a meal added to a day
/// out of view and to the day shown.
fn doc() -> String {
    let mut days = String::new();
    for n in 1..=20 {
        days.push_str(&format!(
            "        - 2026-07-{n:02} {{\n            - logged = {logged}\n            list intake {{\n                - {{\n                    - calories = {logged}\n                }}\n                - {{\n                    - calories = 5\n                }}\n            }}\n        }}\n",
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
        }}
        <Day> Square (background-color=$(logged > 1000 ? "#e5534b" : "#30a14e"))
    }}

    date showing (mutable="guarded") = $(date_add_days("2026-07-18", 0))

    calendar Days (entry=<Day>, period="day", at=$(/t/showing), view="day") {{
{days}    }}

    int in_view = $(Days.cells().sum(|d| d/eaten))
    int third = $(Days.at("2026-07-03")/eaten)
    calendar Recent (of="/t/Days", from=$(date_add_days(/t/showing, -3)), to=$(/t/showing), view="agenda")
    calendar Summer (of="/t/Days", entry=<Square>, from="2026-06-01", to="2026-08-31", view="year")

    button Prev (label="Prev") {{
        on click {{
            set (path="/t/showing") = $(date_add_days(/t/showing, -1))
        }}
    }}
    button early (label="A meal on the third") {{
        on click {{
            append (list="/t/Days/2026-07-03/intake") {{
                - calories = 9
            }}
        }}
    }}
    button today (label="A meal on the day shown") {{
        on click {{
            append (list="/t/Days/2026-07-16/intake") {{
                - calories = 7
            }}
        }}
    }}
}}
"##
    )
}

/// A file holding the document, and the document as the page holds it once opened.
fn opened(tag: &str) -> (String, Vec<OverseerNode>) {
    let root = std::env::temp_dir().join(format!("overseer_day_not_shown_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("d.os");
    std::fs::write(&file, doc()).unwrap();
    app_api::forget_baseline();
    app_api::forget_dependencies();
    overseer::viewstate::forget_all();
    resolver::forget_guesses();
    let nodes = app_api::load_document(doc()).expect("open");
    (file.to_string_lossy().to_string(), nodes)
}

/// Take an answer on, the way the page does.
fn take(page: &mut Vec<OverseerNode>, answer: app_api::ResolvedUpdate) {
    if let Some(whole) = answer.nodes {
        *page = whole;
        return;
    }
    overseer::delta::apply(page, answer.changes.expect("an answer describes something"));
}

fn name_path(page: &[OverseerNode], address: &str) -> Vec<String> {
    overseer::addressing::name_path(page, address).unwrap_or_else(|| panic!("nothing at {}", address))
}

fn write(path: &str, page: &mut Vec<OverseerNode>, address: &str, value: OverseerValue) {
    let w: app_api::ValueWrite =
        serde_json::from_value(serde_json::json!({ "node_path": name_path(page, address), "value": value })).unwrap();
    take(page, app_api::write_values_at(path, "d.os", vec![w], "s").expect("the write"));
}

fn press(path: &str, page: &mut Vec<OverseerNode>, address: &str) {
    let button = name_path(page, address);
    take(page, app_api::run_event_at(path, "d.os", button, "click".into(), "s", Vec::new(), Vec::new()).expect("the press"));
}

/// How many times `act` worked the document out whole.
fn whole_while(act: impl FnOnce()) -> usize {
    let before = resolver::times_worked_out_whole();
    act();
    resolver::times_worked_out_whole() - before
}

fn number(page: &[OverseerNode], address: &str) -> Option<i64> {
    match overseer::addressing::find(page, address)?.parameters.get("_computed_value") {
        Some(OverseerValue::Integer(i)) => Some(*i),
        _ => None,
    }
}

#[test]
fn a_write_after_a_step_back_is_written_without_working_the_document_out_again() {
    let _serial = serial();
    let (path, mut page) = opened("write_after_step");
    // Held as the page holds it before anything is measured.
    write(&path, &mut page, "t/Days/2026-07-03/logged", OverseerValue::Integer(301));
    press(&path, &mut page, "t/Prev");
    press(&path, &mut page, "t/Prev");

    let whole = whole_while(|| write(&path, &mut page, "t/Days/2026-07-03/logged", OverseerValue::Integer(302)));
    assert_eq!(whole, 0, "a write after a step back worked the document out whole");

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("- logged = 302"), "the write did not reach the file:\n{}", text);
    assert!(
        text.contains(r#"date showing (mutable="guarded") = $(date_add_days("2026-07-18", 0))"#),
        "the viewer's day reached the file in place of the formula:\n{}",
        text
    );
}

#[test]
fn a_meal_added_to_a_day_not_shown_is_followed() {
    let _serial = serial();
    let (path, mut page) = opened("meal_not_shown");
    write(&path, &mut page, "t/Days/2026-07-01/logged", OverseerValue::Integer(101));

    let whole = whole_while(|| press(&path, &mut page, "t/early"));
    assert_eq!(whole, 0, "a meal added to a day not shown worked the document out whole");
    assert_eq!(number(&page, "t/third"), Some(300 + 5 + 9));

    let whole = whole_while(|| press(&path, &mut page, "t/today"));
    assert_eq!(whole, 0, "a meal added to the day shown worked the document out whole");
    assert_eq!(number(&page, "t/Days/2026-07-16/eaten"), Some(1600 + 5 + 7));
    agrees_with_a_fresh_open(&path, &page);
}

#[test]
fn a_write_through_the_api_after_a_step_back_keeps_the_viewers_day_out_of_the_file() {
    let _serial = serial();
    let (path, _) = opened("api_after_step");
    let root = std::path::Path::new(&path).parent().unwrap();
    let service = overseer::server::DocumentRoot::new(root).expect("open the root");
    service.open("d.os").expect("open");
    service.run_event("d.os", "t/Prev", "click").expect("a step back");
    service.run_event("d.os", "t/Prev", "click").expect("another");

    service.set_at("d.os", "t/Days/2026-07-03/logged", OverseerValue::Integer(303)).expect("the write");
    let mut meal = std::collections::HashMap::new();
    meal.insert("calories".to_string(), OverseerValue::Integer(11));
    service.append_at("d.os", "t/Days/2026-07-03/intake", &meal).expect("the meal");

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("- logged = 303"), "the write did not reach the file:\n{}", text);
    assert!(text.contains("- calories = 11"), "the meal did not reach the file:\n{}", text);
    assert!(
        text.contains(r#"date showing (mutable="guarded") = $(date_add_days("2026-07-18", 0))"#),
        "the viewer's day reached the file in place of the formula:\n{}",
        text
    );
}

/// Every worked-out value and every name, by address, but nothing under what is left as written:
/// a fresh open leaves it so, and one just worked out is still made. Neither is shown.
fn worked_out(nodes: &[OverseerNode]) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut hidden: Vec<String> = Vec::new();
    overseer::addressing::walk(nodes, &mut |address, node| {
        if hidden.iter().any(|h| address.starts_with(&format!("{}/", h))) {
            return;
        }
        if resolver::out_of_view(node) || resolver::not_worked_out(node) {
            hidden.push(address.to_string());
        }
        out.insert(address.to_string(), node.name.to_string());
        for (k, v) in &node.parameters {
            if k.starts_with("_computed_") {
                out.insert(format!("{}#{}", address, k), format!("{:?}", v));
            }
        }
    });
    out
}

/// What the page holds against the file worked out from nothing. Last in a case: it lets go of
/// what is held.
fn agrees_with_a_fresh_open(path: &str, page: &[OverseerNode]) {
    app_api::forget_baseline();
    app_api::forget_dependencies();
    let fresh = app_api::load_document(std::fs::read_to_string(path).unwrap()).expect("a fresh open");
    let (held, fresh) = (worked_out(page), worked_out(&fresh));
    let differ: Vec<_> = held
        .keys()
        .chain(fresh.keys())
        .filter(|k| held.get(*k) != fresh.get(*k))
        .map(|k| format!("{}: {:?} / fresh {:?}", k, held.get(k), fresh.get(k)))
        .collect();
    assert!(differ.is_empty(), "the page and a fresh open disagree:\n{}", differ.join("\n"));
}
