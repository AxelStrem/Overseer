//! The keys a list is drawn in the order of, worked out for each entry.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::calendar::drawn_by_style;
use super::windows::not_worked_out;

/// Work out again the sort keys of the sorted lists that hold any of these paths.
///
/// A list's order is a `_ui_sort_key` on each entry, worked out from `sort-by`, and the page
/// sorts by it - falling back to the order the file keeps for an entry that has none. Only the
/// full resolve worked them out. So a selective one left them as they were, which was wrong for
/// an edit to what a list sorts by, and a selective one starting from freshly parsed text had
/// none at all: an edit to one day of the diary came back with every day in file order, oldest
/// first, and the page showed it that way.
///
/// Only the lists holding something that moved, rather than all of them as the full resolve
/// does: that walks and copies the whole document, 35 ms on the tracker, which an edit that
/// touches one list has no reason to pay. The paths are matched on their names alone, so the
/// same address matches whether it came from the page or from the dependency graph, which name
/// unnamed wrappers differently.
pub(super) fn refresh_sort_keys_holding(
    nodes: &mut [OverseerNode],
    paths: &std::collections::HashSet<String>,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
    use crate::types::OverseerValue;

    // A path's names, without the numbering a repeated name carries.
    fn names(path: &str) -> Vec<&str> {
        path.split('/')
            .filter(|s| !s.is_empty())
            .map(|s| match s.rsplit_once('#') {
                Some((base, n)) if n.chars().all(|c| c.is_ascii_digit()) => base,
                _ => s,
            })
            .collect()
    }
    let touched: Vec<Vec<&str>> = paths.iter().map(|p| names(p)).filter(|p| !p.is_empty()).collect();
    if touched.is_empty() {
        return;
    }

    // Found first and worked out afterwards, so the document can be read whole while each one is
    // worked out instead of being copied for the purpose.
    struct Sorted {
        at: Vec<usize>,
        path: Vec<String>,
        sort_by: String,
    }
    // Walked the way every path is built - a wrapper is no step of it, see `addressing::Level` -
    // with `named` the same path without its numbering, for matching what moved.
    fn find(
        children: &[OverseerNode],
        at: &mut Vec<usize>,
        path: &mut Vec<String>,
        named: &mut Vec<String>,
        touched: &[Vec<&str>],
        found: &mut Vec<Sorted>,
        level: &mut crate::addressing::Level,
    ) {
        for (i, node) in children.iter().enumerate() {
            if not_worked_out(node) {
                continue;
            }
            at.push(i);
            if crate::addressing::is_wrapper(node) {
                find(&node.children, at, path, named, touched, found, level);
                at.pop();
                continue;
            }
            path.push(level.segment(&node.name));
            named.push(node.name.to_string());
            let sort_by = crate::spellings::param(&node.parameters, "sort-by", &["sort_by"])
                .and_then(crate::entry_picker::lambda_of)
                .unwrap_or_default();
            if node.node_type == "list" && !sort_by.is_empty() {
                let holds = touched.iter().any(|t| {
                    t.len() >= named.len() && t.iter().zip(named.iter()).all(|(a, b)| a == b)
                });
                if holds {
                    found.push(Sorted { at: at.clone(), path: path.clone(), sort_by: sort_by.to_string() });
                }
            }
            find(&node.children, at, path, named, touched, found, &mut crate::addressing::Level::default());
            named.pop();
            path.pop();
            at.pop();
        }
    }
    let mut found = Vec::new();
    find(nodes, &mut Vec::new(), &mut Vec::new(), &mut Vec::new(), &touched, &mut found, &mut crate::addressing::Level::default());
    for list in found {
        let keys: Vec<OverseerValue> = {
            let root: &[OverseerNode] = nodes;
            let mut node = &root[list.at[0]];
            for i in &list.at[1..] {
                node = &node.children[*i];
            }
            node.children
                .iter()
                .enumerate()
                .map(|(idx, child)| {
                    // The same context the full resolve gives it - see `recursively_compute_sort_keys`.
                    let mut path = list.path.clone();
                    path.push(child.name.to_string());
                    let ctx = EvaluationContext::new_with_current_and_parent(child, Some(node), path, root);
                    FormulaEvaluator::evaluate_lambda_on_item(&list.sort_by, &ctx, child)
                        .unwrap_or(OverseerValue::Integer(idx as i64))
                })
                .collect()
        };
        if let Some(node) = crate::addressing::node_at_indices_mut(nodes, &list.at) {
            for (child, key) in node.children.iter_mut().zip(keys) {
                child.parameters.insert(marks::UI_SORT_KEY.to_string(), key_for_the_page(key));
            }
        }
    }
}

