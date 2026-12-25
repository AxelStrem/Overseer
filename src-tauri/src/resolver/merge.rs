//! What an instance writes, merged onto the copy of its template.

use crate::addressing::{node_at_indices, node_at_indices_mut};
use crate::marks;
use crate::types::{NodeSourceSnapshot, OverseerNode, OverseerValue};
use super::GIVEN_ENTRY;
use super::calendar::unmake_calendar;
use super::templates::{resolve_node_templates, Walk};
use super::windows::is_a_given_entry;

/// Merges override fields into a template clone.
/// Helper: find the path (indices) to a named field within a node's accessible hierarchy,
/// treating transparent nodes (unnamed divs, tabs) as invisible containers.
fn find_accessible_child_path(node: &OverseerNode, target_name: &str) -> Option<Vec<usize>> {
    for (i, child) in node.children.iter().enumerate() {
        if child.name == target_name {
            return Some(vec![i]);
        }
        if child.is_hierarchy_transparent {
            if let Some(mut subpath) = find_accessible_child_path(child, target_name) {
                let mut path = vec![i];
                path.append(&mut subpath);
                return Some(path);
            }
        }
    }
    None
}

fn adopt_source_metadata(target: &mut OverseerNode, source: &OverseerNode) {
    if let Some(snapshot) = source.source_snapshot.clone() {
        target.source_snapshot = Some(snapshot);
    }
    if source.source_key.is_some() {
        target.source_key = source.source_key;
    }
    if let Some(fp) = source.source_fingerprint() {
        target.set_source_fingerprint(Some(fp));
    }
    if source.leading_blank_lines > 0 {
        target.leading_blank_lines = source.leading_blank_lines;
    }
    if !source.param_order.is_empty() {
        target.param_order = source.param_order.clone();
    }
    if source.authored_dash {
        target.authored_dash = true;
    }
    if let Some(idx) = source.child_original_index() {
        target.set_child_original_index(Some(idx));
    }
}

/// Whether a node was written without a name of its own. The parser names such a node after its
/// type (`div { }` is a div called `div`), so the two being the same is what unnamed looks like.
pub(super) fn is_unnamed(node: &OverseerNode) -> bool {
    node.name.is_empty() || node.name == node.node_type
}

/// Whether an unnamed override can stand for an unnamed template node: the same type, or `-`,
/// which stands for any. An instance in the template answers to its template's type as well.
fn unnamed_types_match(wanted: &OverseerNode, candidate: &OverseerNode) -> bool {
    // A dash with a plain value, `- "a"`, can only be a field's: put on an unnamed div, the value
    // was written back as `div = "a" { ... }`, with the rest of the block inside it.
    if wanted.node_type == "-" && wanted.parameters.contains_key("value") && wanted.children.is_empty() {
        return crate::file_ops::FileOperations::is_a_field_type(&candidate.node_type);
    }
    wanted.node_type == "-"
        || wanted.node_type == candidate.node_type
        || matches!(
            candidate.parameters.get(marks::ORIGINAL_TYPE),
            Some(OverseerValue::String(t)) if *t == wanted.node_type
        )
}

/// An element written as a dash and a word alone, `- intake`, as the override it is when the
/// template has a node of that name: one that names the node and says nothing about it.
///
/// The parser cannot tell it from an entry of a list of plain values, `- milk`, and reads it as
/// that. Left so, it named nothing, and an append into the list went beside it. A word in quotes
/// is always a value, and so is one naming what another element of the block names.
fn named_by_its_value(
    template: &OverseerNode,
    element: &OverseerNode,
    overrides: &[OverseerNode],
) -> Option<OverseerNode> {
    if element.node_type != "-" || !is_unnamed(element) || !element.children.is_empty() {
        return None;
    }
    let Some(OverseerValue::String(word)) = element.parameters.get("value") else { return None };
    if overrides.iter().any(|other| other.name == word.as_str()) {
        return None;
    }
    let found = find_accessible_child_path(template, word)?;
    if is_unnamed(node_at_indices(&template.children, &found)?) {
        return None;
    }
    let read_from = element
        .source_snapshot
        .clone()
        .or_else(|| element.source_id().and_then(|id| crate::source_registry::SourceRegistry::get(&id)))?;
    let mut named = element.clone();
    named.source_snapshot = Some(std::sync::Arc::new(read_from.with_its_value_for_a_name()?));
    named.name = word.as_str().into();
    named.parameters.remove("value");
    Some(named)
}

