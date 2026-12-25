//! The logic behind the Tauri commands, separated from them so it can be tested.
//!
//! The commands in `main.rs` live in the binary crate, which no integration test can reach.
//! While the real load/save path was only reachable through the app, every test of it was a
//! reimplementation of what those commands were assumed to do - and a document-mangling bug
//! sat in the gap between assumption and behaviour for some time, reproducible by hand and
//! by nothing else. What the app runs and what the tests run is now the same code.

use crate::marks;
use crate::actions::ActionExecutor;
use crate::file_ops::FileOperations;
use crate::parser::parse_document;
use crate::resolver;
use crate::types::*;

/// Re-serialize a document through parse and resolve, the way saving does.
///
/// Both save commands do this so snapshot-driven trivia is reapplied without needing the
/// original text. On a parse failure the input is returned untouched: refusing to write is
/// worse than writing exactly what the caller asked for.
pub fn canonicalize_document(text: &str) -> String {
    match parse_document(text) {
        // Only comments, or nothing that could be read: there is no node to hold the text.
        Ok((_rem, nodes)) if nodes.is_empty() => text.to_string(),
        Ok((_rem, mut nodes)) => {
            resolver::resolve_document(&mut nodes);
            FileOperations::serialize_nodes(&nodes).unwrap_or_else(|_| text.to_string())
        }
        Err(_) => text.to_string(),
    }
}

/// Run an event against a document, as `execute_overseer_event` does.
pub fn execute_event(
    nodes: &mut Vec<OverseerNode>,
    node_path: &[String],
    event_name: &str,
) -> Result<()> {
    ActionExecutor::execute_event(nodes, node_path, event_name)
}

pub(crate) fn get_field_value_by_path(nodes: &[OverseerNode], path: &str) -> Option<OverseerValue> {
    let path_parts: Vec<&str> = path.split('/').collect();
    if path_parts.is_empty() {
        return None;
    }
    // The engine's own form first: a wrapper adds no step, and a repeated name is numbered
    // across the level it shares with its namesakes, whichever row each sits in. The two below
    // number inside one wrapper, and cannot find the second of two cards each in a row.
    if let Some(node) = crate::addressing::node_at_path(nodes, path) {
        return node.parameters.get("value").cloned();
    }
    // Try strict first
    if let Some(node) = find_node_by_path(nodes, &path_parts) {
        return node.parameters.get("value").cloned();
    }
    // Fallback: transparency-aware search allowing skipped unnamed/transparent wrappers
    find_node_by_path_transparent(nodes, &path_parts)
        .and_then(|node| node.parameters.get("value").cloned())
}

// Helper: transparency-aware path resolution allowing segments to skip unnamed or hierarchy-transparent wrappers.
pub(crate) fn find_node_by_path_transparent<'a>(
    nodes: &'a [OverseerNode],
    path_parts: &[&str],
) -> Option<&'a OverseerNode> {
    if path_parts.is_empty() {
        return None;
    }
    // Depth-first search matching first remaining segment; transparent nodes may be skipped.
    fn dfs<'b>(cur_slice: &'b [OverseerNode], remaining: &[&str]) -> Option<&'b OverseerNode> {
        if remaining.is_empty() {
            return None;
        }
        let target = remaining[0];
        for node in cur_slice {
            if node.name == target {
                // direct match consumes segment
                if remaining.len() == 1 {
                    return Some(node);
                }
                let found = dfs(&node.children, &remaining[1..]);
                if found.is_some() {
                    return found;
                }
            }
            // If transparent OR unnamed (blank name), attempt to match without consuming segment (skip wrapper)
            if node.is_hierarchy_transparent || node.name.is_empty() {
                if let Some(f) = dfs(&node.children, remaining) {
                    return Some(f);
                }
            }
        }
        None
    }
    dfs(nodes, path_parts)
}

// Helper function to set a field value by path
pub(crate) fn find_node_by_path_mut_transparent<'a>(
    nodes: &'a mut [OverseerNode],
    path_parts: &[&str],
) -> Option<&'a mut OverseerNode> {
    if path_parts.is_empty() {
        return None;
    }
    // Safe recursive DFS allowing skips over unnamed / transparent wrappers.
    fn dfs<'b>(nodes: &'b mut [OverseerNode], remaining: &[&str]) -> Option<&'b mut OverseerNode> {
        if remaining.is_empty() {
            return None;
        }
        let target = remaining[0];
        let (base_name, ordinal) = if target.contains('#') {
            let parts: Vec<&str> = target.split('#').collect();
            (
                parts[0],
                parts
                    .get(1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0),
            )
        } else {
            (target, 0)
        };

        // Iterate once, using raw pointer only for the focused child to appease borrow checker
        let len = nodes.len();
        let nodes_ptr: *mut OverseerNode = nodes.as_mut_ptr();
        let mut seen = 0usize;
        for i in 0..len {
            unsafe {
                let node = &mut *nodes_ptr.add(i);
                if node.name == base_name {
                    if seen == ordinal {
                        if remaining.len() == 1 {
                            return Some(node);
                        }
                        return dfs(&mut node.children, &remaining[1..]);
                    }
                    seen += 1;
                }
            }
        }
        // Second pass for transparent/unnamed wrappers
        for i in 0..len {
            unsafe {
                let node = &mut *nodes_ptr.add(i);
                if node.is_hierarchy_transparent || node.name.is_empty() {
                    if let Some(found) = dfs(&mut node.children, remaining) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    dfs(nodes, path_parts)
}

/// Write a value the user edited, and record that it is now the user's rather than the
/// template's.
///
/// A field hydrated from a template carries `_template_*` markers, and the serializer skips
/// those children unless they are marked as an explicit override - otherwise every instance
/// would restate everything it inherited. Writing only `value` therefore produces a document
/// that looks right in memory and loses the edit the moment it is serialized.
fn write_edited_value(node: &mut OverseerNode, value: OverseerValue) {
    node.parameters.insert("value".to_string(), value);
    // The serializer replays a node verbatim from its source snapshot while the fingerprint
    // it was parsed with still matches, which is what preserves comments and spacing. That
    // fingerprint is stored on the node and says nothing about the value now held in memory,
    // so an edited node would be written back out as the text it was read from. Clearing it
    // is how the rest of the codebase marks a node as no longer matching its source.
    node.set_source_fingerprint(None);
    node.parameters.insert(
        marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
        OverseerValue::Boolean(true),
    );
    node.parameters
        .insert(crate::file_ops::EDITED_HERE.to_string(), OverseerValue::Boolean(true));
}

pub(crate) fn set_field_value_by_path(
    nodes: &mut [OverseerNode],
    path: &str,
    value: OverseerValue,
) -> std::result::Result<(), OverseerError> {
    let path_parts: Vec<&str> = path.split('/').collect();
    if path_parts.is_empty() {
        return Err(OverseerError::ValidationError("Empty path".to_string()));
    }
    // Try strict first
    if let Some(node) = find_node_by_path_mut(nodes, &path_parts) {
        write_edited_value(node, value);
        return Ok(());
    }
    // Fallback: transparency-aware
    if let Some(node) = find_node_by_path_mut_transparent(nodes, &path_parts) {
        write_edited_value(node, value);
        return Ok(());
    }
    Err(OverseerError::ValidationError(format!(
        "Could not find field at path: {}",
        path
    )))
}

// Helper function to find a node by path (immutable)
pub(crate) fn find_node_by_path<'a>(
    nodes: &'a [OverseerNode],
    path_parts: &[&str],
) -> Option<&'a OverseerNode> {
    if path_parts.is_empty() {
        return None;
    }

    let mut current_nodes = nodes;
    let mut current_node: Option<&OverseerNode> = None;

    for (i, &part) in path_parts.iter().enumerate() {
        // Handle array-style names with ordinals (e.g., "item#1")
        let (base_name, ordinal) = if part.contains('#') {
            let parts: Vec<&str> = part.split('#').collect();
            (
                parts[0],
                parts.get(1).unwrap_or(&"0").parse::<usize>().unwrap_or(0),
            )
        } else {
            (part, 0)
        };

        let matches: Vec<&OverseerNode> = current_nodes
            .iter()
            .filter(|node| node.name == base_name)
            .collect();

        if ordinal >= matches.len() {
            return None;
        }

        current_node = Some(matches[ordinal]);

        // If not the last part, move to children
        if i < path_parts.len() - 1 {
            current_nodes = &current_node?.children;
        }
    }

    current_node
}

// Helper function to find a node by path (mutable)
pub(crate) fn find_node_by_path_mut<'a>(
    nodes: &'a mut [OverseerNode],
    path_parts: &[&str],
) -> Option<&'a mut OverseerNode> {
    if path_parts.is_empty() {
        return None;
    }

    let mut current_nodes = nodes;

    for (i, &part) in path_parts.iter().enumerate() {
        // Handle array-style names with ordinals (e.g., "item#1")
        let (base_name, ordinal) = if part.contains('#') {
            let parts: Vec<&str> = part.split('#').collect();
            (
                parts[0],
                parts.get(1).unwrap_or(&"0").parse::<usize>().unwrap_or(0),
            )
        } else {
            (part, 0)
        };

        // Find all nodes with the base name
        let mut matches_indices = Vec::new();
        for (idx, node) in current_nodes.iter().enumerate() {
            if node.name == base_name {
                matches_indices.push(idx);
            }
        }

        if ordinal >= matches_indices.len() {
            return None;
        }

        let target_index = matches_indices[ordinal];

        // If this is the last part, return the node
        if i == path_parts.len() - 1 {
            return Some(&mut current_nodes[target_index]);
        }

        // Otherwise, move to children
        current_nodes = &mut current_nodes[target_index].children;
    }

    None
}

/// Open a document and record what everything was worked out from, whatever the setting says.
///
/// For tests that need a graph to exist regardless of how the build is configured. Ordinary
/// callers want `load_document`, which records too.
pub fn load_document_with_dependencies(content: String) -> Result<Vec<OverseerNode>> {
    load_document_maybe_recording(content, true)
}

/// Whether a resolve records what each value was worked out from.
///
/// On, now, everywhere. It used to be off unless asked for, and the desktop app asked while the
/// server did not - because recording cost about seventy per cent more on every open, which was a
/// good bargain for something that opens a document once and then edits it and a bad one for the
/// bot, which opens a document afresh on every request.
///
/// That arithmetic no longer holds. With the food tracker showing three days rather than
/// forty-three, recording costs a quarter of an open rather than seventy per cent - 1.31 seconds
/// against 1.05, measured either way round so neither gets the benefit of a warm mount cache - and
/// what it buys is a second open at 0.16 seconds instead of 1.05. The overhead is proportional to
/// the work and there is far less of it, while the saving is most of a resolve.
///
/// That is a good bargain for the bot too: it opens a document afresh on every request, and the
/// server is long-running, so the request that pays is the first one. And both builds doing the
/// same thing is one fewer way for what runs on the server to differ from what was tested on a
/// desktop.
///
/// `OVERSEER_DEPENDENCY_GRAPH=0` turns it off - for measuring against it, or if a graph is ever
/// suspected of holding a stale answer.
pub fn recording_is_on() -> bool {
    match std::env::var("OVERSEER_DEPENDENCY_GRAPH") {
        Ok(setting) => !matches!(
            setting.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "no" | "false"
        ),
        Err(_) => true,
    }
}

pub fn load_document(content: String) -> Result<Vec<OverseerNode>> {
    load_document_maybe_recording(content, recording_is_on())
}

/// The document exactly as it was last worked out, when working it out again could not change it.
///
/// Only when three things hold: this is the same text, a graph was recorded for it, and nothing in
/// it read the clock. The last is the one that matters - most of what these documents compute is a
/// function of their text, but a task's priority climbs by the day and its deadline passes, and
/// handing back yesterday's answer for those would be wrong in the way nobody notices.
fn already_worked_out(content: &str) -> Option<Vec<OverseerNode>> {
    // Brought up to the minute where it is held, and a copy handed out - so the next read, and a
    // write following it, find the one held current too, rather than a copy current and the one
    // held still the night before's. See `document_cache::WorkedOutIn`.
    let (mut held, worked_out_in) = take_worked_out(content)?;
    if catch_up_with_the_clock(content, &mut held, worked_out_in).is_none() {
        hold_again(content, held, worked_out_in);
        return None;
    }
    let copy = held.clone();
    hold_again(content, held, Some(this_minute()));
    Some(copy)
}

/// The graph held for this text, lent for a calendar whose range a change moves - see
/// `resolver::following_calendars_by`. Looked up in the cache when it is asked, so the graph is
/// never copied, nor held while anything else is worked out.
fn readers_held_for(text: &str) -> impl Fn(&resolver::AskTheGraph) -> Option<Vec<String>> + 'static {
    let text = text.to_string();
    move |ask: &resolver::AskTheGraph| {
        crate::document_cache::with_graph(&text, |graph| (!graph.is_empty()).then(|| ask(graph))).flatten()
    }
}

/// Work out again whatever reads the clock, in a document held from when it was last worked out.
/// `None` when there is no graph to say what that is, and the document cannot be trusted as held.
///
/// It may read the clock - but the graph says *where*, and everything else in the document is a
/// function of its text and has not moved. So only what descends from the clock is worked out
/// again: on a list of tasks that is the priorities and the deadlines, not the rules, not the
/// history, not the hundred fields that spell out what each one is. Nothing, for a document that
/// never asks the time.
///
/// Asked before a document held is opened again, and before a write starts from one. The write
/// used not to ask, and what it read was as old as the document held: the sweep's press that
/// opens the morning's tasks read how many hours were left until each was due from the evening
/// before, and every one of them opened already overdue - `Morning hygiene`, due by ten, due
/// thirteen hours before it appeared.
///
/// `worked_out_in` is the minute these were worked out in, as they were taken - see
/// `document_cache::WorkedOutIn`.
pub(crate) fn catch_up_with_the_clock(
    content: &str,
    nodes: &mut Vec<OverseerNode>,
    worked_out_in: crate::document_cache::WorkedOutIn,
) -> Option<()> {
    let stale = crate::document_cache::with_graph(content, |graph| {
        if graph.is_empty() {
            None
        } else if !graph.reads_the_clock() {
            Some(Vec::new())
        } else {
            Some(graph.nodes_to_work_out_again(&[crate::formula_evaluator::CLOCK.to_string()]))
        }
    })??;
    if stale.is_empty() {
        return Some(());
    }
    // Nothing to do when it was brought up to this very minute already - see
    // `document_cache::WorkedOutIn`.
    if worked_out_in == Some(this_minute()) {
        return Some(());
    }
    let targets: std::collections::HashSet<String> = stale.into_iter().collect();
    let ((), reads) = crate::dependencies::recorded(|| {
        resolver::following_calendars_by(readers_held_for(content), || {
            resolver::resolve_specific_fields(nodes, &targets)
        })
    });
    // A task gone overdue reads through the other branch now - see `Graph::merge`. Not marked
    // current here: these may be a copy, and only the document held can be - whoever puts it back
    // says so, see `document_cache::WorkedOutIn`.
    crate::document_cache::add_to_graph(content, reads);
    Some(())
}

/// The minute the work in hand is happening in, by the clock it reads.
fn this_minute() -> i64 {
    crate::formula_evaluator::FormulaEvaluator::pinned_now().timestamp().div_euclid(60)
}

fn load_document_maybe_recording(content: String, record: bool) -> Result<Vec<OverseerNode>> {
    // One reading of the clock for all of it - see `FormulaEvaluator::pin_the_clock`.
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    // A document with a list showing only part of itself is the same text for everyone and not the
    // same document: a write names an address that has to stay in view, and a copy resolved for
    // somebody else will have left it out. So a resolve holding something in view neither takes
    // what is cached nor offers what it produces.
    //
    // This only became reachable when recording was turned on everywhere. Before that the server
    // kept no graph, `already_worked_out` never had one to answer from, and every write resolved
    // afresh by accident rather than on purpose.
    let ordinary = !resolver::is_keeping_anything_in_view();
    if ordinary {
        if let Some(unchanged) = already_worked_out(&content) {
            return Ok(unchanged);
        }
    }
    let recording = record && ordinary;
    let nodes = work_out(&content, recording)?;
    // The caller holds this text and this document, so the next interaction
    // can be answered with a change rather than with the document.
    if ordinary {
        remember(&content, &nodes, Some(this_minute()));
    }
    Ok(nodes)
}

/// Parse a document and work it out whole, recording what its values read when asked to and
/// keeping the graph for this text.
fn work_out(content: &str, recording: bool) -> Result<Vec<OverseerNode>> {
    match parse_document(content) {
        Ok((_remaining, mut nodes)) => {
            // Mounted content is not part of the host document's text, so it has to be
            // brought in after every parse - and before resolving, because until it is there
            // every formula that reads through the mount resolves to an error and then has to
            // be worked out a second time. This is the order the selective path has always
            // used; this one resolved first, then mounted, then resolved again, and on the food
            // tracker those extra passes were about half the cost of opening it.
            //
            // `preload` and `lazy` are read as written rather than as computed, which is what
            // lets this run before anything is resolved.
            ActionExecutor::preload_mounts(&mut nodes);
            // Recorded while resolving, so an edit afterwards can be told what it reaches rather
            // than having the whole document worked out again.
            //
            // Off unless asked for, because the trade is not the same for everyone. Measured on
            // the food tracker: opening it goes from 27 seconds to 124 while recording, and an
            // edit from 38 seconds to 3. That is a good bargain for something that opens a
            // document once and then edits it - the desktop app - and a bad one for the bot,
            // which opens the document afresh on every request and would pay the recording every
            // time to save an edit it often does not make.
            //
            // What makes it dear is a string built and kept for every read, and there are tens of
            // millions of them. Interning those is what would let this be the default.
            let ((), graph) = crate::dependencies::recorded_if(recording, || resolver::resolve_document(&mut nodes));
            if let Some(graph) = graph {
                remember_graph(content, graph);
            }
            Ok(nodes)
        }
        Err(e) => Err(OverseerError::ParseError(format!("Parse error: {}", e))),
    }
}

/// Work a document out as anyone would be shown it, with its graph, and hold it for its text -
/// handed over rather than copied, for a write that found nothing held and is about to take it.
/// See `server::DocumentRoot::edit_for`: after an undo nothing is held for the text it put back,
/// and the write used to work the document out whole once to start from and again to settle.
///
/// Handed back instead when it cannot be held: the cache has no room, or the document was worked
/// out without a file its asker may not read, and is not the one anyone else would be shown.
/// Only while recording is on, as `load_document` records: a document held without a graph is
/// never handed out to work from.
pub(crate) fn work_out_to_hold(content: &str) -> Result<Option<Vec<OverseerNode>>> {
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    let nodes = work_out(content, true)?;
    if crate::document_cache::budget_bytes() == 0 || crate::access::refused_any() {
        return Ok(Some(nodes));
    }
    crate::document_cache::own_nodes(content, nodes, Some(this_minute()));
    Ok(None)
}





/// Describing a change needs the state it changed from, and answering an edit from the graph needs
/// what the last resolve read. Rust owns the document, so it keeps both rather than having the
/// caller send them back - which is the whole point, since sending them back is what costs seconds.
///
/// Both live in `document_cache`, which holds several documents within a memory budget. It used to
/// be two single slots, and the server evicted each document by serving the next; see that module
/// for what that cost and why the budget is in bytes.
fn remember_graph(text: &str, graph: crate::dependencies::Graph) {
    crate::document_cache::put_graph(text, graph);
}

/// After the document was worked out whole: the graph recorded while it was, or none.
///
/// Called once the entry has been moved onto its new text, because moving it brings the old
/// graph along and throws away whatever was already held there - a graph stored under the new
/// text beforehand is gone a moment later. None, when the resolve could not be recorded, still
/// takes the old one away: no graph means the next edit works everything out, which is slow and
/// right, where the old graph is fast and wrong.
fn replace_graph(text: &str, fresh: Option<crate::dependencies::Graph>) {
    crate::document_cache::take_graph(text);
    match fresh {
        Some(graph) => remember_graph(text, graph),
        None => crate::document_cache::reads_unknown(text),
    }
}


/// Drop every graph, so the next resolve works everything out. For tests that need the slow answer
/// to compare against, and for anything that wants to be sure it is not reading a stale one.
pub fn forget_dependencies() {
    crate::document_cache::forget_graphs();
}

/// The document as it last stood for this text, without taking it.
///
/// `take_baseline` hands it over for the delta to consume; this only wants to read what was
/// worked out last time.
fn baseline_copy(content: &str) -> Option<Vec<OverseerNode>> {
    crate::document_cache::nodes_for(content)
}

/// The tree a page showing this text holds, worked out again from the text, when nothing kept it:
/// a document let go for nobody using it takes the trees kept for pages to catch up from with it -
/// see `document_cache::let_go_idle` - and a page left open on it still holds one. Sent the whole
/// document instead, that page would be drawn again from scratch for one field another client
/// wrote.
///
/// Only as the file's mounts read when the page was shown, when it said: worked out from them as
/// they read now, the tree would already hold what moved in them, and the page would never be told.
/// Not for a viewer with state of their own, which the text alone does not give back, and only
/// while a page listens for the document: nobody else holds a tree to be described against, and
/// working the text out again costs what opening it did.
fn worked_out_again_as_shown(shown: &str, reading: Option<&str>) -> Option<Vec<OverseerNode>> {
    let nodes = load_document(shown.to_string()).ok()?;
    let fits = reading.is_none_or(|reading| reads_version(&crate::actions::mounts_held(&nodes)) == reading);
    fits.then_some(nodes)
}

/// Copy every worked-out value from one tree onto the other, matching node for node.
///
/// The two are the same document - one parsed afresh, one as it last stood - so they are walked
/// together rather than by path. A shape that does not match is reported, and the caller works
/// everything out instead of trusting a half-copied tree.
fn carry_over_computed(
    into: &mut [OverseerNode],
    from: &[OverseerNode],
    edited: &std::collections::HashSet<String>,
    trail: &mut Vec<String>,
) -> bool {
    carry_over_computed_at(into, from, edited, trail, &mut crate::addressing::Level::default())
}

/// The same, a level at a time, naming each node as the edited paths do - a wrapper is no step,
/// see `addressing::Level` - or an edit inside one would not be recognised and its old answer
/// copied back over it.
fn carry_over_computed_at(
    into: &mut [OverseerNode],
    from: &[OverseerNode],
    edited: &std::collections::HashSet<String>,
    trail: &mut Vec<String>,
    level: &mut crate::addressing::Level,
) -> bool {
    if into.len() != from.len() {
        return false;
    }
    for (fresh, previous) in into.iter_mut().zip(from.iter()) {
        if fresh.name != previous.name {
            return false;
        }
        if crate::addressing::is_wrapper(fresh) {
            // Its own worked-out values too - a `hidden` on a row - which no edit names.
            for (key, value) in &previous.parameters {
                if key.starts_with(marks::COMPUTED_PREFIX) {
                    fresh.parameters.insert(key.clone(), value.clone());
                }
            }
            if !carry_over_computed_at(&mut fresh.children, &previous.children, edited, trail, level) {
                return false;
            }
            continue;
        }
        trail.push(level.segment(&fresh.name));
        // Not onto what the edit just changed. A field holding a plain value has no formula to
        // work it out again, so copying the old answer over the new one would put the edit back -
        // and everything reading it would agree, convincingly and wrongly.
        if !edited.contains(&trail.join("/")) {
            for (key, value) in &previous.parameters {
                if key.starts_with(marks::COMPUTED_PREFIX) {
                    fresh.parameters.insert(key.clone(), value.clone());
                }
            }
        }
        let ok = carry_over_computed(&mut fresh.children, &previous.children, edited, trail);
        trail.pop();
        if !ok {
            return false;
        }
    }
    true
}

fn remember(text: &str, nodes: &[OverseerNode], worked_out_in: crate::document_cache::WorkedOutIn) {
    crate::document_cache::put_nodes(text, nodes, worked_out_in);
}

/// Drop every remembered document.
///
/// Nothing depends on this for correctness - a baseline is only used when its text matches
/// what the caller sent, so a stale one is ignored rather than misapplied. It exists so a
/// closed document does not sit in memory, and so tests can start from a known state.
pub fn forget_baseline() {
    crate::document_cache::forget_nodes();
}

