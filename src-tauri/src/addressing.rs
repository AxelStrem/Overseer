//! Stable addresses for the nodes of a resolved document.
//!
//! Every interaction currently re-parses the document, and the ids minted during a parse are
//! positional: they change wholesale when anything about the text changes, even where the
//! document did not. That makes it impossible to say "this node changed" across two resolves,
//! which is what sending a change instead of a whole document requires.
//!
//! An address here is derived from the document's own structure, so the same logical node
//! keeps the same address across resolves, and nothing has to be stored in the file to
//! achieve it. Two documents that differ only in a value produce identical address sets.
//!
//! Entries of a list that declares `key=` are addressed by that key rather than by position,
//! because entries get inserted: prepending a record to a history shifts every entry after it,
//! and a positional address would then name the entry's neighbour instead. An entry of a list
//! without a key is addressed by position and shifts with it - a limitation of the document
//! rather than of this scheme, and the reason `key=` is worth declaring.
//!
//! Sorting does not come into it. `sort-by` computes a `_ui_sort_key` per entry and the
//! renderer orders by that; the tree keeps the order the document was written in.

use crate::marks;
use crate::types::*;

/// Characters that would otherwise be read as address structure.
pub(crate) fn escape(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for c in segment.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            _ => out.push(c),
        }
    }
    out
}

/// A key value rendered for use in an address.
///
/// Formulas and templates are deliberately absent: an unresolved value cannot identify a row,
/// and falling back to position is more honest than inventing a stable-looking address.
fn key_text(value: &OverseerValue) -> Option<String> {
    match value {
        OverseerValue::String(s) => Some(s.clone()),
        OverseerValue::Integer(i) => Some(i.to_string()),
        OverseerValue::Float(f) => Some(crate::numbers::write_float(*f)),
        OverseerValue::Boolean(b) => Some(b.to_string()),
        OverseerValue::Date(d) => Some(d.clone()),
        OverseerValue::Timestamp(t) => Some(t.clone()),
        _ => None,
    }
}

/// The name of the field a list identifies its entries by, if it declares one.
pub(crate) fn key_field(node: &OverseerNode) -> Option<&str> {
    if node.node_type != "list" {
        return None;
    }
    match node.parameters.get("key") {
        Some(OverseerValue::String(s)) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    }
}

/// The name of a grid's cell at a column and a row, both counted from 0: spreadsheet-style,
/// column letters `A`..`Z`, `AA`.. and the row from 1, so `cell_name(2, 4)` is `C5`.
pub fn cell_name(column: usize, row: usize) -> String {
    element_name(column) + &(row + 1).to_string()
}

/// The name of an array's element at a place counted from 0: the grid's column letters alone,
/// `A`..`Z`, `AA`.., so an array reads as one row of a grid.
pub fn element_name(place: usize) -> String {
    let mut letters = Vec::new();
    let mut n = place + 1;
    while n > 0 {
        let digit = (n - 1) % 26;
        letters.push((b'A' + digit as u8) as char);
        n = (n - 1) / 26;
    }
    letters.iter().rev().collect()
}

/// The place, from 0, an array element's name stands for - `None` for any other name.
pub fn element_place(name: &str) -> Option<usize> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let mut place = 0usize;
    for c in name.chars() {
        place = place.checked_mul(26)?.checked_add((c as u8 - b'A') as usize + 1)?;
    }
    Some(place - 1)
}

/// The column and the row, from 0, of a child of a grid or an array by its name: an array's
/// elements are the one row of a grid. `None` for a name that is no cell of that kind of node.
pub fn place_in(node_type: &str, name: &str) -> Option<(usize, usize)> {
    match node_type {
        "array" => element_place(name).map(|place| (place, 0)),
        _ => cell_place(name),
    }
}

/// The column and the row, from 0, a cell's name stands for - `None` for any other name.
pub fn cell_place(name: &str) -> Option<(usize, usize)> {
    let split = name.find(|c: char| !c.is_ascii_uppercase())?;
    let (letters, digits) = name.split_at(split);
    if letters.is_empty() || digits.is_empty() || digits.starts_with('0') {
        return None;
    }
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut column = 0usize;
    for c in letters.chars() {
        column = column.checked_mul(26)?.checked_add((c as u8 - b'A') as usize + 1)?;
    }
    let row: usize = digits.parse().ok()?;
    Some((column - 1, row - 1))
}

