//! Where the memory of a worked-out document goes: a measurement, not a check.
//!
//! The documents cache decides what it keeps from `document_cache::footprint` and
//! `Graph::footprint`, which are estimates. This opens a real document the way the server does -
//! parse, mounts, a recorded resolve - under an allocator that counts every byte, says how far the
//! estimates are from what was really allocated, and breaks the tree and the graph down into what
//! holds the bytes, and how much of it repeats.
//!
//! Ignored, because it needs a real document and prints rather than asserts. Run it on a copy:
//!
//! ```text
//! OVERSEER_TREESIZE_DOC="C:/copy/ap31/projects/overseer.os;C:/copy/ap31/tasks.os" \
//!     cargo test --release --test where_a_worked_out_documents_memory_goes -- --ignored --nocapture
//! ```

use overseer::dependencies::Graph;
use overseer::types::{Name, OverseerNode, OverseerValue};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// How many blocks were ever asked for, to tell how many a copy of the tree makes.
static BLOCKS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            BLOCKS.fetch_add(1, Ordering::Relaxed);
            let now = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let q = System.realloc(p, layout, new_size);
        if !q.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            let now = LIVE.fetch_add(new_size, Ordering::Relaxed) + new_size;
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

fn mb(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn count_nodes(nodes: &[OverseerNode]) -> usize {
    nodes.iter().map(|n| 1 + count_nodes(&n.children)).sum()
}

/// What one kind of thing holds: how many, and the bytes they own.
#[derive(Default, Clone, Copy)]
struct Tally {
    count: usize,
    bytes: usize,
}

impl Tally {
    fn add(&mut self, bytes: usize) {
        self.count += 1;
        self.bytes += bytes;
    }
}

/// Strings counted twice over: all of them, and each distinct one once - what interning would hold.
#[derive(Default)]
struct Repeats {
    all: Tally,
    distinct: HashMap<String, usize>,
}

impl Repeats {
    fn add(&mut self, s: &str, capacity: usize) {
        self.all.add(capacity);
        *self.distinct.entry(s.to_string()).or_default() += 1;
    }
    /// Bytes an `Arc<str>` per distinct string would hold, with its two counts.
    fn interned(&self) -> usize {
        self.distinct.keys().map(|s| s.len() + 16).sum()
    }
}

#[derive(Default)]
struct Breakdown {
    nodes: usize,
    structs: usize,
    children_slack: usize,
    params_slack: usize,
    string_slack: usize,
    names: Tally,
    types: Tally,
    templates: Tally,
    other_strings: Tally,
    param_entries: Tally,
    /// The engine's marks `Params` holds in a few bytes beside its list, which take no slot.
    held: Tally,
    param_keys: Repeats,
    formulas: Repeats,
    strings: Repeats,
    dates: Tally,
    order_entries: Tally,
    by_key: HashMap<String, Tally>,
    /// Parameters the engine writes for itself, `_computed_value` and its kind.
    computed: Tally,
    snapshots_distinct: HashSet<usize>,
    /// Blocks of parameters and parameter orders shared by the copies of a template's node,
    /// counted once each.
    shared_seen: HashSet<usize>,
    nodes_with_snapshot: usize,
    texts: HashSet<usize>,
    text_bytes: usize,
    snapshot_strings: usize,
    /// Every subtree, by a hash of everything it holds, and the bytes of one copy of it.
    subtrees: HashMap<u64, (usize, usize)>,
    /// The engine's parameters by what they are for - see `family`.
    families: HashMap<&'static str, Tally>,
    /// `_template_x` holding what `x` holds on the same node: a copy of a value the node has anyway.
    template_copies_same: Tally,
    /// Nodes whose fixed fields are set at all, by field: what moving the rare ones out of the
    /// struct, behind one pointer, would cost the nodes that do set them.
    fields_set: HashMap<&'static str, usize>,
}

/// What an engine parameter is for, by its name: the families the writer, the resolver and the
/// page each keep on a node.
fn family(key: &str) -> &'static str {
    match key {
        "_template_node" => "_template_node (copied from a template)",
        "_original_type" => "_original_type",
        "_label_layout" | "_effective_layout" => "layout worked out (_label_layout, _effective_layout)",
        "_written_at" | "_written_up" => "where it is written (_written_at, _written_up)",
        "_explicit_child_override" | "_explicit_overrides" => "overrides marked (_explicit_...)",
        k if k.starts_with("_template_") => "_template_<param> (the template's value)",
        k if k.starts_with("_computed_") => "_computed_<param> (a formula's result)",
        k if k.starts_with("_parts_") => "_parts_ (a list's parts)",
        _ => "other `_...`",
    }
}

