//! A document as a page opens it: every tab it is not showing sent as a stub.
//!
//! A page draws one tab of each tab system at a time, and the project tracker's History alone
//! was half of what an open sent. So an open names the tabs the page wants whole, by their index
//! paths, and each other tab goes as its node with its parameters - its header is drawn from
//! those - and without what it holds; the page asks for one with `app_api::read_tab_at` when it
//! is first shown. What is kept for the viewer stays whole: the changes a write answers with are
//! worked out against it, and the page drops those that fall inside a tab it holds as a stub.
//!
//! A stub keeps what the page reads of a tab without drawing it: its `on` children, which say what
//! runs when the document opens or the clock ticks, and its `context` children. A list inside it
//! that a vocabulary names - a project's History, whose items the comments in Open name as chips -
//! is kept as the list alone, its entries given as the records of `resolver::UNREAD_VOCABULARY`,
//! the way the entries of parts not read already are, together with the containers on the way
//! to it so the page finds it where it stands.

use crate::types::{OverseerNode, OverseerValue};
use std::collections::HashSet;

/// Marks a tab sent without what it holds.
pub const STUB: &str = "_stub";

/// Send as stubs the tabs of every tab system that `whole` does not name, keeping in each system
/// the tabs it names, or the first not hidden when it names none there - the one the page shows
/// when it remembers no choice. Inside a stub nothing more is looked at; inside a tab kept whole,
/// its own systems are worked the same way. The entries of a list are never stubbed, even when
/// they are tabs: they are the list's, and a change to the list counts them.
pub fn stub_unshown_tabs(nodes: &mut [OverseerNode], whole: &[Vec<usize>]) {
    let names = crate::resolver::vocabulary_list_names(nodes);
    let whole: HashSet<&[usize]> = whole.iter().map(Vec::as_slice).collect();
    level(nodes, &mut Vec::new(), &whole, &names, false);
}

fn level(
    nodes: &mut [OverseerNode],
    at: &mut Vec<usize>,
    whole: &HashSet<&[usize]>,
    names: &HashSet<String>,
    in_a_list: bool,
) {
    if !in_a_list {
        let tabs: Vec<usize> = (0..nodes.len()).filter(|&i| is_tab(&nodes[i])).collect();
        if tabs.len() > 1 {
            let named: Vec<usize> = tabs
                .iter()
                .copied()
                .filter(|&i| {
                    at.push(i);
                    let named = whole.contains(at.as_slice());
                    at.pop();
                    named
                })
                .collect();
            let kept = if named.is_empty() {
                tabs.iter().copied().find(|&i| !is_hidden(&nodes[i])).into_iter().collect()
            } else {
                named
            };
            for &i in &tabs {
                if !kept.contains(&i) {
                    make_stub(&mut nodes[i], names);
                }
            }
        }
    }
    for (i, node) in nodes.iter_mut().enumerate() {
        if is_stub(node) {
            continue;
        }
        let list = node.node_type == "list";
        at.push(i);
        level(&mut node.children, at, whole, names, list);
        at.pop();
    }
}

pub fn is_tab(node: &OverseerNode) -> bool {
    node.node_type == "tab"
        || matches!(node.parameters.get("_original_type"), Some(OverseerValue::String(t)) if t.eq_ignore_ascii_case("tab"))
}

pub fn is_stub(node: &OverseerNode) -> bool {
    matches!(node.parameters.get(STUB), Some(OverseerValue::Boolean(true)))
}

/// Hidden as the page reads it: the worked-out value when there is one, else the written one.
fn is_hidden(node: &OverseerNode) -> bool {
    let said = node.parameters.get("_computed_hidden").or_else(|| node.parameters.get("hidden"));
    match said {
        Some(OverseerValue::Boolean(b)) => *b,
        Some(OverseerValue::String(s)) => s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn make_stub(tab: &mut OverseerNode, names: &HashSet<String>) {
    let held = std::mem::take(&mut tab.children);
    tab.children = held
        .into_iter()
        .filter_map(|child| {
            if child.node_type == "on" || child.node_type == "context" {
                Some(child)
            } else {
                skeleton(child, names)
            }
        })
        .collect();
    tab.parameters.insert(STUB, OverseerValue::Boolean(true));
}

/// What of a node a stub keeps: a list a vocabulary names, with its entries as records, and the
/// containers on the way to one. Nothing for the rest.
fn skeleton(mut node: OverseerNode, names: &HashSet<String>) -> Option<OverseerNode> {
    if node.node_type == "list" {
        if !names.contains(&node.name) {
            return None;
        }
        let records = records_of(&node);
        node.children = Vec::new();
        node.parameters.insert(
            crate::resolver::UNREAD_VOCABULARY,
            OverseerValue::String(serde_json::Value::Array(records).to_string()),
        );
        return Some(node);
    }
    let held = std::mem::take(&mut node.children);
    node.children = held.into_iter().filter_map(|child| skeleton(child, names)).collect();
    (!node.children.is_empty()).then_some(node)
}

/// The records a vocabulary reads of a list's entries: one for each entry it holds worked out, its
/// key and the fields a chip is drawn from, and after them the records the resolver gave for what
/// it holds out of view and the parts it has not read.
fn records_of(list: &OverseerNode) -> Vec<serde_json::Value> {
    let key = match list.parameters.get("key") {
        Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
        _ => "tag",
    };
    let mut records = Vec::new();
    for entry in &list.children {
        if crate::resolver::out_of_view(entry) {
            continue;
        }
        let Some(keyed) = field_text(entry, key) else { continue };
        let mut record = serde_json::Map::new();
        record.insert("key".to_string(), serde_json::Value::String(keyed));
        for field in crate::formula_evaluator::FormulaEvaluator::VOCABULARY_FIELDS {
            if field == key {
                continue;
            }
            if let Some(text) = field_text(entry, field) {
                record.insert(field.to_string(), serde_json::Value::String(text));
            }
        }
        records.push(serde_json::Value::Object(record));
    }
    if let Some(OverseerValue::String(said)) = list.parameters.get(crate::resolver::UNREAD_VOCABULARY) {
        if let Ok(serde_json::Value::Array(more)) = serde_json::from_str(said) {
            records.extend(more);
        }
    }
    records
}

/// The value of an entry's field as text, found as the page finds it - among its children, then
/// inside the wrappers among them - or nothing when it has none or it is not worked out.
fn field_text(entry: &OverseerNode, name: &str) -> Option<String> {
    fn seek<'a>(holder: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
        holder.children.iter().find(|c| c.name == name).or_else(|| {
            holder
                .children
                .iter()
                .filter(|c| c.is_hierarchy_transparent && c.node_type == "div")
                .find_map(|c| seek(c, name))
        })
    }
    let field = seek(entry, name)?;
    let value = field.parameters.get("_computed_value").or_else(|| field.parameters.get("value"))?;
    match value {
        OverseerValue::Null | OverseerValue::Formula(_) => None,
        value => Some(crate::formula_evaluator::FormulaEvaluator::value_to_string(value)).filter(|s| !s.is_empty()),
    }
}

/// Take the tab at an index path out of a document, or nothing when no tab stands there.
pub fn take_tab(mut nodes: Vec<OverseerNode>, at: &[usize]) -> Option<OverseerNode> {
    let (last, above) = at.split_last()?;
    let mut level = &mut nodes;
    for &i in above {
        level = &mut level.get_mut(i)?.children;
    }
    if *last >= level.len() || !is_tab(&level[*last]) {
        return None;
    }
    Some(level.swap_remove(*last))
}
