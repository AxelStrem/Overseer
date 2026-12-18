use crate::marks;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use crate::interned::Name;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, OverseerError>;

/// One node of a document.
///
/// A worked-out document is mostly nodes - a generated tracker of 1,200 items holds 144,000 of
/// them - so what every node carries is paid many times over, and copied on every clone of the
/// tree. Fields that few nodes set are kept out of the struct, the rare strings behind one box,
/// `extras`; the index, the fingerprint and the source id are numbers, with a niche for none.
/// That took a node from 240 bytes to 168, and its type, held once for the process as a `Name`
/// rather than as a string of its own, to 160. The engine's commonest marks, held in eight bytes
/// of `Params` rather than as parameters of their own, took it back to 168 - see `Params`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OverseerNode {
    pub name: String,
    pub parameters: Params,
    pub children: Vec<OverseerNode>,
    pub node_type: Name, // The original type (tab, div, etc.), one of a handful of names
    // Original child order index relative to its siblings as parsed (used for stable round-trip
    // ordering), stored as one more than the index so that `None` costs no extra word.
    pub(crate) child_original_index: Option<std::num::NonZeroU32>,
    // If true, children are accessible as if they belong to parent
    pub is_hierarchy_transparent: bool,
    // Whether this node's value line was authored using dash shorthand (- name = value)
    pub authored_dash: bool,
    // Whether this node was authored with `+` in the type's place: an element new to the template
    // instance it is in, placed where it is written rather than matched onto an inherited one.
    pub authored_plus: bool,
    // Number of blank (empty) lines that preceded this node in the source
    pub leading_blank_lines: u8,
    // Parameter insertion order as authored (list of keys) - used to preserve ordering fidelity.
    // Shared by the copies a template makes - see `ParamOrder`.
    pub param_order: ParamOrder,
    // A fingerprint of the source the node was read from. A fingerprint of 0 is held as none: the
    // node is then taken for changed and written out from its value, which is always correct.
    pub(crate) source_fingerprint: Option<std::num::NonZeroU64>,
    // Snapshot of original source trivia and spans (runtime metadata only).
    //
    // Shared rather than owned. Every node carries one, and a template's instances carry copies
    // of the declaration's - so the food tracker held its 110 KB of text thirty-five times over,
    // 584 bytes of each node were this field, and every copy of a document copied all of it.
    // Read far more often than changed; a change makes the node its own copy, `Arc::make_mut`.
    pub source_snapshot: Option<std::sync::Arc<NodeSourceSnapshot>>,
    // What only a few nodes have; `None` whenever all of it is.
    pub(crate) extras: Option<Box<NodeExtras>>,
    // Which parse issued the node's snapshot, and its number in that parse: the id the source
    // registry knows it by, `SourceRegistry::join_id`, held as its two numbers. Every node a parse
    // reads has one, and the nodes of a part a formula reads are copied whole, so an id held as a
    // string is an allocation on each copy. Behind the `extras` box it was two, and a cold open of
    // a large tracker took 5% longer; held as numbers it is none.
    pub(crate) source_key: Option<(std::num::NonZeroU64, u64)>,
}

/// The order a node's parameters were written in, by name: for writing them back in that order.
///
/// Held behind one shared pointer, which every copy of the node shares - every entry of a list
/// copies its template's nodes, and as a list of its own each copy held the template's order
/// again, 1.7 MB of a catalogue of 1,000 foods - and none at all when nothing was written, as for
/// most nodes made rather than read. Read as the list of names it is.
#[derive(Clone, Default)]
pub struct ParamOrder(Option<std::sync::Arc<Vec<Name>>>);

impl ParamOrder {
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// Where the names are held, for a memory sum that counts what copies share once.
    pub fn shared_at(&self) -> Option<usize> {
        self.0.as_ref().map(|order| std::sync::Arc::as_ptr(order) as usize)
    }
}

impl std::ops::Deref for ParamOrder {
    type Target = [Name];
    fn deref(&self) -> &[Name] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }
}

impl From<Vec<Name>> for ParamOrder {
    fn from(order: Vec<Name>) -> Self {
        ParamOrder((!order.is_empty()).then(|| std::sync::Arc::new(order)))
    }
}

impl PartialEq for ParamOrder {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for ParamOrder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Serialize for ParamOrder {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

/// The fields of a node that few nodes set: on a worked-out tracker, none of the template paths
/// (they are resolved away) and 1% of the raw literals.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct NodeExtras {
    // Path to a template node, e.g., "../TaskTemplate"
    template: Option<String>,
    // Raw literal for this node's value (if it was an explicitly authored numeric with formatting
    // such as trailing zeros)
    raw_value_literal: Option<String>,
}

impl NodeExtras {
    fn is_empty(&self) -> bool {
        self.template.is_none() && self.raw_value_literal.is_none()
    }
}

impl OverseerNode {
    pub fn template(&self) -> Option<&str> {
        self.extras.as_ref()?.template.as_deref()
    }

    pub fn raw_value_literal(&self) -> Option<&str> {
        self.extras.as_ref()?.raw_value_literal.as_deref()
    }

    /// The id the source registry knows this node's snapshot by - see `source_key`.
    pub fn source_id(&self) -> Option<String> {
        self.source_key.map(|(scope, node)| crate::source_registry::SourceRegistry::join_id(scope.get(), node))
    }

    /// The same id as the parse that issued it and the node's number in that parse.
    pub fn source_id_parts(&self) -> Option<(u64, u64)> {
        self.source_key.map(|(scope, node)| (scope.get(), node))
    }

    pub fn set_template(&mut self, template: Option<String>) {
        self.set_extra(template, |e| &mut e.template);
    }

    pub fn set_raw_value_literal(&mut self, raw: Option<String>) {
        self.set_extra(raw, |e| &mut e.raw_value_literal);
    }

    /// Set the id from its string form. Every id is made by `SourceRegistry::join_id` and has a
    /// scope of at least 1, so none is lost; one that does not read as an id is held as none.
    pub fn set_source_id(&mut self, id: Option<String>) {
        self.source_key = id
            .as_deref()
            .and_then(crate::source_registry::SourceRegistry::split_id)
            .and_then(|(scope, node)| Some((std::num::NonZeroU64::new(scope)?, node)));
    }

    /// Set one of the rare fields, making the box only for a value and dropping it once the last
    /// value goes, so that a node with none of them is never told apart from one without the box.
    fn set_extra(&mut self, value: Option<String>, field: fn(&mut NodeExtras) -> &mut Option<String>) {
        match (&mut self.extras, value) {
            (None, None) => {}
            (Some(extras), None) => {
                *field(extras) = None;
                if extras.is_empty() {
                    self.extras = None;
                }
            }
            (extras, value) => *field(extras.get_or_insert_with(Default::default)) = value,
        }
    }

    pub fn child_original_index(&self) -> Option<usize> {
        self.child_original_index.map(|i| i.get() as usize - 1)
    }

    pub fn set_child_original_index(&mut self, index: Option<usize>) {
        self.child_original_index = index.map(|i| {
            let stored = u32::try_from(i).unwrap_or(u32::MAX - 1).min(u32::MAX - 1) + 1;
            std::num::NonZeroU32::new(stored).expect("one more than an index is never 0")
        });
    }

    pub fn source_fingerprint(&self) -> Option<u64> {
        self.source_fingerprint.map(|f| f.get())
    }

    pub fn set_source_fingerprint(&mut self, fingerprint: Option<u64>) {
        self.source_fingerprint = fingerprint.and_then(std::num::NonZeroU64::new);
    }

    /// The heap the rare fields hold, box and strings, for the caches' and harness's sums.
    pub fn extras_bytes(&self) -> usize {
        self.extras.as_ref().map_or(0, |e| {
            std::mem::size_of::<NodeExtras>()
                + [&e.template, &e.raw_value_literal]
                    .into_iter()
                    .flatten()
                    .map(String::capacity)
                    .sum::<usize>()
        })
    }
}

// The wire form is what it was while these were plain fields, written in the same order under the
// same names, so the page, the disk cache and the tests read the same objects.
//
// Every field below that is usually at its default is left out of the wire form rather than
// sent as `null`, `false`, `0` or `[]`. They all read back as their default, so nothing is
// lost - what is saved is a fixed toll on every node, and a document is mostly nodes.
//
// It is a fixed toll worth minding: opening tasks.os hands back 5801 nodes, and seven such
// fields at twenty-odd bytes each came to most of a megabyte of the four it sent. That is
// paid on every open, over whatever connection the person happens to be on.
impl Serialize for OverseerNode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.write(None, serializer)
    }
}

impl OverseerNode {
    /// The node written as the page or the disk is given it; `against` is the node it is thinned
    /// against in what the page is sent - see `Against`.
    fn write<S: serde::Serializer>(&self, against: Option<Against<'_>>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        struct Children<'a>(&'a Vec<OverseerNode>, bool, Option<Against<'a>>);
        impl Serialize for Children<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
                children_out(self.0, self.1, self.2, serializer)
            }
        }
        struct Thinned<'a>(&'a Params, &'a Params);
        impl Serialize for Thinned<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
                self.0.thinned_against(self.1, serializer)
            }
        }
        let page = writing_for_the_page();
        let against = against.filter(|_| page && THINNED.with(|on| on.get()));
        let cut = page && cut_for_the_page(self);
        let template = self.template();
        let raw_value_literal = self.raw_value_literal().filter(|_| !page);
        let child_original_index = self.child_original_index().filter(|_| !page);
        let source_id = if page { None } else { self.source_id() };
        let source_fingerprint = self.source_fingerprint().filter(|_| !page);
        let children = (!no_children_or_a_square(&self.children) || leads_with_copies(&self.children))
            && !(page && actions_the_page_does_not_read(self));
        // Whether the reader has to be told the node is transparent: against a node that says
        // the same, it is not.
        let transparent = match &against {
            Some(a) => (self.is_hierarchy_transparent != a.node.is_hierarchy_transparent).then_some(self.is_hierarchy_transparent),
            None => self.is_hierarchy_transparent.then_some(true),
        };
        let thin = against.as_ref().is_some_and(|a| a.entry);
        let param_order = !self.param_order.is_empty() && !page;
        let authored_dash = self.authored_dash && !page;
        let leading_blank_lines = self.leading_blank_lines != 0 && !page;
        let len = 3
            + [
                template.is_some(),
                children,
                transparent.is_some(),
                thin,
                param_order,
                raw_value_literal.is_some(),
                authored_dash,
                self.authored_plus,
                child_original_index.is_some(),
                leading_blank_lines,
                source_id.is_some(),
                source_fingerprint.is_some(),
            ]
            .iter()
            .filter(|on| **on)
            .count();
        let mut out = serializer.serialize_struct("OverseerNode", len)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("node_type", &self.node_type)?;
        match template {
            Some(t) => out.serialize_field("template", t)?,
            None => out.skip_field("template")?,
        }
        match &against {
            Some(a) => out.serialize_field("parameters", &Thinned(&self.parameters, &a.node.parameters))?,
            None => out.serialize_field("parameters", &self.parameters)?,
        }
        if thin {
            out.serialize_field("thin", &true)?;
        } else {
            out.skip_field("thin")?;
        }
        if children {
            let within = against.filter(|a| a.sends_children());
            out.serialize_field("children", &Children(&self.children, cut, within))?;
        } else {
            out.skip_field("children")?;
        }
        match transparent {
            Some(said) => out.serialize_field("is_hierarchy_transparent", &said)?,
            None => out.skip_field("is_hierarchy_transparent")?,
        }
        if param_order {
            out.serialize_field("param_order", &self.param_order)?;
        } else {
            out.skip_field("param_order")?;
        }
        match raw_value_literal {
            Some(raw) => out.serialize_field("raw_value_literal", raw)?,
            None => out.skip_field("raw_value_literal")?,
        }
        if authored_dash {
            out.serialize_field("authored_dash", &true)?;
        } else {
            out.skip_field("authored_dash")?;
        }
        if self.authored_plus {
            out.serialize_field("authored_plus", &true)?;
        } else {
            out.skip_field("authored_plus")?;
        }
        match child_original_index {
            Some(index) => out.serialize_field("child_original_index", &index)?,
            None => out.skip_field("child_original_index")?,
        }
        if leading_blank_lines {
            out.serialize_field("leading_blank_lines", &self.leading_blank_lines)?;
        } else {
            out.skip_field("leading_blank_lines")?;
        }
        match source_id {
            Some(id) => out.serialize_field("source_id", &id)?,
            None => out.skip_field("source_id")?,
        }
        match source_fingerprint {
            Some(fingerprint) => out.serialize_field("source_fingerprint", &fingerprint)?,
            None => out.skip_field("source_fingerprint")?,
        }
        out.end()
    }
}

/// A node as it is read: the fields as they were declared, made into a node after.
#[derive(Deserialize)]
#[serde(rename = "OverseerNode")]
struct NodeIn {
    name: String,
    node_type: Name,
    #[serde(default)]
    template: Option<String>,
    parameters: Params,
    #[serde(default)]
    children: Vec<OverseerNode>,
    #[serde(default)]
    is_hierarchy_transparent: bool,
    #[serde(default)]
    param_order: Vec<Name>,
    #[serde(default)]
    raw_value_literal: Option<String>,
    #[serde(default)]
    authored_dash: bool,
    #[serde(default)]
    authored_plus: bool,
    #[serde(default)]
    child_original_index: Option<usize>,
    #[serde(default)]
    leading_blank_lines: u8,
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    source_fingerprint: Option<u64>,
}

