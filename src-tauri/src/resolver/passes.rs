//! The passes that work out every formula of a document, and what is made ready for them: mounts,
//! fields frozen when they are made, and the values of the last working out let go.

use crate::marks;
use crate::formula_evaluator::FormulaEvaluator;
use crate::types::{OverseerNode, OverseerValue};
use super::layout::resolve_layout_parameters;
use super::profile::{profile_enabled, profile_report_formulas, profile_report_moved};
use super::selective::{Targets, evaluate_formulas_for_specific_fields, one_pass_over};

// Initialize default values and validate mount nodes across the document tree
pub(super) fn initialize_and_validate_mount_nodes(nodes: &mut [OverseerNode]) {
    for node in nodes.iter_mut() {
        let node_ptr: *mut OverseerNode = node;
        unsafe {
            initialize_and_validate_mount_nodes_rec(node_ptr);
        }
    }
}

unsafe fn initialize_and_validate_mount_nodes_rec(node_ptr: *mut OverseerNode) {
    use crate::types::OverseerValue;
    let node: &mut OverseerNode = &mut *node_ptr;
    if node.node_type == "mount" {
        // Default: unloaded (do not clobber if already set by actions)
        if !node.parameters.contains_key(marks::MOUNT_STATUS) {
            node.parameters.insert(
                marks::MOUNT_STATUS.to_string(),
                OverseerValue::String("unloaded".to_string()),
            );
        }
        // Validate required 'source' parameter presence
        let has_source = node.parameters.contains_key("source");
        if !has_source {
            node.parameters.insert(
                marks::MOUNT_STATUS.to_string(),
                OverseerValue::String("error".to_string()),
            );
            node.parameters.insert(
                marks::MOUNT_ERROR.to_string(),
                OverseerValue::String("mount: missing required 'source' parameter".to_string()),
            );
        }
        // Default lazy=true if not provided; set as computed shadow so renderers can read via either path
        if !node.parameters.contains_key("lazy") && !node.parameters.contains_key(marks::COMPUTED_LAZY)
        {
            node.parameters
                .insert(marks::COMPUTED_LAZY.to_string(), OverseerValue::Boolean(true));
        }
    }
    for idx in 0..node.children.len() {
        let child_ptr: *mut OverseerNode = &mut node.children[idx] as *mut _;
        initialize_and_validate_mount_nodes_rec(child_ptr);
    }
}

/// A field the creating marked to freeze states the value it would otherwise have shown.
///
/// Called where that value has just been worked out, and from both paths that work one out - the
/// full resolve and the selective one - because either can be the pass that first materialises a
/// new entry, and a rule honoured by only one of them would hold or not hold depending on how
/// the document happened to be opened.
///
/// Once. A field that has been frozen states a value, and a field that states a value is never
/// frozen again, so the marker on the entry can be left where it is: it is internal, so it never
/// reaches the file, and it is gone the next time the document is read.
pub(super) fn freeze_if_it_was_asked_for(node: &mut OverseerNode, asked_where_it_is_new: bool) {
    if !asked_where_it_is_new || FormulaEvaluator::states_a_value(&node.parameters) {
        return;
    }
    let settled = node
        .parameters
        .get(marks::COMPUTED_FALLBACK)
        .or_else(|| node.parameters.get(marks::COMPUTED_DEFAULT))
        .filter(|v| !matches!(v, OverseerValue::String(s) if s == "invalid formula error"))
        .cloned();
    let Some(settled) = settled else { return };
    node.parameters.insert("value".to_string(), settled);
    // Said the way an edit says it, or the serializer treats the value as the template's and
    // leaves it out - which is the fault `silentwrite` was.
    node.parameters.insert(
        marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
        OverseerValue::Boolean(true),
    );
    node.parameters.remove(marks::COMPUTED_VALUE);
    node.set_source_fingerprint(None);
}

/// Freezes, at once, each field under a node just created that asks to be frozen and has its
/// value worked out already - a calendar's day, made by the template and worked out with the
/// rest, which a write is the first to reach. A settle that works out only what the write
/// reached would never come back to those fields. One not worked out yet is left to the mark.
pub fn freeze_what_asks_in(node: &mut OverseerNode) {
    for child in node.children.iter_mut() {
        let asks = matches!(child.parameters.get("freeze"), Some(OverseerValue::Boolean(true)));
        freeze_if_it_was_asked_for(child, asks);
        freeze_what_asks_in(child);
    }
}

