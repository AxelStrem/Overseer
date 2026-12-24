//! Which slice of a list is in view: list windows, the names of the entries, how much of a list
//! kept in parts is read, and what a viewer asked to see beyond the window.

use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
use crate::types::{OverseerNode, OverseerValue};
use super::{
    hold_numbers_as_declared, GIVEN_ENTRY, LEFT_OUT, NOT_WORKED_OUT, OUT_OF_VIEW, READS_NOTED,
    READ_WHOLE,
};
use super::calendar::drawn_by_style;
use super::passes::collect_paths_below;
use super::profile::profile_enabled;
use super::reach::{is_held, not_reaching, note_reads_of, COLLECTING, REACHED, REACHING};
use super::room;
use super::templates::{brought_in_by, resolve_node_templates, BROUGHT_IN, INSTANTIATING, MAKING_ENTRIES, WALKED};

/// Whether an entry is one its list's template gave - see `GIVEN_ENTRY`.
pub fn is_a_given_entry(entry: &OverseerNode) -> bool {
    matches!(entry.parameters.get(GIVEN_ENTRY), Some(OverseerValue::Boolean(true)))
}

/// How many of a list's entries the template gave. They stand first, and nothing goes above them.
pub fn given_entries(list: &OverseerNode) -> usize {
    list.children.iter().take_while(|entry| is_a_given_entry(entry)).count()
}

/// Decide what each windowed list is showing, before anything is instantiated or evaluated.
///
/// A history grows without end and is read three days at a time. Everything below it - a template
/// instance per entry, a formula per field of it, a graph node per formula - is paid for whether or
/// not anyone looks. On the food tracker, forty of the forty-three days are never on screen.
///
/// This runs *before* template resolution rather than before formula evaluation, which is the whole
/// point. Measured: a resolved `tracker_v2.os` holds 235,379 parameters against 53,791 parsed, and
/// only 28,032 of the difference are worked-out values - the rest is a template copied onto every
/// entry. Skipping evaluation alone would have saved the time and almost none of the memory.
///
/// Which entries are in view is decided the way the reader sees them: the first `window` in display
/// order, which is `sort-by` if the list has one and the order they are written in if it does not.
/// So a log meant to be read newest-first needs the sort it already wants - see `History` in the
/// food tracker - and one without a sort shows the first few as authored.
pub(super) fn apply_list_windows(nodes: &mut [OverseerNode]) {
    WINDOWED.with(|w| w.borrow_mut().clear());
    NAMED_BY_FORMULAS.with(|n| n.borrow_mut().clear());
    let snapshot = nodes.to_vec();
    fn walk(
        nodes: &mut [OverseerNode],
        root: &[OverseerNode],
        trail: &mut Vec<String>,
        level: &mut crate::addressing::Level,
    ) {
        for node in nodes.iter_mut() {
            // A wrapper is no step of the path the entries' sort is worked out against.
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                trail.push(level.segment(&node.name));
            }
            if node.node_type == "list" && window_of(node).is_some() {
                window_the_list(node, root, trail);
            }
            if wrapper {
                walk(&mut node.children, root, trail, level);
            } else {
                walk(&mut node.children, root, trail, &mut crate::addressing::Level::default());
                trail.pop();
            }
        }
    }
    walk(nodes, &snapshot, &mut Vec::new(), &mut crate::addressing::Level::default());
}

