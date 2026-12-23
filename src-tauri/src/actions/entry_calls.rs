//! What the server and the page ask of an entry directly: add, remove, move, copy and set.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::entries::{refuse_a_given_entry, refuse_writing_into_a_given_entry};
use super::report::{Shape, note_acted, note_shape, note_structural};

/// How a list's entries may be moved by hand, as its `movable=` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Movable {
    No,
    /// `movable=true`: anywhere in the list, and to other movable lists; in a tree, among the
    /// entry's siblings.
    Siblings,
    /// `movable="anywhere"`: in a tree, to any level of it as well.
    Anywhere,
}

/// The name of the list at these indices, for a refusal to name it by.
fn list_name_at(nodes: &Vec<OverseerNode>, at: &[usize]) -> String {
    let mut level = nodes.as_slice();
    let mut name = String::new();
    for &i in at {
        let Some(node) = level.get(i) else { break };
        name = node.name.to_string();
        level = &node.children;
    }
    name
}

impl ActionExecutor {
    /// As `append_entry`, with more stacked on the list's template for the new entry: `with` as a
    /// document writes it after the dash, `Catalog/[apple]`.
    pub fn append_entry_with(
        nodes: &mut Vec<OverseerNode>,
        list_path: &str,
        overrides: &Vec<OverseerNode>,
        with: Option<&str>,
    ) -> Result<(), OverseerError> {
        note_acted();
        Self::make_days_written(nodes, &[], list_path);
        let template = with
            .map(crate::bases::references)
            .filter(|stack| !stack.is_empty())
            .map(|stack| format!("-, {}", stack.join(", ")));
        Self::append_to_list(nodes, &[], list_path, template.as_deref(), None, overrides)
    }

    /// Append an entry to a list, as an `append` action in a document would.
    ///
    /// Exposed for callers that are not documents - the API a bot writes through - so that a
    /// row added from outside is built exactly like a row added by a button. Anything else
    /// and the two would drift, and the difference would show up as a document that behaves
    /// differently depending on who wrote to it.
    pub fn append_entry(
        nodes: &mut Vec<OverseerNode>,
        list_path: &str,
        overrides: &Vec<OverseerNode>,
    ) -> Result<(), OverseerError> {
        note_acted();
        Self::make_days_written(nodes, &[], list_path);
        Self::append_to_list(nodes, &[], list_path, None, None, overrides)
    }

    /// Take one entry out of the list it sits in, named by its own path.
    ///
    /// By path rather than by key, which is what the `remove` action uses: a list does not
    /// have to declare a key, and the one meals are recorded in does not. An entry is
    /// identified by where it is, which is what a caller reading the document already has.
    pub fn remove_entry(
        nodes: &mut Vec<OverseerNode>,
        entry_path: &str,
    ) -> Result<(), OverseerError> {
        note_acted();
        let (indices, _) = Self::found_at(nodes, &[], entry_path, "Nothing at")?;

        let (last, parent_indices) = indices
            .split_last()
            .ok_or_else(|| OverseerError::ValidationError("Nothing to remove".to_string()))?;
        // As the graph names the list - see `Shape`.
        let list_address = Self::build_disambiguated_path(nodes, parent_indices).join("/");
        refuse_writing_into_a_given_entry(nodes, parent_indices)?;

        let parent = Self::get_node_mut_by_indices(nodes, parent_indices).ok_or_else(|| {
            OverseerError::ValidationError(format!("No list holds {}", entry_path))
        })?;
        if parent.node_type != "list" {
            return Err(OverseerError::ValidationError(format!(
                "{} is not in a list, so there is nothing to remove it from",
                entry_path
            )));
        }
        if *last >= parent.children.len() {
            return Err(OverseerError::ValidationError(format!(
                "Nothing at: {}",
                entry_path
            )));
        }

        refuse_a_given_entry(&parent.children[*last], "be removed")?;
        let gone = parent.children.remove(*last);
        // Shape, not value - see `Shape`. Unsaid, what reached the resolver looked like a change
        // to values: the graph was asked about a document whose entries had moved, and the
        // survivors kept names their text no longer gives them.
        note_shape(Shape::Removed { list: list_address, entry: gone.name.into() });
        // The list's text no longer matches what was parsed from it, so it has to be written
        // out again rather than replayed - the same reason an edit to a value clears this.
        parent.set_source_fingerprint(None);
        Ok(())
    }

