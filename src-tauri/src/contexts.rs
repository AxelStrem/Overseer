//! Contexts: names whose value stacks down the hierarchy.
//!
//! `context theme { - accent = #2563eb }` declares a value for everything inside the container it
//! is written in, and a `context theme { - accent = red }` nearer down overrides it for what is
//! inside *that* container, the way an instance overrides its template: a named element replaces
//! the one it matches, `+` adds one, `base=` starts from another node altogether. Two declarations
//! of one name in the same container merge in the order they are written.
//!
//! A declaration is kept exactly as it was written - it is the document's text, and the writer
//! gives it back as such. What a container *sees* is worked out here and put in front of its
//! children as a copy marked `CONTEXT_COPY`: the context from above with every declaration of the
//! container merged onto it. A container is given a copy of each context it declares, and of each
//! context whose formulas read one of those, so that a context's formulas are worked out where
//! what they read changes: a theme whose `line` is derived from `text` follows a nearer `text`,
//! and `context mode = "dark"` re-derives every theme below it. A context that reads nothing
//! declared there is the same as the copy above, and a lookup climbs on to that one - an entry
//! whose template declares one context carries one copy, not one of every context in view.
//!
//! The same holds inside a copy: it keeps only the keys its container changes - those declared
//! there, those whose formulas read one of them or a context that changed - and what those read.
//! A key it leaves out has the value of the copy above, where a read climbs on to, and which the
//! page's stylesheet hands down: a comment that says one backdrop does not carry the whole theme,
//! once for each comment. A key that reads a name of the document stays only where that name could
//! be another thing here than at the copy above - where a node of that name stands on one of the
//! levels walked down since that copy - or where it reads from where it stands, with a relative
//! step or a function such as `depth()`; anything else it reads is found the same from either copy.
//! A copy stays whole where there is nothing to climb on to, or where a `base=` starts it over.
//!
//! An entry of a list holds no declaration it took unchanged from the list's template: every
//! comment of a tracker would otherwise carry the same `context theme` its template writes. The
//! walk that works the copies out takes such a declaration out of each entry first, and then works
//! the entry's copies out from the template's, found as `append` finds the template it makes an
//! entry from. One the entry changed, in a `context` block of its own, stays where it is, and an
//! entry with more stacked on its template keeps all of its own. An opened entry and one an action
//! has just made are given the same shape by the same walk, and the writer, which leaves out what
//! an entry took from its template, finds the same text to write either way.
//!
//! Being first among its container's children, a copy is what a formula reading `theme/accent`
//! meets as it climbs from where it is - the existing lookup, with nothing taught about contexts
//! but to leave them out of searches that go *down* into other containers, where a copy would be
//! some other container's context. Nothing else counts a context among a container's contents:
//! not a method chain over it, not the page, not the file.
//!
//! A view of a calendar - a calendar with `of=` - draws the calendar's own days, and its `entry=`
//! template may declare contexts for the days it draws: a heatmap's squares with a backdrop of their
//! own. Those are worked out on each day the view shows, as though the day declared them, and held
//! in a copy of their own after the day's own copies - a `context` copy named `_view_context@<n>`,
//! marked with the view's address (`VIEW_CONTEXT`), holding the copies. Nothing looks into it but
//! the page drawing the day in that view: a lookup from the day meets the day's own copies, and the
//! calendar draws the day as though the view's were not there.
//!
//! Above a document's top is the environment - the user's theme and mode, see `environment` - which
//! is seen there as though declared before anything the document declares. Its names are the
//! document's only until the document uses one for something else: a field named `mode` hides the
//! environment's `mode` from what is inside it, where a context the document declares itself would
//! be refused, since a document that never asked for a theme cannot be told its names are taken.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use std::collections::HashMap;
use std::rc::Rc;

/// The type a declaration is written with.
pub const CONTEXT: &str = "context";

pub use crate::marks::CONTEXT_COPY;

/// The marks a chip in text can be written with, `<#key>`, `<@key>` and the rest: each reads the
/// lists of a vocabulary that names them with that mark in front of their paths, and a path with
/// none answers `#`. They are the ones markdown leaves as text, escaped, rather than taking them
/// for HTML or an address.
pub const CHIP_MARKS: &[char] = &['#', '@', '$', ':', '%', '~', '^', '+'];

/// The name of the context the page draws chips from, and of the parameter a field names its own
/// vocabulary with.
pub const VOCABULARY: &str = "vocabulary";

/// The texts a node names a vocabulary's lists in: a field's own `vocabulary`, or a
/// `context vocabulary`'s value and the value of each element of its block - which is how layers
/// written on one container each add their own lists, merged as any block context is. Each is a
/// comma-separated list of paths, any of them with a mark in front (see `CHIP_MARKS`).
pub fn vocabulary_texts(node: &OverseerNode) -> Vec<&str> {
    fn text<'a>(node: &'a OverseerNode, key: &str) -> Option<&'a str> {
        let said = if key == "value" {
            node.parameters.get(marks::COMPUTED_VALUE).or_else(|| node.parameters.get("value"))
        } else {
            node.parameters.get(key)
        };
        match said {
            Some(OverseerValue::String(text)) => Some(text.as_str()),
            _ => None,
        }
    }
    if is_context(node) && node.name == VOCABULARY {
        let mut texts: Vec<&str> = text(node, "value").into_iter().collect();
        fn elements<'a>(nodes: &'a [OverseerNode], out: &mut Vec<&'a OverseerNode>) {
            for node in nodes {
                if crate::addressing::is_wrapper(node) {
                    elements(&node.children, out);
                } else {
                    out.push(node);
                }
            }
        }
        let mut found = Vec::new();
        elements(&node.children, &mut found);
        texts.extend(found.into_iter().filter_map(|element| text(element, "value")));
        texts
    } else {
        text(node, VOCABULARY).into_iter().collect()
    }
}

