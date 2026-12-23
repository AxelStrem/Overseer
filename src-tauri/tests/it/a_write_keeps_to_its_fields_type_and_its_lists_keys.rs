//! A value written into a field is one the field can hold, and a key written into an entry is one
//! no other entry of its list holds - whichever way the write arrives.
//!
//! An `append` refused a key already held, but a `set` wrote it, and the list then held two
//! entries at one address, which every later remove, change or move by that key is refused for.
//! And nothing looked at a field's type: `words` went into an `int` as `- n = "words"`, by a
//! button, by the API and typed into the page.

use crate::common::serial;
use overseer::app_api::{self, ValueWrite};
use overseer::server::{DocumentRoot, RequestError};
use overseer::types::OverseerValue;

const DOCUMENT: &str = r#"div (hidden=true) {
    div Row (layout="horizontal") {
        string k = ""
        int n = 0
        float f = 0.0
        bool b = false
        date d = "2026-01-01"
        timestamp at = "2026-01-01T00:00:00Z"
        string s = ""
    }
    div Wrapped {
        div (layout="horizontal") {
            string k = ""
            int n = 0
        }
    }
    div Counted {
        int id = 0
        string s = ""
    }
    div Day {
        timestamp day = ""
        int n = 0
    }
}

tab t (mutable=true) {
    list Items (entry=<Row>, key="k") {
        - {
            - k = "a"
            - n = 1
        }
        - {
            - k = "b"
            - n = 2
        }
    }

    list Rows (entry=<Wrapped>, key="k") {
        - {
            - k = "a"
        }
        - {
            - k = "b"
        }
    }

    list Numbers (entry=<Counted>, key="id") {
        - {
            - id = 1
        }
        - {
            - id = 2
        }
    }

    list Days (entry=<Day>, key="day", key-precision="day") {
        - {
            - day = "2026-03-01T08:00:00Z"
        }
        - {
            - day = "2026-03-02T08:00:00Z"
        }
    }

    list Loose (entry=<Row>) {
        - {
            - k = "a"
        }
        - {
            - k = "b"
        }
    }

    list Twice (entry=<Row>, key="k") {
        - {
            - k = "same"
        }
        - {
            - k = "same"
        }
    }

    div press {
@BUTTONS@    }
}
"#;

/// The document with one button, `go`, that runs this.
fn with(action: &str) -> String {
    let button = format!("        button go {{\n            on click {{\n                {}\n            }}\n        }}\n", action);
    DOCUMENT.replace("@BUTTONS@", &button)
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn holding(text: &str) -> Folder {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("overseer_keeps_to_{}_{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("d.os"), text).unwrap();
        app_api::forget_baseline();
        Folder(root)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.0.join("d.os")).unwrap()
    }

    fn server(&self) -> DocumentRoot {
        DocumentRoot::new(&self.0).unwrap()
    }
}

/// Presses a button that runs `action`; a refusal must be one said to whoever pressed, and leave
/// the file as it was.
fn refused(action: &str) -> String {
    let _guard = serial();
    let before = with(action);
    let folder = Folder::holding(&before);
    let outcome = folder.server().run_event("d.os", "t/press/go", "click").map(|_| ());
    assert_eq!(folder.text(), before, "`{}` wrote something", action);
    match outcome {
        Err(RequestError::Refused(said)) => said,
        other => panic!("`{}` was not refused with a sentence: {:?}", action, other),
    }
}

/// The lines a press of `action` added to the file.
fn written(action: &str) -> Vec<String> {
    let _guard = serial();
    let before = with(action);
    let folder = Folder::holding(&before);
    folder
        .server()
        .run_event("d.os", "t/press/go", "click")
        .unwrap_or_else(|e| panic!("`{}` was refused: {}", action, e));
    let mut had: Vec<&str> = before.lines().collect();
    let after = folder.text();
    let mut gained = Vec::new();
    for line in after.lines() {
        match had.iter().position(|l| *l == line) {
            Some(at) => {
                had.remove(at);
            }
            None => gained.push(line.trim().to_string()),
        }
    }
    gained
}

