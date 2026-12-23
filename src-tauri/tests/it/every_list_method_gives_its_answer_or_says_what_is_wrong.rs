//! Every list method: what it gives over entries, over plain values, over tags and over nothing,
//! and the whole text of what it says when it is called wrongly.
//!
//! The rows hold what happens today, so that the evaluator can be taken apart and put together
//! again without an answer or a message changing. A row under "only what happens today" is no
//! promise of the language.

use crate::common::{every_row_holds, shared};
use overseer::app_api;
use overseer::formula_evaluator::{EvaluationContext, FormulaEvaluator};

const DOC: &str = r#"tab t (label="T") {
    div (hidden=true) {
        div Book {
            string title = ""
            int pages = 0
            int read = 0
        }
        div Task {
            string title = ""
            date due = ""
            string note = ""
            int minutes = 0
        }
        div Dot {
            int x = 0
            int y = 0
        }
    }

    list Tasks (entry=<Task>, key="title") {
        - {
            - title = "wash"
        }
        - {
            - title = "iron"
            - due = "2026-08-12"
            - note = "pear"
            - minutes = 40
        }
        - {
            - title = "fold"
        }
        - {
            - title = "sort"
            - due = "2026-08-10"
            - note = "apple"
            - minutes = 5
        }
    }
    list Books (entry=<Book>, key="title") {
        - {
            - title = "Dune"
            - pages = 412
            - read = 12
        }
        - {
            - title = "Emma"
            - pages = 474
        }
        - {
            - title = "Ubik"
            - pages = 202
            - read = 202
        }
    }
    list Loose (entry=<Book>) {
        - {
            - title = "Dune"
            - pages = 412
        }
    }
    list Dots (entry=<Dot>) {
        - {
            - x = 2
            - y = 3
        }
        - {
            - x = 5
            - y = 4
        }
    }
    list Nobody (entry=<Book>, key="title") { }
    list Scores (entry=int) {
        - 10
        - 30
        - 20
    }
    list Words (entry=string) {
        - "pear"
        - "7"
        - "apple"
    }
    list Silence (entry=int) { }
    tags shops = "lidl, edeka"
    tags none = ""

    grid Board (entry=int, columns=3, rows=2) {
        - B1 = 5
        - C2 = 7
    }
    array Week (entry=int, length=3) {
        - B = 4
    }
    calendar Days (entry=int, from="2026-08-10", to="2026-08-12") {
        - 2026-08-11 = 9
    }
}
"#;

fn holds(rows: &[(&str, &str)]) {
    let _shared = shared();
    let nodes = app_api::load_document(DOC.to_string()).expect("load");
    every_row_holds(rows, |formula| {
        FormulaEvaluator::evaluate_formula(formula, &EvaluationContext::new(vec!["t".to_string()], &nodes))
    });
}

#[test]
fn count_counts_what_is_there() {
    holds(&[
        ("Books.count()", "Integer(3)"),
        ("Scores.count()", "Integer(3)"),
        ("shops.count()", "Integer(2)"),
        ("Nobody.count()", "Integer(0)"),
        ("none.count()", "Integer(0)"),
        (
            "Books.count(|x| x/read > 0)",
            "Formula error: count() takes no arguments; filter(...).count() counts those that match",
        ),
    ]);
}