fn value_bytes(value: &OverseerValue) -> usize {
    use OverseerValue::*;
    match value {
        String(s) | Date(s) | Timestamp(s) | Template(s) => s.capacity(),
        Formula(s) => formula_bytes(s),
        _ => 0,
    }
}

fn value_len(value: &OverseerValue) -> usize {
    use OverseerValue::*;
    match value {
        String(s) | Date(s) | Timestamp(s) | Template(s) => s.len(),
        Formula(s) => formula_bytes(s),
        _ => 0,
    }
}

/// A formula's text is shared by the copies a template makes of it: counted on a node only when
/// the node holds it alone.
fn formula_bytes(text: &std::sync::Arc<str>) -> usize {
    if std::sync::Arc::strong_count(text) == 1 {
        text.len()
    } else {
        0
    }
}

/// The bytes a node owns itself, leaving out its children and what it shares with the other copies
/// of the same template node: its snapshot, its order, and the parameters it took unchanged.
fn own_bytes(node: &OverseerNode) -> usize {
    let entry = std::mem::size_of::<(Name, OverseerValue)>();
    let mut total = std::mem::size_of::<OverseerNode>()
        + node.name.capacity()
        + node.extras_bytes()
        + node.parameters.own_slots().len() * entry;
    // A parameter's name and the node's type are held once for the whole process, not by the node.
    for (_, v) in node.parameters.own_slots() {
        total += value_bytes(v);
    }
    total
}

/// A hash of a subtree - type, name, template, parameters in order, children - and its bytes.
fn walk_subtree(node: &OverseerNode, b: &mut Breakdown) -> (u64, usize) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    node.node_type.hash(&mut h);
    node.name.hash(&mut h);
    node.template().hash(&mut h);
    for (k, v) in &node.parameters {
        k.hash(&mut h);
        format!("{:?}", v).hash(&mut h);
    }
    let mut bytes = own_bytes(node);
    for child in &node.children {
        let (ch, cb) = walk_subtree(child, b);
        ch.hash(&mut h);
        bytes += cb;
    }
    let hash = h.finish();
    let slot = b.subtrees.entry(hash).or_insert((0, bytes));
    slot.0 += 1;
    (hash, bytes)
}

fn walk(nodes: &[OverseerNode], capacity: usize, b: &mut Breakdown) {
    let entry = std::mem::size_of::<(Name, OverseerValue)>();
    b.children_slack += (capacity - nodes.len()) * std::mem::size_of::<OverseerNode>();
    for node in nodes {
        b.nodes += 1;
        b.params_slack += (node.parameters.capacity() - node.parameters.own_slots().len()) * entry;
        b.string_slack += node.name.capacity() - node.name.len();
        for (_, v) in node.parameters.own_slots() {
            b.string_slack += value_bytes(v) - value_len(v);
        }
        b.held.count += node.parameters.len() - node.parameters.slots().len();
        b.structs += std::mem::size_of::<OverseerNode>();
        b.names.add(node.name.capacity());
        b.types.add(0);
        if let Some(t) = node.template() {
            b.templates.add(t.len());
        }
        if let Some(s) = node.raw_value_literal() {
            b.other_strings.add(s.len());
        }
        let shared = node
            .parameters
            .shared_slots()
            .filter(|block| b.shared_seen.insert(block.as_ptr() as *const u8 as usize));
        let counted: Vec<(&Name, &OverseerValue)> = node
            .parameters
            .own_slots()
            .iter()
            .chain(shared.iter().flat_map(|block| block.iter()))
            .map(|(k, v)| (k, v))
            .collect();
        for (k, v) in counted {
            b.param_entries.add(entry);
            b.param_keys.add(k, 0);
            let vb = value_bytes(v);
            match v {
                OverseerValue::Formula(s) => b.formulas.add(s, formula_bytes(s)),
                OverseerValue::String(s) | OverseerValue::Template(s) => b.strings.add(s, s.capacity()),
                OverseerValue::Date(s) | OverseerValue::Timestamp(s) => b.dates.add(s.capacity()),
                _ => {}
            }
            b.by_key.entry(k.to_string()).or_default().add(entry + vb);
            if k.starts_with('_') {
                b.computed.add(entry + vb);
                b.families.entry(family(k)).or_default().add(entry + vb);
                if let Some(own) = k.strip_prefix("_template_") {
                    if node.parameters.get(own) == Some(v) {
                        b.template_copies_same.add(entry + vb);
                    }
                }
            }
        }
        for (field, set) in [
            ("extras (template, raw_value_literal)", node.extras_bytes() > 0),
            ("template", node.template().is_some()),
            ("param_order", !node.param_order.is_empty()),
            ("raw_value_literal", node.raw_value_literal().is_some()),
            ("authored_dash", node.authored_dash),
            ("authored_plus", node.authored_plus),
            ("is_hierarchy_transparent", node.is_hierarchy_transparent),
            ("child_original_index", node.child_original_index().is_some()),
            ("leading_blank_lines", node.leading_blank_lines > 0),
            ("source_snapshot", node.source_snapshot.is_some()),
            ("source_id", node.source_id().is_some()),
            ("source_fingerprint", node.source_fingerprint().is_some()),
            ("children", !node.children.is_empty()),
        ] {
            if set {
                *b.fields_set.entry(field).or_default() += 1;
            }
        }
        if node.param_order.shared_at().is_some_and(|at| b.shared_seen.insert(at)) {
            b.order_entries.add(node.param_order.len() * std::mem::size_of::<Name>());
        }
        if let Some(snap) = &node.source_snapshot {
            b.nodes_with_snapshot += 1;
            if b.snapshots_distinct.insert(std::sync::Arc::as_ptr(snap) as usize) {
                b.snapshot_strings += std::mem::size_of::<overseer::types::NodeSourceSnapshot>();
                let (text, own) = snap.backing();
                for text in std::iter::once(text).chain(own) {
                    if b.texts.insert(std::sync::Arc::as_ptr(text) as *const u8 as usize) {
                        b.text_bytes += text.len();
                    }
                }
            }
        }
        walk(&node.children, node.children.capacity(), b);
    }
}

