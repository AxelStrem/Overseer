use crate::types::{OverseerNode, OverseerValue};

// Debug logging macro for resolver
macro_rules! debug_resolver {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug-resolver")]
        println!($($arg)*);
    };
}

mod calendar;
mod charts;
mod grid;
mod layout;
mod merge;
mod passes;
mod profile;
mod reach;
mod room;
mod selective;
mod sort_keys;
mod templates;
#[cfg(test)]
mod unit_tests;
mod vocabularies;
mod windows;

pub use crate::marks::OUT_OF_VIEW;
pub use crate::marks::NOT_WORKED_OUT;
pub use crate::marks::BROUGHT_IN_WITH;
pub use crate::marks::LEFT_OUT_OF_VIEW as LEFT_OUT;
pub use crate::marks::ENTRY_FROM_TEMPLATE as GIVEN_ENTRY;
pub use crate::marks::PARTS_READ_WHOLE as READ_WHOLE;
pub use crate::marks::READS_NOTED;
pub use crate::marks::PARTS_VOCABULARY as UNREAD_VOCABULARY;
pub use crate::marks::GRID_MADE;
pub use crate::marks::CALENDAR_RANGE;
pub use crate::marks::IN_VIEW;
pub use crate::marks::DRAWN_BY_STYLE;
pub use crate::marks::VIEW_OF;
pub use crate::marks::VIEW_AT;
pub use crate::marks::IN_VIEW_OF;
pub use crate::marks::VIEW_PARAMETER;
pub use crate::marks::EVENTS_OF;
pub use crate::marks::EVENTS_PROBLEM;

pub use calendar::{
    AskTheGraph, CalendarReaders, add_calendar_day, calendar_day_cell, calendar_param,
    calendar_range, calendars_moved, drawn_by_style, following_calendars_by, follows_calendars,
    mark_calendar_events, view_template, working_calendars_out_whole,
};
pub use charts::compute_chart_series;
pub use grid::grid_size;
pub use passes::{
    freeze_what_asks_in, keep_mounted_values, mounted_nodes_kept, passes_taken,
    see_contexts_as_asked, template_passes_taken, times_worked_out_whole, whole_walks,
};
pub use profile::{profile_enabled, profile_report_formulas};
pub use reach::{
    Holding, Reaching, ReadingAs, forget_guesses, held_now, holding, note_reached, reading_as,
    reads_reach,
};
pub use room::make_at_most;
pub(crate) use room::{counting, take_for_mount};
pub use selective::{
    lands_in_what_copies_are_made_from, resolve_after_a_change_of_shape, resolve_specific_fields,
    selective_visits,
};
pub use windows::{
    KeptInView, ReadingMore, given_entries, has_a_window, is_a_given_entry,
    is_keeping_anything_in_view, is_windowed, keeping_in_view, leaves_anything_unworked,
    make_what_an_entry_holds, name_entries_as_parsed, not_worked_out, note_missed_under,
    out_of_view, paths_within, reading_more, reading_more_key, window_again, WHOLE,
};
pub(crate) use merge::{mark_template_child_recursive, merge_node, written_mark};
pub(crate) use passes::note_whole_walk;
pub(crate) use templates::{
    as_a_template, mark_as_template_copy, note_the_stack, overridden_in, with_stacked,
};
pub(crate) use vocabularies::vocabulary_list_names;
use layout::resolve_layout_parameters;
use passes::{
    evaluate_formulas_in_document_multi_pass, initialize_and_validate_mount_nodes, TEMPLATE_PASSES,
    WORKED_OUT_WHOLE,
};
use reach::{Guessing, guess_for, guess_key, keep_guess, reach_links};
use sort_keys::compute_list_ui_sort_keys;
use templates::{resolve_node_templates, step_into, step_out, BROUGHT_IN, WALKED};
use vocabularies::{name_mounted_vocabularies, name_unread_entries};
use windows::apply_list_windows;

