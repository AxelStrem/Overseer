//! Moving an entry within its list, and sorting a list.

use crate::formula_evaluator::{BoundValue, EvaluationContext, FormulaEvaluator};
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::entries::{refuse_a_given_entry, refuse_writing_into_a_given_entry};
use super::report::note_structural;

impl ActionExecutor {
    pub(super) fn move_in_list(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        from_path: &str,
        to_path: &str,
        key_field: &str,
        key_value: &OverseerValue,
        at_index: Option<i64>,
    ) -> Result<(), OverseerError> {
        // An entry moved is a change of shape - see `note_structural`.
        note_structural();
        let (from_indices, effective_key_field) = Self::keyed_list_at(nodes, owner_path, from_path, key_field, "move")?;
        let mut to_indices = Self::list_at(nodes, owner_path, to_path, "move")?;
        for list in [&from_indices, &to_indices] {
            refuse_writing_into_a_given_entry(nodes, list)?;
        }
        let same_list = from_indices == to_indices;

        // Borrow lists mutably via indices carefully
        if same_list {
            let list_node =
                Self::get_node_mut_by_indices(nodes, &from_indices).ok_or_else(|| Self::not_found("List", from_path))?;
            let pos = Self::the_entry_holding(list_node, &effective_key_field, key_value, from_path, "move", |v| {
                Self::value_equals(v, key_value)
            })?;
            {
                refuse_a_given_entry(&list_node.children[pos], "be moved")?;
                let entry: Vec<usize> = from_indices.iter().copied().chain([pos]).collect();
                Self::keep_if_pressed(nodes, owner_path, &entry);
                let list_node = Self::get_node_mut_by_indices(nodes, &from_indices).ok_or_else(|| {
                    Self::not_found("List", from_path)
                })?;
                let item = list_node.children.remove(pos);
                let idx = Self::place_of(at_index, list_node.children.len());
                // Never above what the template gave, which stands first.
                let idx = idx.max(crate::resolver::given_entries(list_node));
                list_node.children.insert(idx, item);
                // As in `remove_from_list`: every entry still matches the text it was read
                // from, so unless the list says it no longer does, the serializer replays it
                // in its old order.
                list_node.set_source_fingerprint(None);
                Self::mark_field_explicit_override(nodes, &from_indices);
            }
        } else {
            // Different lists: remove from source, push/insert into dest
            let item_opt = {
                let from_node =
                    Self::get_node_mut_by_indices(nodes, &from_indices).ok_or_else(|| Self::not_found("List", from_path))?;
                let pos = Self::the_entry_holding(from_node, &effective_key_field, key_value, from_path, "move", |v| {
                    Self::value_equals(v, key_value)
                })?;
                refuse_a_given_entry(&from_node.children[pos], "be moved")?;
                let entry: Vec<usize> = from_indices.iter().copied().chain([pos]).collect();
                if to_indices.starts_with(&entry) {
                    return Err(OverseerError::ValidationError(format!(
                        "{} is inside the entry to move, so it cannot go there",
                        to_path
                    )));
                }
                Self::keep_if_pressed(nodes, owner_path, &entry);
                let from_node =
                    Self::get_node_mut_by_indices(nodes, &from_indices).ok_or_else(|| Self::not_found("List", from_path))?;
                let mut item = from_node.children.remove(pos);
                // Gone from the list it was pressed in, which is what a press answers.
                crate::pressed::let_go(&mut item);
                // Neither list matches its text any more - see the reorder above. The one the
                // entry left would otherwise be written back with it still inside. Marked before
                // the entry is put in, which can move this list: out of an entry's own list, to
                // before that entry, wrote the entry in both.
                from_node.set_source_fingerprint(None);
                Self::mark_field_explicit_override(nodes, &from_indices);
                // Where the entry goes was found with it still in its place, and taking it out
                // moved every entry after it up by one: into a later entry's own list, it went to
                // the entry after that.
                let depth = from_indices.len();
                if to_indices.len() > depth && to_indices.starts_with(&from_indices) && to_indices[depth] > pos {
                    to_indices[depth] -= 1;
                }
                Some(item)
            };
            if let Some(item) = item_opt {
                let to_node =
                    Self::get_node_mut_by_indices(nodes, &to_indices).ok_or_else(|| Self::not_found("List", to_path))?;
                // Already taken out of the list it came from; a refused press writes nothing, so
                // that is undone with the rest of it.
                Self::refuse_a_key_already_held(to_node, &item, None, to_path, "move")?;
                let idx = Self::place_of(at_index, to_node.children.len());
                let idx = idx.max(crate::resolver::given_entries(to_node));
                to_node.children.insert(idx, item);
                to_node.set_source_fingerprint(None);
                Self::mark_field_explicit_override(nodes, &to_indices);
            }
        }
        Ok(())
    }

