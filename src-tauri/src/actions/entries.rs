//! The entries of a list: found by key, made from the list's template, added and removed.

use crate::marks;
use crate::formula_evaluator::FormulaEvaluator;
use crate::types::{NodeSourceSnapshot, OverseerError, OverseerNode, OverseerValue};
use super::{ActionExecutor, MOUNT_FILE};
use super::pressing::Written;
use super::report::{Shape, note_acted, note_emptied, note_shape};
use super::values::{
    as_text, as_the_field_holds, converted, is_a_field, is_the_viewers, shown_value,
};

/// Refuses an entry the template gave - see `resolver::GIVEN_ENTRY`. It is the template's, so
/// nothing done in the instance takes it out, moves it or writes into it.
pub(super) fn refuse_a_given_entry(entry: &OverseerNode, doing: &str) -> Result<(), OverseerError> {
    if crate::resolver::is_a_given_entry(entry) {
        return Err(OverseerError::ValidationError(format!(
            "{} is an entry the template gives, so it cannot {} here; change it in the template",
            entry.name, doing
        )));
    }
    Ok(())
}

/// Refuses a write to anything inside an entry the template gave, unless the write is the
/// viewer's, which is never written to the file anyway.
pub(super) fn refuse_writing_into_a_given_entry(nodes: &[OverseerNode], indices: &[usize]) -> Result<(), OverseerError> {
    let mut level = nodes;
    let mut inside = None;
    for &index in indices {
        let Some(node) = level.get(index) else { break };
        if crate::resolver::is_a_given_entry(node) {
            inside = Some(node);
        }
        level = &node.children;
    }
    match inside {
        Some(entry) if !is_the_viewers(nodes, indices) => refuse_a_given_entry(entry, "be written to"),
        _ => Ok(()),
    }
}

/// Where a new entry goes when the list already has some.
///
/// A keyed history is read in whatever order `sort-by` says and written at either end, so which
/// end is a choice the document makes rather than something to assume. A view that materialises
/// its key says which through `phantom-materialize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhereItGoes {
    First,
    Last,
}

impl WhereItGoes {
    /// Read from what was said, however it was said it.
    ///
    /// `first` and `prepend` mean the front; anything else, including nothing at all, means the
    /// back - which is what a list did before it could be asked. The page passes on what
    /// `phantom-materialize` says, so `prepend-on-edit` arrives here as `prepend`.
    pub fn from_said(said: Option<&str>) -> Self {
        match said.map(|s| s.trim().to_lowercase()) {
            Some(word) if word == "first" || word == "prepend" || word == "prepend-on-edit" => {
                WhereItGoes::First
            }
            _ => WhereItGoes::Last,
        }
    }
}

impl ActionExecutor {
    /// The template an entry of the list at `indices` is made from.
    ///
    /// A list a mount brought in was written with its own file's templates, and the host has
    /// none of them, so appending to it failed for want of one. Looked for there first, because
    /// that is the template the entry will be written back against - see `mounts_written`.
    ///
    /// A template itself made from another, `<Label> Tag { ... }`, is found as only what it
    /// writes when it lives in a file the document is made from, which is read without being
    /// worked out. It is worked out here, as the resolver works it out for the entries it draws -
    /// see `resolver::as_a_template` - or a copy into it found none of the fields it inherits, and
    /// a list kept by one of them refused the entry for having no key.
    pub(crate) fn template_for(document: &[OverseerNode], indices: &[usize], name: &str) -> Option<OverseerNode> {
        Self::template_and_why_not(document, indices, name).map(|(template, _)| template)
    }

    /// As `template_for`, for making an entry: refused when the template is not there, or is a
    /// node nothing can be made from - see `bases::why_no_template`.
    fn template_to_make_from(
        document: &[OverseerNode],
        indices: &[usize],
        name: &str,
    ) -> Result<OverseerNode, OverseerError> {
        match Self::template_and_why_not(document, indices, name) {
            Some((template, None)) => Ok(template),
            Some((_, Some(why))) => Err(OverseerError::ValidationError(why)),
            None => Err(OverseerError::ValidationError(format!("Template not found: {}", name))),
        }
    }

    /// The template `template_for` finds, and why nothing can be made from it, if so.
    fn template_and_why_not(
        document: &[OverseerNode],
        indices: &[usize],
        name: &str,
    ) -> Option<(OverseerNode, Option<String>)> {
        let mut level: &[OverseerNode] = document;
        let mut mounted_from = None;
        let mut overridden = None;
        for &at in indices {
            let Some(node) = level.get(at) else { break };
            if node.node_type == "mount" {
                if let Some(OverseerValue::String(file)) = node.parameters.get(MOUNT_FILE) {
                    mounted_from = Some(file.clone());
                    overridden = None;
                }
            }
            // The innermost instance of another file's node that wrote onto the template, as the
            // resolver made the list's entries from - see `resolver::BroughtIn`.
            if let Some(found) = crate::resolver::overridden_in(node, name) {
                overridden = Some(found);
            }
            level = &node.children;
        }
        let worked_out = |found: OverseerNode, within: &[OverseerNode]| {
            let why_not = crate::bases::why_no_template(within, name, &found);
            (crate::resolver::as_a_template(found, name, within, &mut Vec::new()), why_not)
        };
        if let Some(found) = overridden {
            return Some(worked_out(found, document));
        }
        mounted_from
            .and_then(|file| Self::load_mounted_document(&file).ok())
            .and_then(|theirs| crate::bases::find(&theirs, name).map(|found| worked_out(found, &theirs)))
            .or_else(|| crate::bases::find(document, name).map(|found| worked_out(found, document)))
    }

    pub(super) fn clone_from_template(template: &OverseerNode) -> OverseerNode {
        // Start parameters with template defaults and add _template_ markers so serializer can skip them
        let mut params = template.parameters.clone();
        // Preserve original container type if present on the template (e.g., an instance carries _original_type="div").
        // Fallback to template.node_type when no explicit original type is recorded.
        let orig_ty = match template.parameters.get(marks::ORIGINAL_TYPE) {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => template.node_type.to_string(),
        };
        params.insert(marks::ORIGINAL_TYPE.to_string(), OverseerValue::String(orig_ty));
        // Mark that this node originates from a template so serializer can suppress inherited children
        params.insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
        // Every parameter of its own is the template's, so the writer leaves it out.
        params.mark_given(|k| !k.starts_with('_'));

        // Clone children and mark entire subtree as template-derived so we don't save inherited fields
        let mut children = template.children.clone();
        for ch in children.iter_mut() {
            Self::mark_template_child_recursive_action(ch);
            Self::clear_computed_recursive(ch);
            Self::forget_where_the_template_came_from(ch);
        }

        // Preserve the instantiated type semantics: if this template node represents an instance of a component
        // (node_type == template.name) and carries _original_type indicating the container kind (e.g., div),
        // keep node_type equal to the component name (like list/template instantiation does) so fields are found
        // by name, but also record _original_type for layout/rendering. This mirrors resolver behavior for instances.
        let mut node = OverseerNode {
            name: template.name.clone(),
            node_type: crate::types::Name::new(&template.name),
            parameters: params,
            children,
            is_hierarchy_transparent: template.is_hierarchy_transparent,
            ..Default::default()
        };
        // Also clear computed params at the root clone
        Self::clear_computed_recursive(&mut node);
        node.adopt_template_snapshot(template);
        // The entry itself was never written, whatever its fields were given by the template. With
        // the template's fingerprint it read to the writer as text already in the file and
        // unchanged since, and an entry that said nothing of its own was never written at all.
        node.set_source_fingerprint(None);
        if node.source_snapshot.is_none() {
            let (indent_unit, newline) = template
                .source_snapshot
                .as_ref()
                .map(|snap| (snap.indent_unit().map(str::to_string), snap.newline().map(str::to_string)))
                .unwrap_or((None, None));
            node.synthesize_snapshot_with_style_recursive(indent_unit, newline);
        }
        node
    }