    /// Move one entry, named by its own path, to a place in a list - the same one or another.
    ///
    /// What a drag on the page writes. By path, like `remove_entry`, because a list does not have
    /// to declare a key; and where it lands is said as the entry it goes before rather than as a
    /// number, because a list drawn filtered or windowed does not show the places the file counts,
    /// and the entry under the pointer is what the page actually knows. None puts it last.
    ///
    /// Taken out and put in as one change, so it cannot half-happen: whatever is refused is
    /// refused before anything moves. The document decides where it is allowed - both lists say
    /// `movable=true`, and two lists only trade entries made from the same template, so an
    /// entry never arrives somewhere its fields mean nothing.
    ///
    /// Answers where the entry now is, as indices, for whatever the same change does to it next.
    pub fn move_entry(
        nodes: &mut Vec<OverseerNode>,
        entry_path: &str,
        to_list_path: &str,
        before: Option<&str>,
    ) -> Result<Vec<usize>, OverseerError> {
        let find = |nodes: &Vec<OverseerNode>, path: &str| {
            Self::found_at(nodes, &[], path, "Nothing at").map(|(at, _)| at)
        };
        let entry = find(nodes, entry_path)?;
        let mut to = find(nodes, to_list_path)?;
        let (&from_pos, from) = entry
            .split_last()
            .ok_or_else(|| OverseerError::ValidationError("Nothing to move".to_string()))?;
        let from = from.to_vec();
        let before_pos = match before {
            Some(path) => {
                let at = find(nodes, path)?;
                match at.split_last() {
                    Some((&pos, holder)) if holder == to.as_slice() => Some(pos),
                    _ => {
                        return Err(OverseerError::ValidationError(format!(
                            "{} is not an entry of {}",
                            path, to_list_path
                        )))
                    }
                }
            }
            None => None,
        };
        if to.starts_with(&entry) {
            return Err(OverseerError::ValidationError(format!(
                "{} cannot go into a list inside itself",
                entry_path
            )));
        }

        let item = {
            let source = Self::get_node_ref_by_indices(nodes, &from)
                .filter(|n| n.node_type == "list")
                .ok_or_else(|| {
                    OverseerError::ValidationError(format!("{} is not in a list", entry_path))
                })?;
            let target = Self::get_node_ref_by_indices(nodes, &to)
                .filter(|n| n.node_type == "list")
                .ok_or_else(|| {
                    OverseerError::ValidationError(format!("{} is not a list", to_list_path))
                })?;
            for (list, at) in [(source, &from), (target, &to)] {
                if Self::movable_at(nodes, at) == Movable::No {
                    return Err(OverseerError::ValidationError(format!(
                        "{} does not say movable=true, so its entries stay where they are",
                        list.name
                    )));
                }
            }
            // A tree that says `movable=true` keeps an entry among its siblings: only
            // `movable="anywhere"` lets it go to another level of the same tree.
            if from != to {
                if let (Some(root), Some(other)) = (Self::tree_root_of(nodes, &from), Self::tree_root_of(nodes, &to)) {
                    if root == other && Self::movable_at(nodes, &root) != Movable::Anywhere {
                        return Err(OverseerError::ValidationError(format!(
                            "{} says movable=true, so its entries move only among their siblings",
                            list_name_at(nodes, &root)
                        )));
                    }
                }
            }
            let item = source.children.get(from_pos).cloned().ok_or_else(|| {
                OverseerError::ValidationError(format!("Nothing at: {}", entry_path))
            })?;
            refuse_a_given_entry(&item, "be moved")?;
            if Self::entry_stays(&item) {
                return Err(OverseerError::ValidationError(format!(
                    "{} says movable=false, so it stays where it is",
                    item.name
                )));
            }
            if from != to {
                let made_from = Self::entry_template_name(source);
                if made_from.is_none() || made_from != Self::entry_template_name(target) {
                    return Err(OverseerError::ValidationError(format!(
                        "{} and {} hold entries made from different templates",
                        source.name, target.name
                    )));
                }
                Self::refuse_a_key_already_held(target, &item, None, to_list_path, "move")?;
            }
            item
        };
        for list in [&from, &to] {
            refuse_writing_into_a_given_entry(nodes, list)?;
        }
        // Dropped where it already was: nothing ran, so nothing is written and there is no step
        // to take back.
        if from == to && (before_pos == Some(from_pos) || before_pos == Some(from_pos + 1)) {
            return Ok(entry);
        }
        // Where the entry lands is said in the list as it stands now, and taking the entry out
        // first moves everything after it up by one - the target list itself, when it sits in a
        // later entry of the same list.
        if to.len() > from.len() && to.starts_with(&from) && to[from.len()] > from_pos {
            to[from.len()] -= 1;
        }
        let before_pos = match before_pos {
            Some(pos) if from == to && pos > from_pos => Some(pos - 1),
            other => other,
        };

        // Shape, not value, and not one `Shape` can follow - see `note_structural`.
        note_structural();
        let source = Self::get_node_mut_by_indices(nodes, &from)
            .ok_or_else(|| OverseerError::ValidationError(format!("{} is not in a list", entry_path)))?;
        source.children.remove(from_pos);
        // Neither list matches its text any more, and a list that still does is replayed from it
        // with the entry in its old place - see `remove_from_list`. Marked before the entry is put
        // in, which can move the list it left: out of an entry's own list, to before that entry.
        source.set_source_fingerprint(None);
        Self::mark_field_explicit_override(nodes, &from);
        let target = Self::get_node_mut_by_indices(nodes, &to)
            .ok_or_else(|| OverseerError::ValidationError(format!("{} is not a list", to_list_path)))?;
        // Never above what the template gave, which stands first.
        let at = before_pos
            .unwrap_or(target.children.len())
            .min(target.children.len())
            .max(crate::resolver::given_entries(target));
        target.children.insert(at, item);
        target.set_source_fingerprint(None);
        Self::mark_field_explicit_override(nodes, &to);
        let mut landed = to;
        landed.push(at);
        Ok(landed)
    }