    pub(super) fn sort_list(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        list_path: &str,
        by_expr: &str,
        order: &str,
        stable: bool,
    ) -> Result<(), OverseerError> {
        // Shape, not value: what this does moves the addresses of everything after
        // it, so nothing the graph knows survives it.
        note_structural();
        let indices = Self::list_at(nodes, owner_path, list_path, "sort")?;
        // The keys are worked out against the document as it stands, borrowed, before the list is
        // taken to be reordered - not against a copy of the whole document.
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        let snapshot: &Vec<OverseerNode> = nodes;
        let cur: &OverseerNode = Self::node_by_indices(snapshot, &indices).ok_or_else(|| Self::not_found("List", list_path))?;

        // Every key is worked out before the children are taken, so a refused sort leaves the
        // list as it was. A key that fails is refused rather than sorted as empty: a field left
        // out of an entry reads as its template's default, so a failure means the expression is
        // not a path in the language or the list holds entries of different shapes - a mistake
        // in the document that would otherwise answer ok and sort nothing.
        //
        // `by` is a lambda, or a formula with the entry bound to `x` - see `entry_picker`.
        let by = FormulaEvaluator::parse_lambda(by_expr).map_err(|e| {
            OverseerError::ValidationError(format!("sort.by could not be read: {}", e))
        })?;
        //
        // Every entry is read, those out of a window's view among them, and one of those holds only
        // what the file writes of it until it is worked out: a field left at the template's value
        // was missing, and the press refused.
        for entry in &cur.children {
            crate::resolver::note_reached(entry);
        }
        let keys: Vec<OverseerValue> = FormulaEvaluator::reading(snapshot, || {
            let mut keys = Vec::with_capacity(cur.children.len());
            for (i, child) in cur.children.iter().enumerate() {
                let mut base_ctx = EvaluationContext {
                    current_node: cur,
                    parent_node: None,
                    document_root: snapshot,
                    node_path: owner_path.to_vec(),
                    var_bindings: std::collections::HashMap::new(),
                };
                Self::add_bindings(&mut base_ctx, snapshot);
                let ctx = base_ctx.with_var("x", BoundValue::Node(child, None));
                let key = FormulaEvaluator::evaluate_parsed_lambda_on_item(&by, &ctx, child).map_err(|e| {
                    OverseerError::ValidationError(format!(
                        "sort.by could not be worked out for entry {}: {}",
                        i, e
                    ))
                })?;
                keys.push(key);
            }
            Ok::<_, OverseerError>(keys)
        })?;

        let list_node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", list_path))?;
        // What the template gave stays first, in its own order: only the instance's are sorted.
        let given = crate::resolver::given_entries(list_node);
        let mut taken = std::mem::take(&mut list_node.children);
        let rest = taken.split_off(given);
        list_node.children = taken;
        let mut entries: Vec<(OverseerValue, OverseerNode, usize)> = keys
            .into_iter()
            .skip(given)
            .zip(rest)
            .enumerate()
            .map(|(i, (key, item))| (key, item, i))
            .collect();

        // Choose comparator
        let cmp = |a: &OverseerValue, b: &OverseerValue| Self::compare_overseer_values(a, b);
        if stable {
            if order == "desc" {
                entries.sort_by(|(ka, _ia, _xa), (kb, _ib, _xb)| cmp(kb, ka));
            } else {
                entries.sort_by(|(ka, _ia, _xa), (kb, _ib, _xb)| cmp(ka, kb));
            }
        } else if order == "desc" {
            entries.sort_unstable_by(|(ka, _ia, _xa), (kb, _ib, _xb)| cmp(kb, ka));
        } else {
            entries.sort_unstable_by(|(ka, _ia, _xa), (kb, _ib, _xb)| cmp(ka, kb));
        }

        list_node.children.extend(entries.into_iter().map(|(_k, item, _i)| item));
        // The same entries in a new order still each match their text - see `move_in_list`.
        list_node.set_source_fingerprint(None);
        Self::mark_field_explicit_override(nodes, &indices);
        Ok(())
    }

    /// The order `sort` puts two keys in: as a list's `sort-by` does, but for an entry with no value,
    /// which goes last.
    fn compare_overseer_values(a: &OverseerValue, b: &OverseerValue) -> std::cmp::Ordering {
        match (a, b) {
            (OverseerValue::Null, OverseerValue::Null) => std::cmp::Ordering::Equal,
            (OverseerValue::Null, _) => std::cmp::Ordering::Greater,
            (_, OverseerValue::Null) => std::cmp::Ordering::Less,
            _ => FormulaEvaluator::compare_for_sort(a, b),
        }
    }
}