impl<'de> Deserialize<'de> for OverseerNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let read = NodeIn::deserialize(deserializer)?;
        let mut node = OverseerNode {
            name: read.name,
            node_type: read.node_type,
            parameters: read.parameters,
            children: read.children,
            is_hierarchy_transparent: read.is_hierarchy_transparent,
            param_order: read.param_order.into(),
            authored_dash: read.authored_dash,
            authored_plus: read.authored_plus,
            leading_blank_lines: read.leading_blank_lines,
            ..Default::default()
        };
        node.set_template(read.template);
        node.set_raw_value_literal(read.raw_value_literal);
        node.set_source_id(read.source_id);
        node.set_child_original_index(read.child_original_index);
        node.set_source_fingerprint(read.source_fingerprint);
        Ok(node)
    }
}

/// A node's parameters: a short list of names and values, looked through in order, and the
/// engine's commonest marks held beside it in a few bytes.
///
/// It was a hash table per node, and a node holds eight to ten parameters - twenty at the most, on
/// the real documents - so the table was most of what the parameters cost: sixteen slots of
/// seventy-three bytes for ten entries, on each of the food tracker's nine thousand nodes. A list
/// is the entries and nothing else, and looking through ten names is no slower than hashing one.
///
/// The same methods the table was used through, so the code reading and writing parameters did
/// not change. Equal regardless of order, as the table was: a change to a node is found by
/// comparing its parameters, and the same ones in another order are not a change. Written and
/// read as a map, so the page sees the object it always has.
///
/// A name is a `Name`, held once for the whole process: a document has a few hundred distinct
/// parameter names over hundreds of thousands of parameters. Lookups still take `&str`.
///
/// Half the entries of a worked-out tree were the engine's own marks, and most of those the seven
/// of `HELD` - a flag, one of a few words, or a small count - on nearly every node: 31.8 MB of the
/// generated tracker's 114. Each is held as the place of its value among the values it takes, in
/// `Held`, and is read, written, compared, copied and serialized through the same methods as any
/// other parameter, so nothing that copies or strips a node's parameters wholesale can drop one.
/// A value that has no place there - a count too large, a type that is a template's name - is
/// listed as any other parameter is.
///
/// A template marks each parameter it gave with `_template_<key>`, holding the value it gave,
/// so the writer leaves it out while it is unchanged. Nearly every such mark held what its
/// parameter holds - 19% of the generated tracker, as a copy of every value an entry took from
/// its template. Such a mark is a bit in `Held` beside the parameter's place in the list, and
/// reads as the parameter's value. Once the parameter is given another value, or taken away, the
/// mark is listed with the value the template gave, as any other parameter, and goes on saying
/// what it said. Either way it is read, written, compared, iterated and serialized as the
/// parameter `_template_<key>`.
#[derive(Clone, Default)]
pub struct Params {
    listed: Listed,
    held: Held,
}

/// The parameters `Params` lists, in order: first those it shares with the other copies of the
/// same node, then its own.
///
/// Every entry of a list is a copy of its template's nodes, and nearly every parameter of such a
/// copy is one its template gave and it kept - a label, a suffix, a precision, a width - so a
/// catalogue of 10,000 foods held 1.8 million slots, 86 MB, most of them the same forty nodes'
/// parameters over again. A copy made to be handed out many times over (`Params::share`) holds
/// them once, behind an `Arc` its copies share; what a copy is given after it - a value worked out
/// for it, a mark - is listed as its own, after the shared ones. A change to one of the shared
/// slots makes the copy its own list first, as `Arc::make_mut` would, so no other copy sees it.
///
/// Read by place as one list, so `Params` and its bits of what a template gave count places the
/// same whichever part a slot is in.
#[derive(Clone, Default)]
struct Listed {
    shared: Option<std::sync::Arc<[(Name, OverseerValue)]>>,
    own: Vec<(Name, OverseerValue)>,
}

type ListedIter<'a> =
    std::iter::Chain<std::slice::Iter<'a, (Name, OverseerValue)>, std::slice::Iter<'a, (Name, OverseerValue)>>;

impl Listed {
    fn shared(&self) -> &[(Name, OverseerValue)] {
        self.shared.as_deref().unwrap_or(&[])
    }

    fn len(&self) -> usize {
        self.shared().len() + self.own.len()
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn iter(&self) -> ListedIter<'_> {
        self.shared().iter().chain(self.own.iter())
    }

    /// Its own list, the shared slots copied into it first.
    fn make_own(&mut self) -> &mut Vec<(Name, OverseerValue)> {
        if let Some(shared) = self.shared.take() {
            let mut all = Vec::with_capacity(shared.len() + self.own.len());
            all.extend(shared.iter().cloned());
            all.append(&mut self.own);
            self.own = all;
        }
        &mut self.own
    }

    fn push(&mut self, slot: (Name, OverseerValue)) {
        self.own.push(slot);
    }

    fn extend(&mut self, slots: impl IntoIterator<Item = (Name, OverseerValue)>) {
        self.own.extend(slots);
    }

    fn remove(&mut self, at: usize) -> (Name, OverseerValue) {
        let shared = self.shared().len();
        if at >= shared {
            return self.own.remove(at - shared);
        }
        self.make_own().remove(at)
    }

    fn clear(&mut self) {
        self.shared = None;
        self.own.clear();
    }

    /// Keeps the slots whose place `keep` says, sharing on what it shares if it keeps all of that.
    fn keep_places(&mut self, keep: &[bool]) {
        let shared = self.shared().len();
        let (list, from) = if keep[..shared].iter().all(|&k| k) {
            (&mut self.own, shared)
        } else {
            (self.make_own(), 0)
        };
        let mut at = from;
        list.retain(|_| {
            at += 1;
            keep[at - 1]
        });
    }

    /// Everything listed, shared from now on: a copy of this one shares it rather than copying it.
    fn share(&mut self) {
        if self.own.is_empty() {
            return;
        }
        let own = std::mem::take(&mut self.own);
        let all: std::sync::Arc<[(Name, OverseerValue)]> =
            self.shared().iter().cloned().chain(own).collect();
        self.shared = Some(all);
    }

    fn into_vec(mut self) -> Vec<(Name, OverseerValue)> {
        std::mem::take(self.make_own())
    }
}

impl std::ops::Index<usize> for Listed {
    type Output = (Name, OverseerValue);
    fn index(&self, at: usize) -> &(Name, OverseerValue) {
        let shared = self.shared();
        if at < shared.len() {
            &shared[at]
        } else {
            &self.own[at - shared.len()]
        }
    }
}

/// A slot to change in place: one of the shared ones makes the list its own first.
impl std::ops::IndexMut<usize> for Listed {
    fn index_mut(&mut self, at: usize) -> &mut (Name, OverseerValue) {
        let shared = self.shared().len();
        if at >= shared {
            return &mut self.own[at - shared];
        }
        &mut self.make_own()[at]
    }
}

/// The marks `Params` holds in `Held` rather than in its list, in the order `Held` keeps them.
const HELD: [&str; 7] = [
    marks::TEMPLATE_NODE,
    marks::EXPLICIT_CHILD_OVERRIDE,
    marks::EFFECTIVE_LAYOUT,
    marks::LABEL_LAYOUT,
    marks::ORIGINAL_TYPE,
    marks::WRITTEN_UP,
    marks::WRITTEN_AT,
];

/// Which of `HELD` a key is.
fn held_mark(key: &str) -> Option<usize> {
    if !key.starts_with('_') {
        return None;
    }
    match key {
        marks::TEMPLATE_NODE => Some(0),
        marks::EXPLICIT_CHILD_OVERRIDE => Some(1),
        marks::EFFECTIVE_LAYOUT => Some(2),
        marks::LABEL_LAYOUT => Some(3),
        marks::ORIGINAL_TYPE => Some(4),
        marks::WRITTEN_UP => Some(5),
        marks::WRITTEN_AT => Some(6),
        _ => None,
    }
}

/// The names of `HELD`, for what iterating the parameters hands out.
static HELD_KEYS: std::sync::LazyLock<[Name; 7]> = std::sync::LazyLock::new(|| HELD.map(Name::new));

/// The values each of `HELD` is held for, in the order their places count. A count is held up to
/// where these stop: where in its block an element was written, and how many unnamed nodes it is
/// below the block's own.
static HELD_VALUES: std::sync::LazyLock<[Vec<OverseerValue>; 7]> = std::sync::LazyLock::new(|| {
    let flag = || vec![OverseerValue::Boolean(true), OverseerValue::Boolean(false)];
    let words = |words: &[&str]| words.iter().map(|w| OverseerValue::String(w.to_string())).collect();
    let counts = |to: i64| (0..to).map(OverseerValue::Integer).collect();
    let mut types: Vec<&str> = crate::bases::TYPES.to_vec();
    types.push("-");
    [
        flag(),
        flag(),
        words(&["vertical", "horizontal", "flow"]),
        words(&["horizontal", "vertical"]),
        words(&types),
        counts(64),
        counts(1024),
    ]
});

/// The bits each of `HELD` takes in `Held`: enough for the place of the last of its values.
const HELD_BITS: [u32; 7] = [2, 2, 2, 2, 5, 7, 11];

/// Where each of `HELD` starts in `Held`.
const HELD_SHIFT: [u32; 7] = [0, 2, 4, 6, 8, 13, 20];

/// How many of the first listed parameters `Held` can mark as given by a template: the high half
/// of its bits. A parameter listed after them that a template gave has its mark listed.
const GIVEN_BITS: usize = 32;

/// The marks of `HELD`, each as the place, counted from 1, of its value in `HELD_VALUES`, and 0
/// where the mark is not there, in the bits of the low half `HELD_BITS` gives it; and in the high
/// half, a bit for each of the first `GIVEN_BITS` listed parameters, set where the parameter's
/// value is the one its template gave. Eight bytes, so a node is no larger than its 168.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Held(u64);

impl Held {
    fn place(&self, mark: usize) -> usize {
        ((self.0 >> HELD_SHIFT[mark]) & ((1 << HELD_BITS[mark]) - 1)) as usize
    }

    fn set(&mut self, mark: usize, place: usize) {
        let bits = ((1u64 << HELD_BITS[mark]) - 1) << HELD_SHIFT[mark];
        self.0 = (self.0 & !bits) | ((place as u64) << HELD_SHIFT[mark]);
    }

    /// Which of the first listed parameters a template gave, a bit each.
    fn given(&self) -> u32 {
        (self.0 >> 32) as u32
    }

    fn set_given(&mut self, given: u32) {
        self.0 = (self.0 & u32::MAX as u64) | ((given as u64) << 32);
    }

    /// The place `value` has among the values `mark` is held for, if it has one that fits.
    fn place_of(mark: usize, value: &OverseerValue) -> Option<usize> {
        let values = &HELD_VALUES[mark];
        let place = match value {
            // Only the counts hold numbers, each at its own place.
            OverseerValue::Integer(n) => usize::try_from(*n)
                .ok()
                .filter(|&i| values.get(i) == Some(value))?,
            OverseerValue::Boolean(_) | OverseerValue::String(_) => values.iter().position(|v| v == value)?,
            _ => return None,
        } + 1;
        (place < 1 << HELD_BITS[mark]).then_some(place)
    }

    fn value(&self, mark: usize) -> Option<&'static OverseerValue> {
        let place = self.place(mark);
        (place != 0).then(|| &HELD_VALUES[mark][place - 1])
    }

    fn count(&self) -> usize {
        (0..HELD.len()).filter(|&mark| self.place(mark) != 0).count()
    }
}

/// The parameters listed, shared and own - see `Params::slots`.
pub struct Slots<'a> {
    inner: ListedIter<'a>,
    left: usize,
}