fn row(what: &str, t: Tally, total: usize) {
    println!(
        "  {:<34} {:>9} {:>10} {:>5.1}%",
        what,
        t.count,
        mb(t.bytes),
        100.0 * t.bytes as f64 / total.max(1) as f64
    );
}

fn report_tree(nodes: &[OverseerNode], measured: usize) {
    let mut b = Breakdown::default();
    walk(nodes, nodes.len(), &mut b);
    for n in nodes {
        walk_subtree(n, &mut b);
    }
    println!("tree: {} nodes, {} hold a snapshot, {} distinct snapshots", b.nodes, b.nodes_with_snapshot, b.snapshots_distinct.len());
    println!("  {:<34} {:>9} {:>10} {:>6}", "what", "count", "bytes", "of tree");
    let t = measured;
    row("node structs", Tally { count: b.nodes, bytes: b.structs }, t);
    row("children Vec slack", Tally { count: 0, bytes: b.children_slack }, t);
    row("parameters Vec slack", Tally { count: 0, bytes: b.params_slack }, t);
    row("names, types, keys, values slack", Tally { count: 0, bytes: b.string_slack }, t);
    row("names", b.names, t);
    row("node types (held once)", b.types, t);
    row("template paths", b.templates, t);
    row("raw literals", b.other_strings, t);
    row("parameter entries (key+value slot)", b.param_entries, t);
    row("marks held beside them (no slot)", b.held, t);
    row("parameter keys (held once)", b.param_keys.all, t);
    row("formula text", b.formulas.all, t);
    row("string values", b.strings.all, t);
    row("dates, timestamps", b.dates, t);
    row("param_order slots", b.order_entries, t);
    row("snapshots (structs, trivia)", Tally { count: b.snapshots_distinct.len(), bytes: b.snapshot_strings }, t);
    row("source texts the snapshots view", Tally { count: b.texts.len(), bytes: b.text_bytes }, t);
    row("  of which engine params `_...`", b.computed, t);
    println!(
        "  interned: keys {} distinct, {} -> {}; formulas {} distinct of {}, {} -> {}; strings {} distinct of {}, {} -> {}",
        b.param_keys.distinct.len(),
        mb(b.param_keys.all.bytes),
        mb(b.param_keys.interned()),
        b.formulas.distinct.len(),
        b.formulas.all.count,
        mb(b.formulas.all.bytes),
        mb(b.formulas.interned()),
        b.strings.distinct.len(),
        b.strings.all.count,
        mb(b.strings.all.bytes),
        mb(b.strings.interned()),
    );
    println!(
        "  per node: {} B in all, {:.1} parameters, of which {:.1} the engine's",
        t / b.nodes.max(1),
        b.param_entries.count as f64 / b.nodes.max(1) as f64,
        b.computed.count as f64 / b.nodes.max(1) as f64
    );
    let mut families: Vec<_> = b.families.iter().collect();
    families.sort_by_key(|family| std::cmp::Reverse(family.1.bytes));
    println!("  engine parameters by what they are for (slot + key + value):");
    for (what, tally) in families {
        row(&format!("  {}", what), *tally, t);
    }
    row("  _template_<p> equal to <p>", b.template_copies_same, t);
    // A context's declarations, as written, and the copies worked out from them: subtrees counted
    // once each, with every node inside.
    {
        fn subtree(node: &OverseerNode) -> (usize, usize) {
            node.children.iter().fold((1, own_bytes(node)), |(n, bytes), child| {
                let (cn, cb) = subtree(child);
                (n + cn, bytes + cb)
            })
        }
        fn tally(nodes: &[OverseerNode], declarations: &mut [usize; 3], copies: &mut [usize; 3]) {
            for node in nodes {
                if overseer::contexts::is_context(node) {
                    let (n, bytes) = subtree(node);
                    let into = if overseer::contexts::is_copy(node) { &mut *copies } else { &mut *declarations };
                    into[0] += 1;
                    into[1] += n;
                    into[2] += bytes;
                } else {
                    tally(&node.children, declarations, copies);
                }
            }
        }
        let (mut declarations, mut copies) = ([0; 3], [0; 3]);
        tally(nodes, &mut declarations, &mut copies);
        for (what, [count, n, bytes]) in [("context declarations", declarations), ("context copies", copies)] {
            println!("  {:<34} {:>9} {:>9} nodes {:>10}", what, count, n, mb(bytes));
        }
    }
    // The struct's fields, with their sizes, and how many nodes set each: a field most nodes leave
    // at its default costs its size on all of them.
    {
        let n = OverseerNode::new(String::new());
        // The two rare strings share one boxed pointer; the box's own size is counted per node
        // that has it, in `own_bytes`.
        let sizes: [(&str, usize); 13] = [
            ("extras (template, raw_value_literal)", std::mem::size_of::<Option<Box<u8>>>()),
            ("template", 0),
            ("param_order", std::mem::size_of_val(&n.param_order)),
            ("raw_value_literal", 0),
            ("authored_dash", 1),
            ("authored_plus", 1),
            ("is_hierarchy_transparent", 1),
            ("child_original_index", std::mem::size_of::<Option<std::num::NonZeroU32>>()),
            ("leading_blank_lines", 1),
            ("source_snapshot", std::mem::size_of_val(&n.source_snapshot)),
            ("source_id", std::mem::size_of::<Option<(std::num::NonZeroU64, u64)>>()),
            ("source_fingerprint", std::mem::size_of::<Option<std::num::NonZeroU64>>()),
            ("children", std::mem::size_of_val(&n.children)),
        ];
        let listed: Vec<String> = sizes
            .iter()
            .map(|(f, size)| {
                format!("{} {} B {:.0}%", f, size, 100.0 * *b.fields_set.get(f).unwrap_or(&0) as f64 / b.nodes.max(1) as f64)
            })
            .collect();
        println!(
            "  struct fields (size, share of nodes setting it): name {} B, node_type {} B, parameters {} B, {}",
            std::mem::size_of_val(&n.name),
            std::mem::size_of_val(&n.node_type),
            std::mem::size_of_val(&n.parameters),
            listed.join(", ")
        );
    }
    let mut keys: Vec<_> = b.by_key.iter().collect();
    keys.sort_by_key(|key| std::cmp::Reverse(key.1.bytes));
    println!("  costliest parameters (slot + key + value):");
    for (k, tally) in keys.iter().take(15) {
        println!("    {:<30} {:>9} {:>10}", k, tally.count, mb(tally.bytes));
    }
    let mut formulas: Vec<_> = b.formulas.distinct.iter().collect();
    formulas.sort_by_key(|formula| std::cmp::Reverse(formula.1 * formula.0.len()));
    println!("  most repeated formula text (copies x length):");
    for (f, n) in formulas.iter().take(8) {
        let shown: String = f.chars().take(70).collect();
        println!("    {:>6} x {:>4} B  {}", n, f.len(), shown.replace('\n', " "));
    }
    // A subtree that occurs more than once could be one shared copy: its repeats are what sharing
    // whole, unchanged subtrees would save, an upper bound on sharing template parts.
    let largest_repeats: usize = {
        // Counted from the top down, so a repeat inside a repeat is not counted twice.
        fn top(nodes: &[OverseerNode], b: &Breakdown, seen: &mut HashSet<u64>) -> usize {
            let mut saved = 0;
            for n in nodes {
                let mut probe = Breakdown::default();
                let (h, bytes) = walk_subtree(n, &mut probe);
                if b.subtrees.get(&h).is_some_and(|(c, _)| *c > 1) {
                    if !seen.insert(h) {
                        saved += bytes;
                    }
                    continue;
                }
                saved += top(&n.children, b, seen);
            }
            saved
        }
        top(nodes, &b, &mut HashSet::new())
    };
    println!(
        "  identical subtrees: sharing every repeated one, top-down, would save {} ({:.0}% of the tree)",
        mb(largest_repeats),
        100.0 * largest_repeats as f64 / t.max(1) as f64
    );
    report_places(nodes, t);
}