// The lists this working out has decided the windows of, by address, and which list names a
// formula of the document reads - see `window_the_list` and `parts_wanted`. Both are begun again
// with each working out, in `apply_list_windows`.
thread_local! {
    pub(super) static WINDOWED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
    static NAMED_BY_FORMULAS: std::cell::RefCell<std::collections::HashMap<String, Option<String>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Decide what a windowed list shows: bring in as much of its parts as that needs, if it keeps
/// its entries in parts, then mark everything past the window.
///
/// Once for a list in a working out. A list the document writes is windowed before any template
/// is copied, by `apply_list_windows`; one a template gives - a project's `History`, from the
/// project template - only exists once its template has been copied, and is windowed then, in
/// `resolve_node_templates`, still before any of its entries is made.
pub(super) fn window_the_list(node: &mut OverseerNode, root: &[OverseerNode], trail: &[String]) {
    let Some(window) = window_of(node) else { return };
    let address = trail.join("/");
    // One window more for each time this reader asked - see `reading_more`.
    let asked = asked_for_more(&address);
    let wanted = window.saturating_mul(1 + asked);
    let revealed = revealed_in(&address);
    // A list with parts read whole has every entry worked out, though it draws its window: what
    // reads it whole reaches every entry, and finding that out by working the document out would
    // work it out twice.
    let mut work_out_all = false;
    if crate::parts::key_of(node).is_some() {
        let mut named = None;
        let reading = parts_wanted(node, &address, wanted, root, &mut named);
        work_out_all = reading.is_none();
        crate::parts::bring_in(node, &address, reading, &revealed);
        match named {
            Some(what) => {
                node.parameters.insert(READ_WHOLE.to_string(), OverseerValue::String(format!("read whole, since {} names it", what)));
            }
            None => {
                node.parameters.remove(READ_WHOLE);
            }
        }
    }
    name_the_entries(node);
    narrow(node, wanted, &revealed, root, trail, work_out_all);
    WINDOWED.with(|w| w.borrow_mut().insert(address));
}

/// What reaches past the parts a list has read names the list as this - see `note_missed_under`.
pub const WHOLE: &str = "*";

/// How many entries a windowed list with parts has to read for what is wanted of it: its window,
/// or every one of them - `None` - when something reads it whole.
///
/// Read whole when a formula anywhere in the document, or in what its templates bring, names the
/// list - a `find` in it, a link into it - since what one reads cannot be known before it
/// is worked out, and a list read short would answer it wrong. Not for a chain the summaries of
/// its parts answer, a total or a count over it, nor `fresh_key` - see `partsums` - nor a
/// vocabulary made of it, given the entries it does not hold by `name_unread_entries`. Named by its
/// name as a step of a path: a false likeness costs only reading it whole, which is what a list
/// without a window does. What named it is said in `named_by`. Also when this interaction is about something in the list - a write to an old
/// entry, or a read of the list, which keeps `<list>/*` in view - or a working out before this one
/// reached past what it held, which a formula that names it some other way, or an action, can. An
/// append is about the list and nothing in it, and reads no more than the window.
fn parts_wanted(
    list: &OverseerNode,
    address: &str,
    wanted: usize,
    root: &[OverseerNode],
    named_by: &mut Option<String>,
) -> Option<usize> {
    if is_held(address, WHOLE) {
        return None;
    }
    let within = format!("{}/", address);
    if WANTED.with(|w| w.borrow().iter().any(|a| a.starts_with(&within))) {
        return None;
    }
    let named = NAMED_BY_FORMULAS.with(|n| n.borrow().get(list.name.as_str()).cloned());
    let named = named.unwrap_or_else(|| {
        let mut seen = std::collections::HashSet::new();
        let mut vocabulary = None;
        let named = names_the_list(root, &list.name, &mut seen, &mut vocabulary);
        // A vocabulary is given the entries of the parts not read from their summaries - see
        // `name_unread_entries` - unless they cannot give what its chips are drawn from.
        let named = named.or_else(|| vocabulary.filter(|_| !summaries_name_its_entries(list, root)));
        NAMED_BY_FORMULAS.with(|n| n.borrow_mut().insert(list.name.to_string(), named.clone()));
        named
    });
    if let Some(what) = named {
        if profile_enabled() {
            eprintln!("[PARTS] {} read whole: {} names it", address, what);
        }
        *named_by = Some(what);
        return None;
    }
    Some(wanted)
}

/// What among these nodes, or in the templates of other files they are made from, names a list by
/// its name other than as summaries of its parts answer - see `parts_wanted`. What actions say is
/// left out: an action is run when it is pressed,
/// and reaching past what a list holds then works the press out again with the list read whole -
/// see `note_missed_under`.
///
/// A vocabulary naming it - a `vocabulary` parameter, or a `context vocabulary` - is said in
/// `vocabulary` rather than as what names it: its chips are drawn from the summaries of the parts
/// not read - see `name_unread_entries`.
fn names_the_list(
    nodes: &[OverseerNode],
    name: &str,
    seen: &mut std::collections::HashSet<String>,
    vocabulary: &mut Option<String>,
) -> Option<String> {
    let says = |text: &str| text.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|word| word == name);
    let mut bases = Vec::new();
    let mut found = None;
    fn walk<'a>(
        nodes: &'a [OverseerNode],
        name: &str,
        says: &dyn Fn(&str) -> bool,
        bases: &mut Vec<String>,
        found: &mut Option<String>,
        vocabulary: &mut Option<String>,
        // Whether these are the plots of a chart drawn over axes, whose series may be drawn from
        // summaries - see `FormulaEvaluator::plot_from_summaries`. A bar or a pie is not.
        on_axes: bool,
    ) {
        for node in nodes {
            if found.is_some() || node.node_type == "on" {
                continue;
            }
            if let Some(template) = node.template() {
                bases.push(template.to_string());
            }
            // The elements of a `context vocabulary`'s block name lists as its value does.
            if crate::contexts::is_context(node) && node.name == crate::contexts::VOCABULARY {
                for text in crate::contexts::vocabulary_texts(node) {
                    if says(text) {
                        vocabulary.get_or_insert(format!("vocabulary \"{}\"", text));
                    }
                }
            }
            // What the engine notes on a node is no formula of the document's: a list's own parts
            // folder names it.
            for (key, value) in node.parameters.iter() {
                if key.starts_with('_') {
                    continue;
                }
                // A path said as text: a vocabulary's lists, a link, what a context names. Not any
                // text at all: a comment quoting a path names nothing.
                let a_path = matches!(key.as_str(), "vocabulary" | "link")
                    || node.node_type == "context" && key == "value";
                match value {
                    OverseerValue::Formula(text) if found.is_none() && says(text) && {
                        use crate::formula_evaluator::FormulaEvaluator;
                        if on_axes && node.node_type == "plot" && key == "source" {
                            let lambda = |key: &str| node.parameters.get(key).and_then(crate::entry_picker::lambda_of);
                            let (x, y) = (lambda("x"), lambda("y"));
                            FormulaEvaluator::plot_names_a_list_beyond_summaries(text, x.as_deref(), y.as_deref(), name)
                        } else {
                            FormulaEvaluator::names_a_list_beyond_summaries(text, name)
                        }
                    } =>
                    {
                        *found = Some(format!("$({})", text.split_whitespace().collect::<Vec<_>>().join(" ")));
                    }
                    OverseerValue::String(text) if found.is_none() && a_path && says(text) => {
                        let said = if node.node_type == "context" { node.name.as_str() } else { key.as_str() };
                        let what = format!("{} \"{}\"", said, text);
                        if said == "vocabulary" {
                            vocabulary.get_or_insert(what);
                        } else {
                            *found = Some(what);
                        }
                    }
                    OverseerValue::Template(template) => bases.push(template.clone()),
                    _ => {}
                }
            }
            let on_axes = node.node_type == "chart" && match node.parameters.get("kind") {
                None => true,
                Some(OverseerValue::String(kind)) => !matches!(kind.to_lowercase().as_str(), "bar" | "pie" | "doughnut"),
                Some(_) => false,
            };
            walk(&node.children, name, says, bases, found, vocabulary, on_axes);
        }
    }
    walk(nodes, name, &says, &mut bases, &mut found, vocabulary, false);
    if found.is_some() {
        return found;
    }
    for template in bases {
        if crate::bases::reference(&template).file.is_none() || !seen.insert(template.clone()) {
            continue;
        }
        if let Some(base) = crate::bases::find(nodes, &template) {
            if let Some(what) = names_the_list(std::slice::from_ref(&base), name, seen, vocabulary) {
                return Some(what);
            }
        }
    }
    None
}