impl<'a> Iterator for Slots<'a> {
    type Item = (&'a Name, &'a OverseerValue);
    fn next(&mut self) -> Option<Self::Item> {
        let (key, value) = self.inner.next()?;
        self.left -= 1;
        Some((key, value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for Slots<'_> {}

/// The marks held in `Held`, as parameters.
#[derive(Clone)]
pub struct HeldIter<'a> {
    held: Held,
    next: usize,
    _of: std::marker::PhantomData<&'a Params>,
}

impl<'a> Iterator for HeldIter<'a> {
    type Item = (&'a Name, &'a OverseerValue);
    fn next(&mut self) -> Option<Self::Item> {
        while self.next < HELD.len() {
            let mark = self.next;
            self.next += 1;
            if let Some(value) = self.held.value(mark) {
                return Some((&HELD_KEYS[mark], value));
            }
        }
        None
    }
}

/// The marks of what a template gave that `Held` holds as bits, as parameters: `_template_<key>`
/// with the value of `key`.
#[derive(Clone)]
pub struct GivenIter<'a> {
    listed: &'a Listed,
    left: u32,
}

impl<'a> Iterator for GivenIter<'a> {
    type Item = (&'a Name, &'a OverseerValue);
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        let at = self.left.trailing_zeros() as usize;
        self.left &= self.left - 1;
        let (key, value) = &self.listed[at];
        Some((template_name(key), value))
    }
}

/// The parameters listed, and then the marks held in `Held`.
type OwnIter<'a> = std::iter::Chain<
    std::iter::Map<
        ListedIter<'a>,
        fn(&'a (Name, OverseerValue)) -> (&'a Name, &'a OverseerValue),
    >,
    HeldIter<'a>,
>;

/// Every parameter: those listed, the marks held, and then the marks of what a template gave
/// that are held as bits.
pub type ParamsIter<'a> = std::iter::Chain<OwnIter<'a>, GivenIter<'a>>;

/// The key a mark `_template_<key>` is of, if `key` is such a mark. `_template_node` and
/// `_template_origin` are marks of their own, of no parameter.
fn given_of(key: &str) -> Option<&str> {
    if !key.starts_with('_') || key == marks::TEMPLATE_NODE || key == marks::TEMPLATE_ORIGIN {
        return None;
    }
    key.strip_prefix(marks::TEMPLATE_PREFIX).filter(|base| !base.is_empty())
}

/// The names of the marks `_template_<key>`, by `key`.
static TEMPLATE_NAMES: std::sync::LazyLock<parking_lot::RwLock<HashMap<Name, &'static Name>>> =
    std::sync::LazyLock::new(Default::default);

/// `_template_<key>`, as a name iterating the parameters can hand out a reference to. Kept for
/// the life of the process: there is one for each parameter a template gives, a few hundred
/// names at most.
fn template_name(key: &Name) -> &'static Name {
    if let Some(name) = TEMPLATE_NAMES.read().get(key) {
        return name;
    }
    let mut names = TEMPLATE_NAMES.write();
    *names
        .entry(key.clone())
        .or_insert_with(|| Box::leak(Box::new(Name::new(&marks::template_of(key)))))
}

impl Params {
    pub fn new() -> Self {
        Params::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Params {
            listed: Listed { shared: None, own: Vec::with_capacity(capacity) },
            held: Held::default(),
        }
    }

    /// The room its own list has; the slots it shares take none of it.
    pub fn capacity(&self) -> usize {
        self.listed.own.capacity()
    }

    /// The parameters that take a slot of the list, the marks held in a few bytes left out: what
    /// the parameters cost, for the memory sums. The shared ones are among them - see
    /// `shared_slots` for telling them apart.
    pub fn slots(&self) -> Slots<'_> {
        Slots { inner: self.listed.iter(), left: self.listed.len() }
    }

    /// The slots this node shares with the other copies of it, and the slots of its own: a
    /// memory sum counts the shared ones once, by where they are, however many nodes hold them.
    pub fn shared_slots(&self) -> Option<&std::sync::Arc<[(Name, OverseerValue)]>> {
        self.listed.shared.as_ref()
    }

    pub fn own_slots(&self) -> &[(Name, OverseerValue)] {
        &self.listed.own
    }

    /// Everything listed so far is shared from now on by every copy made of these parameters:
    /// for a node about to be copied many times over, as a list's template is into each of its
    /// entries. Reads, writes and comparisons are as they were; a write to one of the shared
    /// parameters makes the copy that writes it its own list.
    pub fn share(&mut self) {
        self.listed.share();
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.listed.iter().position(|(k, _)| k == key)
    }

    /// Whether the parameter listed at `at` holds the value its template gave, as a bit.
    fn given_at(&self, at: usize) -> bool {
        at < GIVEN_BITS && self.held.given() & (1 << at) != 0
    }

    fn set_given_at(&mut self, at: usize, given: bool) {
        let bit = 1 << at;
        let all = self.held.given();
        self.held.set_given(if given { all | bit } else { all & !bit });
    }

    /// Where the parameter is listed whose mark `_template_<key>` is held as a bit.
    fn given_position(&self, key: &str) -> Option<usize> {
        if self.held.given() == 0 {
            return None;
        }
        self.position(key).filter(|&at| self.given_at(at))
    }

    /// Where the parameter is listed that `key` is, or that `key` is the mark of, where that mark
    /// is held as a bit.
    fn given_position_of(&self, key: &str) -> Option<usize> {
        match given_of(key) {
            Some(of) => self.given_position(of),
            None if self.held.given() != 0 => self.position(key).filter(|&at| self.given_at(at)),
            None => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&OverseerValue> {
        if let Some(value) = held_mark(key).and_then(|mark| self.held.value(mark)) {
            return Some(value);
        }
        if let Some(at) = given_of(key).and_then(|of| self.given_position(of)) {
            return Some(&self.listed[at].1);
        }
        self.listed.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut OverseerValue> {
        self.list_held(key);
        self.list_given(key);
        let at = self.position(key)?;
        Some(&mut self.listed[at].1)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Set a parameter, handing back what it held before.
    pub fn insert(&mut self, key: impl Into<Name>, value: OverseerValue) -> Option<OverseerValue> {
        let key = key.into();
        if let Some(mark) = held_mark(&key) {
            let before = self.held.value(mark).cloned();
            self.held.set(mark, 0);
            if let Some(place) = Held::place_of(mark, &value) {
                self.held.set(mark, place);
                return before.or_else(|| self.remove_listed(&key));
            }
            return self.insert_listed(key, value).or(before);
        }
        if let Some(of) = given_of(&key) {
            if let Some(at) = self.position(of) {
                if self.given_at(at) {
                    if self.listed[at].1 == value {
                        return Some(value);
                    }
                    self.set_given_at(at, false);
                    let before = self.listed[at].1.clone();
                    self.insert_listed(key, value);
                    return Some(before);
                }
                if at < GIVEN_BITS && self.listed[at].1 == value {
                    self.set_given_at(at, true);
                    return self.remove_listed(&key);
                }
            }
        }
        self.insert_listed(key, value)
    }

    fn insert_listed(&mut self, key: Name, value: OverseerValue) -> Option<OverseerValue> {
        match self.position(&key) {
            Some(at) if self.given_at(at) => {
                if self.listed[at].1 == value {
                    return Some(value);
                }
                // What the template gave is no longer the parameter's value, so its mark keeps it.
                self.set_given_at(at, false);
                let before = std::mem::replace(&mut self.listed[at].1, value);
                self.listed.push((template_name(&key).clone(), before.clone()));
                Some(before)
            }
            // Set to what it holds, a shared slot stays shared.
            Some(at) if self.listed[at].1 == value => Some(value),
            Some(at) => Some(std::mem::replace(&mut self.listed[at].1, value)),
            None => {
                self.listed.push((key, value));
                None
            }
        }
    }

    fn remove_listed(&mut self, key: &str) -> Option<OverseerValue> {
        self.position(key).map(|at| self.remove_at(at))
    }

    /// Takes the parameter listed at `at` out, and the bits of those after it down with them. A
    /// mark held as its bit outlives it, listed, as it did when every mark was listed.
    fn remove_at(&mut self, at: usize) -> OverseerValue {
        let given = self.given_at(at);
        let (key, value) = self.listed.remove(at);
        let all = self.held.given();
        if all != 0 && at < GIVEN_BITS {
            let before = (1u32 << at) - 1;
            self.held.set_given((all & before) | ((all >> 1) & !before));
        }
        if given {
            self.listed.push((template_name(&key).clone(), value.clone()));
        }
        value
    }

    /// Moves a held mark into the list, where it can be handed out to be changed in place.
    fn list_held(&mut self, key: &str) {
        if let Some(mark) = held_mark(key) {
            if let Some(value) = self.held.value(mark) {
                self.held.set(mark, 0);
                self.listed.push((HELD_KEYS[mark].clone(), value.clone()));
            }
        }
    }

    /// Lists the mark of what a template gave, where it was a bit, before `key` - the mark, or the
    /// parameter it marks - is handed out to be changed in place: a change made through the
    /// reference is then a change of the one, and not of both.
    fn list_given(&mut self, key: &str) {
        if let Some(at) = self.given_position_of(key) {
            self.set_given_at(at, false);
            let (of, value) = &self.listed[at];
            let mark = (template_name(of).clone(), value.clone());
            self.listed.push(mark);
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<OverseerValue> {
        if let Some(mark) = held_mark(key) {
            if let Some(value) = self.held.value(mark) {
                self.held.set(mark, 0);
                return Some(value.clone());
            }
        }
        if let Some(at) = given_of(key).and_then(|of| self.given_position(of)) {
            self.set_given_at(at, false);
            return Some(self.listed[at].1.clone());
        }
        self.remove_listed(key)
    }

    /// Marks each listed parameter `which` picks as given by the template, with the value it
    /// holds now: as setting `_template_<key>` to its value does, without the copy.
    pub fn mark_given(&mut self, mut which: impl FnMut(&str) -> bool) {
        // A mark already listed for a parameter picked holds what an earlier template gave.
        if self.listed.iter().any(|(k, _)| given_of(k).is_some()) {
            let stale: Vec<usize> = (0..self.listed.len())
                .filter(|&at| {
                    given_of(&self.listed[at].0).is_some_and(|of| self.position(of).is_some() && which(of))
                })
                .collect();
            for at in stale.into_iter().rev() {
                self.remove_at(at);
            }
        }
        let mut listed = Vec::new();
        for at in 0..self.listed.len() {
            if self.given_at(at) || !which(&self.listed[at].0) {
                continue;
            }
            if at < GIVEN_BITS {
                self.set_given_at(at, true);
            } else {
                let (key, value) = &self.listed[at];
                listed.push((template_name(key).clone(), value.clone()));
            }
        }
        self.listed.extend(listed);
    }

    pub fn len(&self) -> usize {
        self.listed.len() + self.held.count() + self.held.given().count_ones() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.listed.is_empty() && self.held == Held::default()
    }

    pub fn clear(&mut self) {
        self.listed.clear();
        self.held = Held::default();
    }

    pub fn iter(&self) -> ParamsIter<'_> {
        self.into_iter()
    }

    /// The parameters listed and the marks held, without the marks of what a template gave that
    /// are held as bits.
    fn own<'a>(&'a self) -> OwnIter<'a> {
        let listed: fn(&'a (Name, OverseerValue)) -> (&'a Name, &'a OverseerValue) = |(k, v)| (k, v);
        self.listed.iter().map(listed).chain(HeldIter {
            held: self.held,
            next: 0,
            _of: std::marker::PhantomData,
        })
    }

    fn given(&self) -> GivenIter<'_> {
        GivenIter { listed: &self.listed, left: self.held.given() }
    }

    /// Changes each listed value in place. A mark of what a template gave that is held as a bit
    /// is the value of its parameter, and changes with it: for rewriting every value alike, as
    /// settling the paths of a template read from another file does, where a mark and its
    /// parameter are rewritten the same.
    pub fn rewrite_values(&mut self, mut rewrite: impl FnMut(&mut OverseerValue)) {
        for (_, value) in self.listed.make_own().iter_mut() {
            rewrite(value);
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &Name> {
        self.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl Iterator<Item = &OverseerValue> {
        self.iter().map(|(_, v)| v)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Name, &OverseerValue) -> bool) {
        let given = self.held.given();
        if given != 0 {
            // Which marks held as bits stay is asked before what they mark is, which may go and
            // leave its mark listed.
            let mut marks_kept = 0u32;
            for (at, (key, value)) in self.listed.iter().enumerate().take(GIVEN_BITS) {
                if given & (1 << at) != 0 && keep(template_name(key), value) {
                    marks_kept |= 1 << at;
                }
            }
            // Asked of every slot first, and the answers applied after, so that slots shared with
            // other copies stay shared when every one of them stays.
            let keep_at: Vec<bool> = self.listed.iter().map(|(key, value)| keep(key, value)).collect();
            let (mut kept, mut now_given) = (0usize, 0u32);
            let mut orphans = Vec::new();
            for (at, (key, value)) in self.listed.iter().enumerate() {
                let marked = at < GIVEN_BITS && marks_kept & (1 << at) != 0;
                if keep_at[at] {
                    if marked {
                        now_given |= 1 << kept;
                    }
                    kept += 1;
                } else if marked {
                    orphans.push((template_name(key).clone(), value.clone()));
                }
            }
            self.listed.keep_places(&keep_at);
            self.held.set_given(now_given);
            self.listed.extend(orphans);
        } else {
            let keep_at: Vec<bool> = self.listed.iter().map(|(key, value)| keep(key, value)).collect();
            if keep_at.contains(&false) {
                self.listed.keep_places(&keep_at);
            }
        }
        for mark in 0..HELD.len() {
            if let Some(held) = self.held.value(mark) {
                if !keep(&HELD_KEYS[mark], held) {
                    self.held.set(mark, 0);
                }
            }
        }
    }

    /// The parameter of this name, to fill in if it is not there - `.entry(k).or_insert(v)`.
    pub fn entry(&mut self, key: impl Into<Name>) -> ParamEntry<'_> {
        let key = key.into();
        self.list_held(&key);
        self.list_given(&key);
        ParamEntry { params: self, key }
    }

    /// What `_template_<key>` holds, found without making its name.
    fn given_value(&self, key: &str) -> Option<&OverseerValue> {
        if let Some(at) = self.given_position(key) {
            return Some(&self.listed[at].1);
        }
        self.listed
            .iter()
            .find(|(k, _)| given_of(k) == Some(key))
            .map(|(_, v)| v)
    }
}

/// See `Params::entry`.
pub struct ParamEntry<'a> {
    params: &'a mut Params,
    key: Name,
}

impl<'a> ParamEntry<'a> {
    pub fn or_insert(self, default: OverseerValue) -> &'a mut OverseerValue {
        let at = match self.params.position(&self.key) {
            Some(at) => at,
            None => {
                self.params.listed.push((self.key, default));
                self.params.listed.len() - 1
            }
        };
        &mut self.params.listed[at].1
    }
}

/// `params[key]`, as the table allowed - and like it, a missing key is a mistake that panics.
impl<Q: AsRef<str> + ?Sized> std::ops::Index<&Q> for Params {
    type Output = OverseerValue;
    fn index(&self, key: &Q) -> &OverseerValue {
        self.get(key.as_ref())
            .unwrap_or_else(|| panic!("no parameter `{}`", key.as_ref()))
    }
}

impl PartialEq for Params {
    fn eq(&self, other: &Self) -> bool {
        // The marks held as bits are compared by what they mark, so no name is made for one.
        self.len() == other.len()
            && self.own().all(|(k, v)| other.get(k) == Some(v))
            && self.given().all(|(k, v)| given_of(k).and_then(|of| other.given_value(of)) == Some(v))
    }
}

impl std::fmt::Debug for Params {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<'a> IntoIterator for &'a Params {
    type Item = (&'a Name, &'a OverseerValue);
    type IntoIter = ParamsIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.own().chain(self.given())
    }
}

impl IntoIterator for Params {
    type Item = (Name, OverseerValue);
    type IntoIter = std::iter::Chain<std::vec::IntoIter<(Name, OverseerValue)>, std::vec::IntoIter<(Name, OverseerValue)>>;
    fn into_iter(self) -> Self::IntoIter {
        let held: Vec<(Name, OverseerValue)> = HeldIter { held: self.held, next: 0, _of: std::marker::PhantomData }
            .chain(self.given())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.listed.into_vec().into_iter().chain(held)
    }
}

impl<K: Into<Name>> FromIterator<(K, OverseerValue)> for Params {
    fn from_iter<I: IntoIterator<Item = (K, OverseerValue)>>(entries: I) -> Self {
        let mut params = Params::new();
        params.extend(entries);
        params
    }
}

impl<K: Into<Name>> Extend<(K, OverseerValue)> for Params {
    fn extend<I: IntoIterator<Item = (K, OverseerValue)>>(&mut self, entries: I) {
        for (k, v) in entries {
            self.insert(k, v);
        }
    }
}

impl From<HashMap<String, OverseerValue>> for Params {
    fn from(map: HashMap<String, OverseerValue>) -> Self {
        map.into_iter().collect()
    }
}

impl Serialize for Params {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if writing_for_the_page() {
            return serializer.collect_map(self.page_entries());
        }
        serializer.collect_map(self.iter())
    }
}

impl Params {
    /// The parameters as the page is sent them.
    ///
    /// Of the marks held as bits only `_template_type` is for the page, so the rest are not
    /// named to be passed over.
    fn page_entries(&self) -> impl Iterator<Item = (&Name, PageParam<'_>)> {
        let template_type = given_of(marks::TEMPLATE_TYPE)
            .and_then(|of| self.given_position(of))
            .map(|at| (template_name(&self.listed[at].0), &self.listed[at].1));
        self.own()
            .filter(|(k, _)| !only_for_writing_back(k) && !only_for_the_parts(k))
            .chain(template_type)
            .map(|(k, v)| (k, self.for_the_page(k, v)))
    }