#[test]
fn map_gives_a_value_for_each() {
    holds(&[
        ("Books.map(|x| x/pages).sum()", "Integer(1088)"),
        ("Scores.map(|x| x * 2).first()", "Integer(20)"),
        (r#"shops.map(|x| x + "!").first()"#, r#"String("lidl!")"#),
        ("Nobody.map(|x| x/pages).count()", "Integer(0)"),
        // An expression that is no lambda has each entry as `x`.
        ("Books.map(x/pages).sum()", "Integer(1088)"),
        ("Scores.map(x * 2).sum()", "Integer(120)"),
        ("Books.map().count()", "Formula error: map(lambda) takes exactly 1 argument"),
        // What fails for an entry is nothing in its place, and the entry still counts.
        ("Books.map(|x| days_since(x/title)).count()", "Integer(3)"),
        ("Books.map(|x| days_since(x/title)).first()", "Null"),
    ]);
}

#[test]
fn filter_keeps_those_that_match() {
    holds(&[
        // An equality on a field, answered from an index, and by going through the entries.
        (r#"Books.filter(|x| x/title == "Emma").count()"#, "Integer(1)"),
        ("Books.filter(|x| x/pages > 400).count()", "Integer(2)"),
        (r#"Books.filter(|x| x/title == "Emma" && x/pages > 400).count()"#, "Integer(1)"),
        (r#"Books.filter(|x| length(x/title) == 4).count()"#, "Integer(3)"),
        (r#"Books.filter(|x| x/title == "Solaris").count()"#, "Integer(0)"),
        ("Scores.filter(|x| x > 10).sum()", "Integer(50)"),
        (r#"shops.filter(|x| x == "edeka").count()"#, "Integer(1)"),
        ("Nobody.filter(|x| x/pages > 0).count()", "Integer(0)"),
        ("Books.filter(x/pages > 400).count()", "Integer(2)"),
        ("Books.filter().count()", "Formula error: filter(lambda) takes exactly 1 argument"),
        // An entry the condition fails for does not match.
        ("Books.filter(|x| days_since(x/title) > 0).count()", "Integer(0)"),
    ]);
}

#[test]
fn find_looks_an_entry_up_by_the_lists_key() {
    holds(&[
        (r#"Books.find("Emma").count()"#, "Integer(1)"),
        (r#"Books.find("Solaris").count()"#, "Integer(0)"),
        // After another call there is no index, and the entries are gone through.
        (r#"Books.filter(|x| x/pages > 400).find("Emma").count()"#, "Integer(1)"),
        (r#"Books.filter(|x| x/pages > 400).find("Ubik").count()"#, "Integer(0)"),
        (r#"Nobody.find("Emma").count()"#, "Integer(0)"),
        ("Books.find(Nobody.first()).count()", "Integer(0)"),
        ("Books.find().count()", "Formula error: find(key) takes exactly 1 argument"),
        (r#"Loose.find("Dune").count()"#, "Validation error: find() base does not declare a key parameter"),
        ("Scores.find(10).count()", "Validation error: find() base does not declare a key parameter"),
        (r#"Books.find(days_since("soon")).count()"#, "Formula error: days_since: unable to parse timestamp/date"),
    ]);
}

#[test]
fn first_gives_the_first_or_the_default() {
    holds(&[
        ("Scores.first()", "Integer(10)"),
        ("shops.first()", r#"String("lidl")"#),
        // An entry with fields has no value of its own.
        ("Books.first()", "Null"),
        ("Silence.first()", "Null"),
        ("Silence.first(5)", "Integer(5)"),
        ("Scores.first(5)", "Integer(10)"),
        (r#"none.first("any")"#, r#"String("any")"#),
        // The default is worked out whether or not it is wanted.
        (r#"Scores.first(days_since("soon"))"#, "Formula error: days_since: unable to parse timestamp/date"),
    ]);
}

#[test]
fn reduce_folds_from_its_start() {
    holds(&[
        ("Books.reduce(0, |acc, x| acc + x/pages)", "Integer(1088)"),
        ("Scores.reduce(1, |acc, x| acc + x)", "Integer(61)"),
        (r#"shops.reduce("", |acc, x| acc + x)"#, r#"String("lidledeka")"#),
        ("Silence.reduce(7, |acc, x| acc + x)", "Integer(7)"),
        ("Scores.reduce(0)", "Formula error: reduce(start, lambda) takes exactly 2 arguments"),
        ("Scores.reduce()", "Formula error: reduce(start, lambda) takes exactly 2 arguments"),
        // One entry that fails fails the whole, unlike `map` and `sum`.
        (
            "Books.reduce(0, |acc, x| acc + days_since(x/title))",
            "Formula error: days_since: unable to parse timestamp/date",
        ),
    ]);
}

#[test]
fn sum_adds_up_what_is_a_number() {
    holds(&[
        ("Scores.sum()", "Integer(60)"),
        ("Words.sum()", "Integer(7)"),
        ("Books.sum()", "Integer(0)"),
        ("Silence.sum()", "Integer(0)"),
        ("Books.sum(|x| x/pages)", "Integer(1088)"),
        ("Scores.sum(|x| x / 4)", "Integer(15)"),
        ("Nobody.sum(|x| x/pages)", "Integer(0)"),
        ("Books.sum(|x| days_since(x/title))", "Integer(0)"),
        // With no lambda, an entry's fields are read by name, and a value as `x`.
        ("Books.sum(pages)", "Integer(1088)"),
        ("Books.sum(pages - read)", "Integer(874)"),
        ("Scores.map(|x| x).sum(x * 2)", "Integer(120)"),
        ("Words.map(|x| length(x)).sum(x + 1)", "Integer(13)"),
        ("Scores.sum(x * 2)", "Integer(120)"),
        ("Books.sum(x/pages)", "Integer(1088)"),
        // A field named `x` is the entry's own, read by its name as any other.
        ("Dots.sum(x)", "Integer(7)"),
        ("Dots.sum(x * y)", "Integer(26)"),
        ("Dots.sum(|x| x/x)", "Integer(7)"),
    ]);
}

#[test]
fn avg_and_average_are_the_mean_of_what_is_a_number() {
    for name in ["avg", "average"] {
        let rows: Vec<(String, &str)> = vec![
            (format!("Scores.{name}()"), "Float(20.0)"),
            (format!("Words.{name}()"), "Float(7.0)"),
            (format!("Books.{name}()"), "Null"),
            (format!("Silence.{name}()"), "Null"),
            (format!("Books.{name}(|x| x/read)"), "Float(71.33333333333333)"),
            (format!("Scores.{name}(|x| x / 4)"), "Float(5.0)"),
            (format!("Nobody.{name}(|x| x/pages)"), "Null"),
            (format!("Books.{name}(|x| days_since(x/title))"), "Null"),
            (format!("Books.{name}(read * 3)"), "Float(214.0)"),
            (format!("Scores.map(|x| x).{name}(x * 2)"), "Float(40.0)"),
            (format!("Scores.{name}(x * 2)"), "Float(40.0)"),
            (format!("Dots.{name}(x)"), "Float(3.5)"),
        ];
        let rows: Vec<(&str, &str)> = rows.iter().map(|(formula, answer)| (formula.as_str(), *answer)).collect();
        holds(&rows);
    }
}

#[test]
fn max_and_min_are_the_largest_and_the_smallest() {
    holds(&[
        ("Scores.max()", "Integer(30)"),
        ("Scores.min()", "Integer(10)"),
        ("Words.max()", r#"String("pear")"#),
        ("Words.min()", r#"String("7")"#),
        ("Books.map(|x| x/pages).max()", "Integer(474)"),
        ("Books.map(|x| x/pages).min()", "Integer(202)"),
        ("Books.max()", "Null"),
        ("Books.min()", "Null"),
        ("Silence.max()", "Null"),
        ("Silence.min()", "Null"),
        ("Books.max(|x| x/pages)", "Integer(474)"),
        ("Books.min(|x| x/pages)", "Integer(202)"),
        ("Books.max(|x| x/title)", r#"String("Ubik")"#),
        ("Books.filter(|x| x/pages < 450).max(|x| x/pages - x/read)", "Integer(400)"),
        ("Scores.max(|x| 0 - x)", "Integer(-10)"),
        ("Scores.min(|x| 0 - x)", "Integer(-30)"),
        ("Scores.map(|x| x).max(|x| 0 - x)", "Integer(-10)"),
        ("Nobody.max(|x| x/pages)", "Null"),
        ("Nobody.min(|x| x/pages)", "Null"),
        ("Books.max(|x| days_since(x/title))", "Null"),
        // With no lambda, as `sum` reads it.
        ("Books.max(pages)", "Integer(474)"),
        ("Books.min(pages - read)", "Integer(0)"),
        ("Scores.max(x * 2)", "Integer(60)"),
        ("Dots.max(x)", "Integer(5)"),
        ("Dots.min(x)", "Integer(2)"),
    ]);
}

#[test]
fn max_and_min_pass_over_what_is_empty() {
    holds(&[
        ("Tasks.map(|x| x/due).min()", r#"String("2026-08-10")"#),
        ("Tasks.map(|x| x/due).max()", r#"String("2026-08-12")"#),
        ("Tasks.map(|x| x/note).min()", r#"String("apple")"#),
        ("Tasks.map(|x| x/note).max()", r#"String("pear")"#),
        (r#"Tasks.map(|x| x/minutes > 0 ? x/minutes : "").min()"#, "Integer(5)"),
        (r#"Tasks.map(|x| x/minutes > 0 ? 0 - x/minutes : "").max()"#, "Integer(-5)"),
        // Nothing for an entry the lambda fails on.
        ("Tasks.map(|x| day(x/due)).min()", r#"String("2026-08-10")"#),
        // The same through a lambda of their own.
        ("Tasks.min(|x| x/due)", r#"String("2026-08-10")"#),
        ("Tasks.max(|x| x/due)", r#"String("2026-08-12")"#),
        ("Tasks.min(|x| day(x/due))", r#"String("2026-08-10")"#),
        // Zero is a value.
        ("Tasks.map(|x| x/minutes).min()", "Integer(0)"),
        // With nothing else there, what is empty is the answer.
        (r#"Tasks.filter(|x| x/minutes == 0).map(|x| x/due).min() == """#, "Boolean(true)"),
        (r#"Tasks.filter(|x| x/minutes == 0).map(|x| x/due).max() == """#, "Boolean(true)"),
    ]);
}

#[test]
fn an_argument_too_many_is_refused() {
    holds(&[
        ("Books.max(|x| x/pages, 1)", "Formula error: max(lambda) takes at most 1 argument"),
        ("Books.min(|x| x/pages, 1)", "Formula error: min(lambda) takes at most 1 argument"),
        ("Scores.sum(|x| x, 1)", "Formula error: sum(lambda) takes at most 1 argument"),
        ("Scores.avg(|x| x * 2, 1)", "Formula error: avg(lambda) takes at most 1 argument"),
        ("Scores.map(|x| x, 1).count()", "Formula error: map(lambda) takes exactly 1 argument"),
        ("Scores.filter(|x| x > 10, 1).count()", "Formula error: filter(lambda) takes exactly 1 argument"),
        (r#"Books.find("Emma", 1).count()"#, "Formula error: find(key) takes exactly 1 argument"),
        ("Silence.first(5, 6)", "Formula error: first(default) takes at most 1 argument"),
    ]);
}

#[test]
fn a_grid_gives_its_cells_a_row_a_column_or_one_cell() {
    holds(&[
        ("Board.cells().count()", "Integer(6)"),
        ("Board.cells().sum()", "Integer(12)"),
        ("Board.row(0).sum()", "Integer(5)"),
        ("Board.row(1).count()", "Integer(3)"),
        ("Board.column(2).sum()", "Integer(7)"),
        ("Board.column(0).count()", "Integer(2)"),
        ("Board.at(1, 0)", "Integer(5)"),
        ("Board.at(0, 0)", "Integer(0)"),
        ("Board.cells(1).count()", "Formula error: cells() takes 0 argument(s)"),
        ("Board.row().count()", "Formula error: row() takes 1 argument(s)"),
        ("Board.column(1, 2).count()", "Formula error: column() takes 1 argument(s)"),
        ("Board.at(1)", "Formula error: at() takes 2 argument(s)"),
        ("Board.row(2).count()", "Formula error: grid 'Board' is 3 by 2, and has no row[2]"),
        ("Board.column(3).count()", "Formula error: grid 'Board' is 3 by 2, and has no column[3]"),
        ("Board.at(3, 0)", "Formula error: grid 'Board' is 3 by 2, and has no at[3, 0]"),
        ("Board.row(-1).count()", "Formula error: row() wants a place from 0, not Integer(-1)"),
        ("Board.column(0.5).count()", "Formula error: column() wants a place from 0, not Float(0.5)"),
        (r#"Board.at("a", 0)"#, r#"Formula error: at() wants a place from 0, not String("a")"#),
        ("Board.at(Nobody.first(), 0)", "Formula error: at() wants a place from 0, not Null"),
        (r#"Board.at(days_since("soon"), 0)"#, "Formula error: days_since: unable to parse timestamp/date"),
    ]);
}

#[test]
fn an_array_gives_its_elements_or_one() {
    holds(&[
        ("Week.cells().sum()", "Integer(4)"),
        ("Week.at(1)", "Integer(4)"),
        ("Week.cells(1).count()", "Formula error: cells() takes 0 argument(s)"),
        ("Week.at()", "Formula error: at() takes 1 argument(s)"),
        ("Week.at(3)", "Formula error: array 'Week' is 3 long, and has no at(3)"),
        ("Week.at(-1)", "Formula error: at() wants a place from 0, not Integer(-1)"),
        ("Week.row(0).count()", "Formula error: Unknown method: row"),
        ("Week.column(0).count()", "Formula error: Unknown method: column"),
    ]);
}

#[test]
fn a_calendar_gives_its_days_or_one() {
    holds(&[
        ("Days.cells().count()", "Integer(3)"),
        ("Days.cells().sum()", "Integer(9)"),
        (r#"Days.at("2026-08-11")"#, "Integer(9)"),
        // A day it holds no cell for reads as an empty one.
        (r#"Days.at("2020-01-01")"#, "Integer(0)"),
        ("Days.cells(1).count()", "Formula error: cells() takes no arguments"),
        ("Days.at()", "Formula error: a calendar's at() takes 1 argument, a date"),
        ("Days.at(1)", "Formula error: a calendar's at() wants a date, not Integer(1)"),
        (r#"Days.at("soon")"#, r#"Formula error: a calendar's at() wants a date, not String("soon")"#),
        ("Days.at(Nobody.first())", "Formula error: a calendar's at() wants a date, not Null"),
        ("Days.row(0).count()", "Formula error: Unknown method: row"),
    ]);
}

#[test]
fn a_plain_list_has_no_cells() {
    holds(&[
        ("Scores.cells().count()", "Formula error: Unknown method: cells"),
        ("Scores.row(0).count()", "Formula error: Unknown method: row"),
        ("Scores.column(0).count()", "Formula error: Unknown method: column"),
        ("Scores.at(0)", "Formula error: Unknown method: at"),
        // Nor has a grid, once its cells were picked.
        ("Board.row(0).at(1, 0)", "Formula error: Unknown method: at"),
    ]);
}

#[test]
fn a_chain_that_gives_no_value_says_so() {
    holds(&[
        ("Books.last()", "Formula error: Unknown method: last"),
        ("Nobody.last()", "Formula error: Unknown method: last"),
        ("Books.filter(|x| x/read > 0)", "Formula error: Method chain must end with an aggregate or reduce"),
        ("Books.map(|x| x/pages)", "Formula error: Method chain must end with an aggregate or reduce"),
        (r#"Books.find("Emma")"#, "Formula error: Method chain must end with an aggregate or reduce"),
        ("Board.cells()", "Formula error: Method chain must end with an aggregate or reduce"),
        // A list that is not there gives nothing, and whatever is asked of it with it.
        ("Nowhere.count()", "Null"),
        ("Nowhere.last()", "Null"),
        ("today().count()", "Null"),
        ("files().count()", "Formula error: Unknown function: files"),
    ]);
}

#[test]
fn a_path_after_a_chain_reads_the_entry_it_names() {
    holds(&[
        (r#"Books.find("Emma")/pages"#, "Integer(474)"),
        (r#"Books.filter(|x| x/title == "Emma")/pages"#, "Integer(474)"),
        ("Books.filter(|x| x/pages < 300)/title", r#"String("Ubik")"#),
        (r#"Books.filter(|x| x/title == "Ubik" && x/pages < 300)/read"#, "Integer(202)"),
        ("Books.first()/title", r#"String("Dune")"#),
        (r#"Books.filter(|x| x/pages > 400).find("Emma")/pages"#, "Integer(474)"),
        ("Books.filter(|x| x/pages > 400).first()/title", r#"String("Dune")"#),
        // Nothing matched is nothing, or the default `first` was given.
        (r#"Books.find("Solaris")/pages"#, "Null"),
        (r#"Books.filter(|x| x/title == "Solaris")/pages"#, "Null"),
        ("Books.filter(|x| x/pages > 900)/pages", "Null"),
        ("Nobody.first()/title", "Null"),
        (r#"Nobody.first("none")/title"#, r#"String("none")"#),
        (
            "Books.filter(|x| x/pages > 400)/title",
            "Formula error: 2 things match, so which one is meant by /title is not said",
        ),
        (r#"Books.find("Emma")/author"#, "Formula error: Path segment not found: author"),
    ]);
}

/// Only what happens today: with a path after it, a chain called wrongly names nothing, and what
/// was wrong with it is not said.
#[test]
fn a_path_after_a_chain_called_wrongly_has_no_base() {
    let nothing = "Formula error: Base of path does not resolve to a node";
    holds(&[
        ("Books.find()/pages", nothing),
        ("Books.filter()/pages", nothing),
        (r#"Loose.find("Dune")/pages"#, nothing),
        (r#"Books.find(days_since("soon"))/pages"#, nothing),
        ("Books.map(|x| x)/pages", nothing),
        ("Books.last()/pages", nothing),
        (r#"Books.find("Emma", 1)/pages"#, nothing),
        (r#"Books.filter(|x| x/title == "Emma", 1)/pages"#, nothing),
        ("Books.first(5, 6)/pages", nothing),
        ("Nobody.first(5, 6)/pages", nothing),
        ("Board.at(3, 0)/n", nothing),
        ("Nowhere.first()/pages", nothing),
    ]);
}