/// The date a calendar's cell is named by, `2026-11-04` - `None` for any other name, a date that
/// is not one (`2026-02-30`) among them.
pub fn date_of(name: &str) -> Option<chrono::NaiveDate> {
    let shaped = name.len() == 10
        && name.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !shaped {
        return None;
    }
    chrono::NaiveDate::parse_from_str(name, "%Y-%m-%d").ok()
}

/// The name of a calendar's cell for a date.
pub fn date_name(date: chrono::NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// A value as the text a key compares by - what `key_of` gives for a field holding it.
pub fn key_of_value(value: &OverseerValue) -> Option<String> {
    key_text(value)
}

/// The value a node carries for its list's key field.
///
/// Through wrappers, because grouping an entry's fields for layout must not change what the
/// entry is called. It did once: a day whose date was put in a row with the rest of its
/// summary lost its key, and every address that named it by date stopped resolving.
pub fn key_of(node: &OverseerNode, field: &str) -> Option<String> {
    let child = effective_children(node)
        .into_iter()
        .map(|(_, child)| child)
        .find(|c| c.name == field)?;
    // The computed value is what the rest of the document sees, so it is what identifies the
    // entry; the raw value may still be the formula that produced it.
    child
        .parameters
        .get(marks::COMPUTED_VALUE)
        .or_else(|| child.parameters.get("value"))
        .and_then(key_text)
}


/// Whether a node is a wrapper rather than something a reader would name.
///
/// A `div` written without a name groups things for layout - it is marked transparent, and the
/// rest of the system already looks straight through it: a formula path, a rendered path and
/// the frontend's own lookups all treat it as if its children belonged to its parent. An
/// address that mentioned it would be the odd one out, and would say `div#2` where every other
/// part of the system says nothing at all.
///
/// A `tab` is also transparent, for layout, but it has a name of its own and keeps it. The
/// question is not whether a node affects rendering; it is whether anyone would call it
/// something.
/// Whether a node groups its children for layout and stands for nothing itself.
///
/// Public because more than addressing has to agree about it. A rule that only one layer
/// honours is worse than no rule: a document laid out the obvious way then keeps its
/// addresses but loses its action targets, and nothing says why.
pub fn is_wrapper(node: &OverseerNode) -> bool {
    node.is_hierarchy_transparent && (node.name.is_empty() || node.name == node.node_type)
}

/// The names given to the nodes at one level of a path, in the order they are met.
///
/// Every path the resolver builds - what a formula is worked out against, what the memo is keyed
/// by, what the dependency graph records, what an action says it wrote - names a node the way an
/// address does: a wrapper contributes no step of its own, and what is inside it is named as
/// though it sat in the wrapper's parent. So a level is everything its parent holds with the
/// wrappers looked through, and a name met a second time there is `name#1`, whichever row it
/// happens to sit in. A walk keeps one of these per level: a wrapper's children are numbered by
/// its parent's, anything else's children by a fresh one.
///
/// Wrappers are for layout and mean nothing to any logic. They used to be a step in these paths
/// and not in addresses, so a `..` written inside one landed on it, a level short of where the
/// document meant - and a formula that had learned to say `../..` for that is one level too far
/// now, which the documents were changed for when this was.
#[derive(Default, Clone)]
pub struct Level {
    seen: std::collections::HashMap<String, usize>,
}

impl Level {
    /// The step naming the next node met at this level.
    pub fn segment(&mut self, name: &str) -> String {
        let count = self.seen.entry(name.to_string()).or_insert(0);
        let segment = if *count > 0 {
            format!("{}#{}", name, count)
        } else {
            name.to_string()
        };
        *count += 1;
        segment
    }
}

/// The path of a node at the top of the document, and the level its children are numbered by.
///
/// The top is a level like any other: a wrapper there is no step - its path is empty, and its
/// children are numbered by `top`, as though they sat at the top themselves - and a name met a
/// second time is `name#1`. A walk that starts from one top-level node at a time numbers that
/// node's children by the fresh level this gives back, unless it is a wrapper.
pub fn top_step(node: &OverseerNode, top: &mut Level) -> (Vec<String>, Level) {
    let path = if is_wrapper(node) { Vec::new() } else { vec![top.segment(&node.name)] };
    (path, Level::default())
}

/// A step's name and which of that name it means: `name#2` is the third.
pub(crate) fn split_step(segment: &str) -> (&str, usize) {
    if let Some((base, n)) = segment.rsplit_once('#') {
        if let Ok(k) = n.parse::<usize>() {
            return (base, k);
        }
    }
    (segment, 0)
}

/// The node one step of a path names among these nodes, looking through wrappers as the path
/// was built - see `Level`. A wrapper is no step, so a step naming one, `div`, finds nothing.
pub fn step_among<'a>(nodes: &'a [OverseerNode], segment: &str) -> Option<&'a OverseerNode> {
    step_among_by(nodes, segment, None)
}

