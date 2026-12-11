//! Finding the entries of a list by what they say - `GET /v1/search` and the MCP `search` tool.
//!
//! The server's side of what a box that `narrows` a list does in the page: text is looked for,
//! case aside, in the fields `by` names - a name that is a list or a div searching every field
//! under it, never a handler or a button. A client that only wants the few entries of a large
//! catalogue matching what it was told is answered with those, rather than reading the whole list
//! and searching it itself.
//!
//! Every word of the text has to be found, in any of the fields and in any order, so "wrap
//! chicken" finds the Chicken Wrap; the page's box looks for the text as it is typed. What is
//! found is ranked by how closely it matched, then by its place in the list.

use crate::types::{OverseerNode, OverseerValue};

/// How many entries an answer holds when the caller does not say.
pub const DEFAULT_LIMIT: usize = 20;
/// The most an answer holds, however many are asked for.
pub const MOST_LIMIT: usize = 200;

/// How closely an entry matched, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Closeness {
    /// A field, or the key, says exactly the text.
    Exact,
    /// A field starts with the text.
    Starts,
    /// A word of a field starts with the text.
    WordStarts,
    /// The text is in a field, as it was written.
    Within,
    /// Each word is somewhere, not together.
    Scattered,
}

/// One entry that matched: its place among the list's children, and how closely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub place: usize,
    pub closeness: Closeness,
}

/// What a search asks: the text, already lowered, as a whole and in words.
pub struct Query {
    whole: String,
    words: Vec<String>,
}

impl Query {
    /// `None` when the text holds nothing to look for.
    pub fn new(text: &str) -> Option<Query> {
        let whole = squeeze(&text.to_lowercase());
        let words: Vec<String> = whole.split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
        (!words.is_empty()).then_some(Query { whole, words })
    }

    /// How closely the texts of an entry match, or `None` when a word is missing from all of them.
    pub fn closeness(&self, texts: &[String]) -> Option<Closeness> {
        if !self.words.iter().all(|word| texts.iter().any(|t| t.contains(word.as_str()))) {
            return None;
        }
        let mut best = Closeness::Scattered;
        for text in texts {
            let here = if *text == self.whole {
                Closeness::Exact
            } else if text.starts_with(&self.whole) {
                Closeness::Starts
            } else if starts_a_word(text, &self.whole) {
                Closeness::WordStarts
            } else if text.contains(&self.whole) {
                Closeness::Within
            } else {
                continue;
            };
            best = best.min(here);
        }
        Some(best)
    }
}

/// Whether `needle` stands at the start of a word somewhere in `text`.
fn starts_a_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(at, _)| {
        at == 0 || text[..at].chars().next_back().is_some_and(|c| !c.is_alphanumeric())
    })
}

