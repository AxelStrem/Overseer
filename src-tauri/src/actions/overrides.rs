//! What an action writes into a new entry, and which of its fields the file has to say.

use crate::marks;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::pressing::Written;
use super::values::as_the_field_holds;

impl ActionExecutor {
    /// Say that what a node holds was changed - a list's entries, a named div's - and name it on
    /// its parent, so that the writer writes it as an override.
    ///
    /// The name goes on the direct parent rather than on the instance above, where a written
    /// value's goes: these are the lists and named divs of an entry, which `mark_named_divs_up_to_the_entry`
    /// marks one level at a time, each named on the node that holds it.
    pub(super) fn mark_field_explicit_override(nodes: &mut Vec<OverseerNode>, indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        // A list a base gave an instance, which the instance never named, is written as its
        // override, `- History { ... }`, the way it would be had the document named it - not as
        // a bare `list History`, without the parameters the base gives it. Inside an entry a list
        // keeps the form it has always been written in, `list Comments { ... }`.
        let in_an_entry = (1..indices.len()).any(|depth| {
            Self::get_node_ref_by_indices(nodes, &indices[..depth]).is_some_and(|n| n.node_type == "list")
        });
        let Some(child) = Self::get_node_mut_by_indices(nodes, indices) else { return };
        Self::record_written(child, "value", Written::Holds);
        if !in_an_entry
            && child.node_type == "list"
            && matches!(child.parameters.get(marks::TEMPLATE_NODE), Some(OverseerValue::Boolean(true)))
        {
            child.authored_dash = true;
        }
        let name = child.name.clone();
        if indices.len() >= 2 {
            if let Some(parent) = Self::get_node_mut_by_indices(nodes, &indices[..indices.len() - 1]) {
                Self::name_written(&mut parent.parameters, &name);
            }
        }
        Self::mark_named_divs_up_to_the_entry(nodes, indices);
    }

