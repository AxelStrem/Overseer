//! A document as a page opens it: every tab it is not showing, and every div folded away, sent as
//! a stub.
//!
//! A page draws one tab of each tab system at a time, and the project tracker's History alone
//! was half of what an open sent. So an open names the tabs the page wants whole, by their index
//! paths, and each other tab goes as its node with its parameters - its header is drawn from
//! those - and without what it holds; the page asks for one with `app_api::read_tab_at` when it
//! is first shown. What is kept for the viewer stays whole: the changes a write answers with are
//! worked out against it, and the page drops those that fall inside a tab it holds as a stub. A
//! stub holding records a vocabulary reads, it then asks for again as a stub, so the chips drawn
//! from them follow the write - see `take_stub`.
//!
//! A stub keeps what the page reads of a tab without drawing it: its `on` children, which say what
//! runs when the document opens or the clock ticks, and its `context` children. A list inside it
//! that a vocabulary names - a project's History, whose items the comments in Open name as chips -
//! is kept as the list alone, its entries given as the records of `resolver::UNREAD_VOCABULARY`,
//! the way the entries of parts not read already are, together with the containers on the way
//! to it so the page finds it where it stands.
//!
//! A folded div is the same: the page draws its header and nothing under it, and a tracker folds
//! away every item's conversation and agent runs, which were three fifths of what its open sent.
//! A `foldable` div that is `folded` for this viewer goes as a stub unless `whole` names it - the
//! page names the folds it holds whole, as it names the tabs - and the page reads it as it reads a
//! tab, when it is unfolded. A floating div is left whole: it is a menu or a picker, opened in a
//! moment and drawn over the page, where waiting for it would show. Folds are looked for in the
//! entries of a list too, though an entry itself is never stubbed.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use std::collections::{BTreeMap, HashSet};

pub use crate::marks::STUB;

/// Send as stubs the tabs of every tab system that `whole` does not name, keeping in each system
/// the tabs it names, or the first not hidden when it names none there - the one the page shows
/// when it remembers no choice. Inside a stub nothing more is looked at; inside a tab kept whole,
/// its own systems are worked the same way. The entries of a list are never stubbed, even when
/// they are tabs: they are the list's, and a change to the list counts them. Every folded div not
/// named goes as a stub too - see `stubbed_fold`.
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
        if !in_a_list && stubbed_fold(node) {
            at.push(i);
            let named = whole.contains(at.as_slice());
            at.pop();
            if !named {
                make_stub(node, names);
                continue;
            }
        }
        let list = node.node_type == "list";
        at.push(i);
        level(&mut node.children, at, whole, names, list);
        at.pop();
    }
}

pub fn is_tab(node: &OverseerNode) -> bool {
    node.node_type == "tab"
        || matches!(node.parameters.get(marks::ORIGINAL_TYPE), Some(OverseerValue::String(t)) if t.eq_ignore_ascii_case("tab"))
}

/// A div folded away for this viewer, which a page that does not name it is sent as a stub: one
/// that says `foldable` and is `folded` as worked out, is not floating over the page, and holds
/// something to leave out.
pub fn stubbed_fold(node: &OverseerNode) -> bool {
    is_fold(node) && !node.children.is_empty() && said(node, "folded") && !said(node, "float")
}

/// A div that says `foldable`, which the page reads whole when it is unfolded.
fn is_fold(node: &OverseerNode) -> bool {
    node.node_type == "div" && said(node, "foldable")
}

pub fn is_stub(node: &OverseerNode) -> bool {
    matches!(node.parameters.get(STUB), Some(OverseerValue::Boolean(true)))
}

/// Hidden as the page reads it.
fn is_hidden(node: &OverseerNode) -> bool {
    said(node, "hidden")
}

