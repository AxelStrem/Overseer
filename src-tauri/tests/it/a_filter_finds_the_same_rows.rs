//! A filter answered from an index returns exactly the rows the walk would have returned.
//!
//! Looking a food up by its handle is the single most repeated question these documents ask - the
//! food tracker asks it about fourteen nutrients for every entry on every pass - and it used to be
//! answered by walking the whole catalogue each time. It is now answered from an index built once
//! per list per pass.
//!
//! An index may only stand in for the walk where the two cannot disagree, and equality here is not
//! as simple as it looks: `compare_values` falls back to comparing the two sides written out as
//! text, so `5` equals `"5"` while `5.0` does not equal `"5.0"`. Equality that is not transitive
//! cannot be grouped into buckets, so an index holds one kind of value - strings, numbers or
//! booleans - and is asked only about a value of the same kind; anything else falls back to the
//! walk. These are the cases where getting that wrong would show.

use crate::common::shared;
use overseer::app_api;
use overseer::types::{OverseerNode, OverseerValue};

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

/// What a named field worked out to.
fn value_of(source: &str, field: &str) -> OverseerValue {
    let nodes = app_api::load_document(source.to_string()).expect("document did not load");
    let node = find(&nodes, field).unwrap_or_else(|| panic!("no field named `{field}`"));
    node.parameters
        .get("_computed_value")
        .cloned()
        .unwrap_or(OverseerValue::Null)
}

fn number(source: &str, field: &str) -> f64 {
    match value_of(source, field) {
        OverseerValue::Integer(i) => i as f64,
        OverseerValue::Float(f) => f,
        other => panic!("`{field}` is not a number: {other:?}"),
    }
}

fn text(source: &str, field: &str) -> String {
    match value_of(source, field) {
        OverseerValue::String(s) => s,
        other => panic!("`{field}` is not a string: {other:?}"),
    }
}

/// The shape the food tracker uses: a catalogue keyed by a string handle, and fields that reach
/// into it by that handle.
const CATALOGUE: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Food (layout="horizontal") {
            string handle (label="") = ""
            float per_100g (label="") = 0
        }
    }

    list Catalog (entry=<Food>, key="handle") {
        - {
            - handle = "oats"
            - per_100g = 13
        }
        - {
            - handle = "milk"
            - per_100g = 3
        }
        - {
            - handle = "beef"
            - per_100g = 26
        }
    }

    string wanted (label="") = "milk"
    float looked_up (label="") = $(/t/Catalog.filter(|x| x/handle == wanted)/per_100g)
    float first_one (label="") = $(/t/Catalog.filter(|x| x/handle == "oats")/per_100g)
    float last_one (label="") = $(/t/Catalog.filter(|x| x/handle == "beef")/per_100g)
    float absent (label="") = $(/t/Catalog.filter(|x| x/handle == "kale").map(|x| x/per_100g).sum())
    float not_equal (label="") = $(/t/Catalog.filter(|x| x/handle != "milk").map(|x| x/per_100g).sum())
}
"#;

#[test]
fn a_row_is_found_by_the_string_it_holds() {
    let _shared = shared();
    assert_eq!(number(CATALOGUE, "looked_up"), 3.0);
    assert_eq!(number(CATALOGUE, "first_one"), 13.0);
    assert_eq!(number(CATALOGUE, "last_one"), 26.0);
}

#[test]
fn a_handle_nothing_holds_finds_nothing() {
    let _shared = shared();
    assert_eq!(number(CATALOGUE, "absent"), 0.0);
}

#[test]
fn an_inequality_is_not_an_index_lookup() {
    let _shared = shared();
    // Only equality can be answered from buckets; everything else still walks, and must still be
    // right. All three rows but milk.
    assert_eq!(number(CATALOGUE, "not_equal"), 39.0);
}

const DUPLICATES: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string kind (label="") = ""
            int n (label="") = 0
        }
    }

    list Rows (entry=<Row>) {
        - {
            - kind = "same"
            - n = 1
        }
        - {
            - kind = "other"
            - n = 9
        }
        - {
            - kind = "same"
            - n = 2
        }
        - {
            - kind = "same"
            - n = 3
        }
    }

    int how_many (label="") = $(/t/Rows.filter(|x| x/kind == "same").count())
    int summed (label="") = $(/t/Rows.filter(|x| x/kind == "same").map(|x| x/n).sum())
    int in_order (label="") = $(/t/Rows.filter(|x| x/kind == "same").reduce(0, |acc, x| acc * 10 + x/n))
}
"#;

