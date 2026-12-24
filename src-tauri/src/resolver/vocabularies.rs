//! The vocabularies a mounted file brings, and the names of the entries a list has not read.

use crate::formula_evaluator::FormulaEvaluator;
use crate::types::{OverseerNode, OverseerValue};
use super::UNREAD_VOCABULARY;
use super::profile::profile_enabled;
use super::windows::out_of_view;

/// Give each node a mount brought in from part of a file the chip records of the lists outside
/// that part its fields' vocabularies name, and take them from one that names none - see
/// `FormulaEvaluator::vocabularies_outside_mounts`. Nothing for a document that mounts nothing.
pub(super) fn name_mounted_vocabularies(nodes: &mut [OverseerNode]) {
    for (at, said) in FormulaEvaluator::vocabularies_outside_mounts(nodes) {
        let Some(indices) = crate::addressing::indices_at_path(nodes, &at) else { continue };
        let Some(node) = crate::addressing::node_at_indices_mut(nodes, &indices) else { continue };
        match said {
            Some(said) => {
                node.parameters.insert(crate::marks::MOUNT_VOCABULARIES.to_string(), OverseerValue::String(said));
            }
            None => {
                node.parameters.remove(crate::marks::MOUNT_VOCABULARIES);
            }
        }
    }
}

/// Give each list with parts not read that a vocabulary names its `UNREAD_VOCABULARY`, and take
/// it from a list that no longer wants it.
///
/// A vocabulary names its lists as paths, by the last step of each: a false likeness costs only
/// the summaries of a list nobody draws chips from.
///
/// The entries such a list holds but its window leaves out hold only what they write, and their
/// chips would draw without the colour, icon or shape the template gives - grey, until a wider
/// window worked them out. Their records are given beside those of the parts not read.
/// The names of the lists the document's vocabularies name, by the last step of each path.
pub(crate) fn vocabulary_list_names(nodes: &[OverseerNode]) -> std::collections::HashSet<String> {
    fn said(nodes: &[OverseerNode], names: &mut std::collections::HashSet<String>) {
        for node in nodes {
            for text in crate::contexts::vocabulary_texts(node) {
                for path in text.split(',') {
                    let path = crate::contexts::unmarked(path);
                    if let Some(last) = path.split('/').map(str::trim).rfind(|s| !s.is_empty()) {
                        names.insert(last.to_string());
                    }
                }
            }
            said(&node.children, names);
        }
    }
    let mut names = std::collections::HashSet::new();
    said(nodes, &mut names);
    names
}

pub(super) fn name_unread_entries(nodes: &mut [OverseerNode]) {
    name_unread_entries_of(nodes, None);
}

/// `name_unread_entries` for the lists a change reached alone: those holding, or held by, one of
/// `touched`, each a path's names. The records are worked out only when the document is, and a
/// write left them as the open before it found them: an entry the write pushed out of a window
/// had no record, and its chips drew uncoloured, until the server worked the document out whole.
pub(super) fn name_unread_entries_touched(nodes: &mut [OverseerNode], touched: &std::collections::HashSet<String>) {
    let touched: Vec<Vec<String>> = touched
        .iter()
        .map(|path| {
            path.split('/')
                .filter(|s| !s.is_empty())
                .map(|s| match s.rsplit_once('#') {
                    Some((base, n)) if n.chars().all(|c| c.is_ascii_digit()) => base.to_string(),
                    _ => s.to_string(),
                })
                .collect::<Vec<_>>()
        })
        .filter(|p| !p.is_empty())
        .collect();
    if touched.is_empty() {
        return;
    }
    name_unread_entries_of(nodes, Some(&touched));
}

fn name_unread_entries_of(nodes: &mut [OverseerNode], touched: Option<&[Vec<String>]>) {
    // Whether a list, by the names on the way to it, holds or is held by a path that moved.
    let reached = |named: &[String]| {
        touched.is_none_or(|touched| {
            touched.iter().any(|t| t.iter().zip(named.iter()).all(|(a, b)| a == b))
        })
    };
    fn lists(
        nodes: &[OverseerNode],
        root: &[OverseerNode],
        names: &std::collections::HashSet<String>,
        at: &mut Vec<usize>,
        named: &mut Vec<String>,
        reached: &dyn Fn(&[String]) -> bool,
        found: &mut Vec<(Vec<usize>, Option<String>)>,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            // The host's lists have no parts, and `host/icons` holds its records from the
            // environment - see `environment::with_icons`.
            if node.node_type == "context" && node.name == crate::environment::HOST {
                continue;
            }
            at.push(index);
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                named.push(node.name.to_string());
            }
            if node.node_type == "list" && reached(named) {
                let wanted = crate::parts::leaves_parts_unread(node) && names.contains(node.name.as_str());
                if wanted {
                    found.push((at.clone(), records_of(node, root)));
                } else if node.parameters.contains_key(UNREAD_VOCABULARY) {
                    found.push((at.clone(), None));
                }
            }
            lists(&node.children, root, names, at, named, reached, found);
            if !wrapper {
                named.pop();
            }
            at.pop();
        }
    }
    fn records_of(list: &OverseerNode, root: &[OverseerNode]) -> Option<String> {
        let key = match list.parameters.get("key") {
            Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
            _ => "tag",
        };
        let context = crate::formula_evaluator::EvaluationContext {
            current_node: list,
            parent_node: None,
            document_root: root,
            node_path: Vec::new(),
            var_bindings: std::collections::HashMap::new(),
            reads: crate::formula_evaluator::Reads::alone(),
        };
        match crate::formula_evaluator::FormulaEvaluator::unread_vocabulary(list, key, &context) {
            Ok(mut records) => {
                // The entries it holds out of view, newer than any part not read, go first.
                if let Some((_, template)) = crate::partsums::template_of(list) {
                    let left_out = list.children.iter().filter(|entry| out_of_view(entry)).filter_map(|entry| {
                        crate::formula_evaluator::FormulaEvaluator::chip_fields_of(entry, &template, &list.name, key, &context)
                    });
                    records.splice(0..0, left_out.collect::<Vec<_>>());
                }
                let records: Vec<serde_json::Value> = records
                    .into_iter()
                    .map(|(key, fields)| {
                        let mut record = serde_json::Map::new();
                        record.insert("key".to_string(), serde_json::Value::String(key));
                        for (field, text) in fields {
                            record.insert(field, serde_json::Value::String(text));
                        }
                        serde_json::Value::Object(record)
                    })
                    .collect();
                serde_json::to_string(&records).ok()
            }
            Err(why) => {
                if profile_enabled() {
                    eprintln!("[PARTS] {}: no vocabulary from its parts, since {}", list.name, why);
                }
                None
            }
        }
    }
    let names = vocabulary_list_names(nodes);
    let mut found = Vec::new();
    lists(nodes, nodes, &names, &mut Vec::new(), &mut Vec::new(), &reached, &mut found);
    for (at, records) in found {
        let Some((first, rest)) = at.split_first() else { continue };
        let mut node = &mut nodes[*first];
        for index in rest {
            node = &mut node.children[*index];
        }
        match records {
            Some(records) => {
                node.parameters.insert(UNREAD_VOCABULARY.to_string(), OverseerValue::String(records));
            }
            None => {
                node.parameters.remove(UNREAD_VOCABULARY);
            }
        }
    }
}