    /// Make an entry cloned from a template that is a field one that says its value, `- "z"`.
    ///
    /// It is left with the marks such an entry has when it is read - see `Made::Value` in the
    /// resolver - and so with none that says its parameters are the template's: by those the writer
    /// takes an entry for one written as a block of what differs, where a value has no place.
    fn hold_as_its_value(entry: &mut OverseerNode, value: OverseerValue) {
        entry.parameters.remove(marks::FROM_TEMPLATE);
        let given: Vec<String> =
            entry.parameters.iter().map(|(key, _)| key.to_string()).filter(|key| !key.starts_with('_')).collect();
        for key in given {
            entry.parameters.remove(&marks::template_of(&key));
        }
        entry.parameters.insert("value".to_string(), value);
    }

    // Mark a node and its subtree as template-derived for serializer filtering
    fn mark_template_child_recursive_action(node: &mut OverseerNode) {
        if let Some(existing_snapshot) = node.source_snapshot.clone() {
            let fingerprint = existing_snapshot.fingerprint;
            node.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing_snapshot));
            node.set_source_fingerprint(Some(fingerprint));
        } else {
            node.set_source_fingerprint(None);
        }
        node.set_source_id(None);
        // What the template's own instances wrote is the template's now, not this clone's.
        node.parameters.remove(marks::WRITTEN_AT);
        node.parameters.remove(marks::WRITTEN_UP);
        node.parameters.remove(crate::file_ops::EDITED_HERE);
        node.parameters
            .insert(marks::TEMPLATE_NODE.to_string(), OverseerValue::Boolean(true));
        node.parameters.mark_given(|k| !k.starts_with('_'));
        // A list's entries are given, as the resolver marks them - see `resolver::GIVEN_ENTRY`.
        let is_a_list = node.node_type == "list";
        for ch in node.children.iter_mut() {
            Self::mark_template_child_recursive_action(ch);
            if is_a_list {
                ch.parameters.insert(
                    crate::resolver::GIVEN_ENTRY.to_string(),
                    OverseerValue::Boolean(true),
                );
            }
        }
    }

    /// The field of an entry with this name, among its own fields and those of the unnamed divs
    /// that lay it out - where `get_field_value` reads it.
    fn field_of_item_mut<'a>(item: &'a mut OverseerNode, field: &str) -> Option<&'a mut OverseerNode> {
        if let Some(at) = item.children.iter().position(|c| c.name == field) {
            return item.children.get_mut(at);
        }
        item.children
            .iter_mut()
            .filter(|c| c.is_hierarchy_transparent && (c.name.is_empty() || c.name == c.node_type))
            .find_map(|c| Self::field_of_item_mut(c, field))
    }

    /// Write one field of an entry, and say so - `how` is `Written::Value` for a press writing
    /// into an entry that is there, `Written::Made` for the key of one being made.
    pub(super) fn set_field_value_on_item(item: &mut OverseerNode, field: &str, value: OverseerValue, how: Written) {
        // A key field the template keeps in an unnamed row is set where it is. Added beside the
        // row instead, the entry held the field twice, and the copy that was written went last.
        if let Some(child) = Self::field_of_item_mut(item, field) {
            child.parameters.insert("value".to_string(), value);
            Self::record_written(child, "value", how);
            // Written as an entry writes its fields, `- name = value`.
            child.authored_dash = true;
        } else {
            // Add simple string field if missing
            let mut new_field = OverseerNode {
                name: field.into(),
                node_type: crate::types::Name::new("string"),
                parameters: {
                    let mut m = crate::types::Params::new();
                    m.insert("value".to_string(), value);
                    m
                },
                authored_dash: true,
                ..Default::default()
            };
            Self::record_written(&mut new_field, "value", Written::Made);
            let (indent_unit, newline) = item
                .source_snapshot
                .as_ref()
                .map(|snap| (snap.indent_unit().map(str::to_string), snap.newline().map(str::to_string)))
                .unwrap_or((None, None));
            new_field.synthesize_snapshot_with_style_recursive(indent_unit, newline);
            item.children.push(new_field);
        }
        // Named on the entry, which is the instance the writer reads the names of, even when
        // the field is in one of its unnamed rows.
        Self::name_written(&mut item.parameters, field);
    }

    // Remove any computed shadow parameters so formulas recompute in the new instance context
    pub(super) fn clear_computed_recursive(node: &mut OverseerNode) {
        let keys: Vec<crate::types::Name> = node
            .parameters
            .keys()
            .filter(|k| k.starts_with(marks::COMPUTED_PREFIX))
            .cloned()
            .collect();
        for k in keys {
            node.parameters.remove(&k);
        }
        // Special-case top-level computed value
        node.parameters.remove(marks::COMPUTED_VALUE);
        for ch in node.children.iter_mut() {
            Self::clear_computed_recursive(ch);
        }
    }

    pub(super) fn value_equals(a: &OverseerValue, b: &OverseerValue) -> bool {
        a == b
    }

    // Compare values with optional key-precision semantics defined on a list node (e.g., "day").
    pub(super) fn value_equals_with_key_precision(
        list_node: &OverseerNode,
        a: &OverseerValue,
        b: &OverseerValue,
    ) -> bool {
        // Support key-precision="day" to treat timestamps/dates on the same calendar day as equal
        let precision =
            crate::spellings::param(&list_node.parameters, "key-precision", &["keyPrecision", "key_precision"]);
        if let Some(OverseerValue::String(p)) = precision {
            if p == "day" {
                fn to_date(v: &OverseerValue) -> Option<chrono::NaiveDate> {
                    match v {
                        OverseerValue::Date(s) => {
                            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
                        }
                        OverseerValue::Timestamp(s) | OverseerValue::String(s) => {
                            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                                Some(dt.with_timezone(&chrono::Utc).date_naive())
                            } else {
                                chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
                            }
                        }
                        _ => None,
                    }
                }
                if let (Some(da), Some(db)) = (to_date(a), to_date(b)) {
                    return da == db;
                }
            }
        }
        Self::value_equals(a, b)
    }

    /// An entry's field, by name, for finding an entry by its key. Looked for among the entry's
    /// own fields and those of the unnamed divs that lay it out, as addresses and
    /// `refuse_a_key_already_held` do: a project's closed record keeps its handle in such a row,
    /// and a `remove` by that handle found nothing and quietly left the record where it was.
    ///
    /// An entry out of a window's view that lacks the field is said to be reached: it holds only
    /// what the file writes of it, and what its template says of the field is still to come.
    pub(super) fn get_field_value<'a>(item: &'a OverseerNode, field: &str) -> Option<&'a OverseerValue> {
        let found = Self::field_value_in(item, field);
        if found.is_none() {
            crate::resolver::note_reached(item);
        }
        found
    }

    fn field_value_in<'a>(item: &'a OverseerNode, field: &str) -> Option<&'a OverseerValue> {
        if let Some(found) = item.children.iter().find(|c| c.name == field) {
            return found.parameters.get("value");
        }
        item.children
            .iter()
            .filter(|c| c.is_hierarchy_transparent && (c.name.is_empty() || c.name == c.node_type))
            .find_map(|c| Self::field_value_in(c, field))
    }

    /// Make sure the list has an entry with this key, and leave it alone if it already does.
    ///
    /// This is what a view onto a key the list lacks means by making its preview real: the entry
    /// appears at that key, with the template's fields, and everything after that is an ordinary
    /// entry being edited.
    ///
    /// Finished the same way an appended or prepended entry is - the list's own entry style, and
    /// the mark that says the entry is new. That mark is what `freeze=true` acts on, so without
    /// it a day created this way silently kept reading a standing figure that a day created any
    /// other way had written into it.
    pub(super) fn ensure_in_list(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        list_path: &str,
        template_name: &str,
        key_field: &str,
        key_value: OverseerValue,
        goes: WhereItGoes,
    ) -> Result<String, OverseerError> {
        let (indices, effective_key_field) =
            Self::keyed_list_at(nodes, owner_path, list_path, key_field, "ensure_in_list")?;
        // Named before the entry is made, as the graph names the list - see `Shape`.
        let list_address = Self::build_disambiguated_path(nodes, &indices).join("/");

        // Everything the entry is made from, read before anything is written - the way `append`
        // makes one, see `put_entry_in`, and for the same reason: a copy of the whole document
        // taken to read the template from while the list was held open was over twenty
        // milliseconds of making the first entry of a day.
        let mut lists_to_copy = Vec::new();
        let new_item = {
            let document: &Vec<OverseerNode> = nodes;
            let list_node = Self::get_node_ref_by_indices(document, &indices)
                .ok_or_else(|| Self::not_found("List", list_path))?;

            // Already there: nothing to make, and the caller is told which one it is. Saying so
            // rather than just "done" is what lets one instruction mean "make sure of this entry
            // and then write into it" - the same sentence whether the entry was a preview a moment
            // ago or has been in the file for a month.
            if let Some(found) = list_node.children.iter().find(|it| {
                Self::get_field_value(it, &effective_key_field).is_some_and(|v| {
                    Self::value_equals_with_key_precision(list_node, v, &key_value)
                })
            }) {
                return Ok(found.name.to_string());
            }
            refuse_writing_into_a_given_entry(document, &indices)?;

            // Find template by name (accept both "Record" and "<Record>" forms)
            let tn = if template_name.starts_with('<')
                && template_name.ends_with('>')
                && template_name.len() >= 2
            {
                template_name[1..template_name.len() - 1].to_string()
            } else {
                template_name.to_string()
            };
            // Made from the list's own template whatever is named, as `append` makes one - see
            // `put_entry_at` - and filled from the node named, when that is another.
            let entry = match list_node.parameters.get("entry") {
                Some(OverseerValue::Template(t)) => Some(t.as_str()),
                _ => None,
            };
            let mut other = None;
            let tn = if let Some(t) = entry.filter(|t| !tn.is_empty() && !Self::names_the_same_template(&tn, t)) {
                other = Some(Self::template_for(document, &indices, &tn).ok_or_else(|| {
                    OverseerError::ValidationError(format!("Template not found: {}", tn))
                })?);
                crate::bases::short(t)
            } else if !tn.is_empty() {
                tn
            } else if let Some(t) = entry {
                crate::bases::short(t)
            } else {
                return Err(OverseerError::ValidationError(
                    "ensure_in_list.template required: the list has no entry= template".to_string(),
                ));
            };
            let tn = tn.as_str();
            let template_def = Self::template_to_make_from(document, &indices, tn)?;
            let template_def = &template_def;
            let style_guide = Self::derive_list_entry_style(list_node, goes == WhereItGoes::First);
            let mut new_item = Self::clone_from_template(template_def);
            if let Some(other) = &other {
                let (copied, lists) = Self::copied_into(other, template_def, &[]);
                lists_to_copy = lists;
                Self::apply_overrides_evaluated(&mut new_item, &copied, owner_path, document)?;
            }
            let key_value = match Self::field_of_item_mut(&mut new_item, &effective_key_field) {
                Some(field) => as_the_field_holds(field, key_value)?,
                None => key_value,
            };
            Self::set_field_value_on_item(&mut new_item, &effective_key_field, key_value, Written::Made);
            // As an entry appended is refused: one with no key would have no address.
            if crate::addressing::key_field(list_node) == Some(effective_key_field.as_str()) {
                Self::refuse_a_key_already_held(list_node, &new_item, None, list_path, "add")?;
            }
            // Apply layout opposite to parent list's effective layout (to match default alternation rule)
            if let Some(OverseerValue::String(parent_eff)) =
                list_node.parameters.get(marks::EFFECTIVE_LAYOUT)
            {
                let opp = Self::opposite_layout(parent_eff);
                new_item
                    .parameters
                    .insert(marks::EFFECTIVE_LAYOUT.to_string(), OverseerValue::String(opp));
            }
            // Assign a unique instance name mirroring resolver reload semantics (e.g., T__1, T__2)
            // This prevents duplicate sibling names that break name-based path resolution during formula evaluation.
            let ordinal = list_node.children.len() + 1; // 1-based index after append
            new_item.name = format!("{}__{}", template_def.name, ordinal).into();
            Self::apply_list_entry_style(&mut new_item, &style_guide);
            Self::mark_the_entry_as_new(&mut new_item);
            // Made from the entry the press's button is in, it copied what says which was pressed.
            crate::pressed::let_go(&mut new_item);
            new_item
        };

        let made = new_item.name.to_string();
        let list_node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| {
            Self::not_found("List", list_path)
        })?;
        let at = match goes {
            // First after what the template gave, which stands first.
            WhereItGoes::First => crate::resolver::given_entries(list_node),
            WhereItGoes::Last => list_node.children.len(),
        };
        list_node.children.insert(at, new_item);
        // The list's text no longer matches what was parsed from it, so it has to be written out
        // again rather than replayed - the same reason removing an entry clears this.
        list_node.set_source_fingerprint(None);
        // Shape, not value - and only when an entry was made: finding the one already there
        // changes nothing.
        note_shape(Shape::Added { list: list_address, entry: made.clone() });
        let mut entry = indices;
        entry.push(at);
        Self::fill_the_lists_of(nodes, owner_path, &entry, list_path, &lists_to_copy)?;
        Ok(made)
    }

    /// Make sure a list has an entry with this key, and say which entry that is.
    ///
    /// The public way in, for a caller holding a path of names rather than an action block: the
    /// page, when a view onto a key the list lacks is edited and the preview has to become real.
    pub fn ensure_entry(
        nodes: &mut Vec<OverseerNode>,
        list_path: &str,
        template_name: &str,
        key_field: &str,
        key_value: OverseerValue,
        goes: WhereItGoes,
    ) -> Result<String, OverseerError> {
        note_acted();
        Self::ensure_in_list(
            nodes,
            &[],
            list_path,
            template_name,
            key_field,
            key_value,
            goes,
        )
    }

    /// Where the one entry of a list holding `value` in `field` stands, if any does.
    ///
    /// Refused when several do, rather than taking the first. The first of several used to be
    /// the one removed, changed or moved, and the press asking was nearly always about another:
    /// `finish` on the fourth of four project tasks sharing an `added` stamp recorded that one as
    /// finished and took the first off the list - gone, and recorded nowhere. A refused press
    /// writes nothing at all, so the worst it costs is the press.
    fn the_one_holding(
        list: &OverseerNode,
        field: &str,
        value: &OverseerValue,
        list_path: &str,
        doing: &str,
        holds: impl Fn(&OverseerValue) -> bool,
    ) -> Result<Option<usize>, OverseerError> {
        let holding: Vec<usize> = list
            .children
            .iter()
            .enumerate()
            .filter(|(_, it)| Self::get_field_value(it, field).is_some_and(&holds))
            .map(|(at, _)| at)
            .collect();
        if holding.is_empty() {
            // Perhaps in a part of the list it has not read - see `resolver::note_missed_under`.
            crate::resolver::note_missed_under(list);
        }
        if holding.len() > 1 {
            return Err(OverseerError::ValidationError(format!(
                "{} entries of {} hold {} = {}, so which one to {} is not clear; nothing was changed",
                holding.len(),
                list_path,
                field,
                as_text(value).unwrap_or_else(|| format!("{:?}", value)),
                doing
            )));
        }
        Ok(holding.first().copied())
    }

    /// The entry `the_one_holding` finds, or a refusal when no entry holds the key: an action
    /// that names an entry that is not there fails, as one whose path names nothing does. A
    /// document that means "if it is there" says so with an `if`.
    pub(super) fn the_entry_holding(
        list: &OverseerNode,
        field: &str,
        value: &OverseerValue,
        list_path: &str,
        doing: &str,
        holds: impl Fn(&OverseerValue) -> bool,
    ) -> Result<usize, OverseerError> {
        Self::the_one_holding(list, field, value, list_path, doing, holds)?.ok_or_else(|| {
            OverseerError::ValidationError(format!(
                "no entry of {} holds {} = {}, so there is nothing to {}; nothing was changed",
                list_path,
                field,
                as_text(value).unwrap_or_else(|| format!("{:?}", value)),
                doing
            ))
        })
    }

    /// Refuse an entry a keyed list would not be able to tell apart from another.
    ///
    /// A list with `key=` is addressed by that field, so an entry arriving with it empty, or with a
    /// value an entry there holds already, gives the list two entries at one address - and every
    /// later remove, change or move by that key is then refused by `the_one_holding`. The form in
    /// the project documents checks before it appends, but only because it was written to; the
    /// bot, another document's button or a form that forgets did not. So it is checked here, where
    /// every append, prepend and move into another list arrives. Duplicates already in a file are
    /// left alone: only a new one is refused.
    ///
    /// The field is looked for among the entry's own fields and those of the unnamed divs that lay
    /// it out, since a template often wraps its fields in a row. A key still a formula is left to
    /// the resolver: what it comes to is not known yet, and every entry made from that template
    /// would look the same until it is.
    ///
    /// `instead_of` is the place of the entry this one is written over, which is no other entry.
    pub(super) fn refuse_a_key_already_held(
        list: &OverseerNode,
        entry: &OverseerNode,
        instead_of: Option<usize>,
        list_path: &str,
        doing: &str,
    ) -> Result<(), OverseerError> {
        let Some(field) = crate::addressing::key_field(list) else { return Ok(()) };
        if entry.children.is_empty() {
            return Ok(());
        }
        Self::refuse_as_a_key(list, field, Self::shown_key_of(entry, field), instead_of, list_path, doing)
    }

    /// What an entry's key field shows, among its own fields and those of its unnamed rows.
    fn shown_key_of<'a>(entry: &'a OverseerNode, field: &str) -> Option<&'a OverseerValue> {
        if let Some(found) = entry.children.iter().find(|c| c.name == field) {
            return found.parameters.get(marks::COMPUTED_VALUE).or_else(|| found.parameters.get("value"));
        }
        entry
            .children
            .iter()
            .filter(|c| c.is_hierarchy_transparent && (c.name.is_empty() || c.name == c.node_type))
            .find_map(|c| Self::shown_key_of(c, field))
    }

    /// Refuse `wanted` as the key of an entry of this list: empty, or held by another entry than
    /// the one at `instead_of`.
    fn refuse_as_a_key(
        list: &OverseerNode,
        field: &str,
        wanted: Option<&OverseerValue>,
        instead_of: Option<usize>,
        list_path: &str,
        doing: &str,
    ) -> Result<(), OverseerError> {
        if matches!(wanted, Some(OverseerValue::Formula(_))) {
            return Ok(());
        }
        let wanted_text = wanted.and_then(as_text).unwrap_or_default();
        let Some(wanted) = wanted.filter(|_| !wanted_text.trim().is_empty()) else {
            return Err(OverseerError::Refused(format!(
                "{} is kept by {}, and the entry to {} has none; nothing was changed",
                list_path, field, doing
            )));
        };
        let taken = list
            .children
            .iter()
            .enumerate()
            .filter(|(at, _)| Some(*at) != instead_of)
            .filter_map(|(_, it)| Self::shown_key_of(it, field))
            .any(|held| {
                Self::value_equals_with_key_precision(list, held, wanted)
                    || as_text(held).is_some_and(|t| t == wanted_text)
            });
        if taken {
            return Err(OverseerError::Refused(format!(
                "{} already holds an entry with {} = {}, so the entry to {} would share its address; nothing was changed",
                list_path, field, wanted_text, doing
            )));
        }
        Ok(())
    }

    /// The list a field is the key of, and which of its entries the field is in - none for any
    /// other field. The unnamed rows between the two are layout, and are passed over.
    fn list_keyed_by(nodes: &[OverseerNode], field: &[usize]) -> Option<(Vec<usize>, usize)> {
        let name = &Self::get_node_ref_by_indices(nodes, field)?.name;
        let mut entry = &field[..field.len() - 1];
        while !entry.is_empty() {
            let (at, above) = entry.split_last()?;
            // At the top of the document there is no list to be in.
            let holder = Self::get_node_ref_by_indices(nodes, above)?;
            if holder.node_type == "list" {
                return (crate::addressing::key_field(holder) == Some(name.as_str())).then(|| (above.to_vec(), *at));
            }
            if !crate::addressing::is_wrapper(Self::get_node_ref_by_indices(nodes, entry)?) {
                return None;
            }
            entry = above;
        }
        None
    }

    /// Refuse a value written into an entry's key when it would leave the entry with none, or with
    /// one another entry of its list holds. The key it has already can be written again, in a list
    /// that holds it twice too: that makes nothing worse.
    pub(super) fn refuse_a_key_another_entry_holds(
        nodes: &[OverseerNode],
        field: &[usize],
        value: &OverseerValue,
    ) -> Result<(), OverseerError> {
        let Some((list, at)) = Self::list_keyed_by(nodes, field) else { return Ok(()) };
        let (Some(list_node), Some(field)) =
            (Self::get_node_ref_by_indices(nodes, &list), Self::get_node_ref_by_indices(nodes, field))
        else {
            return Ok(());
        };
        let held = field.parameters.get(marks::COMPUTED_VALUE).or_else(|| field.parameters.get("value"));
        if held == Some(value) || held.and_then(as_text).is_some_and(|held| Some(held) == as_text(value)) {
            return Ok(());
        }
        let named = Self::build_disambiguated_path(nodes, &list).join("/");
        Self::refuse_as_a_key(list_node, &field.name, Some(value), Some(at), &named, "change")
    }

    /// The same for a key cleared, which leaves the entry the one its list's template gives.
    pub(super) fn refuse_clearing_a_key(nodes: &[OverseerNode], field: &[usize]) -> Result<(), OverseerError> {
        let Some((list, _)) = Self::list_keyed_by(nodes, field) else { return Ok(()) };
        let given = Self::get_node_ref_by_indices(nodes, &list)
            .and_then(Self::entry_template_name)
            .and_then(|template| Self::template_for(nodes, &list, &template))
            .zip(Self::get_node_ref_by_indices(nodes, field))
            .and_then(|(template, field)| Self::field_value_in(&template, &field.name).cloned());
        Self::refuse_a_key_another_entry_holds(nodes, field, &given.unwrap_or(OverseerValue::Null))
    }

    /// Keeps the entry at `entry`, about to be taken out of its list, for the rest of the press
    /// when the press's button is in it.
    ///
    /// The press's later actions read the button's fields and its entry's from the button's
    /// address, and with the entry gone that address names nothing - or the entry that moves up
    /// into its place. See `FormulaEvaluator::keep_the_pressed_entry`.
    pub(super) fn keep_if_pressed(nodes: &[OverseerNode], owner_path: &[String], entry: &[usize]) {
        let stood = Self::build_disambiguated_path(nodes, entry);
        if stood.is_empty() || !owner_path.starts_with(&stood) {
            return;
        }
        if let Some(node) = Self::node_by_indices(nodes, entry) {
            FormulaEvaluator::keep_the_pressed_entry(stood, node.clone());
        }
    }

    pub(super) fn remove_from_list(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        list_path: &str,
        key_field: &str,
        key_value: &OverseerValue,
    ) -> Result<(), OverseerError> {
        let (indices, effective_key_field) = Self::keyed_list_at(nodes, owner_path, list_path, key_field, "remove")?;
        // As the graph names the list - see `Shape`.
        let list_address = Self::build_disambiguated_path(nodes, &indices).join("/");
        let list_node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", list_path))?;

        let pos = Self::the_entry_holding(list_node, &effective_key_field, key_value, list_path, "remove", |v| {
            Self::value_equals_with_key_precision(list_node, v, key_value)
        })?;
        Self::take_out(nodes, owner_path, &indices, pos, list_address, list_path)
    }

    /// Takes away the entry a path names, which stands in a list whether or not the list has a
    /// key - `..` from a button in an entry is that entry. Refused when the path names no entry
    /// of a list.
    pub(super) fn remove_at(nodes: &mut Vec<OverseerNode>, owner_path: &[String], path: &str) -> Result<(), OverseerError> {
        let (entry, _) = Self::found_at(nodes, owner_path, path, "Target not found")?;
        let Some((&pos, list)) = entry.split_last() else {
            return Err(OverseerError::ValidationError(format!("remove: {} names no entry of a list", path)));
        };
        let in_a_list = Self::node_by_indices(nodes, list).is_some_and(|parent| parent.node_type == "list");
        if !in_a_list {
            return Err(OverseerError::ValidationError(format!(
                "remove: {} is not an entry of a list, so there is nothing to remove it from",
                path
            )));
        }
        let list_address = Self::build_disambiguated_path(nodes, list).join("/");
        Self::take_out(nodes, owner_path, list, pos, list_address, path)
    }

    /// Takes the entry at `pos` out of the list at `indices`, once it is known which one it is.
    fn take_out(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        indices: &[usize],
        pos: usize,
        list_address: String,
        named: &str,
    ) -> Result<(), OverseerError> {
        refuse_writing_into_a_given_entry(nodes, indices)?;
        let list_node = Self::get_node_mut_by_indices(nodes, indices).ok_or_else(|| Self::not_found("List", named))?;
        refuse_a_given_entry(&list_node.children[pos], "be removed")?;
        let entry: Vec<usize> = indices.iter().copied().chain([pos]).collect();
        Self::keep_if_pressed(nodes, owner_path, &entry);
        let list_node = Self::get_node_mut_by_indices(nodes, indices).ok_or_else(|| Self::not_found("List", named))?;
        let gone = list_node.children.remove(pos);
        // Shape, not value - and only when something was taken out.
        note_shape(Shape::Removed { list: list_address, entry: gone.name.into() });
        // The list no longer matches the text it was read from. Saying so is what
        // makes the removal stick: the serializer replays a node from its source
        // snapshot while the fingerprint still matches, and every remaining entry
        // does match - so the list would be written back exactly as it was, with
        // the removed entry among them. An append needs no such marking, because
        // the new entry has no source to replay and gives the list away.
        list_node.set_source_fingerprint(None);
        // Mark this list field as explicitly overridden so mutations persist on template instances
        Self::mark_field_explicit_override(nodes, indices);
        Ok(())
    }

    /// The template an `append` or `prepend` names, with what its `with=` stacks on it: written as
    /// a document writes a stack, `Template, Other`, the list's own template standing as `-` when
    /// the action names none - as the dash of `- <Other> { }` does.
    pub(super) fn with_what_is_stacked(
        template: Option<String>,
        action: &OverseerNode,
        owner_path: &[String],
        nodes: &[OverseerNode],
    ) -> Result<Option<String>, OverseerError> {
        let Some(with) = action.parameters.get("with") else {
            return Ok(template);
        };
        let with = match Self::evaluate_in_context(with, owner_path, nodes)? {
            OverseerValue::Template(with) | OverseerValue::String(with) => with,
            other => {
                return Err(OverseerError::ValidationError(format!(
                    "with= takes a template, and was given {:?}",
                    other
                )))
            }
        };
        let stack = crate::bases::references(&with);
        // Nothing to stack - a form whose choice was left empty - is an entry of the template alone.
        if stack.is_empty() {
            return Ok(template);
        }
        Ok(Some(format!(
            "{}, {}",
            template.as_deref().unwrap_or("-"),
            stack.join(", ")
        )))
    }

    /// Whether an entry says it stays where it is - `movable=false` on the entry itself, usually
    /// from its template and often a formula, such as a pinned item's. Unsaid, its list decides.
    pub(super) fn entry_stays(entry: &OverseerNode) -> bool {
        let said = entry
            .parameters
            .get(marks::COMPUTED_MOVABLE)
            .or_else(|| entry.parameters.get("movable"));
        match said {
            Some(OverseerValue::Boolean(b)) => !*b,
            Some(OverseerValue::String(s)) => s.trim().eq_ignore_ascii_case("false"),
            _ => false,
        }
    }

    /// The name of the template a list makes its entries from, as `entry=<...>` says it.
    pub(super) fn entry_template_name(list: &OverseerNode) -> Option<String> {
        let Some(OverseerValue::Template(t)) = list.parameters.get("entry") else { return None };
        let raw = t.split('/').next_back().unwrap_or("").trim();
        let name = raw.strip_prefix('<').and_then(|r| r.strip_suffix('>')).unwrap_or(raw).trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// The node a copy from `from` reads, found from the action's own place.
    ///
    /// `append (list=..., from="..")` fills the new entry from another node - a div of textboxes,
    /// in the case it was made for, so a form can add a list entry in one press without the
    /// action naming each field, and a list entry, so a project item closes and reopens without
    /// its handlers naming each field it carries. A copy is taken, since the document is written
    /// to while the source's lists are still being copied out of it.
    fn source_of_a_copy(
        snapshot: &Vec<OverseerNode>,
        owner_path: &[String],
        from: &OverseerValue,
    ) -> Result<OverseerNode, OverseerError> {
        let from_path = match Self::evaluate_in_context(from, owner_path, snapshot)? {
            OverseerValue::String(s) => s,
            other => {
                return Err(OverseerError::ValidationError(format!(
                    "from must name a path, got {:?}",
                    other
                )))
            }
        };
        let (at, _) = Self::found_at(snapshot, owner_path, &from_path, "Source not found")?;
        Self::get_node_ref_by_indices(snapshot, &at).cloned().ok_or_else(|| Self::not_found("Source", &from_path))
    }

    /// What a copy from `source` puts into an entry made from this template: the overrides for its
    /// fields, and the lists whose entries are to follow it in.
    ///
    /// The entry is still made from the list's template; the source only supplies values. A field
    /// is matched by its name, and by the names of the divs it sits in, with unnamed wrappers
    /// ignored on both sides, since those arrange rather than mean anything. The template's type
    /// is kept where the two differ and the value converted to it where it can be - text into a
    /// number, a date, a flag - and left out where it cannot, or where there is nothing in it, so
    /// the template's default stands. A field the action's own block names is the block's:
    /// `- added = $(now())` beside a copy says what the form does not.
    ///
    /// A field the template works out by formula is never filled: a project item and its record
    /// each keep a colour of their own, and a copy by name would write one over the other's
    /// formula. A field the source works out is copied as what it works out to, like any value -
    /// a form's id box offers its key that way. A list is matched the way a field is, and comes
    /// back with the source's list, for its entries to be copied one by one once the entry is in
    /// place, each made from the target list's own template.
    ///
    /// The textboxes read here are noted, so the page can empty them once the press is done.
    fn copied_into(
        source: &OverseerNode,
        template: &OverseerNode,
        block: &[OverseerNode],
    ) -> (Vec<OverseerNode>, Vec<(String, OverseerNode)>) {
        const HOLDS_A_VALUE: [&str; 11] =
            ["string", "text", "textbox", "int", "float", "bool", "checkbox", "date", "timestamp", "tags", "enum"];
        fn is_wrapper(node: &OverseerNode) -> bool {
            node.is_hierarchy_transparent && (node.name.is_empty() || node.name == node.node_type)
        }
        type Found<'a> = Vec<(String, &'a OverseerNode)>;
        /// Every field and every list under a node, by the names that lead to it.
        fn fields<'a>(node: &'a OverseerNode, trail: &mut Vec<String>, out: &mut Found<'a>, lists: &mut Found<'a>) {
            for child in &node.children {
                if HOLDS_A_VALUE.contains(&child.kind()) || child.node_type == "list" {
                    if !child.name.is_empty() {
                        trail.push(child.name.to_string());
                        let found = if child.node_type == "list" { &mut *lists } else { &mut *out };
                        found.push((trail.join("/"), child));
                        trail.pop();
                    }
                } else if child.node_type == "on" || child.kind() == "button" {
                    // What a form holds besides its fields: the button that sends it.
                } else if is_wrapper(child) {
                    fields(child, trail, out, lists);
                } else if !child.name.is_empty() {
                    trail.push(child.name.to_string());
                    fields(child, trail, out, lists);
                    trail.pop();
                }
            }
        }
        let (mut wanted, mut wanted_lists) = (Vec::new(), Vec::new());
        fields(template, &mut Vec::new(), &mut wanted, &mut wanted_lists);
        let (mut offered, mut offered_lists) = (Vec::new(), Vec::new());
        fields(source, &mut Vec::new(), &mut offered, &mut offered_lists);

        let said_by_the_block: Vec<&str> = block.iter().map(|o| o.name.as_str()).collect();
        let said = |path: &str| said_by_the_block.contains(&path.split('/').next().unwrap_or(""));
        let mut values = std::collections::HashMap::new();
        for (path, field) in offered {
            if let Some(OverseerValue::String(key)) = field.parameters.get(marks::TYPED_FROM) {
                note_emptied(key);
            }
            if said(&path) {
                continue;
            }
            let Some((_, into)) = wanted.iter().find(|(p, _)| *p == path) else { continue };
            if matches!(into.parameters.get("value"), Some(OverseerValue::Formula(_))) {
                continue;
            }
            let value = field
                .parameters
                .get(marks::COMPUTED_VALUE)
                .or_else(|| field.parameters.get("value"));
            if let Some(v) = value.and_then(|v| converted(v, into.kind())) {
                // What the template gives anyway is left to it, as an entry written by hand would.
                let given = into.parameters.get("value").and_then(|given| converted(given, into.kind()));
                if given.as_ref() != Some(&v) {
                    values.insert(path, v);
                }
            }
        }
        let lists = offered_lists
            .into_iter()
            .filter(|(path, list)| {
                !list.children.is_empty() && !said(path) && wanted_lists.iter().any(|(p, _)| p == path)
            })
            .map(|(path, list)| (path, list.clone()))
            .collect();
        (crate::app_api::entry_overrides(&values), lists)
    }

    /// Whether an action's `template=` names the template its list makes entries from anyway: the
    /// same node, whichever of the two says the file it is in.
    fn names_the_same_template(given: &str, entry: &str) -> bool {
        let (given, entry) = (crate::bases::reference(given), crate::bases::reference(entry));
        given.name == entry.name && given.entry == entry.entry
    }

    /// Whether a line of an action's block gives a field exactly the value its template does.
    fn restates_the_template(
        line: &OverseerNode,
        template: &OverseerNode,
        owner_path: &[String],
        snapshot: &[OverseerNode],
    ) -> Result<bool, OverseerError> {
        let Some(value) = line.parameters.get("value") else { return Ok(false) };
        if !line.children.is_empty() || line.parameters.keys().any(|k| k != "value" && !k.starts_with('_')) {
            return Ok(false);
        }
        fn field<'a>(node: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
            node.children.iter().find(|c| c.name == name).or_else(|| {
                node.children
                    .iter()
                    .filter(|c| crate::addressing::is_wrapper(c))
                    .find_map(|c| field(c, name))
            })
        }
        let Some(default) = field(template, &line.name).and_then(|f| f.parameters.get("value")) else {
            return Ok(false);
        };
        if matches!(default, OverseerValue::Formula(_)) {
            return Ok(false);
        }
        Ok(Self::value_equals(&Self::evaluate_in_context(value, owner_path, snapshot)?, default))
    }

    /// Where a list a copy fills sits in the entry just made, by the path `copied_into` gave it,
    /// with unnamed wrappers looked through.
    pub(super) fn list_in_entry(nodes: &[OverseerNode], entry: &[usize], path: &str) -> Option<Vec<usize>> {
        let mut at = entry.to_vec();
        for name in path.split('/') {
            loop {
                let node = Self::get_node_ref_by_indices(nodes, &at)?;
                if let Some(i) = node.children.iter().position(|c| c.name == name) {
                    at.push(i);
                    break;
                }
                let i = node
                    .children
                    .iter()
                    .position(|c| crate::addressing::is_wrapper(c) && Self::holds_named(c, name))?;
                at.push(i);
            }
        }
        Some(at)
    }

    pub(super) fn append_to_list(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        list_path: &str,
        template_name: Option<&str>,
        value_opt: Option<OverseerValue>,
        overrides: &Vec<OverseerNode>,
    ) -> Result<(), OverseerError> {
        Self::put_entry_in(nodes, owner_path, list_path, template_name, value_opt, overrides, None, WhereItGoes::Last)
    }

    /// Make an entry for a list and put it at one end - what `append` and `prepend` do.
    ///
    /// The entry is made from what the document says before anything is written: the list's
    /// template, what a copy from a form supplies, the overrides worked out in the owner's
    /// context. It used to be made against a copy of the whole document taken for the purpose, so
    /// that the list could be held open for writing meanwhile - over twenty milliseconds of every
    /// append, and so of every meal logged and every task done.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_entry_in(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        list_path: &str,
        template_name: Option<&str>,
        value_opt: Option<OverseerValue>,
        overrides: &Vec<OverseerNode>,
        from: Option<&OverseerValue>,
        goes: WhereItGoes,
    ) -> Result<(), OverseerError> {
        let (indices, _) = Self::found_at(nodes, owner_path, list_path, "List not found")?;
        let source = match from {
            Some(from) => Some(Self::source_of_a_copy(nodes, owner_path, from)?),
            None => None,
        };
        // A copy from a list is a copy from each of its entries, in their order, the block applying
        // to every one. The source was read before anything is written, so a list copied into
        // itself is doubled rather than copied for ever.
        if let Some(list) = source.as_ref().filter(|s| s.node_type == "list") {
            return Self::put_entries_of(nodes, owner_path, &indices, list_path, template_name, list, overrides, goes);
        }
        // A copy from one field is a copy of its value. An empty one gives none, as an empty box of
        // a form gives its field none.
        let mut value_opt = value_opt;
        if let Some(field) = source.as_ref().filter(|s| is_a_field(s)) {
            if let Some(OverseerValue::String(key)) = field.parameters.get(marks::TYPED_FROM) {
                note_emptied(key);
            }
            if value_opt.is_none() {
                value_opt = shown_value(field)
                    .filter(|v| !matches!(v, OverseerValue::Null) && as_text(v).is_none_or(|t| !t.trim().is_empty()))
                    .cloned();
            }
        }
        Self::put_entry_at(nodes, owner_path, indices, list_path, template_name, value_opt, overrides, source.as_ref(), goes)
    }

    /// Put a copy of every entry of `list` into the list at `indices`, in `list`'s order whichever
    /// end they go. What the template gave `list` is not copied: the target's template gives it its
    /// own. A list of plain values copies the values; one of entries copies each entry, filled by
    /// name.
    #[allow(clippy::too_many_arguments)]
    fn put_entries_of(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        indices: &[usize],
        list_path: &str,
        template_name: Option<&str>,
        list: &OverseerNode,
        overrides: &Vec<OverseerNode>,
        goes: WhereItGoes,
    ) -> Result<(), OverseerError> {
        let entries: Vec<&OverseerNode> = list.children.iter().filter(|c| !crate::resolver::is_a_given_entry(c)).collect();
        // Each goes in at the front in turn, so the last goes first to keep the order.
        let ordered: Box<dyn Iterator<Item = &&OverseerNode>> = match goes {
            WhereItGoes::First => Box::new(entries.iter().rev()),
            WhereItGoes::Last => Box::new(entries.iter()),
        };
        for copied in ordered {
            let (value, from) = if copied.children.is_empty() && copied.parameters.contains_key("value") {
                (shown_value(copied).cloned(), None)
            } else {
                (None, Some(*copied))
            };
            Self::put_entry_at(nodes, owner_path, indices.to_vec(), list_path, template_name, value, overrides, from, goes)?;
        }
        Ok(())
    }

    /// Put an entry into the list at `indices`, filled from `source` when there is one.
    ///
    /// A copy's lists follow the entry in once it is in place, each of their entries put into the
    /// new entry's list of the same name the same way - made from that list's template and filled
    /// by name - so a list nested deeper still comes along too, and every one is said in the file
    /// as an entry appended to it would be.
    #[allow(clippy::too_many_arguments)]
    fn put_entry_at(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        indices: Vec<usize>,
        list_path: &str,
        template_name: Option<&str>,
        value_opt: Option<OverseerValue>,
        overrides: &Vec<OverseerNode>,
        source: Option<&OverseerNode>,
        goes: WhereItGoes,
    ) -> Result<(), OverseerError> {
        let verb = match goes {
            WhereItGoes::First => "prepend",
            WhereItGoes::Last => "append",
        };
        let mut lists_to_copy = Vec::new();
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        // As the graph names the list - see `Shape`.
        let list_address = Self::build_disambiguated_path(nodes, &indices).join("/");

        let (new_item, style_guide) = {
            let document: &Vec<OverseerNode> = nodes;
            let list_node = Self::get_node_ref_by_indices(document, &indices).ok_or_else(|| {
                Self::not_found("List", list_path)
            })?;
            if list_node.node_type != "list" {
                return Err(OverseerError::ValidationError(format!(
                    "{}.target is not a list",
                    verb
                )));
            }
            let style_guide = Self::derive_list_entry_style(list_node, goes == WhereItGoes::First);
            // A unique instance name (T__1, T__2) whichever end it goes, so no two siblings share
            // one. Its place settles its name afterwards - see `resolver::name_entries_as_parsed`.
            let ordinal = list_node.children.len() + 1;
            let mut new_item = match list_node.parameters.get("entry") {
                Some(OverseerValue::Template(t)) => {
                    // Choose template: explicit override or list entry template. What follows
                    // it, `Template, Other`, is stacked on it, and `-` in its place is the
                    // list's own - see `with_what_is_stacked`.
                    let (first, stack) = match template_name {
                        Some(name) => crate::bases::first_and_stacked(name),
                        None => (String::new(), Vec::new()),
                    };
                    // An entry is read back as one of the list's own template, whatever made it: the
                    // file writes `- { ... }`. So one made from another node - a form's draft - is
                    // made from the list's and filled from that node by name, as `from=` fills one.
                    // Made as a copy of it, the entry kept the other's name and type until the
                    // document was opened again, and in a list a base gives, where only what differs
                    // from a template is written, none of its values reached the file.
                    let other = Some(&first)
                        .filter(|first| !first.is_empty() && *first != "-")
                        .map(|first| crate::bases::short(first))
                        .filter(|name| !Self::names_the_same_template(name, t));
                    let chosen_template_name = if first.is_empty() || first == "-" || other.is_some() {
                        crate::bases::short(t)
                    } else if stack.is_empty() {
                        first
                    } else {
                        crate::bases::short(&first)
                    };
                    let other = match other {
                        Some(name) => Some(Self::template_for(document, &indices, &name).ok_or_else(|| {
                            OverseerError::ValidationError(format!("Template not found: {}", name))
                        })?),
                        None => None,
                    };
                    let template_def = Self::template_to_make_from(document, &indices, &chosen_template_name)?;
                    let mut stacked_from = Vec::new();
                    let template_def = if stack.is_empty() {
                        template_def
                    } else {
                        let made = crate::resolver::with_stacked(&template_def, &stack, document, &mut Vec::new());
                        // An entry made from something that is not there would be written, and
                        // read back as a broken one from then on.
                        if let Some(why) = made.errors.first() {
                            return Err(OverseerError::ValidationError(format!("{}: {}", verb, why)));
                        }
                        stacked_from = made.files;
                        made.template
                    };
                    let template_def = &template_def;
                    let given_a_value = value_opt.is_some() || source.is_some_and(is_a_field);
                    if given_a_value && !is_a_field(template_def) {
                        return Err(OverseerError::Refused(format!(
                            "{} holds entries made from <{}>, which take fields and not a value; nothing was changed",
                            list_node.name, template_def.name
                        )));
                    }
                    // Such an entry is written `- "z"`, which has no place for either.
                    if value_opt.is_some() && !(stack.is_empty() && overrides.is_empty()) {
                        return Err(OverseerError::Refused(format!(
                            "an entry of {} is a value, and takes no fields and no with= beside it; nothing was changed",
                            list_node.name
                        )));
                    }
                    let mut new_item = Self::clone_from_template(template_def);
                    if !stack.is_empty() {
                        new_item.parameters.insert(
                            crate::bases::STACKED.to_string(),
                            OverseerValue::Template(stack.join(", ")),
                        );
                        crate::resolver::note_the_stack(&mut new_item, &[], &stacked_from);
                    }
                    // New item should adopt opposite of parent list effective layout
                    if let Some(OverseerValue::String(parent_eff)) =
                        list_node.parameters.get(marks::EFFECTIVE_LAYOUT)
                    {
                        let opp = Self::opposite_layout(parent_eff);
                        new_item
                            .parameters
                            .insert(marks::EFFECTIVE_LAYOUT.to_string(), OverseerValue::String(opp));
                    }
                    new_item.name = format!("{}__{}", template_def.name, ordinal).into();
                    // Apply evaluated overrides from action block, after whatever a copy supplies
                    let mut all = Vec::new();
                    for source in other.as_ref().into_iter().chain(source) {
                        let (copied, lists) = Self::copied_into(source, template_def, overrides);
                        lists_to_copy.extend(lists);
                        all.extend(copied);
                    }
                    for line in overrides {
                        // Beside a copy, a line of the block that gives the template's own value
                        // is there to keep the source's out - a reopened item comes back unrated -
                        // and the entry says nothing about the field, as one never rated would.
                        if source.is_some() && Self::restates_the_template(line, template_def, owner_path, document)? {
                            continue;
                        }
                        all.push(line.clone());
                    }
                    Self::apply_overrides_evaluated(&mut new_item, &all, owner_path, document)?;
                    if let Some(value) = value_opt {
                        Self::hold_as_its_value(&mut new_item, as_the_field_holds(template_def, value)?);
                    }
                    new_item
                }
                Some(OverseerValue::String(type_name)) => {
                    // Simple type list requires a value
                    let val = value_opt.ok_or_else(|| {
                        OverseerError::ValidationError(format!(
                            "{}.value required for simple list",
                            verb
                        ))
                    })?;
                    let mut item = OverseerNode {
                        name: format!("{}__{}", type_name, ordinal).into(),
                        node_type: crate::types::Name::new(type_name),
                        parameters: Default::default(),
                        ..Default::default()
                    };
                    let val = as_the_field_holds(&item, val)?;
                    item.parameters.insert("value".to_string(), val);
                    item
                }
                Some(_) => {
                    return Err(OverseerError::ValidationError(format!(
                        "{}: unsupported entry type",
                        verb
                    )))
                }
                None => {
                    return Err(OverseerError::ValidationError(format!(
                        "{}: list has no entry parameter",
                        verb
                    )))
                }
            };
            Self::apply_list_entry_style(&mut new_item, &style_guide);
            Self::mark_the_entry_as_new(&mut new_item);
            // Made from the entry the press's button is in, it copied what says which was pressed.
            crate::pressed::let_go(&mut new_item);
            Self::refuse_a_key_already_held(list_node, &new_item, None, list_path, verb)?;
            (new_item, style_guide)
        };

        let made = new_item.name.to_string();
        let list_node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| {
            Self::not_found("List", list_path)
        })?;
        let at = match goes {
            WhereItGoes::First => {
                // First after what the template gave, which stands first.
                let at = crate::resolver::given_entries(list_node);
                list_node.children.insert(at, new_item);
                at
            }
            WhereItGoes::Last => {
                list_node.children.push(new_item);
                list_node.children.len() - 1
            }
        };
        Self::harmonize_list_entry_spacing(list_node, &style_guide);
        // Mark this list field as explicitly overridden so mutations persist on template instances
        Self::mark_field_explicit_override(nodes, &indices);
        // Shape, not value - see `Shape`. Unsaid, what reached the resolver looked like a change to
        // values: the graph was asked about a document whose entries had moved, and the survivors
        // kept names their text no longer gives them.
        note_shape(Shape::Added { list: list_address, entry: made });

        let mut entry = indices;
        entry.push(at);
        Self::fill_the_lists_of(nodes, owner_path, &entry, list_path, &lists_to_copy)
    }

    /// Put the entries of the lists a copy brings - see `copied_into` - into the lists of the same
    /// name of the entry at `entry`, once it is in place.
    fn fill_the_lists_of(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        entry: &[usize],
        list_path: &str,
        lists: &[(String, OverseerNode)],
    ) -> Result<(), OverseerError> {
        for (path, list) in lists {
            let Some(into) = Self::list_in_entry(nodes, entry, path) else { continue };
            let into_path = format!("{}/{}", list_path, path);
            Self::put_entries_of(nodes, owner_path, &into, &into_path, None, list, &Vec::new(), WhereItGoes::Last)?;
        }
        Ok(())
    }
}