/// Every node of `node` an override can reach by walking it, in document order: the children, and
/// what is inside the unnamed ones. Paths compare in the same order, so the first path at or after
/// a cursor is the next node the walk comes to.
fn walk_paths(node: &OverseerNode, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    for (i, child) in node.children.iter().enumerate() {
        prefix.push(i);
        out.push(prefix.clone());
        if child.node_type != "list" && (child.is_hierarchy_transparent || is_unnamed(child)) {
            walk_paths(child, prefix, out);
        }
        prefix.pop();
    }
}

/// The next unnamed node at or after `cursor` that `wanted` can stand for. Named nodes are walked
/// past: an unnamed override never lands on a named field.
fn find_unnamed_from(
    container: &OverseerNode,
    cursor: &[usize],
    wanted: &OverseerNode,
) -> Option<Vec<usize>> {
    let mut paths = Vec::new();
    walk_paths(container, &mut Vec::new(), &mut paths);
    paths.into_iter().find(|path| {
        path.as_slice() >= cursor
            && node_at_indices(&container.children, path)
                .map(|candidate| is_unnamed(candidate) && unnamed_types_match(wanted, candidate))
                .unwrap_or(false)
    })
}

/// The position just after the node at `path`, at its own depth.
fn after(path: &[usize]) -> Vec<usize> {
    let mut next = path.to_vec();
    if let Some(last) = next.last_mut() {
        *last += 1;
    }
    next
}