/// Where in the document the tree's bytes sit: each part holding a twentieth of it or more, opened
/// down to the parts that do, and a list's entries by how many and what one holds - so a mounted
/// catalogue, the days of a calendar or the meals in them can each be told from the rest.
fn report_places(nodes: &[OverseerNode], total: usize) {
    fn bytes(node: &OverseerNode) -> (usize, usize) {
        node.children.iter().fold((1, own_bytes(node)), |(n, b), c| {
            let (cn, cb) = bytes(c);
            (n + cn, b + cb)
        })
    }
    fn open(nodes: &[OverseerNode], at: &str, total: usize, depth: usize) {
        let floor = total / 20;
        for node in nodes {
            let (n, b) = bytes(node);
            if b < floor || depth > 6 {
                continue;
            }
            let here = if node.name.is_empty() { format!("{}/({})", at, node.node_type) } else { format!("{}/{}", at, node.name) };
            let entries = if node.node_type.as_str() == "list" || node.node_type.as_str() == "calendar" {
                let k = node.children.len().max(1);
                format!(", {} entries of {} nodes, {} each", node.children.len(), n / k, mb(b / k))
            } else {
                String::new()
            };
            println!("    {:<52} {:>7} nodes {:>9} {:>4.0}%{}", here, n, mb(b), 100.0 * b as f64 / total.max(1) as f64, entries);
            open(&node.children, &here, total, depth + 1);
        }
    }
    println!("  where the tree's bytes sit (parts with a twentieth or more):");
    open(nodes, "", total, 0);
}

