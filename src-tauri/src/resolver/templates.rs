//! Templates: finding one, stacking several, and making instances and entries from them.

use crate::marks;
use crate::types::{NodeSourceSnapshot, OverseerNode, OverseerValue};
use super::calendar::{is_layout_mark, make_calendar_cells};
use super::grid::make_grid_cells;
use super::layout::table_columns;
use super::merge::{expand_unnamed_instances, is_unnamed, mark_template_child_recursive, merge_node};
use super::room;
use super::windows::{is_a_given_entry, not_worked_out, window_of, window_the_list, WINDOWED};

/// Where a walk of `resolve_node_templates` is and what it is in the middle of, handed down
/// through it. Each walk has its own, so one begun in the middle of another's - a document worked
/// out to answer something about this one - neither sees this one's nor leaves anything in it.
#[derive(Default)]
pub(crate) struct Walk {
    /// The steps so far, named as an address names them. What windows a list a template gave
    /// needs its address - see `window_the_list`.
    trail: Vec<String>,
    /// The names met at each level of them, for `addressing::Level`.
    levels: Vec<crate::addressing::Level>,
    /// The templates whose instances the walk is inside of, innermost last.
    instantiating: Vec<String>,
    /// The templates of the entries and cells the walk is inside of, innermost last, since the
    /// last one the document wrote - see `endless`.
    making_entries: Vec<String>,
    /// The templates `as_a_template` is working out, innermost last.
    working_out: Vec<String>,
    /// The templates the blocks of the instances the walk is inside of wrote onto, innermost
    /// last - see `BroughtIn`.
    brought_in: Vec<BroughtIn>,
    /// The name of each template that was asked for and could not be found.
    pub(super) missed: Vec<String>,
}

impl Walk {
    /// A walk that begins at `trail`, rather than at the top of the document.
    pub(super) fn at(trail: Vec<String>) -> Walk {
        Walk { trail, levels: vec![crate::addressing::Level::default()], ..Walk::default() }
    }

    /// The same, inside an entry the document wrote: what the blocks of the instances around it
    /// wrote onto, and the template it is made from.
    pub(super) fn inside(trail: Vec<String>, brought_in: Vec<BroughtIn>, made_from: Vec<String>) -> Walk {
        Walk { brought_in, making_entries: made_from.clone(), instantiating: made_from, ..Walk::at(trail) }
    }

    /// Go on from `trail`, with no name met there yet.
    pub(super) fn move_to(&mut self, trail: Vec<String>) {
        self.trail = trail;
        self.levels = vec![crate::addressing::Level::default()];
    }

    /// The address of the node the walk is at.
    pub(super) fn address(&self) -> String {
        self.trail.join("/")
    }

    /// Whether it is inside a template being made ready to copy, which is at no address of the
    /// document.
    pub(super) fn in_a_template(&self) -> bool {
        !self.working_out.is_empty()
    }

    /// Do `work` one step into `node`, a node about to be resolved - or where the walk is, when it
    /// is a wrapper, which is no step.
    pub(super) fn stepping_into<R>(&mut self, node: &mut OverseerNode, work: impl FnOnce(&mut Walk, &mut OverseerNode) -> R) -> R {
        if crate::addressing::is_wrapper(node) {
            return work(self, node);
        }
        if self.levels.is_empty() {
            self.levels.push(crate::addressing::Level::default());
        }
        let segment = self.levels.last_mut().expect("a level").segment(&node.name);
        self.trail.push(segment);
        self.levels.push(crate::addressing::Level::default());
        let outcome = work(self, node);
        self.trail.pop();
        self.levels.pop();
        outcome
    }

    /// Do `work` and have the walk where it was: the names it met at this level are met again by
    /// the walk into the same children that follows.
    fn without_moving<R>(&mut self, work: impl FnOnce(&mut Walk) -> R) -> R {
        let before = (self.trail.clone(), self.levels.clone());
        let outcome = work(self);
        (self.trail, self.levels) = before;
        outcome
    }

    /// The template the block of an instance the walk is inside of wrote onto, which a reference
    /// names - by the base's file and its name, as the base's own references are settled, or by
    /// its name alone, as the document names it.
    fn brought_in(&self, path: &str) -> Option<OverseerNode> {
        let found = crate::bases::reference(path);
        if found.entry.is_some() {
            return None;
        }
        self.brought_in.iter().rev().find_map(|instance| {
            let template = instance.templates.iter().find(|t| t.name == found.name)?;
            match &found.file {
                None => Some(template.clone()),
                Some(file) if *file == instance.file || crate::bases::path_of(file) == instance.file => {
                    Some(template.clone())
                }
                Some(_) => None,
            }
        })
    }
}

/// The templates an instance of another file's node holds that its block wrote onto, as merged,
/// and the file it was made from.
///
/// The base's own references were settled to its file when it was read - see `bases::settle` -
/// so a list of the base, `entry=<Card>`, names `<base.os/Card>`, and finding that in the file
/// gave the base's `Card` as written: what the instance's `- Card { +string extra }` wrote reached
/// `Card` and none of its entries. A template inside the node an instance brings in is the
/// document's own, so while the walk is inside the instance, a reference to one of these finds the
/// merged one. Each pass works from a copy taken before it, where the instance is not made yet, so
/// it is kept here rather than looked for there. Only templates the block wrote onto are kept,
/// which a document that overrides none pays nothing for.
#[derive(Clone)]
pub(super) struct BroughtIn {
    file: String,
    templates: Vec<OverseerNode>,
}

/// As `bases::find_or_why`, finding first a template an instance the walk is inside of wrote
/// onto - see `BroughtIn` - and refusing a node nothing can be made from, such as a list.
pub(super) fn find_template_or_why(
    all_nodes: &[OverseerNode],
    path: &str,
    walk: &Walk,
) -> Result<Option<OverseerNode>, String> {
    let found = match walk.brought_in(path) {
        Some(found) => Some(found),
        None => crate::bases::find_or_why(all_nodes, path)?,
    };
    match found.as_ref().and_then(|found| crate::bases::why_no_template(all_nodes, path, found)) {
        Some(why) => Err(why),
        None => Ok(found),
    }
}