/// The same, asking first the index of the level, if `indexes` are kept - see `StepIndexes`.
pub(crate) fn step_among_by<'a>(
    nodes: &'a [OverseerNode],
    segment: &str,
    indexes: Option<&StepIndexes>,
) -> Option<&'a OverseerNode> {
    let (name, which) = split_step(segment);
    if let Some(found) = indexes.and_then(|indexes| indexes.step(nodes, name, which)) {
        return Some(found);
    }
    fn walk<'a>(nodes: &'a [OverseerNode], name: &str, which: usize, met: &mut usize) -> Option<&'a OverseerNode> {
        for node in nodes {
            if is_wrapper(node) {
                if let Some(found) = walk(&node.children, name, which, met) {
                    return Some(found);
                }
            } else if node.name == name {
                if *met == which {
                    return Some(node);
                }
                *met += 1;
            }
        }
        None
    }
    walk(nodes, name, which, &mut 0)
}

/// How many nodes a level must hold before a step into it is worth an index: below this, counting
/// names from the first costs less than hashing.
const STEP_INDEX_FROM: usize = 64;

/// Where each name's occurrences stand among one level's nodes, by position - or `None`, a
/// verdict that this level holds a wrapper and is walked as it always was.
type StepIndex = Option<std::collections::HashMap<String, Vec<u32>>>;

thread_local! {
    /// See `step_index_answers`.
    static STEP_INDEX_ANSWERS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many steps on this thread an index has answered: the answer is the walk's either way, so
/// only a count can tell that the index was asked.
pub fn step_index_answers() -> u64 {
    STEP_INDEX_ANSWERS.with(|n| n.get())
}

/// The levels steps are taken into, indexed while the document holds still: by where each level's
/// nodes are and how many. `None` when nothing holds it still.
///
/// Every formula of an entry that reads beyond itself finds its ancestors by stepping down from
/// the top, and the step to the entry, `Food#5000`, counted the namesakes from the first: a read
/// cost the size of its list, and a catalogue of ten thousand foods spent thirteen seconds of its
/// open counting. Held for exactly as long as the evaluator's own indexes, for the same reason:
/// only then does nothing add, remove or move a node, so where one stood is where it stands.
#[derive(Default)]
pub(crate) struct StepIndexes(std::cell::RefCell<Option<std::collections::HashMap<(usize, usize), StepIndex>>>);

impl StepIndexes {
    /// Index from here on, until `let_go`.
    pub(crate) fn hold(&self) {
        *self.0.borrow_mut() = Some(std::collections::HashMap::new());
    }

    pub(crate) fn let_go(&self) {
        *self.0.borrow_mut() = None;
    }

    /// The node `step_among` would find, from the index of this level: `None` when there is none
    /// to ask - nothing holds the document still, the level is small or holds a wrapper, or the
    /// name is not in it - and the walk answers instead. What the index points at is checked
    /// before it is believed, so a level let go of and another made where it stood is walked
    /// rather than misread.
    fn step<'a>(&self, nodes: &'a [OverseerNode], name: &str, which: usize) -> Option<&'a OverseerNode> {
        if nodes.len() < STEP_INDEX_FROM {
            return None;
        }
        let mut held = self.0.borrow_mut();
        let indexes = held.as_mut()?;
        let index = indexes
            .entry((nodes.as_ptr() as usize, nodes.len()))
            .or_insert_with(|| {
                if nodes.iter().any(is_wrapper) {
                    return None;
                }
                let mut index: std::collections::HashMap<String, Vec<u32>> = std::collections::HashMap::new();
                for (at, node) in nodes.iter().enumerate() {
                    index.entry(node.name.to_string()).or_default().push(at as u32);
                }
                Some(index)
            })
            .as_ref()?;
        // A name it does not hold is walked for too: an answer of nothing could not be checked.
        let &at = index.get(name)?.get(which)?;
        let node = nodes.get(at as usize)?;
        let believed = node.name == name && !is_wrapper(node);
        if believed {
            STEP_INDEX_ANSWERS.with(|n| n.set(n.get() + 1));
        }
        believed.then_some(node)
    }
}