/// Expands the unnamed instances in a fresh copy of a template, through the wrappers around
/// them, before a block is merged onto it.
///
/// An unnamed instance adds no step, so a block names what is inside it as though it sat beside
/// it: an entry of `Row` writes `- count` for the `count` of the `<Box> { }` that `Row` holds.
/// A pass resolves from a copy of the document taken as it starts, in which that instance is
/// still unexpanded and holds nothing, so `count` was not found, and the entry's value was kept
/// as a stray field the read never reached. Expanded here by the same call the walk into the
/// children would make, which then finds them made and leaves them be. A named instance needs
/// nothing: a block reaches into it by its name, and its block is merged when it is expanded.
pub(super) fn expand_unnamed_instances(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> bool {
    let mut progress = false;
    for child in node.children.iter_mut() {
        if !crate::addressing::is_wrapper(child) {
            continue;
        }
        if child.template().is_some() {
            if resolve_node_templates(child, all_nodes, walk) {
                progress = true;
            }
        } else if expand_unnamed_instances(child, all_nodes, walk) {
            progress = true;
        }
    }
    progress
}

/// Merges an instance's block into a clone of its template, walking the two together.
///
/// A named element finds its field by name, in any order and through unnamed nodes, as it always
/// has. Unnamed elements and `+` elements follow a cursor through the template instead: an unnamed
/// one lands on the next unnamed node of its type, a `+` one is put in where the cursor is, and any
/// match moves the cursor to just after what it matched. So `tab { } tab { div (background=#eee) }`
/// reaches the second tab's div, and a `+` after `- name = ...` lands right after `name`. An element
/// that matches nothing is kept, after the inherited elements of its own block, and does not move
/// the cursor.
pub(crate) fn merge_node(template: &mut OverseerNode, overrides: &[OverseerNode], root: &[OverseerNode]) {
    debug_resolver!(
        "[RESOLVER] Merging overrides into template with {} fields (transparent-aware)",
        template.children.len()
    );

    let mut cursor: Vec<usize> = vec![0];
    let mut unmatched: Vec<OverseerNode> = Vec::new();

    for (position, override_field) in overrides.iter().enumerate() {
        let named = named_by_its_value(template, override_field, overrides);
        let override_field = named.as_ref().unwrap_or(override_field);
        if override_field.authored_plus {
            let (index, parent_path) = cursor.split_last().expect("the cursor is never empty");
            let parent = if parent_path.is_empty() {
                Some(&mut *template)
            } else {
                node_at_indices_mut(&mut template.children, parent_path)
            };
            if let Some(parent) = parent {
                let index = (*index).min(parent.children.len());
                let mut added = override_field.clone();
                mark_written(&mut added, position, parent_path.len());
                parent.children.insert(index, added);
                cursor = parent_path.to_vec();
                cursor.push(index + 1);
            }
            continue;
        }

        // `StepTasks { ... }` names the field `StepTasks` the way `div { }` leaves a div unnamed:
        // which one it is shows only in what the template has, so a typeless-looking element that
        // finds no unnamed node of its type is looked up by name too - but only lands on a named field.
        let path = if is_unnamed(override_field) {
            find_unnamed_from(template, &cursor, override_field).or_else(|| {
                if override_field.name == "-" {
                    return None;
                }
                find_accessible_child_path(template, &override_field.name).filter(|path| {
                    node_at_indices(&template.children, path)
                        .map(|found| !is_unnamed(found))
                        .unwrap_or(false)
                })
            })
        } else {
            find_accessible_child_path(template, &override_field.name)
        };

        match path {
            Some(path) => {
                if let Some(template_field) = node_at_indices_mut(&mut template.children, &path) {
                    // A mount holds what its file brings in, so there is nothing of the template's
                    // node to merge it into: it takes the node's place whole, a template's empty
                    // default for a mount an instance may give. Merged, it kept the template's type
                    // and was never brought in as a mount.
                    if override_field.node_type == "mount" {
                        *template_field = override_field.clone();
                    } else {
                        merge_into_field(template_field, override_field, root);
                    }
                    mark_written_unless_marked(template_field, override_field, position, path.len() - 1);
                }
                cursor = after(&path);
            }
            None => {
                debug_resolver!(
                    "[RESOLVER]   Override '{}' had no matching field in template; kept after the inherited ones",
                    override_field.name
                );
                let mut kept = override_field.clone();
                mark_written_unless_marked(&mut kept, override_field, position, 0);
                unmatched.push(kept);
            }
        }
    }

    template.children.extend(unmatched);
}

/// Records on a node that the instance's block wrote it: `_written_at` is where in the block,
/// and `_written_up` how many unnamed nodes it sits below the block's own node, since a named
/// element finds its field through them and a `+` lands wherever the cursor is. The writer reads
/// both to give back the block as it was written, whatever the template put around it.
pub(super) fn mark_written(node: &mut OverseerNode, position: usize, up: usize) {
    node.parameters.insert(
        marks::WRITTEN_AT.to_string(),
        OverseerValue::Integer(position as i64),
    );
    node.parameters
        .insert(marks::WRITTEN_UP.to_string(), OverseerValue::Integer(up as i64));
}

/// Marks a node as `mark_written` does, unless what was merged into it carries a mark already.
///
/// Every copy of a template is stripped of its marks, so a mark that reaches a block's merge was
/// put there by a block of this document around it - a document made from a base, writing
/// `- Places { ... }` through an unnamed `<Section> { }` instance the base holds, which is merged
/// first and then has the instance's own block merged over it. That block is the base's text, and
/// marking the node again with its place there had the writer look for `- Places` in the wrong
/// block: the override was given back as read, and the entry appended to it was lost.
fn mark_written_unless_marked(node: &mut OverseerNode, merged: &OverseerNode, position: usize, up: usize) {
    match (merged.parameters.get(marks::WRITTEN_AT), merged.parameters.get(marks::WRITTEN_UP)) {
        (Some(at), Some(up)) => {
            let (at, up) = (at.clone(), up.clone());
            node.parameters.insert(marks::WRITTEN_AT.to_string(), at);
            node.parameters.insert(marks::WRITTEN_UP.to_string(), up);
        }
        _ => mark_written(node, position, up),
    }
}

/// Where in its block a node was written, and how many unnamed nodes below the block's own node
/// it landed - what the walk recorded when it merged the block.
pub(crate) fn written_mark(node: &OverseerNode) -> Option<(usize, usize)> {
    match (
        node.parameters.get(marks::WRITTEN_AT),
        node.parameters.get(marks::WRITTEN_UP),
    ) {
        (Some(OverseerValue::Integer(at)), Some(OverseerValue::Integer(up))) => Some((*at as usize, *up as usize)),
        _ => None,
    }
}

/// Whether a node was written into the block of the node it is a direct child of, and where.
pub(super) fn written_here(node: &OverseerNode) -> Option<usize> {
    written_mark(node).filter(|(_, up)| *up == 0).map(|(at, _)| at)
}

/// Whether a node was written with a `{ }` block of its own, as it was read.
fn writes_a_block(node: &OverseerNode) -> bool {
    node.source_snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.open().is_some())
}