/// Whether summaries of a list's parts can give a vocabulary what it draws a chip from: the
/// list's key as its entries write it, and each of `FormulaEvaluator::VOCABULARY_FIELDS` its
/// entries' template holds as `FormulaEvaluator::vocabulary_reading` can have it. Not when the
/// template cannot be found.
fn summaries_name_its_entries(list: &OverseerNode, root: &[OverseerNode]) -> bool {
    use crate::formula_evaluator::{FormulaEvaluator, VocabularyReading};
    let Some(OverseerValue::Template(path)) = list.parameters.get("entry") else { return false };
    let Some(template) = crate::bases::find(root, path) else { return false };
    let key = match list.parameters.get("key") {
        Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
        _ => "tag",
    };
    matches!(FormulaEvaluator::vocabulary_reading(&template, &list.name, key), Some(Some(VocabularyReading::Written)))
        && FormulaEvaluator::VOCABULARY_FIELDS
            .iter()
            .all(|field| !matches!(FormulaEvaluator::vocabulary_reading(&template, &list.name, field), Some(None)))
}

/// Note that a read or an action looked in a list for something it does not hold, while the list
/// has parts it has not read: the work is done again with the list read whole - see
/// `parts_wanted`.
pub fn note_missed_under(list: &OverseerNode) {
    if !REACHING.with(std::cell::Cell::get) || COLLECTING.with(std::cell::Cell::get) == 0 {
        return;
    }
    if let Some(address) = crate::parts::address_of_unread(list) {
        REACHED.with(|reached| {
            reached.borrow_mut().insert((address.to_string(), WHOLE.to_string()));
        });
    }
}

/// Give every entry the name it would be instantiated with, before anything is instantiated.
///
/// An unnamed entry is called `Template__N` once the template has been copied onto it, and an
/// entry left out of view never gets that far - so it kept the `-` it was written as, and
/// addressed as `-`, `-#1`, `-#2`, numbered within the out-of-view group rather than by its
/// place in the list. Two different schemes in one list, and which one an entry fell under
/// depended on the window: widening it renamed the entries that came into view, and an address
/// is meant to survive a resolve.
///
/// Doing it here rather than repairing it afterwards is what makes the names agree. Instantiation
/// only names an entry that has none, so one named here keeps that name, and the number comes
/// from the same place - its index among the list's children.
///
/// This gives an out-of-view entry a name to be reached by; what reaches it then has it worked out
/// - see `note_reached`.
fn name_the_entries(list: &mut OverseerNode) {
    let Some(OverseerValue::Template(path)) = list.parameters.get("entry") else {
        return;
    };
    let template = crate::bases::reference(path).name;
    if template.is_empty() {
        return;
    }
    // Enumerated across every child, because that is the index instantiation counts with - a
    // list holding anything besides its entries would otherwise be numbered differently here.
    for (at, child) in list.children.iter_mut().enumerate() {
        let is_entry = child.node_type == "-";
        if is_entry && (child.name.is_empty() || child.name == "-") {
            child.name = format!("{}__{}", template, at + 1).into();
        }
    }
}

