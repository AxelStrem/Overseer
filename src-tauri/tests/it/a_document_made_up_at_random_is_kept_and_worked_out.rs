//! Documents and broken text made up at random, from a fixed seed: shapes nobody thought
//! to write a test for. `OVERSEER_MADE_UP=<n>` makes n times as many, each time further on.

use crate::a_press_leaves_what_a_fresh_open_would_show::{try_out, Dice, Tried};
use crate::common::{serial, shared, shipped_documents};
use overseer::app_api;
use overseer::docmgr::manager::DocumentManager;
use overseer::file_ops::FileOperations;
use overseer::parser::parse_document;

const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

fn times(few: usize) -> usize {
    few * std::env::var("OVERSEER_MADE_UP").ok().and_then(|n| n.parse().ok()).unwrap_or(1)
}

impl Dice {
    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.roll(all.len())]
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.roll(n) == 0
    }
}

/// Pieces of the language thrown together, few of them a document.
const PIECES: &[&str] = &[
    "{", "}", "(", ")", "\"", "$(", "/*", "*/", "//", "<", ">", "=", "|", "é", "\\", ",", " ", "a ", "div a {",
    "int b = 1", "list L (x=1) {", "- {", "}", "\n", "\n", "\n", "\"t\"", "$(1 + (2))", "// c\n", "/* c */", "- \"v\"",
    "- k = 2", "- 3", "    ", "<T> t", "<T> {", "string s = \"x\" {",
];

fn soup(dice: &mut Dice) -> String {
    let between = dice.of(&["", " "]);
    let pieces: Vec<&str> = (0..1 + dice.roll(25)).map(|_| dice.of(PIECES)).collect();
    pieces.join(between)
}

/// A shipped document cut short, or with a few characters gone or put in where they do not belong.
fn broken(dice: &mut Dice, whole: &[Vec<char>]) -> String {
    let mut text = whole[dice.roll(whole.len())].clone();
    for _ in 0..1 + dice.roll(3) {
        let at = dice.roll(text.len().max(1));
        match dice.roll(4) {
            0 => text.truncate(at),
            1 => drop(text.drain(at..(at + 1 + dice.roll(12)).min(text.len()))),
            _ => drop(text.splice(at..at, dice.of(&PIECES[..17]).chars())),
        }
    }
    text.into_iter().collect()
}

#[test]
fn whatever_the_text_a_save_gives_it_back_as_it_was() {
    let _shared = shared();
    let whole: Vec<Vec<char>> = shipped_documents()
        .iter()
        .map(|file| std::fs::read_to_string(file).unwrap().replace("\r\n", "\n"))
        .filter(|text| text.len() < 20_000)
        .map(|text| text.chars().collect())
        .collect();
    let mut dice = Dice(SEED);
    let mut wrong = Vec::new();
    for i in 0..times(5000) {
        let text = if i % 5 == 0 { broken(&mut dice, &whole) } else { soup(&mut dice) };
        let text = if dice.one_in(3) { text.replace('\n', "\r\n") } else { text };
        let nodes = parse_document(&text).expect("the parser goes on past what it cannot read").1;
        // With no node to hold it the text is not the writer's to give back, and a save keeps it.
        if !nodes.is_empty() && FileOperations::serialize_nodes(&nodes).unwrap() != text {
            wrong.push(format!("read and written: {:?}", text));
        }
        if i % 25 == 0 && app_api::save_document_from_text(text.clone(), Vec::new()).unwrap() != text {
            wrong.push(format!("worked out and saved: {:?}", text));
        }
    }
    wrong.sort_by_key(String::len);
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
}

/// Keys that hold what addresses, formulas and the text itself are written with.
const ODD_KEYS: &[&str] = &[
    "A$AP", "a/b", "#_computed_value", "*", "x[1]", "a]b", "back\\\\slash", "say \\\"hi\\\"", "Named__2",
    "two words", "n0", "..", "a#1", "$(1)", "é", "// no", "{",
];