/// Text with every run of whitespace made one space, and none at either end.
fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The field names a `by` written as a narrowing box writes it holds: `"name, handle, labels"`.
pub fn fields_named(by: &str) -> Vec<String> {
    by.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

/// The entries of `list` that match, best first and then in the list's order, and how many
/// matched in all. A place is one among `children`, the list's children as an address counts
/// them (`addressing::effective_children`). `by` names the fields to look in; none named, the
/// entry's key and every field holding text - a `string`, `text`, `enum` or `tags` - are looked in.
pub fn search(
    list: &OverseerNode,
    children: &[(Vec<usize>, &OverseerNode)],
    query: &Query,
    by: &[String],
    limit: usize,
) -> (usize, Vec<Found>) {
    let key = crate::addressing::key_field(list);
    let mut found: Vec<Found> = children
        .iter()
        .enumerate()
        .filter(|(_, (_, entry))| !is_handler(entry))
        .filter_map(|(place, (_, entry))| {
            let texts = texts_of(entry, by, key);
            query.closeness(&texts).map(|closeness| Found { place, closeness })
        })
        .collect();
    let total = found.len();
    // Stable: entries that matched as closely stay in the list's order.
    found.sort_by_key(|f| f.closeness);
    found.truncate(limit);
    (total, found)
}

/// What an entry says in the fields searched, lowered, one text a field.
fn texts_of(entry: &OverseerNode, by: &[String], key: Option<&str>) -> Vec<String> {
    let mut texts = Vec::new();
    if by.is_empty() {
        if let Some(key) = key {
            if let Some(field) = field_named(entry, key) {
                values_within(field, &mut texts);
            }
        }
        text_fields(entry, key, &mut texts);
    } else {
        for name in by {
            if let Some(field) = field_named(entry, name) {
                values_within(field, &mut texts);
            }
        }
    }
    texts
}

fn is_handler(node: &OverseerNode) -> bool {
    node.node_type == "on" || node.node_type == "button"
}

/// The field of an entry with this name, looked for all the way down but never into a handler or
/// a button - as the page's `entryField` looks.
fn field_named<'a>(node: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
    for child in &node.children {
        if is_handler(child) {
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

/// Every field holding text under an entry, but the key, which is taken first.
fn text_fields(node: &OverseerNode, key: Option<&str>, texts: &mut Vec<String>) {
    for child in &node.children {
        if is_handler(child) {
            continue;
        }
        let holds_text = matches!(child.node_type.as_ref(), "string" | "text" | "enum" | "tags");
        if holds_text && Some(child.name.as_str()) != key {
            if let Some(text) = value_text(child) {
                texts.push(text);
            }
        }
        text_fields(child, key, texts);
    }
}

/// What a node and everything under it hold, as text: a field's value, or each value in a list or
/// a div.
fn values_within(node: &OverseerNode, texts: &mut Vec<String>) {
    if let Some(text) = value_text(node) {
        texts.push(text);
    }
    for child in &node.children {
        if !is_handler(child) {
            values_within(child, texts);
        }
    }
}

/// A field's worked-out value as lowered text, with the icons a label may hold taken out.
fn value_text(node: &OverseerNode) -> Option<String> {
    let value = node
        .parameters
        .get(crate::marks::COMPUTED_VALUE)
        .or_else(|| node.parameters.get("value"))?;
    let text = match value {
        OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => s.clone(),
        OverseerValue::Integer(i) => i.to_string(),
        OverseerValue::Float(f) => f.to_string(),
        OverseerValue::Boolean(b) => b.to_string(),
        _ => return None,
    };
    let text = squeeze(&without_icons(&text).to_lowercase());
    (!text.is_empty()).then_some(text)
}

/// Text without the `<icon=...>` marks it may carry, which say nothing a reader searches for.
fn without_icons(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("<icon=") {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("<icon=") {
        out.push_str(&rest[..at]);
        match rest[at..].find('>') {
            Some(end) => rest = &rest[at + end + 1..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(of: &[&str]) -> Vec<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn closeness_runs_from_exact_to_scattered() {
        let q = Query::new("Chicken Wrap").unwrap();
        assert_eq!(q.closeness(&texts(&["chicken wrap"])), Some(Closeness::Exact));
        assert_eq!(q.closeness(&texts(&["chicken wrap, large"])), Some(Closeness::Starts));
        assert_eq!(q.closeness(&texts(&["spicy chicken wrap"])), Some(Closeness::WordStarts));
        assert_eq!(q.closeness(&texts(&["xchicken wrap"])), Some(Closeness::Within));
        assert_eq!(q.closeness(&texts(&["wrap", "roast chicken"])), Some(Closeness::Scattered));
        assert_eq!(q.closeness(&texts(&["chicken"])), None);
    }

    #[test]
    fn blank_text_asks_nothing() {
        assert!(Query::new("  \t ").is_none());
    }

    #[test]
    fn icons_are_not_searched() {
        assert_eq!(without_icons("<icon=carrot> Carrot"), " Carrot");
    }
}