#[test]
fn every_row_holding_the_value_comes_back() {
    let _shared = shared();
    assert_eq!(number(DUPLICATES, "how_many"), 3.0);
    assert_eq!(number(DUPLICATES, "summed"), 6.0);
}

#[test]
fn the_rows_come_back_in_the_order_they_sit_in() {
    let _shared = shared();
    // 1, 2, 3 read as digits. A bucket handed back in any other order - or one built by walking
    // the list backwards - would read 321 or 213 here.
    assert_eq!(number(DUPLICATES, "in_order"), 123.0);
}

const TWO_LISTS: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string kind (label="") = ""
            string note (label="") = ""
        }
    }

    list Left (entry=<Row>, key="kind") {
        - {
            - kind = "a"
            - note = "from the left"
        }
    }

    list Right (entry=<Row>, key="kind") {
        - {
            - kind = "a"
            - note = "from the right"
        }
    }

    string left_note (label="") = $(/t/Left.filter(|x| x/kind == "a")/note)
    string right_note (label="") = $(/t/Right.filter(|x| x/kind == "a")/note)
}
"#;

#[test]
fn two_lists_asked_the_same_question_get_their_own_answers() {
    let _shared = shared();
    // Both key on `kind` and both hold "a". An index keyed by the field name alone, or shared
    // between lists, would hand the second list the first one's row.
    assert_eq!(text(TWO_LISTS, "left_note"), "from the left");
    assert_eq!(text(TWO_LISTS, "right_note"), "from the right");
}

const NOT_STRINGS: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            int code (label="") = 0
            string name (label="") = ""
        }
    }

    list Rows (entry=<Row>) {
        - {
            - code = 5
            - name = "five"
        }
        - {
            - code = 7
            - name = "seven"
        }
    }

    string by_number (label="") = $(/t/Rows.filter(|x| x/code == 5)/name)
    string by_numeric_string (label="") = $(/t/Rows.filter(|x| x/code == "5")/name)
}
"#;

#[test]
fn a_field_holding_numbers_is_matched_by_a_number_and_by_its_text() {
    let _shared = shared();
    // A number is answered from an index of the numbers, and the same number written as text by
    // the walk: `compare_values` compares two numbers numerically, and a number against a string
    // by writing both out as text - which is the looseness that cannot be put into buckets.
    assert_eq!(text(NOT_STRINGS, "by_number"), "five");
    assert_eq!(text(NOT_STRINGS, "by_numeric_string"), "five");
}

const CHAINED: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string kind (label="") = ""
            string colour (label="") = ""
            int n (label="") = 0
        }
    }

    list Rows (entry=<Row>) {
        - {
            - kind = "fruit"
            - colour = "red"
            - n = 1
        }
        - {
            - kind = "fruit"
            - colour = "green"
            - n = 2
        }
        - {
            - kind = "veg"
            - colour = "red"
            - n = 4
        }
    }

    int both (label="") = $(/t/Rows.filter(|x| x/kind == "fruit").filter(|x| x/colour == "red").map(|x| x/n).sum())
    int second_only (label="") = $(/t/Rows.filter(|x| x/colour == "red").map(|x| x/n).sum())
}
"#;

#[test]
fn a_second_filter_narrows_what_the_first_left() {
    let _shared = shared();
    // Only the first call in a chain may be answered from an index - after that the list is no
    // longer the one the index describes. A second filter reading the index built for the whole
    // list would bring the veg back too, for five.
    assert_eq!(number(CHAINED, "both"), 1.0);
    assert_eq!(number(CHAINED, "second_only"), 5.0);
}

const UNSET: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string kind (label="")
            int n (label="") = 0
        }
    }

    list Rows (entry=<Row>) {
        - {
            - kind = "here"
            - n = 1
        }
        - {
            - n = 2
        }
    }

    int found (label="") = $(/t/Rows.filter(|x| x/kind == "here").map(|x| x/n).sum())
}
"#;

#[test]
fn a_row_with_nothing_in_the_field_does_not_break_the_others() {
    let _shared = shared();
    // One row has no `kind`, so the list cannot be indexed and is walked. The row that does hold
    // "here" still has to be found.
    //
    // This used to read "invalid formula error": the walk that produces a value propagated the
    // one row's failure and lost the whole sum, while the walk that resolves a node skipped it.
    // A half-written row is ordinary, and one of them should not cost the other twelve.
    assert_eq!(number(UNSET, "found"), 1.0);
}