/// Give every entry of every list the name a parse of the document's text would give it.
///
/// An entry is named by its place when it is made - `Task__5`, the fifth child of its list - and
/// never again. So once one is taken out, or put in anywhere but the end, the survivors in memory
/// keep names their text no longer gives them: the list runs `Task__4, Task__6`, or a day ensured
/// at the front of a history is named for the back of it. Both are self-consistent and they
/// disagree, and the text is the authority - a page, the bot, another session and a cache that
/// has let the document go all name entries from it. The press path without a file settled this
/// by parsing its text again; a change worked out from the held document settles it here, before
/// the document is worked out whole, for a fraction of that.
///
/// Only names made by place are touched - `Template__N`, an unnamed entry, a bare dash - never a
/// name the document gives an entry itself. Nor anything left as written and walked past - a day
/// out of a window, the meals of a day drawn as a square: its entries are named by their place when
/// the day is brought in and made, and nothing has read them under any name until then. Naming
/// them here said on every change of shape that a list had been renamed which the change never
/// touched, and a meal the bot logged was worked out with the whole food tracker.
///
/// Says what it renamed, as `(list, was, now)` with the list named as the dependency graph names
/// it, outer lists before the lists inside them - which is what carrying the graph through the
/// change needs, see `app_api::follow_the_shape`.
pub fn name_entries_as_parsed(nodes: &mut [OverseerNode]) -> Vec<(String, String, String)> {
    fn entries_of(node: &mut OverseerNode, trail: &[String], renamed: &mut Vec<(String, String, String)>) {
        // `entry=` on anything else - a misspelt list, one a broken line above it took the type of -
        // makes no entries, and what stands in it has the names it was written with.
        if node.kind() != "list" {
            return;
        }
        let base = match node.parameters.get("entry") {
            // Of several, `<Card, Fancy>`, an entry is named for the first.
            Some(OverseerValue::Template(path)) | Some(OverseerValue::String(path)) => {
                crate::bases::reference(path.trim().trim_start_matches('<').trim_end_matches('>')).name
            }
            _ => String::new(),
        };
        if base.is_empty() {
            return;
        }
        let placed = format!("{}__", base);
        for (at, child) in node.children.iter_mut().enumerate() {
            let by_place = child.name.is_empty()
                || child.name == "-"
                || child
                    .name
                    .strip_prefix(&placed)
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            let named = format!("{}{}", placed, at + 1);
            if by_place && child.name != named {
                let was = std::mem::replace(&mut child.name, named.as_str().into());
                renamed.push((trail.join("/"), was.into(), named));
            }
        }
    }
    // Walked as every path is built - see `addressing::Level` - with the names given here.
    fn below(
        children: &mut [OverseerNode],
        trail: &mut Vec<String>,
        level: &mut crate::addressing::Level,
        renamed: &mut Vec<(String, String, String)>,
    ) {
        for node in children.iter_mut() {
            if not_worked_out(node) {
                continue;
            }
            if crate::addressing::is_wrapper(node) {
                entries_of(node, trail, renamed);
                below(&mut node.children, trail, level, renamed);
                continue;
            }
            trail.push(level.segment(&node.name));
            entries_of(node, trail, renamed);
            below(&mut node.children, trail, &mut crate::addressing::Level::default(), renamed);
            trail.pop();
        }
    }
    let mut renamed = Vec::new();
    below(nodes, &mut Vec::new(), &mut crate::addressing::Level::default(), &mut renamed);
    renamed
}

/// Whether a list shows only some of its entries - see `apply_list_windows`.
pub fn is_windowed(node: &OverseerNode) -> bool {
    window_of(node).is_some()
}

/// The path of every node from this one down, as the resolver names them - for an entry just
/// made, which nothing has worked out and the graph has never seen.
pub fn paths_within(node: &OverseerNode, path: &str) -> std::collections::HashSet<String> {
    let mut paths = std::collections::HashSet::new();
    paths.insert(path.to_string());
    let mut prefix: Vec<String> = path.split('/').map(str::to_string).collect();
    collect_paths_below(&node.children, &mut prefix, &mut paths, &mut crate::addressing::Level::default());
    paths
}

/// How many entries a list keeps in view, if it says.
///
/// Absent or nought means all of them, so a document says nothing and behaves as it always has.
pub(super) fn window_of(node: &OverseerNode) -> Option<usize> {
    let asked = match node.parameters.get("window") {
        Some(OverseerValue::Integer(n)) if *n > 0 => *n as usize,
        Some(OverseerValue::Float(n)) if *n > 0.0 => *n as usize,
        Some(OverseerValue::String(s)) => s.trim().parse::<usize>().ok().filter(|n| *n > 0)?,
        _ => return None,
    };
    Some(asked)
}