/// What an instance of another file's node, just made, keeps for the walk inside it: the
/// templates of the base its block wrote onto, as merged - see `BroughtIn`. Each is marked
/// `OVERRIDDEN_TEMPLATE` where it stands, so that an action appending to a list of the instance
/// finds it there - see `ActionExecutor::template_for`.
fn overridden_templates(
    made: &mut OverseerNode,
    base: &OverseerNode,
    written: &[OverseerNode],
    file: &str,
) -> Option<BroughtIn> {
    fn referenced(node: &OverseerNode, file: &str, names: &mut Vec<String>) {
        let mut note = |path: &str| {
            for one in crate::bases::references(path) {
                let found = crate::bases::reference(&one);
                if found.entry.is_none() && found.file.as_deref() == Some(file) && !names.contains(&found.name) {
                    names.push(found.name);
                }
            }
        };
        if let Some(path) = node.template() {
            note(path);
        }
        for value in node.parameters.values() {
            if let OverseerValue::Template(path) = value {
                note(path);
            }
        }
        for child in &node.children {
            referenced(child, file, names);
        }
    }
    fn written_names(nodes: &[OverseerNode], names: &mut std::collections::HashSet<String>) {
        for node in nodes {
            if !node.name.is_empty() {
                names.insert(node.name.to_string());
            }
            written_names(&node.children, names);
        }
    }
    fn mark<'a>(nodes: &'a mut [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        for node in nodes.iter_mut() {
            if node.name == name && node.node_type != "-" {
                node.parameters
                    .insert(marks::OVERRIDDEN_TEMPLATE.to_string(), OverseerValue::Boolean(true));
                return Some(node);
            }
            if let Some(found) = mark(&mut node.children, name) {
                return Some(found);
            }
        }
        None
    }
    let mut names = Vec::new();
    referenced(base, file, &mut names);
    if names.is_empty() {
        return None;
    }
    let mut touched = std::collections::HashSet::new();
    written_names(written, &mut touched);
    let templates: Vec<OverseerNode> = names
        .iter()
        .filter(|name| touched.contains(*name))
        .filter_map(|name| mark(&mut made.children, name).map(|found| plain_template(found.clone())))
        .collect();
    (!templates.is_empty()).then(|| BroughtIn { file: file.to_string(), templates })
}

/// The template a reference names that `instance`, made from another file's node, holds and its
/// block wrote onto, as it stands in the worked-out document - see `BroughtIn`. Nothing for any
/// other node.
pub(crate) fn overridden_in(instance: &OverseerNode, path: &str) -> Option<OverseerNode> {
    let Some(OverseerValue::String(from)) = instance.parameters.get(crate::bases::FROM) else {
        return None;
    };
    let found = crate::bases::reference(path);
    let same_file = match &found.file {
        None => true,
        Some(file) => file == from || crate::bases::path_of(file) == *from,
    };
    if found.entry.is_some() || !same_file {
        return None;
    }
    fn marked<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        nodes.iter().find_map(|node| {
            if node.name == name && node.parameters.contains_key(marks::OVERRIDDEN_TEMPLATE) {
                return Some(node);
            }
            marked(&node.children, name)
        })
    }
    marked(&instance.children, &found.name).map(|node| plain_template(node.clone()))
}

/// All of them at once, as the walk into `instance` kept them - see `BroughtIn`.
pub(super) fn brought_in_by(instance: &OverseerNode) -> Option<BroughtIn> {
    let Some(OverseerValue::String(file)) = instance.parameters.get(crate::bases::FROM) else {
        return None;
    };
    fn marked(nodes: &[OverseerNode], found: &mut Vec<OverseerNode>) {
        for node in nodes {
            if node.parameters.contains_key(marks::OVERRIDDEN_TEMPLATE) {
                found.push(plain_template(node.clone()));
            } else {
                marked(&node.children, found);
            }
        }
    }
    let mut templates = Vec::new();
    marked(&instance.children, &mut templates);
    (!templates.is_empty()).then(|| BroughtIn { file: file.clone(), templates })
}

/// A node of a made instance as a template to make others from: without the marks that say it was
/// made, as `as_a_template` leaves one.
fn plain_template(mut node: OverseerNode) -> OverseerNode {
    if let Some(OverseerValue::String(original)) = node.parameters.get(marks::ORIGINAL_TYPE) {
        if node.parameters.contains_key(marks::FROM_TEMPLATE) {
            node.node_type = crate::types::Name::new(original);
        }
    }
    node.parameters.retain(|key, _| {
        !matches!(
            key.as_str(),
            marks::OVERRIDDEN_TEMPLATE | marks::FROM_TEMPLATE | marks::EXPLICIT_OVERRIDES | crate::bases::FROM
        )
    });
    node
}