/// A document of fields, lists of entries that hold lists, unnamed divs, stacked templates and
/// buttons, with formulas from one to another in either direction. No two read each other. Every
/// comment, and every line that cannot be read, is one of its own.
struct MadeUp<'d> {
    dice: &'d mut Dice,
    text: String,
    indent: usize,
    marks: usize,
}

impl MadeUp<'_> {
    fn line(&mut self, line: &str) {
        if self.dice.one_in(9) {
            self.marks += 1;
            let mark = match self.dice.roll(5) {
                0 => format!("/* mark{}. */", self.marks),
                1 => format!("?? mark{}.", self.marks),
                _ => format!("// mark{}.", self.marks),
            };
            self.text += &format!("{}{}\n", "    ".repeat(self.indent), mark);
        }
        if self.dice.one_in(12) {
            self.text += "\n";
        }
        if line.starts_with('}') {
            self.indent -= 1;
        }
        self.text += &format!("{}{}\n", "    ".repeat(self.indent), line);
        if line.ends_with('{') {
            self.indent += 1;
        }
    }

    /// Fields `<prefix>0` to `<prefix><n>`, in any order, each formula over those numbered lower
    /// and over `also`.
    fn fields(&mut self, prefix: &str, n: usize, also: &[String]) {
        let mut order: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            order.swap(i, self.dice.roll(i + 1));
        }
        let mut open = 0;
        for i in order {
            if self.dice.one_in(4) {
                let wrapper = self.dice.of(&["div {", "div (layout=\"horizontal\") {"]);
                self.line(wrapper);
                open += 1;
            }
            let names: Vec<String> = (0..i).map(|j| format!("{prefix}{j}")).chain(also.iter().cloned()).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).chain(["1", "2"]).collect();
            let line = if i < 2 || self.dice.one_in(3) {
                format!("int {prefix}{i} = {}", self.dice.roll(9))
            } else {
                let operator = self.dice.of(&["+", "-", "*"]);
                let (a, b) = (self.dice.of(&names), self.dice.of(&names));
                match self.dice.roll(3) {
                    0 => format!("int {prefix}{i} = $({a} > {b} ? {a} : {b})"),
                    1 => format!("int {prefix}{i} (fallback=$({a} {operator} {b})) = null"),
                    _ => format!("int {prefix}{i} = $({a} {operator} {b})"),
                }
            };
            self.line(&line);
            if open > 0 && self.dice.one_in(2) {
                self.line("}");
                open -= 1;
            }
        }
        for _ in 0..open {
            self.line("}");
        }
    }

    fn entries(&mut self, prefix: &str, fields: usize, nested: Option<&str>) {
        for _ in 0..self.dice.roll(4) {
            self.line("- {");
            for i in 0..fields {
                if self.dice.one_in(3) {
                    let value = self.dice.roll(9);
                    self.line(&format!("- {prefix}{i} = {value}"));
                }
            }
            if let Some(list) = nested.filter(|_| self.dice.one_in(2)) {
                self.line(&format!("- {list} {{"));
                self.entries("p", 4, None);
                self.line("}");
            }
            self.line("}");
        }
    }

    fn button(&mut self, name: &str, list: &str, field: &str) {
        self.line(&format!("button {name} (label=\"{name}\") {{"));
        self.line("on click {");
        for _ in 0..1 + self.dice.roll(2) {
            let line = match self.dice.roll(6) {
                0 => format!("inc (path=\"../{field}\", by=1)"),
                1 => format!("set (path=\"../{field}\") = $(../{field} * 2)"),
                2 => format!("prepend (list=\"../{list}\") {{ }}"),
                3 => format!("sort (list=\"../{list}\", by=$(|x| x/{}1))", if list == "Inner" { "p" } else { "q" }),
                _ => format!("append (list=\"../{list}\") {{ - {}0 = $(../{field}) }}", if list == "Inner" { "p" } else { "q" }),
            };
            self.line(&line);
        }
        self.line("}");
        self.line("}");
    }

    fn document(mut self) -> (String, usize) {
        let entry = if self.dice.one_in(2) { "<Outer>" } else { "<Outer, Styled>" };
        self.line("div (hidden=true) {");
        self.line("div Part {");
        self.fields("p", 4, &[]);
        self.line("}");
        self.line("div Outer {");
        self.line("list Inner (entry=<Part>, movable=true) {");
        self.line("}");
        self.fields("q", 5, &["Inner.sum(|x| x/p3)".into(), "Inner.count()".into(), "f0".into()]);
        self.button("more", "Inner", "q0");
        self.line("}");
        self.line("div Named {");
        self.line("string name = \"\"");
        self.fields("n", 4, &["f0".into()]);
        self.line("}");
        self.line("div Styled {");
        self.line("- q1 = 7");
        self.line("}");
        self.line("}");
        self.line("tab main (label=\"Main\", mutable=true) {");
        self.fields("f", 6, &[
            "Rows.sum(|x| x/q4)".into(),
            "Rows.filter(|x| x/q3 > 2).count()".into(),
            "Rows.map(|x| x/Inner.count()).sum()".into(),
            "Other.sum(|x| x/p2)".into(),
            "Keyed.sum(|x| x/n3)".into(),
            "Keyed.filter(|x| x/n2 > 1).count()".into(),
        ]);
        self.line(&format!("list Rows (entry={entry}, movable=true) {{"));
        self.entries("q", 5, Some("Inner"));
        self.line("}");
        self.button("add", "Rows", "f1");
        self.line("list Other (entry=<Part>, movable=true) {");
        self.entries("p", 4, None);
        self.line("}");
        self.line("list Keyed (entry=<Named>, key=\"name\", movable=true) {");
        let from = self.dice.roll(ODD_KEYS.len());
        for i in 0..2 + self.dice.roll(3) {
            self.line("- {");
            let line = format!("- name = \"{}\"", ODD_KEYS[(from + i * 5) % ODD_KEYS.len()]);
            self.line(&line);
            let line = format!("- n0 = {}", self.dice.roll(9));
            self.line(&line);
            self.line("}");
        }
        self.line("}");
        self.line("}");
        if self.dice.one_in(2) {
            self.line("int after = $(main/f5 + main/Rows.count())");
        }
        (self.text, self.marks)
    }
}

