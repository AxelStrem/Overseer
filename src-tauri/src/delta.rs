//! What changed between two resolved documents.
//!
//! An interaction currently answers with the whole resolved document - about 9 MB for a large
//! one - when a field edit typically changes a handful of nodes. The IPC moves a couple of MB
//! per second, and the client rebuilds every element it is given, so the size of the answer is
//! most of what an interaction costs. Describing the change instead makes both proportional to
//! what actually moved.
//!
//! Nodes are matched by the addresses in [`crate::addressing`], which survive a resolve, so
//! "the node at this address now reads 3" is meaningful across two separate parses. The copies of
//! contexts, which have no address but which the page holds and reads, are matched by the steps
//! [`crate::addressing::drawn_children`] gives them.
//!
//! A list whose entries came, went or moved is reported as its entries in their new order, each
//! one either kept from where it was in the recipient's document or sent whole - see
//! [`DocumentChange::Entries`]. The recipient builds the list's children from that in one step,
//! so no index arithmetic crosses from one change to another. Any other node whose children
//! changed shape is sent as a whole subtree, which is what every list used to be: a trade that
//! held while a change of shape was rare and a list small, and stopped holding at a history of
//! tasks - marking one done sent 4.5 MB of it.

use crate::addressing;
use crate::types::*;
use std::collections::{HashMap, HashSet};

/// Where a change applies.
///
/// `address` survives a resolve and is what the two documents are matched by. `path` is the
/// child index at each level, which is what the recipient applies it with: it needs no
/// knowledge of names, keys or ordinals, so the addressing scheme lives in one language
/// rather than being reimplemented on the other side of the boundary and drifting.
///
/// The index path is computed from the new document and is equally valid in the old one.
/// A change is only reported below an ancestor whose children matched segment for segment,
/// so every level above it holds the same nodes in the same order in both.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DocumentChange {
    /// The node here carries different parameters; its shape is unchanged.
    Parameters {
        address: String,
        path: Vec<usize>,
        parameters: crate::types::Params,
    },
    /// The node here has a different shape, and is sent whole.
    Subtree {
        address: String,
        path: Vec<usize>,
        node: OverseerNode,
    },
    /// There is no longer a node here.
    Removed { address: String, path: Vec<usize> },
    /// The entries of the list here, in their new order - each kept from where it stood among the
    /// list's children in the recipient's document, or sent whole. An entry not named is gone.
    ///
    /// A kept entry carries its name, which a list naming its entries by place changes for every
    /// entry after one taken out or put in ahead of it, while its address - its key - stays. What
    /// changed inside a kept entry follows as changes of its own, with paths in the new order,
    /// so this one has to be applied before them.
    Entries {
        address: String,
        path: Vec<usize>,
        entries: Vec<Entry>,
    },
}

/// One entry of a list, as [`DocumentChange::Entries`] names it.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(untagged)]
pub enum Entry {
    /// The entry at this index among the list's children before, now called `name`.
    Kept { kept: usize, name: String },
    /// An entry the recipient has never had.
    New { node: OverseerNode },
}

impl DocumentChange {
    pub fn address(&self) -> &str {
        match self {
            DocumentChange::Parameters { address, .. }
            | DocumentChange::Subtree { address, .. }
            | DocumentChange::Removed { address, .. }
            | DocumentChange::Entries { address, .. } => address,
        }
    }

    pub fn path(&self) -> &[usize] {
        match self {
            DocumentChange::Parameters { path, .. }
            | DocumentChange::Subtree { path, .. }
            | DocumentChange::Removed { path, .. }
            | DocumentChange::Entries { path, .. } => path,
        }
    }
}

fn join(prefix: &str, segment: &str) -> String {
    if prefix.is_empty() {
        segment.to_string()
    } else {
        format!("{}/{}", prefix, segment)
    }
}

