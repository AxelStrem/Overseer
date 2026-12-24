//! Working out again only what a change reached, in place of the whole document.

use crate::marks;
use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator, Pass, Reads};
use crate::types::{OverseerNode, OverseerValue};
use super::resolve_document;
use super::calendar::{
    calendars_again, calendars_moved, drawn_by_style, CALENDARS_WHOLE, CALENDAR_READERS,
};
use super::charts::compute_chart_series;
use super::layout::lay_out_within;
use super::passes::{
    Keeping, asks_to_freeze_here, forget_worked_out_values_at, freeze_if_it_was_asked_for, is_kept,
    DOUBTED, KEPT_NODES, PASSES_TAKEN,
};
use super::profile::{
    profile_enabled, profile_note_moved, profile_record_formula, profile_report_formulas,
};
use super::reach::{
    FormulaPair, Guess, Guessing, Holding, Reaching, guess_for, guess_key, holding, plain_key,
    reach_links, reading_as, reads_reach, worked_out_link,
};
use super::sort_keys::refresh_sort_keys_holding;
use super::vocabularies::{name_mounted_vocabularies, name_unread_entries_touched};
use super::windows::not_worked_out;

/// Whether a change landed inside something copies are made from: a template an instance or a
/// list names, or an entry of a list that something stacks - `<Card, Things/[small]>`.
///
/// A copy is no reader of what it was made from, so the dependency graph does not lead from the
/// change to it, and a document already worked out has its copies made: working it out again
/// leaves them as they are. Such a change is read from the document's text instead - see
/// `app_api::read_again_from_its_text`.
///
/// Asked by name, of every step of each address the change names: a template is found by its name
/// wherever it is, and an entry by its list's name and its key. So a node that only shares a
/// template's name answers yes as well, which costs a slower settle and is never wrong. What is
/// made from another file's template is not asked about: no change to this document reaches it.
pub fn lands_in_what_copies_are_made_from(nodes: &[OverseerNode], changed: &crate::actions::Changed) -> bool {
    use std::collections::{HashMap, HashSet};
    // A field given back to its template takes a copy of it, and the text is what makes one.
    if changed.read_again {
        return true;
    }
    let mut reached = changed.moved();
    for shape in changed.every_shape() {
        match shape {
            crate::actions::Shape::Added { list, entry } | crate::actions::Shape::Removed { list, entry } => {
                reached.push(format!("{}/{}", list, entry))
            }
        }
    }
    if reached.is_empty() {
        return false;
    }
    fn gather<'a>(nodes: &'a [OverseerNode], written: &mut HashSet<&'a str>) {
        for node in nodes {
            for (name, value) in node.parameters.iter() {
                match value {
                    OverseerValue::Template(reference) => {
                        written.insert(reference.as_str());
                    }
                    OverseerValue::String(reference)
                        if name == crate::bases::STACKED || name == marks::TEMPLATE_ORIGIN =>
                    {
                        written.insert(reference.as_str());
                    }
                    _ => {}
                }
            }
            gather(&node.children, written);
        }
    }
    // A context's declaration is copied into the container that declares it, and what is inside
    // reads the copy: a write to `plain/theme/accent` left `plain/tint` as it was.
    let through_a_declaration = |address: &String| {
        let steps: Vec<&str> = address.split('/').filter(|step| !step.is_empty()).collect();
        (1..steps.len()).any(|reach| {
            crate::addressing::node_at_path(nodes, &steps[..reach].join("/"))
                .is_some_and(crate::contexts::is_declaration)
        })
    };
    if reached.iter().any(through_a_declaration) {
        return true;
    }
    let mut written = HashSet::new();
    gather(nodes, &mut written);
    let mut templates: HashSet<String> = HashSet::new();
    let mut entries: HashMap<String, HashSet<String>> = HashMap::new();
    for one in written.into_iter().flat_map(crate::bases::references) {
        let found = crate::bases::reference(&one);
        if found.file.is_some() || found.name.is_empty() {
            continue;
        }
        match found.entry {
            Some(key) => {
                entries.entry(found.name).or_default().insert(key);
            }
            None => {
                templates.insert(found.name);
            }
        }
    }
    if templates.is_empty() && entries.is_empty() {
        return false;
    }
    // A step as a report writes it, `name#2` for the second of a name, read as the name.
    let plain = |step: &str| step.split('#').next().unwrap_or(step).to_string();
    // Whether the entry a change went into is one a stack names. A report names an entry as the
    // tree does, `Thing__2`, and a stack by its key, so the key is read off the entry. One that
    // is gone, or whose key is what changed, may be one a stack named until now.
    let stacked_from = |list_at: &str, entry: &str, rest: &[&str], keys: &HashSet<String>| -> bool {
        let Some(list) = crate::addressing::node_at_path(nodes, list_at) else { return true };
        let Some(OverseerValue::String(key)) = list.parameters.get("key") else { return true };
        if rest.first().is_some_and(|field| plain(field) == *key) {
            return true;
        }
        fn field<'a>(node: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
            node.children.iter().find_map(|child| {
                if child.name == name {
                    Some(child)
                } else if crate::addressing::is_wrapper(child) {
                    field(child, name)
                } else {
                    None
                }
            })
        }
        let said = crate::addressing::node_at_path(nodes, &format!("{}/{}", list_at, entry))
            .and_then(|entry| field(entry, key))
            .and_then(|field| field.parameters.get(marks::COMPUTED_VALUE).or_else(|| field.parameters.get("value")))
            .and_then(plain_key);
        match said {
            Some(said) => keys.contains(&said),
            None => true,
        }
    };
    reached.iter().any(|address| {
        let steps: Vec<&str> = address.split('/').filter(|step| !step.is_empty()).collect();
        steps.iter().enumerate().any(|(at, step)| {
            if templates.contains(*step) || templates.contains(&plain(step)) {
                return true;
            }
            let Some(keys) = entries.get(*step).or_else(|| entries.get(&plain(step))) else { return false };
            match steps.get(at + 1) {
                Some(entry) => stacked_from(&steps[..=at].join("/"), entry, &steps[at + 2..], keys),
                None => false,
            }
        })
    })
}