/// Changes every node of a tree.
fn each_node(nodes: &mut [OverseerNode], change: &mut impl FnMut(&mut OverseerNode)) {
    for node in nodes {
        change(node);
        each_node(&mut node.children, change);
    }
}

/// Every node of a tree in one list, in the order they are read, none holding its children: what
/// one arena of nodes would hold, but for the ids in place of each `children` field.
fn flattened(nodes: Vec<OverseerNode>, into: &mut Vec<OverseerNode>) {
    for mut node in nodes {
        let children = std::mem::take(&mut node.children);
        into.push(node);
        flattened(children, into);
    }
}

/// How many copies `report_copy` takes the medians of.
const COPIES: usize = 15;

/// Copies a list of nodes over and over, and says what a copy costs: its bytes, its blocks, and
/// the median times to make it and to let it go. Every press on a document makes one such copy.
fn report_copy(what: &str, nodes: &Vec<OverseerNode>) {
    let (mut made, mut dropped) = (Vec::new(), Vec::new());
    let (mut bytes, mut blocks) = (0, 0);
    for _ in 0..COPIES {
        let (held, asked) = (live(), BLOCKS.load(Ordering::Relaxed));
        let clock = std::time::Instant::now();
        let copy = std::hint::black_box(nodes.clone());
        made.push(clock.elapsed());
        bytes = live() - held;
        blocks = BLOCKS.load(Ordering::Relaxed) - asked;
        let clock = std::time::Instant::now();
        drop(copy);
        dropped.push(clock.elapsed());
    }
    made.sort();
    dropped.sort();
    println!(
        "    {:<52} {:>9} {:>9} blocks {:>7.1} ms made {:>7.1} ms dropped",
        what,
        mb(bytes),
        blocks,
        made[COPIES / 2].as_secs_f64() * 1000.0,
        dropped[COPIES / 2].as_secs_f64() * 1000.0
    );
}