/// Everything that differs between two resolved documents.
///
/// An empty result means the two render identically.
///
/// Both documents are walked together, a node beside the one it was. A node is only compared
/// below a parent whose children matched step for step, or as an entry kept from where it stood
/// among a list's children, so the node it was is always at hand without looking it up. Looking
/// every node up by its address, through maps of both whole documents, was most of what a press
/// on a large tracker spent answering: ~230 ms on ~41,000 nodes, to find a handful of changes.
pub fn diff(before: &[OverseerNode], after: &[OverseerNode]) -> Vec<DocumentChange> {
    let mut walk = Walk { changes: Vec::new(), address: String::new(), path: Vec::new() };
    walk.wrappers(before, after);

    let old_roots = addressing::drawn_roots(before);
    let new_roots = addressing::drawn_roots(after);
    let old_segments = addressing::segments_for(None, &old_roots);
    let new_segments = addressing::segments_for(None, &new_roots);
    // The last of any two at one step, as a map of addresses kept them.
    let stood: HashMap<&str, usize> =
        old_segments.iter().enumerate().map(|(at, segment)| (segment.as_str(), at)).collect();
    for (segment, (relative, node)) in new_segments.iter().zip(&new_roots) {
        let was = stood.get(segment.as_str()).map(|&at| old_roots[at].1);
        let mark = walk.enter(segment, relative);
        walk.compare_one(was, node);
        walk.leave(mark);
    }

    // Whatever the previous document had here and this one does not. Below the roots nothing can
    // be gone without being accounted for: a node goes only from a parent whose children changed
    // shape, and that parent is reported by its entries or whole. So only a root can go, and
    // everything inside it with it, each located in the document that still has it - the
    // recipient's.
    let now: HashSet<&str> = new_segments.iter().map(String::as_str).collect();
    let mut gone: HashMap<String, Vec<usize>> = HashMap::new();
    for (segment, (relative, node)) in old_segments.iter().zip(&old_roots) {
        if !now.contains(segment.as_str()) {
            gone.insert(segment.clone(), relative.clone());
            every_address_inside(node, segment, relative, &mut gone);
        }
    }
    let mut gone: Vec<(String, Vec<usize>)> = gone.into_iter().collect();
    gone.sort();
    walk.changes
        .extend(gone.into_iter().map(|(address, path)| DocumentChange::Removed { address, path }));
    walk.changes
}

/// Whether what `diff` says of these two can be applied: whether the nodes at the top are the same
/// ones in the same places.
///
/// Below the top a node whose children changed shape says so itself, by its entries or whole.
/// Nothing stands above the top to say it, and a change names a node by where it is in the new
/// document: with a node put in or taken out before it, that is another node's place in the
/// document the changes are applied to. The whole document is sent then.
pub fn describes(before: &[OverseerNode], after: &[OverseerNode]) -> bool {
    let (old, new) = (addressing::drawn_roots(before), addressing::drawn_roots(after));
    before.len() == after.len()
        && old.len() == new.len()
        && old.iter().zip(&new).all(|((was, _), (now, _))| was == now)
        && addressing::segments_for(None, &old) == addressing::segments_for(None, &new)
}

/// Every address below this node, with the child indices that reach it.
fn every_address_inside(node: &OverseerNode, address: &str, path: &[usize], out: &mut HashMap<String, Vec<usize>>) {
    let children = addressing::drawn_children(node);
    for (segment, (relative, child)) in addressing::segments_for(Some(node), &children).iter().zip(&children) {
        let inside = join(address, segment);
        let mut here = path.to_vec();
        here.extend(relative.iter().copied());
        out.insert(inside.clone(), here.clone());
        every_address_inside(child, &inside, &here, out);
    }
}

/// The address of the node these child indices reach, if it has one - a wrapper has none.
///
/// Found along the one path rather than by naming the whole document: a press that opens a field
/// or folds a div names one node, and naming every node of a large tracker to find it was as much
/// as the rest of the press.
pub fn address_at(nodes: &[OverseerNode], indices: &[usize]) -> Option<String> {
    address_along(nodes, indices)
}

/// The address of each of several places, found along each place's own path rather than by
/// naming the whole document - see `address_at`. A place with no address is left out.
///
/// For a press that names a few entries of a long list, as an `each` does on every round: naming
/// the whole document to find them was most of what a flood across a board cost.
pub fn addresses_at(nodes: &[OverseerNode], places: &[Vec<usize>]) -> HashMap<Vec<usize>, String> {
    places
        .iter()
        .filter_map(|place| address_along(nodes, place).map(|address| (place.clone(), address)))
        .collect()
}