/// Mark everything past the window, and say how many that was.
fn narrow(
    node: &mut OverseerNode,
    window: usize,
    revealed: &[String],
    root: &[OverseerNode],
    trail: &[String],
    work_out_all: bool,
) {
    // An entry as written, or as instantiated from the list's template. Only the first kind were
    // counted, which is all a document just parsed holds - and a document worked out again after a
    // change holds the second kind for every entry in view. So the entries in view were not
    // entries: an entry added never left view, the count of those left out came out short - 50 of
    // the food tracker's 53 - and an entry that should have come back into view never did.
    let template = match node.parameters.get("entry") {
        Some(OverseerValue::Template(path)) => crate::bases::reference(path.trim_matches(['<', '>'])).name,
        _ => String::new(),
    };
    let entries: Vec<usize> = node
        .children
        .iter()
        .enumerate()
        .filter(|(_, child)| {
            child.node_type == "-"
                || (!template.is_empty() && child.node_type == template)
        })
        .map(|(at, _)| at)
        .collect();
    if entries.len() <= window {
        for at in entries {
            node.children[at].parameters.remove(OUT_OF_VIEW);
            node.children[at].parameters.remove(NOT_WORKED_OUT);
            node.children[at].parameters.remove(READS_NOTED);
        }
        node.parameters.remove(LEFT_OUT);
        return;
    }

    // Display order, worked out from what the entries were written with. A sort key that needs a
    // value nothing has worked out yet cannot be answered here, and such an entry keeps its place
    // in the file rather than being guessed at.
    let sort_source = crate::spellings::param(&node.parameters, "sort-by", &["sort_by"])
        .and_then(crate::entry_picker::lambda_of)
        .map(|s| s.into_owned())
        .unwrap_or_default();
    let mut order: Vec<(usize, Option<OverseerValue>)> = Vec::with_capacity(entries.len());
    for at in &entries {
        let key = if sort_source.is_empty() {
            None
        } else {
            let child = &node.children[*at];
            let mut path = trail.to_vec();
            path.push(child.name.to_string());
            let context = EvaluationContext::new_with_current_and_parent(
                child,
                Some(&*node),
                path,
                root,
            );
            // The window's own reading of every entry, not a reach past it - see `note_reached`.
            // Run inside a press - a working out between its actions, or `window_again` - it
            // counted as one, and the press was run again with every entry its sort read held.
            not_reaching(|| FormulaEvaluator::evaluate_lambda_on_item(&sort_source, &context, child).ok())
        };
        order.push((*at, key));
    }
    // Anything the sort could not answer sinks below everything it could, so a half-written entry
    // does not take a place in view from one that says where it belongs.
    order.sort_by(|a, b| match (&a.1, &b.1) {
        (Some(x), Some(y)) => FormulaEvaluator::compare_for_sort(x, y).then(a.0.cmp(&b.0)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.0.cmp(&b.0),
    });

    // How each entry would be addressed, worked out before anything is marked. At this point a
    // keyed list reads its keys from what the entries were written with, which is exactly what an
    // address naming one of them was written against.
    let segments = crate::addressing::child_segments(node);
    let addressable: Vec<String> = crate::addressing::effective_children(node)
        .into_iter()
        .zip(segments)
        .map(|((index_path, _), segment)| {
            index_path.first().map_or(String::new(), |_| segment)
        })
        .collect();

    // Both ways, since a document worked out again has been narrowed before: what is in the window
    // now may have been out of it last time.
    let list = trail.join("/");
    let has_parts = crate::parts::key_of(node).is_some();
    let branches = branches_of(node, &order);
    let revealed_segments: std::collections::HashSet<String> =
        revealed.iter().map(|key| format!("[{}]", crate::addressing::escape(key))).collect();
    let mut left_out = 0;
    let mut branches_left_out = std::collections::HashSet::new();
    for (rank, (at, _)) in order.into_iter().enumerate() {
        // A tree's window counts its top-level branches, each kept whole - see `branches_of`.
        let rank = branches.as_ref().map_or(rank, |b| b[&at]);
        // Named by this interaction, or asked for by this reader, so it stays - see
        // `keeping_in_view` and `viewstate::reveal`. And in a list with parts,
        // an entry the document still holds itself is worked out to go to its part, which its key
        // may need its template for - see `parts::written`.
        let in_view = rank < window
            || addressable.get(at).is_some_and(|segment| is_wanted(segment) || revealed_segments.contains(segment))
            || has_parts && !node.children[at].parameters.contains_key(crate::parts::PART);
        if in_view {
            node.children[at].parameters.remove(OUT_OF_VIEW);
            node.children[at].parameters.remove(NOT_WORKED_OUT);
            node.children[at].parameters.remove(READS_NOTED);
            continue;
        }
        let entry = &mut node.children[at];
        entry
            .parameters
            .insert(OUT_OF_VIEW.to_string(), OverseerValue::Boolean(true));
        if branches.is_none() || branches_left_out.insert(rank) {
            left_out += 1;
        }
        // Not drawn, and worked out all the same when something reaches it - see `note_reached`.
        if work_out_all {
            entry.parameters.remove(NOT_WORKED_OUT);
            entry.parameters.remove(READS_NOTED);
        } else if is_held(&list, &entry.name) {
            entry.parameters.remove(NOT_WORKED_OUT);
            note_reads_of(entry, &list, true);
        } else {
            entry.parameters.remove(READS_NOTED);
            entry
                .parameters
                .insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(list.clone()));
        }
    }
    node.parameters.insert(
        LEFT_OUT.to_string(),
        OverseerValue::Integer(left_out as i64),
    );
}