    /// The parameters the page is sent of a node written against another - see `Against`: those
    /// that differ from the other's, and `null` for each the other has and this one has not.
    fn thinned_against<S: serde::Serializer>(&self, other: &Params, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mine: Vec<_> = self.page_entries().collect();
        let theirs: Vec<_> = other.page_entries().collect();
        let differ = mine
            .iter()
            .filter(|(k, v)| !theirs.iter().any(|(tk, tv)| tk == k && tv == v))
            .map(|(k, v)| (*k, Some(v)));
        let gone = theirs.iter().filter(|(tk, _)| !mine.iter().any(|(k, _)| k == tk)).map(|(tk, _)| (*tk, None));
        serializer.collect_map(differ.chain(gone))
    }

    /// A formula whose value is worked out beside it goes to the page as `{"Formula": true}`:
    /// the page draws the `_computed_` value and only asks whether there is a formula, and reads
    /// its text (`read_overseer_formula`) when a person opens it to edit. One the engine left
    /// without a value - an action's, or one that failed - keeps its text.
    fn for_the_page<'a>(&self, key: &str, value: &'a OverseerValue) -> PageParam<'a> {
        if matches!(value, OverseerValue::Formula(_)) && !key.starts_with('_') {
            let computed = format!("_computed_{key}");
            if self.get(&computed).is_some() {
                return PageParam::Computed;
            }
        }
        PageParam::Said(value)
    }
}

/// A parameter as the page is sent it - see `Params::for_the_page`.
#[derive(PartialEq)]
enum PageParam<'a> {
    Said(&'a OverseerValue),
    Computed,
}

impl Serialize for PageParam<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            PageParam::Said(value) => value.serialize(serializer),
            PageParam::Computed => serializer.serialize_newtype_variant("OverseerValue", 7, "Formula", &true),
        }
    }
}

/// A parameter the engine keeps to write the document back as it was authored, or to know what
/// a template supplied - which the page never reads.
///
/// `_template_type` is the exception among the template's notes: the page reads it to tell what
/// a node was declared as. The file another file's template came from is the server's path to
/// it, which no one opening the document is to be told.
fn only_for_writing_back(key: &str) -> bool {
    (marks::is_template_key(key) && key != marks::TEMPLATE_TYPE)
        || matches!(
            key,
            marks::EXPLICIT_CHILD_OVERRIDE
                | marks::EXPLICIT_OVERRIDES
                | marks::WRITTEN_AT
                | marks::WRITTEN_UP
                | marks::INHERIT_FROM
        )
}

/// A note the server keeps on a list with parts to read and write them - the folder they are in,
/// every part's file and stamp, what could not be had - which the page never reads.
///
/// Most of them are paths on the server's disk, which no one opening the document is to be told.
/// The page draws three: how many parts were left unread, how many entries they hold, and the
/// chips of the entries in them.
fn only_for_the_parts(key: &str) -> bool {
    key.starts_with(marks::PARTS_PREFIX)
        && key != crate::parts::UNREAD_COUNT
        && key != crate::parts::UNREAD_ENTRIES
        && key != crate::resolver::UNREAD_VOCABULARY
}

impl<'de> Deserialize<'de> for Params {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Entries;
        impl<'de> serde::de::Visitor<'de> for Entries {
            type Value = Params;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a map of parameters")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> std::result::Result<Params, A::Error> {
                let mut params = Params::with_capacity(map.size_hint().unwrap_or(0));
                while let Some((k, v)) = map.next_entry::<Name, OverseerValue>()? {
                    params.insert(k, v);
                }
                Ok(params)
            }
        }
        deserializer.deserialize_map(Entries)
    }
}

thread_local! {
    static FOR_THE_PAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn writing_for_the_page() -> bool {
    FOR_THE_PAGE.with(|on| on.get())
}

thread_local! {
    /// Whether what is written for the page thins its entries - see `ForAReader`.
    static THINNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    static WRITING_A_SQUARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A day only a `view="year"` draws goes to the page without what is under it - see
/// `resolver::DRAWN_BY_STYLE`. The page draws it as a square of its style and reads nothing
/// under it, and a year of such days, each with its charts and meals, was most of an open.
///
/// Only in what the page is sent: the tree the server keeps, and the disk cache, hold the day
/// whole, a write goes into it, and a read by address answers it worked out in full.
fn no_children_or_a_square(children: &Vec<OverseerNode>) -> bool {
    children.is_empty() || WRITING_A_SQUARE.with(|on| on.get())
}

/// Whether a square has copies of contexts to send all the same: they come first among its
/// children, so the page holds them at the places the server does, and they paint the square - a
/// backdrop a heatmap's own `entry=` declares - see `contexts`.
fn leads_with_copies(children: &[OverseerNode]) -> bool {
    children.first().is_some_and(crate::contexts::is_copy)
}

/// A node's children, each marked as a square or not while it is written. The mark is on the
/// child, and what decides whether its children are written is the child's own field, so the
/// parent says which it is writing; nothing is written under a square to reach the mark after it.
fn children_out<S: serde::Serializer>(children: &Vec<OverseerNode>, cut: bool, against: Option<Against<'_>>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    if !writing_for_the_page() {
        return children.serialize(serializer);
    }
    let sent = sent_among(children, WRITING_A_SQUARE.with(|on| on.get()), cut);
    let theirs = against.map(|a| a.sent_children()).unwrap_or_default();
    struct Child<'a>(&'a OverseerNode, bool, Option<Against<'a>>);
    impl Serialize for Child<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            struct Restore(bool, bool);
            impl Drop for Restore {
                fn drop(&mut self) {
                    WRITING_A_SQUARE.with(|on| on.set(self.0));
                    IN_AN_ENTRY_CUT.with(|on| on.set(self.1));
                }
            }
            let square = crate::resolver::drawn_by_style(self.0);
            let _restore = Restore(
                WRITING_A_SQUARE.with(|on| on.replace(square)),
                IN_AN_ENTRY_CUT.with(|on| on.replace(self.1)),
            );
            self.0.write(self.2, serializer)
        }
    }
    let thinned = THINNED.with(|on| on.get());
    serializer.collect_seq(sent.iter().enumerate().map(|(at, c)| {
        if !thinned {
            return Child(c, cut, None);
        }
        let entry = at
            .checked_sub(1)
            .map(|before| sent[before])
            .filter(|before| an_entry_after(c, before))
            .map(|before| Against::of(before, cut, true));
        let counterpart = || {
            let a = against?;
            theirs
                .get(at)
                .filter(|other| other.name == c.name && other.node_type == c.node_type)
                .map(|other| Against::of(other, a.cut, false))
        };
        Child(c, cut, entry.or_else(counterpart))
    }))
}

/// The children of a node the page is sent, in their order: under a square only the copies of
/// contexts that lead them, and under a cut entry only its fields and their wrappers.
fn sent_among(children: &[OverseerNode], square: bool, cut: bool) -> Vec<&OverseerNode> {
    let sent = if square {
        children.iter().take_while(|c| crate::contexts::is_copy(c)).count()
    } else {
        children.len()
    };
    children[..sent].iter().filter(|c| !cut || kept_out_of_view(c)).collect()
}

/// Whether an entry is sent to the page thinned against the one before it: both made from a
/// template, and of the same type.
fn an_entry_after(entry: &OverseerNode, before: &OverseerNode) -> bool {
    let made = |n: &OverseerNode| matches!(n.parameters.get(marks::FROM_TEMPLATE), Some(OverseerValue::Boolean(true)));
    entry.node_type == before.node_type && made(entry) && made(before)
}

/// The node, as the page was sent it, that a node is sent to the page thinned against: what an
/// entry shares with the one before it - its template's labels, layout, types and marks - was a
/// fifth to a half of an open, repeated on every entry of every list.
///
/// An entry made from a template, after one of the same type, is written against that one, and
/// says so (`thin`). Under a node written against another, a child at the same place among the
/// children sent, of the same name and type, is written against that one's child there, without
/// saying so. A node written against another sends only the parameters that differ - `null` for
/// one it has not - and `is_hierarchy_transparent` only when it differs; its children are all
/// sent. Each answer stands alone: the first entry of a list, and a node sent by itself, go whole.
/// The page fills them in as it reads the answer - see `fillThinned` in `src/renderer/shared.js`.
#[derive(Clone, Copy)]
struct Against<'a> {
    node: &'a OverseerNode,
    /// Whether the page was sent this node's children cut down - see `cut_for_the_page`.
    cut: bool,
    /// Whether the node written against it is the entry after it, which says so.
    entry: bool,
}

impl<'a> Against<'a> {
    /// `node`, among the children of a parent sent cut or not, as `children_out` writes it.
    fn of(node: &'a OverseerNode, parent_cut: bool, entry: bool) -> Self {
        let cut = crate::resolver::out_of_view(node) || (parent_cut && crate::addressing::is_wrapper(node));
        Against { node, cut, entry }
    }

    fn square(&self) -> bool {
        crate::resolver::drawn_by_style(self.node)
    }

    /// Whether the page was sent this node's children at all, as `OverseerNode::write` decides.
    fn sends_children(&self) -> bool {
        let children = &self.node.children;
        ((!children.is_empty() && !self.square()) || leads_with_copies(children)) && !actions_the_page_does_not_read(self.node)
    }

    fn sent_children(&self) -> Vec<&'a OverseerNode> {
        if !self.sends_children() {
            return Vec::new();
        }
        sent_among(&self.node.children, self.square(), self.cut)
    }
}