/// The path of a list as a vocabulary writes it, without the mark in front.
pub fn unmarked(path: &str) -> &str {
    let path = path.trim();
    path.strip_prefix(|m| CHIP_MARKS.contains(&m)).map(str::trim).unwrap_or(path)
}

/// Whether a node is a context: a declaration as written, or a copy worked out from them.
pub fn is_context(node: &OverseerNode) -> bool {
    node.node_type == CONTEXT
}

/// Whether a node is a copy worked out here, rather than a declaration the document wrote.
pub fn is_copy(node: &OverseerNode) -> bool {
    is_context(node)
        && matches!(
            node.parameters.get(CONTEXT_COPY),
            Some(OverseerValue::Boolean(true))
        )
}

/// Whether a node is a declaration as the document wrote it. Its formulas are not worked out
/// where it stands: they are worked out in the copies, where they mean something.
pub fn is_declaration(node: &OverseerNode) -> bool {
    is_context(node) && !is_copy(node)
}

/// Whether anything in the tree holds a copy - the writer's question.
pub fn holds_a_copy(nodes: &[OverseerNode]) -> bool {
    nodes
        .iter()
        .any(|node| is_copy(node) || holds_a_copy(&node.children))
}

/// Take every copy out of the tree.
pub fn leave_out_copies(nodes: &mut Vec<OverseerNode>) {
    if !holds_a_copy(nodes) {
        return;
    }
    nodes.retain(|node| !is_copy(node));
    for node in nodes.iter_mut() {
        leave_out_copies(&mut node.children);
    }
}

/// Whether the tree declares any context at all. Most documents do not, and pay only this walk.
fn declares_any(nodes: &[OverseerNode]) -> bool {
    nodes
        .iter()
        .any(|node| is_context(node) || declares_any(&node.children))
}

/// One name a container sees: its worked-out node, whether the document declared it rather than
/// only the environment, and what its formulas read.
#[derive(Clone)]
struct Seen {
    name: String,
    node: OverseerNode,
    declared: bool,
    reads: Reads,
    /// The same for each of the node's children, in order.
    key_reads: Vec<Reads>,
}

/// What a node's formulas read, as far as a copy needs to know: the words that could name
/// something, and whether any formula reads from where it stands - a relative step, or a function
/// whose answer depends on the place it is called from.
#[derive(Clone, Default)]
struct Reads {
    words: Vec<String>,
    here: bool,
}

/// What a container sees, by name, in the order the names were first declared. Shared, for every
/// container walked starts from what the one around it sees, and a theme is dozens of nodes.
type Visible = Vec<Rc<Seen>>;

fn visible<'a>(seen: &'a Visible, name: &str) -> Option<&'a OverseerNode> {
    seen.iter().find(|s| s.name == name).map(|s| &s.node)
}

fn set_visible(seen: &mut Visible, name: &str, node: OverseerNode, declared: bool) {
    let mut reads = Reads::default();
    reads_of(&node, &mut reads);
    let key_reads = node
        .children
        .iter()
        .map(|key| {
            let mut reads = Reads::default();
            reads_of(key, &mut reads);
            reads
        })
        .collect();
    let slot = seen.iter_mut().find(|s| s.name == name);
    let declared = declared || slot.as_ref().is_some_and(|s| s.declared);
    let worked_out = Rc::new(Seen {
        name: name.to_string(),
        node,
        declared,
        reads,
        key_reads,
    });
    match slot {
        Some(slot) => *slot = worked_out,
        None => seen.push(worked_out),
    }
}

/// The functions whose answer depends on where they are called from: the element, cell or tree
/// entry the formula stands in.
const PLACED: &[&str] = &["index", "date", "depth", "row", "column", "cells", "at"];

/// What the formulas in a node read: every word they are written with that could name something -
/// a name, or a step of an address - and whether one reads from where it stands. A quoted string
/// names nothing, nor does a method or a function called by name. A word written with a hyphen
/// counts whole and in its parts, for `a-b` may be a subtraction. More words than the names a
/// formula reads cost at most a key kept that was not needed, never a value worked out in the
/// wrong place.
fn reads_of(node: &OverseerNode, out: &mut Reads) {
    for value in node.parameters.values() {
        if let OverseerValue::Formula(text) = value {
            formula_reads(text, out);
        }
    }
    for child in &node.children {
        reads_of(child, out);
    }
}

fn formula_reads(text: &str, out: &mut Reads) {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let add = |found: &str, out: &mut Reads| {
        if !found.is_empty() && !out.words.iter().any(|w| w == found) {
            out.words.push(found.to_string());
        }
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            // A string runs to the next quote not escaped with `\`, as the formula parser reads it.
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            continue;
        }
        if c == '.' && matches!(chars.get(i + 1), Some('.') | Some('/')) {
            out.here = true;
        }
        if !word(c) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && word(chars[i]) {
            i += 1;
        }
        let found: String = chars[start..i].iter().collect();
        let before = chars[..start].iter().rev().find(|c| !c.is_whitespace());
        let after = chars[i..].iter().find(|c| !c.is_whitespace());
        // `.name` after anything but `..` is a method; a step of `../name` comes after a slash.
        let method = before == Some(&'.') && !(start >= 2 && chars[start - 2] == '.');
        let called = after == Some(&'(');
        if called && !method && PLACED.contains(&found.as_str()) {
            out.here = true;
        }
        if method || called {
            continue;
        }
        add(&found, out);
        if found.contains('-') {
            for part in found.split('-') {
                add(part, out);
            }
        }
    }
}