/// What the shape of the model costs: one type for what was written and what was worked out, and
/// each node owning its children. Each other shape is tried by taking from a copy of the tree what
/// that shape would keep elsewhere. The node's struct stays its size in all of them, so what a
/// smaller struct would save comes on top, and is given apart, by field.
fn report_shape(nodes: &Vec<OverseerNode>) {
    #[derive(Default)]
    struct Shape {
        nodes: usize,
        with_children: usize,
        named: usize,
        names: HashSet<String>,
        sources: HashSet<(u64, u64)>,
        first_of_source: usize,
        no_source: usize,
    }
    fn look(nodes: &[OverseerNode], s: &mut Shape) {
        for node in nodes {
            s.nodes += 1;
            s.with_children += usize::from(!node.children.is_empty());
            if !node.name.is_empty() {
                s.named += 1;
                s.names.insert(node.name.clone());
            }
            match node.source_id_parts() {
                Some(id) if s.sources.insert(id) => s.first_of_source += 1,
                Some(_) => {}
                None => s.no_source += 1,
            }
            look(&node.children, s);
        }
    }
    let mut s = Shape::default();
    look(nodes, &mut s);
    let copies = s.nodes - s.first_of_source - s.no_source;
    let share = |n: usize| 100.0 * n as f64 / s.nodes.max(1) as f64;
    println!("shape:");
    println!(
        "  {} nodes read from a place of their own ({:.0}%), {} copies of a node counted already ({:.0}%), {} read from nowhere ({:.0}%)",
        s.first_of_source,
        share(s.first_of_source),
        copies,
        share(copies),
        s.no_source,
        share(s.no_source)
    );
    println!(
        "  {} nodes hold children ({:.0}%), a block each; {} have a name ({:.0}%), a block each, {} distinct",
        s.with_children,
        share(s.with_children),
        s.named,
        share(s.named),
        s.names.len()
    );
    let n = OverseerNode::new(String::new());
    let writers = std::mem::size_of_val(&n.param_order)
        + std::mem::size_of_val(&n.source_snapshot)
        + std::mem::size_of::<Option<std::num::NonZeroU64>>()
        + std::mem::size_of::<Option<(std::num::NonZeroU64, u64)>>()
        + std::mem::size_of::<Option<std::num::NonZeroU32>>()
        + std::mem::size_of_val(&n.authored_dash)
        + std::mem::size_of_val(&n.authored_plus)
        + std::mem::size_of_val(&n.leading_blank_lines);
    println!(
        "  how it was written (order, snapshot, fingerprint, source id, index, dash, plus, blank lines): {} B of a node's {}, {} in all",
        writers,
        std::mem::size_of::<OverseerNode>(),
        mb(writers * s.nodes)
    );
    println!("  a copy of the tree, and of it in other shapes (the struct's size unchanged):");
    // Each is measured on a copy, as the document cache keeps one: the tree a resolve leaves lies
    // scattered in memory, and is slower to read whatever its shape.
    let other = nodes.clone();
    report_copy("as it is", &other);
    let mut other = nodes.clone();
    each_node(&mut other, &mut |node| {
        node.source_snapshot = None;
        node.param_order.clear();
    });
    report_copy("snapshots and parameter orders held elsewhere", &other);
    let mut other = nodes.clone();
    each_node(&mut other, &mut |node| node.name = String::new());
    report_copy("names held once for the process", &other);
    let mut flat = Vec::with_capacity(s.nodes);
    flattened(nodes.clone(), &mut flat);
    report_copy("every node in one arena", &flat);
    for node in &mut flat {
        node.name = String::new();
        node.source_snapshot = None;
        node.param_order.clear();
    }
    report_copy("all three", &flat);
}

fn report_graph(graph: &Graph, measured: usize) {
    let reads = graph.clone().into_reads();
    let mut paths = Repeats::default();
    let mut edges = 0;
    for (value, read) in &reads {
        paths.add(value, value.capacity());
        for p in read {
            paths.add(p, p.capacity());
            edges += 1;
        }
    }
    println!(
        "graph: {} values, {} edges; {} of path text kept once ({} distinct paths), where one string an edge in each direction would be {} - {} held in all",
        reads.len(),
        edges,
        mb(paths.interned()),
        paths.distinct.len(),
        mb(paths.all.bytes * 2),
        mb(measured)
    );
    // The values by where they are, an entry of a list standing for all of them, so the part of the
    // document the graph is spent on can be told: a mounted catalogue, the days, the rest.
    let mut places: HashMap<String, (usize, usize)> = HashMap::new();
    for (value, read) in &reads {
        let place: Vec<&str> = value
            .split('/')
            .take(6)
            .map(|step| if step.starts_with('[') || step.contains("__") { "[*]" } else { step })
            .collect();
        let slot = places.entry(place.join("/")).or_default();
        slot.0 += 1;
        slot.1 += read.len();
    }
    let mut places: Vec<_> = places.into_iter().collect();
    places.sort_by_key(|place| std::cmp::Reverse(place.1 .0 + place.1 .1));
    println!("  where its values are (values, edges they read):");
    for (place, (values, edges)) in places.iter().take(14) {
        println!("    {:<52} {:>7} {:>8}", place, values, edges);
    }
    // A formula is recorded under its node's path and its text, `path$text`: the text is the
    // formula's, repeated for every node that has it.
    let formula_text: usize = paths.distinct.keys().filter_map(|p| p.find('$').map(|at| p.len() - at)).sum();
    let formula_keys = paths.distinct.keys().filter(|p| p.contains('$')).count();
    println!(
        "  of the path text, {} is formulas' text after `$`, in {} keys",
        mb(formula_text),
        formula_keys
    );
    let mut longest: Vec<_> = paths.distinct.keys().map(|s| s.len()).collect();
    longest.sort();
    if !longest.is_empty() {
        println!("  path length median {} B, longest {} B", longest[longest.len() / 2], longest[longest.len() - 1]);
    }
}