/// A resolved document, described as a change where that was possible.
#[derive(serde::Serialize)]
pub struct ResolvedUpdate {
    /// The text of the new document, for the caller to send with the next interaction.
    ///
    /// Not sent to the page with a described change - see `for_the_page` - and so left out
    /// when empty rather than sent empty: a page taking an empty text for the document would
    /// build its next change on nothing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The text, named rather than sent: what `load_overseer_text` gives back for it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// `file_text` named the same way, when it differs from the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_version: Option<String>,
    /// What changed, when the previous document was known.
    pub changes: Option<Vec<crate::delta::DocumentChange>>,
    /// The whole document, when it was not and there is nothing to describe a change against.
    pub nodes: Option<Vec<OverseerNode>>,
    /// Addresses the press wrote that belong to whoever is looking rather than to the document.
    ///
    /// The text above has them applied, because the caller's view is that text and the day it is
    /// showing has to move. Anything about to write that text to a file has to take them out
    /// again, and this says which.
    #[serde(default)]
    pub view_state: Vec<String>,
    /// Whether this changed the file, and what the file says now if that differs from `text`.
    ///
    /// The caller keeps the text the file held when it last heard, so that a save built on a
    /// document something else has written since can be refused rather than overwrite it. A
    /// write made here moves the file without the caller sending anything, so without being
    /// told, that baseline is stale from the first change onwards and every later save is
    /// refused - which is what happened: a third edit in a row, or a first tag, and the page
    /// said the document had changed since it was opened.
    ///
    /// `wrote` false means the file was left alone - a press that moved only the viewer - and
    /// the caller's baseline still stands. `file_text` is sent only when the file differs from
    /// what the caller is being shown, which is when a guarded field is in play; otherwise
    /// `text` is what the file says too.
    #[serde(default)]
    pub wrote: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_text: Option<String>,
    /// Textboxes a press copied from, named as the page named them, for the page to empty.
    ///
    /// What is typed into one lives in the page and reaches the backend only with a press - see
    /// `actions::hold_typed_text` - so nothing here can empty it. Saying which were used is the
    /// most it can do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emptied: Vec<Vec<String>>,
    /// The field a press asked to have opened for editing - see `actions::start_editing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_editing: Option<FieldToEdit>,
    /// The divs a press asked to have folded, unfolded or toggled, in order - see `actions::fold`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folds: Vec<FoldToDo>,
    /// The boxes a press asked to have narrow their lists, in order - see `actions::narrow`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub narrowings: Vec<NarrowingToDo>,
    /// The operations a press asked the host for, in order - see `actions::call`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallToDo>,
    /// The files the document's mounts were read from, and how each stood then, named in a few
    /// bytes - see `reads_version`. A page shows a document worked out from these as well as from
    /// its own text, and says which when it asks to catch up, as it says which text - see `watch`.
    /// Left out for a document that mounts nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub read_from: String,
}

/// A div to fold, unfold or toggle, named the way a field to open is - see `FieldToEdit`.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct FoldToDo {
    pub address: String,
    pub path: Vec<usize>,
    pub how: crate::actions::FoldHow,
}

/// A box that narrows a list and what to put in it, named the way a fold is - see `FoldToDo`.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct NarrowingToDo {
    pub address: String,
    pub path: Vec<usize>,
    pub value: String,
}

/// An operation for the host to run, with the field its answer goes into named the way a field
/// to open is - see `FieldToEdit`.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct CallToDo {
    pub name: String,
    pub args: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub into: Option<FieldToEdit>,
}

/// A field to open for editing, named twice.
///
/// By the child indices that reach it in the document as answered, which is what the page finds
/// it by - the same way it applies a change - and by address, for anyone reading along.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct FieldToEdit {
    pub address: String,
    pub path: Vec<usize>,
}

/// The document as its own text reads, rather than as it happens to sit in memory.
///
/// List entries are named by position - `Task__5` - and that name is given when a document is
/// parsed, to a `- { ... }` item that carries no name of its own. Remove an entry in memory and
/// the survivors keep the names they were given: the list runs `Task__4, Task__6, Task__7`,
/// with a hole where the removed one was. Serialize and parse that same document and the names
/// come out contiguous again, because the items are numbered as they are instantiated.
///
/// Both are self-consistent; they simply disagree. That mattered because the caller addresses
/// events by name and the server answers them by parsing text. After one task was closed, the
/// page went on offering the names it had been handed - and the next press named an entry that
/// the text resolves to a different task. Closing two tasks in a row closed the wrong second
/// one, reliably, and only a save and reload put the two back in step.
///
/// So the text is made the authority: what the caller is given is what its text produces.
fn as_its_text_reads(nodes: &[OverseerNode]) -> Result<(String, Vec<OverseerNode>)> {
    let text = FileOperations::serialize_nodes(nodes).map_err(|e| {
        OverseerError::SerializationError(format!("Failed to serialize resolved document: {}", e))
    })?;
    let reparsed = load_document(text.clone())?;
    Ok((text, reparsed))
}

/// Serialize a resolved document and describe it as a change where there was a baseline.
///
/// `was` is the text the interaction started from. What is held for it - the graph in particular -
/// still describes this document, and is moved onto the new text rather than thrown away. It has
/// to be named because the cache holds several documents now, and only this one has moved.
fn finish_update(
    was: &str,
    resolved: Vec<OverseerNode>,
    baseline: Option<Vec<OverseerNode>>,
) -> Result<ResolvedUpdate> {
    let text = FileOperations::serialize_nodes(&resolved).map_err(|e| {
        OverseerError::SerializationError(format!("Failed to serialize resolved document: {}", e))
    })?;
    finish_update_with(was, text, resolved, baseline, None, None, None)
}

/// The same, when the text has already been worked out - in `worked_out_in`, when that is known.
fn finish_update_with(
    was: &str,
    text: String,
    resolved: Vec<OverseerNode>,
    baseline: Option<Vec<OverseerNode>>,
    worked_out_in: crate::document_cache::WorkedOutIn,
    // Whether the baseline is the tree for `was`, which the file no longer holds and a page
    // listening for it still shows - see `document_cache::keep_superseded`.
    // The file they show, when there is such a page.
    keep_before: Option<&str>,
    // When `resolved` is the tree taken for `was`, changed only by writing values and making
    // these entries - see `document_cache::own_nodes_as_taken`.
    as_taken: Option<Vec<(Vec<usize>, String)>>,
) -> Result<ResolvedUpdate> {
    let described = baseline.filter(|before| crate::delta::describes(before, &resolved)).map(|before| {
        let changes = timed("diff", || crate::delta::diff(&before, &resolved));
        if let Some(path) = keep_before.filter(|_| was != text) {
            timed("kept for catching up", || keep_for_catching_up(path, was, Some(before)));
        }
        changes
    });
    match described {
        // The caller gets the changes, so the document itself can be handed to the cache
        // rather than copied into it.
        Some(changes) => {
            timed("held again", || {
                crate::document_cache::rekey(was, &text);
                match &as_taken {
                    Some(made) => crate::document_cache::own_nodes_as_taken(&text, resolved, worked_out_in, made),
                    None => crate::document_cache::own_nodes(&text, resolved, worked_out_in),
                }
            });
            Ok(ResolvedUpdate {
                text,
                version: String::new(),
                file_version: None,
                changes: Some(changes),
                nodes: None,
                view_state: Vec::new(),
                wrote: false,
                file_text: None,
                emptied: Vec::new(),
                start_editing: None,
                folds: Vec::new(),
                narrowings: Vec::new(),
                calls: Vec::new(),
                read_from: String::new(),
            })
        }
        None => {
            crate::document_cache::rekey(was, &text);
            remember(&text, &resolved, worked_out_in);
            Ok(ResolvedUpdate {
                text,
                version: String::new(),
                file_version: None,
                changes: None,
                nodes: Some(resolved),
                view_state: Vec::new(),
                wrote: false,
                file_text: None,
                emptied: Vec::new(),
                start_editing: None,
                folds: Vec::new(),
                narrowings: Vec::new(),
                calls: Vec::new(),
                read_from: String::new(),
            })
        }
    }
}

/// Do something, and say how long it took under `OVERSEER_PROFILE` - for the steps of a phase.
fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let since = std::time::Instant::now();
    let done = work();
    if resolver::profile_enabled() {
        eprintln!("[PHASE]   {} {:.1} ms", what, since.elapsed().as_secs_f64() * 1000.0);
    }
    done
}

/// Resolve an edit and answer with what changed rather than with the document.
pub fn resolve_selective_update(
    content: String,
    changed_fields: Vec<String>,
    changed_field_values: Option<std::collections::HashMap<String, OverseerValue>>,
) -> Result<ResolvedUpdate> {
    // Copied rather than taken, for the same reason the event path copies: `resolve_selective`
    // asks for this very baseline a moment later to decide what the edit can reach, and taking
    // it meant that question always answered no - so every edit fell back to working out every
    // value in the document, which is the thing the dependency graph exists to avoid.
    let baseline = baseline_copy(&content);
    let resolved = resolve_selective(content.clone(), changed_fields, changed_field_values)?;
    finish_update(&content, resolved, baseline)
}