/// Whether a field asks to be frozen and sits inside an entry just created - the half of
/// `freeze_if_it_was_asked_for` that reads the document, so it is asked while nothing is written.
pub(super) fn asks_to_freeze_here(node: &OverseerNode, document_root: &[OverseerNode], current_path: &[String]) -> bool {
    matches!(node.parameters.get("freeze"), Some(OverseerValue::Boolean(true)))
        && !FormulaEvaluator::states_a_value(&node.parameters)
        && inside_something_just_created(document_root, current_path)
}

/// Whether this node sits inside an entry that was created a moment ago.
///
/// The creating marks the entry, because that is the only place that knows. By the time a field
/// the template supplies exists at all, the entry has been materialised and the marker is the
/// only remaining trace of how new it is - so the ancestors are what gets asked, rather than the
/// field, which cannot know.
fn inside_something_just_created(document_root: &[OverseerNode], current_path: &[String]) -> bool {
    for depth in (1..current_path.len()).rev() {
        if let Some(above) = resolve_path_vec_to_node(document_root, &current_path[..depth]) {
            if above.parameters.contains_key(marks::FREEZE_PENDING) {
                return true;
            }
        }
    }
    false
}

pub(super) fn resolve_path_vec_to_node<'a>(
    root: &'a [OverseerNode],
    segments: &[String],
) -> Option<&'a OverseerNode> {
    if segments.is_empty() {
        return None;
    }
    let mut current = root.iter().find(|n| n.name == segments[0])?;
    for seg in &segments[1..] {
        current = current.accessible_child(seg)?;
    }
    Some(current)
}

fn collect_all_node_paths(
    nodes: &[OverseerNode],
    prefix: &mut Vec<String>,
    acc: &mut std::collections::HashSet<String>,
) {
    collect_paths_below(nodes, prefix, acc, &mut crate::addressing::Level::default());
}

/// The contexts of a worked-out document worked out again for whoever is asking now, and nothing
/// else: the copies are put in afresh from the declarations and the environment, and their
/// formulas worked out where they stand.
///
/// For a document held as someone else saw it - in another scheme, by another person - whose
/// values outside the copies read nothing of the environment: what differs between the two is
/// then inside the copies alone - see `document_cache`. Recorded nowhere, and counted as no pass:
/// it is no part of whatever the caller was working out.
pub fn see_contexts_as_asked(nodes: &mut Vec<OverseerNode>) {
    crate::dependencies::unrecorded(|| {
        crate::contexts::resolve_contexts(nodes);
        // As `resolve_structure` does after the contexts, so that a copy is laid out as one
        // worked out with the rest of the document is.
        resolve_layout_parameters(nodes, None);
        let mut paths = std::collections::HashSet::new();
        collect_copy_paths(nodes, &mut Vec::new(), &mut paths, &mut crate::addressing::Level::default(), false);
        if !paths.is_empty() {
            let passes = PASSES_TAKEN.with(|p| p.get());
            evaluate_formulas_for_specific_fields(nodes, &paths);
            PASSES_TAKEN.with(|p| p.set(passes));
        }
    })
}

/// The paths of every node inside a context's copy, named as `collect_paths_below` names them.
fn collect_copy_paths(
    nodes: &[OverseerNode],
    prefix: &mut Vec<String>,
    acc: &mut std::collections::HashSet<String>,
    level: &mut crate::addressing::Level,
    inside: bool,
) {
    for n in nodes {
        if crate::addressing::is_wrapper(n) {
            collect_copy_paths(&n.children, prefix, acc, level, inside);
            continue;
        }
        let here = inside || crate::contexts::is_copy(n);
        prefix.push(level.segment(&n.name));
        if here {
            acc.insert(prefix.join("/"));
        }
        collect_copy_paths(&n.children, prefix, acc, &mut crate::addressing::Level::default(), here);
        prefix.pop();
    }
}