const NOTHING_ANYWHERE: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row (layout="horizontal") {
            string kind (label="")
            int n (label="") = 0
        }
    }

    list Rows (entry=<Row>) {
        - {
            - n = 1
        }
        - {
            - n = 2
        }
    }

    int found (label="") = $(/t/Rows.filter(|x| x/kind == "here").map(|x| x/n).sum())
    int missing_field (label="") = $(/t/Rows.filter(|x| x/nonexistent == "here").map(|x| x/n).sum())
}
"#;

#[test]
fn a_predicate_no_row_can_answer_matches_no_rows() {
    let _shared = shared();
    // The other side of the same decision, stated so it is a choice on the record rather than a
    // side effect. No row holds a `kind`, and none names a field called `nonexistent` at all -
    // both now read as "nothing matched" rather than as an error.
    //
    // The cost is that a misspelt field name is quiet. It buys consistency with the filter that
    // resolves a node, which has always answered this way.
    assert_eq!(number(NOTHING_ANYWHERE, "found"), 0.0);
    assert_eq!(number(NOTHING_ANYWHERE, "missing_field"), 0.0);
}

/// The shape the rules in tasks.os ask the history: one condition the index can answer - a field
/// held equal to a string - and others it cannot. The index narrows the list to the rows holding
/// the string and only those are asked the rest; whatever it answers has to be what the walk did.
const HISTORY: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Record (layout="horizontal") {
            string rule (label="") = ""
            bool failed (label="") = false
            int minutes (label="") = 0
            string kind (label="") = ""
        }
        div Rule (layout="horizontal") {
            string handle (label="") = ""
            int done_count (label="") =
                $(/t/History.filter(|h| h/rule == ../handle && h/failed == false).count())
            int earliest (label="") = $(done_count == 0 ? 0 :
                /t/History.filter(|h| h/rule == ../handle && h/failed == false).map(|h| h/minutes).min())
            int other_way_round (label="") =
                $(/t/History.filter(|h| h/failed == false && h/rule == ../handle).count())
            int three_conditions (label="") =
                $(/t/History.filter(|h| h/rule == ../handle && h/failed == false && h/minutes > 15).count())
            int two_strings (label="") =
                $(/t/History.filter(|h| h/rule == ../handle && h/kind == "x").count())
        }
    }

    list History (entry=<Record>) {
        - {
            - rule = "a"
            - minutes = 10
            - kind = "x"
        }
        - {
            - rule = "a"
            - failed = true
            - minutes = 5
            - kind = "x"
        }
        - {
            - rule = "b"
            - minutes = 20
            - kind = "x"
        }
        - {
            - rule = "a"
            - minutes = 30
            - kind = "y"
        }
        - {
            - rule = ""
            - minutes = 1
            - kind = "x"
        }
    }

    list Rules (entry=<Rule>, key="handle") {
        - {
            - handle = "a"
        }
        - {
            - handle = "b"
        }
        - {
            - handle = "c"
        }
    }
}
"#;

/// A field of the rule whose handle is `handle`, worked out.
fn of_rule(source: &str, handle: &str, field: &str) -> f64 {
    let nodes = app_api::load_document(source.to_string()).expect("document did not load");
    let rules = find(&nodes, "Rules").expect("no Rules");
    let rule = rules
        .children
        .iter()
        .find(|r| {
            find(&r.children, "handle").and_then(|h| h.parameters.get("value"))
                == Some(&OverseerValue::String(handle.to_string()))
        })
        .unwrap_or_else(|| panic!("no rule `{handle}`"));
    match find(&rule.children, field).and_then(|f| f.parameters.get("_computed_value")) {
        Some(OverseerValue::Integer(i)) => *i as f64,
        Some(OverseerValue::Float(f)) => *f,
        other => panic!("`{field}` of `{handle}` is {other:?}"),
    }
}

#[test]
fn several_conditions_find_the_rows_all_of_them_hold() {
    let _shared = shared();
    // `a` has two done and one failed: the failed one is left out, so the index did not answer
    // for the whole predicate.
    assert_eq!(of_rule(HISTORY, "a", "done_count"), 2.0);
    assert_eq!(of_rule(HISTORY, "a", "earliest"), 10.0);
    assert_eq!(of_rule(HISTORY, "b", "done_count"), 1.0);
    assert_eq!(of_rule(HISTORY, "b", "earliest"), 20.0);
    assert_eq!(of_rule(HISTORY, "c", "done_count"), 0.0);
    assert_eq!(of_rule(HISTORY, "c", "earliest"), 0.0);
}