/// Run an event and answer with what changed rather than with the document.
pub fn execute_event_update(
    content: String,
    node_path: Vec<String>,
    event_name: String,
) -> Result<ResolvedUpdate> {
    // One reading of the clock for all of it - see `FormulaEvaluator::pin_the_clock`.
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    // Copied, not taken. Taking it emptied the cache entry for this exact text, and the very
    // next line asked for that document back - so every press paid a full parse and resolve to
    // rebuild what had just been thrown away, to save one clone. On the food tracker that was
    // 1.6 seconds of a 2.2 second press.
    let baseline = baseline_copy(&content);
    let was = content.clone();
    // The post-event document is stored below, so what is remembered is what the caller holds.
    let phase = std::time::Instant::now();
    let mut nodes = load_document(content)?;
    if resolver::profile_enabled() {
        eprintln!("[PHASE] press load {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
    }

    let _reporting = crate::actions::reporting_ends_here();
    crate::actions::start_reporting_and_settling();
    let phase = std::time::Instant::now();
    let outcome = ActionExecutor::execute_event(&mut nodes, &node_path, &event_name);
    if resolver::profile_enabled() {
        eprintln!("[PHASE] press act {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
    }
    let report = crate::actions::take_report();
    outcome?;

    // What the document said belongs to the viewer is applied here rather than left out.
    //
    // This caller is the page, and the page's view *is* the document it holds: the day it is
    // showing has to move for the press to have done anything. It holds the result as text,
    // sends that text back to be saved, and the save restores the authored values - which is
    // how `guarded` has always worked on this path. The server's own path does the opposite
    // and keeps these against a session, because there the write is the file.

    // An event that only wrote values can be finished the way an edit is: ask the graph what
    // reads them, work those out, and serialize once. Anything that moved the document's shape
    // still takes the long way - serialize, parse again, resolve the lot - because an append or
    // a remove renames everything after it and the graph is describing the document as it was.
    //
    // Without a graph for this text, or with nothing reported, the long way is also what
    // happens, which is what happened before this existed and is never wrong.
    let viewers: Vec<String> = report
        .as_ref()
        .map(|changed| changed.view_state.iter().map(|(a, _)| a.clone()).collect())
        .unwrap_or_default();

    let folds_asked = report.as_ref().map(|changed| changed.folds.clone()).unwrap_or_default();
    let narrowings_asked = report.as_ref().map(|changed| changed.narrowings.clone()).unwrap_or_default();
    let calls_asked = report.as_ref().map(|changed| changed.calls.clone()).unwrap_or_default();
    // A change inside a template takes the long way, which reads the text again: the graph does
    // not lead from a template to what was made from it - see `read_again_from_its_text`.
    let in_a_template = report
        .as_ref()
        .is_some_and(|changed| resolver::lands_in_what_copies_are_made_from(&nodes, changed));
    let quick = report
        .filter(|changed| !in_a_template && !changed.structural && !changed.moved().is_empty())
        .and_then(|changed| {
            crate::document_cache::with_graph(&was, |graph| graph.nodes_to_work_out_again(&changed.moved()))
                .map(|to_redo| (changed, to_redo))
        })
        .and_then(|(changed, to_redo)| {
            if to_redo.is_empty() {
                return None;
            }
            if resolver::profile_enabled() {
                eprintln!("[PHASE] press changed {:?} and reaches {} values",
                          changed.fields, to_redo.len());
            }
            // What this works out again is recorded and added to the graph, never put in place
            // of what it held - replacing was tried, and a value reached but settled without
            // reading again came back with fewer sources, until two presses in the cascade
            // stopped reaching `quadrupled`. Adding is what covers a press that sends a lookup
            // somewhere new. See `Graph::merge`.
            let phase = std::time::Instant::now();
            let ((), reads) = crate::dependencies::recorded(|| {
                resolver::following_calendars_by(readers_held_for(&was), || {
                    resolver::resolve_specific_fields(&mut nodes, &to_redo.into_iter().collect())
                })
            });
            if resolver::profile_enabled() {
                eprintln!("[PHASE] press resolve {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
            }
            // Added to, never replaced - see `Graph::merge`. Under the text this started from, not
            // the one it produced: `finish_update_with` moves the whole entry onto the new text,
            // and moving it discards whatever was already held there. The edit path has always
            // done it this way round.
            crate::document_cache::add_to_graph(&was, reads);
            let phase = std::time::Instant::now();
            let text = FileOperations::serialize_nodes(&nodes).ok()?;
            if resolver::profile_enabled() {
                eprintln!("[PHASE] press serialize {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
            }
            Some(text)
        });

    if resolver::profile_enabled() {
        eprintln!("[PHASE] press took the {} way", if quick.is_some() { "short" } else { "long" });
    }
    // The long way parses the new text and works it out, recording as an open does - and then
    // `finish_update_with` moves the old entry onto that text, graph and all, over the new one.
    // So the new graph is taken out first and put back after. See `newentry`.
    let (text, nodes, worked_out_whole) = match quick {
        Some(text) => (text, nodes, None),
        None => {
            let (text, nodes) = as_its_text_reads(&nodes)?;
            let fresh = crate::document_cache::take_graph(&text);
            (text, nodes, Some(fresh))
        }
    };
    let asked = crate::actions::Changed {
        folds: folds_asked,
        narrowings: narrowings_asked,
        calls: calls_asked,
        ..Default::default()
    };
    let to_fold = folds_to_do(Some(&asked), &nodes);
    let to_narrow = narrowings_to_do(Some(&asked), &nodes);
    let to_call = calls_to_do(Some(&asked), &nodes);
    let phase = std::time::Instant::now();
    let done = finish_update_with(&was, text, nodes, baseline, None, None, None).map(|mut update| {
        if let Some(fresh) = worked_out_whole {
            replace_graph(&update.text, fresh);
        }
        update.view_state = viewers;
        update.folds = to_fold;
        update.narrowings = to_narrow;
        update.calls = to_call;
        update
    });
    if resolver::profile_enabled() {
        eprintln!("[PHASE] press finish {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
    }
    done
}

/// A guarded field and the value the document authored for it.
///
/// `value` absent means the override existed only in this session and should not be written
/// at all.
#[derive(serde::Deserialize)]
pub struct GuardedRevert {
    pub path: String,
    #[serde(default)]
    pub value: Option<OverseerValue>,
}

/// What a write should leave in the file, once the viewer's own values are taken back out.
pub struct WhatToWrite {
    /// The text for the file: the viewer's values removed, what the document authored restored.
    pub text: String,
    /// False when nothing but the viewer moved. The file is already right, and writing it would
    /// make an undo step out of nothing and a commit out of somebody looking.
    pub worth_writing: bool,
    /// What belonged to the viewer, for the caller to keep against their session.
    pub viewers: Vec<(String, OverseerValue)>,
}

/// Take the report an action left, and settle the viewer's values out of the text to be written.
///
/// An action writes a field the document marks `mutable="guarded"` like any other, because
/// whoever asked for it is looking at the result and the day has to move. It is the *file* that
/// must not have it. So the report says which addresses were the viewer's, those are put back to
/// what the document authored - read by parsing the text as it stood, since the authored value is
/// wanted rather than the worked-out one - and the caller is told whether anything is left worth
/// writing at all.
///
/// Shared because both hosts have to agree about it. The server had this inside its own edit
/// path, and a second copy written for the desktop would be a second set of rules about what
/// reaches a file.
pub fn settle_the_viewers_values(
    serialized: String,
    as_it_stood: &str,
    already_the_viewers: &[String],
    report: Option<&crate::actions::Changed>,
    tree: Option<&mut [OverseerNode]>,
) -> WhatToWrite {
    let reported: Vec<(String, OverseerValue)> =
        report.map(|r| r.view_state.clone()).unwrap_or_default();

    // A press that moved nothing but the viewer leaves the file alone entirely: no write, no
    // undo point, nothing for the backup to commit. So does one where nothing ran that could
    // change anything - an `if` that let nothing through. Writing that anyway sent the text out
    // through the reverts below, and a grid's cell set only for the viewer came back as an empty
    // `- A1 { }`.
    let only_the_viewers = report.is_some_and(|r| {
        !r.acted || (!reported.is_empty() && r.fields.is_empty() && !r.structural)
    });

    // Everything this viewer holds, not only what this action happened to move.
    //
    // That distinction was a data loss. The document is worked out with the viewer's values
    // applied, because that is the day they are looking at - so those values are in the text
    // whatever the action was. Stripping only the addresses the action reported meant the next
    // unrelated write carried the rest into the file: navigate two days back, then record
    // anything at all, and `showing (mutable="guarded") = $(today())` was replaced in the
    // document by the literal day one person happened to be looking at. The formula was gone,
    // and with it every other viewer's idea of today.
    let mut named: Vec<String> = already_the_viewers.to_vec();
    for (address, _) in &reported {
        if !named.contains(address) {
            named.push(address.clone());
        }
    }

    let text = if only_the_viewers || named.is_empty() {
        serialized
    } else {
        // From the tree the text was serialized from, when the caller has it: reading the text
        // again works the whole document out - see `without_the_viewers_values_in`.
        tree.and_then(|nodes| without_the_viewers_values_in(nodes, as_it_stood, &named))
            .or_else(|| without_the_viewers_values(&serialized, as_it_stood, &named))
            .unwrap_or(serialized)
    };
    WhatToWrite { text, worth_writing: !only_the_viewers, viewers: reported }
}

thread_local! {
    static SHOWN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static SHOWN_READING: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The version of the text the caller is showing, for the change it is about to send to be
/// described against - see `change_document`. Held until the guard goes.
///
/// Said around the call rather than passed to it, because every change a caller sends goes through
/// the same few functions, and those have callers that hold no document - the bot, the tests.
pub fn describing_for(shown: Option<String>) -> Showing {
    let before = SHOWN.with(|s| s.replace(shown));
    Showing { before }
}

pub struct Showing {
    before: Option<String>,
}

impl Drop for Showing {
    fn drop(&mut self) {
        let before = self.before.take();
        SHOWN.with(|s| *s.borrow_mut() = before);
    }
}

/// What the files the caller's document mounts said when it was last answered - its `read_from` -
/// for a catch-up to be described against the document as it was worked out then, when only a
/// mounted file has moved since. Held until the guard goes, as `describing_for` holds the text.
pub fn reading_for(shown: Option<String>) -> ShowingReads {
    let before = SHOWN_READING.with(|s| s.replace(shown.filter(|s| !s.is_empty())));
    ShowingReads { before }
}

pub struct ShowingReads {
    before: Option<String>,
}

impl Drop for ShowingReads {
    fn drop(&mut self) {
        let before = self.before.take();
        SHOWN_READING.with(|s| *s.borrow_mut() = before);
    }
}

/// Make one change to a document on disk, and answer with what the caller should now show.
///
/// The page used to send the whole document back with every change and have that text written
/// over the file. Whatever else had written in between - the bot recording a meal, another tab -
/// was gone, and nothing said so. This reads what the file says now, applies the one change to
/// that, and writes it: the way `/v1` has always worked, and the reason the bot cannot lose a
/// change it did not make.
///
/// `work` may be run more than once, each time on the document as it then stands - see
/// `until_nothing_moved`.
///
/// It also means the document never travels upward. Sending one back measured about 5.5 seconds
/// on a large one, against 250 KB of text coming the other way, and that was on every change.
fn change_document(
    path: &str,
    document: &str,
    session: &str,
    work: impl FnMut(&mut Vec<OverseerNode>) -> Result<()>,
) -> Result<ResolvedUpdate> {
    change_or_look(path, document, session, true, work)
}

/// What the caller should show of a document something else has written since it last heard,
/// described against the text it holds - see `describing_for` - and never written.
///
/// A change that changes nothing: the page asks for this when it is told the file moved - see
/// `watch` - and it is answered the way an edit is, so the page takes it the way it takes one.
/// Worked out as this viewer sees it, so what is theirs comes back as they left it.
pub fn catch_up_at(path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let as_it_stands = crate::writelock::read_to_string(path)
        .map_err(|e| OverseerError::IoError(format!("could not read the document: {}", e)))?;
    let mut update = change_or_look(path, document, session, false, |_| Ok(()))?;
    // Said the way a write says it, for a later save to be checked against the file as it is now.
    if update.text != as_it_stands {
        update.file_text = Some(as_it_stands);
    }
    Ok(update)
}

/// Run what a document says to do each time it is opened: the `on load` of each of its top-level
/// nodes, in order, for this viewer.
///
/// Opening a document must never write it - the bot, another tab and the backup would all see a
/// change nobody made - so it is run the way a catch-up looks, and the file is not written
/// whatever happens. What it may change is what is the viewer's: fields marked
/// `mutable="guarded"`, kept against the session as a press keeps them. An `on load` that writes
/// anything else is refused whole, so the page is never shown a value the file does not hold.
/// Nothing of it is a step to take back.
///
/// Only the page asks for this, when it opens a document; a save, a catch-up and the bot's door
/// never run it.
pub fn run_on_load_at(path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    run_for_the_viewer_at(path, document, session, "load", "opening a document never writes it", None)
}

/// Run one tick of a document's clock: the `on tick` of each top-level node the page names, for
/// this viewer.
///
/// The clock is the page's, and runs only while the document is open in it. A tick is held to
/// what `on load` is held to, and for more reason: a tick that wrote the file would write it every
/// few hundred milliseconds for as long as any page had it open, each open page would step it
/// again, and each step would be one more to take back. So it may change only what is the
/// viewer's, and each viewer's clock moves their own state.
pub fn run_on_tick_at(path: &str, document: &str, session: &str, owners: &[String]) -> Result<ResolvedUpdate> {
    run_for_the_viewer_at(
        path,
        document,
        session,
        "tick",
        "a tick never writes the document",
        Some(owners),
    )
}

/// Run `event` on the top-level nodes that carry it - those of `only`, where it says - for this
/// viewer alone, never writing the file. See `run_on_load_at`.
fn run_for_the_viewer_at(
    path: &str,
    document: &str,
    session: &str,
    event: &str,
    because: &str,
    only: Option<&[String]>,
) -> Result<ResolvedUpdate> {
    let as_it_stands = crate::writelock::read_to_string(path)
        .map_err(|e| OverseerError::IoError(format!("could not read the document: {}", e)))?;
    let mut update = change_or_look(path, document, session, false, |nodes| {
        let owners: Vec<Vec<String>> = nodes
            .iter()
            .filter(|n| n.children.iter().any(|c| c.node_type == "on" && c.name == event))
            .filter(|n| only.is_none_or(|only| only.iter().any(|name| n.name == *name)))
            .map(|n| vec![n.name.to_string()])
            .collect();
        for owner in owners {
            // An unnamed container is no step of any address, so nothing could say which one ran.
            if owner[0].is_empty() {
                return Err(OverseerError::ValidationError(format!(
                    "on {} stands on a top-level node with a name",
                    event
                )));
            }
            crate::actions::ActionExecutor::execute_event(nodes, &owner, event)?;
            if crate::actions::wrote_the_document() {
                return Err(OverseerError::ValidationError(format!(
                    "on {} in '{}' may write only fields marked mutable=\"guarded\": {}",
                    event,
                    owner.join("/"),
                    because
                )));
            }
        }
        Ok(())
    })?;
    if update.text != as_it_stands {
        update.file_text = Some(as_it_stands);
    }
    Ok(update)
}

/// Where the time a change takes goes, with OVERSEER_PROFILE=1: each mark prints how long since
/// the last, under the door's own label.
///
/// A phase that read the parts of a list says so too - see `PartsRead`.
pub(crate) struct Phases {
    label: &'static str,
    since: std::time::Instant,
    parts: PartsRead,
}

impl Phases {
    pub(crate) fn new(label: &'static str) -> Self {
        Phases { label, since: std::time::Instant::now(), parts: PartsRead::now() }
    }

    pub(crate) fn mark(&mut self, what: &str) {
        if resolver::profile_enabled() {
            let parts = PartsRead::now();
            eprintln!(
                "[PHASE] {} {} {:.1} ms{}",
                self.label,
                what,
                self.since.elapsed().as_secs_f64() * 1000.0,
                parts.since(&self.parts)
            );
            self.parts = parts;
        }
        self.since = std::time::Instant::now();
    }
}

/// What has been read of the parts of lists so far: the parts parsed, those of them parsed only
/// to be summarised, the summaries read from disk and made, the time making them took and the
/// entries made from their template for them. Told apart under `OVERSEER_PROFILE`, since an open
/// that reads a tracker's History whole and one that reads none of it can take the same formulas
/// and differ by seconds.
///
/// Counted across the process: what two requests at once read is told of both.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PartsRead {
    parsed: usize,
    to_summarise: usize,
    from_disk: usize,
    made: usize,
    making_micros: u64,
    entries_made: usize,
}

impl PartsRead {
    pub(crate) fn now() -> Self {
        PartsRead {
            parsed: crate::parts::parts_parsed(),
            to_summarise: crate::parts::parts_parsed_to_summarise(),
            from_disk: crate::partsums::summaries_from_disk(),
            made: crate::partsums::summaries_made(),
            making_micros: crate::partsums::making_micros(),
            entries_made: crate::partsums::entries_made(),
        }
    }

    /// What was read since `before`, as a clause to follow a phase's time; nothing when nothing was.
    pub(crate) fn since(&self, before: &PartsRead) -> String {
        if self == before {
            return String::new();
        }
        let to_summarise = self.to_summarise - before.to_summarise;
        format!(
            ", parts parsed {} ({} to draw or write, {} only to summarise), summaries {} from disk, {} made in {:.1} ms from {} entries made from their template",
            self.parsed - before.parsed,
            (self.parsed - before.parsed).saturating_sub(to_summarise),
            to_summarise,
            self.from_disk - before.from_disk,
            self.made - before.made,
            (self.making_micros - before.making_micros) as f64 / 1000.0,
            self.entries_made - before.entries_made
        )
    }
}

/// What a change to a document starts from, on either door: the file as it stands, what this
/// viewer holds of their own, and the document as they last saw it - with the clock, the lists
/// they read further down, and the file itself held until the change is done.
///
/// The doors differ in what they do with it - the page's instructions describe an answer against
/// what the page shows, `/v1` writes go the long way when what they touch is out of view - but
/// not in where they start, and a decision made here is made for both.
pub(crate) struct Opened {
    pub as_it_stood: String,
    /// What this viewer has moved of the fields the document marks theirs.
    pub looking_at: std::collections::HashMap<String, OverseerValue>,
    pub held_for_the_viewer: Vec<String>,
    /// The text the document as this viewer last saw it is held under, when it still describes
    /// the file and what they hold - see `viewstate::worked_out`.
    pub viewers_text: Option<String>,
    /// Kept for as long as the caller keeps this: the lock, the lists read further, the clock.
    pub holding: Holding,
}

/// The other files a change was found to write - see `until_nothing_moved`.
#[derive(Default)]
pub(crate) struct Reaching {
    files: std::cell::RefCell<Vec<std::path::PathBuf>>,
    /// Whether nothing was written because one of them was busy, or had moved on.
    again: std::cell::Cell<bool>,
}

/// Make a change, and make it again from the start while a file it writes along with its document
/// moves on before it can be written: a mounted file, or a part, that something else writes too.
///
/// Which files those are is only known once the change has been worked out, and by then the
/// document is held; waiting for another file then, two documents that mount each other would
/// wait for each other for ever. So it is not waited for: everything is let go of, and the next
/// round takes the files the last one reached together with the document, before it reads any of
/// them. That round can only be put off by a file not reached before, or by something outside the
/// server, so few are needed, and the last one's refusal is the answer.
pub(crate) fn until_nothing_moved<T, E>(
    mut change: impl FnMut(&Reaching) -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    const ROUNDS: usize = 6;
    let reaching = Reaching::default();
    for _ in 1..ROUNDS {
        let done = change(&reaching);
        if !reaching.again.take() {
            return done;
        }
    }
    change(&reaching)
}

/// Hold every other file a change writes until it is written, and make sure each still stands as
/// it did when what is to be written there was made. Nothing is written anywhere before this.
fn hold_what_is_reached(
    to: &WriteFor,
    writes: &[crate::actions::MountWrite],
    wrote_itself: bool,
) -> std::result::Result<Vec<crate::writelock::Held>, NotWritten> {
    use crate::actions::Cannot;
    let named = |write: &crate::actions::MountWrite| {
        std::path::Path::new(&write.file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let document = crate::writelock::known_by(to.path);
    let ahead = to.reaching.files.borrow().clone();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut held = Vec::new();
    let mut moved = None;
    for write in writes {
        let file = crate::writelock::known_by(std::path::Path::new(&write.file));
        // One text for each file, or the last written is all that is left of them.
        if write.cannot == Some(Cannot::Clash) || files.contains(&file) || (wrote_itself && file == document) {
            return Err(NotWritten::Refused(format!(
                "this changes '{}' in two places that say different things of it, so nothing was written",
                named(write)
            )));
        }
        if file != document && !ahead.contains(&file) {
            match crate::writelock::try_lock(&file) {
                Some(lock) => held.push(lock),
                None => moved = Some(named(write)),
            }
        }
        let stands = || crate::actions::mount_stamp(&write.file);
        if write.cannot == Some(Cannot::Moved) || write.read_at.iter().any(|was| *was != stands()) {
            moved = Some(named(write));
        }
        files.push(file);
    }
    let Some(moved) = moved else { return Ok(held) };
    let mut reached = to.reaching.files.borrow_mut();
    for file in files {
        if !reached.contains(&file) {
            reached.push(file);
        }
    }
    to.reaching.again.set(true);
    Err(NotWritten::Refused(format!(
        "'{}' kept being changed while this change to it was being worked out, and writing it would lose that, so nothing was written. Try it again.",
        moved
    )))
}

/// What an `Opened` holds while the change runs. Dropped in this order: the locks first.
pub(crate) struct Holding {
    _held: Vec<crate::writelock::Held>,
    _more: crate::resolver::ReadingMore,
    _clock: crate::formula_evaluator::ClockPin,
}

impl Opened {
    /// `document` is the name the viewer's state is kept under; `writing` takes the lock, which a
    /// look does not, waiting on nobody - and those of the files `reaching` says the change writes.
    pub(crate) fn open(
        path: &std::path::Path,
        document: &str,
        session: &str,
        writing: bool,
        reaching: &Reaching,
    ) -> Result<Opened> {
        // One reading of the clock for all of it - see `FormulaEvaluator::pin_the_clock`.
        let clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
        // As far down its lists as this viewer asked to read, or the change would answer with
        // them narrowed back to the document's window.
        let more = crate::viewstate::reading_more(session, document);
        // A change holds the document from this reading to its write: another write starting from
        // this same text would be written over by this one, or write over it - see `writelock`.
        let held = if writing {
            let others = reaching.files.borrow();
            crate::writelock::lock_all(std::iter::once(path).chain(others.iter().map(|file| file.as_path())))
        } else {
            Vec::new()
        };
        // What this change takes out of the cache is what it works on - see `document_cache::Taken`.
        crate::document_cache::taking_afresh();
        let as_it_stood = crate::writelock::read_to_string(path)
            .map_err(|e| OverseerError::IoError(format!("could not read the document: {}", e)))?;
        // Worked out as this viewer sees it, or a second press on a day button would start from
        // what the file says again and never get past the first step back.
        let looking_at = crate::viewstate::overlay(session, document);
        let held_for_the_viewer: Vec<String> = looking_at.keys().cloned().collect();
        // Where the document as this viewer last saw it is held. It is theirs, so it is taken
        // whether this writes or not, and put back under whatever the answer is. A press that
        // did not look here worked the whole document out again on every press after the first
        // on a board of guarded cells.
        let viewers_text = (!looking_at.is_empty())
            .then(|| crate::viewstate::worked_out_as(session, document, &version_of(&as_it_stood)))
            .flatten();
        Ok(Opened {
            as_it_stood,
            looking_at,
            held_for_the_viewer,
            viewers_text,
            holding: Holding { _held: held, _more: more, _clock: clock },
        })
    }
}

/// What landed inside a mount, which is another file's and is written there - or refused, before
/// anything is written anywhere. Nothing, for a change that writes nothing.
pub(crate) fn mounts_to_write(
    nodes: &[OverseerNode],
    report: Option<&crate::actions::Changed>,
    writing: bool,
) -> std::result::Result<Vec<crate::actions::MountWrite>, String> {
    if !writing {
        return Ok(Vec::new());
    }
    let through_mounts = crate::actions::mounts_written(nodes, report);
    refuse_writing_through(&through_mounts)?;
    Ok(through_mounts)
}

/// What belongs in a part goes there, worked out from what the write left - see `parts` - added
/// to what is written through mounts, or refused. Whether there was any.
pub(crate) fn parts_to_write(
    nodes: &mut [OverseerNode],
    report: Option<&crate::actions::Changed>,
    path: &std::path::Path,
    writing: bool,
    through_mounts: &mut Vec<crate::actions::MountWrite>,
) -> std::result::Result<bool, String> {
    if !writing {
        return Ok(false);
    }
    let through_parts = crate::parts::written(nodes, report);
    refuse_writing_parts(path, &through_parts)?;
    let any = !through_parts.is_empty();
    through_mounts.extend(through_parts);
    Ok(any)
}

/// Who and what a settled change is written for - see `write_settled`.
pub(crate) struct WriteFor<'a> {
    pub path: &'a std::path::Path,
    /// The document as whoever asked named it, for what a refusal says.
    pub named: &'a str,
    /// The viewer's state is kept under this name, and this session.
    pub viewer: &'a str,
    pub session: &'a str,
    pub as_it_stood: &'a str,
    pub held_for_the_viewer: &'a [String],
    pub writing: bool,
    /// The round of `until_nothing_moved` this is.
    pub reaching: &'a Reaching,
}

/// What `write_settled` wrote.
pub(crate) struct Written {
    /// Whether the document's own file was written.
    pub wrote: bool,
    /// The text the file was written with, the viewer's values taken back out.
    pub text: String,
    /// Whether the document worked out holds anything of this viewer's, and so describes their
    /// text rather than the file's.
    pub theirs: bool,
}

/// Write a settled change, the same way on both doors: the viewer's values set aside, who may
/// write asked, the size checked, what went through mounts and parts written, the file written,
/// one step to take back.
///
/// The viewer's values are taken back out of the text and kept against their session instead:
/// the action wrote them because the answer has to show the day that was asked for, and it is the
/// file that must not have them. A press that moved nothing else leaves the file alone - no write,
/// no undo point, nothing for the backup to commit.
///
/// Who may write is asked once it is known the file will change, and before anything is written
/// anywhere, mounts included, so a refused press leaves nothing behind. A press that only moves
/// what the viewer is looking at is for anyone who may read the document.
pub(crate) fn write_settled(
    to: &WriteFor,
    serialized: &str,
    report: Option<&crate::actions::Changed>,
    through_mounts: Vec<crate::actions::MountWrite>,
    nodes: &mut [OverseerNode],
) -> std::result::Result<Written, NotWritten> {
    let settled = settle_the_viewers_values(
        serialized.to_string(),
        to.as_it_stood,
        to.held_for_the_viewer,
        report,
        Some(&mut *nodes),
    );
    let wrote = to.writing && settled.worth_writing && settled.text != to.as_it_stood;
    let allowed = !wrote || crate::access::may(to.path, crate::access::Need::Edit);
    if !allowed {
        return Err(NotWritten::ReadOnly);
    }
    refuse_outgrowing(to.named, to.path, wrote.then_some(settled.text.as_str()), &through_mounts)
        .map_err(NotWritten::Refused)?;
    // Everything here that writes a document waits its turn - see `writelock` - but a sync, or an
    // editor open on the file, does not, and a change is worked out for as long as the document is
    // large. The text it was worked out from is written whole, so what came meanwhile was lost.
    if wrote && std::fs::read_to_string(to.path).is_ok_and(|now| now != to.as_it_stood) {
        return Err(NotWritten::Refused(format!(
            "'{}' was changed outside Overseer while this change was being worked out, and writing it would lose that, so nothing was written. Try it again.",
            to.named
        )));
    }
    let _others = hold_what_is_reached(to, &through_mounts, wrote)?;
    let theirs = !to.held_for_the_viewer.is_empty() || !settled.viewers.is_empty();
    for (address, value) in settled.viewers {
        crate::viewstate::set(to.session, to.viewer, &address, value);
    }
    let along = write_through_mounts(to.path, through_mounts).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => NotWritten::ReadOnly,
        kind => NotWritten::Failed(std::io::Error::new(
            kind,
            format!("could not write what '{}' mounts: {}", to.named, e),
        )),
    })?;
    crate::parts::restamp(nodes, &along.files);
    if wrote {
        if let Err(not) = write_keeping_a_step_back(to.path, to.named, &settled.text, allowed) {
            along.put_back();
            return Err(match not {
                NotWritten::Failed(e) => NotWritten::Failed(std::io::Error::new(
                    e.kind(),
                    format!("could not replace '{}': {}", to.named, e),
                )),
                other => other,
            });
        }
    }
    one_step_with(to.path, wrote, to.as_it_stood, &along.files);
    Ok(Written { wrote, text: settled.text, theirs })
}

fn change_or_look(
    path: &str,
    document: &str,
    session: &str,
    writing: bool,
    mut work: impl FnMut(&mut Vec<OverseerNode>) -> Result<()>,
) -> Result<ResolvedUpdate> {
    until_nothing_moved(|reaching| change_or_look_once(path, document, session, writing, reaching, &mut work))
}

fn change_or_look_once(
    path: &str,
    document: &str,
    session: &str,
    writing: bool,
    reaching: &Reaching,
    work: impl FnOnce(&mut Vec<OverseerNode>) -> Result<()>,
) -> Result<ResolvedUpdate> {
    let mut phase = Phases::new("change");
    let Opened { as_it_stood, looking_at, held_for_the_viewer, viewers_text, holding: _holding } =
        Opened::open(std::path::Path::new(path), document, session, writing, reaching)?;
    // The text the cache holds the document worked on under, and its graph with it.
    let held_as: &str = viewers_text.as_deref().unwrap_or(&as_it_stood);
    // The document as it was last worked out, for exactly this text - taken, not copied. Parsing
    // and resolving it again produces the same thing and costs what opening it cost, which on
    // tasks.os was most of the second every edit took; the cache is keyed by the text, so a hit
    // means the file has not moved since, and the graph for it is held under the same key.
    //
    // Copied instead when nothing is written: a catch-up is asked for by every page open on the
    // document at once, the moment something writes it, and a press made meanwhile arrives beside
    // them. Whichever came second found the document taken and worked it all out again - over two
    // seconds on the project tracker, against a fiftieth of that for the copy.
    let held = match (looking_at.is_empty(), writing) {
        (true, true) => take_worked_out(&as_it_stood),
        (true, false) => crate::document_cache::copy_nodes(&as_it_stood),
        (false, _) => viewers_text.as_deref().and_then(take_worked_out),
    };
    // The text the caller is showing, when it said and that is not the text the file holds. The
    // caller applies the answer to what it holds, by child index, so that is what the answer has
    // to be described against: something else wrote since it last heard - the bot, through this
    // same server, which leaves its own document held for the file's text. Described against
    // that, the page's change was applied to a tree without the bot's entry in it.
    let shown_elsewhere: Option<Option<String>> = SHOWN
        .with(|s| s.borrow().clone())
        .filter(|shown| *shown != version_of(&as_it_stood))
        .map(|shown| text_of_version(path, &shown));
    let shown_reading = SHOWN_READING.with(|s| s.borrow().clone());
    // What the change is described against, which needs a copy: the one copy this makes. It was
    // two, one to describe against and another to work on.
    let mut baseline = match &shown_elsewhere {
        // The page is showing what this viewer was last answered with, which is the document just
        // taken: taken, it is no longer held to be copied, and is owed back.
        Some(shown) if held.is_some() && viewers_text.is_some() && *shown == viewers_text => Baseline {
            put_back: true,
            copy: held.as_ref().map(|(nodes, _)| nodes.clone()),
            text: held_as.to_string(),
        },
        // The document worked out for the caller's text, if it is still held, or kept since the
        // file moved on from it, or failing both worked out again from that text - see
        // `worked_out_again_as_shown`. If none of them will do, there is nothing to describe
        // against, and the caller is sent the whole document.
        Some(shown) => Baseline {
            put_back: false,
            copy: shown.as_deref().and_then(|shown| {
                baseline_copy(shown)
                    .or_else(|| crate::document_cache::superseded_for(shown, shown_reading.as_deref()))
                    .or_else(|| {
                        (looking_at.is_empty() && crate::watch::listened(std::path::Path::new(path)))
                            .then(|| worked_out_again_as_shown(shown, shown_reading.as_deref()))
                            .flatten()
                    })
            }),
            text: shown.clone().unwrap_or_default(),
        },
        None => Baseline {
            put_back: held.is_some() && (writing || viewers_text.is_some()),
            copy: match &held {
                Some((nodes, _)) => Some(nodes.clone()),
                None => baseline_copy(&as_it_stood),
            },
            text: held_as.to_string(),
        },
    };
    // The caller holds this text, but worked out from what a file it mounts said before - the
    // bot added a food to the catalogue the food tracker mounts. The document held for the text
    // now is the newer one, or none at all, so the caller is described against the tree it was
    // shown, while that is still kept; failing that it is sent the whole document.
    let behind_its_mounts = match (&shown_reading, &shown_elsewhere) {
        (Some(reading), None) => {
            let held_reads = baseline.copy.as_deref().map(|n| reads_version(&crate::actions::mounts_held(n)));
            held_reads.as_deref() != Some(reading.as_str())
        }
        _ => false,
    };
    if behind_its_mounts {
        baseline.copy = shown_reading
            .as_deref()
            .and_then(|reading| crate::document_cache::worked_out_from(&as_it_stood, reading));
        baseline.put_back = false;
    }
    // Brought up to the moment before anything reads it - see `catch_up_with_the_clock`. After the
    // copy above, so what moved with the clock is part of what the caller is told.
    let caught_up = held.and_then(|(mut held, worked_out_in)| {
        catch_up_with_the_clock(held_as, &mut held, worked_out_in).map(|()| held)
    });
    let from_the_cache = caught_up.is_some();
    let mut nodes = match caught_up {
        Some(held) => held,
        None if !looking_at.is_empty() => {
            resolve_selective(as_it_stood.clone(), held_for_the_viewer.clone(), Some(looking_at))?
        }
        None => load_document(as_it_stood.clone())?,
    };
    // Worked out for the viewer the long way: nothing is held under the text it was worked out
    // for, so there is no graph to follow and nothing to move onto the answer's text.
    let held_as: &str = if from_the_cache { held_as } else { &as_it_stood };
    phase.mark("load");

    let _reporting = crate::actions::reporting_ends_here();
    crate::actions::start_reporting_and_settling();
    // Worked out plainly - from the cache or opened just now, which caches it - or taken from where
    // this viewer's is held, so the graph held with it describes it, and a change of shape can be
    // followed through the graph. Not when it was worked out for a viewer the long way.
    let _following = (held_for_the_viewer.is_empty() || from_the_cache)
        .then(|| crate::actions::follow_against(held_as));
    // The baseline is a copy of the very tree the work starts from when that came out of the cache
    // for this text, as this viewer sees it: lent to the work, a press that has to be run again
    // starts from it rather than every press copying the document first - see
    // `actions::holding_the_start`. It was copied before the clock was caught up, which does not
    // matter: a press run again is worked out whole before it runs.
    let start_is_the_baseline =
        from_the_cache && !behind_its_mounts && (shown_elsewhere.is_none() || baseline.put_back);
    let whole_before = resolver::times_worked_out_whole();
    let lent = crate::actions::holding_the_start(if start_is_the_baseline { baseline.copy.take() } else { None });
    let worked = work(&mut nodes);
    if let Some(start) = lent.give_back() {
        baseline.copy = Some(start);
    }
    worked?;
    let report = crate::actions::take_report();
    phase.mark("work");

    // What was written changes what derives from it, and the caller is about to be shown it -
    // but working the whole document out again to find out costs as much as opening it did. The
    // graph already knows what reads what, so it is asked instead, exactly as the press path
    // asks it. On tasks.os that was most of a second per edit.
    //
    // An entry made or taken out is followed through the graph as well - see `follow_the_shape`.
    // The long way when the graph cannot say: the shape moved some other way, or a list showing
    // only part of itself moved. Also when there is no graph for this text, which is what happens
    // when the document was worked out for a viewer rather than plainly. Never wrong, only slower.
    //
    // And not at all when nothing ran that could change it: a press that only opens a field for
    // editing is answered as soon as the field is found.
    let ran_nothing = report.as_ref().is_some_and(|changed| !changed.acted);

    // Nothing ran that could change it, and the caller holds this very document - it is what the
    // baseline is. So the answer is that nothing changed, and which field to open, without
    // writing the document out and comparing it with itself: that was most of what such a press
    // still cost on tasks.os once nothing was worked out again.
    if ran_nothing
        && held_for_the_viewer.is_empty()
        && shown_elsewhere.is_none()
        && !behind_its_mounts
        && baseline.copy.is_some()
    {
        // Read from what the tree was taken out with: nothing ran that could change it.
        let reads = from_the_cache
            .then(|| crate::document_cache::reads_as_taken(held_as, &nodes, &[]))
            .flatten()
            .unwrap_or_else(|| crate::actions::mounts_held(&nodes));
        crate::watch::reads(std::path::Path::new(path), &reads);
        let answer = ResolvedUpdate {
            read_from: reads_version(&reads),
            start_editing: field_to_edit(report.as_ref(), &nodes),
            folds: folds_to_do(report.as_ref(), &nodes),
            narrowings: narrowings_to_do(report.as_ref(), &nodes),
            calls: calls_to_do(report.as_ref(), &nodes),
            text: as_it_stood,
            version: String::new(),
            file_version: None,
            changes: Some(Vec::new()),
            nodes: None,
            view_state: Vec::new(),
            wrote: false,
            file_text: None,
            emptied: Vec::new(),
        };
        // What goes back into the cache is what was worked on, not the baseline: the baseline was
        // copied before the clock was caught up, and held again without a minute it made the next
        // press - a second fold a moment later - pay the whole catch-up again. Nothing that ran
        // changed the tree, so it is the document as it stands this minute, under the file's text
        // (no viewer's values come this way).
        if from_the_cache && baseline.put_back {
            baseline.copy = None;
            crate::document_cache::own_nodes_as_taken(&answer.text, nodes, Some(this_minute()), &[]);
        }
        return Ok(answer);
    }
    let mut through_mounts =
        mounts_to_write(&nodes, report.as_ref(), writing).map_err(OverseerError::ValidationError)?;
    let mut wrote_through = !through_mounts.is_empty();
    // A template changed along with a mount or a part: read again once those are written.
    let owed_a_reading = writing && owes_a_reading_once_written(&nodes, report.as_ref());
    let mut worked_out_whole = settle_after_change(&mut nodes, held_as, report.as_ref());
    wrote_through |= parts_to_write(&mut nodes, report.as_ref(), std::path::Path::new(path), writing, &mut through_mounts)
        .map_err(OverseerError::ValidationError)?;
    phase.mark("settle");

    let serialized = FileOperations::serialize_nodes(&nodes)
        .map_err(|e| OverseerError::SerializationError(format!("could not serialize: {}", e)))?;
    phase.mark("serialize");

    let written = write_settled(
        &WriteFor {
            path: std::path::Path::new(path),
            named: document,
            viewer: document,
            session,
            as_it_stood: &as_it_stood,
            held_for_the_viewer: &held_for_the_viewer,
            writing,
            reaching,
        },
        &serialized,
        report.as_ref(),
        through_mounts,
        &mut nodes,
    )
    .map_err(|not| match not {
        NotWritten::ReadOnly => {
            OverseerError::IoError(format!("could not write the document: {}", crate::access::READ_ONLY))
        }
        NotWritten::Refused(why) => OverseerError::Refused(why),
        NotWritten::Failed(e) => OverseerError::IoError(e.to_string()),
    })?;
    let wrote = written.wrote;
    phase.mark("write");
    if owed_a_reading {
        if let Some(whole) = read_again_once_written(&mut nodes, &serialized) {
            worked_out_whole = Some(whole);
        }
        phase.mark("read again");
    }

    // The caller is shown what it asked for, viewer's values and all. Only the file goes
    // without - and it is told so, because it holds the baseline a later save is checked
    // against and has no other way to learn that this write moved the file.
    let (to_edit, to_fold, to_narrow, to_call) = timed("found what the page is to open", || {
        (
            field_to_edit(report.as_ref(), &nodes),
            folds_to_do(report.as_ref(), &nodes),
            narrowings_to_do(report.as_ref(), &nodes),
            calls_to_do(report.as_ref(), &nodes),
        )
    });
    // Held now, and current: brought up to the minute before the change, or opened in it. Not for
    // a document worked out as one viewer sees it the long way, which was never brought up to the
    // minute through the graph; one taken from where that viewer's is held was.
    let worked_out_in = (held_for_the_viewer.is_empty() || from_the_cache).then(this_minute);
    // The tree taken out of the cache, changed only by writing values and making entries: worked
    // out only where the change reached, never whole, nothing written to a mount or a part,
    // nothing read again. What it was measured as when it was put in still holds, but for the
    // lists that gained entries - see `document_cache::own_nodes_as_taken`. Each entry made is
    // found by its list, named the way the report names it.
    let as_taken: Option<Vec<(Vec<usize>, String)>> = (from_the_cache
        && !wrote_through
        && !owed_a_reading
        && resolver::times_worked_out_whole() == whole_before)
        .then(|| report.as_ref().and_then(|changed| changed.entries_made()))
        .flatten()
        .and_then(|made| {
            made.into_iter()
                .map(|(list, entry)| {
                    crate::addressing::indices_at_path(&nodes, list).map(|place| (place, entry.to_string()))
                })
                .collect()
        });
    let reads = timed("files read", || {
        as_taken
            .as_ref()
            .and_then(|made| crate::document_cache::reads_as_taken(held_as, &nodes, made))
            .unwrap_or_else(|| crate::actions::mounts_held(&nodes))
    });
    crate::watch::reads(std::path::Path::new(path), &reads);
    // The baseline is the tree for the text the file held until now, as anyone else was shown
    // it - not a viewer's own, nor one from before the caller's mounts moved - and a page that
    // listens still shows it, and is about to catch up from it.
    let keep_before = wrote
        && shown_elsewhere.is_none()
        && !behind_its_mounts
        && held_for_the_viewer.is_empty()
        && crate::watch::listened(std::path::Path::new(path));
    let mut update =
        finish_update_with(held_as, serialized, nodes, baseline.used(), worked_out_in, keep_before.then_some(path), as_taken)?;
    update.read_from = reads_version(&reads);
    if let Some(fresh) = worked_out_whole {
        replace_graph(&update.text, fresh);
    }
    // The answer holds this viewer's values, and the cache now holds it under its text: the next
    // press, tick or open starts from there - see `viewstate::worked_out`.
    let file_now = if wrote { &written.text } else { &as_it_stood };
    timed("viewer's tree named", || {
        crate::viewstate::worked_out(session, document, &version_of(file_now), &update.text)
    });
    phase.mark("answer");
    update.wrote = wrote;
    update.start_editing = to_edit;
    update.folds = to_fold;
    update.narrowings = to_narrow;
    update.calls = to_call;
    if wrote && written.text != update.text {
        update.file_text = Some(written.text);
    }
    Ok(update)
}

/// The document a change is described against - a copy of the one taken out of the cache to work
/// on, so it goes back into the cache if the change does not finish: refused, failed to write,
/// or found to have run nothing. Once the change is described it is used up, and what the change
/// produced is held instead.
struct Baseline {
    text: String,
    copy: Option<Vec<OverseerNode>>,
    /// Whether the document was taken out, and so is owed back. A copy made while it stayed held
    /// is only a copy.
    put_back: bool,
}

impl Baseline {
    fn used(&mut self) -> Option<Vec<OverseerNode>> {
        self.copy.take()
    }
}

impl Drop for Baseline {
    fn drop(&mut self) {
        if let Some(copy) = self.copy.take().filter(|_| self.put_back) {
            hold_again(&self.text, copy, None);
        }
    }
}

/// The field a press asked to have opened, found in the document as it now stands - the one the
/// caller is about to hold, so its indices are the ones the caller finds it by.
fn field_to_edit(report: Option<&crate::actions::Changed>, nodes: &[OverseerNode]) -> Option<FieldToEdit> {
    let address = report?.start_editing.clone()?;
    crate::delta::indices_of(nodes, &address).map(|path| FieldToEdit { address, path })
}

/// The folds a press asked for, found the same way - and in the same order, since a fold and an
/// unfold of one div in one press mean whichever came last.
fn folds_to_do(report: Option<&crate::actions::Changed>, nodes: &[OverseerNode]) -> Vec<FoldToDo> {
    let Some(report) = report else { return Vec::new() };
    report
        .folds
        .iter()
        .filter_map(|(address, how)| {
            crate::delta::indices_of(nodes, address)
                .map(|path| FoldToDo { address: address.clone(), path, how: *how })
        })
        .collect()
}

/// The boxes a press asked to narrow their lists, found the way its folds are.
fn narrowings_to_do(report: Option<&crate::actions::Changed>, nodes: &[OverseerNode]) -> Vec<NarrowingToDo> {
    let Some(report) = report else { return Vec::new() };
    report
        .narrowings
        .iter()
        .filter_map(|(address, value)| {
            crate::delta::indices_of(nodes, address)
                .map(|path| NarrowingToDo { address: address.clone(), path, value: value.clone() })
        })
        .collect()
}

/// The operations a press asked for, in order, each `into` found the way a field to open is. An
/// `into` the document no longer has - the press took its entry away - is left out, and the
/// operation still runs: what it does matters more than where its answer was to be shown.
fn calls_to_do(report: Option<&crate::actions::Changed>, nodes: &[OverseerNode]) -> Vec<CallToDo> {
    let Some(report) = report else { return Vec::new() };
    report
        .calls
        .iter()
        .map(|call| CallToDo {
            name: call.name.clone(),
            args: call
                .args
                .iter()
                .map(|(name, value)| (name.clone(), secret_found(value, nodes)))
                .collect(),
            into: call.into.as_ref().and_then(|address| {
                crate::delta::indices_of(nodes, address)
                    .map(|path| FieldToEdit { address: address.clone(), path })
            }),
        })
        .collect()
}

/// A secret box an argument names, `{"secret": address}`, given the child indices that reach it
/// as well, which is what the page finds it by - the way it finds an `into`. Anything else as it
/// is. A box the press took away is named by its address alone, and the page passes nothing.
fn secret_found(value: &serde_json::Value, nodes: &[OverseerNode]) -> serde_json::Value {
    let Some(address) = value.get("secret").and_then(|a| a.as_str()) else { return value.clone() };
    let path = crate::delta::indices_of(nodes, address);
    serde_json::json!({ "secret": { "address": address, "path": path } })
}

/// What a change to a worked-out document reaches, worked out - and only that, where it can be.
///
/// Shared by every write that starts from a document already worked out: the page's, and the
/// bot's since `botwrites`. When the change only moved values, the graph held for `as_it_stood`
/// is asked what they reach and that is worked out, recorded and added to the graph. When it made
/// or took out entries, and the caller said it holds the document that graph describes - see
/// `actions::follow_against` - the graph is carried through the change and the same is done,
/// and the graph handed back. When the shape moved some other way, or there is no graph, the
/// whole document is worked out, recorded while it is, and that graph is handed back. A graph
/// handed back goes under the new text once the cache entry has moved there, see
/// `replace_graph`. When nothing ran that could change it, nothing is worked out at all.
pub(crate) fn settle_after_change(
    nodes: &mut Vec<OverseerNode>,
    as_it_stood: &str,
    report: Option<&crate::actions::Changed>,
) -> Option<Option<crate::dependencies::Graph>> {
    // Whatever was being followed ends here, whichever way this goes.
    let following = crate::actions::stop_following().filter(|it| it.text == as_it_stood);
    let ran_nothing = report.is_some_and(|changed| !changed.acted);
    if ran_nothing {
        return None;
    }
    // A change inside a template, or an entry something is stacked from, is read from the text:
    // the graph does not lead to the copies, and nothing below makes them again.
    if let Some(whole) = read_again_from_its_text(nodes, report) {
        return Some(whole);
    }
    // Entries made or taken out, carried through the graph - see `follow_the_shape`. The graph is
    // the one a settle between two actions already carried, or the one held for the text.
    //
    // The one a settle between actions carried is used whether or not the shape moved: it took
    // the graph out of the cache, so the way below finds none, and works the document out whole.
    // An `each` that toggles cells followed by an `inc` - a game of life's step - settled the
    // whole board after its selective pass on every tick, and that was half of what a tick cost.
    if let (Some(changed), Some(mut following)) = (
        report.filter(|changed| !changed.shape_unknown),
        following.filter(|following| {
            following.graph.is_some() || report.is_some_and(|changed| changed.structural)
        }),
    ) {
        let graph = following.graph.take().or_else(|| {
            changed
                .structural
                .then(|| crate::document_cache::take_graph(as_it_stood))
                .flatten()
        });
        if let Some(mut graph) = graph {
            let mut unseen = changed.fields[following.fields_settled.min(changed.fields.len())..].to_vec();
            let viewers = &changed.view_state[following.viewers_settled.min(changed.view_state.len())..];
            unseen.extend(viewers.iter().map(|(address, _)| address.clone()));
            if follow_the_shape(nodes, &mut graph, &unseen, &changed.shapes).is_some() {
                return Some(Some(graph));
            }
        }
    }
    let settled_what_it_reached = report
        .filter(|changed| !changed.structural && !changed.moved().is_empty())
        .and_then(|changed| {
            crate::document_cache::with_graph(as_it_stood, |graph| {
                graph.nodes_to_work_out_again(&changed.moved())
            })
        })
        .and_then(|to_redo| {
            if to_redo.is_empty() {
                return None;
            }
            let ((), reads) = crate::dependencies::recorded(|| {
                resolver::following_calendars_by(readers_held_for(as_it_stood), || {
                    resolver::resolve_specific_fields(nodes, &to_redo.into_iter().collect())
                })
            });
            // What was worked out again says what it reads now, added to what it read before -
            // see `Graph::merge`. Held under the text this started from, which `rekey` moves.
            crate::document_cache::add_to_graph(as_it_stood, reads);
            Some(())
        });
    // Worked out whole, and recorded while it is: after a change of shape the graph held for the
    // text describes the document before it, and was moved onto the new text all the same - so an
    // entry added since was unknown to it, and an edit to that entry reached nothing that reads
    // it. The meal added and then corrected kept its old calories, and the day its old total,
    // until the document was opened again. See `newentry`.
    if settled_what_it_reached.is_some() {
        return None;
    }
    // Named as the text now names them, before anything is worked out or recorded against the
    // names - see `resolver::name_entries_as_parsed`.
    if report.is_some_and(|changed| changed.structural) {
        resolver::name_entries_as_parsed(nodes);
    }
    let record = recording_is_on() && !resolver::is_keeping_anything_in_view();
    Some(crate::dependencies::recorded_if(record, || resolver::resolve_document(nodes)).1)
}

/// The document read again from its text and worked out whole, when the change landed inside
/// something copies are made from - see `resolver::lands_in_what_copies_are_made_from`. The graph
/// recorded while it was, or none, as `settle_after_change` hands one back; `None` when the change
/// landed nowhere of the kind, and the document is left for the caller to settle.
///
/// From the text, because a document worked out has its copies made already: the instance holds
/// the template's value as its own, and working the tree out again copies nothing. Setting a
/// template's field wrote the file and left every instance, every entry of its lists and whatever
/// read them as they were, in the answer and in the document held for the new text, until
/// something read the file afresh. What the text says is what the caller is about to be shown, a
/// viewer's own values included: they are written into the tree, and so into the text, until the
/// write takes them back out.
///
/// Not yet when the same change reached a file the text does not hold - what a mount brought in,
/// an entry kept in a part. Those are written after the settle, from the tree, and reading the
/// text again would bring them back as their files still say. Such a change is settled here as it
/// always was, and read again once those files are written - see `read_again_once_written`.
pub(crate) fn read_again_from_its_text(
    nodes: &mut Vec<OverseerNode>,
    report: Option<&crate::actions::Changed>,
) -> Option<Option<crate::dependencies::Graph>> {
    let changed = report?;
    if !resolver::lands_in_what_copies_are_made_from(nodes, changed) {
        return None;
    }
    if reaches_what_its_text_leaves_out(nodes, changed) {
        if resolver::profile_enabled() {
            eprintln!("[PHASE]   a template changed with a mount or a part: read again once written");
        }
        return None;
    }
    let started = std::time::Instant::now();
    let text = FileOperations::serialize_nodes(nodes).ok()?;
    let (_rest, mut fresh) = parse_document(&text).ok()?;
    ActionExecutor::preload_mounts(&mut fresh);
    let record = recording_is_on() && !resolver::is_keeping_anything_in_view();
    let ((), graph) = crate::dependencies::recorded_if(record, || resolver::resolve_document(&mut fresh));
    *nodes = fresh;
    if resolver::profile_enabled() {
        eprintln!(
            "[PHASE]   a template changed: read again from the text in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    Some(graph)
}

/// Whether a change is still owed a reading from the text once its mounts and parts are written:
/// it landed inside something copies are made from, and reached what the text does not hold, so
/// `read_again_from_its_text` left it. Asked before the change is settled, of the tree as the work
/// left it, which is what that asks.
pub(crate) fn owes_a_reading_once_written(
    nodes: &[OverseerNode],
    report: Option<&crate::actions::Changed>,
) -> bool {
    report.is_some_and(|changed| {
        resolver::lands_in_what_copies_are_made_from(nodes, changed)
            && reaches_what_its_text_leaves_out(nodes, changed)
    })
}

/// The document read again from `text` - what the tree says of itself, a viewer's values included -
/// and worked out whole, after a change that `owes_a_reading_once_written` has had its mounts
/// and parts written. The files now say what the tree did, so what a mount brings in and what a
/// list reads of its parts come back as the change left them, and what was made from the template
/// is made again. The graph recorded while it was, or none; `None` when the text does not read,
/// and the tree is left as it was settled.
///
/// A mount the text does not say is open - a lazy one a press opened - is brought in again where
/// the tree held it.
pub(crate) fn read_again_once_written(
    nodes: &mut Vec<OverseerNode>,
    text: &str,
) -> Option<Option<crate::dependencies::Graph>> {
    let started = std::time::Instant::now();
    let (_rest, mut fresh) = parse_document(text).ok()?;
    let were_open = ActionExecutor::mounts_brought_in(nodes);
    ActionExecutor::preload_mounts(&mut fresh);
    ActionExecutor::bring_in_mounts_at(&mut fresh, &were_open);
    let record = recording_is_on() && !resolver::is_keeping_anything_in_view();
    let ((), graph) = crate::dependencies::recorded_if(record, || resolver::resolve_document(&mut fresh));
    *nodes = fresh;
    if resolver::profile_enabled() {
        eprintln!(
            "[PHASE]   a template changed with a mount or a part: read again in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    Some(graph)
}

/// Whether a change reached what a document's text does not hold: under a mount that has brought
/// its file in, or in a list that keeps its entries in parts.
fn reaches_what_its_text_leaves_out(nodes: &[OverseerNode], changed: &crate::actions::Changed) -> bool {
    fn walk(nodes: &[OverseerNode], trail: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (at, node) in nodes.iter().enumerate() {
            trail.push(at);
            if node.node_type == "mount" {
                if node.parameters.contains_key(crate::actions::MOUNT_FILE) && !node.children.is_empty() {
                    out.push(trail.clone());
                }
            } else {
                if node.parameters.contains_key(crate::parts::FOLDER) && crate::parts::key_of(node).is_some() {
                    out.push(trail.clone());
                }
                walk(&node.children, trail, out);
            }
            trail.pop();
        }
    }
    let mut elsewhere = Vec::new();
    walk(nodes, &mut Vec::new(), &mut elsewhere);
    if elsewhere.is_empty() {
        return false;
    }
    // Moved in a way the report does not say: any of them may have been reached.
    if changed.shape_unknown {
        return true;
    }
    let reached: Vec<String> = changed
        .moved()
        .into_iter()
        .chain(changed.every_shape().map(|shape| shape.list().to_string()))
        .collect();
    elsewhere.iter().any(|indices| {
        let address = ActionExecutor::address_of(nodes, indices);
        let inside = format!("{}/", address);
        reached.iter().any(|at| *at == address || at.starts_with(&inside))
    })
}

/// Settle what the actions of a press have changed so far, for the actions still to come to read.
///
/// The same as the settle at the end - `follow_the_shape` - when the caller holds the document the
/// graph describes. False when it cannot be done, and the caller works the document out whole, as
/// it always did between actions; the settle at the end then does as well.
pub(crate) fn settle_so_far(nodes: &mut Vec<OverseerNode>) -> bool {
    let Some(mut following) = crate::actions::stop_following() else {
        return false;
    };
    let Some((fields, shapes, unknown)) = crate::actions::report_so_far() else {
        return false;
    };
    if unknown {
        return false;
    }
    let graph = following
        .graph
        .take()
        .or_else(|| crate::document_cache::take_graph(&following.text));
    let Some(mut graph) = graph else {
        return false;
    };
    let mut unseen = fields[following.fields_settled.min(fields.len())..].to_vec();
    let viewers = crate::actions::viewers_so_far();
    unseen.extend(viewers[following.viewers_settled.min(viewers.len())..].iter().cloned());
    if follow_the_shape(nodes, &mut graph, &unseen, &shapes).is_none() {
        // The graph may be half carried, and it is gone from the cache: nothing after this can
        // follow anything with it.
        crate::actions::note_shape_unknown();
        return false;
    }
    crate::actions::shapes_seen_to(shapes.len());
    following.graph = Some(graph);
    following.fields_settled = fields.len();
    following.viewers_settled = viewers.len();
    crate::actions::keep_following(following);
    true
}

/// Carry entries made and taken out through the graph, and work out what the change reaches and
/// nothing else. `None` when it cannot be, and the document is worked out whole.
///
/// A change of shape used to be worked out whole because the graph was describing a document that
/// no longer existed. What moves is less than it looked: an entry made is new, and nothing has
/// read it yet except through its list; an entry taken out takes its values with it, and what read
/// them is found through the graph before they go; and a list naming its entries by place renames
/// every one after the change, which is a rename and not a change of value - nothing a formula can
/// say depends on where an entry sits or what it is called. So the graph is asked what the list
/// and the removed entries reach, in the names it knows; the entries are named as the text now
/// names them, and the graph carried along; and what it named is worked out, with every node of an
/// entry just made. On the food tracker logging a meal reached 58 nodes of the 3,937 it has
/// formulas on; marking a task done reached 90 on its way into the history and 65 on its way out
/// of the open list, of 3,514.
///
/// A list showing only some of its entries decides again which ones, the way working the document
/// out would - see `resolver::window_again`. Finishing an item of a project tracker, whose History
/// shows its newest twenty, worked the document out whole three times before it did.
///
/// Not followed, and worked out whole: a list holding two entries of one name, where a name says
/// nothing about which; and a list inside another that also changed, whose names would have to be
/// carried through each other's.
fn follow_the_shape(
    nodes: &mut Vec<OverseerNode>,
    graph: &mut crate::dependencies::Graph,
    fields: &[String],
    shapes: &[crate::actions::Shape],
) -> Option<()> {
    use crate::actions::Shape;
    use std::collections::{HashMap, HashSet};
    if fields.is_empty() && shapes.is_empty() {
        return Some(());
    }
    let started = std::time::Instant::now();
    // Why it was not, for whoever is measuring: worked out whole instead, it is the slow way.
    let not_followed = |why: String| {
        if resolver::profile_enabled() {
            eprintln!("[PHASE]   not followed: {}", why);
        }
    };

    // What changed inside an entry the same change made is part of making it: every node of that
    // entry is worked out below. A finished item copied into History brings its conversation, each
    // comment appended to the record's own list, and was not followed for it.
    let made: Vec<String> = shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Added { list, entry } => Some(format!("{}/{}/", list, entry)),
            Shape::Removed { .. } => None,
        })
        .collect();
    let shapes: Vec<Shape> = shapes
        .iter()
        .filter(|shape| !made.iter().any(|entry| shape.list().starts_with(entry.as_str())))
        .cloned()
        .collect();
    let shapes = shapes.as_slice();

    let mut lists: Vec<&str> = Vec::new();
    for shape in shapes {
        if !lists.contains(&shape.list()) {
            lists.push(shape.list());
        }
    }
    for list in &lists {
        let Some(node) = crate::addressing::node_at_path(nodes, list) else {
            not_followed(format!("no list at {}", list));
            return None;
        };
        if node.node_type != "list" || resolver::not_worked_out(node) {
            not_followed(format!("{} is no list worked out", list));
            return None;
        }
        let mut names = HashSet::new();
        if let Some(twice) = node.children.iter().find(|entry| !names.insert(entry.name.as_str())) {
            not_followed(format!("{} holds two entries named {}", list, twice.name));
            return None;
        }
    }
    let nested = |a: &str, b: &str| b.len() > a.len() && b.starts_with(a) && b[a.len()..].starts_with('/');
    if lists.iter().any(|a| lists.iter().any(|b| nested(a, b))) {
        not_followed("a list inside another that changed too".to_string());
        return None;
    }

    // What it reaches, asked in the names the graph knows. An entry taken out is read through
    // its fields as well as whole, and the cascade walks up from a change and never down.
    let mut changed: Vec<String> = fields.to_vec();
    let mut gone: HashMap<&str, HashSet<String>> = HashMap::new();
    for shape in shapes {
        changed.push(shape.list().to_string());
        if let Shape::Removed { list, entry } = shape {
            let at = format!("{}/{}", list, entry);
            changed.extend(graph.read_under(&at));
            changed.push(at);
            gone.entry(list.as_str()).or_default().insert(entry.clone());
        }
    }
    let reached = graph.nodes_to_work_out_again(&changed);

    // Named as the text now names them, and the graph carried along. A rename anywhere this
    // change was not said to be means the names had moved before it, and the graph cannot say in
    // which names it was recorded.
    let mut renames: HashMap<&str, HashMap<String, String>> = HashMap::new();
    for (list, was, now) in resolver::name_entries_as_parsed(nodes) {
        let Some(list) = lists.iter().find(|l| **l == list).copied() else {
            not_followed(format!("the entries of {} were renamed, which this change did not do", list));
            return None;
        };
        renames.entry(list).or_default().insert(was, now);
    }
    let (nothing_gone, no_renames) = (HashSet::new(), HashMap::new());
    for list in &lists {
        graph.follow_entries(
            list,
            gone.get(list).unwrap_or(&nothing_gone),
            renames.get(list).unwrap_or(&no_renames),
        );
    }

    // What the graph named, in the names it has now.
    let now_called = |path: &str| -> Option<String> {
        for list in &lists {
            if let Some((step, rest)) = crate::dependencies::entry_step(path, list) {
                if gone.get(list).is_some_and(|g| g.contains(step)) {
                    return None;
                }
                if let Some(to) = renames.get(list).and_then(|r| r.get(step)) {
                    return Some(format!("{}/{}{}", list, to, rest));
                }
                break;
            }
        }
        Some(path.to_string())
    };
    let mut targets: HashSet<String> = reached.iter().filter_map(|path| now_called(path)).collect();
    let from_the_graph = targets.len();
    // The entries below lack their layout, and nothing else does - see
    // `resolver::resolve_after_a_change_of_shape`.
    let mut to_lay_out: Vec<String> = Vec::new();
    // What a list showing part of itself shows now, decided again - see `resolver::window_again`.
    // An entry it brought into view without anything having worked it out is worked out whole,
    // as one just made is below.
    for list in &lists {
        let windowed = crate::addressing::node_at_path(nodes, list).is_some_and(resolver::is_windowed);
        if !windowed {
            continue;
        }
        let Some(came_into_view) = resolver::window_again(nodes, list) else {
            not_followed(format!("what {} shows could not be decided again", list));
            return None;
        };
        for entry in came_into_view {
            let path = format!("{}/{}", list, entry);
            let at = crate::addressing::indices_at_path(nodes, &path)?;
            crate::contexts::resolve_contexts_within(nodes, &at);
            targets.extend(resolver::paths_within(crate::addressing::node_at_path(nodes, &path)?, &path));
            to_lay_out.push(path);
        }
    }
    // Every node of an entry just made: nothing has worked it out, and the graph has never seen
    // it. One made from a template of the document's own is copied from it as the document already
    // has it, with nothing left to instantiate; what one from another file's template still holds
    // unmade is made first.
    for shape in shapes {
        if let Shape::Added { list, entry } = shape {
            let entry = renames.get(list.as_str()).and_then(|r| r.get(entry)).unwrap_or(entry);
            let path = format!("{}/{}", list, entry);
            // Its contexts worked out first, as a whole work-out does after the templates, so
            // that its copies are among what is worked out below.
            let at = crate::addressing::indices_at_path(nodes, &path)?;
            if !resolver::make_what_an_entry_holds(nodes, &at, &path) {
                not_followed(format!("{} holds something that could not be made", path));
                return None;
            }
            crate::contexts::resolve_contexts_within(nodes, &at);
            let node = crate::addressing::node_at_path(nodes, &path)?;
            targets.extend(resolver::paths_within(node, &path));
            to_lay_out.push(path);
        }
    }
    // Found once every context is worked out, since a context may have put nodes in.
    let roots: Vec<Vec<usize>> = to_lay_out
        .iter()
        .map(|path| crate::addressing::indices_at_path(nodes, path))
        .collect::<Option<_>>()?;
    if resolver::profile_enabled() {
        eprintln!(
            "[PHASE]   followed {} change(s) of shape in {:.1} ms: {} node(s) the graph named, {} in all",
            shapes.len(),
            started.elapsed().as_secs_f64() * 1000.0,
            from_the_graph,
            targets.len()
        );
    }

    // Recorded, and added to the graph - see `Graph::merge`.
    let ((), reads) =
        crate::dependencies::recorded(|| resolver::resolve_after_a_change_of_shape(nodes, &targets, &roots));
    graph.merge(reads);
    Some(())
}

/// The document as it was last worked out for exactly this text, taken rather than copied.
///
/// For a write that puts it back when it is done, as `keep_worked_out` does. A copy of the food
/// tracker is over twenty milliseconds, and a write used to make one to start from and another
/// to keep. A write that fails after changing it leaves nothing held, and the next one works the
/// document out from its text - slower, and never wrong. See `hold_again` for one that failed
/// before changing anything.
pub(crate) fn take_worked_out(
    text: &str,
) -> Option<(Vec<OverseerNode>, crate::document_cache::WorkedOutIn)> {
    crate::document_cache::take_nodes(text)
}

/// Hold a document again under the text it was taken for, with the minute it was worked out in -
/// `None` when it is put back as it was taken and nobody knows.
pub(crate) fn hold_again(text: &str, nodes: Vec<OverseerNode>, worked_out_in: crate::document_cache::WorkedOutIn) {
    crate::document_cache::own_nodes(text, nodes, worked_out_in);
}

/// Hold a document worked out after a change, under the text it was written as.
///
/// `was` is the text it started from, whose entry - the graph with what the change added to it -
/// moves onto `now`. `whole` is what `settle_after_change` handed back: a graph recorded while
/// the document was worked out whole, which replaces the moved one. The document itself is handed
/// over rather than copied in.
pub(crate) fn keep_worked_out(
    was: &str,
    now: &str,
    nodes: Vec<OverseerNode>,
    whole: Option<Option<crate::dependencies::Graph>>,
) {
    crate::document_cache::rekey(was, now);
    // Brought up to the minute before the write - see `catch_up_with_the_clock` - and worked out
    // since in the same minute.
    crate::document_cache::own_nodes(now, nodes, Some(this_minute()));
    if let Some(fresh) = whole {
        replace_graph(now, fresh);
    }
}

/// Work a document out as one viewer sees it.
///
/// A guarded field belongs to whoever is looking, so what it holds for them is kept here rather
/// than in the file. Resolving without it hands back what the document authored - which is
/// correct for the file and wrong for the person: opening a page put them back to today while
/// the day they had moved to was still being remembered, so the next press stepped back from
/// *that* and the display jumped. What they are looking at has to be applied on the way in as
/// well as on the way out.
pub fn load_document_for(content: String, document: &str, session: &str) -> Result<Vec<OverseerNode>> {
    let mut phase = Phases::new("open");
    let opened = load_document_as_seen(content, document, session);
    phase.mark(document);
    opened
}

fn load_document_as_seen(content: String, document: &str, session: &str) -> Result<Vec<OverseerNode>> {
    let _more = crate::viewstate::reading_more(session, document);
    let looking_at = crate::viewstate::overlay(session, document);
    if looking_at.is_empty() {
        return load_document(content);
    }
    if let Some(held) = viewers_copy(&content, document, session) {
        return Ok(held);
    }
    let addresses = looking_at.keys().cloned().collect();
    resolve_selective(content, addresses, Some(looking_at))
}

/// The document as one viewer sees it, lent to `look` - for a read that answers with a part of
/// it, a search or one entry, and changes nothing.
///
/// Read where it is held, without a copy, when it can be as it is: this viewer has no guarded view
/// of their own, nothing is being kept in view, and what is held was worked out as they see it and
/// brought up to this minute - see `document_cache::current_nodes`. Otherwise worked out as
/// `load_document_for` works it out, which brings what is held up to the minute, so the next read
/// finds it current.
pub fn with_document_for<R>(
    content: String,
    document: &str,
    session: &str,
    look: impl FnOnce(&[OverseerNode]) -> R,
) -> Result<R> {
    let mut phase = Phases::new("read");
    let held = {
        let _more = crate::viewstate::reading_more(session, document);
        let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
        let plain = crate::viewstate::overlay(session, document).is_empty()
            && !resolver::is_keeping_anything_in_view();
        if plain { crate::document_cache::current_nodes(&content, this_minute()) } else { None }
    };
    if let Some(held) = held {
        let answer = look(&held);
        phase.mark(&format!("{} held", document));
        return Ok(answer);
    }
    let nodes = load_document_as_seen(content, document, session)?;
    let answer = look(&nodes);
    phase.mark(document);
    Ok(answer)
}

/// The tab at an index path of the document a page shows, whole, for a tab it was sent as a stub -
/// see `tab_stubs`. Worked out from the text the page holds - given, or named by its version - as
/// this viewer sees it, so it fits what the page holds around it. Nothing when that text is no
/// longer known, or no tab stands there: the page catches up, and asks again. `as_stub` answers
/// with it as a stub instead, as an open sends it - see `tab_stubs::take_stub`.
pub fn read_tab_at(
    path: &str,
    document: &str,
    session: &str,
    tab: &[usize],
    content: Option<String>,
    shown_version: Option<&str>,
    as_stub: bool,
) -> Result<Option<OverseerNode>> {
    let text = match content {
        Some(text) => Some(text),
        None => shown_version.and_then(|version| text_of_version(path, version)),
    };
    let Some(text) = text else { return Ok(None) };
    let mut nodes = load_document_for(text, document, session)?;
    // Named anywhere in the document: the records a tab's list is sent with serve every chip.
    crate::tab_stubs::keep_named_chip_records(&mut nodes);
    if as_stub {
        return Ok(crate::tab_stubs::take_stub(nodes, tab));
    }
    Ok(crate::tab_stubs::take_tab(nodes, tab))
}

/// The chip records of each list asked about, in the order asked, or nothing for one that has
/// none; nothing at all when the document they were asked of is no longer known.
pub type ChipRecords = Option<Vec<Option<Vec<serde_json::Value>>>>;

/// Every record of a chip the lists at these paths of names give - see
/// `tab_stubs::chip_records_at` - worked out from the text the page holds, as `read_tab_at` works
/// a tab out. Nothing when that text is no longer known.
pub fn chip_records_at(
    path: &str,
    document: &str,
    session: &str,
    lists: &[String],
    content: Option<String>,
    shown_version: Option<&str>,
) -> Result<ChipRecords> {
    let text = match content {
        Some(text) => Some(text),
        None => shown_version.and_then(|version| text_of_version(path, version)),
    };
    let Some(text) = text else { return Ok(None) };
    let nodes = load_document_for(text, document, session)?;
    Ok(Some(crate::tab_stubs::chip_records_at(&nodes, lists)))
}

/// The text of a formula the page was sent only as `{"Formula": true}` - see
/// `Params::for_the_page` - for an editor to open with, read from the text the page holds as
/// `read_tab_at` reads a tab. Nothing when that text is no longer known, or the address holds no
/// formula there.
pub fn formula_text_at(
    path: &str,
    document: &str,
    session: &str,
    address: &[String],
    parameter: &str,
    content: Option<String>,
    shown_version: Option<&str>,
) -> Result<Option<String>> {
    let text = match content {
        Some(text) => Some(text),
        None => shown_version.and_then(|version| text_of_version(path, version)),
    };
    let Some(text) = text else { return Ok(None) };
    let nodes = load_document_for(text, document, session)?;
    Ok(crate::actions::ActionExecutor::formula_at(&nodes, &format!("/{}", address.join("/")), parameter))
}

/// What the fields named hold under each of the stubs at these index paths of the document a page
/// shows, worked out as `read_tab_at` works a tab out: for a box that narrows a list by a field the
/// page holds only as a stub - a tracker's find box, which looks through the comments folded away
/// under every item. One answer for each stub, nothing for one that no tab or fold stands at, and
/// nothing at all when the text is no longer known.
pub fn read_stub_texts_at(
    path: &str,
    document: &str,
    session: &str,
    stubs: &[Vec<usize>],
    names: &[String],
    content: Option<String>,
    shown_version: Option<&str>,
) -> Result<Option<Vec<Option<crate::tab_stubs::Texts>>>> {
    let text = match content {
        Some(text) => Some(text),
        None => shown_version.and_then(|version| text_of_version(path, version)),
    };
    let Some(text) = text else { return Ok(None) };
    let nodes = load_document_for(text, document, session)?;
    Ok(Some(
        stubs
            .iter()
            .map(|at| crate::tab_stubs::stubbed_at(&nodes, at).map(|node| crate::tab_stubs::texts_under(node, names)))
            .collect(),
    ))
}

/// A copy of the document as this viewer last saw it, while that still describes this text and
/// what they hold - see `viewstate::worked_out` - brought up to the minute. Copied, and left where
/// it is for their next press.
fn viewers_copy(content: &str, document: &str, session: &str) -> Option<Vec<OverseerNode>> {
    let held_as = crate::viewstate::worked_out_as(session, document, &version_of(content))?;
    let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
    let (mut nodes, worked_out_in) = crate::document_cache::copy_nodes(&held_as)?;
    catch_up_with_the_clock(&held_as, &mut nodes, worked_out_in)?;
    Some(nodes)
}

/// Show this viewer one window more of a list, and answer with the document as they now see it.
///
/// Nothing is written and nothing can be taken back: how far back somebody reads is theirs, not
/// the document's - see `resolver::reading_more`. The whole document comes back rather than what
/// changed, because what the page holds was worked out with the narrower window, and a copy held
/// for the wider one may be another viewer's.
///
/// With `until`, the entry with that key instead - a chip pressed for a closed item weeks back -
/// kept in view for this viewer whatever the window says, and no window more: see
/// `viewstate::reveal`. A list with parts reads the one part that holds it, which the summaries of
/// its parts' keys say, and nothing at all for a key no part holds. Worked out once.
///
/// It was as many windows more as it took to reach the entry, each worked out in turn: on the
/// project tracker, a minute for a key in no part, and every catch-up after it worked out with
/// the whole of History for that viewer.
pub fn show_more_at(
    path: &str,
    document: &str,
    list_path: Vec<String>,
    session: &str,
    until: Option<&str>,
    whole_tabs: Option<&[Vec<usize>]>,
) -> Result<ResolvedUpdate> {
    let text = crate::writelock::read_to_string(path)
        .map_err(|e| OverseerError::IoError(format!("could not read the document: {}", e)))?;
    let address = list_path.join("/");
    match until {
        Some(key) => crate::viewstate::reveal(session, document, &address, key),
        None => crate::viewstate::ask_for_more(session, document, &address),
    }
    let nodes = load_document_for(text.clone(), document, session)?;
    // What the viewer has set is in what they are shown, and so in the text they hold - as a
    // change answers it - with the file told apart when it differs.
    let shown = if crate::viewstate::overlay(session, document).is_empty() {
        text.clone()
    } else {
        FileOperations::serialize_nodes(&nodes)
            .map_err(|e| OverseerError::SerializationError(format!("could not serialize: {}", e)))?
    };
    let file_text = (shown != text).then_some(text);
    let reads = crate::actions::mounts_held(&nodes);
    crate::watch::reads(std::path::Path::new(path), &reads);
    let mut nodes = nodes;
    crate::tab_stubs::keep_named_chip_records(&mut nodes);
    if let Some(whole) = whole_tabs {
        crate::tab_stubs::stub_unshown_tabs(&mut nodes, whole);
    }
    Ok(ResolvedUpdate {
        read_from: reads_version(&reads),
        text: shown,
        version: String::new(),
        file_version: None,
        changes: None,
        nodes: Some(nodes),
        view_state: Vec::new(),
        wrote: false,
        file_text,
        emptied: Vec::new(),
        start_editing: None,
        folds: Vec::new(),
        narrowings: Vec::new(),
        calls: Vec::new(),
    })
}

/// The override nodes for an entry, from a map of field name to value.
///
/// A field name may be a path - `macros/protein` - so a value can be given for something the
/// template keeps one level in, and the nodes for the levels between are made as needed. Shared
/// rather than kept with the bot's door, because the page appends entries the same way now.
pub fn entry_overrides(
    fields: &std::collections::HashMap<String, OverseerValue>,
) -> Vec<OverseerNode> {
    let mut roots: Vec<OverseerNode> = Vec::new();
    for (field, value) in fields {
        let mut segments = field.split('/').filter(|s| !s.is_empty()).peekable();
        let mut level = &mut roots;
        while let Some(segment) = segments.next() {
            let leaf = segments.peek().is_none();
            let existing = level.iter().position(|n| n.name == segment);
            let index = match existing {
                Some(i) => i,
                None => {
                    let mut node = if leaf {
                        let mut n =
                            OverseerNode::new_with_type("-".to_string(), Some(segment.to_string()));
                        n.authored_dash = true;
                        n
                    } else {
                        OverseerNode::new_with_type("div".to_string(), Some(segment.to_string()))
                    };
                    node.name = segment.into();
                    level.push(node);
                    level.len() - 1
                }
            };
            if leaf {
                level[index]
                    .parameters
                    .insert("value".to_string(), value.clone());
            }
            level = &mut level[index].children;
        }
    }
    roots
}

/// Add an entry to a list, named by the path of node names the page already speaks in.
///
/// The last thing the page did by sending the whole document and having it written over the
/// file. A value could be named and written; a change of shape could not, so adding an entry
/// meant building it in the page and letting the save carry it - which is the pattern that lost
/// somebody else's writes, and the reason `instructions` was filed.
///
/// What comes back is the whole document rather than a list of changes, and that is not a
/// shortcoming: an entry added or taken out renames every entry after it, so the addresses the
/// page holds no longer mean what they did. Saying so plainly is cheaper than a page acting on
/// names that have moved under it.
pub fn append_entry_at(
    path: &str,
    document: &str,
    list_path: Vec<String>,
    fields: std::collections::HashMap<String, OverseerValue>,
    session: &str,
) -> Result<ResolvedUpdate> {
    let overrides = entry_overrides(&fields);
    change_document(path, document, session, move |nodes| {
        crate::actions::ActionExecutor::append_entry(
            nodes,
            &format!("/{}", list_path.join("/")),
            &overrides,
        )
    })
}

/// What a view onto a key the list lacks asks for when one of its fields is edited.
///
/// The key it is pointed at, the template its preview was drawn from, and where the entry should
/// go if it has to be made. `fields` is the edit that caused all this, named relative to the
/// entry - `weight`, or `targets/target_calories` - and applied whether the entry was just made
/// or was already there. Both together, because a person edited one field once: one file write,
/// and one step to take back.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EntryWanted {
    #[serde(alias = "listPath")]
    pub list_path: Vec<String>,
    #[serde(alias = "keyField", default)]
    pub key_field: String,
    #[serde(alias = "keyValue")]
    pub key_value: OverseerValue,
    pub template: String,
    /// `first`, `prepend`, `prepend-on-edit` for the front; anything or nothing for the back.
    #[serde(default)]
    pub position: Option<String>,
    #[serde(default)]
    pub fields: std::collections::HashMap<String, OverseerValue>,
    /// A press to run inside the entry once it is there - see `ensure_entry_at`.
    #[serde(default)]
    pub then: Option<PressWithin>,
}

/// A press on something inside an entry, named from the entry down, because the entry's own name
/// is not known until it has been made.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PressWithin {
    pub within: Vec<String>,
    pub event: String,
    /// What the page's textboxes hold, as a press carries it - see `run_event_at`.
    #[serde(default)]
    pub typed: Vec<ValueWrite>,
}

/// Make sure the list has an entry with this key, then apply the edit that asked for it.
///
/// This is the whole of what a preview becoming real means, said in one instruction against
/// whatever the file holds at that moment - which is the point. The page used to do the making
/// itself, in its own copy of the document, and leave the whole text to be saved over the file;
/// a write that landed in between was gone without a word.
///
/// Doing nothing when the entry is already there is not a special case, it is the same sentence:
/// the edit lands on the entry either way, so a view does not have to know whether what it is
/// showing was a preview a moment ago.
///
/// A press is the same sentence with a different ending. Pressing a button on a day the history
/// has not got used to be two instructions - make the day, then press - and so two file writes
/// and two presses of Undo for one thing done once. `then` says the press, and it runs here, on
/// the entry just made, in the same change.
pub fn ensure_entry_at(
    path: &str,
    document: &str,
    wanted: EntryWanted,
    session: &str,
) -> Result<ResolvedUpdate> {
    let emptied = std::cell::RefCell::new(Vec::new());
    let mut update = change_document(path, document, session, |nodes| {
        let EntryWanted { list_path, key_field, key_value, template, position, fields, then } = wanted.clone();
        let list = format!("/{}", list_path.join("/"));
        let goes = crate::actions::WhereItGoes::from_said(position.as_deref());
        let entry = crate::actions::ActionExecutor::ensure_entry(
            nodes,
            &list,
            &template,
            &key_field,
            key_value,
            goes,
        )?;
        // Named through the entry the list answered with, rather than through the key: the key
        // selects an entry, and the path a write takes is a path of names.
        for (field, value) in fields {
            let target = format!("{}/{}/{}", list, entry, field);
            crate::actions::ActionExecutor::assign_value(nodes, &target, value)?;
        }
        if let Some(press) = then {
            // An entry just made holds only what it was given until the document is worked out:
            // the template supplies the rest, the button included. So it is worked out before the
            // press looks for it - what an event does between an action that changes the shape
            // and the next one, for the same reason.
            crate::resolver::resolve_document(nodes);
            let mut owner = list_path.clone();
            owner.push(entry.clone());
            owner.extend(press.within);
            let typed: Vec<(Vec<String>, OverseerValue)> =
                press.typed.into_iter().map(|t| (t.node_path, t.value)).collect();
            let held = crate::actions::hold_typed_text(nodes, &typed);
            let ran = crate::actions::ActionExecutor::execute_event(nodes, &owner, &press.event);
            crate::actions::let_go_of_typed_text(nodes, held);
            *emptied.borrow_mut() = crate::actions::take_emptied();
            ran?;
        }
        Ok(())
    })?;
    update.emptied = emptied.into_inner();
    Ok(update)
}

/// And take one out again.
pub fn remove_entry_at(
    path: &str,
    document: &str,
    entry_path: Vec<String>,
    session: &str,
) -> Result<ResolvedUpdate> {
    change_document(path, document, session, move |nodes| {
        crate::actions::ActionExecutor::remove_entry(nodes, &format!("/{}", entry_path.join("/")))
    })
}

/// Move one to a place in a list - the same one or another - as a drag on the page asks.
///
/// One change, so the entry is never in both lists or in neither, and one step to take back.
/// `before` names the entry it lands in front of; none puts it last. See
/// `ActionExecutor::move_entry`.
///
/// `setting` is a field of the entry to write where it lands, named from the entry - a drop on a
/// board's lane, which moves the entry and gives it the lane's value. Its `on change` runs too,
/// all in the same change, so one undo takes back the move, the value and what the handler did.
pub fn move_entry_at(
    path: &str,
    document: &str,
    entry_path: Vec<String>,
    to_list_path: Vec<String>,
    before: Option<Vec<String>>,
    setting: Option<ValueWrite>,
    session: &str,
) -> Result<ResolvedUpdate> {
    change_document(path, document, session, move |nodes| {
        let before = before.as_ref().map(|b| format!("/{}", b.join("/")));
        let entry_path = format!("/{}", entry_path.join("/"));
        let to_list_path = format!("/{}", to_list_path.join("/"));
        // A drop in a tree by a parent field gives the entry its new parent: refused before
        // anything moves when it would put the entry under itself.
        if let Some(set) = &setting {
            crate::actions::ActionExecutor::refuse_a_parent_it_cannot_have(
                nodes,
                &entry_path,
                &to_list_path,
                &set.node_path,
                &set.value,
            )?;
        }
        let landed = crate::actions::ActionExecutor::move_entry(
            nodes,
            &entry_path,
            &to_list_path,
            before.as_deref(),
        )?;
        if let Some(set) = &setting {
            crate::actions::ActionExecutor::set_in_entry(nodes, &landed, &set.node_path, set.value.clone())?;
        }
        Ok(())
    })
}

/// Put a copy of one entry at a place in a list, the entry staying where it is - a drag with the
/// copy key held. As `move_entry_at` in every other way: `before` names the entry it lands in
/// front of, `setting` a field of the copy to write where it lands (a board's lane), and it is one
/// change with one step to take back. See `ActionExecutor::copy_entry`.
pub fn copy_entry_at(
    path: &str,
    document: &str,
    entry_path: Vec<String>,
    to_list_path: Vec<String>,
    before: Option<Vec<String>>,
    setting: Option<ValueWrite>,
    session: &str,
) -> Result<ResolvedUpdate> {
    change_document(path, document, session, move |nodes| {
        let before = before.as_ref().map(|b| format!("/{}", b.join("/")));
        let entry_path = format!("/{}", entry_path.join("/"));
        let to_list_path = format!("/{}", to_list_path.join("/"));
        let landed = crate::actions::ActionExecutor::copy_entry(
            nodes,
            &entry_path,
            &to_list_path,
            before.as_deref(),
        )?;
        if let Some(set) = &setting {
            crate::actions::ActionExecutor::set_in_entry(nodes, &landed, &set.node_path, set.value.clone())?;
        }
        Ok(())
    })
}

/// Write several fields of one entry as one change, each field's `on change` run in it - a card
/// dragged on a canvas, which gives its entry a new `x` and `y` at once.
///
/// Unlike `write_values_at`, which writes values and runs nothing, each field is written as
/// `ActionExecutor::set_in_entry` writes the one a board's drop sets: a value it already holds is
/// left alone, and its handler runs after it. One file write and one undo step take in all of it.
/// The fields are named from the entry, and the entry is found again before each, so a handler
/// that reshapes the document does not leave the next write pointing somewhere else.
pub fn set_in_entry_at(
    path: &str,
    document: &str,
    entry_path: Vec<String>,
    settings: Vec<ValueWrite>,
    session: &str,
) -> Result<ResolvedUpdate> {
    set_in_entries_at(path, document, vec![EntryWrite { entry_path, settings }], session)
}

/// The fields of one entry to write, named from it - see `set_in_entries_at`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EntryWrite {
    #[serde(alias = "entryPath")]
    pub entry_path: Vec<String>,
    pub settings: Vec<ValueWrite>,
}

/// `set_in_entry_at` for several entries in one change - cards dragged together on a canvas.
/// The entries are written in the order given, each found again by its path, so one undo step
/// takes back every card that moved.
pub fn set_in_entries_at(
    path: &str,
    document: &str,
    entries: Vec<EntryWrite>,
    session: &str,
) -> Result<ResolvedUpdate> {
    change_document(path, document, session, move |nodes| {
        for EntryWrite { entry_path, settings } in &entries {
            let entry = format!("/{}", entry_path.join("/"));
            for set in settings {
                crate::actions::ActionExecutor::set_in_entry_at(nodes, &entry, &set.node_path, set.value.clone())?;
            }
        }
        Ok(())
    })
}

/// One value to write, named by the path of node names the page already speaks in.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ValueWrite {
    #[serde(alias = "nodePath")]
    pub node_path: Vec<String>,
    pub value: OverseerValue,
}

/// Set several values as one change.
///
/// Not the same as writing each in turn. A change is read, applied and written in one pass, so
/// several values arriving together make one file write and one step to take back - where three
/// writes in a row would make three of each, and the person who typed once would press Undo
/// three times to get back to where they started.
///
/// Applied in the order given, against the document as the file says it, which is what keeps a
/// change made elsewhere in the meantime from being thrown away. If one of them cannot be
/// applied the whole change is refused rather than half written: the page is told, and the file
/// still says what it did.
pub fn write_values_at(
    path: &str,
    document: &str,
    writes: Vec<ValueWrite>,
    session: &str,
) -> Result<ResolvedUpdate> {
    change_document(path, document, session, move |nodes| {
        for write in &writes {
            crate::actions::ActionExecutor::assign_value(
                nodes,
                &format!("/{}", write.node_path.join("/")),
                write.value.clone(),
            )?;
        }
        Ok(())
    })
}

/// What the drawer shows of the settings every document is drawn through - see `environment`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Settings {
    /// The themes there are to choose from, by name.
    pub themes: Vec<String>,
    /// The one chosen, where the settings name one by its file.
    pub theme: Option<String>,
    /// `light`, `dark` or `system`.
    pub mode: String,
    /// The day a week starts on, `monday` to `sunday`, or `system` for the locale's.
    pub week_start: String,
    /// The extensions a document may have, without the dot - see `bases::document_extensions`.
    pub extensions: Vec<String>,
}

/// The settings kept in this file, or those every document is drawn through until there is one.
pub fn settings_in(file: &std::path::Path) -> Settings {
    let text = crate::writelock::read_to_string(file)
        .unwrap_or_else(|_| crate::environment::DEFAULT.to_string());
    let nodes = crate::parser::parse_document(&text).map(|(_, nodes)| nodes).unwrap_or_default();
    let theme = chosen_theme(&nodes);
    let (mode, week_start) = chosen_look(&nodes);
    let (themes, extensions) = crate::environment::with_file(file.to_path_buf(), || {
        (crate::environment::themes(), crate::bases::document_extensions())
    });
    Settings { themes, theme, mode, week_start, extensions }
}

/// The mode and the first weekday a settings document chose, as it wrote them: `"system"` stays
/// `"system"`, where a document's `mode` and `week_start` are what it stands for.
pub fn chosen_look(nodes: &[OverseerNode]) -> (String, String) {
    let mut mode = crate::environment::SYSTEM.to_string();
    let mut week_start = crate::environment::SYSTEM.to_string();
    for node in declared_settings(nodes) {
        if let Some(OverseerValue::String(said)) = node.parameters.get("value") {
            if node.name == crate::environment::MODE {
                mode = said.clone();
            } else if node.name == crate::environment::WEEK_START {
                week_start = said.clone();
            }
        }
    }
    (mode, week_start)
}

/// The theme a settings document chose, by the name of the file its `theme` is based on.
pub fn chosen_theme(nodes: &[OverseerNode]) -> Option<String> {
    let mut theme = None;
    for node in declared_settings(nodes) {
        if node.name == "theme" {
            if let Some(OverseerValue::Template(path)) = node.parameters.get("base") {
                theme = crate::bases::reference(path).file.and_then(|file| {
                    std::path::Path::new(&file)
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                });
            }
        }
    }
    theme
}

/// The declarations a settings document makes at its top, as it wrote them.
fn declared_settings(nodes: &[OverseerNode]) -> Vec<&OverseerNode> {
    let mut out = Vec::new();
    for node in nodes {
        if crate::contexts::is_declaration(node) {
            out.push(node);
        } else if crate::addressing::is_wrapper(node) && !crate::contexts::is_context(node) {
            out.extend(declared_settings(&node.children));
        }
    }
    out
}

/// Choose a theme, a mode, the day a week starts on, or any of them, as one change to the settings
/// - made first, where there are none yet, with what they would have said.
///
/// The mode and the first weekday are ordinary values; settings from before there was a first
/// weekday to choose are given its declaration, at their end. The theme is the `base=` of the settings' `theme`, so that what
/// the user has changed of it - the keys inside the block - stays as it is and now changes the
/// theme chosen instead.
pub fn choose_settings(
    file: &std::path::Path,
    theme: Option<String>,
    mode: Option<String>,
    week_start: Option<String>,
) -> Result<Settings> {
    if let Some(mode) = &mode {
        if !["light", "dark", crate::environment::SYSTEM].contains(&mode.as_str()) {
            return Err(OverseerError::ValidationError(format!("no mode '{}'", mode)));
        }
    }
    if let Some(day) = &week_start {
        if day != crate::environment::SYSTEM && !crate::environment::DAYS.contains(&day.as_str()) {
            return Err(OverseerError::ValidationError(format!("no day '{}'", day)));
        }
    }
    if let Some(theme) = &theme {
        // A name, not a path: it is looked for among the themes there are.
        if !crate::environment::with_file(file.to_path_buf(), crate::environment::themes).contains(theme) {
            return Err(OverseerError::ValidationError(format!("no theme '{}'", theme)));
        }
    }
    if !file.exists() {
        std::fs::write(file, crate::environment::DEFAULT)
            .map_err(|e| OverseerError::IoError(format!("could not make the settings: {}", e)))?;
    }
    let path = file.to_string_lossy().into_owned();
    crate::environment::with_file(file.to_path_buf(), || {
        change_document(&path, crate::environment::FILE, "", |nodes| {
            if let Some(mode) = mode.clone() {
                crate::actions::ActionExecutor::assign_value(
                    nodes,
                    &format!("/{}", crate::environment::MODE),
                    OverseerValue::String(mode),
                )?;
            }
            if let Some(day) = week_start.clone() {
                if declaration_mut(nodes, crate::environment::WEEK_START).is_none() {
                    let text = format!(
                        "context {} = {}\n",
                        crate::environment::WEEK_START,
                        crate::file_ops::FileOperations::serialize_value(&OverseerValue::String(day.clone()))
                    );
                    let (_, mut made) = crate::parser::parse_document(&text)
                        .map_err(|_| OverseerError::ValidationError("the first weekday could not be written".into()))?;
                    nodes.append(&mut made);
                    crate::actions::note_acted();
                } else {
                    crate::actions::ActionExecutor::assign_value(
                        nodes,
                        &format!("/{}", crate::environment::WEEK_START),
                        OverseerValue::String(day),
                    )?;
                }
            }
            if let Some(theme) = theme.clone() {
                let declaration = declaration_mut(nodes, "theme").ok_or_else(|| {
                    OverseerError::ValidationError("the settings declare no theme".into())
                })?;
                declaration.parameters.insert(
                    "base".to_string(),
                    OverseerValue::Template(format!("themes/{}.os/theme", theme)),
                );
                // Changed, for the writer, which otherwise gives back the line as it was read.
                declaration.set_source_fingerprint(None);
                // Changed by hand rather than by an action, so said to have been: a change that
                // reports nothing done is not written when the settings were already worked out.
                crate::actions::note_acted();
            }
            Ok(())
        })
    })?;
    Ok(settings_in(file))
}

fn declaration_mut<'a>(nodes: &'a mut [OverseerNode], name: &str) -> Option<&'a mut OverseerNode> {
    for node in nodes.iter_mut() {
        if crate::contexts::is_declaration(node) {
            if node.name == name {
                return Some(node);
            }
        } else if crate::addressing::is_wrapper(node) && !crate::contexts::is_context(node) {
            if let Some(found) = declaration_mut(&mut node.children, name) {
                return Some(found);
            }
        }
    }
    None
}

