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
    // Parameter insertion order as authored (list of keys) - used to preserve ordering fidelity
    pub param_order: Vec<Name>,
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
        use serde::ser::SerializeStruct;
        struct Children<'a>(&'a Vec<OverseerNode>);
        impl Serialize for Children<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
                children_out(self.0, serializer)
            }
        }
        let page = writing_for_the_page();
        let template = self.template();
        let raw_value_literal = self.raw_value_literal().filter(|_| !page);
        let child_original_index = self.child_original_index().filter(|_| !page);
        let source_id = if page { None } else { self.source_id() };
        let source_fingerprint = self.source_fingerprint().filter(|_| !page);
        let children = !no_children_or_a_square(&self.children);
        let param_order = !self.param_order.is_empty() && !page;
        let authored_dash = self.authored_dash && !page;
        let leading_blank_lines = self.leading_blank_lines != 0 && !page;
        let len = 3
            + [
                template.is_some(),
                children,
                self.is_hierarchy_transparent,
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
        out.serialize_field("parameters", &self.parameters)?;
        if children {
            out.serialize_field("children", &Children(&self.children))?;
        } else {
            out.skip_field("children")?;
        }
        if self.is_hierarchy_transparent {
            out.serialize_field("is_hierarchy_transparent", &true)?;
        } else {
            out.skip_field("is_hierarchy_transparent")?;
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
            param_order: read.param_order,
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
#[derive(Clone, Default)]
pub struct Params {
    listed: Vec<(Name, OverseerValue)>,
    held: Held,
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

/// The marks of `HELD`, each as the place, counted from 1, of its value in `HELD_VALUES`, and 0
/// where the mark is not there: the first six in a byte each, where in its block an element was
/// written in two. Eight bytes, so a node is no larger than its 168.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Held {
    small: [u8; 6],
    at: u16,
}

impl Held {
    fn place(&self, mark: usize) -> usize {
        match self.small.get(mark) {
            Some(place) => *place as usize,
            None => self.at as usize,
        }
    }

    fn set(&mut self, mark: usize, place: usize) {
        match self.small.get_mut(mark) {
            Some(slot) => *slot = place as u8,
            None => self.at = place as u16,
        }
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
        let fits = if mark < 6 { u8::MAX as usize } else { u16::MAX as usize };
        (place <= fits).then_some(place)
    }

    fn value(&self, mark: usize) -> Option<&'static OverseerValue> {
        let place = self.place(mark);
        (place != 0).then(|| &HELD_VALUES[mark][place - 1])
    }

    fn count(&self) -> usize {
        (0..HELD.len()).filter(|&mark| self.place(mark) != 0).count()
    }
}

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

/// Every parameter: those listed, and then the marks held.
pub type ParamsIter<'a> = std::iter::Chain<
    std::iter::Map<
        std::slice::Iter<'a, (Name, OverseerValue)>,
        fn(&'a (Name, OverseerValue)) -> (&'a Name, &'a OverseerValue),
    >,
    HeldIter<'a>,
>;

impl Params {
    pub fn new() -> Self {
        Params::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Params { listed: Vec::with_capacity(capacity), held: Held::default() }
    }

    pub fn capacity(&self) -> usize {
        self.listed.capacity()
    }

    /// The parameters that take a slot of the list, the marks held in a few bytes left out: what
    /// the parameters cost, for the memory sums.
    pub fn slots(&self) -> impl ExactSizeIterator<Item = (&Name, &OverseerValue)> {
        self.listed.iter().map(|(k, v)| (k, v))
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.listed.iter().position(|(k, _)| k == key)
    }

    pub fn get(&self, key: &str) -> Option<&OverseerValue> {
        if let Some(value) = held_mark(key).and_then(|mark| self.held.value(mark)) {
            return Some(value);
        }
        self.listed.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut OverseerValue> {
        self.list_held(key);
        self.listed.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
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
        self.insert_listed(key, value)
    }

    fn insert_listed(&mut self, key: Name, value: OverseerValue) -> Option<OverseerValue> {
        match self.position(&key) {
            Some(at) => Some(std::mem::replace(&mut self.listed[at].1, value)),
            None => {
                self.listed.push((key, value));
                None
            }
        }
    }

    fn remove_listed(&mut self, key: &str) -> Option<OverseerValue> {
        self.position(key).map(|at| self.listed.remove(at).1)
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

    pub fn remove(&mut self, key: &str) -> Option<OverseerValue> {
        if let Some(mark) = held_mark(key) {
            if let Some(value) = self.held.value(mark) {
                self.held.set(mark, 0);
                return Some(value.clone());
            }
        }
        self.remove_listed(key)
    }

    pub fn len(&self) -> usize {
        self.listed.len() + self.held.count()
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

    /// The listed parameters, to be changed in place. The marks held are not among them: none is
    /// ever changed but by `insert`, and `get_mut` lists one first for the rare caller that would.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Name, &mut OverseerValue)> {
        self.listed.iter_mut().map(|(k, v)| (&*k, v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &Name> {
        self.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl Iterator<Item = &OverseerValue> {
        self.iter().map(|(_, v)| v)
    }

    /// As `iter_mut`, the listed parameters only.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut OverseerValue> {
        self.listed.iter_mut().map(|(_, v)| v)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Name, &mut OverseerValue) -> bool) {
        self.listed.retain_mut(|(k, v)| keep(k, v));
        for mark in 0..HELD.len() {
            let Some(held) = self.held.value(mark) else { continue };
            let mut value = held.clone();
            if !keep(&HELD_KEYS[mark], &mut value) {
                self.held.set(mark, 0);
            } else if value != *held {
                self.insert(HELD_KEYS[mark].clone(), value);
            }
        }
    }

    /// The parameter of this name, to fill in if it is not there - `.entry(k).or_insert(v)`.
    pub fn entry(&mut self, key: impl Into<Name>) -> ParamEntry<'_> {
        let key = key.into();
        self.list_held(&key);
        ParamEntry { params: self, key }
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
        self.len() == other.len() && self.iter().all(|(k, v)| other.get(k) == Some(v))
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
        let listed: fn(&'a (Name, OverseerValue)) -> (&'a Name, &'a OverseerValue) = |(k, v)| (k, v);
        self.listed.iter().map(listed).chain(HeldIter {
            held: self.held,
            next: 0,
            _of: std::marker::PhantomData,
        })
    }
}

impl IntoIterator for Params {
    type Item = (Name, OverseerValue);
    type IntoIter = std::iter::Chain<std::vec::IntoIter<(Name, OverseerValue)>, std::vec::IntoIter<(Name, OverseerValue)>>;
    fn into_iter(self) -> Self::IntoIter {
        let held: Vec<(Name, OverseerValue)> = HeldIter { held: self.held, next: 0, _of: std::marker::PhantomData }
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.listed.into_iter().chain(held)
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
            return serializer.collect_map(
                self.iter().filter(|(k, _)| !only_for_writing_back(k) && !only_for_the_parts(k)),
            );
        }
        serializer.collect_map(self.iter())
    }
}

/// A parameter the engine keeps to write the document back as it was authored, or to know what
/// a template supplied - which the page never reads.
///
/// `_template_type` is the exception among the template's notes: the page reads it to tell what
/// a node was declared as.
fn only_for_writing_back(key: &str) -> bool {
    (marks::is_template_key(key) && key != marks::TEMPLATE_TYPE)
        || matches!(
            key,
            marks::EXPLICIT_CHILD_OVERRIDE
                | marks::EXPLICIT_OVERRIDES
                | marks::WRITTEN_AT
                | marks::WRITTEN_UP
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

/// A node's children, each marked as a square or not while it is written. The mark is on the
/// child, and what decides whether its children are written is the child's own field, so the
/// parent says which it is writing; nothing is written under a square to reach the mark after it.
fn children_out<S: serde::Serializer>(children: &Vec<OverseerNode>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    if !writing_for_the_page() {
        return children.serialize(serializer);
    }
    struct Child<'a>(&'a OverseerNode);
    impl Serialize for Child<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
            struct Restore(bool);
            impl Drop for Restore {
                fn drop(&mut self) {
                    WRITING_A_SQUARE.with(|on| on.set(self.0));
                }
            }
            let square = crate::resolver::drawn_by_style(self.0);
            let _restore = Restore(WRITING_A_SQUARE.with(|on| on.replace(square)));
            self.0.serialize(serializer)
        }
    }
    serializer.collect_seq(children.iter().map(Child))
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
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                FOR_THE_PAGE.with(|on| on.set(self.0));
            }
        }
        let _restore = Restore(FOR_THE_PAGE.with(|on| on.replace(true)));
        self.0.serialize(serializer)
    }
}

impl OverseerNode {
    pub fn new(name: String) -> Self {
        Self {
            node_type: Name::new(&name),
            name,
            parameters: Params::new(),
            children: Vec::new(),
            is_hierarchy_transparent: false,
            param_order: Vec::new(),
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
            param_order: Vec::new(),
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
        assert_eq!(std::mem::size_of::<Params>(), std::mem::size_of::<Vec<(Name, OverseerValue)>>() + 8);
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
            serde_json::json!({"label": {"String": "Name"}, "_label_layout": {"String": "horizontal"}})
        );
        let owned: Vec<(Name, OverseerValue)> = p.into_iter().collect();
        assert_eq!(owned.len(), 3);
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum OverseerValue {
    Null, // Explicit null sentinel used for fallback formulas and empty values
    String(String),
    Integer(i64),
    #[serde(serialize_with = "float_out", deserialize_with = "float_in")]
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