#[test]
fn a_key_another_entry_holds_is_refused_however_it_is_written() {
    for action in [
        r#"set (path="/t/Items/[a]/k") = "b""#,
        r#"set (path="/t/Items/[a]/k") = $("" + "b")"#,
        r#"set_in_list (list="/t/Items", key-value="a", field="k") = "b""#,
        r#"set (path="/t/Rows/[a]/k") = "b""#,
        r#"set (path="/t/Numbers/[1]/id") = 2"#,
        r#"set (path="/t/Numbers/[1]/id") = "2""#,
        r#"inc (path="/t/Numbers/[1]/id")"#,
        r#"dec (path="/t/Numbers/[2]/id")"#,
        r#"set (path="/t/Days/[2026-03-01T08:00:00Z]/day") = "2026-03-02T21:00:00Z""#,
        r#"set (path="/t/Items/[a]", from-list="/t/Items", key-field="k", key-value="b")"#,
        r#"set (path="/t/Items/[a]", from-path="/t/Items/[b]")"#,
    ] {
        let said = refused(action);
        assert!(said.contains("already holds"), "`{}`: {}", action, said);
    }
}

#[test]
fn an_entry_is_not_left_without_its_key() {
    for action in [
        r#"set (path="/t/Items/[a]/k") = """#,
        r#"set (path="/t/Items/[a]/k") = "  ""#,
        r#"clear (path="/t/Items/[a]/k")"#,
    ] {
        let said = refused(action);
        assert!(said.contains("has none"), "`{}`: {}", action, said);
    }
}