/// The names a container is to carry copies of: those it declares, and every context that reads
/// one of them, or reads a context that does, and so on.
fn changed_here(here: &Visible, declared: &[&OverseerNode]) -> Vec<bool> {
    let mut changed: Vec<bool> = here
        .iter()
        .map(|s| declared.iter().any(|d| d.name == s.name))
        .collect();
    loop {
        let mut grew = false;
        for (index, seen) in here.iter().enumerate() {
            if changed[index] {
                continue;
            }
            let reads_one = here
                .iter()
                .zip(&changed)
                .any(|(other, &is)| is && seen.reads.words.iter().any(|w| *w == other.name));
            if reads_one {
                changed[index] = true;
                grew = true;
            }
        }
        if !grew {
            return changed;
        }
    }
}

/// The names of a declaration's keys, looked through wrappers.
fn key_names<'a>(nodes: &'a [OverseerNode], out: &mut Vec<&'a str>) {
    for node in nodes {
        if crate::addressing::is_wrapper(node) {
            key_names(&node.children, out);
        } else {
            out.push(&node.name);
        }
    }
}

/// Which keys of a context a container's copy keeps, one for each child of the context. See the
/// top of this file for what and why. `changed` names the contexts the container changes, `here`
/// is all it sees, and `between` the names on the levels walked since the copy above - those a
/// read from this copy could find where a read from that one finds something else.
fn keys_held(
    context: &Seen,
    declared: &[&OverseerNode],
    changed: &[&str],
    here: &Visible,
    between: &Between,
) -> Vec<bool> {
    let keys = &context.node.children;
    let mut said = Vec::new();
    for declaration in declared.iter().filter(|d| d.name == context.name) {
        key_names(&declaration.children, &mut said);
    }
    let is_key = |word: &str| keys.iter().any(|key| key.name == word);
    let mut held: Vec<bool> = keys
        .iter()
        .zip(&context.key_reads)
        .map(|(key, reads)| {
            key.name.is_empty()
                || said.contains(&key.name.as_str())
                || reads.here
                || reads.words.iter().any(|word| {
                    changed.contains(&word.as_str())
                        || (!(is_key(word) || here.iter().any(|seen| seen.name == *word))
                            && between.contains(word))
                })
        })
        .collect();
    // What reads a key that changed has changed, and so on.
    loop {
        let mut grew = false;
        for index in 0..keys.len() {
            let reads_one = context.key_reads[index]
                .words
                .iter()
                .any(|word| keys.iter().zip(&held).any(|(key, &is)| is && key.name == *word));
            if !held[index] && reads_one {
                held[index] = true;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    // What a kept key reads is found beside it. That is no change: what reads *that* can go.
    loop {
        let mut grew = false;
        for index in 0..keys.len() {
            if !held[index] {
                continue;
            }
            for (other, key) in keys.iter().enumerate() {
                if !held[other] && context.key_reads[index].words.iter().any(|word| *word == key.name) {
                    held[other] = true;
                    grew = true;
                }
            }
        }
        if !grew {
            return held;
        }
    }
}

/// What a container's copy of a context holds. `above` is what it sees from above, and `between`
/// the names on the levels walked since the copy above - see `keys_held`.
fn copy_of(
    context: &Seen,
    declared: &[&OverseerNode],
    changed: &[&str],
    here: &Visible,
    above: &Visible,
    between: &Between,
) -> OverseerNode {
    let starts_over = declared
        .iter()
        .any(|d| d.name == context.name && d.parameters.contains_key("base"));
    if starts_over || visible(above, &context.name).is_none() {
        return context.node.clone();
    }
    let mut held = keys_held(context, declared, changed, here, between).into_iter();
    let mut copy = context.node.clone();
    copy.children.retain(|_| held.next().unwrap_or(true));
    copy
}

/// What the walk found to do, done once it is over: the tree is only read while it walks, so that
/// a `base=` can be looked up in it.
#[derive(Default)]
struct Work {
    /// Where copies go - the indices of a container from the top, empty for the document itself -
    /// the copies, in the order they are put among its children, and whether after them.
    copies: Vec<(Vec<usize>, Vec<OverseerNode>, bool)>,
    /// Nodes refused, and why.
    refused: Vec<(Vec<usize>, String)>,
    /// The one container worked out, when only one is - see `resolve_contexts_within`: nothing
    /// off the way down to it is walked.
    only: Option<Vec<usize>>,
}

/// Work out what every container sees, and put it in front of the container's children.
///
/// Run on a tree whose templates are instantiated, so that a context an entry's template declares
/// is there in every entry. Run again on the same tree it does the same: the copies of the last
/// time are taken out first, and everything is worked out again from the declarations.
pub fn resolve_contexts(nodes: &mut Vec<OverseerNode>) {
    leave_out_copies(nodes);
    let mut environment = crate::environment::declarations();
    crate::environment::with_icons(&mut environment, crate::environment::reads_icons(nodes));
    if environment.is_empty() && !declares_any(nodes) {
        return;
    }
    // The environment is worked out as the settings document's own top would be: each declaration
    // merged onto those before it. Its `base=` names a file, so there is no tree to look it up in.
    let mut seen = Visible::new();
    for declaration in &environment {
        let worked_out = override_with(&[], visible(&seen, &declaration.name), declaration);
        set_visible(&mut seen, &declaration.name, worked_out, false);
    }
    let given = leave_out_what_entries_took(nodes, None);
    let mut work = Work::default();
    let at_the_top = !seen.is_empty();
    let mut way = Way { given: Some(&given), ..Way::default() };
    walk_scope(nodes, nodes, &Vec::new(), &mut seen, at_the_top, &mut work, &mut way, Taken::default(), Views::None);

    for (at, why) in work.refused {
        if let Some(node) = node_at_mut(nodes, &at) {
            node.parameters.insert(
                crate::bases::ERROR.to_string(),
                OverseerValue::String(why),
            );
        }
    }
    // Deepest first: putting copies in front of a container's children moves the place of every
    // child in it, and with it the indices recorded for any container below.
    for (at, copies, after) in work.copies.into_iter().rev() {
        let children = if at.is_empty() {
            Some(&mut *nodes)
        } else {
            node_at_mut(nodes, &at).map(|node| &mut node.children)
        };
        if let Some(children) = children {
            if after {
                children.extend(copies);
            } else {
                children.splice(0..0, copies);
            }
        }
    }
}

/// The same for one container and what is inside it, the rest of the tree left as it stands.
///
/// For an entry an action has just made. It is made from its template as the template's file was
/// read - for a project tracker, the library's - where nothing worked its contexts out, so it
/// holds the declarations and none of the copies a whole work-out gives every entry. The page
/// applies a change by the index of the node it is about, so the same text held in two shapes
/// sent changes two places along: a project item's Talk button drew as one labelled "moved".
/// Only the way down to the container is walked, for what it sees from above.
pub fn resolve_contexts_within(nodes: &mut Vec<OverseerNode>, at: &[usize]) {
    // A calendar's day is drawn with the contexts of the views showing it as well, which the walk
    // below gives it from the calendar - see `view_contexts_of`.
    let a_day = at
        .split_last()
        .is_some_and(|(_, above)| !above.is_empty() && node_at_mut(nodes, above).is_some_and(|n| n.node_type == "calendar"));
    let Some(container) = node_at_mut(nodes, at) else {
        return;
    };
    leave_out_copies(&mut container.children);
    let given = leave_out_what_entries_took(nodes, Some(at));
    let Some(container) = node_at_mut(nodes, at) else {
        return;
    };
    // An entry whose declarations are all its template's holds none of them by now.
    if !a_day && !declares_any(&container.children) && given.values().all(Vec::is_empty) {
        return;
    }
    let mut environment = crate::environment::declarations();
    crate::environment::with_icons(&mut environment, crate::environment::reads_icons(nodes));
    let mut seen = Visible::new();
    for declaration in &environment {
        let worked_out = override_with(&[], visible(&seen, &declaration.name), declaration);
        set_visible(&mut seen, &declaration.name, worked_out, false);
    }
    let mut work = Work { only: Some(at.to_vec()), ..Work::default() };
    let at_the_top = !seen.is_empty();
    let mut way = Way { given: Some(&given), ..Way::default() };
    walk_scope(nodes, nodes, &Vec::new(), &mut seen, at_the_top, &mut work, &mut way, Taken::default(), Views::None);
    let within = |place: &Vec<usize>| place.starts_with(at);
    for (place, why) in work.refused.into_iter().filter(|(place, _)| within(place)) {
        if let Some(node) = node_at_mut(nodes, &place) {
            node.parameters.insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        }
    }
    // Deepest first, as above. The containers on the way down hold their copies already.
    for (place, copies, after) in work.copies.into_iter().filter(|(place, _, _)| within(place)).rev() {
        if let Some(node) = node_at_mut(nodes, &place) {
            if after {
                node.children.extend(copies);
            } else {
                node.children.splice(0..0, copies);
            }
        }
    }
}

/// The declarations the entries of a list take from its template, by the list's template: the file
/// mounted where the list stands, if it stands in a mount, and the path its `entry=` names.
type Given = HashMap<(Option<String>, String), Vec<OverseerNode>>;

/// Take out of every entry of a list the declarations it took unchanged from the list's template,
/// and give back what each template declares, for the walk to work the entries' copies out from.
/// With `only`, only the entries in that container or around it, as `resolve_contexts_within`
/// walks; the lists on the way down to it are still found.
fn leave_out_what_entries_took(nodes: &mut [OverseerNode], only: Option<&[usize]>) -> Given {
    let mut given = Given::new();
    let mut taken = Vec::new();
    find_taken(nodes, nodes, &mut Vec::new(), None, only, &mut given, &mut taken);
    // Last first: taking a node out moves the places of the nodes after it, never of those before.
    taken.sort_unstable_by(|a, b| b.cmp(a));
    for place in taken {
        let Some((last, entry)) = place.split_last() else { continue };
        if let Some(entry) = node_at_mut(nodes, entry) {
            if *last < entry.children.len() {
                entry.children.remove(*last);
            }
        }
    }
    given
}

fn find_taken(
    root: &[OverseerNode],
    children: &[OverseerNode],
    at: &mut Vec<usize>,
    mount: Option<&str>,
    only: Option<&[usize]>,
    given: &mut Given,
    taken: &mut Vec<Vec<usize>>,
) {
    for (index, node) in children.iter().enumerate() {
        if is_context(node) || node.node_type == "on" || crate::resolver::not_worked_out(node) {
            continue;
        }
        at.push(index);
        if only.is_none_or(|only| only.starts_with(at) || at.starts_with(only)) {
            let mount = mounted_at(node).or(mount);
            if let Some(key) = template_key(node, mount) {
                let declarations = given
                    .entry(key)
                    .or_insert_with_key(|(_, path)| template_declarations(root, at, path));
                for (place, entry) in node.children.iter().enumerate() {
                    if declarations.is_empty() || !takes_from_template(entry) {
                        continue;
                    }
                    at.push(place);
                    if only.is_none_or(|only| at.starts_with(only)) {
                        for (child_place, child) in entry.children.iter().enumerate() {
                            let unchanged = is_declaration(child)
                                && declarations.iter().any(|d| same_text(d, child));
                            if unchanged {
                                let mut place = at.clone();
                                place.push(child_place);
                                taken.push(place);
                            }
                        }
                    }
                    at.pop();
                }
            }
            find_taken(root, &node.children, at, mount, only, given, taken);
        }
        at.pop();
    }
}

/// The file a mount reads, which the templates of the lists inside it are found in.
fn mounted_at(node: &OverseerNode) -> Option<&str> {
    match node.parameters.get(marks::MOUNT_FILE) {
        Some(OverseerValue::String(file)) if node.node_type == "mount" => Some(file.as_str()),
        _ => None,
    }
}

/// What a list's template is known by in `Given`, for a list made from a template.
fn template_key(list: &OverseerNode, mount: Option<&str>) -> Option<(Option<String>, String)> {
    if list.node_type != "list" {
        return None;
    }
    match list.parameters.get("entry") {
        Some(OverseerValue::Template(path)) => Some((mount.map(str::to_string), path.clone())),
        _ => None,
    }
}

/// The declarations written in a list's template, found as `append` finds the template it makes an
/// entry from - in the file mounted where the list stands, else in the document - or else in the
/// file its path names. A name the template declares twice is left out: an entry that changes one
/// of the two could not then be told from one that took both, and keeps both.
fn template_declarations(root: &[OverseerNode], list_at: &[usize], path: &str) -> Vec<OverseerNode> {
    let Some(template) = template_of_list(root, list_at, path) else { return Vec::new() };
    let declared: Vec<&OverseerNode> = template.children.iter().filter(|c| is_declaration(c)).collect();
    declared
        .iter()
        .filter(|d| declared.iter().filter(|other| other.name == d.name).count() == 1)
        .map(|d| (*d).clone())
        .collect()
}

/// Give the entry at `entry_at` back the declaration of `name` it took unchanged from its list's
/// template and was left without, for a write that reaches into it: the write changes the entry's
/// own copy, as it did before the entry was left without one, and the writer says what changed in
/// the entry's block. Says whether one was given back.
pub fn bring_back(nodes: &mut [OverseerNode], entry_at: &[usize], name: &str) -> bool {
    let Some((_, list_at)) = entry_at.split_last() else { return false };
    let declaration = {
        let mut mount = None;
        let mut level: &[OverseerNode] = nodes;
        let mut list = None;
        for &place in list_at {
            let Some(node) = level.get(place) else { return false };
            mount = mounted_at(node).or(mount);
            list = Some(node);
            level = &node.children;
        }
        let Some(key) = list.and_then(|list| template_key(list, mount)) else { return false };
        let Some(entry) = level.get(entry_at[entry_at.len() - 1]) else { return false };
        let holds = entry.children.iter().any(|c| is_declaration(c) && c.name == name);
        if holds || !takes_from_template(entry) {
            return false;
        }
        if !template_declarations(nodes, list_at, &key.1).iter().any(|d| d.name == name) {
            return false;
        }
        let Some(template) = template_of_list(nodes, list_at, &key.1) else { return false };
        let Some(at) = template.children.iter().position(|c| is_declaration(c) && c.name == name) else {
            return false;
        };
        // Where an entry made now would hold it: after the template's child before it.
        let before = template.children[..at].iter().rev().find(|c| !is_declaration(c)).map(|c| c.name.clone());
        (template.children[at].clone(), before)
    };
    let (mut declaration, before) = declaration;
    crate::resolver::mark_as_template_copy(&mut declaration);
    let Some(entry) = node_at_mut(nodes, entry_at) else { return false };
    // After the copies, which a lookup is to meet first.
    let after_copies = entry.children.iter().take_while(|c| is_copy(c)).count();
    let place = before
        .and_then(|name| entry.children.iter().position(|c| !is_context(c) && c.name == name))
        .map_or(after_copies, |found| found + 1);
    entry.children.insert(place, declaration);
    true
}

/// The same for an address nothing answers to: the entry nearest the end of it that holds no
/// declaration of the next step's name, and is given it back. Says whether one was.
pub fn bring_back_on_the_way(nodes: &mut [OverseerNode], address: &str) -> bool {
    let mut held = address;
    while let Some(holder) = crate::addressing::parent_address(held) {
        let step = &held[holder.len() + 1..];
        if let Some(at) = indices_of(nodes, holder) {
            if bring_back(nodes, &at, step) {
                return true;
            }
        }
        held = holder;
    }
    false
}

fn template_of_list(root: &[OverseerNode], list_at: &[usize], path: &str) -> Option<OverseerNode> {
    crate::actions::ActionExecutor::template_for(root, list_at, &crate::bases::short(path))
        .or_else(|| crate::bases::find(root, path))
}

/// The child indices from the top of the node at an address.
fn indices_of(nodes: &[OverseerNode], address: &str) -> Option<Vec<usize>> {
    let wanted: *const OverseerNode = crate::addressing::find(nodes, address)?;
    fn look(nodes: &[OverseerNode], wanted: *const OverseerNode, trail: &mut Vec<usize>) -> bool {
        for (index, node) in nodes.iter().enumerate() {
            trail.push(index);
            if std::ptr::eq(node, wanted) || look(&node.children, wanted, trail) {
                return true;
            }
            trail.pop();
        }
        false
    }
    let mut trail = Vec::new();
    look(nodes, wanted, &mut trail).then_some(trail)
}

/// Whether an entry is made from its list's template alone, and so holds what that template holds.
fn takes_from_template(entry: &OverseerNode) -> bool {
    entry.node_type != "-"
        && !crate::resolver::not_worked_out(entry)
        && matches!(entry.parameters.get(marks::FROM_TEMPLATE), Some(OverseerValue::Boolean(true)))
        && !entry.parameters.contains_key(crate::bases::STACKED)
}

/// Whether two nodes say the same: their names, types and written parameters, and their children
/// in order, whatever the engine has marked on either.
fn same_text(a: &OverseerNode, b: &OverseerNode) -> bool {
    fn written(node: &OverseerNode) -> Vec<(&str, &OverseerValue)> {
        let mut written: Vec<(&str, &OverseerValue)> = node
            .parameters
            .iter()
            .filter(|(key, _)| !key.starts_with('_'))
            .map(|(key, value)| (key.as_str(), value))
            .collect();
        written.sort_unstable_by_key(|(key, _)| *key);
        written
    }
    a.name == b.name
        && a.node_type == b.node_type
        && a.authored_plus == b.authored_plus
        && a.children.len() == b.children.len()
        && written(a) == written(b)
        && a.children.iter().zip(&b.children).all(|(a, b)| same_text(a, b))
}

/// The declarations a container is worked out from: its own, and for an entry those it takes from
/// its template, in the template's order with each it changed in place of the template's, then
/// those only it declares.
fn declarations_of<'a>(level: &[(Vec<usize>, &'a OverseerNode)], takes: &'a [OverseerNode]) -> Vec<&'a OverseerNode> {
    let own: Vec<&'a OverseerNode> = level
        .iter()
        .map(|(_, node)| *node)
        // Not a copy: a walk of one container meets those the containers above it already hold.
        .filter(|node| is_declaration(node))
        .collect();
    if takes.is_empty() {
        return own;
    }
    let mut declared: Vec<&'a OverseerNode> = Vec::with_capacity(takes.len() + own.len());
    for taken in takes {
        let changed: Vec<&'a OverseerNode> = own.iter().copied().filter(|o| o.name == taken.name).collect();
        if changed.is_empty() {
            declared.push(taken);
        } else {
            declared.extend(changed);
        }
    }
    declared.extend(own.iter().copied().filter(|o| !takes.iter().any(|t| t.name == o.name)));
    declared
}

fn node_at_mut<'a>(nodes: &'a mut [OverseerNode], at: &[usize]) -> Option<&'a mut OverseerNode> {
    let (first, rest) = at.split_first()?;
    let mut node = nodes.get_mut(*first)?;
    for index in rest {
        node = node.children.get_mut(*index)?;
    }
    Some(node)
}