/// Run one handler, named the same way.
///
/// `typed` is what the page's textboxes hold as the press is made. It is put on them for the
/// length of the press and taken off again before anything is worked out or written - see
/// `actions::hold_typed_text` - and the answer names the ones a copy used, for the page to empty.
///
/// `writing` is values to write first, as part of the same change: a field's `on change`, sent
/// with the value that changed it. Written separately, the two were two steps to take back, and
/// taking back one of them left the other - a task picked as finished and moved to the history
/// came back on the list still saying finished. Settled before the handler runs, so what it reads
/// is worked out from the value just written.
pub fn run_event_at(
    path: &str,
    document: &str,
    node_path: Vec<String>,
    event_name: String,
    session: &str,
    typed: Vec<ValueWrite>,
    writing: Vec<ValueWrite>,
) -> Result<ResolvedUpdate> {
    let emptied = std::cell::RefCell::new(Vec::new());
    let mut update = change_document(path, document, session, |nodes| {
        let writes: Vec<(String, OverseerValue)> =
            writing.iter().map(|w| (format!("/{}", w.node_path.join("/")), w.value.clone())).collect();
        let typed: Vec<(Vec<String>, OverseerValue)> =
            typed.iter().map(|t| (t.node_path.clone(), t.value.clone())).collect();
        // The way back to here, should the press have to be run again: the tree the change started
        // from, with the same values written and the same text typed - see `actions::restart_from`.
        let way_back = crate::actions::holds_a_start().then(|| (writes.clone(), typed.clone()));
        if !writes.is_empty() {
            for (target, value) in writes {
                crate::actions::ActionExecutor::assign_value(nodes, &target, value)?;
            }
            crate::actions::ActionExecutor::settle_for_what_comes_next(nodes);
        }
        let held = crate::actions::hold_typed_text(nodes, &typed);
        if let Some((writes, typed)) = way_back {
            crate::actions::restart_from(move || {
                let mut nodes = crate::actions::copy_of_the_start()?;
                if !writes.is_empty() {
                    for (target, value) in writes {
                        crate::actions::ActionExecutor::assign_value(&mut nodes, &target, value).ok()?;
                    }
                    crate::actions::ActionExecutor::settle_for_what_comes_next(&mut nodes);
                }
                crate::actions::put_typed_text(&mut nodes, &typed);
                Some(nodes)
            });
        }
        let ran = crate::actions::ActionExecutor::execute_event(nodes, &node_path, &event_name);
        crate::actions::let_go_of_typed_text(nodes, held);
        *emptied.borrow_mut() = crate::actions::take_emptied();
        ran.map(|_| ())
    })?;
    update.emptied = emptied.into_inner();
    Ok(update)
}