/// Whether a node says a flag, as the page reads it: the worked-out value when there is one, else
/// the written one.
fn said(node: &OverseerNode, flag: &str) -> bool {
    let computed = format!("{}{}", marks::COMPUTED_PREFIX, flag);
    let said = node.parameters.get(computed.as_str()).or_else(|| node.parameters.get(flag));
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
        if !names.contains(node.name.as_str()) {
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
    let value = field.parameters.get(marks::COMPUTED_VALUE).or_else(|| field.parameters.get("value"))?;
    match value {
        OverseerValue::Null | OverseerValue::Formula(_) => None,
        value => Some(crate::formula_evaluator::FormulaEvaluator::value_to_string(value)).filter(|s| !s.is_empty()),
    }
}

/// Take the tab or the fold at an index path out of a document, or nothing when neither stands
/// there.
pub fn take_tab(mut nodes: Vec<OverseerNode>, at: &[usize]) -> Option<OverseerNode> {
    let (last, above) = at.split_last()?;
    let mut level = &mut nodes;
    for &i in above {
        level = &mut level.get_mut(i)?.children;
    }
    if *last >= level.len() || !(is_tab(&level[*last]) || is_fold(&level[*last])) {
        return None;
    }
    Some(level.swap_remove(*last))
}

/// Take the tab or the fold at an index path out of a document as a stub, made as an open makes
/// one: for a page whose stub a change fell inside. It lets go of what changed there, so what it
/// reads of the stub without drawing it - the chips' records of a list a vocabulary names - stays
/// as the document left it only if it is sent again: a project item finished into History drew
/// its chips uncoloured, being in neither Items nor the records of the History the page held.
pub fn take_stub(nodes: Vec<OverseerNode>, at: &[usize]) -> Option<OverseerNode> {
    let names = crate::resolver::vocabulary_list_names(&nodes);
    let mut node = take_tab(nodes, at)?;
    make_stub(&mut node, &names);
    Some(node)
}

/// The tab or the fold at an index path of a document, or nothing when neither stands there.
pub fn stubbed_at<'a>(nodes: &'a [OverseerNode], at: &[usize]) -> Option<&'a OverseerNode> {
    let (last, above) = at.split_last()?;
    let mut level = nodes;
    for &i in above {
        level = &level.get(i)?.children;
    }
    let node = level.get(*last)?;
    (is_tab(node) || is_fold(node)).then_some(node)
}

/// What the fields of each name under a stub hold, by name: the texts of every value at and under
/// the first field of that name, as the page's narrowing reads a field it holds whole - see
/// `entryField` and `valuesWithin` in its `filter.js`. A name with no field under the stub is left
/// out.
pub type Texts = BTreeMap<String, Vec<String>>;

pub fn texts_under(stub: &OverseerNode, names: &[String]) -> Texts {
    let mut texts = Texts::new();
    for name in names {
        if let Some(field) = field_named(stub, name) {
            let mut found = Vec::new();
            values_within(field, &mut found);
            texts.insert(name.clone(), found);
        }
    }
    texts
}

/// Whether a node is something that happens rather than something held, which the page's
/// narrowing never looks into: an event, a button.
fn behaviour(node: &OverseerNode) -> bool {
    node.node_type.eq_ignore_ascii_case("on") || node.node_type.eq_ignore_ascii_case("button")
}

fn field_named<'a>(holder: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
    for child in &holder.children {
        if behaviour(child) {
            continue;
        }
        if child.name == name {
            return Some(child);
        }
        if let Some(found) = field_named(child, name) {
            return Some(found);
        }
    }
    None
}

fn values_within(node: &OverseerNode, found: &mut Vec<String>) {
    let value = node.parameters.get(marks::COMPUTED_VALUE).or_else(|| node.parameters.get("value"));
    match value {
        Some(OverseerValue::Null) | None => {}
        Some(value) => {
            found.push(crate::formula_evaluator::FormulaEvaluator::value_to_string(value));
            return;
        }
    }
    for child in &node.children {
        if !behaviour(child) {
            values_within(child, found);
        }
    }
}