/// The nodes of one container's level, looked through its wrappers - an unnamed div or tab, an
/// unnamed instance - with the indices of each from the top. A context written in a wrapper is
/// the container's, as anything else written there is: a wrapper adds no step to any address, and
/// putting one in or taking it out changes nothing a formula means.
fn level_of<'a>(
    children: &'a [OverseerNode],
    at: &[usize],
    out: &mut Vec<(Vec<usize>, &'a OverseerNode)>,
) {
    for (index, child) in children.iter().enumerate() {
        let mut here = at.to_vec();
        here.push(index);
        if crate::addressing::is_wrapper(child) && !is_context(child) {
            level_of(&child.children, &here, out);
        } else {
            out.push((here, child));
        }
    }
}

/// The way down to the container being walked: the names on each level of it, the top's first,
/// and where each context's copy nearest above was put - the place in `levels` of the container
/// that holds it. What a copy keeps depends on the names between the two.
#[derive(Default)]
struct Way<'a> {
    levels: Vec<Vec<&'a str>>,
    copied: Vec<(String, usize)>,
    /// What the templates of the lists declare - see `leave_out_what_entries_took`.
    given: Option<&'a Given>,
}

/// What a container takes from a template: `own`, the declarations it takes as an entry of a list;
/// `entries`, those its entries take, it being a list; and the file mounted where it stands.
#[derive(Clone, Copy, Default)]
struct Taken<'a> {
    own: &'a [OverseerNode],
    entries: &'a [OverseerNode],
    mount: Option<&'a str>,
}