/// Whether the file still says what the caller was working from.
///
/// A page holds the document as text and sends that text back to be written. If the file has
/// moved on since it was loaded - the bot logged a meal, another tab saved - then the text in
/// hand was built without that write, and writing it discards the other one silently. Refusing
/// is the only answer that cannot lose somebody's work.
///
/// Compared after canonicalizing, so a difference that is only formatting is not a conflict.
/// `None` for `was` means the caller did not say what it started from, and nothing is checked -
/// which is what a document being saved for the first time looks like.
pub fn still_says_what_it_did(on_disk: &str, was: Option<&str>) -> bool {
    match was {
        None => true,
        Some(was) => canonicalize_document(on_disk) == canonicalize_document(was),
    }
}

/// The same, for a caller that holds the file only by its version - see `for_the_page`.
///
/// Exact rather than canonical: the version names the text this side wrote, so a file saying
/// anything else, even only differently laid out, was written by something else since.
pub fn still_is_version(on_disk: &str, version: Option<&str>) -> bool {
    match version {
        None => true,
        Some(version) => version_of(on_disk) == version,
    }
}

/// Refuse a save built on a document that has since moved on - the check both doors make before
/// they write a text a page or window sends back.
///
/// `was` is the text the caller started from, `version` the same said by version, which is all a
/// page holds of a file it last heard of from an instruction's answer - see `for_the_page`. A
/// caller that says neither is not checked, and nor is a file not yet on disk: a document being
/// written for the first time has nothing to have moved on from. There is no merge to attempt and
/// no safe overwrite, so the refusal says so and leaves the person to open the document again.
///
/// `name` is the document as the caller asked for it, never a path on this machine, because the
/// refusal is shown to whoever asked.
pub fn refuse_if_moved_on(
    path: &std::path::Path,
    name: &str,
    was: Option<&str>,
    version: Option<&str>,
) -> std::result::Result<(), String> {
    if was.is_none() && version.is_none() {
        return Ok(());
    }
    let Ok(on_disk) = crate::writelock::read_to_string(path) else {
        return Ok(());
    };
    let still = match was {
        Some(was) => still_says_what_it_did(&on_disk, Some(was)),
        None => still_is_version(&on_disk, version),
    };
    if still {
        return Ok(());
    }
    Err(format!(
        "'{}' has changed since this page loaded it. Saving now would throw that change away, so nothing has been written. Open the document again and make the edit.",
        name
    ))
}