pub(super) fn collect_paths_below(
    nodes: &[OverseerNode],
    prefix: &mut Vec<String>,
    acc: &mut std::collections::HashSet<String>,
    level: &mut crate::addressing::Level,
) {
    for n in nodes {
        if crate::addressing::is_wrapper(n) {
            collect_paths_below(&n.children, prefix, acc, level);
            continue;
        }
        prefix.push(level.segment(&n.name));
        acc.insert(prefix.join("/"));
        collect_paths_below(&n.children, prefix, acc, &mut crate::addressing::Level::default());
        prefix.pop();
    }
}

/// How many passes over its formulas the last resolve on this thread took - over the whole
/// document, or over what an edit reached. A second one used to be the rule rather than the
/// exception, and what a document costs to open is mostly this times its size, so it is worth
/// being able to pin.
pub fn passes_taken() -> usize {
    PASSES_TAKEN.with(|p| p.get())
}

thread_local! {
    pub(super) static WORKED_OUT_WHOLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

thread_local! {
    pub(super) static TEMPLATE_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many template passes the last resolve on this thread took. One is enough for any document
/// whose templates are all found, and a second used to run every time - see
/// `resolve_templates_multipass`.
pub fn template_passes_taken() -> usize {
    TEMPLATE_PASSES.with(|p| p.get())
}

/// How many times this thread has worked a document out whole. A change that should have been
/// followed through the graph and was worked out whole anyway gives the same answer, only slower -
/// so the answer cannot tell the two apart, and this can.
pub fn times_worked_out_whole() -> usize {
    WORKED_OUT_WHOLE.with(|n| n.get())
}

thread_local! {
    static WHOLE_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times this thread has copied or walked a whole document to find out something a
/// press could have found from what it touched: a copy kept in case a press is run again, the
/// measures the document cache takes of a tree, the files its mounts were read from. Each was a
/// few tens of milliseconds on a large tracker, paid by every press, and gave the same answers as
/// not paying it - so only a count can tell.
pub fn whole_walks() -> usize {
    WHOLE_WALKS.with(|n| n.get())
}

pub(crate) fn note_whole_walk() {
    WHOLE_WALKS.with(|n| n.set(n.get() + 1));
}

thread_local! {
    pub(super) static PASSES_TAKEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The nodes that read something in doubt while the last pass worked them out - see
    /// `FormulaEvaluator::doubts`. Everything else that pass stored is final.
    pub(super) static DOUBTED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// The same, only for these nodes - named as the resolver names them, a wrapper by its container.
pub(super) fn forget_worked_out_values_at(
    nodes: &mut [OverseerNode],
    targets: &std::collections::HashSet<String>,
) {
    // Only along the targets' paths: nothing below a node whose path begins no target is one. A
    // wrapper has its parent's path and is counted on its parent's `Level`, so it is always gone
    // into - its parent's path begins a target, or the parent would not have been.
    fn walk(
        nodes: &mut [OverseerNode],
        trail: &mut Vec<String>,
        level: &mut crate::addressing::Level,
        targets: &std::collections::HashSet<String>,
        ordered: &Targets,
    ) {
        for node in nodes.iter_mut() {
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                trail.push(level.segment(&node.name));
            }
            let path = trail.join("/");
            if targets.contains(&path) {
                forget_unless_kept(node, trail);
            }
            if wrapper {
                walk(&mut node.children, trail, level, targets, ordered);
            } else {
                if ordered.begins_one(&path) {
                    walk(&mut node.children, trail, &mut crate::addressing::Level::default(), targets, ordered);
                }
                trail.pop();
            }
        }
    }
    let ordered = Targets::new(targets);
    walk(nodes, &mut Vec::new(), &mut crate::addressing::Level::default(), targets, &ordered);
}

/// Take away every value a resolve worked out, so the next one starts from what is written - but
/// for what the host keeps of its mounts, see `KEPT`.
fn forget_worked_out_values(nodes: &mut [OverseerNode]) {
    fn everywhere(nodes: &mut [OverseerNode]) {
        for node in nodes.iter_mut() {
            node.parameters.retain(|key, _| !key.starts_with(marks::COMPUTED_PREFIX));
            everywhere(&mut node.children);
        }
    }
    // Named as a pass names them, only where there is something kept.
    fn walk(nodes: &mut [OverseerNode], trail: &mut Vec<String>, level: &mut crate::addressing::Level) {
        for node in nodes.iter_mut() {
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                trail.push(level.segment(&node.name));
            }
            forget_unless_kept(node, trail);
            if wrapper {
                walk(&mut node.children, trail, level);
            } else {
                walk(&mut node.children, trail, &mut crate::addressing::Level::default());
                trail.pop();
            }
        }
    }
    if KEPT.with(|kept| kept.borrow().is_empty()) {
        everywhere(nodes);
    } else {
        walk(nodes, &mut Vec::new(), &mut crate::addressing::Level::default());
    }
}

thread_local! {
    /// What a host keeps, while its formulas are worked out, of the values its mounts brought in as
    /// their files worked them out: neither taken away before a pass nor worked out again in it -
    /// see `formula_evaluator::KeptMount`.
    static KEPT: std::cell::RefCell<Vec<crate::formula_evaluator::KeptMount>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Whether to keep them at all - see `keep_mounted_values`.
    static KEEPING: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// How many times a pass on this thread has kept a node's values rather than work them out.
    pub(super) static KEPT_NODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a pass on this thread has taken a mounted node's values as its file worked them
/// out, rather than work them out again - an answer that is the same either way, so only a count
/// can tell. See `KEPT`.
pub fn mounted_nodes_kept() -> usize {
    KEPT_NODES.with(|n| n.get())
}

/// Whether a host keeps the values its mounts brought in that its contexts cannot change - on
/// unless a test turns it off, to see that the answer is the same either way.
pub fn keep_mounted_values(keep: bool) {
    KEEPING.set(keep);
}

/// Has `KEPT` say what `nodes` keeps for as long as it is held, and what it said before afterwards:
/// a mounted file is worked out in the middle of its host's resolve.
pub(super) struct Keeping(Vec<crate::formula_evaluator::KeptMount>);

impl Keeping {
    pub(super) fn of(nodes: &[OverseerNode]) -> Keeping {
        let kept = if KEEPING.get() { FormulaEvaluator::mounted_values_kept(nodes) } else { Vec::new() };
        Keeping(KEPT.with(|held| std::mem::replace(&mut *held.borrow_mut(), kept)))
    }
}

impl Drop for Keeping {
    fn drop(&mut self) {
        let outer = std::mem::take(&mut self.0);
        KEPT.with(|held| *held.borrow_mut() = outer);
    }
}

/// Whether the node at `path` is one whose values the host keeps - see `KEPT`.
pub(super) fn is_kept(path: &[String], node: &OverseerNode) -> bool {
    KEPT.with(|kept| {
        let kept = kept.borrow();
        !kept.is_empty() && kept.iter().any(|mount| mount.keeps(path, node))
    })
}

/// Take away what a resolve worked out on this node - or, for a node whose values are kept, all of
/// it but those values, so it stands as a node worked out in the host would.
fn forget_unless_kept(node: &mut OverseerNode, path: &[String]) {
    if !is_kept(path, node) {
        node.parameters.retain(|key, _| !key.starts_with(marks::COMPUTED_PREFIX));
        return;
    }
    let mut values: Vec<String> = node
        .parameters
        .iter()
        .filter_map(|(key, value)| match value {
            OverseerValue::Formula(_) if &**key == "value" => Some(marks::COMPUTED_VALUE.to_string()),
            OverseerValue::Formula(_) => Some(marks::computed_of(&**key)),
            _ => None,
        })
        .collect();
    if matches!(node.parameters.get("link"), Some(OverseerValue::String(link)) if link.contains("$(")) {
        values.push(marks::COMPUTED_LINK.to_string());
    }
    node.parameters.retain(|key, _| !key.starts_with(marks::COMPUTED_PREFIX) || values.iter().any(|v| v == &**key));
}

pub(super) fn evaluate_formulas_in_document_multi_pass(nodes: &mut Vec<OverseerNode>) {
    debug_resolver!("[RESOLVER] Starting multi-pass formula evaluation");
    // Build a path set of all node paths so selective evaluator effectively treats entire tree as target
    let mut all_paths: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut pref: Vec<String> = Vec::new();
    collect_all_node_paths(nodes, &mut pref, &mut all_paths);
    // Re-run until nothing changes.
    //
    // This was four, and it was a budget rather than a limit: the food tracker was still changing
    // values on the fourth pass, so what it showed was a snapshot of an unfinished computation
    // and depended on how many times the document happened to be resolved - which differed
    // between the two entry points. Raising it did not help until the two reasons a document
    // could never settle were fixed: a fallback computed for a field that states a value, and a
    // failed fallback reading as Null where a failed formula reads as an error. Both are below,
    // and both had to go before this number could
    // reach an answer at all. It settles on its sixth pass now, so this is a guard against a
    // formula that genuinely never stops moving rather than a budget the document has to fit in.
    const MAX_PASSES: usize = 12;
    let mut pass = 0usize;
    let mut progress = true;
    // Set OVERSEER_PROFILE=1 to see where an interaction's time goes: how many passes ran,
    // and what each cost. This is the hot path - it runs on every edit - so guessing at its
    // shape from wall-clock totals has proven unreliable.
    let profiling = profile_enabled();
    let started = std::time::Instant::now();

    // Worked out afresh, as an opened document is. What an earlier resolve left behind may be
    // stale - this runs again after a press has changed the document - and a read that takes a
    // stale answer is exactly what makes a further pass necessary. With nothing left behind,
    // every read in the first pass works out what it needs where it lives, and the first pass is
    // the last - see `FormulaEvaluator::doubts`.
    let _keeping = Keeping::of(nodes);
    forget_worked_out_values(nodes);

    while pass < MAX_PASSES && progress {
        pass += 1;
        progress = false;
        let doubts_before = FormulaEvaluator::doubts();
        DOUBTED.with(|d| d.borrow_mut().clear());
        let pass_started = std::time::Instant::now();
        if one_pass_over(nodes, &all_paths) {
            progress = true;
        }
        if profiling {
            eprintln!(
                "[PROFILE] pass {} took {:.1} ms progress={} paths={}",
                pass,
                pass_started.elapsed().as_secs_f64() * 1000.0,
                progress,
                all_paths.len()
            );
            profile_report_moved(pass);
        }
        // Settled, unless something in it read what the pass may not have stored. A second pass
        // would read every answer this one stored and store the same answers again.
        let doubted = FormulaEvaluator::doubts() - doubts_before;
        if profiling {
            eprintln!("[PROFILE]   {} read(s) in doubt", doubted);
            let mut said: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
            for what in FormulaEvaluator::take_doubts_said() {
                *said.entry(what).or_insert(0) += 1;
            }
            let mut rows: Vec<(String, usize)> = said.into_iter().collect();
            rows.sort_by_key(|row| std::cmp::Reverse(row.1));
            for (what, n) in rows.iter().take(8) {
                eprintln!("[PROFILE]     {} x{}", what, n);
            }
        }
        if pass == 1 && doubted == 0 {
            progress = false;
        }
        // Some did, and only they can be wrong: a doubt is charged to the node being worked out
        // when it happened, and nothing worked out with a doubt is remembered for another reader
        // to take. So those nodes are worked out again from what the pass stored, and if none of
        // them moves the document is settled - without the pass over all of it that used to be
        // the only way to find out. If one does, the passes go on as they always have.
        if pass == 1 && doubted > 0 {
            let doubted_nodes = DOUBTED.with(|d| std::mem::take(&mut *d.borrow_mut()));
            let confirm_started = std::time::Instant::now();
            let moved = one_pass_over(nodes, &doubted_nodes);
            if profiling {
                eprintln!(
                    "[PROFILE]   {} node(s) in doubt worked out again in {:.1} ms, moved={}",
                    doubted_nodes.len(),
                    confirm_started.elapsed().as_secs_f64() * 1000.0,
                    moved
                );
                profile_report_moved(2);
            }
            progress = moved;
        }
        debug_resolver!(
            "[RESOLVER] Multi-pass formula evaluation pass {} progress={} ({} total paths)",
            pass,
            progress,
            all_paths.len()
        );
    }
    PASSES_TAKEN.with(|p| p.set(pass));
    if profiling {
        eprintln!(
            "[PROFILE] {} pass(es) in {:.1} ms total",
            pass,
            started.elapsed().as_secs_f64() * 1000.0
        );
        // What the passes actually spent their time on. Recorded per formula all along, and
        // until now discarded at the end of the run - which left the profile saying that the
        // evaluator was slow without saying which formula was.
        profile_report_formulas("formulas");
    }
    debug_resolver!(
        "[RESOLVER] Multi-pass formula evaluation completed in {} pass(es)",
        pass
    );
}