/// Multi-pass template resolution that handles template dependencies.
///
/// One pass resolves everything it can reach: `resolve_node_templates` walks into a node's children
/// after it has replaced them, so a list or an instance inside a template's body is instantiated
/// in the same pass as the entry that brought it in. What a further pass can still help is only a
/// node whose template was not found, and only once that template's name names a node - which it
/// can only come to do by being instantiated. So another pass runs only then. Going round again on
/// progress alone made every document with a template pay for a second pass - a clone of the
/// instantiated tree and a rebuild of every entry - to learn that nothing had changed; and a
/// mounted list, which arrives without the template it was written with, misses on every pass.
fn resolve_templates_multipass(nodes: &mut [OverseerNode]) {
    const MAX_PASSES: usize = 10; // Prevent infinite loops
    // The walk's place, put back when it is over: one that panicked leaves none behind, and one
    // begun in the middle of another's gives that one its place again.
    let _walked = crate::scoped::put(&WALKED, (Vec::new(), Vec::new()));
    let _brought_in = crate::scoped::put(&BROUGHT_IN, Vec::new());
    // One count for all the passes: what one of them made, the next does not make again.
    let _counting = room::counting(nodes);
    let mut pass = 0;
    let mut made_progress = true;
    let mut found_a_missed_template = true;

    while made_progress && found_a_missed_template && pass < MAX_PASSES {
        made_progress = false;
        pass += 1;
        let mut missed: Vec<String> = Vec::new();
        debug_resolver!("[RESOLVER] Template resolution pass {}", pass);

        // Create a snapshot of nodes for template lookup (immutable reference)
        let profiling = profile_enabled();
        let t_clone = std::time::Instant::now();
        let nodes_snapshot = nodes.to_vec(); // We need this for template lookup
        let clone_ms = t_clone.elapsed().as_secs_f64() * 1000.0;
        let t_pass = std::time::Instant::now();

        // Try to resolve templates in this pass
        WALKED.with(|w| *w.borrow_mut() = (Vec::new(), vec![crate::addressing::Level::default()]));
        BROUGHT_IN.with(|stack| stack.borrow_mut().clear());
        for node in nodes.iter_mut() {
            let stepped = step_into(node);
            if resolve_node_templates(node, &nodes_snapshot, &mut missed) {
                made_progress = true;
            }
            step_out(stepped);
        }
        TEMPLATE_PASSES.with(|p| p.set(pass));
        found_a_missed_template = made_progress
            && missed.iter().any(|name| names_a_node(nodes, name));
        if profiling {
            eprintln!(
                "[PHASE]     tmpl pass {} {:.1} ms (clone {:.1} ms) progress={}",
                pass,
                t_pass.elapsed().as_secs_f64() * 1000.0,
                clone_ms,
                made_progress
            );
        }

        debug_resolver!(
            "[RESOLVER] Pass {} complete, made_progress: {}",
            pass,
            made_progress
        );
    }

    if pass >= MAX_PASSES {
        debug_resolver!("[RESOLVER] Warning: Maximum template resolution passes reached. Some templates may have circular dependencies.");
    } else {
        debug_resolver!(
            "[RESOLVER] Template resolution completed in {} passes",
            pass
        );
    }
}

/// Whether any node in the tree has this name - what `bases::find` looks for, without
/// the clone.
fn names_a_node(nodes: &[OverseerNode], name: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.name == name || names_a_node(&node.children, name))
}