#[test]
fn a_made_up_document_written_to_shows_what_a_fresh_open_does_and_loses_no_line() {
    made_up_documents_written_to(SEED);
}

#[test]
fn another_made_up_document_written_to_shows_what_a_fresh_open_does_and_loses_no_line() {
    made_up_documents_written_to(!SEED);
}

fn made_up_documents_written_to(seed: u64) {
    let _serial = serial();
    let folder = std::env::temp_dir().join(format!("overseer_made_up_{:x}_{}", seed, std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut dice = Dice(seed);
    let mut tried = Tried::default();
    for i in 0..times(20) {
        let (text, marks) = MadeUp { dice: &mut dice, text: String::new(), indent: 0, marks: 0 }.document();
        let text = if dice.one_in(3) { text.replace('\n', "\r\n") } else { text };
        let file = folder.join(format!("made_up_{i}.os"));
        std::fs::write(&file, &text).unwrap();
        let wrong = tried.wrong.len();
        DocumentManager::with_document_file(Some(file.clone()), || {
            try_out(&file, &folder, "made up", &mut dice, &mut tried)
        });
        let now = std::fs::read_to_string(&file).unwrap();
        let kept: Vec<usize> = (1..=marks).map(|mark| now.matches(&format!("mark{mark}.")).count()).collect();
        if kept.iter().any(|&times| times != 1) {
            tried.wrong.push(format!("made up: comments and broken lines, how often each is there now: {kept:?}\n{now}"));
        }
        if let Some(first) = tried.wrong.get_mut(wrong) {
            *first += &format!("\n--- it was\n{text}---");
        }
        std::fs::remove_file(&file).unwrap();
    }
    let _ = std::fs::remove_dir_all(&folder);
    let shown = tried.wrong.iter().take(4).cloned().collect::<Vec<_>>().join("\n\n");
    assert!(tried.wrong.is_empty(), "{} wrong of {}:\n{}", tried.wrong.len(), tried.done, shown);
    assert!(tried.done > 50, "only {} writes were made", tried.done);
}
