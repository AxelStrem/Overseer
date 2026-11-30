//! Spellings the engine still reads for a while, each with the one to write instead.
//!
//! When two spellings said the same thing, one is kept and the other read on for a while, so that
//! a document written with it goes on working while its author is told which to write. Every
//! such spelling is a row of `OLD`: the places that read it go on reading it, and `report` puts a
//! problem on each node that writes it, in `PROBLEM`, which the page draws on the node and the
//! preview lists. Once a spelling has been reported for long enough, its row and the place that
//! reads it go together.
//!
//! Only what the text writes is looked at: a formula that works out to an old value is not.

use crate::types::{OverseerNode, OverseerValue};

pub use crate::marks::SPELLING_PROBLEM as PROBLEM;

/// What an old spelling is.
enum Old {
    /// The node's own type.
    Type(&'static str),
    /// A parameter of that name.
    Param(&'static str),
    /// A parameter written with that value, as text.
    Value(&'static str, &'static str),
    /// The node's own name: an event, `on toggle`.
    Name(&'static str),
    /// A parameter written as text that holds a formula, `by="$(x/title)"`, which reads `x`
    /// without declaring it.
    Quoted(&'static str),
    /// A key written `- name = ...` with that name: a field of a list entry, or of a theme's
    /// backdrop layer. A field a template declares under the old name is not one, so a
    /// document's own field of that name, which nothing reads for it, is left alone.
    Key(&'static str),
}

/// One spelling read for a while: what it is, on which node types (any, when empty), and what to
/// write instead.
struct Row {
    old: Old,
    on: &'static [&'static str],
    write: &'static str,
}

/// The actions that find an entry by `key-field` and `key-value`.
const KEYED: &[&str] = &["set", "ensure_in_list", "remove", "remove_from_list", "set_in_list", "move"];

const OLD: &[Row] = &[
    Row { old: Old::Param("key_precision"), on: &["list"], write: "key-precision" },
    Row { old: Old::Param("keyPrecision"), on: &["list"], write: "key-precision" },
    Row { old: Old::Param("sort_by"), on: &[], write: "sort-by" },
    Row { old: Old::Param("on_top"), on: &[], write: "on-top" },
    Row { old: Old::Param("keyField"), on: KEYED, write: "key-field" },
    Row { old: Old::Param("keyValue"), on: KEYED, write: "key-value" },
    Row { old: Old::Param("fromList"), on: &["set"], write: "from-list" },
    Row { old: Old::Param("fromPath"), on: &["set"], write: "from-path" },
    Row { old: Old::Param("from"), on: &["remove", "remove_from_list"], write: "list" },
    Row { old: Old::Param("path"), on: &["clear_list"], write: "list" },
    Row { old: Old::Param("offsetSeconds"), on: &["set_now_ts"], write: "offset" },
    Row { old: Old::Param("to"), on: &["append", "prepend"], write: "list" },
    Row { old: Old::Type("remove_from_list"), on: &[], write: "remove" },
    Row { old: Old::Param("preload"), on: &["mount"], write: "lazy=false" },
    Row { old: Old::Value("position", "prepend"), on: &["ensure_in_list"], write: "position=\"first\"" },
    Row { old: Old::Param("horizontal-size"), on: &[], write: "width" },
    Row { old: Old::Param("border"), on: &[], write: "border-style, border-top, border-bottom, border-left or border-right" },
    Row { old: Old::Value("font-weight", "bolder"), on: &[], write: "font-weight=\"bold\" or a weight from 100 to 900" },
    Row { old: Old::Value("font-weight", "lighter"), on: &[], write: "font-weight=\"normal\" or a weight from 100 to 900" },
    Row { old: Old::Type("checkbox"), on: &[], write: "bool" },
    Row { old: Old::Param("span"), on: &["calendar"], write: "period" },
    Row { old: Old::Param("layout"), on: &["calendar"], write: "view" },
    Row { old: Old::Type("set_now"), on: &[], write: "set (path=...) = $(today())" },
    Row {
        old: Old::Type("set_now_ts"),
        on: &[],
        write: "set (path=...) = $(now()), or $(date_add_hours(now(), seconds / 3600)) for an offset",
    },
    Row { old: Old::Param("kind"), on: &["string", "textbox"], write: "view" },
    Row {
        old: Old::Param("mode"),
        on: &["timestamp"],
        write: "format=\"elapsed\" or \"remaining\", with a clock style in clock=",
    },
    Row { old: Old::Name("toggle"), on: &["on"], write: "on change" },
    Row { old: Old::Name("check"), on: &["on"], write: "on change with an if on the field's value" },
    Row { old: Old::Name("uncheck"), on: &["on"], write: "on change with an if on the field's value" },
    Row {
        old: Old::Quoted("by"),
        on: &["sort"],
        write: "the field's name, by=\"title\", or a lambda, by=$(|x| x/title)",
    },
    Row { old: Old::Key("colour"), on: &[], write: "- color, and color in the template the entry is made from" },
];

/// The parameter `name`, or the first of its old spellings `old` the node writes when it does not
/// write `name` itself. Every place that reads a renamed parameter reads it through this, so that
/// both spellings work the same while the old one is reported.
pub fn param<'a>(
    params: &'a crate::types::Params,
    name: &str,
    old: &[&str],
) -> Option<&'a OverseerValue> {
    params.get(name).or_else(|| old.iter().find_map(|o| params.get(*o)))
}

/// What a node writes in an old spelling, said a sentence each.
fn found_on(node: &OverseerNode) -> Vec<String> {
    let mut found = Vec::new();
    for row in OLD {
        if !row.on.is_empty() && !row.on.contains(&node.node_type.as_str()) {
            continue;
        }
        let said = match row.old {
            Old::Type(old) => (node.node_type == old).then(|| format!("the type {}", old)),
            Old::Name(old) => (node.name == old).then(|| format!("on {}", old)),
            Old::Key(old) => (node.name == old && node.authored_dash).then(|| format!("- {}", old)),
            Old::Param(old) => node.parameters.contains_key(old).then(|| format!("{}=", old)),
            Old::Quoted(param) => match node.parameters.get(param) {
                Some(OverseerValue::String(s)) if s.trim_start().starts_with("$(") => {
                    Some(format!("{}=\"{}\"", param, s.trim()))
                }
                _ => None,
            },
            Old::Value(param, old) => match node.parameters.get(param) {
                Some(OverseerValue::String(s)) if s.trim().eq_ignore_ascii_case(old) => {
                    Some(format!("{}=\"{}\"", param, old))
                }
                _ => None,
            },
        };
        if let Some(said) = said {
            found.push(format!("{} is an old spelling, read for now: write {}", said, row.write));
        }
    }
    found
}

/// Puts on each node what it writes in an old spelling, and takes it off one that no longer does.
///
/// An event's block and the actions in it draw nothing, so what they write is said on the node
/// that holds the event - the button, the field - where a person sees it.
pub fn report(nodes: &mut [OverseerNode]) {
    for node in nodes.iter_mut() {
        let mut found = found_on(node);
        report_on(node, &mut found);
        set(node, found);
    }
}

/// The children of `node`, told what they write: an event block's findings go up into `found`.
fn report_on(node: &mut OverseerNode, found: &mut Vec<String>) {
    for child in node.children.iter_mut() {
        if child.node_type == "on" {
            child.parameters.remove(PROBLEM);
            found.extend(found_on(child));
            gather(child, found);
        } else {
            let mut own = found_on(child);
            report_on(child, &mut own);
            set(child, own);
        }
    }
}

/// Everything an event block and the actions in it write in an old spelling.
fn gather(node: &OverseerNode, found: &mut Vec<String>) {
    for child in &node.children {
        found.extend(found_on(child));
        gather(child, found);
    }
}

fn set(node: &mut OverseerNode, found: Vec<String>) {
    if found.is_empty() {
        node.parameters.remove(PROBLEM);
    } else {
        node.parameters.insert(PROBLEM.to_string(), OverseerValue::String(found.join("; ")));
    }
}