/// Decide again what a windowed list shows, after entries were made in it or taken out of it and
/// the change is being followed rather than worked out whole - see `app_api::follow_the_shape`.
///
/// Which entries are in view is the same question `narrow` answers when the document is worked
/// out, asked of this one list: the order its sort gives, the window, and what this reader asked
/// to see more of. What it does with the answer is narrower than a working out would, and agrees
/// with one in everything that is drawn or read. An entry that leaves view keeps what was worked
/// out for it, as an entry something reaches past a window does, so nothing that read it reads
/// anything different. One that stays out of view without having been worked out stays as it was
/// written. And one that comes into view without having been worked out - the one after an entry
/// taken out - is made from the list's template here, as the working out would have made it.
///
/// Gives the names of the entries it made, for the caller to work out every node of, as it does
/// for an entry just made. `None` when the list is not where the address says or shows nothing
/// of itself, and the document is worked out whole.
pub fn window_again(nodes: &mut Vec<OverseerNode>, list: &str) -> Option<Vec<String>> {
    let at = crate::addressing::indices_at_path(nodes, list)?;
    // Its entries taken out of the document while it is narrowed, so the sort is worked out against
    // the rest of it without a copy of the whole.
    let mut node = {
        let slot = crate::addressing::node_at_indices_mut(nodes, &at)?;
        let entries = std::mem::take(&mut slot.children);
        let mut node = slot.clone();
        node.children = entries;
        node
    };
    let restore = |nodes: &mut Vec<OverseerNode>, node: OverseerNode| {
        if let Some(slot) = crate::addressing::node_at_indices_mut(nodes, &at) {
            *slot = node;
        }
    };
    let Some(window) = window_of(&node) else {
        restore(nodes, node);
        return None;
    };
    let wanted = window.saturating_mul(1 + asked_for_more(list));
    let unworked: Vec<bool> = node.children.iter().map(not_worked_out).collect();
    let trail: Vec<String> = list.split('/').map(str::to_string).collect();
    // Narrowed as though every entry were worked out, and those nothing had worked out marked so
    // again where they are still out of view: `narrow` itself would mark an entry that leaves view
    // as never worked out, which is only true of one nothing has worked out yet.
    narrow(&mut node, wanted, &revealed_in(list), nodes, &trail, true);
    let mut came_into_view = Vec::new();
    for (entry, was_unworked) in node.children.iter_mut().zip(unworked) {
        if !was_unworked {
            continue;
        }
        if out_of_view(entry) && !is_held(list, &entry.name) {
            entry.parameters.insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(list.to_string()));
        } else {
            came_into_view.push(entry.name.to_string());
        }
    }
    if !came_into_view.is_empty() && !make_entries(&mut node, &came_into_view, nodes, list) {
        restore(nodes, node);
        return None;
    }
    restore(nodes, node);
    Some(came_into_view)
}

/// Make what an entry just added holds and its template left unmade: an instance inside it, `<Grade>
/// quality { ... }`, or a list with entries of its own. False when something could not be made.
///
/// A template of the document's own is copied as the document already worked it out, and leaves
/// nothing. One in another file is copied as that file was read: a meal logged on the food tracker
/// showed no grade until the document was opened again.
pub fn make_what_an_entry_holds(nodes: &mut [OverseerNode], at: &[usize], path: &str) -> bool {
    // An entry of a list inside is a bare dash until it is made. Any other dash is not looked for:
    // what an action writes, `append { - text = "" }`, is one for good.
    fn unmade(node: &OverseerNode) -> bool {
        if node.node_type == "on" {
            return false;
        }
        node.template().is_some()
            || (node.node_type == "list" && node.children.iter().any(|entry| entry.node_type == "-"))
            || node.children.iter().any(unmade)
    }
    let Some((_, above)) = at.split_last() else { return true };
    let Some(slot) = crate::addressing::node_at_indices_mut(nodes, at) else { return false };
    if slot.node_type == "-" {
        return false;
    }
    if !unmade(slot) {
        hold_numbers_as_declared(std::slice::from_mut(slot));
        return true;
    }
    let mut entry = std::mem::take(slot);
    // What the walk down to the entry would have met: the templates the document wrote onto, and
    // the entry's own, which it cannot hold an instance of.
    let mut brought_in = Vec::new();
    let mut made_from = None;
    let mut level: &[OverseerNode] = nodes;
    for &step in above {
        let Some(node) = level.get(step) else { break };
        brought_in.extend(brought_in_by(node));
        made_from = node.parameters.get("entry");
        level = &node.children;
    }
    let made_from = match made_from {
        Some(OverseerValue::Template(template)) => vec![crate::bases::short(template)],
        _ => Vec::new(),
    };
    let segments: Vec<String> = path.split('/').map(str::to_string).collect();
    let walked = crate::scoped::put(&WALKED, (segments, vec![crate::addressing::Level::default()]));
    let _counting = room::counting(std::slice::from_ref(&entry));
    let brought_in = crate::scoped::put(&BROUGHT_IN, brought_in);
    let making = crate::scoped::put(&MAKING_ENTRIES, made_from.clone());
    let inside = crate::scoped::put(&INSTANTIATING, made_from);
    // As many passes as a template made of others needs, as the whole document is given.
    for _ in 0..10 {
        if !resolve_node_templates(&mut entry, nodes, &mut Vec::new()) {
            break;
        }
    }
    drop((inside, making, brought_in, walked));
    hold_numbers_as_declared(std::slice::from_mut(&mut entry));
    let made = entry.node_type != "-" && !unmade(&entry);
    if let Some(slot) = crate::addressing::node_at_indices_mut(nodes, at) {
        *slot = entry;
    }
    made
}