/// The node a whole path names, built the way the resolver and the dependency graph build them -
/// see `Level`. Not an address: no step is a key.
pub fn node_at_path<'a>(nodes: &'a [OverseerNode], path: &str) -> Option<&'a OverseerNode> {
    let mut steps = path.split('/');
    let mut node = step_among(nodes, steps.next()?)?;
    for step in steps {
        node = step_among(&node.children, step)?;
    }
    Some(node)
}

/// The child indices that reach the node `node_at_path` finds, from the top.
pub fn indices_at_path(nodes: &[OverseerNode], path: &str) -> Option<Vec<usize>> {
    let wanted: *const OverseerNode = node_at_path(nodes, path)?;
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

/// The node these child indices reach from the top; no indices reach none.
pub(crate) fn node_at_indices<'a>(nodes: &'a [OverseerNode], at: &[usize]) -> Option<&'a OverseerNode> {
    let (first, rest) = at.split_first()?;
    let mut node = nodes.get(*first)?;
    for i in rest {
        node = node.children.get(*i)?;
    }
    Some(node)
}

/// The node `node_at_indices` reaches, to change.
pub(crate) fn node_at_indices_mut<'a>(nodes: &'a mut [OverseerNode], at: &[usize]) -> Option<&'a mut OverseerNode> {
    let (first, rest) = at.split_first()?;
    let mut node = nodes.get_mut(*first)?;
    for i in rest {
        node = node.children.get_mut(*i)?;
    }
    Some(node)
}
/// The children a node has for addressing, with the child indices that reach each.
///
/// A wrapper contributes what is inside it rather than itself, so the path to a node under one
/// is longer than its address - which is why both are returned together.
///
/// A context's worked-out copy is left out: it is what a formula inside the container meets, not
/// one of the container's contents, and the context is addressed by its declaration - see
/// `contexts`.
pub fn effective_children(parent: &OverseerNode) -> Vec<(Vec<usize>, &OverseerNode)> {
    let mut out = Vec::new();
    collect(&parent.children, &[], false, &mut out);
    out
}

/// The same, for the document's roots.
pub fn effective_roots(nodes: &[OverseerNode]) -> Vec<(Vec<usize>, &OverseerNode)> {
    let mut out = Vec::new();
    collect(nodes, &[], false, &mut out);
    out
}

/// The children a node has for the page, which holds the copies of contexts too and reads them:
/// what a change to the resolved tree is described against - see `delta`. A copy's step is
/// `(name)`, which no address has.
pub fn drawn_children(parent: &OverseerNode) -> Vec<(Vec<usize>, &OverseerNode)> {
    let mut out = Vec::new();
    collect(&parent.children, &[], true, &mut out);
    out
}

/// The same, for the document's roots.
pub fn drawn_roots(nodes: &[OverseerNode]) -> Vec<(Vec<usize>, &OverseerNode)> {
    let mut out = Vec::new();
    collect(nodes, &[], true, &mut out);
    out
}

/// The step of each immediate child of `parent` the page holds, copies of contexts included.
pub fn drawn_child_segments(parent: &OverseerNode) -> Vec<String> {
    segments_for(Some(parent), &drawn_children(parent))
}