#[test]
fn the_condition_the_index_answers_can_come_anywhere() {
    let _shared = shared();
    assert_eq!(of_rule(HISTORY, "a", "other_way_round"), 2.0);
    assert_eq!(of_rule(HISTORY, "a", "three_conditions"), 1.0);
    assert_eq!(of_rule(HISTORY, "b", "three_conditions"), 1.0);
}

#[test]
fn what_is_left_after_narrowing_is_not_looked_up_again() {
    let _shared = shared();
    // `h/kind == "x"` is a question the index could answer too - but about the whole list, and by
    // then the list is the three rows of `a`. Asked anyway, it named rows by where they stand in
    // the whole list and found them in the short one: three for `a` instead of two.
    assert_eq!(of_rule(HISTORY, "a", "two_strings"), 2.0);
    assert_eq!(of_rule(HISTORY, "b", "two_strings"), 1.0);
}

#[test]
fn several_conditions_over_a_field_holding_a_number_still_walk() {
    let _shared = shared();
    // One record holds the rule as a number. The walk matches 5 against "5"; an index of strings
    // would not hold it at all, so it declines and the walk answers.
    let mixed = HISTORY
        .replace("            - rule = \"\"\n", "            - rule = 5\n")
        .replace("            - handle = \"c\"\n", "            - handle = \"5\"\n");
    assert!(mixed.contains("- rule = 5"), "the record was not changed");
    assert_eq!(of_rule(&mixed, "5", "done_count"), 1.0);
    assert_eq!(of_rule(&mixed, "a", "done_count"), 2.0);
}

#[test]
fn several_conditions_reach_a_node_through_the_index() {
    let _shared = shared();
    // The other way a filter is answered: as the node a path goes on into.
    let source = CATALOGUE.replace(
        "    string wanted (label=\"\") = \"milk\"\n",
        "    string wanted (label=\"\") = \"milk\"\n    float big_beef (label=\"\") = $(/t/Catalog.filter(|x| x/per_100g > 5 && x/handle == \"beef\")/per_100g)\n    float big_oats (label=\"\") = $(/t/Catalog.filter(|x| x/handle == \"oats\" && x/per_100g > 5)/per_100g)\n",
    );
    assert!(source.contains("big_beef"), "the fields were not added");
    assert_eq!(number(&source, "big_beef"), 26.0);
    assert_eq!(number(&source, "big_oats"), 13.0);
}

/// Each day of a list asks for the rows finished on it: the comparison is of a function of each
/// row's field with the reader's own value, and every day asks it again of the same rows.
const BY_DAY: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Row {
            string name = ""
            timestamp at = ""
            string status = "done"
            int n = 0
        }
        div Day {
            string name = ""
            string key = ""
            int points = $(/t/Rows.filter(|x| day(x/at) == ../key).sum(|x| x/n))
            int done = $(/t/Rows.filter(|x| x/status != "cancelled" && day(x/at) == ../key).sum(|x| x/n))
            int by_year = $(/t/Rows.filter(|x| year(x/at) == ../year).count())
            string year = "2026"
        }
    }

    list Rows (entry=<Row>, key="name") {
        - {
            - name = "a"
            - at = "2026-03-01T09:00:00Z"
            - n = 1
        }
        - {
            - name = "b"
            - at = "2026-03-01T15:00:00Z"
            - n = 2
            - status = "cancelled"
        }
        - {
            - name = "c"
            - at = "2026-03-02T10:00:00Z"
            - n = 4
        }
        - {
            - name = "d"
            - n = 8
        }
    }

    list Days (entry=<Day>, key="name") {
        - {
            - name = "first"
            - key = "2026-03-01"
        }
        - {
            - name = "second"
            - key = "2026-03-02"
        }
        - {
            - name = "third"
            - key = "2026-03-03"
        }
    }
}
"#;