/// Make these entries of a list from its template, as written, as a working out would have - see
/// `window_again`. False when one of them could not be made.
fn make_entries(node: &mut OverseerNode, names: &[String], root: &[OverseerNode], list: &str) -> bool {
    // A list of only these entries, made the way the whole list is - without its window, which is
    // decided, and without its parts, which are read.
    let entries = std::mem::take(&mut node.children);
    let mut alone = node.clone();
    alone.children = entries.iter().filter(|e| names.iter().any(|name| e.name == *name)).cloned().collect();
    node.children = entries;
    alone.parameters.remove("window");
    alone.parameters.remove("parts");
    let segments: Vec<String> = list.split('/').map(str::to_string).collect();
    let walked = crate::scoped::put(&WALKED, (segments, vec![crate::addressing::Level::default()]));
    let _counting = room::counting(std::slice::from_ref(&alone));
    // As many passes as a template made of others needs, as the whole document is given.
    for _ in 0..10 {
        let mut missed = Vec::new();
        if !resolve_node_templates(&mut alone, root, &mut missed) {
            break;
        }
    }
    drop(walked);
    hold_numbers_as_declared(&mut alone.children);
    for made in alone.children {
        let Some(slot) = node.children.iter_mut().find(|e| e.name == made.name) else {
            return false;
        };
        if made.node_type == "-" {
            return false;
        }
        *slot = made;
    }
    true
}

/// For a list drawn as a tree by a field naming each entry's parent (`tree="parent"`), the place
/// of each entry's top-level branch among the branches, by the entry's place in the list.
///
/// The window of such a list counts branches rather than entries, so that a branch is never cut
/// in two - a child in view under a parent that is not would be drawn as a branch of its own. An
/// entry whose parent is not in the list is at the top, and so is the first, in display order, of
/// a cycle of entries naming each other, as the page draws them. `None` for any other list - a
/// tree that holds its children inside its entries has only the top-level ones in the list.
fn branches_of(
    node: &OverseerNode,
    order: &[(usize, Option<OverseerValue>)],
) -> Option<std::collections::HashMap<usize, usize>> {
    let tree = crate::entry_picker::field_of(node.parameters.get("tree")).ok()??;
    let key = match node.parameters.get("key") {
        Some(OverseerValue::String(s)) if !s.is_empty() => s.clone(),
        _ => return None,
    };
    let rank: std::collections::HashMap<usize, usize> =
        order.iter().enumerate().map(|(rank, (at, _))| (*at, rank)).collect();
    let mut by_key = std::collections::HashMap::new();
    for (at, _) in order {
        if let Some(k) = crate::addressing::key_of(&node.children[*at], &key) {
            by_key.entry(k).or_insert(*at);
        }
    }
    let parent_of = |at: usize| -> Option<usize> {
        let said = crate::addressing::key_of(&node.children[at], &tree)?;
        by_key.get(&said).copied().filter(|p| *p != at)
    };
    let root_of = |at: usize| -> usize {
        let mut seen = vec![at];
        let mut here = at;
        while let Some(up) = parent_of(here) {
            if let Some(from) = seen.iter().position(|s| *s == up) {
                // A cycle: its first entry in display order stands at the top.
                return *seen[from..].iter().min_by_key(|s| rank[*s]).unwrap_or(&up);
            }
            seen.push(up);
            here = up;
        }
        here
    };
    let roots: Vec<usize> = order.iter().map(|(at, _)| root_of(*at)).collect();
    let tops: std::collections::HashSet<usize> = roots.iter().copied().collect();
    let mut branch_rank = std::collections::HashMap::new();
    for (at, _) in order {
        if tops.contains(at) && !branch_rank.contains_key(at) {
            let next = branch_rank.len();
            branch_rank.insert(*at, next);
        }
    }
    Some(
        order
            .iter()
            .zip(roots)
            .map(|((at, _), root)| (*at, branch_rank[&root]))
            .collect(),
    )
}