/// A template as what is made from it should get it: when it is itself an instance - `<Thing>
/// Movie { ... }` - a copy of it made from its own template first.
///
/// Each pass works from a copy of the document taken before the pass, where such a template is
/// still only the overrides it wrote, and what was copied from that was never revisited: an entry
/// of `entry=<Movie>` had none of Thing's fields, and a button Movie relabelled had no click. Its
/// bookkeeping as an instance is taken off, so that the copy reads as a plain template of the type
/// it comes down to. A template that comes back round to itself is used as it is written.
pub(crate) fn as_a_template(
    template: OverseerNode,
    path: &str,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> OverseerNode {
    let key = crate::bases::short(path);
    if template.template().is_none() || walk.working_out.contains(&key) {
        return template;
    }
    walk.working_out.push(key);
    let _for_a_moment = room::for_a_moment();
    let mut worked = template.clone();
    resolve_node_templates(&mut worked, all_nodes, walk);
    walk.working_out.pop();
    if worked.template().is_some() {
        return template;
    }
    if let Some(OverseerValue::String(original)) = worked.parameters.get(marks::ORIGINAL_TYPE) {
        worked.node_type = crate::types::Name::new(original);
    }
    worked.parameters.retain(|key, _| {
        !marks::is_template_key(key)
            && !matches!(
                key.as_str(),
                marks::ORIGINAL_TYPE
                    | marks::FROM_TEMPLATE
                    | marks::EXPLICIT_OVERRIDES
                    | marks::OVERRIDDEN_TEMPLATE
                    | crate::bases::FROM
            )
    });
    worked
}

/// What one reference stacked on a template gives: the parameters and the elements the node it
/// names writes, and the file it was read from, if another.
struct Stacked {
    parameters: Vec<(crate::types::Name, OverseerValue)>,
    children: Vec<OverseerNode>,
    file: Option<String>,
}

/// A template with more stacked on it, and what went wrong on the way: `<Card, Fancy>` is `Card`
/// with what `Fancy` writes merged onto it, and an entry written `- <Catalog/[apple]> { }` is made
/// from its list's template with what that entry writes merged onto it.
pub(crate) struct StackedTemplate {
    pub(crate) template: OverseerNode,
    pub(crate) errors: Vec<String>,
    pub(crate) files: Vec<String>,
}

/// A reference that goes through a mount of the document, written as the place it names in the
/// mount's file: with `mount FOODS (source="foods.os/food_catalog/Catalog")`, `FOODS/Catalog/[apple]`
/// is `foods.os/food_catalog/Catalog/[apple]`. Read from the mount's `source` alone, and never from
/// what the mount holds, which is brought in only after the templates are worked out.
fn through_a_mount(all_nodes: &[OverseerNode], reference: &str) -> Result<String, String> {
    fn mount_named<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        for node in nodes {
            if node.node_type == "mount" {
                if node.name == name {
                    return Some(node);
                }
                continue;
            }
            if let Some(found) = mount_named(&node.children, name) {
                return Some(found);
            }
        }
        None
    }
    let parsed = crate::bases::reference(reference);
    if parsed.file.is_some() || parsed.path.len() < 2 {
        return Ok(reference.to_string());
    }
    let Some(mount) = mount_named(all_nodes, &parsed.path[0]) else {
        return Ok(reference.to_string());
    };
    let Some(OverseerValue::String(source)) = mount.parameters.get("source") else {
        return Err(format!(
            "mount '{}' gives its source by a formula, and a template cannot be named through it",
            mount.name
        ));
    };
    let (file, mut place) = crate::actions::split_mount_source(source);
    // The mount holds the node its source names, so the mount's name stands for what holds that
    // node in its file.
    place.pop();
    place.extend(parsed.path[1..].iter().cloned());
    let mut node = place.join("/");
    if let Some(key) = &parsed.entry {
        node = format!("{}/[{}]", node, key);
    }
    Ok(match file {
        Some(file) => format!("{}/{}", file, node),
        None => node,
    })
}