/// What the parser would pass over in `text`, one sentence for each - see `parser::unread_at`.
pub fn unreadable(text: &str) -> Vec<String> {
    fn gather(nodes: &[OverseerNode], out: &mut Vec<String>) {
        for node in nodes {
            if let Some(OverseerValue::String(said)) = node.parameters.get(crate::parser::PARSE_ERROR) {
                out.extend(said.lines().map(str::to_string));
            }
            gather(&node.children, out);
        }
    }
    match crate::parser::parse_document(text) {
        Ok((rest, nodes)) => {
            let mut out = Vec::new();
            gather(&nodes, &mut out);
            if !rest.trim().is_empty() {
                out.push(format!("could not read from: {}", rest.lines().next().unwrap_or_default().trim()));
            }
            out
        }
        Err(e) => vec![format!("the text could not be read: {}", e)],
    }
}

/// A text named in a few bytes.
///
/// FNV-1a rather than the standard library's hasher, whose output may change from one build to
/// the next: a page left open across a deploy still holds versions the new server has to read the
/// same way. The length rides along so two texts would have to collide at the same length too.
pub fn version_of(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:016x}-{}", hash, text.len())
}

/// The files a document's mounts were read from and how each stood then - `actions::mounts_held` -
/// named in a few bytes, the same whichever order they were found in. Empty for none, so a
/// document that mounts nothing says nothing about it.
pub fn reads_version(reads: &[(String, String)]) -> String {
    if reads.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<&(String, String)> = reads.iter().collect();
    sorted.sort();
    let named: String = sorted.iter().map(|(file, stamp)| format!("{}\t{}\n", file, stamp)).collect();
    version_of(&named)
}

/// The texts handed out by version, newest last, for `load_overseer_text` to give back.
///
/// A page needs the text of its document only when something goes the long way - a write was
/// refused and is worked out from the text instead, or there is no file yet - so it is kept here
/// for when it is asked for rather than sent with every answer. A few, because a page only ever
/// asks for the one it was last told about; one that is gone by then is rebuilt from the document
/// the page holds, which is what the page did before this existed.
///
/// Each with the file it is of: a version is asked for through a document the asker may read, and
/// must name no other document's text to them.
static HANDED_OUT: parking_lot::Mutex<Vec<(std::path::PathBuf, String, std::sync::Arc<str>)>> =
    parking_lot::Mutex::new(Vec::new());
const HANDED_OUT_KEPT: usize = 12;

/// How many texts are kept for handing back, and how many bytes - for the server's memory report.
pub fn handed_out_held() -> (usize, usize) {
    let kept = HANDED_OUT.lock();
    (kept.len(), kept.iter().map(|(_, _, text)| text.len()).sum())
}

/// A file as `HANDED_OUT` knows it, however its path was spelled.
fn as_handed_out(path: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(path);
    crate::bases::canonical(path).unwrap_or_else(|| path.to_path_buf())
}

fn hand_out(path: &str, text: String) -> String {
    let version = version_of(&text);
    let file = as_handed_out(path);
    let mut kept = HANDED_OUT.lock();
    kept.retain(|(of, held, _)| *of != file || *held != version);
    kept.push((file, version.clone(), std::sync::Arc::from(text)));
    let over = kept.len().saturating_sub(HANDED_OUT_KEPT);
    kept.drain(..over);
    version
}

/// Keep what a page showing a text the file has just moved on from needs to catch up from it: the
/// text by its version, which is all the page names it by - a page that opened the document was
/// sent its text whole, and never told a version anyone kept - and the tree, when the write took
/// it from the cache rather than leaving it there - see `document_cache::keep_superseded`.
pub(crate) fn keep_for_catching_up(path: &str, was: &str, before: Option<Vec<OverseerNode>>) {
    if let Some(before) = before {
        crate::document_cache::keep_superseded(was, before);
    }
    hand_out(path, was.to_string());
}

/// Let go of what is held for the text an undo has just taken back out of the file at `path`,
/// keeping what a page that shows it needs to catch up from it - see
/// `document_cache::put_back_from`. In the document's folder, as everything held for it is.
pub(crate) fn put_back_from(path: &std::path::Path, undone: String) {
    let listened = crate::watch::listened(path);
    crate::document_cache::put_back_from(&undone, listened);
    if listened {
        hand_out(&path.to_string_lossy(), undone);
    }
}

/// The text a version names of the document at `path`: one handed out for it lately, or the file if that is what it says now.
pub fn text_of_version(path: &str, version: &str) -> Option<String> {
    let file = as_handed_out(path);
    let kept = HANDED_OUT.lock();
    if let Some((_, _, text)) = kept.iter().rev().find(|(of, held, _)| *of == file && held == version) {
        return Some(text.to_string());
    }
    drop(kept);
    let on_disk = crate::writelock::read_to_string(path).ok()?;
    (version_of(&on_disk) == version).then_some(on_disk)
}

/// An answer as the page is sent it: a described change without the document's text.
///
/// The text was nearly all of every answer - 222 KB of the 267 KB a press on tasks.os came back
/// with, 31 KB of the 36 KB after compression, and all but half a kilobyte of a field write - and
/// the page reads it only when something goes the long way. So it is named by its version and
/// kept here, and `load_overseer_text` gives it back when it is wanted. The file's own text, which
/// differs when a viewer's values are in play, goes the same way.
///
/// A whole document keeps its text: it is a fraction of that answer, and a page given a whole
/// document is about to work from it. The file's text goes either way, since all the page does
/// with it is check a later save against it - which its version does as well.
pub fn for_the_page(path: &str, mut update: ResolvedUpdate) -> ResolvedUpdate {
    if let Some(file) = update.file_text.take() {
        update.file_version = Some(hand_out(path, file));
    }
    if update.changes.is_none() {
        update.version = version_of(&update.text);
        return update;
    }
    update.version = hand_out(path, std::mem::take(&mut update.text));
    update
}

/// The document at `path` as `host/open` describes it to a drawer drawn beside it on this
/// computer - the desktop's counterpart of the server's `DocumentRoot::open_beside`. The app opens
/// any file there is, so one that exists may be edited and one that does not is not there at all;
/// there is no `read` here.
pub fn open_beside(path: &str) -> crate::environment::Open {
    let at = std::path::Path::new(path);
    let can = if at.is_file() { "edit" } else { "" };
    let undoable = !can.is_empty()
        && crate::undo::beside(at).is_some_and(|(folder, file)| crate::undo::depth(&folder, &file) > 0);
    let name = at
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let label = crate::menu::label_in(at).unwrap_or_else(|| name.clone());
    crate::environment::Open {
        path: path.to_string(),
        name,
        label,
        can: can.to_string(),
        // The person owns the disk: whatever file they open, its text is theirs to change.
        source: can.to_string(),
        undoable,
    }
}

/// Write a document, keeping what it said so the write can be taken back.
///
/// The server writes through `write_keeping_a_step_back` too, naming the document as it was asked
/// for. Both keep the history beside the file - see `undo::beside`.
pub fn write_file_keeping_a_step_back(path: &str, text: &str) -> std::io::Result<()> {
    let at = std::path::Path::new(path);
    // Every write the page's instructions make comes through here, on a server for someone it
    // may not let change this document - see `access`.
    let named = at.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    write_keeping_a_step_back(at, &named, text, crate::access::may(at, crate::access::Need::Edit))
        .map(|_| ())
        .map_err(std::io::Error::from)
}

/// Why a write was not made: whoever asked may not change the file, the text was refused - too
/// large - or the file could not be written. Kept apart so each door can answer in its own terms.
#[derive(Debug)]
pub enum NotWritten {
    ReadOnly,
    Refused(String),
    Failed(std::io::Error),
}

impl From<NotWritten> for std::io::Error {
    fn from(not: NotWritten) -> Self {
        match not {
            NotWritten::ReadOnly => {
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, crate::access::READ_ONLY)
            }
            NotWritten::Refused(why) => std::io::Error::other(why),
            NotWritten::Failed(e) => e,
        }
    }
}

/// The same, once whoever is asking has been asked about the file - `allowed` is the answer -
/// with `name` the document as it is to be called in a refusal. Every write either door makes of
/// a document comes through here. Answers with the name of the step kept, when there was
/// something to keep and it could be.
pub(crate) fn write_keeping_a_step_back(
    at: &std::path::Path,
    name: &str,
    text: &str,
    allowed: bool,
) -> std::result::Result<Option<String>, NotWritten> {
    if !allowed {
        return Err(NotWritten::ReadOnly);
    }
    refuse_oversized(name, at, text).map_err(NotWritten::Refused)?;
    // Before the write, and only when there is something to keep: a document being created has
    // nothing to go back to.
    let mut step = None;
    if let Ok(previous) = std::fs::read_to_string(at) {
        // A write that says what the file already says is not a change, and recording a step
        // for it makes an undo that does nothing. That was not rare once every change began
        // saving itself: a button that moves a `guarded` field does something visible and
        // correctly leaves the file alone, so every press left an empty step behind and the
        // count stopped meaning how many undos would move anything.
        if previous == text {
            return Ok(None);
        }
        step = keep_a_step(at, Some(&previous), text);
    }
    if let Err(e) = crate::writelock::replace(at, text.as_bytes()) {
        forget_a_step(at, step);
        return Err(NotWritten::Failed(e));
    }
    crate::watch::wrote(at);
    Ok(step)
}

/// Keep what the file at `at` says, before `leaves` is written over it - see `undo::remember`.
fn keep_a_step(at: &std::path::Path, text: Option<&str>, leaves: &str) -> Option<String> {
    let (beside, named) = crate::undo::beside(at)?;
    crate::undo::remember(&beside, &named, text, leaves)
}

/// Let go of a step kept for a write that then failed, which would take back nothing.
fn forget_a_step(at: &std::path::Path, step: Option<String>) {
    if let (Some(step), Some((beside, named))) = (step, crate::undo::beside(at)) {
        crate::undo::forget_named(&beside, &named, &step);
    }
}

/// The most a document may hold, in bytes: just under the 100 MiB at which GitHub turns a file
/// away and asks for LFS, which is where a folder of documents synced there would stop backing up.
pub const DOCUMENT_MOST_BYTES: u64 = 95 * 1024 * 1024;