    /// A list entry is written as what it overrides, and a named div inside it that it does not
    /// override is left out whole - with whatever was just changed inside it. A comment appended
    /// to `Items/[x]/Talk/Comments` changed the list in memory and reached the file nowhere,
    /// answering that nothing was written. So the named divs between a changed node and the entry
    /// holding it are marked as overridden too, the way a block written by hand reads, and the
    /// entry is written `div Talk { list Comments { ... } }`, holding only what changed. A div
    /// without a name is no step of any address and is written through, so it is left alone.
    fn mark_named_divs_up_to_the_entry(nodes: &mut Vec<OverseerNode>, indices: &[usize]) {
        // The entry: the nearest ancestor whose parent is a list.
        let Some(entry_depth) = (2..=indices.len()).rev().find(|&depth| {
            Self::get_node_ref_by_indices(nodes, &indices[..depth - 1]).is_some_and(|parent| parent.node_type == "list")
        }) else {
            return;
        };
        for depth in entry_depth + 1..indices.len() {
            let at = &indices[..depth];
            let unmarked_named_div = Self::get_node_ref_by_indices(nodes, at).is_some_and(|node| {
                node.node_type == "div"
                    && !node.name.is_empty()
                    && !crate::addressing::is_wrapper(node)
                    && !matches!(node.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE), Some(OverseerValue::Boolean(true)))
            });
            if unmarked_named_div {
                Self::mark_field_explicit_override(nodes, at);
            }
        }
    }

    // Evaluate formulas in value/params against owner_path context and apply into target
    /// Whether a node holds a child of this name, looking through layout-only groups.
    pub(super) fn holds_named(node: &OverseerNode, name: &str) -> bool {
        node.children.iter().any(|c| {
            c.name == name || (crate::addressing::is_wrapper(c) && Self::holds_named(c, name))
        })
    }

    pub(super) fn apply_overrides_evaluated(
        target: &mut OverseerNode,
        overrides: &Vec<OverseerNode>,
        owner_path: &[String],
        snapshot: &Vec<OverseerNode>,
    ) -> Result<(), OverseerError> {
        for ov in overrides {
            let name = ov.name.clone();
            // Find or create corresponding child in target
            let idx_opt = target.children.iter().position(|c| c.name == name);

            // Not beside the group, then: a template is free to keep a field inside one for
            // layout, and an override names the field rather than the arrangement. Creating a
            // second field beside the group instead would leave the real one at its default,
            // with every formula reading that one and the written value showing nowhere.
            if idx_opt.is_none() {
                let inside = target.children.iter().position(|c| {
                    crate::addressing::is_wrapper(c) && Self::holds_named(c, &name)
                });
                if let Some(wrapper_index) = inside {
                    let wrapper = &mut target.children[wrapper_index];
                    Self::apply_overrides_evaluated(
                        wrapper,
                        &vec![ov.clone()],
                        owner_path,
                        snapshot,
                    )?;
                    continue;
                }
            }
            if let Some(idx) = idx_opt {
                // Merge parameters (evaluate any Formula)
                let child = target.children.get_mut(idx).unwrap();
                // Prune equal-to-template overrides for simple value equality
                // If override sets only 'value' and equals the template's current child value, skip marking override.
                // The engine's own marks, which start with `_`, are no parameters the line wrote:
                // counted, every line of a block held one beside its value (`_label_layout`), and
                // a line restating the template's value was always written.
                let only_value_override = ov.parameters.contains_key("value")
                    && ov.parameters.keys().filter(|k| !k.starts_with('_')).count() == 1;
                let mut applied_any = false;
                for (k, v) in ov.parameters.iter() {
                    // What the resolver marked on the action's own line is not written onto the field.
                    if k.starts_with('_') {
                        continue;
                    }
                    // Special case: list-to-list copy without explicit loops, e.g. "- intake = $(../intake)"
                    // If the target field is a list and the override provides a formula path, resolve it to a source list
                    // and deep-copy its children into the target list.
                    if child.node_type == "list" && k == "value" {
                        if let OverseerValue::Formula(expr) = v {
                            let path_str = expr.trim();
                            let (segments, _explicit_param, anchored) =
                                Self::split_path_and_param(path_str);
                            if let Some(indices) = Self::resolve_target_indices(
                                snapshot, owner_path, anchored, &segments,
                            ) {
                                if let Some(src) = Self::get_node_ref_by_indices(snapshot, &indices)
                                {
                                    if src.node_type == "list" {
                                        // Deep copy list items
                                        child.children = src.children.clone();
                                        // Ensure any lingering 'value' param on list is cleared; list value is its children
                                        child.parameters.remove("value");
                                        applied_any = true;
                                        // Skip normal value assignment for this key
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    let mut eval = Self::evaluate_in_context(v, owner_path, snapshot)?;
                    if k == "value" {
                        eval = as_the_field_holds(child, eval)?;
                    }
                    if k == "value" && only_value_override {
                        if let Some(template_val) = child.parameters.get("value") {
                            if Self::value_equals(&eval, template_val) {
                                // Skip applying equal override
                                continue;
                            }
                        }
                    }
                    child.parameters.insert(k.clone(), eval);
                    applied_any = true;
                }
                if applied_any {
                    // Marked as the value it overrides, whichever of its parameters the block
                    // wrote: the line is written whole, `- name = value`.
                    Self::record_written(child, "value", Written::Value);
                    child.authored_dash = true;
                    Self::name_written(&mut target.parameters, &name);
                }
                // Recurse into children overrides
                if !ov.children.is_empty() {
                    Self::apply_overrides_evaluated(child, &ov.children, owner_path, snapshot)?;
                    // If any descendant was explicitly overridden, ensure the container child itself is marked
                    if Self::has_explicit_override_descendant(child) {
                        Self::record_written(child, "value", Written::Holds);
                        // Written as the block wrote it, `- name { ... }`.
                        child.authored_dash = true;
                        Self::name_written(&mut target.parameters, &child.name);
                    }
                }
            } else {
                // Create new child with inferred type from override/value
                let mut new_child = OverseerNode {
                    name: name.clone(),
                    node_type: ov.node_type.clone(),
                    parameters: Default::default(),
                    authored_dash: true,
                    ..Default::default()
                };
                // Copy/evaluate params
                for (k, v) in ov.parameters.iter() {
                    // Special case: creating a list field via value=$(../list) should deep-copy children
                    if k == "value" && ov.node_type == "list" {
                        if let OverseerValue::Formula(expr) = v {
                            let path_str = expr.trim();
                            let (segments, _explicit_param, anchored) =
                                Self::split_path_and_param(path_str);
                            if let Some(indices) = Self::resolve_target_indices(
                                snapshot, owner_path, anchored, &segments,
                            ) {
                                if let Some(src) = Self::get_node_ref_by_indices(snapshot, &indices)
                                {
                                    if src.node_type == "list" {
                                        new_child.children = src.children.clone();
                                        Self::record_written(&mut new_child, "value", Written::Holds);
                                        continue; // don't set a scalar 'value' on the list
                                    }
                                }
                            }
                        }
                    }
                    let eval = Self::evaluate_in_context(v, owner_path, snapshot)?;
                    new_child.parameters.insert(k.clone(), eval);
                }
                Self::record_written(&mut new_child, "value", Written::Made);
                // Recurse
                if !ov.children.is_empty() {
                    Self::apply_overrides_evaluated(
                        &mut new_child,
                        &ov.children,
                        owner_path,
                        snapshot,
                    )?;
                }
                // Infer node type from evaluated value if empty
                if new_child.node_type.is_empty() {
                    if let Some(val) = new_child.parameters.get("value") {
                        new_child.node_type = match val {
                            OverseerValue::Integer(_) => crate::types::Name::new("int"),
                            OverseerValue::Float(_) => crate::types::Name::new("float"),
                            OverseerValue::Boolean(_) => crate::types::Name::new("bool"),
                            OverseerValue::String(_) => crate::types::Name::new("string"),
                            OverseerValue::Date(_) => crate::types::Name::new("date"),
                            OverseerValue::Timestamp(_) => crate::types::Name::new("timestamp"),
                            _ => new_child.node_type.clone(),
                        };
                    }
                }
                if new_child.source_snapshot.is_none() {
                    let (indent_unit, newline) = target
                        .source_snapshot
                        .as_ref()
                        .map(|snap| (snap.indent_unit().map(str::to_string), snap.newline().map(str::to_string)))
                        .unwrap_or((None, None));
                    new_child.synthesize_snapshot_with_style(indent_unit.clone(), newline.clone());
                    for child in new_child.children.iter_mut() {
                        if child.source_snapshot.is_none() {
                            child.synthesize_snapshot_with_style_recursive(
                                indent_unit.clone(),
                                newline.clone(),
                            );
                        }
                    }
                }
                target.children.push(new_child);
                Self::name_written(&mut target.parameters, &name);
            }
        }
        Ok(())
    }

    // Detect whether any descendant node in this subtree carries an explicit override marker
    fn has_explicit_override_descendant(node: &OverseerNode) -> bool {
        for ch in &node.children {
            if matches!(
                ch.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
                Some(OverseerValue::Boolean(true))
            ) {
                return true;
            }
            if Self::has_explicit_override_descendant(ch) {
                return true;
            }
        }
        false
    }

    /// The `by=` of an `inc` or a `dec`: 1 when it is left out, worked out where the action is
    /// when it is a formula, as every other action's arguments are.
    pub(super) fn step_of(
        nodes: &[OverseerNode],
        owner_path: &[String],
        action: &OverseerNode,
        name: &str,
    ) -> Result<f64, OverseerError> {
        let Some(by) = action.parameters.get("by") else { return Ok(1.0) };
        match Self::evaluate_in_context(by, owner_path, nodes)? {
            OverseerValue::Integer(i) => Ok(i as f64),
            OverseerValue::Float(f) => Ok(f),
            _ => Err(OverseerError::ValidationError(format!("{}.by must be number", name))),
        }
    }

    pub(super) fn evaluate_in_context(
        val: &OverseerValue,
        owner_path: &[String],
        snapshot: &[OverseerNode],
    ) -> Result<OverseerValue, OverseerError> {
        match val {
            OverseerValue::Formula(expr) => {
                let ctx = Self::action_context(owner_path, snapshot);
                let evaluated = Self::evaluate(expr, &ctx)?;
                Ok(evaluated)
            }
            other => Ok(other.clone()),
        }
    }

    /// Where `move (at=)` puts an entry among `len` others: counted from 0 at the front, and from
    /// the end when negative, as `[-1]` is - -1 the last place, -2 the one before it. A place
    /// past either end is the end it is past; with no `at=`, the end.
    pub(super) fn place_of(at: Option<i64>, len: usize) -> usize {
        match at {
            None => len,
            Some(i) if i >= 0 => (i as usize).min(len),
            Some(i) => (len as i64 + 1 + i).max(0) as usize,
        }
    }
}