/// What a list entry writes, as the elements of a block: its own lines, and nothing its list's
/// template gave it. An entry not worked out yet holds exactly that; one that is has it picked
/// out again, each element by what marks it as the entry's own.
fn what_an_entry_writes(entry: &OverseerNode) -> Vec<OverseerNode> {
    fn written(children: &[OverseerNode]) -> Vec<OverseerNode> {
        let mut out = Vec::new();
        for child in children {
            if !child.parameters.contains_key(marks::TEMPLATE_NODE) {
                out.push(child.clone());
                continue;
            }
            // A named element finds its field through unnamed nodes, so what is written inside
            // one is given as though it stood beside it.
            if child.node_type != "list" && is_unnamed(child) {
                out.extend(written(&child.children));
                continue;
            }
            let value = match child.parameters.get("value") {
                Some(value)
                    if matches!(
                        child.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
                        Some(OverseerValue::Boolean(true))
                    ) && child.parameters.get(marks::TEMPLATE_VALUE) != Some(value) =>
                {
                    Some(value.clone())
                }
                _ => None,
            };
            let parameters: Vec<(crate::types::Name, OverseerValue)> = child
                .parameters
                .iter()
                .filter(|(key, value)| {
                    key.as_str() != "value"
                        && !key.starts_with('_')
                        && child.parameters.get(&marks::template_of(key)) != Some(*value)
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let inside = if child.node_type == "list" {
                child
                    .children
                    .iter()
                    .filter(|entry| !is_a_given_entry(entry))
                    .cloned()
                    .collect()
            } else {
                written(&child.children)
            };
            if value.is_none() && parameters.is_empty() && inside.is_empty() {
                continue;
            }
            let mut one = OverseerNode::new_with_type("-".to_string(), Some(child.name.to_string()));
            for (key, value) in parameters {
                one.parameters.insert(key, value);
            }
            if let Some(value) = value {
                one.parameters.insert("value".to_string(), value);
                one.set_raw_value_literal(child.raw_value_literal().map(str::to_string));
            }
            one.children = inside;
            out.push(one);
        }
        out
    }
    if entry.node_type == "-" {
        entry.children.clone()
    } else {
        written(&entry.children)
    }
}

/// What a stacked reference gives. `Ok(None)` when it names a node of the document that is not
/// there.
fn what_is_stacked(
    reference: &str,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> Result<Option<Stacked>, String> {
    let reference = through_a_mount(all_nodes, reference)?;
    let parsed = crate::bases::reference(&reference);
    let file = parsed.file.as_deref().map(crate::bases::path_of);
    let own = |parameters: &crate::types::Params, with_value: bool| -> Vec<(crate::types::Name, OverseerValue)> {
        parameters
            .iter()
            .filter(|(key, _)| !key.starts_with('_') && (with_value || key.as_str() != "value"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    if parsed.entry.is_some() {
        let Some((entry, entry_template)) = crate::bases::find_entry_or_why(all_nodes, &parsed)? else {
            return Ok(None);
        };
        let mut holder = OverseerNode::new_with_type("-".to_string(), None);
        holder.children = what_an_entry_writes(&entry);
        // An element the entry writes with a dash has the type its own list's template gives
        // it, which matters for one the template it is stacked on has no field for.
        if let Some(path) = entry_template {
            if let Some(template) = crate::bases::find(all_nodes, &path) {
                let template = as_a_template(template, &path, all_nodes, walk);
                infer_dash_types_from_template(&mut holder, &template);
            }
        }
        return Ok(Some(Stacked {
            parameters: own(&entry.parameters, false),
            children: holder.children,
            file,
        }));
    }
    let Some(template) = find_template_or_why(all_nodes, &reference, walk)? else {
        return Ok(None);
    };
    let template = as_a_template(template, &reference, all_nodes, walk);
    Ok(Some(Stacked {
        parameters: own(&template.parameters, true),
        children: template.children,
        file,
    }))
}

/// A template with each of `stack` merged onto it in turn, as an instance's own block is merged:
/// a named element finds the field of its name and gives it its value and the parameters it
/// states, and one that matches nothing is added. What comes out is one template, and an
/// instance of it tells what it inherited from what it wrote exactly as with any other: nothing
/// the stack gave is the instance's own, so none of it is written back with the instance.
///
/// A reference that cannot be had is said in `errors`, and the rest are still applied.
pub(crate) fn with_stacked(
    template: &OverseerNode,
    stack: &[String],
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> StackedTemplate {
    fn as_read_nowhere(node: &mut OverseerNode) {
        node.source_snapshot = None;
        node.set_source_id(None);
        node.set_source_fingerprint(None);
        node.leading_blank_lines = 0;
        node.param_order.clear();
        node.authored_dash = false;
        node.set_child_original_index(None);
        for child in node.children.iter_mut() {
            as_read_nowhere(child);
        }
    }
    fn as_given(children: &mut [OverseerNode]) {
        for (position, child) in children.iter_mut().enumerate() {
            for mark in [
                marks::WRITTEN_AT,
                marks::WRITTEN_UP,
                marks::EXPLICIT_CHILD_OVERRIDE,
            ] {
                child.parameters.remove(mark);
            }
            child.set_child_original_index(Some(position));
            as_given(&mut child.children);
        }
    }
    let mut made = StackedTemplate {
        template: template.clone(),
        errors: Vec::new(),
        files: Vec::new(),
    };
    for reference in stack {
        let stacked = match what_is_stacked(reference, all_nodes, walk) {
            Ok(Some(stacked)) => stacked,
            Ok(None) => {
                made.errors.push(format!("no '{}' to stack", reference));
                continue;
            }
            Err(why) => {
                // The file is kept all the same: one missing now is read once it is there.
                if let Ok(through) = through_a_mount(all_nodes, reference) {
                    if let Some(file) = crate::bases::reference(&through).file {
                        made.files.push(crate::bases::path_of(&file));
                    }
                }
                made.errors.push(why);
                continue;
            }
        };
        if let Some(file) = stacked.file {
            if !made.files.contains(&file) {
                made.files.push(file);
            }
        }
        for (key, value) in stacked.parameters {
            made.template.parameters.insert(key, value);
        }
        let mut children = stacked.children;
        // Merged without where they were read from: the fields stay the template's, text and
        // all, and only what they hold changes.
        for child in children.iter_mut() {
            as_read_nowhere(child);
        }
        merge_node(&mut made.template, &children, all_nodes);
    }
    as_given(&mut made.template.children);
    made
}

/// What is stacked on the list's template for one entry, `- <Catalog/[apple]> { }`, as written.
pub(crate) fn stack_of_entry(entry: &OverseerNode) -> Option<Vec<String>> {
    match entry.parameters.get(crate::bases::STACKED) {
        Some(OverseerValue::Template(stack)) | Some(OverseerValue::String(stack)) => {
            Some(crate::bases::references(stack)).filter(|stack| !stack.is_empty())
        }
        _ => None,
    }
}

/// Says on a node made from a stack what could not be had of it, and which files it was read
/// from - for `bases::held`, which works the document out again when one of them changes.
pub(crate) fn note_the_stack(node: &mut OverseerNode, errors: &[String], files: &[String]) {
    if !errors.is_empty() {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(errors.join("; ")),
        );
    }
    if files.is_empty() {
        return;
    }
    let mut from: Vec<String> = match node.parameters.get(crate::bases::FROM) {
        Some(OverseerValue::String(from)) => from.lines().map(str::to_string).collect(),
        _ => Vec::new(),
    };
    for file in files {
        if !from.contains(file) {
            from.push(file.clone());
        }
    }
    node.parameters.insert(
        crate::bases::FROM.to_string(),
        OverseerValue::String(from.join("\n")),
    );
}

/// Resolves templates for a single node and its children: a list's entries, a grid's or a
/// calendar's cells, the node itself when it is an instance of a template, and then everything
/// under it.
/// Returns true if any progress was made in this pass, and adds to `Walk::missed` the name of each
/// template it was asked for and could not find.
pub(super) fn resolve_node_templates(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> bool {
    let mut local_progress = false;

    // Out of view: neither this nor anything under it is instantiated. Returning before the
    // recursion is what makes the saving real - a day left out holds its own list of meals.
    if not_worked_out(node) {
        return false;
    }

    debug_resolver!(
        "[RESOLVER] Resolving node: {} (type: {})",
        node.name,
        node.node_type
    );

    let entries_of = match node.parameters.get("entry") {
        Some(OverseerValue::Template(path)) => Some(crate::bases::short(path)),
        _ => None,
    };
    if let Some(why) = entries_of.as_deref().and_then(|key| endless(node, key, walk)) {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        return false;
    }

    if node.node_type == "list" && make_list_entries(node, all_nodes, walk) {
        local_progress = true;
    }
    if matches!(node.node_type.as_str(), "grid" | "array") && make_grid_cells(node, all_nodes, walk) {
        local_progress = true;
    }
    if node.node_type == "calendar" && make_calendar_cells(node, all_nodes, walk) {
        local_progress = true;
    }
    let mut brought_in = None;
    let instantiating = make_instance(node, all_nodes, walk, &mut brought_in);
    if instantiating.is_some() {
        local_progress = true;
    }

    // Recursively process children. One made in an earlier pass is an instance still, or what was
    // refused inside it then, for holding another of the same, would be made in this one, out of the
    // template as it has grown since - and more of them in each pass after.
    let instantiating = instantiating.or_else(|| match node.parameters.get(marks::TEMPLATE_ORIGIN) {
        Some(OverseerValue::Template(path)) if node.template().is_none() => Some(crate::bases::short(path)),
        _ => None,
    });
    let above = (walk.instantiating.len(), walk.brought_in.len());
    walk.instantiating.extend(instantiating);
    walk.brought_in.extend(brought_in);
    let _further_in = room::further_in();
    let cells = node.node_type != "list" && node.parameters.contains_key(marks::TEMPLATE_NODE);
    for child in node.children.iter_mut() {
        // Inside an entry the document wrote, what its template holds begins afresh.
        let outer = entries_of.as_ref().map(|key| {
            let mut making = Vec::new();
            if cells || is_a_given_entry(child) {
                making = walk.making_entries.clone();
            }
            making.push(key.clone());
            std::mem::replace(&mut walk.making_entries, making)
        });
        if walk.stepping_into(child, |walk, child| {
            crate::deep::with_room(|| resolve_node_templates(child, all_nodes, walk))
        }) {
            local_progress = true;
        }
        if let Some(outer) = outer {
            walk.making_entries = outer;
        }
    }
    walk.instantiating.truncate(above.0);
    walk.brought_in.truncate(above.1);

    debug_resolver!(
        "[RESOLVER] Finished resolving node: {} (final type: {}) - progress: {}",
        node.name,
        node.node_type,
        local_progress
    );
    local_progress
}

/// Why a list, a grid or a calendar a template gave can make no entries of `template`: it stands in
/// one, with nothing the document wrote between the two, so each would hold another without end. A
/// list that gives no entries of its own has none until the document writes one.
fn endless(node: &OverseerNode, template: &str, walk: &Walk) -> Option<String> {
    let makes_its_own = match node.node_type.as_str() {
        "list" => node.children.iter().any(|entry| entry.node_type == "-" && is_a_given_entry(entry)),
        "grid" | "array" | "calendar" => node.parameters.contains_key(marks::TEMPLATE_NODE),
        _ => false,
    };
    let inside_one = || walk.making_entries.iter().any(|key| key == template);
    (makes_its_own && inside_one()).then(|| {
        format!(
            "'{}' holds {} '{}', which makes one '{}' inside another without end",
            crate::bases::reference(template).name,
            node.node_type,
            node.name,
            crate::bases::reference(template).name
        )
    })
}

/// Makes the entries of a list from its `entry=`, a template or a field type, and says whether
/// any of them changed.
fn make_list_entries(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> bool {
    // Before anything is made from the template, so an entry kept in a part is made as one
    // written in the document is - see `parts`. A list with a window reads only as much as
    // that needs, and one a template gave is windowed here - see `window_the_list`. Not in a
    // template being made ready to copy, which is at no address of the document.
    let address = walk.address();
    let windowed = window_of(node).is_some();
    if windowed && !walk.in_a_template() {
        if !WINDOWED.with(|w| w.borrow().contains(&address)) {
            let trail: Vec<String> = address.split('/').map(str::to_string).collect();
            window_the_list(node, all_nodes, &trail);
        }
    } else {
        crate::parts::bring_in(node, &address, None, &[]);
    }
    // A list asked to draw as a table needs its column set worked out before anything else,
    // while the template is in reach. Done first so that nothing here is holding a borrow on
    // the parameters being written to.
    let wants_a_table = matches!(
        node.parameters.get("view"),
        Some(OverseerValue::String(view)) if view == "table"
    );
    if wants_a_table {
        let template_path = match node.parameters.get("entry") {
            Some(OverseerValue::Template(path)) => Some(path.clone()),
            _ => None,
        };
        if let Some(path) = template_path {
            if let Some(template_node) = find_template_or_why(all_nodes, &path, walk).ok().flatten() {
                let template_node = as_a_template(template_node, &path, all_nodes, walk);
                let columns = table_columns(&template_node);
                node.parameters
                    .insert(marks::COLUMNS.to_string(), OverseerValue::String(columns));
            }
        }
    }

    match node.parameters.get("entry").cloned() {
        Some(OverseerValue::Template(template_path)) => {
            make_entries_from_template(node, &template_path, all_nodes, walk)
        }
        Some(OverseerValue::String(type_name)) => make_entries_of_type(node, &type_name),
        _ => false,
    }
}

/// Makes each entry of a list from the list's template, `<../Task>`, `<Task>` or `<base.os/Task>`
/// for one of another file, and says whether any of them changed. A template that is not there
/// yet is named in `Walk::missed`, to be tried again on the next pass.
fn make_entries_from_template(
    node: &mut OverseerNode,
    template_path: &str,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> bool {
    let reference = crate::bases::reference(template_path);
    let found = find_template_or_why(all_nodes, template_path, walk);
    if let Err(why) = &found {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(why.clone()),
        );
    }
    let found = found
        .ok()
        .flatten()
        .map(|template_node| as_a_template(template_node, template_path, all_nodes, walk));
    let Some(template_node) = found else {
        // One in another file is there or not whatever this document comes to hold.
        if reference.file.is_none() {
            walk.missed.push(reference.name.clone());
        }
        return false;
    };
    // What the parts it has not read are made from, for their summaries.
    crate::partsums::keep_template(node, &template_node);
    // Asked for all of them before any is made: a list there is no room for is left as written,
    // as one whose template cannot be had is. An entry with a stack is asked for by itself, below.
    let list = format!("list '{}'", node.name);
    let unmade = |item: &&OverseerNode| !not_worked_out(item) && item.node_type == "-";
    let alike = node.children.iter().filter(unmade).filter(|item| stack_of_entry(item).is_none());
    // One written as a value alone is not given the template's children.
    let (values, blocks): (Vec<&OverseerNode>, Vec<&OverseerNode>) =
        alike.partition(|item| item.children.is_empty() && item.parameters.contains_key("value"));
    let (values, blocks) = (values.len(), blocks.len());
    if let Err(why) = room::take(blocks, &template_node, &list).and_then(|()| room::take_nodes(values, &list)) {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        return false;
    }
    let mut no_room = None;
    let style = style_of(node);
    let mut progress = false;
    let mut resolved_children = Vec::with_capacity(node.children.len());
    // The template's copy is made once for all the entries when there are two or more to make,
    // and only once one needs it: a list of one entry or none gains nothing from sharing.
    let to_make = node
        .children
        .iter()
        .filter(|item| !not_worked_out(item) && item.node_type == "-")
        .take(2)
        .count();
    let mut shared_copy: Option<Vec<OverseerNode>> = None;
    for (idx, list_item) in node.children.iter().enumerate() {
        // Out of view: kept exactly as it was written, with no template copied onto it and
        // nothing under it touched. This is where the window earns most of what it saves - the
        // guard in `resolve_node_templates` only stops the walk from *descending* into such an
        // entry, and a list instantiates its own children here rather than by walking into them.
        if not_worked_out(list_item) || list_item.node_type != "-" {
            resolved_children.push(list_item.clone());
            continue;
        }
        // An entry with more stacked on the list's template is made from the two together - see
        // `with_stacked`.
        let stacked = stack_of_entry(list_item)
            .map(|stack| with_stacked(&template_node, &stack, all_nodes, walk));
        let template = stacked.as_ref().map_or(&template_node, |stacked| &stacked.template);
        if stacked.is_some() {
            if let Err(why) = room::take(1, template, &list) {
                no_room = Some(why);
                resolved_children.push(list_item.clone());
                continue;
            }
        }
        let copy = if stacked.is_none() && to_make > 1 {
            Some(shared_copy.get_or_insert_with(|| template_copy(&template_node)).as_slice())
        } else {
            None
        };
        let mut made = OverseerNode {
            name: entry_name(list_item, &template.name, idx),
            ..Default::default()
        };
        if !list_item.children.is_empty() {
            made.parameters = list_item.parameters.clone();
            instantiate(&mut made, template, Made::Entry(&style), copy);
            if write_entry_block(&mut made, list_item, all_nodes, walk) {
                progress = true;
            }
        } else if let Some(value) = list_item.parameters.get("value") {
            made.parameters.insert("value".to_string(), value.clone());
            instantiate(&mut made, template, Made::Value(&style), copy);
            keep_its_own_text(&mut made, list_item);
        } else {
            instantiate(&mut made, template, Made::Entry(&style), copy);
            keep_its_own_text(&mut made, list_item);
        }
        // The template's entry still, though it wrote nothing: no document's to write or to change.
        if is_a_given_entry(list_item) {
            made.parameters.insert(super::GIVEN_ENTRY.to_string(), OverseerValue::Boolean(true));
        }
        infer_dash_types_from_template(&mut made, template);
        if let Some(stacked) = &stacked {
            note_the_stack(&mut made, &stacked.errors, &stacked.files);
            if let Some(stack) = list_item.parameters.get(crate::bases::STACKED) {
                made.parameters
                    .insert(crate::bases::STACKED.to_string(), stack.clone());
            }
        }
        resolved_children.push(made);
    }
    if let Some(why) = no_room {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
    }
    // Only claim progress if this actually changed something. Rebuilding a templated list
    // produces the same children once it has settled, and reporting that as progress meant the
    // enclosing loop could never converge - every document containing a templated list ran the
    // full ten passes, every time it was resolved.
    if node.children != resolved_children {
        node.children = resolved_children;
        progress = true;
    }
    progress
}

/// Gives `made` the entry's own text, rather than its template's: what it wrote is given back from
/// it, as an instance's is - see `file_ops::rewrite_written` - and what stands beside it is found
/// by where it was read. An entry that wrote nothing, `- { }`, was read somewhere too.
fn keep_its_own_text(made: &mut OverseerNode, list_item: &OverseerNode) {
    if let Some(snap) = list_item
        .source_snapshot
        .as_ref()
        .filter(|snap| matches!(snap.origin, crate::types::SnapshotOrigin::Parsed))
    {
        made.source_snapshot = Some(snap.clone());
        made.set_source_fingerprint(list_item.source_fingerprint());
        made.source_key = list_item.source_key;
    }
}

/// Merges what an entry wrote in its block, `- { ... }`, into `made`, its copy of the template,
/// and says whether an instance inside it was made on the way.
fn write_entry_block(
    made: &mut OverseerNode,
    list_item: &OverseerNode,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
) -> bool {
    // Placed after the children the entry writes, whose places the parser gave them.
    for (place, child) in made.children.iter_mut().enumerate() {
        child.set_child_original_index(Some(place));
    }
    // The walk is at the list here, and steps into the entry only once every entry is made:
    // stepped into for the instances it expands, and put back as it was.
    let progress = walk.without_moving(|walk| {
        walk.stepping_into(made, |walk, made| expand_unnamed_instances(made, all_nodes, walk))
    });
    merge_node(made, &list_item.children, all_nodes);
    keep_its_own_text(made, list_item);
    for written in list_item.children.iter() {
        if let Some(child) = made.children.iter_mut().find(|c| c.name == written.name) {
            propagate_override_metadata(written, child);
        }
    }
    progress
}

/// Carries what an entry's block wrote onto the field it was merged into, down through its
/// children: that its value was written there, and where.
fn propagate_override_metadata(src: &OverseerNode, dst: &mut OverseerNode) {
    // If source was dash-authored and has a simple value override, mark destination
    if src.authored_dash && src.parameters.contains_key("value") {
        dst.authored_dash = true;
    }
    if src.parameters.contains_key("value") {
        // Remove template value marker so serializer treats it as explicit
        dst.parameters.remove(marks::TEMPLATE_VALUE);
        dst.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
    }
    if let Some(idx) = src.child_original_index() {
        dst.set_child_original_index(Some(idx));
    }
    for child_src in &src.children {
        if let Some(child_dst) = dst.children.iter_mut().find(|c| c.name == child_src.name) {
            propagate_override_metadata(child_src, child_dst);
        }
    }
}

/// Gives each entry of a list of a field type, `entry=string`, that type, and says whether any
/// of them changed.
fn make_entries_of_type(node: &mut OverseerNode, type_name: &str) -> bool {
    let style = style_of(node);
    let mut resolved_children = Vec::with_capacity(node.children.len());
    for (idx, list_item) in node.children.iter().enumerate() {
        let value = match list_item.parameters.get("value") {
            Some(value) if !not_worked_out(list_item) => value,
            _ => {
                resolved_children.push(list_item.clone());
                continue;
            }
        };
        // The entry as it was read, given the list's type - not a new node in its place. A new
        // one had no source to be written back from, so the list could not be replayed as
        // written and every entry came out at the list's own depth, and the gap after the list
        // went. It never showed while the parser dropped these values, because an entry with no
        // value was kept as it was.
        let mut resolved_item = list_item.clone();
        resolved_item.node_type = crate::types::Name::new(type_name);
        resolved_item.parameters.insert("value".to_string(), value.clone());
        // Named the way `append` names the ones it adds, rather than every entry answering to
        // `-`: an address has to tell them apart.
        resolved_item.name = entry_name(list_item, type_name, idx);
        if list_item.source_snapshot.is_none() {
            resolved_item.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
        }
        resolved_children.push(resolved_item);
    }
    if node.children != resolved_children {
        node.children = resolved_children;
        return true;
    }
    false
}

/// What an entry of a list is called: the name it was given, else `<Template>__n` by its place,
/// counted from 1 - the name `append` gives the ones it adds.
fn entry_name(entry: &OverseerNode, template: &str, place: usize) -> crate::types::Name {
    if entry.name.is_empty() || entry.name == "-" {
        format!("{}__{}", template, place + 1).into()
    } else {
        entry.name.clone()
    }
}

/// The indent and the newline a node was written with, for what is made under it with no text
/// of its own.
type Style = (Option<String>, Option<String>);

pub(super) fn style_of(node: &OverseerNode) -> Style {
    node.source_snapshot
        .as_ref()
        .map(|snap| (snap.indent_unit().map(str::to_string), snap.newline().map(str::to_string)))
        .unwrap_or((None, None))
}

/// What `instantiate` makes.
#[derive(Clone, Copy)]
enum Made<'a> {
    /// A list entry written with a block, `- { ... }` or `- { }`. It is made new: it takes its
    /// template's source snapshot, or one in the list's style when the template has none.
    Entry(&'a Style),
    /// A list entry written as a value alone, `- "a"`, made new as an entry is. It is given
    /// neither the template's children nor the marks of what the template gave: the writer
    /// writes an entry as its value alone only while nothing says it was made from a template.
    Value(&'a Style),
    /// An instance, `<Card> one { ... }`. It keeps the source snapshot it was read with, and each
    /// child of the template that has none is given one in the instance's style.
    Instance,
}

/// Makes `made` a copy of `template` with what it wrote over it: the one step behind every list
/// entry and every instance made from a template. `made` comes with its name and the parameters
/// it wrote. It leaves with the template's name as its type, the template's parameters under its
/// own, each the template gave marked `_template_<key>`, and copies of the template's children
/// marked as the template's - so the writer leaves out whatever was not written. The children
/// it wrote are the caller's to merge in.
///
/// `copy` is the template's children as `template_copy` makes them, when the caller makes many
/// nodes from the same template and has made it once for all of them.
fn instantiate(made: &mut OverseerNode, template: &OverseerNode, kind: Made, copy: Option<&[OverseerNode]>) {
    let marked = !matches!(kind, Made::Value(_));
    made.node_type = crate::types::Name::new(&template.name);
    let written = std::mem::take(&mut made.parameters);
    let mut parameters = crate::types::Params::new();
    for (key, value) in &template.parameters {
        // What laying the template out put on it is laying out's to work out for the made node,
        // where it sits. Copied, a template laid out before the node was made - one a step of a
        // calendar makes a day's meals from, or the second working out of an open - left its own
        // layout on the node as the template's, where one made before layout has none.
        if is_layout_mark(key) {
            continue;
        }
        parameters.insert(key.clone(), value.clone());
        // After the parameter, so the mark is a bit beside it rather than a copy of its value.
        if marked {
            parameters.insert(marks::template_of(key), value.clone());
        }
    }
    for (key, value) in &written {
        // Nor what laying it out as written put on it: an entry of a day kept as written, or of a
        // list a square sets aside, is laid out as a dash, a field with a label beside it.
        if is_layout_mark(key) {
            continue;
        }
        parameters.remove(&marks::template_of(key));
        parameters.insert(key.clone(), value.clone());
    }
    // What the template was, a div say, so it is drawn and read as one.
    parameters.insert(
        marks::ORIGINAL_TYPE.to_string(),
        OverseerValue::String(template.node_type.to_string()),
    );
    if marked {
        parameters.insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
        made.children = match copy {
            Some(copy) => copy.to_vec(),
            None => {
                let mut children = template.children.clone();
                for child in children.iter_mut() {
                    mark_as_template_copy(child);
                }
                children
            }
        };
    }
    made.parameters = parameters;
    if let Made::Entry(style) | Made::Value(style) = kind {
        made.is_hierarchy_transparent = template.is_hierarchy_transparent;
        made.adopt_template_snapshot(template);
        if made.source_snapshot.is_none() {
            made.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
            // The children are marked as the template's before they come here, so the snapshots
            // just made for them are made the template's too, as marking them after did.
            for child in made.children.iter_mut() {
                snapshots_as_template_clones(child);
            }
        }
    }
    if let Made::Instance = kind {
        let style = style_of(made);
        for child in made.children.iter_mut().filter(|c| c.source_snapshot.is_none()) {
            child.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
        }
    }
}

/// The template's children as each node made from it holds them: copies marked as the template's,
/// with their parameters shared - see `Params::share` - so that every node made from this copy
/// shares them rather than holding them over again. Made once for a list's entries, which are
/// thousands of copies of the same few dozen nodes in a large catalogue.
fn template_copy(template: &OverseerNode) -> Vec<OverseerNode> {
    fn share(node: &mut OverseerNode) {
        node.parameters.share();
        for child in node.children.iter_mut() {
            share(child);
        }
    }
    let mut children = template.children.clone();
    for child in children.iter_mut() {
        mark_as_template_copy(child);
        share(child);
    }
    children
}

/// What `mark_template_child_recursive` does to the snapshots of a node and of everything under it.
fn snapshots_as_template_clones(node: &mut OverseerNode) {
    if let Some(existing_snapshot) = node.source_snapshot.clone() {
        let fingerprint = existing_snapshot.fingerprint;
        node.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing_snapshot));
        node.set_source_fingerprint(Some(fingerprint));
    }
    for child in node.children.iter_mut() {
        snapshots_as_template_clones(child);
    }
}

/// Marks a fresh copy of what a template holds as the template's, and clears the marks of an
/// override it carried from the template: only what the copy's own instance writes sets them.
pub(crate) fn mark_as_template_copy(node: &mut OverseerNode) {
    mark_template_child_recursive(node);
    node.parameters.remove(marks::EXPLICIT_CHILD_OVERRIDE);
}

/// Makes `node` from its template when it is an instance of one, `<Colorful> Instance { ... }`:
/// a copy of the template with the instance's own block merged onto it. Gives the template's key
/// when it was made, for the walk into its children.
fn make_instance(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    walk: &mut Walk,
    brought_in: &mut Option<BroughtIn>,
) -> Option<String> {
    let template_path = node.template()?.to_string();
    let template_path = &template_path;
    let reference = crate::bases::reference(template_path);
    let template_name = reference.name.as_str();
    let key = crate::bases::short(template_path);
    // An instance the template's own text holds, of a template already being copied above it,
    // would be copied again inside every copy, without end. One the document wrote is finite
    // however deep it goes, so only the first kind is refused.
    let copied_from_template_text = node.parameters.contains_key(marks::TEMPLATE_NODE);
    let found = if copied_from_template_text
        && walk.instantiating.contains(&key)
    {
        Err(format!("'{}' holds an instance of itself", template_name))
    } else {
        find_template_or_why(all_nodes, template_path, walk)
    };
    if let Err(why) = &found {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(why.clone()),
        );
    }
    let found = found
        .ok()
        .flatten()
        .map(|template_node| as_a_template(template_node, template_path, all_nodes, walk));
    // `<Card, Fancy>`: what follows the first is stacked on it - see `with_stacked`.
    let (_, stack) = crate::bases::first_and_stacked(template_path);
    let mut stack_errors = Vec::new();
    let mut stack_files = Vec::new();
    let found = found.map(|template_node| {
        if stack.is_empty() {
            return template_node;
        }
        let made = with_stacked(&template_node, &stack, all_nodes, walk);
        stack_errors = made.errors;
        stack_files = made.files;
        made.template
    });
    let what = format!("an instance of '{}'", template_name);
    let found = found.and_then(|template_node| match room::take(1, &template_node, &what) {
        Ok(()) => Some(template_node),
        Err(why) => {
            node.parameters
                .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
            None
        }
    });
    let instantiating = found.as_ref().map(|_| key);
    if let Some(template_node) = found {
        let instance_children = std::mem::take(&mut node.children);
        instantiate(node, &template_node, Made::Instance, None);
        // Preserve the original template path for serialization (<T> I { ... })
        node.parameters.insert(
            marks::TEMPLATE_ORIGIN.to_string(),
            OverseerValue::Template(template_path.clone()),
        );
        if !instance_children.is_empty() {
            // Taken from the children in their order: this list is stored on the node and read
            // back by the serializer, so an order that varied between runs (as a HashMap's keys
            // once did here) would make resolving the same document twice produce two different
            // results.
            let override_names: Vec<String> =
                instance_children.iter().map(|o| o.name.to_string()).collect();
            // Record explicit override names on the instance for serializer to consult
            node.parameters.insert(
                marks::EXPLICIT_OVERRIDES.to_string(),
                OverseerValue::String(override_names.join(",")),
            );
            // Under the instance's own key, as the walk into its children will be.
            let above = walk.instantiating.len();
            walk.instantiating.extend(instantiating.clone());
            // Progress is claimed whatever this expands, as the instance itself is made. The walk
            // is put back as it was afterwards, as `write_entry_block` does: what the expansion
            // stepped into it met at this level, and the walk into the children that follows met
            // each of them a second time, as `Days#1` - a calendar in an unnamed card of a base
            // worked its range out at an address that is not there.
            walk.without_moving(|walk| expand_unnamed_instances(node, all_nodes, walk));
            walk.instantiating.truncate(above);
            merge_node(node, &instance_children, all_nodes);
            if let Some(file) = &reference.file {
                let file = crate::bases::path_of(file);
                *brought_in = overridden_templates(node, &template_node, &instance_children, &file);
            }
        }

        infer_dash_types_from_template(node, &template_node);

        // Important: clear template reference so this instance isn't reprocessed in subsequent
        // passes. Without this, later passes would treat inherited template children as explicit
        // overrides.
        node.set_template(None);
    } else if reference.file.is_none() && node.parameters.get(crate::bases::ERROR).is_none() {
        walk.missed.push(template_name.to_string());
    }
    // Whether the copy was made or not: a base missing now is to be read again once it is there.
    if let Some(file) = &reference.file {
        node.parameters.insert(
            crate::bases::FROM.to_string(),
            OverseerValue::String(crate::bases::path_of(file)),
        );
    }
    note_the_stack(node, &stack_errors, &stack_files);
    instantiating
}

/// Whether a mount is anywhere in this node - read only when the whole document is worked out.
pub(super) fn holds_mount(node: &OverseerNode) -> bool {
    node.node_type == "mount" || node.children.iter().any(holds_mount)
}

/// Recursively infer '-' typed override children using the corresponding template node structure.
fn infer_dash_types_from_template(instance: &mut OverseerNode, template: &OverseerNode) {
    // For each child in instance, find matching template child by name
    for child in instance.children.iter_mut() {
        if let Some(t_child) = template.children.iter().find(|t| t.name == child.name) {
            if child.node_type == "-" {
                debug_resolver!(
                    "[RESOLVER]     Resolving '-' type for {}: {} -> {}",
                    child.name,
                    child.node_type,
                    t_child.node_type
                );
                child.parameters.insert(
                    marks::ORIGINAL_TYPE.to_string(),
                    OverseerValue::String(child.node_type.to_string()),
                );
                child.node_type = t_child.node_type.clone();
            }
            // Recurse for grandchildren
            if !child.children.is_empty() {
                infer_dash_types_from_template(child, t_child);
            }
        }
    }
}