/// What a write is held to: `DOCUMENT_MOST_BYTES`, but for a test.
static MOST_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(DOCUMENT_MOST_BYTES);

/// Another figure for the duration of a test, so that it need not write documents of 95 MB. `None`
/// puts `DOCUMENT_MOST_BYTES` back.
pub fn set_document_most_bytes(most: Option<u64>) {
    MOST_BYTES.store(most.unwrap_or(DOCUMENT_MOST_BYTES), std::sync::atomic::Ordering::Relaxed);
}

/// Refuse text that would take a file past `DOCUMENT_MOST_BYTES`.
///
/// No real document comes near the figure, so this is a stop for a fault, not a quota: an append
/// that doubled an indent each time once took a document to 1.2 GB through ordinary writes, with
/// nothing saying so until the page could no longer hold it. Text no larger than the file already
/// is passes whatever its size, or a document past the figure could never be repaired by writing
/// it smaller. Undo is not asked for the same reason: it only puts back what was there.
pub fn refuse_oversized(name: &str, file: &std::path::Path, text: &str) -> std::result::Result<(), String> {
    let size = text.len() as u64;
    let most = MOST_BYTES.load(std::sync::atomic::Ordering::Relaxed);
    if size <= most {
        return Ok(());
    }
    if std::fs::metadata(file).is_ok_and(|now| size <= now.len()) {
        return Ok(());
    }
    const MIB: u64 = 1024 * 1024;
    Err(format!(
        "'{}' would be {} MB, and a document may be at most {} MB, so nothing has been written.",
        name,
        size.div_ceil(MIB),
        most / MIB
    ))
}

/// Refuse a write that would take the document or a file it mounts past the most a document may
/// hold. Asked before any of them is written, as `refuse_writing_through` is, so a refused write
/// leaves every file as it was.
pub fn refuse_outgrowing(
    document: &str,
    path: impl AsRef<std::path::Path>,
    text: Option<&str>,
    mounts: &[crate::actions::MountWrite],
) -> std::result::Result<(), String> {
    if let Some(text) = text {
        refuse_oversized(document, path.as_ref(), text)?;
    }
    for write in mounts {
        let file = std::path::Path::new(&write.file);
        let named = file.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        refuse_oversized(&named, file, &write.text)?;
    }
    Ok(())
}

/// Refuse a write that reached into a mount it may not go through.
///
/// `mutable=true` on the mount is what lets a write through, and on a server the person must
/// also be able to change the file it was read from - see `access`. Asked of every mount before
/// any file is written, so a refused write leaves every file as it was. The answer is the
/// sentence to give whoever asked.
pub fn refuse_writing_through(writes: &[crate::actions::MountWrite]) -> std::result::Result<(), String> {
    for write in writes {
        // Made again before anything is written, and only then known to have changed anything.
        if write.cannot == Some(crate::actions::Cannot::Moved) {
            continue;
        }
        if !write.writable {
            return Err(format!(
                "'{}' is mounted read-only here, so nothing can be written through it",
                write.mount
            ));
        }
        if !crate::access::may(std::path::Path::new(&write.file), crate::access::Need::Edit) {
            return Err(crate::access::READ_ONLY.into());
        }
    }
    Ok(())
}

/// Refuse a write that would reach into a part of the document it may not change.
///
/// A part is written through its document, so whoever may change the document may write its parts -
/// see `access::may_write_part`. Asked of every part before any file is written, as
/// `refuse_writing_through` is.
pub fn refuse_writing_parts(
    document: &std::path::Path,
    writes: &[crate::actions::MountWrite],
) -> std::result::Result<(), String> {
    for write in writes {
        if !crate::access::may_write_part(std::path::Path::new(&write.file), document) {
            return Err(crate::access::READ_ONLY.into());
        }
    }
    Ok(())
}

/// The other files a change wrote, and what each said before: nothing, for one it made.
#[derive(Debug, Default)]
pub struct WroteAlong {
    pub files: Vec<crate::undo::Along>,
    before: Vec<Option<String>>,
}

impl WroteAlong {
    /// Put every one back, for a change that could not be written whole. Only while their locks
    /// are still held, so nothing else has been written there since.
    fn put_back(self) {
        for (went, before) in self.files.into_iter().zip(self.before).rev() {
            let at = std::path::Path::new(&went.file);
            if before.as_ref() == Some(&went.wrote) {
                continue;
            }
            let done = match before {
                Some(text) => crate::writelock::replace(at, text.as_bytes()),
                None => std::fs::remove_file(at),
            };
            // One that could not be put back keeps its step, which is the way back left.
            if done.is_ok() {
                forget_a_step(at, went.step.filter(|step| !step.is_empty()));
                crate::watch::wrote(at);
            }
        }
    }
}

/// Write what a write left in mounts to the files they were read from, each keeping its own step:
/// all of them, or none when one cannot be written.
///
/// `document` is the document the write was made to: a part of it is written by whoever may change
/// it - see `access::may_write_part`.
pub fn write_through_mounts(
    document: &std::path::Path,
    writes: Vec<crate::actions::MountWrite>,
) -> std::io::Result<WroteAlong> {
    let mut along = WroteAlong::default();
    for write in writes {
        if let Err(e) = write_one_along(document, write, &mut along) {
            along.put_back();
            return Err(e);
        }
    }
    Ok(along)
}

fn write_one_along(
    document: &std::path::Path,
    write: crate::actions::MountWrite,
    along: &mut WroteAlong,
) -> std::io::Result<()> {
    // A file this makes - a list's new part - has nothing to be put back to, and taking the
    // write back takes the file away, which its step says.
    let at = std::path::Path::new(&write.file);
    let allowed = crate::access::may_write_part(at, document);
    let before = match std::fs::read_to_string(at) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut made = None;
    if allowed && before.is_none() {
        if let Some(folder) = at.parent() {
            std::fs::create_dir_all(folder)?;
        }
        made = keep_a_step(at, None, &write.text);
    }
    let named = at.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let step = match write_keeping_a_step_back(at, &named, &write.text, allowed) {
        Ok(step) => step.or(made),
        Err(not) => {
            forget_a_step(at, made);
            return Err(not.into());
        }
    };
    along.before.push(before);
    along.files.push(crate::undo::Along {
        file: write.file,
        wrote: write.text,
        step: Some(step.unwrap_or_default()),
    });
    Ok(())
}

/// Make the document's newest step the one that takes back what went through its mounts.
///
/// One press is one step for the person who pressed, though it wrote two files. When the
/// document's own text did not move there is no step of its own to hang that on, so one is made
/// that puts back the same text: undoing it takes back only what the mounts wrote.
pub fn one_step_with(path: &std::path::Path, wrote_itself: bool, text_now: &str, along: &[crate::undo::Along]) {
    if along.is_empty() {
        return;
    }
    let Some((beside, named)) = crate::undo::beside(path) else { return };
    if !wrote_itself && crate::undo::remember(&beside, &named, Some(text_now), text_now).is_none() {
        // No step to hang it on: the newest is another write's.
        return;
    }
    crate::undo::along_with_newest(&beside, &named, along);
}

/// Take back what a step wrote through mounts, each file only while it still says what was
/// written there. Answers with the files left alone. The caller holds them all.
///
/// A mounted file is often somebody else's - a shopping list two people share - and putting back
/// what it said before would throw away whatever they have written since. A part of `document`,
/// the document being taken back, goes back for whoever may change the document, as it was
/// written - see `access::may_write_part`.
pub fn take_back_along(document: &std::path::Path, along: Vec<crate::undo::Along>) -> Vec<String> {
    let mut left_alone = Vec::new();
    for went in along {
        let at = std::path::Path::new(&went.file);
        let named = at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let still = std::fs::read_to_string(at).is_ok_and(|now| now == went.wrote);
        // The step this write left there, and only while it is the newest: the file can say what
        // was written and have been changed and changed back since, and the newest step then puts
        // back what it said in between.
        let step = crate::undo::beside(at)
            .filter(|_| still && crate::access::may_write_part(at, document))
            .and_then(|(beside, file)| crate::undo::newest(&beside, &file))
            .filter(|step| went.step.as_ref().is_none_or(|left| *left == step.name()));
        let taken = step.is_some_and(|step| {
            let put_back = if step.made_the_file() {
                std::fs::remove_file(at)
            } else {
                crate::writelock::replace(at, step.text.as_bytes())
            };
            let done = put_back.is_ok();
            if done {
                crate::watch::wrote(at);
                step.forget();
            }
            done
        });
        if !taken {
            left_alone.push(named);
        }
    }
    left_alone
}

/// Put a document back the way it was before the last write. Answers with the steps remaining,
/// and the mounted files whose part of that step was left alone - see `take_back_along`.
///
/// The undo write records no step of its own, so undoing twice walks back two writes rather than
/// swapping between the same two states.
pub fn undo_document(path: &str) -> Result<(usize, Vec<String>)> {
    let at = std::path::Path::new(path);
    let named = at.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    undo_named(at, &named)
}

/// The same, with `name` the document as it is to be called in a refusal - the server's name as
/// asked, never a path on this machine, since the refusal is shown to whoever asked. A refusal is
/// a `ValidationError`, a file that could not be written an `IoError`.
///
/// Refused, too, when the file no longer says what its last write here left: an editor or a sync
/// has changed it since, and no step holds what it says now, so putting the older text over it
/// would lose that for good. The rule a mounted file already goes by - see `take_back_along`.
pub fn undo_named(at: &std::path::Path, name: &str) -> Result<(usize, Vec<String>)> {
    let Some((beside, named)) = crate::undo::beside(at) else {
        return Err(OverseerError::ValidationError(format!("'{}' is not a document", name)));
    };
    // The files the step went along to are held with the document, and all of them have to be
    // taken at once - see `writelock`. So the step is read to know them, and again once they are
    // held: another write may have left a newer one, with files of its own.
    let went_to = |step: &Option<crate::undo::Step>| -> Vec<std::path::PathBuf> {
        step.iter().flat_map(|step| &step.along).map(|went| std::path::PathBuf::from(&went.file)).collect()
    };
    let (_held, step) = loop {
        let files = went_to(&crate::undo::newest(&beside, &named));
        let held = crate::writelock::lock_all(std::iter::once(at).chain(files.iter().map(|file| file.as_path())));
        let step = crate::undo::newest(&beside, &named);
        if went_to(&step).iter().all(|file| files.contains(file)) {
            break (held, step);
        }
    };
    let Some(step) = step else {
        return Err(OverseerError::ValidationError(format!(
            "there is nothing to take back for '{}'",
            name
        )));
    };
    let undone = match std::fs::read_to_string(at) {
        Ok(now) => Some(now),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(OverseerError::IoError(format!("could not read '{}': {}", name, e))),
    };
    if undone.as_ref().is_some_and(|now| !step.stands(now)) {
        return Err(OverseerError::ValidationError(format!(
            "'{}' was changed outside Overseer since its last change here, and undo would lose that, so nothing was taken back",
            name
        )));
    }
    crate::writelock::replace(at, step.text.as_bytes())
        .map_err(|e| OverseerError::IoError(format!("could not replace '{}': {}", name, e)))?;
    crate::watch::wrote(at);
    let along = step.along.clone();
    if let Some(undone) = undone.filter(|undone| *undone != step.text) {
        put_back_from(at, undone);
    }
    step.forget();
    let left_alone = take_back_along(at, along);
    Ok((crate::undo::depth(&beside, &named), left_alone))
}

/// What a document's text says at one address, without working the whole thing out.
///
/// For reading back what a press put in a viewer's field: the value is already in the text the
/// press produced, and parsing is enough to find it. Resolving would be the wrong answer as well
/// as the slower one - what is wanted is the value that was written, not what it computes to.
pub fn value_at(text: &str, address: &str) -> Option<OverseerValue> {
    let (_rest, nodes) = parse_document(text).ok()?;
    get_field_value_by_path(&nodes, address)
}

/// The document to write, with the viewer's fields put back to what the document authored.
///
/// For a press that moved both something real and something that is only the viewer's: the real
/// change has to be written and the viewer's must not be. What was authored for those fields is
/// in the text as it stood, so it is read from there - parsed and not resolved, because what is
/// wanted is the formula the document holds rather than the number it came to.
///
/// `None` when the text cannot be parsed, which leaves the caller writing what it had.
pub fn without_the_viewers_values(
    serialized: &str,
    as_it_stood: &str,
    addresses: &[String],
) -> Option<String> {
    let (_rest, authored) = parse_document(as_it_stood).ok()?;
    let reverts: Vec<GuardedRevert> = addresses
        .iter()
        .map(|path| GuardedRevert {
            path: path.clone(),
            // Absent means the field had no authored value at all, and the override should
            // simply go - which is what `save_document_from_text` does with `None`.
            value: get_field_value_by_path(&authored, path),
        })
        .collect();
    save_document_from_text(serialized.to_string(), reverts).ok()
}

/// The document to write, as `without_the_viewers_values` gives it, from the tree `serialized` was
/// made from rather than from that text: the viewer's fields are put back to what the document
/// authored, the tree is serialized, and the viewer's values go back where they were, so the tree
/// is still the one this viewer is shown and held for.
///
/// Reading the text again worked the whole document out a second time on every write a viewer's
/// value was held for - after one step back on a food tracker, 2.5 seconds of each meal the bot
/// logged. The tree is the one that text was serialized from, so what it gives is the same.
///
/// `None` when the text as it stood cannot be parsed, or an address is not in the tree, which
/// leaves the caller to the text.
pub(crate) fn without_the_viewers_values_in(
    nodes: &mut [OverseerNode],
    as_it_stood: &str,
    addresses: &[String],
) -> Option<String> {
    let (_rest, authored) = parse_document(as_it_stood).ok()?;
    if !addresses.iter().all(|path| guarded_node_mut(nodes, path).is_some()) {
        return None;
    }
    let mut were = Vec::with_capacity(addresses.len());
    for path in addresses {
        let node = guarded_node_mut(nodes, path)?;
        were.push((node.parameters.get("value").cloned(), node.source_fingerprint()));
        put_back_authored(node, get_field_value_by_path(&authored, path));
    }
    let text = FileOperations::serialize_nodes(nodes).ok();
    // Put back last to first, so an address named twice ends as it began.
    for (path, (value, fingerprint)) in addresses.iter().zip(were).rev() {
        if let Some(node) = guarded_node_mut(nodes, path) {
            match value {
                Some(value) => {
                    node.parameters.insert("value".to_string(), value);
                }
                None => {
                    node.parameters.remove("value");
                }
            }
            node.set_source_fingerprint(fingerprint);
        }
    }
    text
}

/// A field a viewer's value was written to, found as the page and the actions name it - see
/// `get_field_value_by_path` - and only then by the older finders, which number a name inside one
/// wrapper.
fn guarded_node_mut<'a>(nodes: &'a mut [OverseerNode], path: &str) -> Option<&'a mut OverseerNode> {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    match crate::addressing::indices_at_path(nodes, &parts.join("/")) {
        Some(at) => crate::addressing::node_at_indices_mut(nodes, &at),
        None => {
            if find_node_by_path_mut(nodes, &parts).is_some() {
                find_node_by_path_mut(nodes, &parts)
            } else {
                find_node_by_path_mut_transparent(nodes, &parts)
            }
        }
    }
}

/// A field given back what the document authored for it, or nothing when it authored nothing.
fn put_back_authored(node: &mut OverseerNode, value: Option<OverseerValue>) {
    match value {
        Some(value) => {
            node.parameters.insert("value".to_string(), value);
        }
        None => {
            node.parameters.remove("value");
        }
    }
    // The text the node came from holds the viewer's value, so the node no longer matches the
    // source it would otherwise be replayed from. No override marker: this value belongs to the
    // document, not to the user.
    node.set_source_fingerprint(None);
}

/// Serialize a document held as text, restoring guarded fields to what the document authored.
///
/// `mutable="guarded"` means a field can be changed in the open document and the change is
/// never written to disk - navigating days in the calorie tracker is the motivating case. The
/// text a caller holds comes from resolving *with* those changes applied, because that is how
/// the view updates, so the text used for resolving and the text to be saved legitimately
/// differ. The difference is a handful of fields, and they travel here rather than the caller
/// sending back the whole document to be serialized.
pub fn save_document_from_text(content: String, guarded: Vec<GuardedRevert>) -> Result<String> {
    match parse_document(&content) {
        // Only comments, or nothing that could be read: there is no node to hold the text.
        Ok((_rem, nodes)) if nodes.is_empty() => Ok(content),
        Ok((_rem, mut nodes)) => {
            resolver::resolve_document(&mut nodes);
            for revert in guarded {
                if let Some(node) = guarded_node_mut(&mut nodes, &revert.path) {
                    put_back_authored(node, revert.value);
                }
            }
            FileOperations::serialize_nodes(&nodes).map_err(|e| {
                OverseerError::SerializationError(format!("Failed to serialize document: {}", e))
            })
        }
        // Refusing to write is worse than writing exactly what the caller asked for.
        Err(_) => Ok(content),
    }
}

/// Run an event against a document given as text, returning the result and its new text.
///
/// The caller used to send the document itself, which on a large one costs seconds: the IPC
/// moves a couple of MB per second and the document is the biggest thing in the system. It
/// already holds the text from the previous resolve, and the text is two orders of magnitude
/// smaller, so that is what travels now. Rust owns the document; the caller owns a view of it.
pub fn execute_event_on_text(
    content: String,
    node_path: Vec<String>,
    event_name: String,
) -> Result<ResolvedDocument> {
    let mut nodes = load_document(content)?;
    let _reporting = crate::actions::reporting_ends_here();
    crate::actions::start_reporting();
    let outcome = ActionExecutor::execute_event(&mut nodes, &node_path, &event_name);
    let report = crate::actions::take_report();
    outcome?;
    // The value stays where the action put it: this caller's view *is* the document it holds,
    // and the day it is showing has to move.
    //
    // What was made from a template the press changed is made again, from the text - see
    // `read_again_from_its_text`.
    if report.is_some_and(|changed| resolver::lands_in_what_copies_are_made_from(&nodes, &changed)) {
        let (text, nodes) = as_its_text_reads(&nodes)?;
        return Ok(ResolvedDocument { nodes, text });
    }
    with_text(nodes)
}



fn with_text(nodes: Vec<OverseerNode>) -> Result<ResolvedDocument> {
    let text = FileOperations::serialize_nodes(&nodes).map_err(|e| {
        OverseerError::SerializationError(format!("Failed to serialize resolved document: {}", e))
    })?;
    // This pairing is what the caller now holds, and the baseline the next change
    // will be described against.
    remember(&text, &nodes, None);
    Ok(ResolvedDocument { nodes, text })
}

/// A resolved document together with its serialized text.
///
/// The caller needs both: the nodes to render, and the text to send back as the basis for the
/// next edit. Returning the text here is what lets the caller stop uploading the document -
/// serializing it costs about 25 ms on the machine that already holds it, against seconds to
/// move it across the IPC boundary.
#[derive(serde::Serialize)]
pub struct ResolvedDocument {
    pub nodes: Vec<OverseerNode>,
    pub text: String,
}

pub fn resolve_selective_with_text(
    content: String,
    changed_fields: Vec<String>,
    changed_field_values: Option<std::collections::HashMap<String, OverseerValue>>,
) -> Result<ResolvedDocument> {
    with_text(resolve_selective(content, changed_fields, changed_field_values)?)
}