/// Whether an `on` block goes to the page without its actions. The page runs no action itself:
/// it asks whether a node has an `on <event>` at all, and reads the actions only of a press it
/// works out alone - folds and narrowings (`localFoldsOf`, `foldTargetOf`) - of a click that
/// opens a document (`opensADocument`, a `call`), and of an old handler that holds its `button`
/// (`renderEventControls`). Any other block is the server's to run, and its actions were a tenth
/// of an open.
///
/// Decided by the block alone, so a change that sends it again sends it the same way.
fn actions_the_page_does_not_read(node: &OverseerNode) -> bool {
    fn read_by_the_page(node: &OverseerNode) -> bool {
        matches!(
            node.node_type.as_str(),
            "fold" | "unfold" | "toggle_fold" | "narrow" | "call" | "button"
        ) || node.children.iter().any(read_by_the_page)
    }
    node.node_type == "on" && !node.children.iter().any(read_by_the_page)
}

thread_local! {
    /// Whether the node being written is among the children of an entry being cut - see
    /// `cut_for_the_page`.
    static IN_AN_ENTRY_CUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the page is sent this node's children cut down to its own fields: an entry a list's
/// window leaves out, or a wrapper inside one, whose fields are the entry's own as `entryValue`
/// finds them. Decided by the node, so that an entry sent alone - a change sending it whole -
/// is cut as it is within its list.
fn cut_for_the_page(node: &OverseerNode) -> bool {
    crate::resolver::out_of_view(node) || (IN_AN_ENTRY_CUT.with(|on| on.get()) && crate::addressing::is_wrapper(node))
}

/// What of an entry a list's window leaves out the page is sent: its fields that hold a value
/// and nothing under them, and the wrappers they stand in. The page draws nothing of such an
/// entry; it reads only its key and the fields a chip or a picker finds it by, and asks the
/// server when more of the list is to be shown. Its conversations, its records of work and the
/// rest of what it holds were most of what a history kept in parts was sent: 1.7 MB of Closed's
/// 2.7 MB in a project tracker.
///
/// Only in what the page is sent, as for a square. A change never reaches inside such an entry:
/// the delta sends it whole - see `delta::Walk::compare_one`.
fn kept_out_of_view(child: &OverseerNode) -> bool {
    child.children.is_empty() || crate::addressing::is_wrapper(child)
}

/// A value written for the page, without what only writing the document back needs.
///
/// A node carries where it came from in the text - its parameters' order, its place among its
/// siblings, the blank lines before it, a fingerprint of its source - and its parameters carry
/// notes on what a template supplied and what is overridden. The serializer needs all of it,
/// and the disk cache keeps it with the nodes; the page reads none of it, now that every change
/// reaches the file as an instruction or as text rather than as the document sent back. It was
/// most of every open: 4.5 MB of the 7.3 an open of tasks.os answered.
///
/// A wrapper rather than a different type, so that every answer holding nodes - a document, a
/// change, a subtree - is written the same way, through whichever door serializes it.
pub struct ForThePage<T>(pub T);

impl<T: Serialize> Serialize for ForThePage<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        page_form(&self.0, true, serializer)
    }
}

/// A value written as the page is sent it, but with every node whole - none thinned against the
/// one before it (see `Against`) - for a reader that is not the page, which fills them in: an
/// open by `GET /doc/<name>`, as the page draws it.
pub struct ForAReader<T>(pub T);

impl<T: Serialize> Serialize for ForAReader<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        page_form(&self.0, false, serializer)
    }
}

fn page_form<T: Serialize, S: serde::Serializer>(value: &T, thinned: bool, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    struct Restore(bool, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FOR_THE_PAGE.with(|on| on.set(self.0));
            THINNED.with(|on| on.set(self.1));
        }
    }
    let _restore = Restore(FOR_THE_PAGE.with(|on| on.replace(true)), THINNED.with(|on| on.replace(thinned)));
    value.serialize(serializer)
}

impl OverseerNode {
    pub fn new(name: String) -> Self {
        Self {
            node_type: Name::new(&name),
            name,
            parameters: Params::new(),
            children: Vec::new(),
            is_hierarchy_transparent: false,
            param_order: ParamOrder::default(),
            authored_dash: false,
            authored_plus: false,
            leading_blank_lines: 0,
            source_snapshot: None,
            child_original_index: None,
            source_fingerprint: None,
            extras: None,
            source_key: None,
        }
    }

    /// Construct a node with an explicit `node_type` and optional `name`.
    ///
    /// Transparency rules (kept in sync with the renderer's "generic transparent" logic):
    /// - Unnamed `div` is considered hierarchy-transparent. We later default its `name` to
    ///   `"div"`, so the renderer's check (name empty OR name == type) will still treat it as
    ///   a generic transparent wrapper and elide it from DOM path segments.
    /// - `tab` is always hierarchy-transparent; its default name is also `"tab"` when unnamed.
    /// - Named `div` is NOT transparent by default.
    ///
    /// Note: We compute `is_transparent` BEFORE defaulting the name, because transparency for
    /// unnamed `div` depends on whether a name was provided by the author.
    pub fn new_with_type(node_type: String, name: Option<String>) -> Self {
        // A node is considered transparent for rendering if it's a top-level container
        // like 'tab', or an unnamed 'div' which is used for logical grouping.
        // This check must happen BEFORE we default the name.
        let is_transparent = match node_type.as_str() {
            "tab" => true,
            "div" if name.is_none() => true,
            // A mark only draws something - a grip, say - and holds no value: nothing addresses it.
            "mark" if name.is_none() => true,
            _ => false,
        };

        // If a name is provided, use it. Otherwise, default the name to the node's type.
        // This is crucial for matching override fields in templates where the override
        // node is unnamed (e.g., `StepTasks { ... }`).
        let final_name = name.unwrap_or_else(|| node_type.clone());

        Self {
            name: final_name,
            node_type: Name::new(&node_type),
            parameters: Params::new(),
            children: Vec::new(),
            is_hierarchy_transparent: is_transparent,
            param_order: ParamOrder::default(),
            authored_dash: false,
            authored_plus: false,
            leading_blank_lines: 0,
            source_snapshot: None,
            child_original_index: None,
            source_fingerprint: None,
            extras: None,
            source_key: None,
        }
    }

    /// Get all accessible children, including transparent children's children
    /// The child of this name, looking through the wrappers an address does not mention.
    ///
    /// `get_accessible_children` builds a vector of every child - and another for every
    /// transparent one it looks through - which is a great deal of work to then scan for one
    /// name. Path resolution did exactly that at every level, so it does this instead. Same
    /// answer: children in order, a transparent one contributing what is inside it rather than
    /// itself, first match wins.
    ///
    /// Written while looking for why a relative lookup is expensive, and worth saying that it
    /// was not the answer: `../has_deadline == false` costs 0.145 ms a call against 0.003 ms
    /// for a plain name in the same scope, and this made no measurable difference to that. The
    /// cost is that `has_deadline` is itself a formula, so reading it evaluates one - see
    /// `topo`. This is kept because not building a vector to find one item is simply better,
    /// not because it made anything faster.
    pub fn accessible_child(&self, name: &str) -> Option<&OverseerNode> {
        for child in &self.children {
            if child.is_hierarchy_transparent {
                if let Some(found) = child.accessible_child(name) {
                    return Some(found);
                }
            } else if child.name == name {
                return Some(child);
            }
        }
        None
    }

    pub fn get_accessible_children(&self) -> Vec<&OverseerNode> {
        // Asking what an entry holds is reaching it - see `resolver::note_reached`.
        crate::resolver::note_reached(self);
        let mut result = Vec::new();

        for child in &self.children {
            if child.is_hierarchy_transparent {
                // If child is transparent, add its children instead
                result.extend(child.get_accessible_children());
            } else {
                // Normal child, add it directly
                result.push(child);
            }
        }

        result
    }