/// The keys of the chips' records (`resolver::UNREAD_VOCABULARY`) that something in these nodes
/// names: a `<#handle>` in a comment, a handle in an `after` or `parent` field, a word of a title.
///
/// The records stand for every entry of a list's parts not read - a project's whole History, ~120
/// bytes a closed item, the one part of an open that grew with everything ever finished - and the
/// page draws a record only where a chip names its key. A key is named here when a word of any text
/// value or parameter is that key, the text whole is, or one of its comma-separated parts is: a
/// generous match, since a record too many costs its bytes and one too few a grey chip until the
/// page asks for the rest - see `chip_records_at`. What the list's own entries say their key is
/// names nothing: an entry kept out of view still holds its key, and its chip is no less unnamed.
pub fn chip_keys_named(nodes: &[OverseerNode]) -> HashSet<String> {
    let mut keys = HashSet::new();
    fn gather(nodes: &[OverseerNode], keys: &mut HashSet<String>) {
        for node in nodes {
            for record in records_said(node) {
                if let Some(key) = record.get("key").and_then(|k| k.as_str()) {
                    keys.insert(key.to_string());
                }
            }
            gather(&node.children, keys);
        }
    }
    gather(nodes, &mut keys);
    let mut named = HashSet::new();
    if keys.is_empty() {
        return named;
    }
    // `skip`: a field of this name among the node's children, looked for through the wrappers
    // that lay an entry out, is its list's key, and passed over.
    fn look(node: &OverseerNode, skip: Option<&str>, keys: &HashSet<String>, named: &mut HashSet<String>) {
        for (name, value) in node.parameters.iter() {
            if name == crate::resolver::UNREAD_VOCABULARY {
                continue;
            }
            let text = match value {
                OverseerValue::String(text) | OverseerValue::Date(text) | OverseerValue::Timestamp(text) => text.as_str(),
                _ => continue,
            };
            words_named(text, keys, named);
        }
        let own_key = node.parameters.contains_key(crate::resolver::UNREAD_VOCABULARY).then(|| {
            match node.parameters.get("key") {
                Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
                _ => "tag",
            }
        });
        for child in &node.children {
            if let Some(key) = own_key {
                look(child, Some(key), keys, named);
                continue;
            }
            if skip.is_some_and(|key| child.name == key) {
                continue;
            }
            let through = if crate::addressing::is_wrapper(child) { skip } else { None };
            look(child, through, keys, named);
        }
    }
    for node in nodes {
        look(node, None, &keys, &mut named);
    }
    named
}

/// The keys among `keys` that `text` names - see `chip_keys_named`.
fn words_named(text: &str, keys: &HashSet<String>, named: &mut HashSet<String>) {
    let mut note = |word: &str| {
        if !word.is_empty() && keys.contains(word) {
            named.insert(word.to_string());
        }
    };
    note(text.trim());
    if text.contains(',') {
        text.split(',').for_each(|part| note(part.trim()));
    }
    for word in text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))) {
        note(word);
        // The end of a sentence, or a dash before a word, is no part of a key.
        note(word.trim_matches(|c| matches!(c, '.' | '-')));
    }
}

/// Cut the chips' records each list in a document about to be sent carries to the keys its text
/// names - see `chip_keys_named` - before any tab is cut to a stub, whose text names keys too and
/// whose lists then add the records of the entries they hold in view, which the window bounds.
/// What is kept for the viewer keeps them all: only what is sent is cut.
pub fn keep_named_chip_records(nodes: &mut [OverseerNode]) {
    let named = chip_keys_named(nodes);
    cut_chip_records(nodes, &named);
}

fn cut_chip_records(nodes: &mut [OverseerNode], named: &HashSet<String>) {
    for node in nodes.iter_mut() {
        if node.parameters.contains_key(crate::resolver::UNREAD_VOCABULARY) {
            let kept: Vec<serde_json::Value> = records_said(node)
                .into_iter()
                .filter(|record| record.get("key").and_then(|k| k.as_str()).is_some_and(|key| named.contains(key)))
                .collect();
            node.parameters.insert(
                crate::resolver::UNREAD_VOCABULARY,
                OverseerValue::String(serde_json::Value::Array(kept).to_string()),
            );
        }
        cut_chip_records(&mut node.children, named);
    }
}

/// The chips' records a node carries, or none.
fn records_said(node: &OverseerNode) -> Vec<serde_json::Value> {
    match node.parameters.get(crate::resolver::UNREAD_VOCABULARY) {
        Some(OverseerValue::String(said)) => match serde_json::from_str(said) {
            Ok(serde_json::Value::Array(records)) => records,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Every record of a chip each of these lists gives - its entries worked out, those it keeps out
/// of view, and those of its parts not read - by the list's path of names (`project/History`),
/// for a page that was sent only the named ones and meets a key it does not know: a mention being
/// typed, or a chip a write just named. Nothing for a path that names no list.
pub fn chip_records_at(nodes: &[OverseerNode], lists: &[String]) -> Vec<Option<Vec<serde_json::Value>>> {
    lists
        .iter()
        .map(|path| {
            let path = path.trim_matches('/');
            crate::addressing::node_at_path(nodes, path)
                .filter(|list| list.node_type == "list")
                .map(records_of)
        })
        .collect()
}