fn measure(path: &str) {
    let file = std::path::PathBuf::from(path);
    let folder = file.parent().unwrap().to_path_buf();
    // A mount is read relative to the working directory, as on the server run from its root.
    std::env::set_current_dir(&folder).unwrap();
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    let text = std::fs::read_to_string(&file).unwrap();
    println!("\n=== {} ({} KB of text) ===", path, text.len() / 1024);
    overseer::docmgr::manager::DocumentManager::with_document_file(Some(file.clone()), || {
        let _clock = overseer::formula_evaluator::FormulaEvaluator::pin_the_clock();
        let start = live();
        PEAK.store(start, Ordering::Relaxed);
        let (_, mut nodes) = overseer::parser::parse_document(&text).expect("parses");
        let parsed = live() - start;
        let parsed_nodes = count_nodes(&nodes);
        let peak_parse = phase_peak(start);
        overseer::actions::ActionExecutor::preload_mounts(&mut nodes);
        let mounted = live() - start;
        let peak_mounts = phase_peak(start);
        overseer::dependencies::start_recording();
        overseer::resolver::resolve_document(&mut nodes);
        let graph = overseer::dependencies::take_recording();
        let resolved = live() - start;
        let peak_resolve = phase_peak(start);
        let peak = peak_parse.max(peak_mounts).max(peak_resolve);
        let resolved_nodes = count_nodes(&nodes);

        let estimate_tree = overseer::document_cache::footprint(&nodes);
        let estimate_graph = graph.footprint();

        // What each holds, measured as what goes when it is dropped. A clone of the tree shares
        // the snapshots, so the clone's bytes are the tree without them.
        let before = live();
        let copy = nodes.clone();
        let tree_without_snapshots = live() - before;
        drop(copy);

        let before = live();
        let copy = graph.clone();
        let graph_bytes = live() - before;
        drop(copy);

        println!(
            "parse {} ({} nodes) | with mounts {} | resolved and recorded {} ({} nodes, {:.1}x the parsed count) | peak {}",
            mb(parsed),
            parsed_nodes,
            mb(mounted),
            mb(resolved),
            resolved_nodes,
            resolved_nodes as f64 / parsed_nodes.max(1) as f64,
            mb(peak)
        );
        println!(
            "peaks above the start: parse {} | mounts {} | resolve {} - {:.1}x what the resolve left",
            mb(peak_parse),
            mb(peak_mounts),
            mb(peak_resolve),
            peak_resolve as f64 / resolved.max(1) as f64
        );
        println!(
            "sizes: node {} B, parameter slot {} B (value {} B), snapshot {} B",
            std::mem::size_of::<OverseerNode>(),
            std::mem::size_of::<(Name, OverseerValue)>(),
            std::mem::size_of::<OverseerValue>(),
            std::mem::size_of::<overseer::types::NodeSourceSnapshot>()
        );
        report_graph(&graph, graph_bytes);
        report_tree(&nodes, tree_without_snapshots);
        report_shape(&nodes);

        // Everything the open left allocated, let go of piece by piece and measured as it goes,
        // while the tree is still held - so the registry's share is only what no tree holds, which
        // is what holding its snapshots weakly would save.
        let (parts_n, parts_est) = overseer::parts::read_parts_held();
        let (mounts_n, mounts_est) = overseer::actions::mounted_held();
        let (bases_n, bases_est) = overseer::bases::parsed_held();
        let mut pieces: Vec<(&str, usize)> = Vec::new();
        let before = live();
        overseer::parts::let_go_of_summary_reads();
        pieces.push(("parts read only for summaries (the server lets go of these)", before - live()));
        let before = live();
        overseer::source_registry::SourceRegistry::reset();
        let registry_only = before - live();
        pieces.push(("snapshots only the source registry holds", registry_only));
        let before = live();
        drop(graph);
        let graph_dropped = before - live();
        pieces.push(("the graph", graph_dropped));
        let before = live();
        drop(nodes);
        let tree_dropped = before - live();
        pieces.push(("the tree, with the snapshots only it holds", tree_dropped));
        let before = live();
        overseer::partsums::forget_in_memory();
        pieces.push(("part summaries", before - live()));
        let left = live() - start;
        pieces.push(("left: parts the window reads, mounts, bases, thread-locals", left));
        println!("where the {} the open left allocated is:", mb(resolved));
        for (what, bytes) in &pieces {
            println!(
                "  {:<62} {:>9} {:>4.0}%",
                what,
                mb(*bytes),
                100.0 * *bytes as f64 / resolved.max(1) as f64
            );
        }
        println!(
            "  caches' own estimates: parts {} in {}, mounts {} in {}, bases {} in {}",
            mb(parts_est),
            parts_n,
            mb(mounts_est),
            mounts_n,
            mb(bases_est),
            bases_n
        );
        // A clone allocates every Vec and String at its length; the tree the resolve built holds
        // what its growth left over as well.
        println!(
            "the tree as resolved holds {} more than a fresh copy of it - the snapshots only it holds, and capacity left over by growth; {} B a node in all, {:.0}x the text",
            mb(tree_dropped.saturating_sub(tree_without_snapshots)),
            tree_dropped / resolved_nodes.max(1),
            tree_dropped as f64 / text.len().max(1) as f64
        );
        println!(
            "estimates: tree {} ({:.0}% of measured), graph {} ({:.0}% of measured); together {}, {:.0}x the {} of text",
            mb(estimate_tree),
            100.0 * estimate_tree as f64 / tree_dropped.max(1) as f64,
            mb(estimate_graph),
            100.0 * estimate_graph as f64 / graph_dropped.max(1) as f64,
            mb(estimate_tree + estimate_graph),
            (estimate_tree + estimate_graph) as f64 / text.len().max(1) as f64,
            mb(text.len())
        );
    });
    open_as_the_server_does(&file, &text);
}