    /// Convert this node (and its descendants) to a synthetic snapshot clone of their existing snapshots.
    /// Used when duplicating already-parsed structures (e.g., template children) so we preserve authored
    /// trivia but mark them as synthetic clones.
    pub fn mark_snapshot_as_template_clone(&mut self) {
        if let Some(existing) = self.source_snapshot.clone() {
            let fingerprint = existing.fingerprint;
            self.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing));
            self.set_source_fingerprint(Some(fingerprint));
        } else {
            self.source_snapshot = None;
            self.set_source_fingerprint(None);
        }
        self.set_source_id(None);
        for child in self.children.iter_mut() {
            child.mark_snapshot_as_template_clone();
        }
    }

    /// Adopt structured snapshot metadata from a template node, marking it as a synthetic template clone.
    /// The caller is responsible for ensuring this node's structure mirrors the template's for best fidelity.
    pub fn adopt_template_snapshot(&mut self, template: &OverseerNode) {
        if let Some(template_snapshot) = template.source_snapshot.as_ref() {
            let fingerprint = template_snapshot.fingerprint;
            self.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(template_snapshot));
            self.set_source_fingerprint(Some(fingerprint));
        } else {
            self.source_snapshot = None;
            self.set_source_fingerprint(None);
        }
        self.set_source_id(None);
        for (child, template_child) in self.children.iter_mut().zip(template.children.iter()) {
            child.adopt_template_snapshot(template_child);
        }
    }

    /// Attach a synthetic snapshot carrying only formatting style (indent/newline) when no source clone exists.
    pub fn synthesize_snapshot_with_style(
        &mut self,
        indent_unit: Option<String>,
        newline: Option<String>,
    ) {
        self.source_snapshot = Some(std::sync::Arc::new(NodeSourceSnapshot::synthetic_with_style(
            indent_unit,
            newline,
        )));
        self.set_source_fingerprint(None);
        self.set_source_id(None);
    }

    /// Recursively apply style-only synthetic snapshots to this node and descendants.
    pub fn synthesize_snapshot_with_style_recursive(
        &mut self,
        indent_unit: Option<String>,
        newline: Option<String>,
    ) {
        let indent_clone = indent_unit.clone();
        let newline_clone = newline.clone();
        self.synthesize_snapshot_with_style(indent_unit, newline);
        for child in self.children.iter_mut() {
            child.synthesize_snapshot_with_style_recursive(
                indent_clone.clone(),
                newline_clone.clone(),
            );
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SourceSlice {
    pub span: (usize, usize),
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct NodeHeaderSnapshot {
    pub template: Option<SourceSlice>,
    pub type_token: Option<SourceSlice>,
    pub name: Option<SourceSlice>,
    pub parameters: Option<SourceSlice>,
    pub assignment_operator: Option<SourceSlice>,
    pub trailing: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct NodeChildEnvelopeSnapshot {
    pub open: Option<SourceSlice>,
    pub close: Option<SourceSlice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct NodeBodySnapshot {
    pub value: Option<SourceSlice>,
    pub child_envelope: NodeChildEnvelopeSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SnapshotOrigin {
    Parsed,
    Synthetic(SyntheticSnapshotKind),
}

impl Default for SnapshotOrigin {
    fn default() -> Self {
        SnapshotOrigin::Parsed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SyntheticSnapshotKind {
    TemplateClone,
    RuntimeConstructed,
}

/// A stretch of a document's text, held as a view into one shared copy of the whole.
///
/// A node's snapshot keeps the text it was parsed from, and that text includes everything nested
/// in it - so a document held its own text once for every level of nesting, and the food tracker
/// kept 3.6 MB of snapshot text for 110 KB of file. As views, they are the file once, and the
/// spans say where each one is. Reads like a `str`; something that has to change the text takes
/// a `String` of it first.
#[derive(Clone, Default)]
pub struct SharedText {
    source: Option<std::sync::Arc<str>>,
    start: usize,
    end: usize,
}

impl SharedText {
    /// The part of `source` from `start` to `end`.
    pub fn view(source: std::sync::Arc<str>, start: usize, end: usize) -> Self {
        let end = end.min(source.len());
        let start = start.min(end);
        SharedText { source: Some(source), start, end }
    }

    pub fn as_str(&self) -> &str {
        match &self.source {
            Some(source) => &source[self.start..self.end],
            None => "",
        }
    }

    /// The shared copy this is a view into, by identity and size - for counting what is held once.
    pub fn backing(&self) -> Option<(usize, usize)> {
        self.source
            .as_ref()
            .map(|source| (std::sync::Arc::as_ptr(source) as *const u8 as usize, source.len()))
    }

    /// The shared copy itself and where in it this view lies - for storing the copy once however
    /// many views there are of it.
    pub fn parts(&self) -> Option<(&std::sync::Arc<str>, usize, usize)> {
        self.source.as_ref().map(|source| (source, self.start, self.end))
    }
}

impl std::ops::Deref for SharedText {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<String> for SharedText {
    fn from(text: String) -> Self {
        let end = text.len();
        SharedText { source: Some(std::sync::Arc::from(text)), start: 0, end }
    }
}

impl From<&str> for SharedText {
    fn from(text: &str) -> Self {
        SharedText::from(text.to_string())
    }
}

impl PartialEq for SharedText {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl std::fmt::Debug for SharedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl std::fmt::Display for SharedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeSourceSnapshot {
    pub span: (usize, usize),
    pub leading_span: Option<(usize, usize)>,
    pub header_span: (usize, usize),
    pub body_span: Option<(usize, usize)>,
    pub trailing_span: Option<(usize, usize)>,
    pub full_text: SharedText,
    pub leading_trivia: String,
    pub header: NodeHeaderSnapshot,
    pub body: NodeBodySnapshot,
    pub trailing_trivia: String,
    pub indent_unit: Option<String>,
    pub newline: Option<String>,
    pub fingerprint: u64,
    pub origin: SnapshotOrigin,
}

/// Trivia with its comment lines removed, and everything else left exactly as it was.
///
/// Only whole comment lines go. The rest is layout: the newline and indent that put a node
/// where it belongs, and - on the trailing side - the indent before a closing brace. A line
/// of pure whitespace looks blank and is not: dropping it as one unindents the brace.
fn without_comments(trivia: &str) -> String {
    trivia
        .split('\n')
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

impl NodeSourceSnapshot {
    pub fn synthetic_from_template(template: &NodeSourceSnapshot) -> Self {
        let mut snapshot = template.clone();
        snapshot.span = (0, 0);
        snapshot.leading_span = None;
        snapshot.header_span = (0, 0);
        snapshot.body_span = snapshot.body_span.map(|_| (0, 0));
        snapshot.trailing_span = None;
        snapshot.indent_unit = None;
        // A comment above a template explains the template. It is not part of what the
        // template makes: carried along, every entry added to a list arrived with a
        // copy, so a catalogue of forty foods held forty copies of the same remark
        // about where the defaults live.
        //
        // Only the comments go. The rest of the trivia is layout - the newline and
        // indent that put the node where it belongs, and on the trailing side the
        // indent before a closing brace - and dropping that reflows the document.
        snapshot.leading_trivia = without_comments(&snapshot.leading_trivia);
        snapshot.trailing_trivia = without_comments(&snapshot.trailing_trivia);
        snapshot.origin = SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone);
        snapshot
    }

    /// What a node made from a template carries: the template's snapshot as `synthetic_from_template`
    /// makes it, one copy shared by every node made from the same one.
    ///
    /// Each of a list's entries used to get a copy of its own, text and all, so a template with
    /// forty entries held its text forty-one times. The copy is a function of the template's
    /// snapshot alone, so it is made once per snapshot and handed out after - remembered by the
    /// snapshot it came from, weakly, so a template that has gone cannot be mistaken for a new one
    /// that happens to sit where it did. A copy of a copy is the copy: making one again changes
    /// nothing.
    pub fn template_clone_of(template: &std::sync::Arc<Self>) -> std::sync::Arc<Self> {
        if matches!(template.origin, SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone)) {
            return template.clone();
        }
        type Made = (std::sync::Weak<NodeSourceSnapshot>, std::sync::Arc<NodeSourceSnapshot>);
        thread_local! {
            static MADE: std::cell::RefCell<std::collections::HashMap<usize, Made>> =
                std::cell::RefCell::new(std::collections::HashMap::new());
        }
        let key = std::sync::Arc::as_ptr(template) as usize;
        MADE.with(|made| {
            let mut made = made.borrow_mut();
            if let Some((source, copy)) = made.get(&key) {
                if source.upgrade().is_some_and(|alive| std::sync::Arc::ptr_eq(&alive, template)) {
                    return copy.clone();
                }
            }
            // Kept from growing without bound: what was made from templates since dropped goes.
            if made.len() > 4096 {
                made.retain(|_, (source, _)| source.strong_count() > 0);
            }
            let copy = std::sync::Arc::new(Self::synthetic_from_template(template));
            made.insert(key, (std::sync::Arc::downgrade(template), copy.clone()));
            copy
        })
    }

    pub fn synthetic_with_style(indent_unit: Option<String>, newline: Option<String>) -> Self {
        let mut snapshot = NodeSourceSnapshot::default();
        snapshot.indent_unit = indent_unit;
        snapshot.newline = newline;
        snapshot.origin = SnapshotOrigin::Synthetic(SyntheticSnapshotKind::RuntimeConstructed);
        snapshot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_sent_the_template_type_and_none_of_the_other_template_marks() {
        assert!(!only_for_writing_back(marks::TEMPLATE_TYPE));
        for key in [marks::TEMPLATE_NODE, marks::TEMPLATE_VALUE, marks::TEMPLATE_ORIGIN] {
            assert!(only_for_writing_back(key), "{key}");
        }
        assert!(only_for_writing_back(&marks::template_of("label")));
        assert!(!only_for_writing_back(marks::ORIGINAL_TYPE));
    }

    // A worked-out document is mostly nodes, so a field added to every node is paid on all of
    // them: one that few set belongs in `NodeExtras`.
    #[test]
    fn a_node_is_at_most_168_bytes() {
        assert!(std::mem::size_of::<OverseerNode>() <= 168, "{}", std::mem::size_of::<OverseerNode>());
    }

    #[test]
    fn the_marks_held_beside_the_list_take_eight_bytes() {
        assert_eq!(std::mem::size_of::<Held>(), 8);
        assert_eq!(
            std::mem::size_of::<Params>(),
            std::mem::size_of::<Vec<(Name, OverseerValue)>>()
                + std::mem::size_of::<Option<std::sync::Arc<[(Name, OverseerValue)]>>>()
                + 8
        );
    }

    fn label_and_width() -> Params {
        let mut p = Params::new();
        p.insert("label", OverseerValue::String("Fat".to_string()));
        p.insert("width", OverseerValue::String("25%".to_string()));
        p.insert(marks::TEMPLATE_NODE, OverseerValue::Boolean(true));
        p.mark_given(|k| !k.starts_with('_'));
        p
    }

    #[test]
    fn shared_parameters_read_compare_and_iterate_as_their_own_did() {
        let own = label_and_width();
        let mut shared = own.clone();
        shared.share();
        assert!(shared.shared_slots().is_some() && shared.own_slots().is_empty());
        assert_eq!(shared, own);
        assert_eq!(shared.len(), own.len());
        assert_eq!(shared.slots().len(), 2);
        assert_eq!(shared.get("_template_label"), Some(&OverseerValue::String("Fat".to_string())));
        assert_eq!(
            shared.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
            own.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(serde_json::to_string(&shared).unwrap(), serde_json::to_string(&own).unwrap());
    }

    #[test]
    fn a_copy_of_shared_parameters_shares_them_and_what_it_is_given_after_is_its_own() {
        let mut template = label_and_width();
        template.share();
        let mut copy = template.clone();
        copy.insert("_computed_value", OverseerValue::Integer(3));
        copy.insert("label", OverseerValue::String("Fat".to_string()));
        assert!(std::sync::Arc::ptr_eq(copy.shared_slots().unwrap(), template.shared_slots().unwrap()));
        assert_eq!(copy.own_slots().len(), 1);
        copy.retain(|k, _| k != "_computed_value");
        assert!(copy.shared_slots().is_some());
        assert_eq!(copy, template);
    }

    #[test]
    fn a_change_to_a_shared_parameter_is_the_changed_copys_alone() {
        let mut template = label_and_width();
        template.share();
        let mut copy = template.clone();
        copy.insert("label", OverseerValue::String("Sat. Fat".to_string()));
        assert_eq!(template.get("label"), Some(&OverseerValue::String("Fat".to_string())));
        assert_eq!(copy.get("label"), Some(&OverseerValue::String("Sat. Fat".to_string())));
        // What the template gave is still known, now listed beside the changed value.
        assert_eq!(copy.get("_template_label"), Some(&OverseerValue::String("Fat".to_string())));
        assert_eq!(copy.get("_template_width"), Some(&OverseerValue::String("25%".to_string())));

        let mut removed = template.clone();
        removed.remove("width");
        assert_eq!(removed.get("width"), None);
        assert_eq!(removed.get("_template_width"), Some(&OverseerValue::String("25%".to_string())));
        assert!(template.contains_key("width"));

        let mut changed = template.clone();
        *changed.get_mut("width").unwrap() = OverseerValue::String("50%".to_string());
        assert_eq!(template.get("width"), Some(&OverseerValue::String("25%".to_string())));
        changed.retain(|k, _| k != "label");
        assert_eq!(changed.get("label"), None);
        assert_eq!(template.get("label"), Some(&OverseerValue::String("Fat".to_string())));
    }

    #[test]
    fn a_held_mark_reads_back_what_was_set_and_takes_no_slot() {
        let mut p = Params::new();
        p.insert("value", OverseerValue::Integer(3));
        p.insert(marks::TEMPLATE_NODE, OverseerValue::Boolean(true));
        p.insert(marks::ORIGINAL_TYPE, OverseerValue::String("div".to_string()));
        p.insert(marks::EFFECTIVE_LAYOUT, OverseerValue::String("horizontal".to_string()));
        p.insert(marks::WRITTEN_AT, OverseerValue::Integer(7));
        p.insert(marks::WRITTEN_UP, OverseerValue::Integer(0));
        assert_eq!(p.slots().len(), 1);
        assert_eq!(p.len(), 6);
        assert_eq!(p.get(marks::TEMPLATE_NODE), Some(&OverseerValue::Boolean(true)));
        assert_eq!(p.get(marks::ORIGINAL_TYPE), Some(&OverseerValue::String("div".to_string())));
        assert_eq!(p.get(marks::WRITTEN_AT), Some(&OverseerValue::Integer(7)));
        assert!(p.contains_key(marks::WRITTEN_UP));
        assert!(!p.contains_key(marks::LABEL_LAYOUT));
        let keys: Vec<&str> = p.keys().map(|k| k.as_str()).collect();
        assert_eq!(keys.len(), 6);
        assert!(keys.contains(&marks::EFFECTIVE_LAYOUT));
        assert_eq!(
            p.insert(marks::EFFECTIVE_LAYOUT, OverseerValue::String("vertical".to_string())),
            Some(OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(p.remove(marks::TEMPLATE_NODE), Some(OverseerValue::Boolean(true)));
        assert_eq!(p.remove(marks::TEMPLATE_NODE), None);
        assert_eq!(p.len(), 5);
    }

    #[test]
    fn a_mark_whose_value_has_no_place_is_listed_and_moves_back_when_it_has() {
        let mut p = Params::new();
        let template = OverseerValue::String("Card".to_string());
        p.insert(marks::ORIGINAL_TYPE, template.clone());
        assert_eq!(p.slots().len(), 1);
        assert_eq!(p.get(marks::ORIGINAL_TYPE), Some(&template));
        let div = OverseerValue::String("div".to_string());
        assert_eq!(p.insert(marks::ORIGINAL_TYPE, div.clone()), Some(template.clone()));
        assert_eq!((p.slots().len(), p.len()), (0, 1));
        assert_eq!(p.insert(marks::ORIGINAL_TYPE, template.clone()), Some(div));
        assert_eq!((p.slots().len(), p.len()), (1, 1));
        let far = OverseerValue::Integer(100_000);
        p.insert(marks::WRITTEN_AT, far.clone());
        assert_eq!(p.get(marks::WRITTEN_AT), Some(&far));
        p.insert(marks::WRITTEN_AT, OverseerValue::Integer(-1));
        assert_eq!(p.get(marks::WRITTEN_AT), Some(&OverseerValue::Integer(-1)));
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn parameters_are_equal_whether_a_mark_is_held_or_listed() {
        let mut held = Params::new();
        held.insert(marks::EXPLICIT_CHILD_OVERRIDE, OverseerValue::Boolean(true));
        held.insert("value", OverseerValue::Integer(1));
        let mut listed = held.clone();
        *listed.get_mut(marks::EXPLICIT_CHILD_OVERRIDE).unwrap() = OverseerValue::Boolean(true);
        assert_eq!(listed.slots().len(), 2);
        assert_eq!(held, listed);
        *listed.entry(marks::EXPLICIT_CHILD_OVERRIDE).or_insert(OverseerValue::Null) = OverseerValue::Boolean(false);
        assert_ne!(held, listed);
    }

    #[test]
    fn retain_and_clear_reach_the_held_marks() {
        let mut p = Params::new();
        p.insert(marks::TEMPLATE_NODE, OverseerValue::Boolean(true));
        p.insert(marks::template_of("label"), OverseerValue::String("A".to_string()));
        p.insert(marks::ORIGINAL_TYPE, OverseerValue::String("list".to_string()));
        p.retain(|k, _| !marks::is_template_key(k));
        assert_eq!(p.keys().map(|k| k.to_string()).collect::<Vec<_>>(), vec![marks::ORIGINAL_TYPE]);
        p.clear();
        assert!(p.is_empty());
    }

    #[test]
    fn held_marks_are_written_and_read_back_as_parameters() {
        let mut p = Params::new();
        p.insert(marks::LABEL_LAYOUT, OverseerValue::String("horizontal".to_string()));
        p.insert(marks::WRITTEN_AT, OverseerValue::Integer(2));
        p.insert("label", OverseerValue::String("Name".to_string()));
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "label": {"String": "Name"},
                "_label_layout": {"String": "horizontal"},
                "_written_at": {"Integer": 2}
            })
        );
        let back: Params = serde_json::from_value(json).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.slots().len(), 1);
        let page = serde_json::to_value(ForThePage(&p)).unwrap();
        assert_eq!(
            page,
            serde_json::json!({"label": "Name", "_label_layout": "horizontal"})
        );
        let owned: Vec<(Name, OverseerValue)> = p.into_iter().collect();
        assert_eq!(owned.len(), 3);
    }

    fn text(s: &str) -> OverseerValue {
        OverseerValue::String(s.to_string())
    }

    #[test]
    fn the_held_marks_fit_their_bits_below_the_template_marks() {
        for mark in 0..HELD.len() {
            assert!(HELD_VALUES[mark].len() < 1 << HELD_BITS[mark], "{}", HELD[mark]);
            let before: u32 = HELD_BITS[..mark].iter().sum();
            assert_eq!(HELD_SHIFT[mark], before, "{}", HELD[mark]);
        }
        assert!(HELD_BITS.iter().sum::<u32>() <= 64 - GIVEN_BITS as u32);
        let mut held = Held::default();
        for mark in 0..HELD.len() {
            held.set(mark, HELD_VALUES[mark].len());
        }
        held.set_given(u32::MAX);
        for mark in 0..HELD.len() {
            assert_eq!(held.place(mark), HELD_VALUES[mark].len(), "{}", HELD[mark]);
        }
        held.set(6, 0);
        assert_eq!((held.place(6), held.place(5), held.given()), (0, HELD_VALUES[5].len(), u32::MAX));
    }

    #[test]
    fn a_template_mark_holding_its_parameters_value_takes_no_slot_and_reads_as_a_parameter() {
        let mut p = Params::new();
        p.insert("label", text("Name"));
        p.insert(marks::template_of("label"), text("Name"));
        assert_eq!((p.slots().len(), p.len()), (1, 2));
        assert_eq!(p.get(&marks::template_of("label")), Some(&text("Name")));
        assert!(p.contains_key(&marks::template_of("label")));
        assert!(!p.contains_key(&marks::template_of("width")));
        let keys: Vec<String> = p.keys().map(|k| k.to_string()).collect();
        assert_eq!(keys, vec!["label".to_string(), marks::template_of("label")]);
        assert_eq!(p.insert(marks::template_of("label"), text("Name")), Some(text("Name")));
        assert_eq!(p.slots().len(), 1);
        assert_eq!(p.remove(&marks::template_of("label")), Some(text("Name")));
        assert_eq!((p.slots().len(), p.len()), (1, 1));
        assert_eq!(p.get(&marks::template_of("label")), None);
    }

    #[test]
    fn a_template_mark_keeps_the_templates_value_when_its_parameter_changes_or_goes() {
        let mut p = Params::new();
        p.insert("label", text("Name"));
        p.mark_given(|k| k == "label");
        assert_eq!(p.insert("label", text("Name")), Some(text("Name")));
        assert_eq!(p.slots().len(), 1);
        assert_eq!(p.insert("label", text("Other")), Some(text("Name")));
        assert_eq!(p.get("label"), Some(&text("Other")));
        assert_eq!(p.get(&marks::template_of("label")), Some(&text("Name")));
        assert_eq!((p.slots().len(), p.len()), (2, 2));

        let mut q = Params::new();
        q.insert("label", text("Name"));
        q.mark_given(|_| true);
        assert_eq!(q.remove("label"), Some(text("Name")));
        assert_eq!(q.get(&marks::template_of("label")), Some(&text("Name")));
        assert_eq!((q.slots().len(), q.len()), (1, 1));

        let mut r = Params::new();
        r.insert("label", text("Name"));
        r.mark_given(|_| true);
        *r.get_mut("label").unwrap() = text("Other");
        assert_eq!(r.get(&marks::template_of("label")), Some(&text("Name")));
        assert_eq!(r.get("label"), Some(&text("Other")));
    }

    #[test]
    fn a_mark_set_to_another_value_than_its_parameters_is_listed() {
        let mut p = Params::new();
        p.insert("label", text("Name"));
        p.insert(marks::template_of("label"), text("Old"));
        assert_eq!((p.slots().len(), p.len()), (2, 2));
        assert_eq!(p.get(&marks::template_of("label")), Some(&text("Old")));
        p.insert(marks::template_of("label"), text("Name"));
        assert_eq!((p.slots().len(), p.len()), (1, 2));
        p.insert(marks::template_of("label"), text("New"));
        assert_eq!((p.slots().len(), p.len()), (2, 2));
        assert_eq!(p.get(&marks::template_of("label")), Some(&text("New")));
        assert_eq!(p.get("label"), Some(&text("Name")));
    }

    #[test]
    fn the_template_marks_follow_their_parameters_when_one_before_them_goes() {
        let mut p = Params::new();
        for (k, v) in [("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")] {
            p.insert(k, text(v));
        }
        p.mark_given(|k| k == "b" || k == "d");
        p.remove("a");
        assert_eq!(p.get(&marks::template_of("b")), Some(&text("2")));
        assert_eq!(p.get(&marks::template_of("c")), None);
        assert_eq!(p.get(&marks::template_of("d")), Some(&text("4")));
        p.retain(|k, _| k != "c" && k.as_str() != marks::template_of("b"));
        assert_eq!(p.get(&marks::template_of("b")), None);
        assert_eq!(p.get("b"), Some(&text("2")));
        assert_eq!(p.get(&marks::template_of("d")), Some(&text("4")));
        p.retain(|k, _| k != "d");
        assert_eq!(p.get(&marks::template_of("d")), Some(&text("4")));
        assert_eq!((p.slots().len(), p.len()), (2, 2));
        p.retain(|k, _| !marks::is_template_key(k));
        assert_eq!(p.keys().map(|k| k.to_string()).collect::<Vec<_>>(), vec!["b".to_string()]);
    }

    #[test]
    fn a_parameter_past_the_bits_has_its_template_mark_listed() {
        let mut p = Params::new();
        for i in 0..GIVEN_BITS + 2 {
            p.insert(format!("p{i}"), OverseerValue::Integer(i as i64));
        }
        p.mark_given(|_| true);
        assert_eq!(p.slots().len(), GIVEN_BITS + 4);
        assert_eq!(p.len(), 2 * (GIVEN_BITS + 2));
        let last = GIVEN_BITS + 1;
        assert_eq!(p.get(&marks::template_of(format!("p{last}"))), Some(&OverseerValue::Integer(last as i64)));
        p.remove("p0");
        assert_eq!(p.get(&marks::template_of("p0")), Some(&OverseerValue::Integer(0)));
        assert_eq!(p.get(&marks::template_of("p1")), Some(&OverseerValue::Integer(1)));
        assert_eq!(p.get(&marks::template_of(format!("p{last}"))), Some(&OverseerValue::Integer(last as i64)));
    }

    #[test]
    fn parameters_are_equal_whether_a_template_mark_is_a_bit_or_listed() {
        let mut bit = Params::new();
        bit.insert("label", text("Name"));
        bit.mark_given(|_| true);
        let mut listed = bit.clone();
        listed.list_given("label");
        assert_eq!(listed.slots().len(), 2);
        assert_eq!(bit, listed);
        assert_eq!(listed, bit);
        listed.insert(marks::template_of("label"), text("Old"));
        assert_ne!(bit, listed);
        assert_ne!(listed, bit);
    }

    #[test]
    fn template_marks_are_written_and_read_back_as_bits() {
        let mut p = Params::new();
        p.insert("label", text("Name"));
        p.insert("type", text("Card"));
        p.insert("width", OverseerValue::Integer(3));
        p.mark_given(|_| true);
        p.insert("width", OverseerValue::Integer(4));
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json.get(marks::template_of("label")), Some(&serde_json::json!({"String": "Name"})));
        assert_eq!(json.get(marks::template_of("width")), Some(&serde_json::json!({"Integer": 3})));
        let back: Params = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.slots().len(), 4);
        let page = serde_json::to_value(ForThePage(&p)).unwrap();
        let keys: Vec<&String> = page.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 4);
        assert!(page.get(marks::TEMPLATE_TYPE).is_some());
        assert!(page.get(marks::template_of("label")).is_none());
    }

    #[test]
    fn a_node_without_rare_fields_holds_no_box_for_them() {
        let mut n = OverseerNode::new("x".to_string());
        n.set_template(Some("../T".to_string()));
        n.set_raw_value_literal(Some("1.50".to_string()));
        assert_eq!(n.template(), Some("../T"));
        n.set_template(None);
        assert!(n.extras.is_some());
        n.set_raw_value_literal(None);
        assert!(n.extras.is_none());
        assert_eq!(n, OverseerNode::new("x".to_string()));
    }

    #[test]
    fn a_source_id_reads_back_as_the_string_it_was_given() {
        let mut n = OverseerNode::new("x".to_string());
        n.set_source_id(Some("s12n345".to_string()));
        assert_eq!(n.source_id().as_deref(), Some("s12n345"));
        assert_eq!(n.source_id_parts(), Some((12, 345)));
        n.set_source_id(None);
        assert_eq!(n.source_id(), None);
    }

    #[test]
    fn child_index_and_fingerprint_read_back_what_was_set() {
        let mut n = OverseerNode::new("x".to_string());
        n.set_child_original_index(Some(0));
        n.set_source_fingerprint(Some(u64::MAX));
        assert_eq!((n.child_original_index(), n.source_fingerprint()), (Some(0), Some(u64::MAX)));
        n.set_child_original_index(None);
        n.set_source_fingerprint(Some(0));
        assert_eq!((n.child_original_index(), n.source_fingerprint()), (None, None));
    }

    #[test]
    fn a_node_is_written_and_read_back_under_its_field_names() {
        let mut n = OverseerNode::new_with_type("int".to_string(), Some("count".to_string()));
        n.set_template(Some("../T".to_string()));
        n.set_raw_value_literal(Some("1.50".to_string()));
        n.set_source_id(Some("s3n4".to_string()));
        n.set_child_original_index(Some(2));
        n.set_source_fingerprint(Some(7));
        n.leading_blank_lines = 1;
        let text = serde_json::to_string(&n).unwrap();
        assert_eq!(
            text,
            r#"{"name":"count","node_type":"int","template":"../T","parameters":{},"raw_value_literal":"1.50","child_original_index":2,"leading_blank_lines":1,"source_id":"s3n4","source_fingerprint":7}"#
        );
        let back: OverseerNode = serde_json::from_str(&text).unwrap();
        assert_eq!(back, n);
        let for_the_page = serde_json::to_string(&ForThePage(&n)).unwrap();
        assert_eq!(for_the_page, r#"{"name":"count","node_type":"int","template":"../T","parameters":{}}"#);
    }

    #[test]
    fn plain_values_go_to_the_page_bare_and_everywhere_else_tagged() {
        let values = vec![
            OverseerValue::Null,
            OverseerValue::String("Null".to_string()),
            OverseerValue::Integer(-3),
            OverseerValue::Float(2.5),
            OverseerValue::Float(f64::INFINITY),
            OverseerValue::Boolean(true),
            OverseerValue::Date("2026-12-10".to_string()),
            OverseerValue::Timestamp("2026-12-10T08:00:00Z".to_string()),
            OverseerValue::Formula("a + 1".into()),
            OverseerValue::Template("../T".to_string()),
            OverseerValue::Color(Box::new(Color::Named("red".to_string()))),
            OverseerValue::CssSize(CssSize::Pixels(4.0)),
            OverseerValue::BorderStyle(Box::new(BorderStyle::None)),
        ];
        let tagged = serde_json::to_string(&values).unwrap();
        assert_eq!(
            tagged,
            r#"["Null",{"String":"Null"},{"Integer":-3},{"Float":2.5},{"Float":"inf"},{"Boolean":true},{"Date":"2026-12-10"},{"Timestamp":"2026-12-10T08:00:00Z"},{"Formula":"a + 1"},{"Template":"../T"},{"Color":{"Named":"red"}},{"CssSize":{"Pixels":4.0}},{"BorderStyle":"None"}]"#
        );
        let back: Vec<OverseerValue> = serde_json::from_str(&tagged).unwrap();
        assert_eq!(back, values);

        let page = serde_json::to_string(&ForThePage(&values)).unwrap();
        assert_eq!(
            page,
            r#"[{"Null":null},"Null",-3,2.5,"inf",true,{"Date":"2026-12-10"},{"Timestamp":"2026-12-10T08:00:00Z"},{"Formula":"a + 1"},{"Template":"../T"},{"Color":{"Named":"red"}},{"CssSize":{"Pixels":4.0}},{"BorderStyle":"None"}]"#
        );
        // The page's Null is read in its tag by every door, as the page writes it itself.
        let null: OverseerValue = serde_json::from_str(r#"{"Null":null}"#).unwrap();
        assert_eq!(null, OverseerValue::Null);

        // Only a page answer read back takes the plain kinds bare: a door refuses them.
        assert!(serde_json::from_str::<OverseerValue>(r#""milk""#).is_err());
        assert!(serde_json::from_str::<OverseerValue>("2").is_err());
        let FromThePage(read): FromThePage<Vec<OverseerValue>> = serde_json::from_str(&page).unwrap();
        let mut expected = values.clone();
        expected[4] = OverseerValue::String("inf".to_string());
        assert_eq!(read, expected);
    }

    #[test]
    fn unnamed_div_defaults_to_transparent_and_name_div() {
        let n = OverseerNode::new_with_type("div".to_string(), None);
        assert!(
            n.is_hierarchy_transparent,
            "Unnamed div should be hierarchy-transparent"
        );
        assert_eq!(
            n.name, "div",
            "Unnamed div should default its name to its type"
        );
    }

    #[test]
    fn named_div_is_not_transparent_by_default() {
        let n = OverseerNode::new_with_type("div".to_string(), Some("Container".to_string()));
        assert!(
            !n.is_hierarchy_transparent,
            "Named div should NOT be hierarchy-transparent"
        );
        assert_eq!(n.name, "Container");
    }

    #[test]
    fn tab_is_always_transparent_and_defaults_name() {
        let unnamed = OverseerNode::new_with_type("tab".to_string(), None);
        assert!(
            unnamed.is_hierarchy_transparent,
            "Tab should be hierarchy-transparent"
        );
        assert_eq!(
            unnamed.name, "tab",
            "Unnamed tab should default its name to its type"
        );

        let named = OverseerNode::new_with_type("tab".to_string(), Some("Root".to_string()));
        assert!(
            named.is_hierarchy_transparent,
            "Named tab should still be hierarchy-transparent"
        );
        assert_eq!(named.name, "Root");
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum OverseerValue {
    Null, // Explicit null sentinel used for fallback formulas and empty values
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Date(String),             // We'll use string representation for now
    Timestamp(String),        // RFC3339 timestamp string (UTC recommended)
    Formula(std::sync::Arc<str>), // Formula expressions like $(...), shared by a template's copies
    Template(String),         // For <...> syntax in parameters, e.g. entry=<../Template>
    // The two below are boxed: rare, and inline they made every value - and so every parameter
    // of every node - 48 bytes instead of 32.
    Color(Box<Color>),             // Colors in various formats
    CssSize(CssSize),              // CSS size units (px, em, %, etc.)
    BorderStyle(Box<BorderStyle>), // Border styling options
}

const _: () = assert!(std::mem::size_of::<OverseerValue>() == 32);

/// A value as `/v1`, MCP and the disk cache have it: tagged with its kind, `{"String": "milk"}`,
/// `{"Integer": 2}`, and `Null` as the bare word `"Null"`.
///
/// The page is sent the four plain kinds bare - `"milk"`, `2`, `2.5`, `true` - since the node's
/// type already says which. The tags were a fifth of what an open sent. Everything else keeps
/// its tag, as bare JSON cannot tell a date or a formula from a string, and `Null` goes as
/// `{"Null": null}`, the page's own spelling of it, so that a field holding the text "Null" is
/// not taken for one.
impl Serialize for OverseerValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        struct FloatOut(f64);
        impl Serialize for FloatOut {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
                float_out(&self.0, serializer)
            }
        }
        const NAME: &str = "OverseerValue";
        if writing_for_the_page() {
            match self {
                OverseerValue::Null => {
                    use serde::ser::SerializeMap;
                    let mut map = serializer.serialize_map(Some(1))?;
                    map.serialize_entry("Null", &())?;
                    return map.end();
                }
                OverseerValue::String(s) => return serializer.serialize_str(s),
                OverseerValue::Integer(n) => return serializer.serialize_i64(*n),
                OverseerValue::Float(f) => return float_out(f, serializer),
                OverseerValue::Boolean(b) => return serializer.serialize_bool(*b),
                _ => {}
            }
        }
        match self {
            OverseerValue::Null => serializer.serialize_unit_variant(NAME, 0, "Null"),
            OverseerValue::String(s) => serializer.serialize_newtype_variant(NAME, 1, "String", s),
            OverseerValue::Integer(n) => serializer.serialize_newtype_variant(NAME, 2, "Integer", n),
            OverseerValue::Float(f) => serializer.serialize_newtype_variant(NAME, 3, "Float", &FloatOut(*f)),
            OverseerValue::Boolean(b) => serializer.serialize_newtype_variant(NAME, 4, "Boolean", b),
            OverseerValue::Date(s) => serializer.serialize_newtype_variant(NAME, 5, "Date", s),
            OverseerValue::Timestamp(s) => serializer.serialize_newtype_variant(NAME, 6, "Timestamp", s),
            OverseerValue::Formula(f) => serializer.serialize_newtype_variant(NAME, 7, "Formula", &**f),
            OverseerValue::Template(s) => serializer.serialize_newtype_variant(NAME, 8, "Template", s),
            OverseerValue::Color(c) => serializer.serialize_newtype_variant(NAME, 9, "Color", &**c),
            OverseerValue::CssSize(c) => serializer.serialize_newtype_variant(NAME, 10, "CssSize", c),
            OverseerValue::BorderStyle(b) => serializer.serialize_newtype_variant(NAME, 11, "BorderStyle", &**b),
        }
    }
}

/// A value read in its tag, as everything but a page answer writes it - see the `Serialize`
/// above. The derive is kept on this mirror, so that reading the tagged form stays serde's own.
#[derive(Deserialize)]
#[serde(remote = "OverseerValue")]
enum Tagged {
    Null,
    String(String),
    Integer(i64),
    #[serde(deserialize_with = "float_in")]
    Float(f64),
    Boolean(bool),
    Date(String),
    Timestamp(String),
    Formula(std::sync::Arc<str>),
    Template(String),
    Color(Box<Color>),
    CssSize(CssSize),
    BorderStyle(Box<BorderStyle>),
}

/// Every door that takes a value takes it in its tag: `/v1`, MCP and the page's own writes, and
/// the disk cache. Only what reads a page answer back - see `FromThePage` - takes the four plain
/// kinds bare too, as `ForThePage` wrote them.
impl<'de> Deserialize<'de> for OverseerValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        if !READING_FROM_THE_PAGE.with(|on| on.get()) {
            return Tagged::deserialize(deserializer);
        }
        use serde::de::Error;
        Ok(match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(s) => OverseerValue::String(s),
            serde_json::Value::Bool(b) => OverseerValue::Boolean(b),
            serde_json::Value::Number(n) => match n.as_i64() {
                Some(i) if !n.is_f64() => OverseerValue::Integer(i),
                _ => OverseerValue::Float(n.as_f64().ok_or_else(|| D::Error::custom("not a number"))?),
            },
            // A formula sent without its text - see `Params::for_the_page` - reads back as one
            // with none.
            serde_json::Value::Object(o) if o.len() == 1 && o.get("Formula") == Some(&serde_json::Value::Bool(true)) => {
                OverseerValue::Formula("".into())
            }
            tagged => Tagged::deserialize(tagged).map_err(D::Error::custom)?,
        })
    }
}

thread_local! {
    static READING_FROM_THE_PAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A page answer read back: what `ForThePage` wrote, its plain values bare, a computed formula
/// as one without its text, and its thinned nodes filled in (`fill_thinned`). For whatever checks
/// what the page is sent - the tests, a tool measuring an open; no door reads one.
pub struct FromThePage<T>(pub T);

impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for FromThePage<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                READING_FROM_THE_PAGE.with(|on| on.set(self.0));
            }
        }
        let mut answer = serde_json::Value::deserialize(deserializer)?;
        fill_thinned(&mut answer);
        let _restore = Restore(READING_FROM_THE_PAGE.with(|on| on.replace(true)));
        T::deserialize(answer).map(FromThePage).map_err(serde::de::Error::custom)
    }
}

/// A page answer with every node whole, as the page fills it in when it reads one - `fillThinned`
/// in src/renderer/shared.js, which this mirrors; see `Against` for what is thinned.
pub fn fill_thinned(answer: &mut serde_json::Value) {
    use serde_json::Value;
    fn within(value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(within),
            Value::Object(fields) => {
                for (key, inside) in fields.iter_mut() {
                    match (key.as_str(), inside) {
                        ("parameters", _) => {}
                        ("children", Value::Array(children)) => fill_children(children, None),
                        (_, inside) => within(inside),
                    }
                }
            }
            _ => {}
        }
    }
    fn fill_children(children: &mut [Value], against: Option<&[Value]>) {
        for at in 0..children.len() {
            let (before, rest) = children.split_at_mut(at);
            let child = &mut rest[0];
            let thin = child.get("thin") == Some(&Value::Bool(true));
            let other = against.and_then(|a| a.get(at)).filter(|other| {
                other.get("name") == child.get("name") && other.get("node_type") == child.get("node_type")
            });
            match (thin, before.last(), other) {
                (true, Some(previous), _) => fill_node(child, previous),
                (_, _, Some(other)) => fill_node(child, other),
                _ => within(child),
            }
        }
    }
    fn fill_node(node: &mut Value, other: &Value) {
        let Some(fields) = node.as_object_mut() else { return };
        let own = match fields.remove("parameters") {
            Some(Value::Object(own)) => own,
            _ => serde_json::Map::new(),
        };
        let mut parameters = serde_json::Map::new();
        if let Some(Value::Object(theirs)) = other.get("parameters") {
            for (key, value) in theirs {
                match own.get(key) {
                    None => {
                        parameters.insert(key.clone(), value.clone());
                    }
                    Some(Value::Null) => {}
                    Some(mine) => {
                        parameters.insert(key.clone(), mine.clone());
                    }
                }
            }
        }
        for (key, value) in own {
            if !value.is_null() && !parameters.contains_key(&key) {
                parameters.insert(key, value);
            }
        }
        fields.insert("parameters".into(), Value::Object(parameters));
        match fields.get("is_hierarchy_transparent") {
            None if other.get("is_hierarchy_transparent") == Some(&Value::Bool(true)) => {
                fields.insert("is_hierarchy_transparent".into(), Value::Bool(true));
            }
            Some(Value::Bool(true)) | None => {}
            Some(_) => {
                fields.remove("is_hierarchy_transparent");
            }
        }
        fields.remove("thin");
        let theirs = other.get("children").and_then(|c| c.as_array()).map(|c| c.as_slice());
        if let Some(Value::Array(children)) = fields.get_mut("children") {
            fill_children(children, theirs);
        }
    }
    within(answer)
}

/// JSON has no infinity and no NaN: serde would send them as `null`, and the page would show an
/// empty field. They go as the words a document writes them with, `"inf"`, `"-inf"`, `"nan"`.
fn float_out<S: serde::Serializer>(f: &f64, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    if f.is_finite() {
        serializer.serialize_f64(*f)
    } else {
        serializer.serialize_str(&crate::numbers::write_float(*f))
    }
}

fn float_in<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Number(f64),
        Word(String),
    }
    match Written::deserialize(deserializer)? {
        Written::Number(f) => Ok(f),
        Written::Word(word) => crate::numbers::float_of(&word)
            .ok_or_else(|| serde::de::Error::custom("not a number")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Color {
    Hex(String),        // #FF0000
    Named(String),      // red, blue, etc.
    Rgb(f32, f32, f32), // rgb(0.2, 0.8, 0.5) - float values 0.0-1.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum CssSize {
    Pixels(f32),         // 16px
    Percentage(f32),     // 120%
    Em(f32),             // 1.2em
    Rem(f32),            // 1.2rem
    ViewportWidth(f32),  // 50vw
    ViewportHeight(f32), // 50vh
    Auto,                // auto
    FitContent,          // fit-content
    Fraction(f32),       // 2fr, a share of what is left
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum BorderStyle {
    None,                   // No border
    Default,                // Default rounded border with shadow (current overseer style)
    Solid(CssSize, Color),  // Solid border: border-style: solid, thickness, color
    Dashed(CssSize, Color), // Dashed border
    Dotted(CssSize, Color), // Dotted border
}

// The three below print as the document writes them, and every place that turns one into text -
// the writer, a formula, a sort - goes through these, so none can drift from the others.
impl std::fmt::Display for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Color::Hex(hex) => f.write_str(hex),
            Color::Named(name) => f.write_str(name),
            Color::Rgb(r, g, b) => write!(f, "rgb({}, {}, {})", r, g, b),
        }
    }
}

impl std::fmt::Display for CssSize {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CssSize::Pixels(v) => write!(f, "{}px", v),
            CssSize::Percentage(v) => write!(f, "{}%", v),
            CssSize::Em(v) => write!(f, "{}em", v),
            CssSize::Rem(v) => write!(f, "{}rem", v),
            CssSize::ViewportWidth(v) => write!(f, "{}vw", v),
            CssSize::ViewportHeight(v) => write!(f, "{}vh", v),
            CssSize::Auto => f.write_str("auto"),
            CssSize::FitContent => f.write_str("fit-content"),
            CssSize::Fraction(v) => write!(f, "{}fr", v),
        }
    }
}

impl std::fmt::Display for BorderStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (style, thickness, color) = match self {
            BorderStyle::None => return f.write_str("none"),
            BorderStyle::Default => return f.write_str("default"),
            BorderStyle::Solid(thickness, color) => ("solid", thickness, color),
            BorderStyle::Dashed(thickness, color) => ("dashed", thickness, color),
            BorderStyle::Dotted(thickness, color) => ("dotted", thickness, color),
        };
        write!(f, "{} {} {}", style, thickness, color)
    }
}

#[derive(Error, Debug, Serialize, Deserialize)]
pub enum OverseerError {
    #[error("Parse error: {0}")]
    ParseError(String),

    #[error("IO error: {0}")]
    IoError(String),

    #[error("Serialization error: {0}")]
    SerializationError(String),

    #[error("Formula error: {0}")]
    FormulaError(String),

    #[error("Validation error: {0}")]
    ValidationError(String),

    /// A press the document itself said no to, in the document's own words - see `refuse`.
    /// Said as it is, with nothing before it, since it is meant for whoever pressed.
    #[error("{0}")]
    Refused(String),
}