/// Whether an element of an override says `base=none`. A bare `none` reads as the border style of
/// that name, which is the word written all the same.
pub(crate) fn starts_over(node: &OverseerNode) -> bool {
    match node.parameters.get("base") {
        Some(OverseerValue::BorderStyle(style)) if **style == crate::types::BorderStyle::None => true,
        Some(OverseerValue::String(word)) => word.trim() == "none",
        _ => false,
    }
}

/// Applies one override to the template field it matched: its value, its own parameters, and its
/// block, merged by the same walk.
pub(super) fn merge_into_field(template_field: &mut OverseerNode, override_field: &OverseerNode, root: &[OverseerNode]) {
    debug_resolver!(
        "[RESOLVER]   Merging field: {} (template type: {}, override type: {})",
        template_field.name,
        template_field.node_type,
        override_field.node_type
    );

    adopt_source_metadata(template_field, override_field);

    // The override's own parameters win over the template's, as an instance's do at its root,
    // and lose their template marker so that they persist - unless the override was itself given
    // by a template. An instance copied with the template that holds it, `<Nutrients> per_100g`
    // in a list's entry template, brings that template's block along, and a field the block
    // restyles keeps the style as the template's: an edit of the field in one entry writes the
    // value alone, not the style beside it.
    let given = |key: &str, value: &OverseerValue| {
        override_field.parameters.get(&marks::template_of(key)) == Some(value)
    };
    for (key, value) in override_field.parameters.iter() {
        if key == "value" || key == "entry" || key.starts_with('_') {
            continue;
        }
        template_field.parameters.insert(key.clone(), value.clone());
        let marker = marks::template_of(key);
        if given(key, value) {
            template_field.parameters.insert(marker, value.clone());
        } else {
            template_field.parameters.remove(&marker);
        }
    }

    // Override a simple value (e.g., name = "...")
    if let Some(val) = override_field.parameters.get("value") {
        debug_resolver!("[RESOLVER]     Setting value: {:?}", val);
        // Always set the value from the explicit override
        template_field
            .parameters
            .insert("value".to_string(), val.clone());
        // Preserve original raw numeric/text literal formatting if present on override
        if override_field.raw_value_literal().is_some() {
            template_field.set_raw_value_literal(override_field.raw_value_literal().map(str::to_string));
        }
        // Treat presence in source as an explicit override even if equal to template default
        template_field.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
        debug_resolver!(
            "[RESOLVER] set explicit override (value) on '{}'",
            template_field.name
        );
        // Remove template marker for value if present so serializers won't treat it as inherited
        if template_field.parameters.contains_key(marks::TEMPLATE_VALUE) {
            template_field.parameters.remove(marks::TEMPLATE_VALUE);
        }
        // Propagate authored dash provenance so serializer can retain concise form
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
        // Preserve original sibling ordering if override carried an index (use existing if already set)
        if template_field.child_original_index().is_none()
            && override_field.child_original_index().is_some()
        {
            template_field.set_child_original_index(override_field.child_original_index());
        }
    }

    // `base=none` starts the element over: what it inherited inside it goes, and its own block,
    // merged below, is all it holds - so a part of a document can drop a block it was handed, a
    // theme's every backdrop layer, without naming each thing in it. `base=<node>` starts it from
    // that node's block instead, found as a context's `base=` is.
    if starts_over(override_field) {
        template_field.children.clear();
    } else if let Some(OverseerValue::Template(path)) = override_field.parameters.get("base") {
        let refused = match crate::bases::find_or_why(root, path) {
            Ok(Some(start)) => {
                // Given, as a template's children are: the writer leaves them to the node they
                // came from.
                template_field.children = start.children;
                for child in template_field.children.iter_mut() {
                    mark_template_child_recursive(child);
                }
                None
            }
            Ok(None) => Some(format!("no '{}' to start from", crate::bases::reference(path).name)),
            Err(why) => Some(why),
        };
        if let Some(why) = refused {
            template_field
                .parameters
                .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        }
        // What it holds now is no template's, so the writer is told the element is the
        // instance's own, to be written as it was.
        template_field
            .parameters
            .insert(marks::EXPLICIT_CHILD_OVERRIDE.to_string(), OverseerValue::Boolean(true));
    }

    // If this field is a list, handle entry inheritance and recursive merge
    if template_field.node_type == "list" {
        // If override does not specify entry, inherit from template
        if !override_field.parameters.contains_key("entry") {
            if let Some(entry) = template_field.parameters.get("entry") {
                template_field
                    .parameters
                    .insert("entry".to_string(), entry.clone());
            }
        } else if let Some(entry) = override_field.parameters.get("entry") {
            // The override's template is its own, to be written back, unless a template gave the
            // override too - the same rule as every other parameter above. Left marked as the
            // template's, it was dropped on the first save and the list read from the template's
            // entry again.
            template_field
                .parameters
                .insert("entry".to_string(), entry.clone());
            let marker = marks::template_of("entry");
            if given("entry", entry) {
                template_field.parameters.insert(marker, entry.clone());
            } else {
                template_field.parameters.remove(&marker);
            }
        }
        // A list's entries inherit as a div's children do: the template's stay, marked as given
        // (see `GIVEN_ENTRY`), and the instance's come after them. The walk does not go into
        // them, since an entry the instance writes is its own and never edits one the template
        // gave. A list written with an empty block, or named only to set its parameters, adds
        // nothing.
        if !override_field.children.is_empty() || writes_a_block(override_field) {
            template_field
                .children
                .retain(is_a_given_entry);
            template_field
                .children
                .extend(override_field.children.iter().cloned());
            template_field.parameters.insert(
                marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
                OverseerValue::Boolean(true),
            );
            debug_resolver!(
                "[RESOLVER] set explicit override (list children) on '{}'",
                template_field.name
            );
        }
        // Preserve dash-authored style from the override for list containers too,
        // so the serializer can emit "- name { ... }" instead of "list name { ... }" when authored that way.
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
    } else if !override_field.children.is_empty() {
        if template_field.node_type == "calendar" {
            unmake_calendar(template_field);
        }
        // For non-list container nodes, deep-merge override children rather than replacing the
        // entire children array. This preserves defaults for siblings that are not overridden.
        // Mark the container as having explicit child overrides
        template_field.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
        debug_resolver!(
            "[RESOLVER] deep-merging {} child override(s) into container '{}'",
            override_field.children.len(),
            template_field.name
        );
        // Recursively merge into this container field
        merge_node(template_field, &override_field.children, root);
        let overridden = override_field.children.len();
        // If the override container itself was dash-authored, propagate to template_field
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
        if template_field.child_original_index().is_none()
            && override_field.child_original_index().is_some()
        {
            template_field.set_child_original_index(override_field.child_original_index());
        }
        // Each child the block wrote takes its place in the block. Found by what the walk
        // marked rather than by name: unnamed nodes are named after their type, so every `div`
        // of the block took the place of the first one.
        let mut next_idx = overridden;
        for ch in template_field.children.iter_mut() {
            if let Some(seq) = written_here(ch) {
                if override_field.children.get(seq).is_some_and(|o| o.authored_dash) {
                    ch.authored_dash = true;
                }
                ch.set_child_original_index(Some(seq));
                continue;
            }
            if ch.child_original_index().is_none() {
                ch.set_child_original_index(Some(next_idx));
                next_idx += 1;
            } else {
                ch.set_child_original_index(Some(ch.child_original_index().unwrap() + overridden));
            }
        }
    }
}