/// A field of the day named `name`, worked out.
fn of_day(source: &str, name: &str, field: &str) -> OverseerValue {
    let nodes = app_api::load_document(source.to_string()).expect("document did not load");
    let days = find(&nodes, "Days").expect("no Days");
    let day = days
        .children
        .iter()
        .find(|d| {
            find(&d.children, "name").and_then(|h| h.parameters.get("value"))
                == Some(&OverseerValue::String(name.to_string()))
        })
        .unwrap_or_else(|| panic!("no day `{name}`"));
    find(&day.children, field)
        .and_then(|f| f.parameters.get("_computed_value"))
        .cloned()
        .unwrap_or(OverseerValue::Null)
}

#[test]
fn a_row_is_found_by_what_a_function_of_its_fields_gives() {
    let _shared = shared();
    assert_eq!(of_day(BY_DAY, "first", "points"), OverseerValue::Integer(3));
    assert_eq!(of_day(BY_DAY, "second", "points"), OverseerValue::Integer(4));
    assert_eq!(of_day(BY_DAY, "third", "points"), OverseerValue::Integer(0));
}

#[test]
fn a_function_of_the_fields_narrows_beside_another_condition() {
    let _shared = shared();
    assert_eq!(of_day(BY_DAY, "first", "done"), OverseerValue::Integer(1));
    assert_eq!(of_day(BY_DAY, "second", "done"), OverseerValue::Integer(4));
    assert_eq!(of_day(BY_DAY, "third", "done"), OverseerValue::Integer(0));
}

#[test]
fn a_function_giving_numbers_is_still_matched_by_their_text() {
    let _shared = shared();
    // `year` gives a number, which the walk matches against "2026" as text; an index of numbers
    // is not asked about a string. The row without a time is in no year.
    assert_eq!(of_day(BY_DAY, "first", "by_year"), OverseerValue::Integer(3));
}

#[test]
fn a_change_to_the_field_a_function_reads_reaches_every_reader() {
    let _shared = shared();
    use overseer::dependencies;
    let (_rest, mut nodes) = overseer::parser::parse_document(BY_DAY).expect("parse");
    dependencies::start_recording();
    overseer::resolver::resolve_document(&mut nodes);
    let graph = dependencies::take_recording();
    let reached = graph.nodes_to_work_out_again(&["t/Rows/c/at".to_string()]);
    for value in ["t/Days/Day__1/points", "t/Days/Day__3/points", "t/Days/Day__1/done", "t/Days/Day__3/done"] {
        assert!(reached.contains(&value.to_string()), "{} not reached: {:?}", value, reached);
    }
}

/// The shape of drums.os: takes of exercises, each the best of its exercise's day or not, read by
/// number, by day and by whether they are the best - the questions an index of numbers, of
/// booleans and of days answers, alone and together.
const TAKES: &str = r#"
tab t (label="T") {
    div (hidden=true) {
        div Take {
            int eid = 0
            timestamp time = ""
            float avg = 0
            bool best = $(/t/Takes.filter(|y| day(y/time) == day(time) && y/eid == eid && (y/avg > avg || (y/avg == avg && y/time > time))).count() == 0)
        }
        div Exercise {
            int id = 0
            int days = $(/t/Takes.filter(|x| x/eid == ../id && x/best).count())
        }
    }

    list Takes (entry=<Take>) {
        - {
            - eid = 1
            - time = "2026-03-01T10:00:00Z"
            - avg = 0.5
        }
        - {
            - eid = 1
            - time = "2026-03-01T11:00:00Z"
            - avg = 0.7
        }
        - {
            - eid = 2
            - time = "2026-03-01T12:00:00Z"
            - avg = 0.5
        }
        - {
            - eid = 1
            - time = "2026-03-02T10:00:00Z"
            - avg = 0.5
        }
        - {
            - eid = 1
            - time = "2026-03-02T14:00:00Z"
            - avg = 0.5
        }
        - {
            - eid = 3
            - time = "2026-03-03T12:00:00Z"
            - avg = 0.25
        }
        - {
            - eid = 1
        }
    }

    list Exercises (entry=<Exercise>, key="id") {
        - {
            - id = 1
        }
        - {
            - id = 2
        }
        - {
            - id = 3
        }
        - {
            - id = 4
        }
    }

    timestamp first_day = "2026-03-01T12:00:00Z"
    int ones = $(Takes.filter(|x| x/eid == 1).count())
    int ones_as_float = $(Takes.filter(|x| x/eid == 1.0).count())
    int ones_as_text = $(Takes.filter(|x| x/eid == "1").count())
    int halves = $(Takes.filter(|x| x/avg == 0.5).count())
    int halves_by_fraction = $(Takes.filter(|x| x/avg == 1 / 2).count())
    int bests = $(Takes.filter(|x| x/best == true).count())
    int on_first = $(Takes.filter(|x| same_day(x/time, first_day)).count())
    int first_and_one = $(Takes.filter(|x| same_day(x/time, first_day) && x/eid == 1).count())
    int two_on_first = $(Takes.filter(|x| x/eid == 2 && same_day(first_day, x/time)).count())
    int ones_best_first = $(Takes.filter(|x| x/eid == 1 && x/best == true && day(x/time) == day(first_day)).count())

    chart C {
        plot P (source=$(/t/Takes.filter(|x| x/eid == 1 && x/best && x/time != "")), x=$(|t| t/avg),
                y=$(|t| /t/Takes.filter(|x| same_day(x/time, t/time) && x/best).average(|x| x/avg)))
    }
}
"#;