fn collect<'a>(
    nodes: &'a [OverseerNode],
    prefix: &[usize],
    copies: bool,
    out: &mut Vec<(Vec<usize>, &'a OverseerNode)>,
) {
    for (index, node) in nodes.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(index);
        if crate::contexts::is_copy(node) {
            if copies {
                out.push((path, node));
            }
        } else if is_wrapper(node) {
            collect(&node.children, &path, copies, out);
        } else {
            out.push((path, node));
        }
    }
}

/// The address segment of each of these siblings, in order.
///
/// `parent` is what says whether they are entries of a keyed list; without it a keyed entry
/// silently falls back to its position.
pub fn segments_for(
    parent: Option<&OverseerNode>,
    children: &[(Vec<usize>, &OverseerNode)],
) -> Vec<String> {
    (0..children.len()).map(|i| segment_of(parent, children, i)).collect()
}

/// The step of one of them, the `i`th - see `segments_for`.
pub fn segment_of(parent: Option<&OverseerNode>, children: &[(Vec<usize>, &OverseerNode)], i: usize) -> String {
    let node = children[i].1;
    if let Some(field) = parent.and_then(key_field) {
        if let Some(key) = key_of(node, field) {
            return format!("[{}]", escape(&key));
        }
    }
    if crate::contexts::is_copy(node) {
        return format!("({})", escape(&node.name));
    }
    // Counted across the effective siblings, so two wrappers holding same-named children
    // still produce one address each.
    let ordinal = children[..i]
        .iter()
        .filter(|(_, s)| s.name == node.name && !crate::contexts::is_copy(s))
        .count();
    if ordinal == 0 {
        escape(&node.name)
    } else {
        format!("{}#{}", escape(&node.name), ordinal)
    }
}

/// The address segment of each immediate child of `parent`, in order.
pub fn child_segments(parent: &OverseerNode) -> Vec<String> {
    segments_for(Some(parent), &effective_children(parent))
}

/// Visit every node with its address, outermost first.
pub fn walk<'a, F: FnMut(&str, &'a OverseerNode)>(nodes: &'a [OverseerNode], visit: &mut F) {
    walk_with(nodes, false, None, visit)
}

/// The same, through everything the page holds: the copies of contexts too, at `(name)`.
pub fn walk_drawn<'a, F: FnMut(&str, &'a OverseerNode)>(nodes: &'a [OverseerNode], visit: &mut F) {
    walk_with(nodes, true, None, visit)
}

/// The same as `walk`, but into a node only when `enter`, given its address, says what is looked
/// for may be under it. A search for a few nodes need not name every other: naming the entries of
/// a large document is most of what a walk of it costs.
pub fn walk_into<'a, F: FnMut(&str, &'a OverseerNode)>(
    nodes: &'a [OverseerNode],
    enter: Enter<'_>,
    visit: &mut F,
) {
    walk_with(nodes, false, Some(enter), visit)
}

/// Whether a walk goes into a node, by its address - see `walk_into`.
type Enter<'e> = &'e dyn Fn(&str, &OverseerNode) -> bool;

fn walk_with<'a, F: FnMut(&str, &'a OverseerNode)>(
    nodes: &'a [OverseerNode],
    copies: bool,
    enter: Option<Enter<'_>>,
    visit: &mut F,
) {
    fn go<'a, F: FnMut(&str, &'a OverseerNode)>(
        parent: Option<&'a OverseerNode>,
        children: &[(Vec<usize>, &'a OverseerNode)],
        prefix: &str,
        copies: bool,
        enter: Option<Enter<'_>>,
        visit: &mut F,
    ) {
        let segments = segments_for(parent, children);
        for (segment, (_, node)) in segments.iter().zip(children) {
            let address = if prefix.is_empty() {
                segment.clone()
            } else {
                format!("{}/{}", prefix, segment)
            };
            visit(&address, node);
            if enter.is_some_and(|enter| !enter(&address, node)) {
                continue;
            }
            let mut inside = Vec::new();
            collect(&node.children, &[], copies, &mut inside);
            go(Some(node), &inside, &address, copies, enter, visit);
        }
    }
    let mut roots = Vec::new();
    collect(nodes, &[], copies, &mut roots);
    go(None, &roots, "", copies, enter, visit);
}

/// Every address in the document, in document order.
pub fn addresses(nodes: &[OverseerNode]) -> Vec<String> {
    let mut out = Vec::new();
    walk(nodes, &mut |address, _| out.push(address.to_string()));
    out
}

/// The address of the node holding the one an address names: all but its last step. A `/` a key
/// escapes is part of its step, so `List/[a\/b]` is held by `List`. None for a top-level node.
pub fn parent_address(address: &str) -> Option<&str> {
    let mut last = None;
    let mut escaped = false;
    for (at, c) in address.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '/' => last = Some(at),
            _ => {}
        }
    }
    last.map(|at| &address[..at])
}