/// A sort key as the page is given it. The page puts keys in order as numbers or as plain text, so
/// text, a date or a timestamp goes as the text the engine itself would compare it by.
fn key_for_the_page(key: OverseerValue) -> OverseerValue {
    match key {
        OverseerValue::String(_) | OverseerValue::Date(_) | OverseerValue::Timestamp(_) => {
            OverseerValue::String(crate::formula_evaluator::FormulaEvaluator::text_compared(&key).into_owned())
        }
        other => other,
    }
}

// Note: child formula evaluation is handled via recursively_evaluate_node_formulas above

/// Compute UI sort keys for list items when a list declares sort-by (lambda or expression)
///
/// Every key is worked out against the document as it stands and only then written, so no key
/// sees another this phase wrote. That used to be done by evaluating against a clone of the whole
/// worked-out document, which cost more than the keys themselves.
pub(super) fn compute_list_ui_sort_keys(nodes: &mut [OverseerNode]) {
    let mut keys: Vec<(Vec<usize>, OverseerValue)> = Vec::new();
    let mut at = Vec::new();
    let mut top = crate::addressing::Level::default();
    for (i, node) in nodes.iter().enumerate() {
        at.push(i);
        let (mut current_path, mut fresh) = crate::addressing::top_step(node, &mut top);
        let level = if crate::addressing::is_wrapper(node) { &mut top } else { &mut fresh };
        collect_sort_keys(node, &mut at, &mut current_path, nodes, level, &mut keys);
        at.pop();
    }
    for (at, key) in keys {
        let mut entry = &mut nodes[at[0]];
        for &c in &at[1..] {
            entry = &mut entry.children[c];
        }
        // Store as internal UI-only key
        entry.parameters.insert(marks::UI_SORT_KEY.to_string(), key_for_the_page(key));
    }
}

/// The sort keys under `node`, each with the child indices that lead to its entry from the
/// document's top.
fn collect_sort_keys(
    node: &OverseerNode,
    at: &mut Vec<usize>,
    current_path: &mut Vec<String>,
    document_root: &[OverseerNode],
    // Numbers this node's children in the path - see `addressing::Level`.
    level: &mut crate::addressing::Level,
    keys: &mut Vec<(Vec<usize>, OverseerValue)>,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};

    // Nor in a day drawn as a square, whose lists are not drawn - see `DRAWN_BY_STYLE`.
    if not_worked_out(node) || drawn_by_style(node) {
        return;
    }

    // For list nodes, if sort-by parameter is present (as Formula or String), compute per-item keys
    if node.node_type == "list" {
        if let Some(sort_expr_val) = crate::spellings::param(&node.parameters, "sort-by", &["sort_by"]) {
            if let Some(sort_src) = crate::entry_picker::lambda_of(sort_expr_val) {
                let parsed = FormulaEvaluator::parse_lambda(&sort_src);
                for (idx, child) in node.children.iter().enumerate() {
                    // Build context for evaluating against the child; bind as current and provide parent
                    let mut path = current_path.clone();
                    path.push(child.name.to_string());
                    let ctx = EvaluationContext::new_with_current_and_parent(
                        child,
                        Some(node),
                        path,
                        document_root,
                    );
                    let key = parsed
                        .as_ref()
                        .ok()
                        .and_then(|expr| {
                            FormulaEvaluator::evaluate_parsed_lambda_on_item(expr, &ctx, child).ok()
                        })
                        .unwrap_or(OverseerValue::Integer(idx as i64));
                    let mut entry_at = at.clone();
                    entry_at.push(idx);
                    keys.push((entry_at, key));
                }
            }
        }
    }

    // Recurse into children - a wrapper is no step of the path, see `addressing::Level`.
    for (c, child) in node.children.iter().enumerate() {
        at.push(c);
        if crate::addressing::is_wrapper(child) {
            collect_sort_keys(child, at, current_path, document_root, level, keys);
        } else {
            current_path.push(level.segment(&child.name));
            collect_sort_keys(
                child,
                at,
                current_path,
                document_root,
                &mut crate::addressing::Level::default(),
                keys,
            );
            current_path.pop();
        }
        at.pop();
    }
}