    /// Put a copy of one entry, named by its own path, at a place in a list - the same one or
    /// another - and leave the entry where it is. What a drag with the copy key held writes.
    ///
    /// The document decides where it is allowed: the entry's list says `copyable=true`, and the
    /// target, unless it is that list, says `copyable=true` or `movable=true`; two lists only share entries made from the same template; and a keyed list never
    /// takes a second entry with a key it holds, which in its own list is every copy. An entry
    /// that says `movable=false` may still be copied, since copying does not move it.
    ///
    /// Answers where the copy now is, as indices, for whatever the same change does to it next.
    pub fn copy_entry(
        nodes: &mut Vec<OverseerNode>,
        entry_path: &str,
        to_list_path: &str,
        before: Option<&str>,
    ) -> Result<Vec<usize>, OverseerError> {
        let find = |nodes: &Vec<OverseerNode>, path: &str| {
            Self::found_at(nodes, &[], path, "Nothing at").map(|(at, _)| at)
        };
        let entry = find(nodes, entry_path)?;
        let to = find(nodes, to_list_path)?;
        let (&from_pos, from) = entry
            .split_last()
            .ok_or_else(|| OverseerError::ValidationError("Nothing to copy".to_string()))?;
        let from = from.to_vec();
        let before_pos = match before {
            Some(path) => {
                let at = find(nodes, path)?;
                match at.split_last() {
                    Some((&pos, holder)) if holder == to.as_slice() => Some(pos),
                    _ => {
                        return Err(OverseerError::ValidationError(format!(
                            "{} is not an entry of {}",
                            path, to_list_path
                        )))
                    }
                }
            }
            None => None,
        };
        if to.starts_with(&entry) {
            return Err(OverseerError::ValidationError(format!(
                "{} cannot be copied into a list inside itself",
                entry_path
            )));
        }
        let (mut item, template) = {
            let source = Self::get_node_ref_by_indices(nodes, &from)
                .filter(|n| n.node_type == "list")
                .ok_or_else(|| {
                    OverseerError::ValidationError(format!("{} is not in a list", entry_path))
                })?;
            let target = Self::get_node_ref_by_indices(nodes, &to)
                .filter(|n| n.node_type == "list")
                .ok_or_else(|| {
                    OverseerError::ValidationError(format!("{} is not a list", to_list_path))
                })?;
            let takes = |at: &[usize]| Self::copyable_at(nodes, at) || Self::movable_at(nodes, at) != Movable::No;
            if !Self::copyable_at(nodes, &from) {
                return Err(OverseerError::ValidationError(format!(
                    "{} does not say copyable=true, so its entries are not copied",
                    source.name
                )));
            }
            if from != to && !takes(&to) {
                return Err(OverseerError::ValidationError(format!(
                    "{} says neither copyable=true nor movable=true, so it takes no copies",
                    target.name
                )));
            }
            let item = source.children.get(from_pos).cloned().ok_or_else(|| {
                OverseerError::ValidationError(format!("Nothing at: {}", entry_path))
            })?;
            refuse_a_given_entry(&item, "be copied")?;
            let template = Self::entry_template_name(target);
            if from != to && (template.is_none() || template != Self::entry_template_name(source)) {
                return Err(OverseerError::ValidationError(format!(
                    "{} and {} hold entries made from different templates",
                    source.name, target.name
                )));
            }
            Self::refuse_a_key_already_held(target, &item, None, to_list_path, "copy")?;
            (item, template)
        };
        refuse_writing_into_a_given_entry(nodes, &to)?;
        // A name no sibling has, as an appended entry gets; its place settles it afterwards - see
        // `resolver::name_entries_as_parsed`.
        let target = Self::get_node_mut_by_indices(nodes, &to)
            .ok_or_else(|| OverseerError::ValidationError(format!("{} is not a list", to_list_path)))?;
        let stem = template.unwrap_or_else(|| item.node_type.to_string());
        let mut ordinal = target.children.len() + 1;
        while target.children.iter().any(|c| c.name == format!("{}__{}", stem, ordinal)) {
            ordinal += 1;
        }
        item.name = format!("{}__{}", stem, ordinal).into();
        // Shape, not value, and not one `Shape` can follow - see `note_structural`.
        note_structural();
        let at = before_pos
            .unwrap_or(target.children.len())
            .min(target.children.len())
            .max(crate::resolver::given_entries(target));
        target.children.insert(at, item);
        target.set_source_fingerprint(None);
        Self::mark_field_explicit_override(nodes, &to);
        let mut landed = to;
        landed.push(at);
        Ok(landed)
    }