fn address_along(nodes: &[OverseerNode], indices: &[usize]) -> Option<String> {
    let mut parent: Option<&OverseerNode> = None;
    let mut children = addressing::drawn_roots(nodes);
    let mut rest = indices;
    let mut address = String::new();
    loop {
        let i = children.iter().position(|(relative, _)| rest.starts_with(relative))?;
        address = join(&address, &addressing::segment_of(parent, &children, i));
        let (relative, node) = &children[i];
        rest = &rest[relative.len()..];
        if rest.is_empty() {
            return Some(address);
        }
        parent = Some(*node);
        children = addressing::drawn_children(node);
    }
}

/// The child indices that reach an address, in this document.
///
/// Followed step by step from the top, by the rules `index_paths` names every node with, so it
/// costs the depth of the address and the width of each level on the way rather than the whole
/// document. Where two nodes share an address - two entries of a keyed list with the same key - it
/// is the later one, as it is in `index_paths`, which names the later one last.
pub fn indices_of(nodes: &[OverseerNode], address: &str) -> Option<Vec<usize>> {
    fn go(
        parent: Option<&OverseerNode>,
        children: &[(Vec<usize>, &OverseerNode)],
        rest: &str,
        path: &mut Vec<usize>,
    ) -> bool {
        let segments = addressing::segments_for(parent, children);
        for (segment, (relative, node)) in segments.iter().zip(children).rev() {
            let deeper = match rest.strip_prefix(segment.as_str()) {
                Some("") => None,
                Some(after) => match after.strip_prefix('/') {
                    Some(after) => Some(after),
                    None => continue,
                },
                None => continue,
            };
            let depth = path.len();
            path.extend(relative.iter().copied());
            match deeper {
                None => return true,
                Some(after) => {
                    if go(Some(node), &addressing::drawn_children(node), after, path) {
                        return true;
                    }
                }
            }
            path.truncate(depth);
        }
        false
    }
    let mut path = Vec::new();
    go(None, &addressing::drawn_roots(nodes), address, &mut path).then_some(path)
}

/// Every address in a document with the child indices that reach it - what `diff` describes a
/// removal against, and what `indices_of` and `address_at` find one address of.
pub fn index_paths(nodes: &[OverseerNode]) -> HashMap<String, Vec<usize>> {
    fn go(
        parent: Option<&OverseerNode>,
        children: &[(Vec<usize>, &OverseerNode)],
        prefix: &str,
        path: &[usize],
        out: &mut HashMap<String, Vec<usize>>,
    ) {
        for (segment, (relative, node)) in addressing::segments_for(parent, children).iter().zip(children) {
            let address = join(prefix, segment);
            let mut here = path.to_vec();
            here.extend(relative.iter().copied());
            out.insert(address.clone(), here.clone());
            go(
                Some(node),
                &addressing::drawn_children(node),
                &address,
                &here,
                out,
            );
        }
    }
    let mut out = HashMap::new();
    go(None, &addressing::drawn_roots(nodes), "", &[], &mut out);
    out
}

/// What a walk of both documents collects, and where it is.
struct Walk {
    changes: Vec<DocumentChange>,
    /// The address of the node being compared. It grows and shrinks as the walk goes down and up,
    /// and is copied only into a change, rather than built again for every node.
    address: String,
    /// The child indices that reach it, kept the same way.
    path: Vec<usize>,
}

impl Walk {
    /// One step down: to the child at this segment, these child indices further on.
    fn enter(&mut self, segment: &str, relative: &[usize]) -> (usize, usize) {
        let mark = (self.address.len(), self.path.len());
        if !self.address.is_empty() {
            self.address.push('/');
        }
        self.address.push_str(segment);
        self.path.extend_from_slice(relative);
        mark
    }

    fn leave(&mut self, (address, path): (usize, usize)) {
        self.address.truncate(address);
        self.path.truncate(path);
    }

    fn whole(&mut self, node: &OverseerNode) {
        self.changes.push(DocumentChange::Subtree {
            address: self.address.clone(),
            path: self.path.clone(),
            node: node.clone(),
        });
    }

    fn parameters(&mut self, was: &OverseerNode, node: &OverseerNode) {
        if was.parameters != node.parameters {
            self.changes.push(DocumentChange::Parameters {
                address: self.address.clone(),
                path: self.path.clone(),
                parameters: node.parameters.clone(),
            });
        }
    }