/// The node at an address, if the document still has one there.
pub fn find<'a>(nodes: &'a [OverseerNode], address: &str) -> Option<&'a OverseerNode> {
    let mut found = None;
    // Only into the nodes on the way: a node's address begins with each of its ancestors'.
    let on_the_way = |candidate: &str, _: &OverseerNode| {
        address.strip_prefix(candidate).is_some_and(|rest| rest.starts_with('/'))
    };
    walk_into(nodes, &on_the_way, &mut |candidate, node| {
        if found.is_none() && candidate == address {
            found = Some(node);
        }
    });
    found
}

fn step_name(node: &OverseerNode) -> &str {
    if node.name.is_empty() {
        &node.node_type
    } else {
        &node.name
    }
}

// How many nodes of `node`'s name the level holds before it, with the wrappers looked through.
fn ordinal(level: &[OverseerNode], node: &OverseerNode) -> usize {
    fn walk(nodes: &[OverseerNode], target: &OverseerNode, name: &str, met: &mut usize) -> bool {
        for n in nodes {
            if std::ptr::eq(n, target) {
                return true;
            }
            if is_wrapper(n) {
                if walk(&n.children, target, name, met) {
                    return true;
                }
            } else if step_name(n) == name {
                *met += 1;
            }
        }
        false
    }
    let mut met = 0;
    walk(level, node, step_name(node), &mut met);
    met
}

/// The path of names to the node these child indices reach from `children`, as the resolver and
/// every press name it: a wrapper is no step, and a repeated name is numbered across the level,
/// wrappers looked through.
pub fn path_at(children: &[OverseerNode], path: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    let mut level = children;
    let mut walked = children;
    for &index in path {
        let node = &walked[index];
        walked = &node.children;
        if is_wrapper(node) {
            continue;
        }
        let ordinal = ordinal(level, node);
        out.push(if ordinal == 0 {
            step_name(node).to_string()
        } else {
            format!("{}#{}", step_name(node), ordinal)
        });
        level = &node.children;
    }
    out
}

/// The path of node names that reaches an address, as actions address nodes.
///
/// Named the way every other path is - see `Level`: a wrapper is no step, and a repeated name is
/// numbered among everything its level holds with the wrappers looked through. So it is the path
/// `ActionExecutor::build_disambiguated_path` gives the same node, and what a press names relative
/// to it is found beside it. It differs from the address only where a step is a key: an entry is
/// named here by its name, not by `[key]`.
pub fn name_path(nodes: &[OverseerNode], address: &str) -> Option<Vec<String>> {
    fn go(
        parent: Option<&OverseerNode>,
        siblings: &[OverseerNode],
        prefix: &str,
        names: &[String],
        target: &str,
    ) -> Option<Vec<String>> {
        let children = match parent {
            Some(node) => effective_children(node),
            None => effective_roots(siblings),
        };
        let segments = segments_for(parent, &children);
        for (segment, (index_path, node)) in segments.iter().zip(&children) {
            let here = if prefix.is_empty() {
                segment.clone()
            } else {
                format!("{}/{}", prefix, segment)
            };
            let mut named = names.to_vec();
            named.extend(path_at(siblings, index_path));
            if here == target {
                return Some(named);
            }
            if target.starts_with(&format!("{}/", here)) {
                if let Some(found) = go(Some(node), &node.children, &here, &named, target) {
                    return Some(found);
                }
            }
        }
        None
    }
    go(None, nodes, "", &[], address)
}