/// Mark a node and its subtree as template-derived by adding _template_ markers for present params
pub(crate) fn mark_template_child_recursive(node: &mut OverseerNode) {
    if let Some(existing_snapshot) = node.source_snapshot.clone() {
        let fingerprint = existing_snapshot.fingerprint;
        node.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing_snapshot));
        node.set_source_fingerprint(Some(fingerprint));
    } else {
        node.set_source_fingerprint(None);
    }
    node.set_source_id(None);
    // What the template's own instances wrote is the template's now, not this instance's.
    node.parameters.remove(marks::WRITTEN_AT);
    node.parameters.remove(marks::WRITTEN_UP);
    node.parameters.remove(crate::file_ops::EDITED_HERE);
    // Mark a simple flag to indicate this whole node is from a template
    node.parameters
        .insert(marks::TEMPLATE_NODE.to_string(), OverseerValue::Boolean(true));
    // Every parameter of its own is the template's, so the writer leaves it out.
    node.parameters.mark_given(|k| !k.starts_with('_'));
    let is_a_list = node.node_type == "list";
    for child in node.children.iter_mut() {
        mark_template_child_recursive(child);
        if is_a_list {
            child
                .parameters
                .insert(GIVEN_ENTRY.to_string(), OverseerValue::Boolean(true));
        }
    }
}