    /// What changed at the node here, `was` being what stood at its address before, if anything.
    fn compare_one(&mut self, was: Option<&OverseerNode>, node: &OverseerNode) {
        let Some(was) = was else {
            // Nothing was here before, so there is nothing to compare against.
            self.whole(node);
            return;
        };
        // A day of a calendar or an entry of a list is a bare dash until something makes it, and
        // has its template's type after; only a node sent whole says so.
        if was.node_type != node.node_type || was.is_hierarchy_transparent != node.is_hierarchy_transparent {
            self.whole(node);
            return;
        }
        // The page holds an entry the window leaves out cut down to its own fields - see
        // `types::kept_out_of_view` - so nothing inside one can be pointed at there. One that is
        // out of view on either side goes whole when anything in it differs, and comes cut when it
        // is still out of view, or worked out in full when it came into view.
        if crate::resolver::out_of_view(was) || crate::resolver::out_of_view(node) {
            if !same_shape_and_values(was, node) {
                self.whole(node);
            }
            return;
        }

        let before_drawn = addressing::drawn_children(was);
        let after_drawn = addressing::drawn_children(node);
        let before_children = addressing::segments_for(Some(was), &before_drawn);
        let after_children = addressing::segments_for(Some(node), &after_drawn);
        // Two entries at one address - a keyed list where two entries hold the same key - cannot
        // be told apart by address, and address is how everything here is matched. Described
        // entry by entry, all of them were matched to the same one: four project tasks sharing an
        // `added` stamp drew as four copies of one of them after a fifth was added. So the node
        // goes whole.
        if repeats(&before_children) || repeats(&after_children) {
            self.whole(node);
            return;
        }
        if before_children != after_children {
            if let Some((entries, kept)) = entries_of(was, node, &before_children, &after_children) {
                self.parameters(was, node);
                self.changes.push(DocumentChange::Entries {
                    address: self.address.clone(),
                    path: self.path.clone(),
                    entries,
                });
                // What changed inside each entry kept, in the order the entries are in now.
                for (at, from) in kept {
                    let mark = self.enter(&after_children[at], &[at]);
                    self.compare_one(Some(&was.children[from]), &node.children[at]);
                    self.leave(mark);
                }
                return;
            }
            // The shape moved; send the subtree and stop descending.
            self.whole(node);
            return;
        }

        self.parameters(was, node);
        self.wrappers(&was.children, &node.children);
        // The children matched step for step, so each stands beside the one it was.
        for ((segment, (relative, child)), (_, child_was)) in after_children.iter().zip(&after_drawn).zip(&before_drawn) {
            let mark = self.enter(segment, relative);
            self.compare_one(Some(child_was), child);
            self.leave(mark);
        }
    }

    /// What changed on the wrappers among these children, and on wrappers inside those.
    ///
    /// A wrapper has no address, so matching by address steps through it to what it holds and
    /// never compares the wrapper itself. But it carries worked-out parameters of its own - every
    /// style its parent hands down, worked out again on it - and the page paints it with them. A
    /// project item's colour handed into the unnamed row at the top of each comment stayed the old
    /// one after the item's `asked` was taken off, while everything around it changed. Matched by
    /// index instead, which is safe here: this is only reached where the addressed children
    /// matched, and reported under the parent's address, which is the one the page draws a
    /// wrapper with.
    fn wrappers(&mut self, before: &[OverseerNode], after: &[OverseerNode]) {
        for (index, node) in after.iter().enumerate() {
            if !addressing::is_wrapper(node) {
                continue;
            }
            let Some(was) = before.get(index).filter(|w| addressing::is_wrapper(w)) else {
                continue;
            };
            self.path.push(index);
            self.parameters(was, node);
            self.wrappers(&was.children, &node.children);
            self.path.pop();
        }
    }
}

/// Whether two nodes hold the same: their types, names, parameters and children, all the way
/// down. Where each came from in the text is left out, which a parse of a changed file moves for
/// nodes nothing changed.
fn same_shape_and_values(a: &OverseerNode, b: &OverseerNode) -> bool {
    a.node_type == b.node_type
        && a.name == b.name
        && a.is_hierarchy_transparent == b.is_hierarchy_transparent
        && a.parameters == b.parameters
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|(a, b)| same_shape_and_values(a, b))
}