/// Structural resolution: templates and layout, but no formula evaluation.
///
/// Callers that only need the tree to have its shape - so that a field belonging to a
/// template instance exists and can be written to - want this rather than a full resolve.
/// Evaluating formulas and rebuilding chart series first, only to overwrite the values that
/// feed them and evaluate again, is work thrown away.
pub fn resolve_structure(nodes: &mut Vec<OverseerNode>) {
    let profiling = profile_enabled();
    // First, because everything after it is work that a list out of view does not want done.
    let t = std::time::Instant::now();
    apply_list_windows(nodes);
    if profiling {
        eprintln!("[PHASE]   windows {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    let t = std::time::Instant::now();
    resolve_templates_multipass(nodes);
    if profiling {
        eprintln!("[PHASE]   templates {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    // A mount a template declares is only there once the templates are copied, and the mounts
    // brought in before resolving (see `app_api::load_document_maybe_recording`) are those the
    // text writes: the project template's `definition`, its source given by each tracker, is one.
    // Mounts already in are passed over, so for any other document this is a walk and no more.
    crate::actions::ActionExecutor::preload_mounts(nodes);
    // After the templates, so that an entry's field has the type its template declares.
    hold_numbers_as_declared(nodes);
    // After the templates, so that a context an entry's template declares is in every entry.
    let t = std::time::Instant::now();
    crate::contexts::resolve_contexts(nodes);
    if profiling {
        eprintln!("[PHASE]   contexts {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    let t = std::time::Instant::now();
    resolve_layout_parameters(nodes, None);
    if profiling {
        eprintln!("[PHASE]   layout {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    // After the templates, so that a spelling a template writes is said on each node made from it.
    crate::spellings::report(nodes);
    crate::entry_picker::report(nodes);
    mark_calendar_events(nodes);
}

/// A number written in a field holds the field's type: `float x = 1` is the float 1, and
/// `int x = 1e3` the whole number 1000. The parser reads a literal before it knows the field it is
/// in, and an entry's field gets its type only from its template. A float that is not whole stays
/// a float in an `int` field, as written, rather than being cut short.
pub(crate) fn hold_numbers_as_declared(nodes: &mut [OverseerNode]) {
    for node in nodes.iter_mut() {
        let declared = node.kind();
        let held = match (declared, node.parameters.get("value")) {
            ("float", Some(OverseerValue::Integer(n))) => Some(OverseerValue::Float(*n as f64)),
            ("int", Some(OverseerValue::Float(f))) if f.fract() == 0.0 && f.abs() < 9e15 => {
                Some(OverseerValue::Integer(*f as i64))
            }
            _ => None,
        };
        if let Some(value) = held {
            node.parameters.insert("value".to_string(), value);
        }
        hold_numbers_as_declared(&mut node.children);
    }
}

/// Recompute everything derived from values: formulas, chart series and list sort keys.
///
/// Writing a value cannot add or remove nodes, so a caller that has already resolved the
/// document's structure and then written values needs only this. Re-running template
/// resolution at that point walks and clones the whole tree to arrive at the shape it
/// already has.
pub fn resolve_values(nodes: &mut Vec<OverseerNode>) {
    let profiling = profile_enabled();

    let t = std::time::Instant::now();
    let reaching = Reaching::start();
    reads_reach(|| evaluate_formulas_in_document_multi_pass(nodes));
    if profiling {
        eprintln!("[PHASE]   formulas {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    // And what the page will follow a link to - see `reach_links`.
    reads_reach(|| reach_links(nodes));

    // What the values written reach past a window has never been worked out - see
    // `resolve_document`, which this then is.
    let reached = reaching.take_new();
    if !reached.is_empty() {
        let _held = holding(reached);
        resolve_document(nodes);
        return;
    }
    // A calendar whose range the values moved holds other days now - see `calendars_moved`.
    if calendars_moved(nodes) {
        resolve_document(nodes);
        return;
    }

    let t = std::time::Instant::now();
    reads_reach(|| compute_chart_series(nodes));
    name_mounted_vocabularies(nodes);
    if profiling {
        eprintln!("[PHASE]   charts {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    let t = std::time::Instant::now();
    compute_list_ui_sort_keys(nodes);
    if profiling {
        eprintln!("[PHASE]   sortkeys {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
}

pub fn resolve_document(nodes: &mut Vec<OverseerNode>) {
    // One reading of the clock for all of it - see `FormulaEvaluator::pin_the_clock`.
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    let Some(before) = has_a_window(nodes).then(|| nodes.clone()) else {
        resolve_document_once(nodes);
        // A calendar's range worked out while its template was copied can read what only the
        // formulas after that work out, and then it is made again with what they gave.
        if calendars_moved(nodes) {
            resolve_document_once(nodes);
        }
        return;
    };
    // Held from the start, what the last working out of this document reached - see `Guessing`.
    let key = guess_key(nodes);
    let guessing = Guessing::start();
    let mut guess = guess_for(&key);
    if profile_enabled() {
        eprintln!("[GUESS]   {} held from the start for {}", guess.len(), key);
    }
    // A guess that fails is followed by one made of what was read, which holds unless what left
    // the guess was all that reached something else; past two, the working out is a fresh one.
    for tries in 0..3 {
        if tries > 0 {
            *nodes = before.clone();
            guessing.clear();
        }
        let fresh = guess.is_empty() || tries == 2;
        if fresh {
            guess.clear();
        }
        let _guess = holding(guess.clone());
        work_out_in_rounds(nodes, &before);
        if fresh || guessing.held(&guess) {
            // Not an entry of a list a mount brought in: one is worked out in its own file, which
            // is read again for it only when a round reaches it - see `work_out_in_rounds`.
            let read = crate::formula_evaluator::FormulaEvaluator::outside_mounts(nodes, guessing.read());
            keep_guess(key, read);
            return;
        }
        if profile_enabled() {
            eprintln!("[GUESS]   {} held, and not all of them read: worked out again", guess.len());
        }
        guess = crate::formula_evaluator::FormulaEvaluator::outside_mounts(nodes, guessing.read());
    }
}

/// Work the document out, and again from `before` for as long as its formulas reach past a window
/// what nothing holds yet, with that held.
///
/// Again from the start rather than bringing the entries in afterwards, which would work out a
/// second time what the first time already had - the template's own `$(today())` over a day's
/// written date among them, see `keeping_in_view`. `nodes` starts as a copy of `before`.
fn work_out_in_rounds(nodes: &mut Vec<OverseerNode>, before: &[OverseerNode]) {
    let reaching = Reaching::start();
    resolve_document_once(nodes);
    // A calendar's range worked out while its template was copied can read what only the
    // formulas after that work out, and then it is made again with what they gave.
    if calendars_moved(nodes) {
        resolve_document_once(nodes);
    }
    let mut held = Vec::new();
    // `before` with its mounts read again, once a round has had to.
    let mut read_again: Option<Vec<OverseerNode>> = None;
    // Each round brings more in, and only what the round before brought in can reach further: a
    // day read for a total whose own formulas read an older one. A few rounds settle any document,
    // and a document that keeps reaching further than that has its entries worked out as they are.
    for _ in 0..8 {
        let reached = reaching.take_new();
        if reached.is_empty() {
            break;
        }
        if profile_enabled() {
            let said: Vec<String> = reached.iter().take(8).map(|(list, entry)| format!("{}/{}", list, entry)).collect();
            eprintln!("[REACHED] {} past a window, worked out again: {}", reached.len(), said.join(", "));
        }
        let base: &[OverseerNode] = read_again.as_deref().unwrap_or(before);
        // An entry of a list a mount brought in is worked out in the file it came from, so that
        // file is read again holding it too, at its place there - see `formula_evaluator`'s
        // `Boundary`.
        let (theirs, files) = crate::formula_evaluator::FormulaEvaluator::reached_in_mounts(base, &reached);
        let mut reached = reached;
        reached.extend(theirs);
        held.push(holding(reached));
        let t = std::time::Instant::now();
        if !files.is_empty() {
            let base = read_again.get_or_insert_with(|| before.to_vec());
            crate::actions::ActionExecutor::read_mounts_again(base, &files);
        }
        let read_again_took = t.elapsed();
        let t = std::time::Instant::now();
        *nodes = read_again.as_deref().unwrap_or(before).to_vec();
        let copied = t.elapsed();
        let t = std::time::Instant::now();
        resolve_document_once(nodes);
        // As after the first working out: a round starts again from `before`, so a calendar a
        // base gives, whose range reads what the base's copy brings, is made without it once more.
        if calendars_moved(nodes) {
            resolve_document_once(nodes);
        }
        if profile_enabled() {
            eprintln!(
                "[ROUND]   mounts read again {:.1} ms, copied {:.1} ms, worked out {:.1} ms",
                read_again_took.as_secs_f64() * 1000.0,
                copied.as_secs_f64() * 1000.0,
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

fn resolve_document_once(nodes: &mut Vec<OverseerNode>) {
    WORKED_OUT_WHOLE.with(|n| n.set(n.get() + 1));
    let profiling = profile_enabled();
    resolve_structure(nodes);

    // Then evaluate formulas (multi-pass so aggregates whose inputs appear later update)
    let t = std::time::Instant::now();
    reads_reach(|| evaluate_formulas_in_document_multi_pass(nodes));
    if profiling {
        eprintln!("[PHASE]   formulas {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    // After formulas, compute chart series for charts/plots (MVP)
    let t = std::time::Instant::now();
    reads_reach(|| compute_chart_series(nodes));
    name_mounted_vocabularies(nodes);
    if profiling {
        eprintln!("[PHASE]   charts {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    // What the page will follow a link to - see `reach_links`.
    reads_reach(|| reach_links(nodes));

    // After formulas, compute UI sort keys for lists (presentation-only; do not reorder children)
    let t = std::time::Instant::now();
    compute_list_ui_sort_keys(nodes);
    if profiling {
        eprintln!("[PHASE]   sortkeys {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    // What a vocabulary names in the parts a list has not read - see `name_unread_entries`.
    let t = std::time::Instant::now();
    name_unread_entries(nodes);
    if profiling {
        eprintln!("[PHASE]   vocabularies {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    // Phase 1: initialize and validate mount nodes (lazy placeholders only)
    initialize_and_validate_mount_nodes(nodes);
}