    /// Whether the list at these indices says `copyable=true`. A tree's inner lists are its root's,
    /// as for `movable_at`.
    fn copyable_at(nodes: &[OverseerNode], list: &[usize]) -> bool {
        let says = |node: &OverseerNode| match node.parameters.get("copyable") {
            Some(OverseerValue::Boolean(b)) => Some(*b),
            Some(OverseerValue::String(s)) => Some(s.trim().eq_ignore_ascii_case("true")),
            Some(_) => Some(false),
            None => None,
        };
        let Some(node) = Self::get_node_ref_by_indices(nodes, list) else { return false };
        if let Some(said) = says(node) {
            return said;
        }
        match Self::tree_root_of(nodes, list) {
            Some(root) if root.as_slice() != list => {
                Self::get_node_ref_by_indices(nodes, &root).and_then(says).unwrap_or(false)
            }
            _ => false,
        }
    }

    /// Write a field of an entry, named from the entry, and run the field's `on change`.
    ///
    /// What a drop onto a board's lane does after the move: the entry takes the lane's value.
    /// The page cannot name the entry where it has landed - its place in the list, and so its
    /// name, is the move's to decide - so the field is named from the entry instead. Run as the
    /// field's own picker would run it: the value settled first, so the handler reads it.
    pub fn set_in_entry(
        nodes: &mut Vec<OverseerNode>,
        entry: &[usize],
        field: &[String],
        value: OverseerValue,
    ) -> Result<(), OverseerError> {
        let mut path = Self::build_disambiguated_path(nodes, entry);
        path.extend(field.iter().cloned());
        let target = format!("/{}", path.join("/"));
        let (at, _) = Self::found_at(nodes, &[], &target, "Target not found")?;
        // Reordered within its own lane: the value is what it was, and nothing changed it.
        let held = Self::get_node_ref_by_indices(nodes, &at).and_then(|n| n.parameters.get("value"));
        if held == Some(&value) {
            return Ok(());
        }
        Self::assign_value(nodes, &target, value)?;
        let handles = Self::get_node_ref_by_indices(nodes, &at)
            .is_some_and(|n| n.children.iter().any(|c| c.node_type == "on" && c.name == "change"));
        if handles {
            Self::settle_for_what_comes_next(nodes);
            let named = Self::build_disambiguated_path(nodes, &at);
            Self::execute_event(nodes, &named, "change")?;
        }
        Ok(())
    }