/// Work out what a change of shape reaches, and nothing else - the targets the graph named, and
/// every node of an entry just made.
///
/// The rest of what a whole resolve does is left out because it has nothing to do: an entry is
/// made from a template that was instantiated with the document, so there are no templates left to
/// copy, and a list that shows only some of its entries has had its window decided again already -
/// see `window_again`.
/// Layout is what an entry just made, or just brought into view, still lacks from its place in the
/// document: `roots` are where those are, and only they are laid out. Nothing a change does moves
/// the layout of anything else - no action writes a `layout`, and one is never a formula - and
/// laying out the whole of a large tracker was over 20 ms of every press, twice for a press whose
/// value is settled before its `on change`.
pub fn resolve_after_a_change_of_shape(
    nodes: &mut Vec<OverseerNode>,
    targets: &std::collections::HashSet<String>,
    roots: &[Vec<usize>],
) {
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    let profiling = profile_enabled();
    let t = std::time::Instant::now();
    for root in roots {
        lay_out_within(nodes, root);
    }
    if profiling && !roots.is_empty() {
        eprintln!("[PHASE]   layout {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    resolve_specific_fields(nodes, targets);
}

/// Selective resolution that only processes specific field paths
pub fn resolve_specific_fields(
    nodes: &mut Vec<OverseerNode>,
    field_paths: &std::collections::HashSet<String>,
) {
    // One reading of the clock for all of it - see `FormulaEvaluator::pin_the_clock`.
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    debug_resolver!(
        "🎯 Selective resolution for {} fields: {:?}",
        field_paths.len(),
        field_paths
    );

    // For selective updates, we only need to:
    // 1. Re-evaluate formulas for the specific fields
    // 2. Re-compute charts that depend on those fields
    // 3. Skip template resolution and layout (those don't change)

    // A calendar whose range the write moved holds other days now. Made again first, where a
    // caller lent what reads what, so that what reads the days shown reads the new ones - see
    // `calendars_again`. Otherwise it is found below, and the document worked out whole.
    //
    // The days the last working out reached past the range are held again, as a working out holds
    // them, and the guess is checked the same way: each day only it kept worked out is to be read
    // from outside, or the document is worked out whole - see `Guessing`.
    let mut with_the_calendars: Option<std::collections::HashSet<String>> = None;
    let mut guessed: Option<(Guessing, Holding, Guess)> = None;
    let following =
        CALENDAR_READERS.with(|r| r.borrow().is_some()) && !CALENDARS_WHOLE.with(std::cell::Cell::get);
    if following && calendars_moved(nodes) {
        let guess = guess_for(&guess_key(nodes));
        let guessing = Guessing::start();
        let held = holding(guess.clone());
        match calendars_again(nodes, &guess) {
            Some(more) => {
                let mut all = field_paths.clone();
                all.extend(more);
                with_the_calendars = Some(all);
                guessed = Some((guessing, held, guess));
            }
            None => {
                drop(held);
                drop(guessing);
                if profile_enabled() {
                    eprintln!("[PHASE]   calendars could not be made again in place: worked out whole");
                }
                resolve_document(nodes);
                return;
            }
        }
    }
    let field_paths = with_the_calendars.as_ref().unwrap_or(field_paths);

    // Only evaluate formulas for the specific field paths
    let reaching = Reaching::start();
    reads_reach(|| evaluate_formulas_for_specific_fields(nodes, field_paths));

    // Charts outright, here and nowhere after: a series hangs on a plot child while the reads are
    // recorded against the chart, so what the graph names never says which charts a change
    // reaches. Inside `reads_reach`, so a series reaching past a window is caught as a formula's
    // reach is. Each caller used to work them all out again after this, ~150 ms a step of
    // tracker_v2's calendar spent twice.
    let charts_started = std::time::Instant::now();
    reads_reach(|| compute_chart_series(nodes));
    name_mounted_vocabularies(nodes);
    if profile_enabled() {
        eprintln!("[PHASE]   selective charts {:.1} ms", charts_started.elapsed().as_secs_f64() * 1000.0);
    }
    reads_reach(|| reach_links(nodes));

    // A change can make a formula reach past a window where it did not before - a lookup of
    // another day. The entry it reached has never been worked out, and nothing short of working
    // the document out again with it held will do - see `resolve_document`.
    let reached = reaching.take_new();
    let guess_held = guessed.as_ref().is_none_or(|(guessing, _, guess)| guessing.held(guess));
    drop(guessed);
    if !reached.is_empty() {
        if profile_enabled() {
            let said: Vec<String> = reached.iter().take(8).map(|(list, entry)| format!("{}/{}", list, entry)).collect();
            eprintln!("[PHASE]   selective reached {} past a window, worked out whole: {}", reached.len(), said.join(", "));
        }
        let _held = holding(reached);
        resolve_document(nodes);
        return;
    }
    if !guess_held {
        if profile_enabled() {
            eprintln!("[PHASE]   calendars made again held days nothing reads now: worked out whole");
        }
        resolve_document(nodes);
        return;
    }
    // A calendar whose range the write moved holds other days now - see `calendars_moved`.
    if calendars_moved(nodes) {
        if profile_enabled() {
            eprintln!("[PHASE]   selective moved a calendar's range, worked out whole");
        }
        resolve_document(nodes);
        return;
    }

    // And the order of any sorted list holding what moved - see `refresh_sort_keys_holding`.
    refresh_sort_keys_holding(nodes, field_paths);

    // And what a vocabulary reads of the entries a list holding what moved does not draw.
    let t = std::time::Instant::now();
    name_unread_entries_touched(nodes, field_paths);
    if profile_enabled() {
        eprintln!("[PHASE]   selective vocabularies {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    debug_resolver!("✅ Selective resolution completed");
}

/// Selective formula evaluation that only processes specific field paths
pub(super) fn evaluate_formulas_for_specific_fields(
    nodes: &mut Vec<OverseerNode>,
    field_paths: &std::collections::HashSet<String>,
) {
    debug_resolver!(
        "[RESOLVER] Starting selective formula evaluation for {} fields (multi-pass)",
        field_paths.len()
    );
    debug_resolver!("[RESOLVER] Field paths target set: {:?}", field_paths);
    // Passes, because one used to read what the others had stored before the change, and a
    // chain moved one link a pass: a meal's grams, its calories, the day's totals, the day's
    // figures per 100 g, their points, the score - and the cap below stopped it at the fourth,
    // so a day's grade stayed what it was before the edit until the document was opened again.
    //
    // So what the change reaches is worked out afresh, as an open is: its stored answers are
    // taken away first, a read of any of them works it out where it lives, and the first pass
    // is the last unless something read in it is in doubt - see `FormulaEvaluator::doubts`.
    // What the change does not reach keeps its answers, which is what makes this selective.
    let _keeping = Keeping::of(nodes);
    forget_worked_out_values_at(nodes, field_paths);
    const MAX_PASSES: usize = 4;
    let selective_started = std::time::Instant::now();
    let mut pass = 0usize;
    let mut progress = true;
    while pass < MAX_PASSES && progress {
        pass += 1;
        progress = false;
        debug_resolver!("[RESOLVER] Selective pass {}", pass);
        let doubts_before = FormulaEvaluator::doubts();
        DOUBTED.with(|d| d.borrow_mut().clear());
        if one_pass_over(nodes, field_paths) {
            progress = true;
        }
        if pass == 1 && FormulaEvaluator::doubts() == doubts_before {
            progress = false;
        }
        // Only the nodes that read something in doubt can be wrong, as in the whole working out:
        // they are worked out again from what the pass stored, and the passes over every target go
        // on only if one of them moves. A second pass over all of them, for a few dozen reads in
        // doubt that moved nothing, was half of what working out a step of tracker_v2's calendar
        // spent here.
        if pass == 1 && progress {
            let doubted = DOUBTED.with(|d| std::mem::take(&mut *d.borrow_mut()));
            let confirm_started = std::time::Instant::now();
            progress = one_pass_over(nodes, &doubted);
            if profile_enabled() {
                eprintln!(
                    "[PROFILE]   selective: {} node(s) in doubt worked out again in {:.1} ms, moved={}",
                    doubted.len(),
                    confirm_started.elapsed().as_secs_f64() * 1000.0,
                    progress
                );
            }
        }
        if !progress {
            debug_resolver!("[RESOLVER] No changes in pass {}, stopping", pass);
        }
    }
    debug_resolver!(
        "[RESOLVER] Selective formula evaluation completed in {} pass(es)",
        pass
    );
    PASSES_TAKEN.with(|p| p.set(pass));
    if profile_enabled() {
        eprintln!(
            "[PROFILE] selective: {} pass(es) over {} target(s) in {:.1} ms",
            pass,
            field_paths.len(),
            selective_started.elapsed().as_secs_f64() * 1000.0
        );
        // Which formulas that was - as the whole resolve says, now that most of what is worked
        // out is worked out here.
        profile_report_formulas("selective formulas");
    }
}

/// The paths a pass works out, ordered so that whether any of them begins with a path is one
/// lookup rather than a look at each.
pub(super) struct Targets<'a> {
    ordered: std::collections::BTreeSet<&'a str>,
}

impl<'a> Targets<'a> {
    pub(super) fn new(paths: &'a std::collections::HashSet<String>) -> Self {
        Targets { ordered: paths.iter().map(String::as_str).collect() }
    }

    /// Whether some target is `path` or begins with it. Every string that begins with `path`
    /// sorts at or after it and before anything that does not, so the first target from `path`
    /// on is the one to ask.
    pub(super) fn begins_one(&self, path: &str) -> bool {
        self.ordered.range(path..).next().is_some_and(|t| t.starts_with(path))
    }
}

thread_local! {
    static SELECTIVE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many nodes the passes on this thread have visited, worked out or not, since it began. A
/// selective pass visits the nodes on its targets' paths; one that visited the whole document to
/// find them gave the same answer, only slower, and this is how a test tells the two apart.
pub fn selective_visits() -> usize {
    SELECTIVE_VISITS.with(|n| n.get())
}

/// One pass over the document, working out the formulas of `targets` and of what lies above them.
/// True when anything came out different from what was stored.
///
/// Over the document itself, not a copy - see `recursively_evaluate_node_formulas_selective`. The
/// pass's memo is kept for its duration, and a list's entries can be found where they are, to be
/// worked out when read - see `FormulaEvaluator::value_of_node`. Every pointer into the document
/// is taken from one, so the references made from them while a node is worked out and the writes
/// made between are to the same document by the same route.
pub(super) fn one_pass_over(nodes: &mut Vec<OverseerNode>, targets: &std::collections::HashSet<String>) -> bool {
    let targets = Targets::new(targets);
    let root: *mut [OverseerNode] = nodes.as_mut_slice();
    let mut moved = false;
    // SAFETY: the caller's document, which nothing has begun to write yet.
    let pass = Pass::over(unsafe { &*root });
    unsafe {
        let first = root as *mut OverseerNode;
        let mut top = crate::addressing::Level::default();
        for i in 0..root.len() {
            let node_ptr = first.add(i);
            let (mut current_path, mut fresh) = crate::addressing::top_step(&*node_ptr, &mut top);
            let level = if crate::addressing::is_wrapper(&*node_ptr) { &mut top } else { &mut fresh };
            if recursively_evaluate_node_formulas_selective(
                node_ptr,
                std::ptr::null(),
                &mut current_path,
                root as *const [OverseerNode],
                &pass,
                &targets,
                level,
            ) {
                moved = true;
            }
        }
    }
    moved
}

/// Work out the formulas of the nodes named in `field_paths`, and of every node above one, from
/// here down.
///
/// Reads come from the document being written - `document_root` is it, not a copy. A pass used to
/// copy the whole document first so that what it read could not move under it, which was a third
/// of what an edit's working out cost on the heavy documents; since reads work out on demand what
/// they need, what they find already stored in the document is the same answer. So the document is
/// held as a pointer, and a reference is made from it only while a node's formulas are worked out,
/// when nothing is written: what they come to is written afterwards, once every reference into the
/// document is gone.
unsafe fn recursively_evaluate_node_formulas_selective(
    node_ptr: *mut OverseerNode,
    _parent_ptr: *const OverseerNode,
    current_path: &mut Vec<String>,
    document_root: *const [OverseerNode],
    pass: &Pass,
    field_paths: &Targets,
    // Numbers this node's children in the path - its parent's, when this is a wrapper.
    level: &mut crate::addressing::Level,
) -> bool {
    SELECTIVE_VISITS.with(|n| n.set(n.get() + 1));
    // Track whether any _computed_* param mutated in this subtree so caller can record progress
    let mut subtree_changed = false;
    {
        let node: &OverseerNode = &*node_ptr;
        // Out of view, so not worked out. Nothing under it either - see `apply_list_windows`.
        if not_worked_out(node) {
            return false;
        }
        // A context as written is worked out in its copies, where it is used - see `contexts`.
        if crate::contexts::is_declaration(node) {
            return false;
        }
        // Skip evaluating formulas for nodes inside action handler blocks
        if let Some(p) = _parent_ptr.as_ref() {
            if p.node_type == "on" {
                return false; // Skip action handler blocks entirely
            }
        }
    }

    // Worked out when its path, as it is or with its empty steps left out, is a target or begins
    // one - the target and everything above it, nothing below.
    let current_path_str = current_path.join("/");
    // What its formulas read, they read from here - see `read_from_inside`.
    let _reader = reading_as(|| current_path_str.clone());
    let normalized_no_empty: String = if current_path.iter().any(|s| s.is_empty()) {
        current_path
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("/")
    } else {
        current_path_str.clone()
    };
    let should_evaluate_this_node = field_paths.begins_one(&current_path_str)
        || (!normalized_no_empty.is_empty() && field_paths.begins_one(&normalized_no_empty));
    // Nor anything under it, then: a path below begins with this one, so it begins no target
    // either - and with its empty steps left out it still begins with this one's, unless that is
    // empty. Nor does a skipped child leave the numbering of same-named nodes wrong: what this
    // node's children are counted on is a fresh `Level`, and a wrapper - counted on its parent's -
    // has its parent's path, so it is only reached when its parent was gone into as well. Going on
    // into every node regardless was a walk of the whole document for every edit, to reach a few.
    if !should_evaluate_this_node && !normalized_no_empty.is_empty() {
        return false;
    }
    if should_evaluate_this_node {
        debug_resolver!(
            "[RESOLVER] selective match path='{}' normalized='{}'",
            current_path_str,
            normalized_no_empty
        );
    }

    // A node a mount brought in whose values the host keeps as its file worked them out - see
    // `KEPT`. What is under it is worked out or kept on its own account.
    let kept = should_evaluate_this_node && is_kept(current_path, &*node_ptr);
    if kept {
        KEPT_NODES.with(|n| n.set(n.get() + 1));
    }
    if should_evaluate_this_node && !kept {
        debug_resolver!(
            "🔄 Selectively evaluating formulas for node at path: {}",
            current_path_str
        );
        let doubts_before = FormulaEvaluator::doubts();

        // Same formula evaluation logic as the main function
        // Not the `_template_*` ones: those are the serializer's note of what the template said,
        // kept so it can tell an entry's own value from one it inherited, and nothing reads them
        // worked out. Worked out anyway they were a value and a formula per field of every entry -
        // 3,700 of each on the food tracker - stored as `_computed__template_*` for no one.
        // Nor a lambda - a list's `parts` or `sort-by` - which is applied to each entry where it
        // is used, and worked out alone is only an error stored on the list.
        // Nor a plot's `source`, which the chart's series work out - see
        // `recursively_compute_chart_series`. Worked out here as a value, a source over a list
        // with parts reached past what the list holds, and had it read whole for nothing.
        let plot = (*node_ptr).node_type == "plot";
        let formula_pairs: Vec<(crate::types::Name, std::sync::Arc<str>)> = (*node_ptr)
            .parameters
            .iter()
            .filter_map(|(k, v)| match v {
                OverseerValue::Formula(s)
                    if !(marks::is_template_key(k) || s.trim_start().starts_with('|') || (plot && k == "source")) =>
                {
                    Some((k.clone(), s.clone()))
                }
                _ => None,
            })
            .collect();

        // Once each, in the order a node's formulas read one another: the fallbacks, then the
        // value, then everything else. A `hidden` or a colour reads the value of the field it is
        // on more than it reads anything, and a read takes whatever is stored - so each stage is
        // written before the next is worked out, and what the next one finds is this pass's.
        //
        // This was every formula twice: the whole set worked out, written, and worked out again,
        // so that the second time a `hidden` reading its own field found the new value rather
        // than the last one. Twice the cost of every pass for the few formulas that read their
        // own node - on tasks.os, half of what marking a task done spent on formulas.
        let (value_pair, other_pairs): (Vec<FormulaPair>, Vec<FormulaPair>) =
            formula_pairs.into_iter().partition(|(k, _)| k == "value");
        let mut freeze = false;
        for stage in 0..3 {
            let pairs: &[FormulaPair] = match stage {
                1 => &value_pair,
                2 => &other_pairs,
                _ => &[],
            };
            // Worked out while nothing is written - see above.
            let (computed_params, asks) = {
                let node: &OverseerNode = &*node_ptr;
                let document: &[OverseerNode] = &*document_root;
                let context = EvaluationContext::of_node(
                    node,
                    _parent_ptr.as_ref(),
                    current_path.to_vec(),
                    document,
                    Reads::of(pass, document),
                );
                let mut computed_params: Vec<(String, OverseerValue)> = Vec::new();
                // Compute fallback first (parity with full evaluator) so dependents can read
                // _computed_fallback immediately - and only where it could ever be read. See the
                // note on the same guard in the full evaluator: a fallback belongs to a field that
                // states no value, and computing the others is what kept this document moving.
                // Only an unset field reads either of these - see `states_a_value`.
                let unset = stage == 0 && !FormulaEvaluator::states_a_value(&node.parameters);
                for (declared, shadow) in [("fallback", marks::COMPUTED_FALLBACK), ("default", marks::COMPUTED_DEFAULT)] {
                    let Some(source) = node.parameters.get(declared).cloned().filter(|_| unset) else {
                        continue;
                    };
                    let _recording = crate::dependencies::WorkingOut::value(&format!(
                        "{}#{}",
                        current_path.join("/"),
                        shadow
                    ));
                    // Said to be in progress while it is worked out, the way a read working it out
                    // on demand says so - see `FormulaEvaluator::work_out_once`. Otherwise a read
                    // inside it that comes back round - `grams` falling back to `portions`, which
                    // falls back to `grams` - works the same fallback out again one level deeper,
                    // and cuts the circle somewhere different from where the next pass will cut it.
                    let worked_out = match source {
                        OverseerValue::Formula(f) => FormulaEvaluator::work_out_once(current_path, declared, &context.reads, || {
                            FormulaEvaluator::evaluate_formula(&f, &context)
                        })
                        .unwrap_or_else(|| OverseerValue::String("invalid formula error".to_string())),
                        other => other,
                    };
                    computed_params.push((shadow.to_string(), worked_out));
                }
                for (key, formula_src) in pairs {
                    debug_resolver!(
                        "[RESOLVER] Selectively evaluating formula in {}.{}: {}",
                        node.name,
                        key,
                        formula_src
                    );
                    let shadow_key = if key == "value" {
                        marks::COMPUTED_VALUE.to_string()
                    } else {
                        marks::computed_of(key)
                    };
                    // Whatever this formula reads is read on behalf of this value.
                    let _recording = crate::dependencies::WorkingOut::value(&format!(
                        "{}#{}",
                        current_path.join("/"),
                        shadow_key
                    ));
                    let formula_started = profile_enabled().then(std::time::Instant::now);
                    // A value is in progress while it is worked out, as a fallback is above.
                    let evaluated = if key == "value" {
                        FormulaEvaluator::work_out_once(current_path, "value", &context.reads, || {
                            FormulaEvaluator::evaluate_formula(formula_src, &context)
                        })
                        .ok_or_else(|| crate::types::OverseerError::FormulaError("already being worked out".to_string()))
                    } else {
                        FormulaEvaluator::evaluate_formula(formula_src, &context)
                    };
                    if let Some(started) = formula_started {
                        profile_record_formula(formula_src, started.elapsed());
                    }
                    match evaluated {
                        Ok(result) => {
                            debug_resolver!("[RESOLVER] Formula result: {:?}", result);
                            computed_params.push((shadow_key, result));
                        }
                        Err(_err) => {
                            debug_resolver!("[RESOLVER] Formula error at {}.{}", node.name, key);
                            computed_params.push((
                                shadow_key,
                                OverseerValue::String("invalid formula error".to_string()),
                            ));
                        }
                    }
                }
                // A link's `$(...)` is text inside a string rather than a formula of its own, so
                // none of the above reaches it. Worked out here it is sent with the node, and the
                // page follows what the server read - any formula, not only a path.
                if stage == 2 {
                    if let Some(OverseerValue::String(link)) = node.parameters.get("link") {
                        if link.contains("$(") {
                            let _recording = crate::dependencies::WorkingOut::value(&format!(
                                "{}#_computed_link",
                                current_path.join("/")
                            ));
                            if let Some(said) = worked_out_link(link, &context) {
                                computed_params.push((marks::COMPUTED_LINK.to_string(), OverseerValue::String(said)));
                            }
                        }
                    }
                }
                drop(context);
                // Asked once everything is worked out.
                let asks = stage == 2 && asks_to_freeze_here(node, document, current_path);
                (computed_params, asks)
            };
            freeze |= asks;
            // Then written, with nothing read from the document meanwhile.
            let node: &mut OverseerNode = &mut *node_ptr;
            for (k, v) in computed_params {
                // Prevent formula clobber: if this is the shadow key it's safe; raw 'value' never replaced here
                let changed = match node.parameters.get(&k) {
                    Some(existing) => existing != &v,
                    None => true,
                };
                if changed {
                    subtree_changed = true;
                    profile_note_moved(current_path, &k, node.parameters.get(&k), &v);
                }
                node.parameters.insert(k, v); // k could be _computed_value or _computed_paramName
            }
        }
        freeze_if_it_was_asked_for(&mut *node_ptr, freeze);
        if FormulaEvaluator::doubts() != doubts_before {
            DOUBTED.with(|d| d.borrow_mut().insert(current_path_str.clone()));
        }
    }

    // A day a year draws as a square: its own formulas, its style among them, and nothing under
    // it but the copies of its contexts, which come first and paint it - a heatmap's backdrop -
    // see `DRAWN_BY_STYLE`.
    let child_len = if drawn_by_style(&*node_ptr) {
        (*node_ptr).children.iter().take_while(|c| crate::contexts::is_copy(c)).count()
    } else {
        (*node_ptr).children.len()
    };

    // Into the children, to find the ones on a target's path. A wrapper is no step of the path - its
    // children are named as its parent's, see `addressing::Level`.
    for idx in 0..child_len {
        let child_ptr: *mut OverseerNode = (*node_ptr).children.as_mut_ptr().add(idx);
        let wrapper = crate::addressing::is_wrapper(&*child_ptr);
        let changed = if wrapper {
            recursively_evaluate_node_formulas_selective(
                child_ptr,
                node_ptr as *const OverseerNode,
                current_path,
                document_root,
                pass,
                field_paths,
                level,
            )
        } else {
            current_path.push(level.segment(&(*child_ptr).name));
            let changed = recursively_evaluate_node_formulas_selective(
                child_ptr,
                node_ptr as *const OverseerNode,
                current_path,
                document_root,
                pass,
                field_paths,
                &mut crate::addressing::Level::default(),
            );
            current_path.pop();
            changed
        };
        if changed {
            subtree_changed = true;
        }
    }
    subtree_changed
}