/// A field of the exercise whose id is `id`, worked out.
fn of_exercise(source: &str, id: i64, field: &str) -> OverseerValue {
    let nodes = app_api::load_document(source.to_string()).expect("document did not load");
    let exercises = find(&nodes, "Exercises").expect("no Exercises");
    let exercise = exercises
        .children
        .iter()
        .find(|e| find(&e.children, "id").and_then(|h| h.parameters.get("value")) == Some(&OverseerValue::Integer(id)))
        .unwrap_or_else(|| panic!("no exercise `{id}`"));
    find(&exercise.children, field)
        .and_then(|f| f.parameters.get("_computed_value"))
        .cloned()
        .unwrap_or(OverseerValue::Null)
}

#[test]
fn a_row_is_found_by_the_number_it_holds_however_the_number_is_written() {
    let _shared = shared();
    // The take without a time is exercise 1 too.
    assert_eq!(number(TAKES, "ones"), 5.0);
    assert_eq!(number(TAKES, "ones_as_float"), 5.0);
    // Text against a number is compared as text, by the walk.
    assert_eq!(number(TAKES, "ones_as_text"), 5.0);
    assert_eq!(number(TAKES, "halves"), 4.0);
    assert_eq!(number(TAKES, "halves_by_fraction"), 4.0);
}

#[test]
fn a_row_is_found_by_the_boolean_it_holds() {
    let _shared = shared();
    // The best of each exercise's day: the second take of the first day, the other exercise that
    // day, the later of two equal takes the next day, the third exercise, and the take without a
    // time, which no take can be compared with.
    assert_eq!(number(TAKES, "bests"), 5.0);
}

#[test]
fn every_condition_an_index_answers_narrows_the_rows() {
    let _shared = shared();
    // `y/eid == eid` and `day(y/time) == day(time)` are both answered by an index, and only the
    // takes in both are asked the rest.
    assert_eq!(of_exercise(TAKES, 1, "days"), OverseerValue::Integer(3));
    assert_eq!(of_exercise(TAKES, 2, "days"), OverseerValue::Integer(1));
    assert_eq!(of_exercise(TAKES, 3, "days"), OverseerValue::Integer(1));
    assert_eq!(of_exercise(TAKES, 4, "days"), OverseerValue::Integer(0));
    assert_eq!(number(TAKES, "ones_best_first"), 1.0);
}

#[test]
fn same_day_finds_the_rows_of_the_day_either_way_round() {
    let _shared = shared();
    assert_eq!(number(TAKES, "on_first"), 3.0);
    // Both conditions answered by an index, and nothing left to ask.
    assert_eq!(number(TAKES, "first_and_one"), 2.0);
    assert_eq!(number(TAKES, "two_on_first"), 1.0);
}

#[test]
fn a_plot_reads_each_points_day_through_the_index() {
    let _shared = shared();
    // Exercise 1's best takes are on the first and second days, at 0.7 and 0.5. The first day's
    // bests average 0.7 and exercise 2's 0.5; the second day's is 0.5 alone.
    let (_rest, mut nodes) = overseer::parser::parse_document(TAKES).expect("parse");
    overseer::resolver::resolve_document(&mut nodes);
    let plot = find(&nodes, "P").expect("no plot");
    match plot.parameters.get("_computed_series") {
        Some(OverseerValue::String(series)) => assert_eq!(series, "[[0.7,0.6],[0.5,0.5]]"),
        other => panic!("no series: {other:?}"),
    }
}