    /// `set_in_entry` for an entry named by its path, found afresh - see `app_api::set_in_entry_at`.
    pub fn set_in_entry_at(
        nodes: &mut Vec<OverseerNode>,
        entry_path: &str,
        field: &[String],
        value: OverseerValue,
    ) -> Result<(), OverseerError> {
        let (at, _) = Self::found_at(nodes, &[], entry_path, "Nothing at")?;
        Self::set_in_entry(nodes, &at, field, value)
    }

    /// What a list says of moving its entries by hand: `movable=true`, `movable="anywhere"` (a
    /// tree's entries going to any level of it), or nothing.
    fn says_movable(list: &OverseerNode) -> Option<Movable> {
        match list.parameters.get("movable") {
            Some(OverseerValue::Boolean(true)) => Some(Movable::Siblings),
            Some(OverseerValue::Boolean(false)) => Some(Movable::No),
            Some(OverseerValue::String(s)) if s.trim().eq_ignore_ascii_case("true") => Some(Movable::Siblings),
            Some(OverseerValue::String(s)) if s.trim().eq_ignore_ascii_case("anywhere") => Some(Movable::Anywhere),
            Some(_) => Some(Movable::No),
            None => None,
        }
    }

    /// How the entries of the list at these indices may be moved. The lists a nested tree's
    /// entries hold their children in are made from the template, which says nothing of it: the
    /// tree's root list speaks for every level of it.
    fn movable_at(nodes: &[OverseerNode], list: &[usize]) -> Movable {
        let Some(node) = Self::get_node_ref_by_indices(nodes, list) else { return Movable::No };
        if let Some(said) = Self::says_movable(node) {
            return said;
        }
        match Self::tree_root_of(nodes, list) {
            Some(root) if root.as_slice() != list => Self::get_node_ref_by_indices(nodes, &root)
                .and_then(Self::says_movable)
                .unwrap_or(Movable::No),
            _ => Movable::No,
        }
    }

    /// The outermost list drawn with `tree=` that the list at these indices is part of: the tree
    /// list itself, or one of the lists named by its `tree=` that its entries, and theirs, hold
    /// their children in. Unnamed divs between them are layout, and are passed over.
    pub(crate) fn tree_root_of(nodes: &[OverseerNode], list: &[usize]) -> Option<Vec<usize>> {
        let at = |i: usize| Self::get_node_ref_by_indices(nodes, &list[..i]);
        if at(list.len()).is_none_or(|n| n.node_type != "list") {
            return None;
        }
        for i in 1..=list.len() {
            let Some(node) = at(i) else { continue };
            if node.node_type != "list" {
                continue;
            }
            let Some(tree) = Self::tree_of(node) else { continue };
            let inside = (i + 1..=list.len())
                .filter_map(&at)
                .filter(|n| n.node_type == "list")
                .all(|n| n.name == tree);
            if inside {
                return Some(list[..i].to_vec());
            }
        }
        None
    }