pub fn resolve_selective(
    content: String,
    changed_fields: Vec<String>,
    changed_field_values: Option<std::collections::HashMap<String, OverseerValue>>,
) -> Result<Vec<OverseerNode>> {
    // TEMP DIAG: Surface raw changed_fields received from frontend (will be removed after bug fix)
    // Removed temporary verbose selective diagnostics (Raw changed_fields)
    #[cfg(feature = "debug-resolver")]
    println!(
        "🔄 Selective update called with {} changed fields: {:?}",
        changed_fields.len(),
        changed_fields
    );

    // Phase timings for one interaction, with OVERSEER_PROFILE=1.
    let profiling = resolver::profile_enabled();
    let phase = std::time::Instant::now();

    match parse_document(&content) {
        Ok((_remaining, mut nodes)) => {
            if profiling {
                eprintln!("[PHASE] parse {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
            }
            let phase = std::time::Instant::now();
            // Mounted content never round-trips through the document text, so it is absent
            // again after every re-parse. Bring it back before resolving, or formulas that
            // read through a mount would resolve to errors on every edit.
            ActionExecutor::preload_mounts(&mut nodes);
            if profiling {
                eprintln!("[PHASE] preload {:.1} ms", phase.elapsed().as_secs_f64() * 1000.0);
            }
            let phase = std::time::Instant::now();
            // If no specific fields changed, do full resolution
            if changed_fields.is_empty() {
                #[cfg(feature = "debug-resolver")]
                println!("📋 No specific fields changed, performing full resolution");
                resolver::resolve_document(&mut nodes);
            } else {
                // NORMALIZATION + EXPANSION: produce a working set that includes:
                // 1) Original provided paths
                // 2) Normalized variants with empty segments removed (handles unnamed transparent wrappers)
                // 3) '/value' suffixed forms for nodes that own a value parameter
                let mut expanded_changed: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                for raw in &changed_fields {
                    expanded_changed.insert(raw.clone());
                    // Normalized variant (strip empty segments)
                    let norm: String = raw
                        .split('/')
                        .filter(|seg| !seg.is_empty())
                        .collect::<Vec<_>>()
                        .join("/");
                    if !norm.is_empty() {
                        expanded_changed.insert(norm.clone());
                    }
                }
                // Removed temporary verbose selective diagnostics (post-normalization)
                // Add /value expansion for any path (raw or normalized) that points to a node with a value param
                let snapshot_paths: Vec<String> = expanded_changed.clone().into_iter().collect();
                for p in snapshot_paths {
                    if p.ends_with("/value") {
                        continue;
                    }
                    let parts: Vec<&str> = p.split('/').filter(|seg| !seg.is_empty()).collect();
                    if parts.is_empty() {
                        continue;
                    }
                    // First attempt strict lookup; if it fails, try transparency-aware fuzzy lookup so that
                    // UI paths that intentionally skip unnamed transparent wrappers (to keep paths stable)
                    // still resolve to the underlying node for /value expansion and dependency cascade.
                    let strict = find_node_by_path(&nodes, &parts);
                    let fuzzy = if strict.is_none() {
                        find_node_by_path_transparent(&nodes, &parts)
                    } else {
                        None
                    };
                    let mut candidate = strict.or(fuzzy);
                    // Heuristic: if still none, try interpreting the last segment as a descendant of any
                    // node matched by all but the final segment (handling a skipped unnamed wrapper layer).
                    if candidate.is_none() && parts.len() > 1 {
                        let parent_parts = &parts[..parts.len() - 1];
                        let leaf = parts[parts.len() - 1];
                        if let Some(parent) = find_node_by_path_transparent(&nodes, parent_parts) {
                            for ch in &parent.children {
                                if ch.name == leaf {
                                    candidate = Some(ch);
                                    break;
                                }
                            }
                        }
                    }
                    // Template-based fallback: path points into a list item whose template has not yet been hydrated.
                    // Example: main/L/T__1/A where A is provided by template T (entry=<T>) but list item is empty pre-resolution.
                    if candidate.is_none() && parts.len() >= 4 {
                        // heuristic minimal length containing .../List/Item/Field
                        let field_name = parts[parts.len() - 1];
                        let item_seg = parts[parts.len() - 2];
                        let list_seg = parts[parts.len() - 3];
                        // Only proceed if segment looks like template instance (Name__N)
                        if item_seg.contains("__") {
                            let base_template_name = item_seg.split("__").next().unwrap_or("");
                            // Locate list node (may be nested anywhere under earlier path segments)
                            // We attempt to find list node by traversing parts up to list_seg.
                            // If found, inspect its entry template.
                            // naive DFS to find list node with matching name
                            fn dfs_find<'n>(
                                roots: &'n [OverseerNode],
                                name: &str,
                            ) -> Option<&'n OverseerNode> {
                                for n in roots {
                                    if n.name == name {
                                        return Some(n);
                                    }
                                    if let Some(found) = dfs_find(&n.children, name) {
                                        return Some(found);
                                    }
                                }
                                None
                            }
                            if let Some(list_node) = dfs_find(&nodes, list_seg) {
                                // Determine template name from list parameters.entry if base_template_name mismatch
                                let mut entry_template_name: Option<String> = None;
                                if let Some(entry_val) = list_node.parameters.get("entry") {
                                    match entry_val {
                                        OverseerValue::Template(s) => {
                                            entry_template_name = Some(s.clone())
                                        }
                                        OverseerValue::String(s) => {
                                            entry_template_name = Some(s.clone())
                                        }
                                        _ => {}
                                    }
                                }
                                if entry_template_name.is_none() && !base_template_name.is_empty() {
                                    entry_template_name = Some(base_template_name.to_string());
                                }
                                if let Some(tname) = entry_template_name {
                                    // DFS locate template definition anywhere in document
                                    fn dfs_template<'a>(
                                        roots: &'a [OverseerNode],
                                        name: &str,
                                    ) -> Option<&'a OverseerNode>
                                    {
                                        for n in roots {
                                            if n.name == name {
                                                return Some(n);
                                            }
                                            if let Some(found) = dfs_template(&n.children, name) {
                                                return Some(found);
                                            }
                                        }
                                        None
                                    }
                                    if let Some(template_node) = dfs_template(&nodes, &tname) {
                                        // Search inside template for field_name through transparent or unnamed wrappers
                                        fn dfs_field<'a>(
                                            node: &'a OverseerNode,
                                            target: &str,
                                        ) -> Option<&'a OverseerNode>
                                        {
                                            if node.name == target {
                                                return Some(node);
                                            }
                                            for ch in &node.children {
                                                // Allow traversal through all nodes; pruning only after match attempt
                                                if let Some(found) = dfs_field(ch, target) {
                                                    return Some(found);
                                                }
                                            }
                                            None
                                        }
                                        if let Some(field_node) =
                                            dfs_field(template_node, field_name)
                                        {
                                            if field_node.parameters.contains_key("value") {
                                                // We know hydration will create this node with a value param—permit /value expansion.
                                                expanded_changed.insert(format!("{}/value", p));
                                                continue; // done with this path
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(node) = candidate {
                        if node.parameters.contains_key("value") {
                            expanded_changed.insert(format!("{}/value", p));
                        }
                    }
                }
                // Removed temporary verbose selective diagnostics (after /value expansion)
                let changed_fields: Vec<String> = expanded_changed.into_iter().collect();
                #[cfg(feature = "debug-resolver")]
                println!(
                    "🧭 Normalized+expanded changed fields: {:?}",
                    changed_fields
                );
                // Ensure templates/inheritance are materialized before dependency-based selective updates.
                // Also preserve user changes before resolution clobbers them.
                let mut preserved_values = std::collections::HashMap::new();
                for changed_field in &changed_fields {
                    if let Some(value) = get_field_value_by_path(&nodes, changed_field) {
                        preserved_values.insert(changed_field.clone(), value.clone());
                        #[cfg(feature = "debug-resolver")]
                        println!(
                            "💾 Preserving field '{}' with value: {:?}",
                            changed_field, value
                        );
                    }
                }

                // Hydrate template instances and inheritance so dependent fields exist under
                // list items. Only the tree's shape is needed here: the edited values are
                // written immediately below and everything derived from them is computed by
                // the resolve that follows, so evaluating formulas and rebuilding chart
                // series at this point is work that is about to be thrown away.
                resolver::resolve_structure(&mut nodes);

                // Restore preserved values (user edits) obtained from pre-resolve tree (when present)
                for (field_path, value) in preserved_values.into_iter() {
                    if let Err(_e) = set_field_value_by_path(&mut nodes, &field_path, value) {
                        #[cfg(feature = "debug-resolver")]
                        println!("⚠️  Failed to restore field '{}'", field_path);
                    } else {
                        #[cfg(feature = "debug-resolver")]
                        println!("✅ Restored field '{}'", field_path);
                    }
                }

                // Additionally, apply explicit changed field values provided by the frontend.
                // This covers edits to fields inherited from templates (which may not exist pre-resolve),
                // ensuring recomputation uses the latest user input values.
                if let Some(map) = changed_field_values {
                    for (field_path, value) in map.into_iter() {
                        if let Err(_e) =
                            set_field_value_by_path(&mut nodes, &field_path, value.clone())
                        {
                            #[cfg(feature = "debug-resolver")]
                            println!(
                                "⚠️  Failed to apply changed field value for '{}'",
                                field_path
                            );
                        } else {
                            #[cfg(feature = "debug-resolver")]
                            println!("✅ Applied changed field value for '{}'", field_path);
                        }
                    }
                }

                // Recompute what the edit can reach, and nothing else.
                //
                // Dependency-directed updates ran here once and were taken out because they
                // missed cascades through unnamed transparent wrappers - a field inside an
                // unnamed div answers to the div's parent, so a read recorded a path to a node
                // that is not where the resolver keeps it. That is fixed, and there is now a test
                // that would have caught it: `the_cascade_covers_the_change` edits fields in the
                // real documents, resolves everything the slow way, and insists that every value
                // which moved was named by the graph first.
                //
                // Without a graph for this exact text - a document opened elsewhere, or one whose
                // text has moved on - everything is resolved, which is what happened before and
                // is never wrong.
                let ready = crate::document_cache::with_graph(&content, |graph| {
                    graph.nodes_to_work_out_again(&changed_fields)
                })
                .zip(baseline_copy(&content))
                .filter(|(to_redo, _)| !to_redo.is_empty());

                match ready {
                    // Everything that was worked out last time, plus whatever this edit reaches.
                    Some((to_redo, previous))
                        if carry_over_computed(
                            &mut nodes,
                            &previous,
                            &changed_fields.iter().cloned().collect(),
                            &mut Vec::new(),
                        ) =>
                    {
                        let targets: std::collections::HashSet<String> =
                            to_redo.into_iter().collect();
                        // Recorded again, so whatever was worked out says what it read this time -
                        // an edit that sends a lookup somewhere else leaves the graph describing
                        // where it goes now.
                        let ((), reads) = crate::dependencies::recorded(|| {
                            resolver::following_calendars_by(readers_held_for(&content), || {
                                resolver::resolve_specific_fields(&mut nodes, &targets)
                            })
                        });
                        crate::document_cache::add_to_graph(&content, reads);
                    }
                    _ => resolver::resolve_values(&mut nodes),
                }
            }
            if profiling {
                eprintln!(
                    "[PHASE] resolve {:.1} ms",
                    phase.elapsed().as_secs_f64() * 1000.0
                );
            }
            #[cfg(feature = "debug-resolver")]
            println!("✅ Selective update completed");
            Ok(nodes)
        }
        Err(e) => {
            #[cfg(feature = "debug-resolver")]
            println!("❌ Parse error in selective update: {}", e);
            Err(OverseerError::ParseError(format!("Parse error: {}", e)))
        }
    }
}


/// Why an icon a document named was not handed out.
#[derive(Debug, PartialEq)]
pub enum IconRefused {
    /// The name is not one that is looked up, whatever is on disk.
    NotAName(String),
    /// Nothing that may be handed out is there.
    Missing(String),
}

/// The most an icon may weigh. An icon is a few kilobytes; a file many times that is not one,
/// and is refused rather than drawn in a box an em wide.
pub const ICON_MOST_BYTES: u64 = 256 * 1024;

/// The text of an SVG icon a document names by a path relative to its own folder, as in
/// `<icon=icons/carrot.svg>`.
///
/// The path comes from the document and, on the server, through the network, so it is checked
/// the way the server checks a document's name: only plain names, no `..`, no root or drive,
/// and nothing but `.svg`. The file found is then confirmed to sit under the document's folder,
/// which is what catches a link pointing elsewhere. Both doors call this, so the desktop app
/// and the server cannot disagree about what a document may reach.
pub fn icon_beside(document: &std::path::Path, icon: &str) -> std::result::Result<String, IconRefused> {
    let found = file_beside(document, icon, &["svg"], ICON_MOST_BYTES, "an icon")?;
    std::fs::read_to_string(&found).map_err(|_| IconRefused::Missing(format!("no icon '{}'", icon)))
}

/// The most a document's own image may weigh. A photo or a screenshot is well under it; the
/// whole of it travels to the page in one answer, as base64.
pub const IMAGE_MOST_BYTES: u64 = 8 * 1024 * 1024;

/// The raster images a document may show, by extension, and the type each is served as.
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
];

/// A raster image a document names by a path relative to its own folder, as in
/// `image plate = "images/plate.jpg"` or `![plate](images/plate.jpg)`: its type and its bytes in
/// base64, which is how both doors can hand it to the page - the desktop app has no address to
/// serve it from, and the server's token is a cookie an `<img>` would carry to any route.
/// Checked exactly as an icon is, with the raster extensions in place of `.svg`.
pub fn image_beside(document: &std::path::Path, image: &str) -> std::result::Result<serde_json::Value, IconRefused> {
    media_beside(document, image, IMAGE_TYPES, IMAGE_MOST_BYTES, "an image")
}

/// The most a document's own sound may weigh: a voice note is far under it, and so is a song of a
/// few minutes at a high rate. Handed to the page whole, as an image is.
pub const AUDIO_MOST_BYTES: u64 = 16 * 1024 * 1024;

/// The sounds a document may play, by extension, and the type each is served as. What a browser
/// records - Opus in WebM or Ogg, AAC in MP4 - is among them, so a recording can be kept.
const AUDIO_TYPES: &[(&str, &str)] = &[
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("opus", "audio/opus"),
    ("webm", "audio/webm"),
    ("wav", "audio/wav"),
    ("flac", "audio/flac"),
];

/// A sound a document names by a path relative to its own folder, as in
/// `audio memo = "sounds/memo.webm"` or `![memo](sounds/memo.webm)`: its type and its bytes in
/// base64, handed out and checked exactly as an image is.
pub fn audio_beside(document: &std::path::Path, audio: &str) -> std::result::Result<serde_json::Value, IconRefused> {
    media_beside(document, audio, AUDIO_TYPES, AUDIO_MOST_BYTES, "a sound")
}

/// A file of one of `types` beside the document, as its type and its bytes in base64.
fn media_beside(
    document: &std::path::Path,
    name: &str,
    types: &[(&str, &str)],
    most: u64,
    what: &str,
) -> std::result::Result<serde_json::Value, IconRefused> {
    use base64::Engine as _;
    let extensions: Vec<&str> = types.iter().map(|(e, _)| *e).collect();
    let found = file_beside(document, name, &extensions, most, what)?;
    let extension = found.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let mime = types.iter().find(|(e, _)| *e == extension).map(|(_, m)| *m).unwrap_or_default();
    let bare = what.strip_prefix("an ").or_else(|| what.strip_prefix("a ")).unwrap_or(what);
    let bytes = std::fs::read(&found).map_err(|_| IconRefused::Missing(format!("no {} '{}'", bare, name)))?;
    Ok(serde_json::json!({
        "mime": mime,
        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// The most a theme's font may weigh: a family in one file, even one that covers many scripts,
/// is well under it.
pub const FONT_MOST_BYTES: u64 = 8 * 1024 * 1024;

/// The font files a theme may load, by extension, and the type each is served as.
const FONT_TYPES: &[(&str, &str)] = &[
    ("woff2", "font/woff2"),
    ("woff", "font/woff"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
];

/// A font a theme names in its `fonts` key, by a path relative to the folders themes are kept
/// in (`environment::theme_folders`), as in `- plex_sans = "fonts/plex-sans.woff2"`: its type
/// and its bytes in base64, as an image is handed out. The first folder that holds it wins, as
/// a theme of the same name does. The page has no record of which file a key of the theme it
/// draws came from, so the path means the same wherever the key is written - for a theme's own
/// file, which sits in one of those folders, it is a path beside it. Checked as an image is.
pub fn font_in_themes(font: &str) -> std::result::Result<serde_json::Value, IconRefused> {
    use base64::Engine as _;
    let extensions: Vec<&str> = FONT_TYPES.iter().map(|(e, _)| *e).collect();
    let mut refused = IconRefused::Missing(format!("no font '{}'", font));
    let mut found = None;
    for folder in crate::environment::theme_folders() {
        match file_in(&folder, font, &extensions, FONT_MOST_BYTES, "a font") {
            Ok(file) => {
                found = Some(file);
                break;
            }
            // A path that is not one is refused whatever folder it is looked for in.
            Err(IconRefused::NotAName(m)) => return Err(IconRefused::NotAName(m)),
            Err(missing) => refused = missing,
        }
    }
    let found = found.ok_or(refused)?;
    let extension = found.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let mime = FONT_TYPES.iter().find(|(e, _)| *e == extension).map(|(_, m)| *m).unwrap_or_default();
    let bytes = std::fs::read(&found).map_err(|_| IconRefused::Missing(format!("no font '{}'", font)))?;
    Ok(serde_json::json!({
        "mime": mime,
        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// Keeps an image pasted into the document's text beside it, under `images/<document name>/`,
/// and answers with the path the text refers to it by, relative to the document.
///
/// The name is picked here, from the time, never by the caller, so nothing a request says can
/// place a file anywhere else. A name already taken gets `-2`, `-3`, ...; the file is created
/// only if it is not there, so two pastes in the same second cannot overwrite each other. The
/// type and the size are those `image_beside` hands out, so whatever is saved can be shown.
pub fn save_image_beside(
    document: &std::path::Path,
    mime: &str,
    data: &str,
) -> std::result::Result<String, IconRefused> {
    save_media_beside(document, mime, data, IMAGE_TYPES, IMAGE_MOST_BYTES, "images", "image")
}

/// Keeps a sound dropped into the document's text, or recorded in its editor, beside it under
/// `sounds/<document name>/`, as `save_image_beside` keeps a picture. The type may carry
/// parameters, as a recorder's `audio/webm;codecs=opus` does; the extension is the type's alone.
pub fn save_audio_beside(
    document: &std::path::Path,
    mime: &str,
    data: &str,
) -> std::result::Result<String, IconRefused> {
    save_media_beside(document, mime, data, AUDIO_TYPES, AUDIO_MOST_BYTES, "sounds", "sound")
}

/// A size in megabytes, to one decimal, for a sentence a person reads.
fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

/// A file of one of `types` kept under `<folder>/<document name>/`, named from the time.
fn save_media_beside(
    document: &std::path::Path,
    mime: &str,
    data: &str,
    types: &[(&str, &str)],
    most: u64,
    folder_name: &str,
    what: &str,
) -> std::result::Result<String, IconRefused> {
    use base64::Engine as _;
    use std::io::Write as _;
    let bare_mime = mime.split(';').next().unwrap_or_default().trim();
    let extension = types
        .iter()
        .find(|(_, m)| m.eq_ignore_ascii_case(bare_mime))
        .map(|(e, _)| *e)
        .ok_or_else(|| IconRefused::NotAName(format!("'{}' is not {} type that is kept", mime, if what == "image" { "an image" } else { "a sound" })))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| IconRefused::NotAName(format!("the {} is not valid base64", what)))?;
    if bytes.is_empty() {
        return Err(IconRefused::NotAName(format!("the {} is empty", what)));
    }
    if bytes.len() as u64 > most {
        return Err(IconRefused::NotAName(format!(
            "the {} is too large to be kept: {} MB, and at most {} MB is",
            what,
            megabytes(bytes.len() as u64),
            megabytes(most)
        )));
    }
    let nowhere = || IconRefused::Missing(format!("no document to keep the {} beside", what));
    let stem = document.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).ok_or_else(nowhere)?;
    let folder = document.parent().ok_or_else(nowhere)?.join(folder_name).join(stem);
    std::fs::create_dir_all(&folder)
        .map_err(|e| IconRefused::Missing(format!("cannot make the {} folder: {:?}", folder_name, e.kind())))?;
    let at = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    for n in 1u32.. {
        let name = if n == 1 { format!("{}.{}", at, extension) } else { format!("{}-{}.{}", at, n, extension) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name)) {
            Ok(mut file) => {
                file.write_all(&bytes)
                    .map_err(|e| IconRefused::Missing(format!("cannot write the {}: {:?}", what, e.kind())))?;
                return Ok(format!("{}/{}/{}", folder_name, stem, name));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(IconRefused::Missing(format!("cannot write the {}: {:?}", what, e.kind()))),
        }
    }
    unreachable!("a free name is always found")
}

/// A file a document names beside it, under its own folder and nowhere else, with one of the
/// extensions given and no larger than `most` bytes. The path comes from the document and, on
/// the server, through the network, so it is checked the way the server checks a document's
/// name before anything is read: only plain names, no `..`, no root or drive. The file found is
/// then confirmed to sit under the document's folder, which is what catches a link pointing
/// elsewhere.
fn file_beside(
    document: &std::path::Path,
    name: &str,
    extensions: &[&str],
    most: u64,
    what: &str,
) -> std::result::Result<std::path::PathBuf, IconRefused> {
    let missing = || IconRefused::Missing(format!("no {} '{}'", what.strip_prefix("an ").or_else(|| what.strip_prefix("a ")).unwrap_or(what), name));
    let folder = document.parent().ok_or_else(missing)?;
    file_in(folder, name, extensions, most, what)
}

/// The most a file kept beside a document may weigh: the same as an image, since a project's tools
/// are not only scripts - a reference screenshot a probe compares against is 2.6 MB. Still fetched
/// whole in one answer.
pub const FILE_MOST_BYTES: u64 = IMAGE_MOST_BYTES;

/// The folder a document's plain files are kept in: `tools/<document name>/` beside it, as its
/// pasted images are kept under `images/<document name>/`.
fn kept_folder(document: &std::path::Path) -> std::result::Result<std::path::PathBuf, IconRefused> {
    let none = || IconRefused::Missing("no document to keep files beside".into());
    let stem = document.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).ok_or_else(none)?;
    Ok(document.parent().ok_or_else(none)?.join("tools").join(stem))
}

/// Only a path of plain names, relative, as `file_in` takes it - checked before anything is
/// looked up or made on disk. A colon is refused anywhere, on every system: `C:/x` is a drive on
/// Windows but a folder named `C:` elsewhere, and `x:stream` is a hidden stream of `x` on NTFS,
/// so a path that holds one would mean different files on different hosts.
fn plain_relative(name: &str) -> std::result::Result<&std::path::Path, IconRefused> {
    use std::path::{Component, Path};
    let relative = Path::new(name);
    if name.is_empty() || relative.is_absolute() || name.contains(':') {
        return Err(IconRefused::NotAName(format!("'{}' is not a relative path", name)));
    }
    if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(IconRefused::NotAName(format!("'{}' contains a path component that is not a name", name)));
    }
    Ok(relative)
}

/// A file kept beside a document by `keep_file`, by its path inside the document's folder of
/// files: any extension, checked otherwise as `file_beside` checks what a document names.
pub fn kept_file(document: &std::path::Path, path: &str) -> std::result::Result<std::path::PathBuf, IconRefused> {
    plain_relative(path)?;
    file_in(&kept_folder(document)?, path, &[], FILE_MOST_BYTES, "a file")
}

/// Keeps these bytes beside a document, at the path the caller names inside its folder of files,
/// in place of what was there. Unlike an image, the caller picks the name - a project's tools are
/// fetched by the paths its definition lists - so every folder on the way is confirmed to sit
/// under that folder once links are followed, before anything is made in it. The bytes go to a
/// file of their own first and are renamed into place, so a reader never sees half of them.
pub fn keep_file(document: &std::path::Path, path: &str, bytes: &[u8]) -> std::result::Result<(), IconRefused> {
    use std::io::Write as _;
    let relative = plain_relative(path)?;
    if bytes.len() as u64 > FILE_MOST_BYTES {
        return Err(IconRefused::NotAName(format!("'{}' is too large to be kept", path)));
    }
    let cannot = |e: std::io::Error| IconRefused::Missing(format!("cannot keep '{}': {:?}", path, e.kind()));
    let folder = kept_folder(document)?;
    let beside = document
        .parent()
        .ok_or_else(|| IconRefused::Missing("no document to keep files beside".into()))?
        .canonicalize()
        .map_err(cannot)?;
    std::fs::create_dir_all(&folder).map_err(cannot)?;
    let folder = folder.canonicalize().map_err(cannot)?;
    let outside = || IconRefused::NotAName(format!("'{}' leads outside the document's files", path));
    if !folder.starts_with(&beside) {
        return Err(outside());
    }
    let mut at = folder.clone();
    if let Some(parent) = relative.parent() {
        for part in parent.components() {
            at.push(part);
            if !at.exists() {
                std::fs::create_dir(&at).map_err(cannot)?;
            }
            at = at.canonicalize().map_err(cannot)?;
            if !at.starts_with(&folder) || !at.is_dir() {
                return Err(outside());
            }
        }
    }
    let name = relative.file_name().ok_or_else(outside)?;
    let target = at.join(name);
    if target.is_dir() {
        return Err(IconRefused::NotAName(format!("'{}' is a folder", path)));
    }
    let temporary = at.join(format!(".{}.keeping", name.to_string_lossy()));
    let written = std::fs::File::create(&temporary).and_then(|mut file| file.write_all(bytes));
    if let Err(e) = written.and_then(|_| std::fs::rename(&temporary, &target)) {
        let _ = std::fs::remove_file(&temporary);
        return Err(cannot(e));
    }
    Ok(())
}

/// Removes a file kept beside a document, found as `kept_file` finds it, whatever its size.
pub fn drop_file(document: &std::path::Path, path: &str) -> std::result::Result<(), IconRefused> {
    plain_relative(path)?;
    let found = file_in(&kept_folder(document)?, path, &[], u64::MAX, "a file")?;
    std::fs::remove_file(&found)
        .map_err(|e| IconRefused::Missing(format!("cannot remove '{}': {:?}", path, e.kind())))
}

/// A file named by a path relative to this folder, checked as `file_beside` says: plain names
/// only, one of these extensions (any, when none are given), under the folder once links are
/// followed, and no heavier than `most`.
fn file_in(
    folder: &std::path::Path,
    name: &str,
    extensions: &[&str],
    most: u64,
    what: &str,
) -> std::result::Result<std::path::PathBuf, IconRefused> {
    let relative = plain_relative(name)?;
    let extension = relative.extension().and_then(|e| e.to_str()).unwrap_or_default();
    if !extensions.is_empty() && !extensions.iter().any(|e| e.eq_ignore_ascii_case(extension)) {
        return Err(IconRefused::NotAName(format!("'{}' is not {} file", name, what)));
    }
    let kind = what.strip_prefix("an ").or_else(|| what.strip_prefix("a ")).unwrap_or(what);
    let missing = || IconRefused::Missing(format!("no {} '{}'", kind, name));
    let folder = folder.canonicalize().map_err(|_| missing())?;
    let found = crate::writelock::real_path(&folder.join(relative)).map_err(|_| missing())?;
    if !found.starts_with(&folder) || !found.is_file() {
        return Err(missing());
    }
    let size = std::fs::metadata(&found).map_err(|_| missing())?.len();
    if size > most {
        return Err(IconRefused::NotAName(format!("'{}' is too large to be {}", name, what)));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The change is worked out from the text read when it began. A sync writing the file before
    /// it was done had its write put back to what it was, and the press answered success.
    #[test]
    fn a_change_made_outside_while_one_is_worked_out_is_not_written_over() {
        let file = std::env::temp_dir().join(format!("overseer_outside_{}.os", std::process::id()));
        std::fs::write(&file, "int hits = 0\nint pulled = 0\n").unwrap();
        let press = |outside: Option<&str>| {
            change_or_look(&file.to_string_lossy(), "d.os", "page", true, |nodes| {
                if let Some(outside) = outside {
                    std::fs::write(&file, outside).unwrap();
                }
                crate::actions::ActionExecutor::assign_value(nodes, "hits", OverseerValue::Integer(1))
            })
        };
        let pulled = "int hits = 0\nint pulled = 1\n";
        let refused = press(Some(pulled));
        assert!(matches!(&refused, Err(OverseerError::Refused(why)) if why.contains("outside Overseer")));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), pulled);

        press(None).expect("the same press, tried again");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "int hits = 1\nint pulled = 1\n");
        let _ = std::fs::remove_file(&file);
    }
}