impl Way<'_> {
    /// The names on the levels walked since the copy of `name` above, this one's included.
    ///
    /// Asked of, not gathered: a level can be a list of thousands of entries, and gathering and
    /// sorting its names for the copy in each entry cost the square of the list - most of the
    /// time drums.os, two and a half thousand records, took to open. A copy asks only about the
    /// few words its keys read, and most copies about none.
    fn since(&self, name: &str) -> Between<'_> {
        let from = self
            .copied
            .iter()
            .rev()
            .find(|(copied, _)| copied == name)
            .map_or(0, |(_, place)| place + 1);
        Between(&self.levels[from.min(self.levels.len())..])
    }
}

/// The names on some levels of the way down - see `Way::since`.
struct Between<'w>(&'w [Vec<&'w str>]);

impl Between<'_> {
    fn contains(&self, word: &str) -> bool {
        self.0.iter().any(|level| level.contains(&word))
    }
}

/// The contexts a view's own `entry=` declares for the days it shows, with the view's address.
type ViewContexts = (String, Vec<OverseerNode>);

/// The views a container's walk is to know of: those of a calendar, whose children are its days,
/// or those showing one day, each with its place among the calendar's - see the top of this file.
enum Views<'v> {
    None,
    OfCalendar(&'v [ViewContexts]),
    OfDay(Vec<(usize, &'v ViewContexts)>),
}

/// What each view showing this calendar declares in its own `entry=` beyond what the days'
/// template does, for the views that declare anything. The views are read off a day's marks,
/// `_in_view@<view>`, which every day of a calendar with views carries for each.
fn view_contexts_of(root: &[OverseerNode], calendar: &OverseerNode) -> Vec<ViewContexts> {
    if calendar.node_type != "calendar" || calendar.parameters.contains_key("of") {
        return Vec::new();
    }
    let Some(day) = calendar.children.iter().find(|day| crate::addressing::date_of(&day.name).is_some()) else {
        return Vec::new();
    };
    let mut views: Vec<&str> = day
        .parameters
        .keys()
        .filter_map(|key| key.strip_prefix(marks::IN_VIEW_OF))
        .collect();
    views.sort_unstable();
    let mut out = Vec::new();
    for at in views {
        let Some(view) = crate::addressing::find(root, at) else { continue };
        let Ok(Some((own, days))) = crate::resolver::view_template(view, calendar, root) else { continue };
        let theirs: Vec<&OverseerNode> = days.children.iter().filter(|c| is_declaration(c)).collect();
        let declared: Vec<OverseerNode> = own
            .children
            .iter()
            .filter(|c| is_declaration(c) && !theirs.iter().any(|t| same_text(t, c)))
            .cloned()
            .collect();
        if !declared.is_empty() {
            out.push((at.to_string(), declared));
        }
    }
    out
}

/// The copy a day holds of what one view declares for it - see the top of this file. `here` is
/// what the day sees itself, and `names` the names on the day's own level.
fn view_copy(
    root: &[OverseerNode],
    place: usize,
    view_at: &str,
    declarations: &[OverseerNode],
    here: &Visible,
    names: &[Vec<&str>],
) -> OverseerNode {
    let declared: Vec<&OverseerNode> = declarations.iter().collect();
    let mut viewed = here.clone();
    for declaration in &declared {
        let worked_out = override_with(root, visible(&viewed, &declaration.name), declaration);
        set_visible(&mut viewed, &declaration.name, worked_out, true);
    }
    let carried = changed_here(&viewed, &declared);
    let changed: Vec<&str> = viewed
        .iter()
        .zip(&carried)
        .filter(|(_, &carry)| carry)
        .map(|(seen, _)| seen.name.as_str())
        .collect();
    let between = Between(names);
    let mut holder = OverseerNode::new_with_type(CONTEXT.to_string(), Some(format!("{}@{}", marks::VIEW_CONTEXT, place)));
    holder.children = viewed
        .iter()
        .zip(&carried)
        .filter(|(_, &carry)| carry)
        .map(|(seen_here, _)| copy_of(seen_here, &declared, &changed, &viewed, here, &between))
        .collect();
    holder.parameters.insert(CONTEXT_COPY.to_string(), OverseerValue::Boolean(true));
    holder.parameters.insert(marks::VIEW_CONTEXT.to_string(), OverseerValue::String(view_at.to_string()));
    holder
}

/// Whether a node is the copy a calendar's day holds of what a view declares for it.
pub fn is_view_copy(node: &OverseerNode) -> bool {
    is_copy(node) && node.parameters.contains_key(marks::VIEW_CONTEXT)
}

/// One container: `children` are its children, `at` where it is.
#[allow(clippy::too_many_arguments)]
fn walk_scope<'a>(
    root: &[OverseerNode],
    children: &'a [OverseerNode],
    at: &Vec<usize>,
    seen: &mut Visible,
    always: bool,
    work: &mut Work,
    way: &mut Way<'a>,
    taken: Taken<'a>,
    views: Views<'_>,
) {
    let mut level = Vec::new();
    level_of(children, at, &mut level);
    way.levels.push(
        level
            .iter()
            .filter(|(_, node)| !node.name.is_empty() && !is_context(node))
            .map(|(_, node)| node.name.as_str())
            .collect(),
    );
    let depth = way.levels.len() - 1;
    let copied_before = way.copied.len();

    let declared = declarations_of(&level, taken.own);
    let mut here: Visible = seen.clone();
    // Where the document declares nothing, the copies above serve: but at its top there is nothing
    // above, and the environment is seen there only by being put there.
    if !declared.is_empty() || always {
        for declaration in &declared {
            let worked_out = override_with(root, visible(&here, &declaration.name), declaration);
            set_visible(&mut here, &declaration.name, worked_out, true);
        }
        // At the top every name is copied: there is nothing above for a lookup to climb on to.
        let carried = if always {
            vec![true; here.len()]
        } else {
            changed_here(&here, &declared)
        };
        let changed = here
            .iter()
            .zip(&carried)
            .filter(|(_, &carry)| carry)
            .map(|(seen, _)| seen.name.as_str())
            .collect::<Vec<_>>();
        let copies = here
            .iter()
            .zip(&carried)
            .filter(|(_, &carry)| carry)
            .map(|(seen_here, _)| {
                if always {
                    seen_here.node.clone()
                } else {
                    let between = way.since(&seen_here.name);
                    copy_of(seen_here, &declared, &changed, &here, seen, &between)
                }
            })
            .collect::<Vec<_>>();
        for name in &changed {
            way.copied.push((name.to_string(), depth));
        }
        // A copy goes first so that a lookup meets it before the declaration of the same name.
        // With no declaration here - only the environment, at the top of a document that declares
        // nothing - nothing shares its name, and it goes last, where it moves no node's place.
        work.copies.push((at.clone(), copies, declared.is_empty()));
    }
    // After the day's own copies, which are put in front of everything after this - see
    // `resolve_contexts` - and so before everything else among its children.
    if let Views::OfDay(shown) = &views {
        let copies = shown
            .iter()
            .map(|(place, (view_at, declarations))| {
                view_copy(root, *place, view_at, declarations, &here, &way.levels[depth..])
            })
            .collect::<Vec<_>>();
        if !copies.is_empty() {
            work.copies.push((at.clone(), copies, false));
        }
    }

    for (place, node) in &level {
        if is_context(node) {
            continue;
        }
        let mut hides = None;
        if !node.name.is_empty() {
            match here.iter().position(|s| s.name == node.name) {
                Some(found) if here[found].declared => work.refused.push((
                    place.clone(),
                    format!("'{}' is a context here, and cannot name anything else", node.name),
                )),
                // Only the environment's: the node takes the name, for itself and what is inside.
                Some(found) => hides = Some(found),
                None => {}
            }
        }
        // Not into what is out of view, which nothing works out, nor into what a press runs,
        // which is never drawn - a context copied into an action would be copied with it into
        // whatever the action makes.
        if crate::resolver::not_worked_out(node) || node.node_type == "on" {
            continue;
        }
        if let Some(only) = &work.only {
            if !(only.starts_with(place) || place.starts_with(only)) {
                continue;
            }
        }
        let mount = mounted_at(node).or(taken.mount);
        let given = way.given;
        let inner = Taken {
            own: if takes_from_template(node) { taken.entries } else { &[] },
            entries: template_key(node, mount)
                .and_then(|key| given?.get(&key))
                .map_or(&[], Vec::as_slice),
            mount,
        };
        let calendar_views = view_contexts_of(root, node);
        let inner_views = match &views {
            Views::OfCalendar(all) if crate::addressing::date_of(&node.name).is_some() => Views::OfDay(
                all.iter()
                    .enumerate()
                    .filter(|(_, (view_at, _))| {
                        matches!(
                            node.parameters.get(format!("{}{}", marks::IN_VIEW_OF, view_at).as_str()),
                            Some(OverseerValue::Boolean(true))
                        )
                    })
                    .collect(),
            ),
            _ if !calendar_views.is_empty() => Views::OfCalendar(&calendar_views),
            _ => Views::None,
        };
        match hides {
            Some(found) => {
                let mut inside = here.clone();
                inside.remove(found);
                walk_scope(root, &node.children, place, &mut inside, false, work, way, inner, inner_views);
            }
            None => walk_scope(root, &node.children, place, &mut here, false, work, way, inner, inner_views),
        }
    }
    way.levels.pop();
    way.copied.truncate(copied_before);
}

/// A declaration merged onto what it overrides: the context visible from above, or the node its
/// `base=` names. With neither, the declaration is the whole of it.
fn override_with(
    root: &[OverseerNode],
    above: Option<&OverseerNode>,
    declaration: &OverseerNode,
) -> OverseerNode {
    let mut refused = None;
    let based = match declaration.parameters.get("base") {
        Some(OverseerValue::Template(path)) => match crate::bases::find_or_why(root, path) {
            Ok(Some(node)) => Some(node),
            Ok(None) => {
                refused = Some(format!("no '{}' to start from", crate::bases::reference(path).name));
                None
            }
            Err(why) => {
                refused = Some(why);
                None
            }
        },
        _ => None,
    };
    let start = based.as_ref().or(above);

    let mut worked_out = match start {
        Some(start) => {
            let mut copy = start.clone();
            for (key, value) in &declaration.parameters {
                if key != "base" {
                    copy.parameters.insert(key.clone(), value.clone());
                }
            }
            if !declaration.children.is_empty() {
                crate::resolver::merge_node(&mut copy, &declaration.children, root);
            }
            // An element of it that names a node to start from that is not there is said on the
            // copy, as a `base=` of the context's own is, rather than deep inside it.
            if refused.is_none() {
                refused = take_refusal(&mut copy.children);
            }
            copy
        }
        None => declaration.clone(),
    };
    worked_out.name = declaration.name.clone();
    worked_out.node_type = crate::types::Name::new(CONTEXT);
    worked_out.set_template(None);
    worked_out.is_hierarchy_transparent = false;
    worked_out.parameters.remove("base");
    // What the walk of the block left on the merged nodes is the writer's, and this is never
    // written.
    worked_out.parameters.remove(crate::bases::ERROR);
    if let Some(why) = refused {
        worked_out
            .parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
    }
    worked_out
        .parameters
        .insert(CONTEXT_COPY.to_string(), OverseerValue::Boolean(true));
    crate::environment::settle(&mut worked_out);
    forget_the_text(&mut worked_out);
    worked_out
}

/// The first reason an element inside a copy could not start from the node it named, taken off it.
fn take_refusal(nodes: &mut [OverseerNode]) -> Option<String> {
    for node in nodes {
        if let Some(OverseerValue::String(why)) = node.parameters.remove(crate::bases::ERROR) {
            return Some(why);
        }
        if let Some(why) = take_refusal(&mut node.children) {
            return Some(why);
        }
    }
    None
}

/// A copy is no text of the document's: nothing of it is to be written, or found by the writer as
/// though it were.
fn forget_the_text(node: &mut OverseerNode) {
    node.source_snapshot = None;
    node.set_source_id(None);
    node.set_source_fingerprint(None);
    for child in node.children.iter_mut() {
        forget_the_text(child);
    }
}