fn repeats(segments: &[String]) -> bool {
    let mut seen = HashSet::with_capacity(segments.len());
    segments.iter().any(|s| !seen.insert(s.as_str()))
}

/// Where an entry kept is among the new children, and where it was among the old.
type KeptAt = (usize, usize);

/// A node's children as entries kept or sent, when they can be told that way: with no wrapper
/// among them, so each child is one step of an address, and with at least one kept - otherwise
/// the whole node says the same in fewer words. Matched by address, as everything here is, so in
/// a list naming its entries by place an entry kept may be a neighbour of the one it was, with
/// what differs following as changes of its own.
///
/// The entries, and for each one kept its index among the new children and the old.
fn entries_of(
    was: &OverseerNode,
    node: &OverseerNode,
    before: &[String],
    after: &[String],
) -> Option<(Vec<Entry>, Vec<KeptAt>)> {
    let plain = |n: &OverseerNode| !n.children.iter().any(addressing::is_wrapper);
    if !plain(was) || !plain(node) || before.len() != was.children.len() || after.len() != node.children.len() {
        return None;
    }
    let stood: HashMap<&str, usize> = before.iter().enumerate().map(|(at, s)| (s.as_str(), at)).collect();
    let mut entries = Vec::with_capacity(after.len());
    let mut kept = Vec::new();
    for (at, segment) in after.iter().enumerate() {
        match stood.get(segment.as_str()) {
            Some(&from) => {
                kept.push((at, from));
                entries.push(Entry::Kept { kept: from, name: node.children[at].name.to_string() });
            }
            None => entries.push(Entry::New { node: node.children[at].clone() }),
        }
    }
    if kept.is_empty() {
        return None;
    }
    Some((entries, kept))
}

/// Apply changes to the document they were worked out against, as the page does.
///
/// The page has its own copy, in `applyDocumentChanges`; this one is what the tests hold an
/// answer to - that applied to the document before, it gives the document after. In order,
/// because what changed inside a list's entries is located in their new order, and removals
/// last and from the end, because they are located in the document as it was.
pub fn apply(nodes: &mut Vec<OverseerNode>, changes: Vec<DocumentChange>) {
    fn siblings<'a>(nodes: &'a mut Vec<OverseerNode>, parent: &[usize]) -> Option<&'a mut Vec<OverseerNode>> {
        let mut list = nodes;
        for at in parent {
            list = &mut list.get_mut(*at)?.children;
        }
        Some(list)
    }
    fn at<'a>(nodes: &'a mut Vec<OverseerNode>, path: &[usize]) -> Option<&'a mut OverseerNode> {
        let (last, parent) = path.split_last()?;
        siblings(nodes, parent)?.get_mut(*last)
    }
    let mut removals = Vec::new();
    for change in changes {
        match change {
            DocumentChange::Parameters { path, parameters, .. } => {
                if let Some(node) = at(nodes, &path) {
                    node.parameters = parameters;
                }
            }
            DocumentChange::Subtree { path, node, .. } => {
                let Some((last, parent)) = path.split_last() else { continue };
                let Some(list) = siblings(nodes, parent) else { continue };
                if *last == list.len() {
                    list.push(node);
                } else if let Some(slot) = list.get_mut(*last) {
                    *slot = node;
                }
            }
            DocumentChange::Entries { path, entries, .. } => {
                let Some(list) = at(nodes, &path) else { continue };
                let mut before: Vec<Option<OverseerNode>> =
                    std::mem::take(&mut list.children).into_iter().map(Some).collect();
                list.children = entries
                    .into_iter()
                    .filter_map(|entry| match entry {
                        Entry::Kept { kept, name } => before.get_mut(kept)?.take().map(|mut node| {
                            node.name = name.into();
                            node
                        }),
                        Entry::New { node } => Some(node),
                    })
                    .collect();
            }
            DocumentChange::Removed { path, .. } => removals.push(path),
        }
    }
    removals.sort();
    for path in removals.into_iter().rev() {
        let Some((last, parent)) = path.split_last() else { continue };
        if let Some(list) = siblings(nodes, parent) {
            if *last < list.len() {
                list.remove(*last);
            }
        }
    }
}