#[test]
fn a_key_no_other_entry_holds_is_written() {
    assert_eq!(written(r#"set (path="/t/Items/[a]/k") = "c""#), ["- k = \"c\""]);
    assert_eq!(written(r#"set (path="/t/Rows/[a]/k") = "c""#), ["- k = \"c\""]);
    assert_eq!(written(r#"inc (path="/t/Numbers/[2]/id")"#), ["- id = 3"]);
    // Another moment of the entry's own day is still its own key.
    assert_eq!(
        written(r#"set (path="/t/Days/[2026-03-01T08:00:00Z]/day") = "2026-03-01T21:00:00Z""#),
        ["- day = \"2026-03-01T21:00:00Z\""]
    );
}

#[test]
fn the_key_an_entry_has_can_be_written_again() {
    assert!(written(r#"set (path="/t/Items/[a]/k") = "a""#).is_empty());
    // In a list that holds it twice already, which a write of the same key makes no worse.
    assert!(written(r#"set (path="/t/Twice/Row__1/k") = "same""#).is_empty());
}

#[test]
fn a_list_without_a_key_takes_a_repeat_and_a_blank() {
    assert_eq!(written(r#"set (path="/t/Loose/Row__1/k") = "b""#), ["- k = \"b\""]);
}

#[test]
fn a_value_that_does_not_read_as_the_fields_type_is_refused() {
    for action in [
        r#"set (path="/t/Items/[a]/n") = "words""#,
        r#"set (path="/t/Items/[a]/n") = true"#,
        r#"set (path="/t/Items/[a]/f") = "words""#,
        r#"set (path="/t/Items/[a]/b") = "maybe""#,
        r#"set (path="/t/Items/[a]/d") = "tomorrow""#,
        r#"set (path="/t/Items/[a]/d") = "2026-02-31""#,
        r#"set (path="/t/Items/[a]/d") = 5"#,
        r#"set (path="/t/Items/[a]/at") = "noon""#,
        r#"set_in_list (list="/t/Items", key-value="a", field="n") = "words""#,
        r#"set_now (path="/t/Items/[a]/n")"#,
        r#"append (list="/t/Items") { - k = "c" - n = "words" }"#,
        r#"prepend (list="/t/Items") { - k = "c" - d = "words" }"#,
        r#"append (list="/t/Rows") { - k = "c" - n = "words" }"#,
        r#"append (list="/t/Numbers") { - id = "words" }"#,
        r#"ensure_in_list (list="/t/Numbers", key-value="words")"#,
    ] {
        let said = refused(action);
        assert!(said.contains(" takes "), "`{}`: {}", action, said);
    }
}

#[test]
fn a_value_that_reads_as_the_fields_type_is_written_as_it() {
    for (action, line) in [
        (r#"set (path="/t/Items/[a]/n") = "12""#, "- n = 12"),
        (r#"set (path="/t/Items/[a]/n") = " 12 ""#, "- n = 12"),
        (r#"set (path="/t/Items/[a]/f") = "3,5""#, "- f = 3.5"),
        (r#"set (path="/t/Items/[a]/b") = "yes""#, "- b = true"),
        (r#"set (path="/t/Items/[a]/d") = "2026-05-06""#, "- d = \"2026-05-06\""),
        (r#"set (path="/t/Items/[a]/at") = "2026-05-06T07:08:09Z""#, "- at = \"2026-05-06T07:08:09Z\""),
    ] {
        assert_eq!(written(action), [line], "`{}`", action);
    }
    let gained = written(r#"append (list="/t/Items") { - k = "c" - n = "12" }"#);
    assert!(gained.contains(&"- n = 12".to_string()), "{:?}", gained);
    // A moment put in a date is its day, not a moment in quotes.
    let gained = written(r#"set (path="/t/Items/[a]/d") = $(now())"#);
    assert_eq!(gained.len(), 1, "{:?}", gained);
    assert_eq!(gained[0].len(), "- d = \"2026-05-06\"".len(), "{:?}", gained);
}

#[test]
fn what_a_field_could_always_hold_is_written_as_given() {
    for (action, line) in [
        // A number that is not whole stays itself in an `int`, as one written in the file does.
        (r#"set (path="/t/Items/[a]/n") = $(3 / 2)"#, "- n = 1.5"),
        (r#"set (path="/t/Items/[a]/n", mode="formula") = $(1 + 1)"#, "- n = $(1 + 1)"),
        // The other ways a moment is written and read.
        (r#"set (path="/t/Items/[a]/at") = "2026-05-06 07:08""#, "- at = \"2026-05-06 07:08\""),
        (r#"set (path="/t/Items/[a]/at") = "2026-05-06""#, "- at = \"2026-05-06\""),
        (r#"set (path="/t/Items/[a]/d") = """#, "- d = \"\""),
        (r#"set (path="/t/Items/[a]/s") = 5"#, "- s = 5"),
    ] {
        assert_eq!(written(action), [line], "`{}`", action);
    }
}

#[test]
fn a_press_refused_by_a_later_write_keeps_nothing_of_the_earlier() {
    refused("set (path=\"/t/Items/[a]/n\") = 7\n                set (path=\"/t/Items/[a]/k\") = \"b\"");
}

#[test]
fn the_api_refuses_both_and_says_it_was_asked_wrongly() {
    let _guard = serial();
    let before = with(r#"set (path="/t/Items/[a]/n") = 1"#);
    let folder = Folder::holding(&before);
    let server = folder.server();
    let text = |s: &str| OverseerValue::String(s.into());
    let rejected = |outcome: Result<(), RequestError>, what: &str| {
        assert!(matches!(outcome, Err(RequestError::Rejected(_))), "{}: {:?}", what, outcome);
        assert_eq!(folder.text(), before, "{} wrote something", what);
    };
    rejected(server.set_at("d.os", "t/Items/[a]/n", text("words")).map(|_| ()), "a text into a number");
    rejected(server.set_at("d.os", "t/Items/[a]/k", text("b")).map(|_| ()), "a key already held");
    let fields = [("k".to_string(), text("c")), ("n".to_string(), text("words"))].into_iter().collect();
    rejected(server.append_at("d.os", "t/Items", &fields).map(|_| ()), "an entry with a text in a number");
}

#[test]
fn what_is_typed_in_the_page_keeps_to_the_same_rules() {
    let _guard = serial();
    let before = with(r#"set (path="/t/Items/[a]/n") = 1"#);
    let folder = Folder::holding(&before);
    let path = folder.0.join("d.os").to_string_lossy().into_owned();
    let entry = {
        let (_, nodes) = overseer::parser::parse_document(&before).unwrap();
        let mut nodes = nodes;
        overseer::resolver::resolve_document(&mut nodes);
        overseer::addressing::name_path(&nodes, "t/Items/[a]").unwrap()
    };
    for (field, value) in [("k", "b"), ("n", "words")] {
        let mut node_path = entry.clone();
        node_path.push(field.to_string());
        let write = ValueWrite { node_path, value: OverseerValue::String(value.into()) };
        let outcome = app_api::write_values_at(&path, "d.os", vec![write], "s").map(|_| ());
        assert!(
            matches!(outcome, Err(overseer::types::OverseerError::Refused(_))),
            "{} = {}: {:?}",
            field,
            value,
            outcome
        );
        assert_eq!(folder.text(), before);
    }
}

/// `d.os` beside other files, pressed once: the outcome, and whether every file is as it was.
fn pressed_beside(files: &[(&str, &str)]) -> (Result<(), RequestError>, bool) {
    let _guard = serial();
    let folder = Folder::holding(files[0].1);
    for (name, text) in &files[1..] {
        let file = folder.0.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let outcome = folder.server().run_event("d.os", "t/go", "click").map(|_| ());
    let same = files.iter().all(|(name, text)| std::fs::read_to_string(folder.0.join(name)).unwrap() == *text);
    (outcome, same)
}

#[test]
fn a_key_held_in_another_part_of_the_list_is_refused() {
    let host = r#"tab t (mutable=true) {
    div (hidden=true) {
        div Done {
            string k = ""
            timestamp at = "2026-11-02T10:00:00Z"
        }
    }
    list History (entry=<Done>, key="k", parts=$(|x| week(x/at))) { }
    button go {
        on click {
            set (path="../History/[a]/k") = "@KEY@"
        }
    }
}
"#;
    let old = "list History {\n    - {\n        - k = \"a\"\n        - at = \"2026-10-27T08:00:00Z\"\n    }\n}\n";
    let new = "list History {\n    - {\n        - k = \"b\"\n    }\n}\n";
    let press = |key: &str| {
        let host = host.replace("@KEY@", key);
        pressed_beside(&[
            ("d.os", &host),
            ("d.parts/History/2026-W44.os", old),
            ("d.parts/History/2026-W45.os", new),
        ])
    };
    let (outcome, same) = press("b");
    assert!(matches!(outcome, Err(RequestError::Refused(_))), "{:?}", outcome);
    assert!(same, "the refused press wrote something");
    let (outcome, same) = press("c");
    assert!(outcome.is_ok() && !same, "{:?}", outcome);
}

#[test]
fn a_write_through_a_mount_keeps_to_them_too() {
    let side = r#"tab s (mutable=true) {
    div (hidden=true) {
        div Thing {
            string k = ""
            int n = 0
        }
    }
    list Things (entry=<Thing>, key="k") {
        - {
            - k = "a"
        }
        - {
            - k = "b"
        }
    }
}
"#;
    let press = |write: &str| {
        let host = format!(
            "tab t (mutable=true) {{\n    mount M (lazy=false, mutable=true, source=\"side.os/s/Things\") {{ }}\n    button go {{\n        on click {{\n            set (path=\"../M/Things/[a]/{}\n        }}\n    }}\n}}\n",
            write
        );
        pressed_beside(&[("d.os", &host), ("side.os", side)])
    };
    for write in ["k\") = \"b\"", "n\") = \"words\""] {
        let (outcome, same) = press(write);
        assert!(matches!(outcome, Err(RequestError::Refused(_))), "{}: {:?}", write, outcome);
        assert!(same, "{} wrote something", write);
    }
    let (outcome, same) = press("n\") = \"12\"");
    assert!(outcome.is_ok() && !same, "{:?}", outcome);
}