    /// What a list's `tree=` names: the field of each entry that holds its children, or names
    /// its parent.
    fn tree_of(list: &OverseerNode) -> Option<String> {
        crate::entry_picker::field_of(list.parameters.get("tree")).ok().flatten()
    }

    /// Refuse a move within a tree by a parent field that would give the entry a parent it
    /// cannot have: itself or one of its own descendants, which would cut its branch out of the
    /// tree, or a key the list does not hold. An empty parent puts it at the top. A tree that
    /// says `movable=true` keeps its entries among their siblings, so their parent does not change.
    pub fn refuse_a_parent_it_cannot_have(
        nodes: &Vec<OverseerNode>,
        entry_path: &str,
        to_list_path: &str,
        field: &[String],
        value: &OverseerValue,
    ) -> Result<(), OverseerError> {
        let find = |path: &str| {
            let (segments, _explicit_param, anchored) = Self::split_path_and_param(path);
            Self::resolve_target_indices(nodes, &[], anchored, &segments)
        };
        let (Some(entry_at), Some(to)) = (find(entry_path), find(to_list_path)) else { return Ok(()) };
        let Some(list) = Self::get_node_ref_by_indices(nodes, &to) else { return Ok(()) };
        let Some(tree) = Self::tree_of(list) else { return Ok(()) };
        if field.len() != 1 || field[0] != tree {
            return Ok(());
        }
        let Some(entry) = Self::get_node_ref_by_indices(nodes, &entry_at) else { return Ok(()) };
        let wanted = crate::addressing::key_of_value(value).unwrap_or_default();
        let had = crate::addressing::key_of(entry, &tree).unwrap_or_default();
        if wanted != had && Self::movable_at(nodes, &to) != Movable::Anywhere {
            return Err(OverseerError::ValidationError(format!(
                "{} says movable=true, so its entries move only among their siblings",
                list.name
            )));
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let Some(OverseerValue::String(key)) = list.parameters.get("key") else { return Ok(()) };
        let parent_of: std::collections::HashMap<String, String> = list
            .children
            .iter()
            .filter_map(|e| Some((crate::addressing::key_of(e, key)?, crate::addressing::key_of(e, &tree).unwrap_or_default())))
            .collect();
        if !parent_of.contains_key(&wanted) {
            return Err(OverseerError::ValidationError(format!(
                "{} holds no entry {} to go under",
                list.name, wanted
            )));
        }
        let own = crate::addressing::key_of(entry, key).unwrap_or_default();
        // Up from the new parent: meeting the entry means it would be under itself. A chain
        // that loops without meeting it is a cycle already in the file, and ends there.
        let mut seen = std::collections::HashSet::new();
        let mut here = wanted;
        while seen.insert(here.clone()) {
            if here == own {
                return Err(OverseerError::ValidationError(format!(
                    "{} cannot go under itself or its own branch",
                    own
                )));
            }
            match parent_of.get(&here) {
                Some(up) if !up.is_empty() => here = up.clone(),
                _ => break,
            }
        }
        Ok(())
    }

    /// Set a value, as a `set` action would.
    pub fn assign_value(
        nodes: &mut Vec<OverseerNode>,
        target: &str,
        value: OverseerValue,
    ) -> Result<(), OverseerError> {
        // Not said to have acted until something is: `set_value` notes a value that moves, and a
        // day made written notes itself. A value written again moves nothing, and said to have
        // acted it reached nothing through the graph and had the document worked out whole.
        Self::make_days_written(nodes, &[], target);
        Self::set_value(nodes, &[], target, value)
    }
}