// How many windows more of each list the reader this work is for asked to see, by the list's
// address.
//
// A window is the document's reading decision, and one person wanting to read further back is
// not a change to the document: written into the file it would widen the list for everyone, the
// bot included, and be committed by the backup. So it is kept against the viewer - see
// `viewstate::ask_for_more` - and held here for as long as their work is being resolved.
//
// A document worked out this way is not the one anybody else is handed, so the cache keeps it
// apart - see `reading_more_key`.
//
// Beside the windows, the entries they asked to see by key - a chip pressed for one weeks back -
// which stay in view whatever the window says, as an address an interaction is about does - see
// `viewstate::reveal`.
thread_local! {
    static MORE: std::cell::RefCell<Vec<Reading>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Reading {
    more: std::collections::HashMap<String, usize>,
    revealed: std::collections::HashMap<String, Vec<String>>,
}

/// Show this reader's lists as far as they asked, and the entries they asked for, for as long as
/// the guard lives.
pub fn reading_more(
    asked: std::collections::HashMap<String, usize>,
    revealed: std::collections::HashMap<String, Vec<String>>,
) -> ReadingMore {
    MORE.with(|more| more.borrow_mut().push(Reading { more: asked, revealed }));
    ReadingMore
}

pub struct ReadingMore;

impl Drop for ReadingMore {
    fn drop(&mut self) {
        MORE.with(|more| {
            more.borrow_mut().pop();
        });
    }
}

/// How many windows more of this list were asked for.
fn asked_for_more(list: &str) -> usize {
    MORE.with(|more| {
        more.borrow()
            .last()
            .and_then(|reading| reading.more.get(list).copied())
            .unwrap_or(0)
    })
}

/// The keys of this list's entries the reader asked to see whatever its window says.
fn revealed_in(list: &str) -> Vec<String> {
    MORE.with(|more| {
        more.borrow()
            .last()
            .and_then(|reading| reading.revealed.get(list).cloned())
            .unwrap_or_default()
    })
}

/// What tells a document worked out for a reader who asked for more from one worked out for
/// anyone else - empty when nothing was asked, so nothing else is keyed any differently.
pub fn reading_more_key() -> String {
    MORE.with(|more| {
        let more = more.borrow();
        let Some(reading) = more.last() else {
            return String::new();
        };
        let mut lists: Vec<_> = reading.more.iter().filter(|(_, n)| **n > 0).collect();
        lists.sort();
        let mut said: Vec<String> = lists.iter().map(|(list, n)| format!("{list}={n}")).collect();
        let mut revealed: Vec<_> = reading.revealed.iter().filter(|(_, keys)| !keys.is_empty()).collect();
        revealed.sort();
        // Sorted, so the same entries asked for in another order are the same tree.
        for (list, keys) in revealed {
            let mut keys = keys.clone();
            keys.sort();
            said.push(format!("{list}{keys:?}"));
        }
        if said.is_empty() {
            return String::new();
        }
        format!(";more={}", said.join(","))
    })
}

// Addresses this interaction is about, which stay in view whatever the window says.
//
// A window is a reading decision and must not become "this part of the document no longer works".
// Someone says on Thursday that they forgot Monday's dinner, and Monday is long out of view; the
// write still has to land.
//
// Decided before anything is resolved, rather than repaired afterwards. Bringing an entry back and
// resolving a second time looks simpler and is not: the template's own `$(today())` gets worked out
// over the entry's authored date on that second pass, so the day ends up addressable by the wrong
// key - a long way to travel to break the thing being fixed.
thread_local! {
    static WANTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Keep whatever this address names in view for as long as the guard lives.
pub fn keeping_in_view(address: &str) -> KeptInView {
    WANTED.with(|wanted| wanted.borrow_mut().push(address.to_string()));
    KeptInView
}

pub struct KeptInView;

impl Drop for KeptInView {
    fn drop(&mut self) {
        WANTED.with(|wanted| {
            wanted.borrow_mut().pop();
        });
    }
}

/// The days of the calendar at `calendar` that an address this interaction is about names, as
/// the step right after it: `t/Days/2026-10-20/intake` names 2026-10-20 of `t/Days`.
pub(super) fn days_wanted_of(calendar: &str) -> Vec<chrono::NaiveDate> {
    let within = format!("{}/", calendar);
    WANTED.with(|wanted| {
        wanted
            .borrow()
            .iter()
            .filter_map(|address| address.strip_prefix(&within))
            .filter_map(|rest| crate::addressing::date_of(rest.split('/').next().unwrap_or("")))
            .collect()
    })
}

/// Whether this interaction is holding anything in view.
///
/// A document resolved while something is held in view is not the document anyone else would have
/// got, so it must not be taken from the cache or put into it - see `load_document_maybe_recording`.
pub fn is_keeping_anything_in_view() -> bool {
    WANTED.with(|wanted| !wanted.borrow().is_empty())
}

/// Whether some address this interaction is about names this entry.
///
/// Compared segment by segment, so `tracker_v2/History/[2026-08-03]/intake` keeps the day it
/// reaches through as well as the list inside it.
fn is_wanted(segment: &str) -> bool {
    WANTED.with(|wanted| {
        wanted
            .borrow()
            .iter()
            .any(|address| address.split('/').any(|part| part == segment))
    })
}

/// Whether the window leaves this entry undrawn - worked out or not, see `not_worked_out`.
pub fn out_of_view(node: &OverseerNode) -> bool {
    matches!(
        node.parameters.get(OUT_OF_VIEW),
        Some(OverseerValue::Boolean(true))
    )
}

/// Whether this node was left out of view with nothing reaching it, and so should be walked past
/// entirely.
///
/// Entirely is the operative word: a day left out holds a list of meals of its own, and expanding
/// those would give back most of the cost the window was for.
pub fn not_worked_out(node: &OverseerNode) -> bool {
    node.parameters.contains_key(NOT_WORKED_OUT)
}

/// Whether any list in the document shows only part of itself - or may, once a template from
/// another file is copied in: a project's `History` comes with its window from the project
/// template, and is not in the document as it is parsed. A calendar with written days may keep
/// some of them as written - see `make_calendar_cells`.
pub fn has_a_window(nodes: &[OverseerNode]) -> bool {
    nodes.iter().any(|node| {
        (node.node_type == "list" && is_windowed(node))
            || (node.node_type == "calendar" && !node.children.is_empty())
            || node.template().is_some_and(|t| crate::bases::reference(t).file.is_some())
            || has_a_window(&node.children)
    })
}

/// Whether the document holds an entry nothing has worked out.
pub fn leaves_anything_unworked(nodes: &[OverseerNode]) -> bool {
    nodes.iter().any(|node| {
        node.node_type == "list"
            && is_windowed(node)
            && matches!(node.parameters.get(LEFT_OUT), Some(OverseerValue::Integer(n)) if *n > 0)
            && node.children.iter().any(not_worked_out)
            || node.node_type == "list" && crate::parts::leaves_parts_unread(node)
            || node.node_type == "calendar" && node.children.iter().any(|day| not_worked_out(day) || drawn_by_style(day))
            || !not_worked_out(node) && leaves_anything_unworked(&node.children)
    })
}