/// The most allocated since the last call, above `start`, and the count started again from now.
fn phase_peak(start: usize) -> usize {
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(start);
    PEAK.store(live(), Ordering::Relaxed);
    peak
}

/// The same document opened the way a request opens it, through `app_api::load_document`, and
/// written as the JSON the page is sent: what the server holds beside the tree it hands back -
/// the cached tree and graph, frames, snapshots - each measured as what goes when it is let go of.
fn open_as_the_server_does(file: &std::path::Path, text: &str) {
    overseer::app_api::forget_baseline();
    overseer::app_api::forget_dependencies();
    overseer::source_registry::SourceRegistry::reset();
    overseer::parts::let_go_of_summary_reads();
    overseer::partsums::forget_in_memory();
    overseer::document_cache::set_budget_override(Some(4096 * 1024 * 1024));
    overseer::docmgr::manager::DocumentManager::with_document_file(Some(file.to_path_buf()), || {
        let _clock = overseer::formula_evaluator::FormulaEvaluator::pin_the_clock();
        let start = live();
        PEAK.store(start, Ordering::Relaxed);
        let nodes = overseer::app_api::load_document(text.to_string()).expect("opens");
        let opened = live() - start;
        let peak_open = phase_peak(start);
        // What a `serde_json::Value` of the whole tree would hold: an answer writes its bytes
        // straight from the nodes, and this is what building the value first would cost it.
        let before = live();
        let value = serde_json::json!({ "nodes": overseer::types::ForThePage(&nodes) });
        let value_held = live() - before;
        drop(value);
        let _ = phase_peak(before);
        let before = live();
        let json = serde_json::to_vec(&overseer::types::ForThePage(&nodes)).expect("encodes");
        let json_held = live() - before;
        let peak_json = phase_peak(before);
        println!(
            "as the server opens it (cache budget lifted): open left {} (peak {}); the page's JSON {} of text, {} allocated, peak {} while written",
            mb(opened),
            mb(peak_open),
            mb(json.len()),
            mb(json_held),
            mb(peak_json)
        );
        println!("  as a JSON value, which no answer builds: {}", mb(value_held));
        let mut pieces: Vec<(&str, usize)> = Vec::new();
        let before = live();
        drop(json);
        pieces.push(("the page's JSON", before - live()));
        let before = live();
        drop(nodes);
        pieces.push(("the tree handed back", before - live()));
        let before = live();
        overseer::app_api::forget_baseline();
        pieces.push(("the tree the document cache keeps", before - live()));
        let before = live();
        overseer::app_api::forget_dependencies();
        pieces.push(("the graph the document cache keeps", before - live()));
        let before = live();
        overseer::formula_evaluator::FormulaEvaluator::let_go_of_stale_frames(true);
        pieces.push(("frames", before - live()));
        let before = live();
        overseer::source_registry::SourceRegistry::reset();
        pieces.push(("the source registry", before - live()));
        let before = live();
        overseer::parts::let_go_of_summary_reads();
        overseer::partsums::forget_in_memory();
        pieces.push(("parts read for summaries, part summaries", before - live()));
        pieces.push(("left: parts the window reads, mounts, bases, thread-locals", live().saturating_sub(start)));
        for (what, bytes) in &pieces {
            println!("  {:<62} {:>9}", what, mb(*bytes));
        }
    });
    overseer::document_cache::set_budget_override(None);
}

#[test]
#[ignore]
fn where_a_worked_out_documents_memory_goes() {
    let Ok(docs) = std::env::var("OVERSEER_TREESIZE_DOC") else {
        println!("OVERSEER_TREESIZE_DOC names no document; nothing measured");
        return;
    };
    for path in docs.split(';').filter(|p| !p.trim().is_empty()) {
        measure(path.trim());
    }
}
