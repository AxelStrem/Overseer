use crate::marks;
use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
use crate::types::{NodeSourceSnapshot, OverseerNode, OverseerValue};

// Debug logging macro for resolver
macro_rules! debug_resolver {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug-resolver")]
        println!($($arg)*);
    };
}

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

pub use crate::marks::OUT_OF_VIEW;
pub use crate::marks::NOT_WORKED_OUT;
pub use crate::marks::BROUGHT_IN_WITH;
pub use crate::marks::LEFT_OUT_OF_VIEW as LEFT_OUT;
pub use crate::marks::ENTRY_FROM_TEMPLATE as GIVEN_ENTRY;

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
fn apply_list_windows(nodes: &mut [OverseerNode]) {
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
    static WINDOWED: std::cell::RefCell<std::collections::HashSet<String>> =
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
fn window_the_list(node: &mut OverseerNode, root: &[OverseerNode], trail: &[String]) {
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

pub use crate::marks::PARTS_READ_WHOLE as READ_WHOLE;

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
    let template = path
        .trim_start_matches("../")
        .split('/')
        .next_back()
        .unwrap_or("")
        .to_string();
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
        let base = match node.parameters.get("entry") {
            Some(OverseerValue::Template(path)) | Some(OverseerValue::String(path)) => path
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .trim_start_matches("../")
                .split('/')
                .next_back()
                .unwrap_or("")
                .to_string(),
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

/// How many entries a list keeps in view, if it says.
///
/// Absent or nought means all of them, so a document says nothing and behaves as it always has.
fn window_of(node: &OverseerNode) -> Option<usize> {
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
        Some(OverseerValue::Template(path)) => path
            .trim_matches(['<', '>'])
            .trim_start_matches("../")
            .split('/')
            .next_back()
            .unwrap_or("")
            .to_string(),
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
    let walked = {
        let segments: Vec<String> = path.split('/').map(str::to_string).collect();
        WALKED.with(|w| std::mem::replace(&mut *w.borrow_mut(), (segments, vec![crate::addressing::Level::default()])))
    };
    let brought_in = BROUGHT_IN.with(|stack| std::mem::replace(&mut *stack.borrow_mut(), brought_in));
    let inside = INSTANTIATING.with(|above| std::mem::replace(&mut *above.borrow_mut(), made_from));
    // As many passes as a template made of others needs, as the whole document is given.
    for _ in 0..10 {
        if !resolve_node_templates(&mut entry, nodes, &mut Vec::new()) {
            break;
        }
    }
    INSTANTIATING.with(|above| *above.borrow_mut() = inside);
    BROUGHT_IN.with(|stack| *stack.borrow_mut() = brought_in);
    WALKED.with(|w| *w.borrow_mut() = walked);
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
    let walked = WALKED.with(|w| {
        let segments: Vec<String> = list.split('/').map(str::to_string).collect();
        std::mem::replace(&mut *w.borrow_mut(), (segments, vec![crate::addressing::Level::default()]))
    });
    // As many passes as a template made of others needs, as the whole document is given.
    for _ in 0..10 {
        let mut missed = Vec::new();
        if !resolve_node_templates(&mut alone, root, &mut missed) {
            break;
        }
    }
    WALKED.with(|w| *w.borrow_mut() = walked);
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
fn days_wanted_of(calendar: &str) -> Vec<chrono::NaiveDate> {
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

// What reaches past a window.
//
// A window decides what is drawn, not what the document holds: a total over the whole history, a
// lookup of an old day by its date, a button writing to one - each has to find the entry as it
// would be in view. Which entries those are is only known by working the formulas out, so a read
// that lands on an entry nothing worked out notes it, and the document is worked out again with
// the entries it noted held - see `resolve_document`. A document that reaches nothing past its
// windows pays nothing for this; one that reaches a day pays for that day.
//
// Noted only while formulas and actions read the document. The resolver's own walks - the window
// working out which entries come first, the order a list is drawn in - read every entry, and would
// bring the whole list in for reading what it was always going to read.
thread_local! {
    static REACHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COLLECTING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static REACHED: std::cell::RefCell<std::collections::HashSet<(String, String)>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
    static HELD: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Note that a read went into this node, if it is an entry nothing has worked out - or one whose
/// reads from outside are noted, for the next working out's guess - see `Guessing`.
pub fn note_reached(node: &OverseerNode) {
    if !REACHING.with(std::cell::Cell::get) || COLLECTING.with(std::cell::Cell::get) == 0 {
        return;
    }
    if let Some(OverseerValue::String(list)) = node.parameters.get(NOT_WORKED_OUT) {
        let entry = match node.parameters.get(BROUGHT_IN_WITH) {
            Some(OverseerValue::String(entry)) => entry.clone(),
            _ => node.name.to_string(),
        };
        // Held and still not worked out: nothing made it, so nothing reads it as a fresh open
        // would - see `Guessing`.
        if GUESSING.with(std::cell::Cell::get) && is_held(list, &entry) {
            STUCK.with(|stuck| {
                stuck.borrow_mut().insert((list.clone(), entry.clone()));
            });
        }
        REACHED.with(|reached| {
            reached.borrow_mut().insert((list.clone(), entry));
        });
    } else if let Some(OverseerValue::String(list)) = node.parameters.get(READS_NOTED) {
        if GUESSING.with(std::cell::Cell::get) && !read_from_inside(&node.name) {
            READ_FROM_OUTSIDE.with(|read| {
                let mut read = read.borrow_mut();
                if !read.get(list.as_str()).is_some_and(|entries| entries.contains(node.name.as_str())) {
                    read.entry(list.clone()).or_default().insert(node.name.to_string());
                }
            });
        }
    }
}

/// Note what reads this entry from outside, and whether holding it is all that worked it out -
/// see `READS_NOTED` and `Guessing`.
fn note_reads_of(entry: &mut OverseerNode, list: &str, only_held: bool) {
    entry
        .parameters
        .insert(READS_NOTED.to_string(), OverseerValue::String(list.to_string()));
    if only_held && GUESSING.with(std::cell::Cell::get) {
        WOKEN.with(|woken| {
            woken.borrow_mut().insert((list.to_string(), entry.name.to_string()));
        });
    }
}

pub use crate::marks::READS_NOTED;

// Guessing what a working out will reach.
//
// A document whose formulas reach past a window is worked out once to find out what they reach,
// and again with that held - see `resolve_document`. The food tracker's grid of five weeks reads
// thirty-one days its calendar's window leaves out, so every open, every step of the day shown and
// every meal added worked the whole document out twice, and the first time only to learn the same
// thirty-one days the last time had. So what a document's last working out reached is kept, and
// the next one holds it from the start: when it is right, one round is enough.
//
// A guess is right when every entry it holds is read from outside itself, as it would have been
// reached held or not, and none of them is read without being worked out. Then the working out is
// the one a fresh open ends with. Otherwise it is worked out again from the start, holding what
// was read: a day that left the grid is held no longer, and a fresh open's answer comes out.
//
// A guess two entries hold up between them - each read only by the other - would pass, where a
// fresh open would reach neither. Nothing is worse for it than two entries worked out that need
// not have been.
thread_local! {
    static GUESSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STUCK: std::cell::RefCell<std::collections::HashSet<(String, String)>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
    static READ_FROM_OUTSIDE: std::cell::RefCell<std::collections::HashMap<String, std::collections::HashSet<String>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static READERS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static WOKEN: std::cell::RefCell<std::collections::HashSet<(String, String)>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// A parameter worked out by a formula, and the formula.
type FormulaPair = (crate::types::Name, std::sync::Arc<str>);

/// What a working out reached past what a document shows - see `Guessing`.
type Guess = Vec<(String, String)>;

/// What each document's last working out reached, by `guess_key`. Shared between threads: the
/// server works a document out on whichever thread takes the request.
static GUESSES: std::sync::Mutex<Option<std::collections::HashMap<String, Guess>>> =
    std::sync::Mutex::new(None);

/// How many documents' guesses are kept; past it they are forgotten and made again.
const GUESSES_KEPT: usize = 256;

/// What a document is known by among the guesses: the names at its top. Not its file, which a
/// write works it out without: two documents of the same names share a guess, and each one that
/// takes the other's only takes a guess that fails.
fn guess_key(nodes: &[OverseerNode]) -> String {
    // Not the contexts a working out puts beside the top, which the text it starts from lacks.
    let top: Vec<&str> = nodes
        .iter()
        .filter(|n| !crate::contexts::is_context(n))
        .map(|n| n.name.as_str())
        .collect();
    top.join(",")
}

fn guess_for(key: &str) -> Guess {
    GUESSES
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|g| g.get(key).cloned()))
        .unwrap_or_default()
        .into_iter()
        .filter(|(list, entry)| !is_held(list, entry))
        .collect()
}

fn keep_guess(key: String, guess: Guess) {
    if let Ok(mut guesses) = GUESSES.lock() {
        let guesses = guesses.get_or_insert_with(std::collections::HashMap::new);
        if guesses.len() >= GUESSES_KEPT && !guesses.contains_key(&key) {
            guesses.clear();
        }
        if guess.is_empty() {
            guesses.remove(&key);
        } else {
            guesses.insert(key, guess);
        }
    }
}

/// Forget every guess - for a test that wants a fresh open's working out, guesses and all.
pub fn forget_guesses() {
    if let Ok(mut guesses) = GUESSES.lock() {
        *guesses = None;
    }
}

/// Reads noted while this lives say whether a guess held - see the comment above `GUESSING`.
struct Guessing {
    was: bool,
    stuck: std::collections::HashSet<(String, String)>,
    read: std::collections::HashMap<String, std::collections::HashSet<String>>,
    woken: std::collections::HashSet<(String, String)>,
}

impl Guessing {
    fn start() -> Self {
        Guessing {
            was: GUESSING.with(|g| g.replace(true)),
            stuck: STUCK.with(|s| std::mem::take(&mut *s.borrow_mut())),
            read: READ_FROM_OUTSIDE.with(|r| std::mem::take(&mut *r.borrow_mut())),
            woken: WOKEN.with(|w| std::mem::take(&mut *w.borrow_mut())),
        }
    }

    /// Start over, for another working out.
    fn clear(&self) {
        STUCK.with(|s| s.borrow_mut().clear());
        READ_FROM_OUTSIDE.with(|r| r.borrow_mut().clear());
        WOKEN.with(|w| w.borrow_mut().clear());
    }

    /// Whether this guess held: nothing it held was read without being worked out, and each entry
    /// it alone worked out was read from outside - see the comment above `GUESSING`.
    fn held(&self, guess: &[(String, String)]) -> bool {
        if STUCK.with(|stuck| {
            let stuck = stuck.borrow();
            guess.iter().any(|pair| stuck.contains(pair))
        }) {
            return false;
        }
        WOKEN.with(|woken| {
            let woken = woken.borrow();
            READ_FROM_OUTSIDE.with(|read| {
                let read = read.borrow();
                guess.iter().all(|pair| {
                    !woken.contains(pair) || read.get(&pair.0).is_some_and(|entries| entries.contains(&pair.1))
                })
            })
        })
    }

    /// The entries read from outside among those whose reads are noted, in order: the next guess.
    fn read(&self) -> Vec<(String, String)> {
        let mut read: Vec<(String, String)> = READ_FROM_OUTSIDE.with(|r| {
            r.borrow()
                .iter()
                .flat_map(|(list, entries)| entries.iter().map(move |e| (list.clone(), e.clone())))
                .collect()
        });
        read.sort();
        read
    }
}

impl Drop for Guessing {
    fn drop(&mut self) {
        GUESSING.with(|g| g.set(self.was));
        let stuck = std::mem::take(&mut self.stuck);
        STUCK.with(|s| *s.borrow_mut() = stuck);
        let read = std::mem::take(&mut self.read);
        READ_FROM_OUTSIDE.with(|r| *r.borrow_mut() = read);
        let woken = std::mem::take(&mut self.woken);
        WOKEN.with(|w| *w.borrow_mut() = woken);
    }
}

/// While this lives, what is read is read by the value at `path` - see `read_from_inside`. Only
/// while a document with a window is worked out: it costs a string for every value worked out.
pub fn reading_as(path: impl FnOnce() -> String) -> ReadingAs {
    if !GUESSING.with(std::cell::Cell::get) {
        return ReadingAs(false);
    }
    READERS.with(|r| r.borrow_mut().push(path()));
    ReadingAs(true)
}

pub struct ReadingAs(bool);

impl Drop for ReadingAs {
    fn drop(&mut self) {
        if self.0 {
            READERS.with(|r| {
                r.borrow_mut().pop();
            });
        }
    }
}

/// Whether the value being worked out is inside the entry `entry` - a day's total reading its own
/// meals - which says nothing about whether anything outside reaches the day. Asked of every read
/// a day's own formulas make through it, so by its name among the reader's steps alone, without
/// its list's: a reader in a same-named entry of another list is taken to be inside, and a guess
/// it alone held up fails, which costs a working out and nothing else.
fn read_from_inside(entry: &str) -> bool {
    READERS.with(|r| {
        let readers = r.borrow();
        let Some(reader) = readers.last() else { return false };
        let bytes = reader.as_bytes();
        reader.match_indices(entry).any(|(at, _)| {
            let end = at + entry.len();
            (at == 0 || bytes[at - 1] == b'/') && (end == bytes.len() || bytes[end] == b'/')
        })
    })
}

/// Note what this work reaches past a window - see `note_reached`.
pub fn reads_reach<T>(work: impl FnOnce() -> T) -> T {
    let was = REACHING.with(|on| on.replace(true));
    let out = work();
    REACHING.with(|on| on.set(was));
    out
}

/// Run what is the resolver's own reading of entries, which reaches nothing - see `note_reached`.
fn not_reaching<T>(work: impl FnOnce() -> T) -> T {
    let was = REACHING.with(|on| on.replace(false));
    let out = work();
    REACHING.with(|on| on.set(was));
    out
}

/// What reads reached past a window while this lives, apart from what anything around it reached.
pub struct Reaching {
    outer: std::collections::HashSet<(String, String)>,
}

impl Reaching {
    pub fn start() -> Self {
        COLLECTING.with(|c| c.set(c.get() + 1));
        Reaching { outer: REACHED.with(|r| std::mem::take(&mut *r.borrow_mut())) }
    }

    /// What was reached since this started, or since this was last asked, that nothing holds yet.
    pub fn take_new(&self) -> Vec<(String, String)> {
        let reached = REACHED.with(|r| std::mem::take(&mut *r.borrow_mut()));
        let mut new: Vec<(String, String)> = reached
            .into_iter()
            .filter(|(list, entry)| !is_held(list, entry))
            .collect();
        new.sort();
        new
    }
}

impl Drop for Reaching {
    fn drop(&mut self) {
        COLLECTING.with(|c| c.set(c.get().saturating_sub(1)));
        let outer = std::mem::take(&mut self.outer);
        REACHED.with(|r| *r.borrow_mut() = outer);
    }
}

/// Work these entries out, though their windows leave them out, for as long as this lives.
pub fn holding(entries: Vec<(String, String)>) -> Holding {
    let count = entries.len();
    HELD.with(|held| held.borrow_mut().extend(entries));
    Holding(count)
}

pub struct Holding(usize);

impl Drop for Holding {
    fn drop(&mut self) {
        HELD.with(|held| {
            let mut held = held.borrow_mut();
            let keep = held.len().saturating_sub(self.0);
            held.truncate(keep);
        });
    }
}

/// Every entry held now - see `holding`.
pub fn held_now() -> Vec<(String, String)> {
    HELD.with(|held| held.borrow().clone())
}

fn is_held(list: &str, entry: &str) -> bool {
    HELD.with(|held| held.borrow().iter().any(|(l, e)| l == list && e == entry))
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

/// Note the entries the document's links name, as a formula reading them would.
///
/// A `link="/doc/History[key=$(../selected_date)]"` is followed by the page, in the document it is
/// sent, so the entry it names has to be in it worked out even when the list's window leaves it
/// out. The key is found the way the page finds it - each `$(...)` worked out from the link's own
/// node, then compared as the list's `key-precision` reads it - and only that entry is reached.
fn reach_links(nodes: &[OverseerNode]) {
    if !leaves_anything_unworked(nodes) {
        return;
    }
    let mut top = crate::addressing::Level::default();
    for node in nodes {
        let mut ancestors = Vec::new();
        let (mut path, mut fresh) = crate::addressing::top_step(node, &mut top);
        let level = if crate::addressing::is_wrapper(node) { &mut top } else { &mut fresh };
        reach_links_under(node, None, &mut ancestors, &mut path, nodes, level);
    }
}

fn reach_links_under<'a>(
    node: &'a OverseerNode,
    parent: Option<&'a OverseerNode>,
    // The named nodes above this one, outermost first - what `..` steps through.
    ancestors: &mut Vec<&'a OverseerNode>,
    current_path: &mut Vec<String>,
    document_root: &'a [OverseerNode],
    level: &mut crate::addressing::Level,
) {
    if not_worked_out(node) || node.node_type == "on" || crate::contexts::is_declaration(node) {
        return;
    }
    if let Some(OverseerValue::String(link)) = node.parameters.get("link") {
        if let Some(entry) = linked_entry(link, node, parent, ancestors, current_path, document_root) {
            note_reached(entry);
        }
    }
    // A square's own link is drawn, and nothing under it - see `DRAWN_BY_STYLE`.
    if drawn_by_style(node) {
        return;
    }
    let named = !crate::addressing::is_wrapper(node);
    if named {
        ancestors.push(node);
    }
    for child in &node.children {
        if crate::addressing::is_wrapper(child) {
            reach_links_under(child, Some(node), ancestors, current_path, document_root, level);
        } else {
            current_path.push(level.segment(&child.name));
            reach_links_under(
                child,
                Some(node),
                ancestors,
                current_path,
                document_root,
                &mut crate::addressing::Level::default(),
            );
            current_path.pop();
        }
    }
    if named {
        ancestors.pop();
    }
}

/// A link with each `$(...)` in it worked out from the link's own node, so `../picked` is its
/// sibling - the text the page follows. Brackets inside are counted, outside strings, so
/// `$(date_add_days(x, 1))` is one formula. None when one of them fails or gives what no key can be.
pub(crate) fn worked_out_link(link: &str, context: &crate::formula_evaluator::EvaluationContext) -> Option<String> {
    let mut said = String::new();
    let mut rest = link;
    while let Some(open) = rest.find("$(") {
        said.push_str(&rest[..open]);
        let inner = &rest[open + 2..];
        let close = crate::formula_evaluator::formula_end(inner)?;
        let value = crate::formula_evaluator::FormulaEvaluator::evaluate_formula(&inner[..close], context).ok()?;
        said.push_str(&plain_key(&value)?);
        rest = &inner[close + 1..];
    }
    said.push_str(rest);
    Some(said)
}

/// The entry of a list a link's `List[key=...]` step names, if it has one.
fn linked_entry<'a>(
    link: &str,
    node: &'a OverseerNode,
    parent: Option<&'a OverseerNode>,
    ancestors: &[&'a OverseerNode],
    current_path: &[String],
    document_root: &'a [OverseerNode],
) -> Option<&'a OverseerNode> {
    use crate::formula_evaluator::EvaluationContext;
    if !link.contains('[') {
        return None;
    }
    let context = EvaluationContext::new_with_current_and_parent(node, parent, current_path.to_vec(), document_root);
    let said = worked_out_link(link, &context)?;

    // Followed as the page follows it: from the top when it starts with `/`, else from the link's
    // parent, `..` a step up.
    let mut here: Option<&'a OverseerNode> = None;
    let mut up = ancestors.len();
    let mut absolute = said.starts_with('/');
    for step in said.split('/').filter(|s| !s.is_empty()) {
        if step == "." {
            continue;
        }
        if step == ".." {
            if here.is_some() {
                return None;
            }
            up = up.checked_sub(1)?;
            absolute = false;
            continue;
        }
        let among: &'a [OverseerNode] = match here {
            Some(n) => &n.children,
            None if absolute => document_root,
            None if up == 0 => document_root,
            None => &ancestors[up - 1].children,
        };
        let (name, selector) = match step.find('[') {
            Some(at) if step.ends_with(']') => (&step[..at], Some(&step[at + 1..step.len() - 1])),
            _ => (step, None),
        };
        let found = crate::addressing::step_among(among, name)?;
        let Some(selector) = selector else {
            here = Some(found);
            continue;
        };
        let (field, wanted) = selector.split_once('=')?;
        let field = field.trim();
        let field = if field.eq_ignore_ascii_case("key") {
            match found.parameters.get("key") {
                Some(OverseerValue::String(k)) => k.as_str(),
                _ => return None,
            }
        } else {
            field
        };
        let wanted = wanted.trim().trim_matches(|c| c == '"' || c == '\'');
        let precision = match crate::spellings::param(&found.parameters, "key-precision", &["keyPrecision", "key_precision"]) {
            Some(OverseerValue::String(p)) => p.as_str(),
            _ => "",
        };
        let wanted = key_reads_as(precision, wanted);
        let entry = found.children.iter().find(|entry| {
            crate::addressing::step_among(&entry.children, field)
                .and_then(|f| f.parameters.get(marks::COMPUTED_VALUE).or_else(|| f.parameters.get("value")))
                .and_then(plain_key)
                .is_some_and(|held| key_reads_as(precision, &held) == wanted)
        })?;
        // Only the entry is reached here; what comes after it is the page's to follow in it.
        return Some(entry);
    }
    None
}

fn plain_key(value: &OverseerValue) -> Option<String> {
    Some(match value {
        OverseerValue::String(s) | OverseerValue::Timestamp(s) | OverseerValue::Date(s) => s.clone(),
        OverseerValue::Integer(i) => i.to_string(),
        OverseerValue::Float(f) if f.fract() == 0.0 => (*f as i64).to_string(),
        OverseerValue::Float(f) => f.to_string(),
        OverseerValue::Boolean(b) => b.to_string(),
        _ => return None,
    })
}

/// A key as a list keyed by the day reads it: the date it starts with - as the page's `keyReadsAs`.
fn key_reads_as(precision: &str, key: &str) -> String {
    if precision.eq_ignore_ascii_case("day") || precision.eq_ignore_ascii_case("days") {
        let b = key.as_bytes();
        let sep = |c: u8| matches!(c, b'.' | b'/' | b'-');
        if b.len() >= 10 && b[..4].iter().all(u8::is_ascii_digit) && sep(b[4]) && b[5..7].iter().all(u8::is_ascii_digit)
            && sep(b[7]) && b[8..10].iter().all(u8::is_ascii_digit)
        {
            return format!("{}-{}-{}", &key[..4], &key[5..7], &key[8..10]);
        }
    }
    key.to_string()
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

/// Give each node a mount brought in from part of a file the chip records of the lists outside
/// that part its fields' vocabularies name, and take them from one that names none - see
/// `FormulaEvaluator::vocabularies_outside_mounts`. Nothing for a document that mounts nothing.
fn name_mounted_vocabularies(nodes: &mut [OverseerNode]) {
    for (at, said) in FormulaEvaluator::vocabularies_outside_mounts(nodes) {
        let Some(indices) = crate::addressing::indices_at_path(nodes, &at) else { continue };
        let Some(node) = crate::addressing::node_at_indices_mut(nodes, &indices) else { continue };
        match said {
            Some(said) => {
                node.parameters.insert(crate::marks::MOUNT_VOCABULARIES.to_string(), OverseerValue::String(said));
            }
            None => {
                node.parameters.remove(crate::marks::MOUNT_VOCABULARIES);
            }
        }
    }
}

pub use crate::marks::PARTS_VOCABULARY as UNREAD_VOCABULARY;

/// Give each list with parts not read that a vocabulary names its `UNREAD_VOCABULARY`, and take
/// it from a list that no longer wants it.
///
/// A vocabulary names its lists as paths, by the last step of each: a false likeness costs only
/// the summaries of a list nobody draws chips from.
///
/// The entries such a list holds but its window leaves out hold only what they write, and their
/// chips would draw without the colour, icon or shape the template gives - grey, until a wider
/// window worked them out. Their records are given beside those of the parts not read.
/// The names of the lists the document's vocabularies name, by the last step of each path.
pub(crate) fn vocabulary_list_names(nodes: &[OverseerNode]) -> std::collections::HashSet<String> {
    fn said(nodes: &[OverseerNode], names: &mut std::collections::HashSet<String>) {
        for node in nodes {
            for text in crate::contexts::vocabulary_texts(node) {
                for path in text.split(',') {
                    let path = crate::contexts::unmarked(path);
                    if let Some(last) = path.split('/').map(str::trim).rfind(|s| !s.is_empty()) {
                        names.insert(last.to_string());
                    }
                }
            }
            said(&node.children, names);
        }
    }
    let mut names = std::collections::HashSet::new();
    said(nodes, &mut names);
    names
}

fn name_unread_entries(nodes: &mut [OverseerNode]) {
    name_unread_entries_of(nodes, None);
}

/// `name_unread_entries` for the lists a change reached alone: those holding, or held by, one of
/// `touched`, each a path's names. The records are worked out only when the document is, and a
/// write left them as the open before it found them: an entry the write pushed out of a window
/// had no record, and its chips drew uncoloured, until the server worked the document out whole.
fn name_unread_entries_touched(nodes: &mut [OverseerNode], touched: &std::collections::HashSet<String>) {
    let touched: Vec<Vec<String>> = touched
        .iter()
        .map(|path| {
            path.split('/')
                .filter(|s| !s.is_empty())
                .map(|s| match s.rsplit_once('#') {
                    Some((base, n)) if n.chars().all(|c| c.is_ascii_digit()) => base.to_string(),
                    _ => s.to_string(),
                })
                .collect::<Vec<_>>()
        })
        .filter(|p| !p.is_empty())
        .collect();
    if touched.is_empty() {
        return;
    }
    name_unread_entries_of(nodes, Some(&touched));
}

fn name_unread_entries_of(nodes: &mut [OverseerNode], touched: Option<&[Vec<String>]>) {
    // Whether a list, by the names on the way to it, holds or is held by a path that moved.
    let reached = |named: &[String]| {
        touched.is_none_or(|touched| {
            touched.iter().any(|t| t.iter().zip(named.iter()).all(|(a, b)| a == b))
        })
    };
    fn lists(
        nodes: &[OverseerNode],
        root: &[OverseerNode],
        names: &std::collections::HashSet<String>,
        at: &mut Vec<usize>,
        named: &mut Vec<String>,
        reached: &dyn Fn(&[String]) -> bool,
        found: &mut Vec<(Vec<usize>, Option<String>)>,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            // The host's lists have no parts, and `host/icons` holds its records from the
            // environment - see `environment::with_icons`.
            if node.node_type == "context" && node.name == crate::environment::HOST {
                continue;
            }
            at.push(index);
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                named.push(node.name.to_string());
            }
            if node.node_type == "list" && reached(named) {
                let wanted = crate::parts::leaves_parts_unread(node) && names.contains(node.name.as_str());
                if wanted {
                    found.push((at.clone(), records_of(node, root)));
                } else if node.parameters.contains_key(UNREAD_VOCABULARY) {
                    found.push((at.clone(), None));
                }
            }
            lists(&node.children, root, names, at, named, reached, found);
            if !wrapper {
                named.pop();
            }
            at.pop();
        }
    }
    fn records_of(list: &OverseerNode, root: &[OverseerNode]) -> Option<String> {
        let key = match list.parameters.get("key") {
            Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
            _ => "tag",
        };
        let context = crate::formula_evaluator::EvaluationContext {
            current_node: list,
            parent_node: None,
            document_root: root,
            node_path: Vec::new(),
            var_bindings: std::collections::HashMap::new(),
        };
        match crate::formula_evaluator::FormulaEvaluator::unread_vocabulary(list, key, &context) {
            Ok(mut records) => {
                // The entries it holds out of view, newer than any part not read, go first.
                if let Some((_, template)) = crate::partsums::template_of(list) {
                    let left_out = list.children.iter().filter(|entry| out_of_view(entry)).filter_map(|entry| {
                        crate::formula_evaluator::FormulaEvaluator::chip_fields_of(entry, &template, &list.name, key, &context)
                    });
                    records.splice(0..0, left_out.collect::<Vec<_>>());
                }
                let records: Vec<serde_json::Value> = records
                    .into_iter()
                    .map(|(key, fields)| {
                        let mut record = serde_json::Map::new();
                        record.insert("key".to_string(), serde_json::Value::String(key));
                        for (field, text) in fields {
                            record.insert(field, serde_json::Value::String(text));
                        }
                        serde_json::Value::Object(record)
                    })
                    .collect();
                serde_json::to_string(&records).ok()
            }
            Err(why) => {
                if profile_enabled() {
                    eprintln!("[PARTS] {}: no vocabulary from its parts, since {}", list.name, why);
                }
                None
            }
        }
    }
    let names = vocabulary_list_names(nodes);
    let mut found = Vec::new();
    lists(nodes, nodes, &names, &mut Vec::new(), &mut Vec::new(), &reached, &mut found);
    for (at, records) in found {
        let Some((first, rest)) = at.split_first() else { continue };
        let mut node = &mut nodes[*first];
        for index in rest {
            node = &mut node.children[*index];
        }
        match records {
            Some(records) => {
                node.parameters.insert(UNREAD_VOCABULARY.to_string(), OverseerValue::String(records));
            }
            None => {
                node.parameters.remove(UNREAD_VOCABULARY);
            }
        }
    }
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

/// Work out again the sort keys of the sorted lists that hold any of these paths.
///
/// A list's order is a `_ui_sort_key` on each entry, worked out from `sort-by`, and the page
/// sorts by it - falling back to the order the file keeps for an entry that has none. Only the
/// full resolve worked them out. So a selective one left them as they were, which was wrong for
/// an edit to what a list sorts by, and a selective one starting from freshly parsed text had
/// none at all: an edit to one day of the diary came back with every day in file order, oldest
/// first, and the page showed it that way.
///
/// Only the lists holding something that moved, rather than all of them as the full resolve
/// does: that walks and copies the whole document, 35 ms on the tracker, which an edit that
/// touches one list has no reason to pay. The paths are matched on their names alone, so the
/// same address matches whether it came from the page or from the dependency graph, which name
/// unnamed wrappers differently.
fn refresh_sort_keys_holding(
    nodes: &mut [OverseerNode],
    paths: &std::collections::HashSet<String>,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
    use crate::types::OverseerValue;

    // A path's names, without the numbering a repeated name carries.
    fn names(path: &str) -> Vec<&str> {
        path.split('/')
            .filter(|s| !s.is_empty())
            .map(|s| match s.rsplit_once('#') {
                Some((base, n)) if n.chars().all(|c| c.is_ascii_digit()) => base,
                _ => s,
            })
            .collect()
    }
    let touched: Vec<Vec<&str>> = paths.iter().map(|p| names(p)).filter(|p| !p.is_empty()).collect();
    if touched.is_empty() {
        return;
    }

    // Found first and worked out afterwards, so the document can be read whole while each one is
    // worked out instead of being copied for the purpose.
    struct Sorted {
        at: Vec<usize>,
        path: Vec<String>,
        sort_by: String,
    }
    // Walked the way every path is built - a wrapper is no step of it, see `addressing::Level` -
    // with `named` the same path without its numbering, for matching what moved.
    fn find(
        children: &[OverseerNode],
        at: &mut Vec<usize>,
        path: &mut Vec<String>,
        named: &mut Vec<String>,
        touched: &[Vec<&str>],
        found: &mut Vec<Sorted>,
        level: &mut crate::addressing::Level,
    ) {
        for (i, node) in children.iter().enumerate() {
            if not_worked_out(node) {
                continue;
            }
            at.push(i);
            if crate::addressing::is_wrapper(node) {
                find(&node.children, at, path, named, touched, found, level);
                at.pop();
                continue;
            }
            path.push(level.segment(&node.name));
            named.push(node.name.to_string());
            let sort_by = crate::spellings::param(&node.parameters, "sort-by", &["sort_by"])
                .and_then(crate::entry_picker::lambda_of)
                .unwrap_or_default();
            if node.node_type == "list" && !sort_by.is_empty() {
                let holds = touched.iter().any(|t| {
                    t.len() >= named.len() && t.iter().zip(named.iter()).all(|(a, b)| a == b)
                });
                if holds {
                    found.push(Sorted { at: at.clone(), path: path.clone(), sort_by: sort_by.to_string() });
                }
            }
            find(&node.children, at, path, named, touched, found, &mut crate::addressing::Level::default());
            named.pop();
            path.pop();
            at.pop();
        }
    }
    let mut found = Vec::new();
    find(nodes, &mut Vec::new(), &mut Vec::new(), &mut Vec::new(), &touched, &mut found, &mut crate::addressing::Level::default());

    fn at_mut<'a>(nodes: &'a mut [OverseerNode], at: &[usize]) -> Option<&'a mut OverseerNode> {
        let (first, rest) = at.split_first()?;
        let mut node = nodes.get_mut(*first)?;
        for i in rest {
            node = node.children.get_mut(*i)?;
        }
        Some(node)
    }
    for list in found {
        let keys: Vec<OverseerValue> = {
            let root: &[OverseerNode] = nodes;
            let mut node = &root[list.at[0]];
            for i in &list.at[1..] {
                node = &node.children[*i];
            }
            node.children
                .iter()
                .enumerate()
                .map(|(idx, child)| {
                    // The same context the full resolve gives it - see `recursively_compute_sort_keys`.
                    let mut path = list.path.clone();
                    path.push(child.name.to_string());
                    let ctx = EvaluationContext::new_with_current_and_parent(child, Some(node), path, root);
                    FormulaEvaluator::evaluate_lambda_on_item(&list.sort_by, &ctx, child)
                        .unwrap_or(OverseerValue::Integer(idx as i64))
                })
                .collect()
        };
        if let Some(node) = at_mut(nodes, &list.at) {
            for (child, key) in node.children.iter_mut().zip(keys) {
                child.parameters.insert(marks::UI_SORT_KEY.to_string(), key);
            }
        }
    }
}

// Initialize default values and validate mount nodes across the document tree
fn initialize_and_validate_mount_nodes(nodes: &mut [OverseerNode]) {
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

/// Compute chart plot series by evaluating per-item x/y expressions on a source container.
/// Work out every chart's series.
///
/// Public because a selective resolve calls it outright rather than deciding which charts are
/// affected. A chart's series hangs on its plot children while the dependency is recorded against
/// the chart, so the two do not line up - and a chart drawn from stale numbers is exactly the kind
/// of wrong nobody notices. Measured at about twenty milliseconds on the documents here, against
/// seconds for the full resolve this replaces, so the safe answer is also nearly free.
///
/// Over the document itself rather than a copy of it, the way a pass over formulas is - see
/// `recursively_evaluate_node_formulas_selective`. The copy was nearly all of what this cost, and
/// it runs on every edit.
pub fn compute_chart_series(nodes: &mut Vec<OverseerNode>) {
    let root: *mut [OverseerNode] = nodes.as_mut_slice();
    // SAFETY: `root` is the caller's document, borrowed for as long as this runs, and only this
    // thread has it. What the closure writes is each plot's series, which no boundary is made of.
    unsafe {
        FormulaEvaluator::reading_mounts_over(root as *const [OverseerNode], || {
            let first = root as *mut OverseerNode;
            let mut top = crate::addressing::Level::default();
            for i in 0..root.len() {
                let node_ptr = first.add(i);
                let (mut current_path, mut fresh) = crate::addressing::top_step(&*node_ptr, &mut top);
                let level = if crate::addressing::is_wrapper(&*node_ptr) { &mut top } else { &mut fresh };
                recursively_compute_chart_series(
                    node_ptr,
                    std::ptr::null(),
                    &mut current_path,
                    root as *const [OverseerNode],
                    level,
                );
            }
        })
    }
}

/// The context a plot's lambda is worked out in for one entry it draws: the chart's document,
/// at the entry's place in it.
///
/// Made outright rather than with `EvaluationContext::new_with_current_and_parent`, which works
/// out a node a mount brought in in its own file: the lambdas are the chart's formulas, not the
/// entry's, and a tracker's chart over the people it mounts reads its own `/project/History` for
/// each of them.
fn plotted_entry<'a>(
    item: &'a OverseerNode,
    list: Option<&'a OverseerNode>,
    item_path: Vec<String>,
    document_root: &'a [OverseerNode],
) -> EvaluationContext<'a> {
    EvaluationContext {
        current_node: item,
        parent_node: list,
        document_root,
        node_path: item_path,
        var_bindings: std::collections::HashMap::new(),
    }
}

unsafe fn recursively_compute_chart_series(
    node_ptr: *mut OverseerNode,
    _parent_ptr: *const OverseerNode,
    current_path: &mut Vec<String>,
    // The document being written: read from while a chart's series are worked out, and written
    // to once they are.
    document_root: *const [OverseerNode],
    // Numbers this node's children in the path - see `addressing::Level`.
    level: &mut crate::addressing::Level,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
    use crate::types::OverseerValue;

    // Process chart nodes: collect bounds across plots
    if (*node_ptr).node_type == "chart" {
        // Worked out with nothing written, and written afterwards: the plot, the parameter, and
        // its JSON.
        let mut series_of: Vec<(usize, &'static str, String)> = Vec::new();
        let mut global_min_x: Option<f64> = None;
        let mut global_max_x: Option<f64> = None;
        let mut global_min_y: Option<f64> = None;
        let mut global_max_y: Option<f64> = None;
        {
            let node: &OverseerNode = &*node_ptr;
            let document_root: &[OverseerNode] = &*document_root;
            // Nothing is written until the series are, below, so a filter over a list can be
            // answered from an index of it - see `indexes_while_unchanged`.
            let _indexes = FormulaEvaluator::indexes_while_unchanged();
            // A chart's series is worked out here rather than with the formulas, so it has to say what
            // it is working out or the lists it reads are recorded against nobody - and an edit to a
            // reading would leave the graph it is drawn on showing the old one.
            let _recording = crate::dependencies::WorkingOut::value(&format!(
                "{}#_computed_series",
                current_path.join("/")
            ));
            // The kind as written, as the formula pass worked it out, or worked out here when this
            // runs before it - a kind is a parameter like any, and may be a formula. Read while
            // the series is being worked out, so what the kind reads is recorded against it.
            let per_entry_chart = {
                let params = &node.parameters;
                let kind = match params.get(marks::COMPUTED_KIND).or_else(|| params.get("kind")) {
                    Some(OverseerValue::String(k)) => Some(k.clone()),
                    Some(OverseerValue::Formula(f)) => {
                        let ctx = EvaluationContext::new(current_path.clone(), document_root);
                        match FormulaEvaluator::evaluate_formula(f, &ctx) {
                            Ok(OverseerValue::String(k)) => Some(k),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                kind.is_some_and(|k| matches!(k.to_lowercase().as_str(), "bar" | "pie" | "doughnut"))
            };

            // The document the chart's plots read, and the chart's place in it: for a chart a
            // mount brought in, its own file's frame - see `FormulaEvaluator::reading_mounts_over`
            // - so `source=$(/items/Rarities)` starts from that file's top, as a formula does, and
            // its lambdas are worked out there for each entry - see `plotted_entry`.
            let own = EvaluationContext::new(current_path.clone(), document_root);
            let (document_root, chart_path): (&[OverseerNode], &[String]) = (own.document_root, &own.node_path);

            // Iterate plot children
            for (plot_at, plot) in node.children.iter().enumerate().filter(|(_, c)| c.node_type == "plot") {
                // The series is the plot's, and what it reads is recorded against it too, as well as
                // against the chart's bounds: an edit to an entry it draws reaches the plot.
                let _plot_recording = (!plot.name.is_empty()).then(|| {
                    crate::dependencies::WorkingOut::value(&format!(
                        "{}/{}#{}",
                        current_path.join("/"),
                        plot.name,
                        marks::COMPUTED_SERIES
                    ))
                });
                // Build an evaluation context for source resolution
                let ctx = EvaluationContext::new(chart_path.to_vec(), document_root);
                let picked = |key: &str| plot.parameters.get(key).and_then(crate::entry_picker::lambda_of);

                // Over a list with parts it has not read, the points of the entries it does not
                // hold are had from the summaries of its parts, and the entries it holds are
                // drawn as any - see `FormulaEvaluator::plot_from_summaries`. Tried before the
                // source is worked out below, which would reach past what the list holds and
                // have it read whole.
                let mut from_parts: Vec<(OverseerValue, OverseerValue)> = Vec::new();
                let mut drawn_from_parts = None;
                if let (false, Some(OverseerValue::Formula(f)), Some(x), Some(y)) =
                    (per_entry_chart, plot.parameters.get("source"), picked("x"), picked("y"))
                {
                    match FormulaEvaluator::plot_from_summaries(f, &x, &y, &ctx) {
                        Some(Ok((path, held, points))) => {
                            from_parts = points;
                            drawn_from_parts = Some((path, held));
                        }
                        Some(Err((list, why))) => {
                            if profile_enabled() {
                                eprintln!("[PARTS] {} read whole: {}", list.name, why);
                            }
                            note_missed_under(list);
                        }
                        None => {}
                    }
                }

                // Resolve source: support plain path string OR a processed list via method chain
                enum SourceItems<'a> {
                    FromPath(Vec<String>, &'a OverseerNode),
                    FromList(Vec<String>, Vec<&'a OverseerNode>),
                }
                let source_items: Option<SourceItems> = match plot.parameters.get("source") {
                    _ if drawn_from_parts.is_some() => {
                        drawn_from_parts.take().map(|(path, held)| SourceItems::FromList(path, held))
                    }
                    Some(OverseerValue::String(s)) => resolve_path_from(document_root, chart_path, s)
                        .map(|(p, n)| SourceItems::FromPath(p, n)),
                    Some(OverseerValue::Formula(f)) => {
                        // Try to evaluate to a string path first
                        match FormulaEvaluator::evaluate_formula(f, &ctx) {
                            Ok(OverseerValue::String(s)) => {
                                resolve_path_from(document_root, chart_path, &s)
                                    .map(|(p, n)| SourceItems::FromPath(p, n))
                            }
                            _ => {
                                // Fall back: treat the formula as a list-source expression
                                match FormulaEvaluator::evaluate_list_source_nodes(f, &ctx) {
                                    Ok((p, items)) => Some(SourceItems::FromList(p, items)),
                                    Err(_) => None,
                                }
                            }
                        }
                    }
                    _ => None,
                };

                if let Some(source_items) = source_items {
                    // Prepare item iteration and path seeds
                    let (source_path_vec, items, source_ref_opt): (
                        Vec<String>,
                        Vec<&OverseerNode>,
                        Option<&OverseerNode>,
                    ) = match source_items {
                        SourceItems::FromPath(p, n) => {
                            (p.clone(), n.get_accessible_children(), Some(n))
                        }
                        SourceItems::FromList(p, list) => (p, list, None),
                    };

                    // A bar or a pie draws no series over an axis: a plot reading a list gives
                    // one bar or slice per entry instead, each with the figures its lambdas give
                    // for that entry - see `per_entry_figures`.
                    if per_entry_chart {
                        let figures = per_entry_figures(plot, &items, &source_path_vec, source_ref_opt, document_root);
                        series_of.push((plot_at, marks::COMPUTED_BARS, figures));
                        continue;
                    }
                    let mut series: Vec<(f64, f64)> = Vec::new();
                    let mut draw = |xv: f64, yv: f64| {
                        if xv.is_finite() && yv.is_finite() {
                            global_min_x = Some(global_min_x.map_or(xv, |m| m.min(xv)));
                            global_max_x = Some(global_max_x.map_or(xv, |m| m.max(xv)));
                            global_min_y = Some(global_min_y.map_or(yv, |m| m.min(yv)));
                            global_max_y = Some(global_max_y.map_or(yv, |m| m.max(yv)));
                            series.push((xv, yv));
                        }
                    };

                    // Fetch x/y expressions
                    let (Some(x_src), Some(y_src)) = (picked("x"), picked("y")) else {
                        continue;
                    };

                    for item in items {
                        // Build item path for context
                        let mut item_path = source_path_vec.clone();
                        item_path.push(item.name.to_string());
                        let ctx = plotted_entry(item, source_ref_opt, item_path, document_root);

                        let x_val = FormulaEvaluator::evaluate_lambda_on_item(&x_src, &ctx, item).ok();
                        let y_val = FormulaEvaluator::evaluate_lambda_on_item(&y_src, &ctx, item).ok();

                        if let (Some(xv), Some(yv)) = (to_f64(x_val), to_f64(y_val)) {
                            draw(xv, yv);
                        }
                    }
                    // A list's parts come after the entries it holds, as reading it whole puts
                    // them - see `parts::bring_in`.
                    for (xv, yv) in std::mem::take(&mut from_parts) {
                        if let (Some(xv), Some(yv)) = (to_f64(Some(xv)), to_f64(Some(yv))) {
                            draw(xv, yv);
                        }
                    }

                    // Stored as a JSON string, once nothing is being read.
                    series_of.push((plot_at, marks::COMPUTED_SERIES, series_to_json(&series)));
                }
            }
        }

        let node: &mut OverseerNode = &mut *node_ptr;
        for (plot_at, key, json) in series_of {
            node.children[plot_at]
                .parameters
                .insert(key.to_string(), OverseerValue::String(json));
        }
        // Store computed bounds on the chart
        if let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) =
            (global_min_x, global_max_x, global_min_y, global_max_y)
        {
            node.parameters
                .insert(marks::COMPUTED_X_MIN.to_string(), OverseerValue::Float(xmin));
            node.parameters
                .insert(marks::COMPUTED_X_MAX.to_string(), OverseerValue::Float(xmax));
            node.parameters
                .insert(marks::COMPUTED_Y_MIN.to_string(), OverseerValue::Float(ymin));
            node.parameters
                .insert(marks::COMPUTED_Y_MAX.to_string(), OverseerValue::Float(ymax));
        }
    }

    // Not into a day drawn as a square, whose charts nobody sees - see `DRAWN_BY_STYLE`.
    if drawn_by_style(&*node_ptr) {
        return;
    }
    // Recurse - a wrapper is no step of the path, see `addressing::Level`.
    for idx in 0..(*node_ptr).children.len() {
        let child_ptr: *mut OverseerNode = (*node_ptr).children.as_mut_ptr().add(idx);
        if crate::addressing::is_wrapper(&*child_ptr) {
            recursively_compute_chart_series(child_ptr, node_ptr as *const OverseerNode, current_path, document_root, level);
            continue;
        }
        current_path.push(level.segment(&(*child_ptr).name));
        recursively_compute_chart_series(
            child_ptr,
            node_ptr as *const OverseerNode,
            current_path,
            document_root,
            &mut crate::addressing::Level::default(),
        );
        current_path.pop();
    }

    // Helpers local to this function

    /// The figures of a bar or pie plot reading a list: one `{label, color, amount, limit}` per
    /// entry, in the list's order, as a JSON array.
    ///
    /// Each of the four is either a lambda, worked out on the entry, or a plain value - written,
    /// or worked out once by the formula pass into its `_computed_` shadow - that every entry
    /// shares, such as one colour or one limit for all the bars. An entry whose amount is not a
    /// number is left out; what is drawn of the rest is the page's to decide, as for a plot of
    /// its own.
    fn per_entry_figures(
        plot: &OverseerNode,
        items: &[&OverseerNode],
        source_path: &[String],
        source_ref: Option<&OverseerNode>,
        document_root: &[OverseerNode],
    ) -> String {
        use crate::formula_evaluator::FormulaEvaluator;
        enum Figure {
            Lambda(crate::formula_evaluator::FormulaExpression),
            Shared(Option<OverseerValue>),
        }
        let figure = |key: &str| -> Figure {
            if let Some(OverseerValue::Formula(f)) = plot.parameters.get(key) {
                if f.trim_start().starts_with('|') {
                    if let Ok(parsed) = FormulaEvaluator::parse_lambda(f) {
                        return Figure::Lambda(parsed);
                    }
                    return Figure::Shared(None);
                }
            }
            Figure::Shared(
                plot.parameters
                    .get(&marks::computed_of(key))
                    .or_else(|| plot.parameters.get(key))
                    .filter(|v| !matches!(v, OverseerValue::Formula(_)))
                    .cloned(),
            )
        };
        let (label, color, amount, limit) = (figure("label"), figure("color"), figure("amount"), figure("limit"));

        let mut entries: Vec<serde_json::Value> = Vec::new();
        for item in items {
            let mut item_path = source_path.to_vec();
            item_path.push(item.name.to_string());
            let ctx = plotted_entry(item, source_ref, item_path, document_root);
            let on_entry = |f: &Figure| -> Option<OverseerValue> {
                match f {
                    Figure::Lambda(expr) => FormulaEvaluator::evaluate_parsed_lambda_on_item(expr, &ctx, item).ok(),
                    Figure::Shared(v) => v.clone(),
                }
            };
            let Some(amount) = to_f64(on_entry(&amount)).filter(|a| a.is_finite()) else {
                continue;
            };
            let mut entry = serde_json::Map::new();
            entry.insert("amount".into(), serde_json::json!(amount));
            if let Some(limit) = to_f64(on_entry(&limit)).filter(|l| l.is_finite()) {
                entry.insert("limit".into(), serde_json::json!(limit));
            }
            if let Some(text) = on_entry(&label).as_ref().and_then(to_text) {
                entry.insert("label".into(), serde_json::json!(text));
            }
            if let Some(text) = on_entry(&color).as_ref().and_then(to_text) {
                entry.insert("color".into(), serde_json::json!(text));
            }
            entries.push(serde_json::Value::Object(entry));
        }
        serde_json::Value::Array(entries).to_string()
    }

    fn to_text(v: &OverseerValue) -> Option<String> {
        match v {
            OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => Some(s.clone()),
            OverseerValue::Integer(i) => Some(i.to_string()),
            OverseerValue::Float(f) => Some(f.to_string()),
            OverseerValue::Boolean(b) => Some(b.to_string()),
            _ => None,
        }
    }

    fn to_f64(v: Option<OverseerValue>) -> Option<f64> {
        match v? {
            OverseerValue::Integer(i) => Some(i as f64),
            OverseerValue::Float(f) => Some(f),
            // Accept numeric-looking strings directly
            OverseerValue::String(s) => {
                // Try plain number first
                if let Ok(n) = s.parse::<f64>() {
                    return Some(n);
                }
                // Try a variety of time string forms
                parse_time_string_to_epoch_ms(&s)
            }
            OverseerValue::Timestamp(ts) => {
                // Parse to epoch ms via robust parser
                parse_time_string_to_epoch_ms(&ts)
            }
            OverseerValue::Date(d) => {
                // Treat YYYY-MM-DD as midnight UTC
                let ts = format!("{}T00:00:00Z", d);
                parse_time_string_to_epoch_ms(&ts)
            }
            _ => None,
        }
    }

    // Read the way a formula reads a timestamp, so that a plot and a formula agree on what a
    // text means as an instant.
    fn parse_time_string_to_epoch_ms(s: &str) -> Option<f64> {
        FormulaEvaluator::to_utc(&OverseerValue::String(s.to_string()))
            .map(|dt| dt.timestamp_millis() as f64)
    }

    fn series_to_json(series: &[(f64, f64)]) -> String {
        let mut s = String::from("[");
        for (i, (x, y)) in series.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("[{},{}]", x, y));
        }
        s.push(']');
        s
    }
}

/// Resolve a simple path string from the current node path to a node and return both its path vec and ref.
/// Supports:
/// - Absolute paths starting with '/': resolved from root ("/Root/Child")
/// - Relative paths with optional leading '../'
fn resolve_path_from<'a>(
    document_root: &'a [OverseerNode],
    current_path: &[String],
    path: &str,
) -> Option<(Vec<String>, &'a OverseerNode)> {
    // Build starting path
    let segments: Vec<&str> = path.split('/').collect();
    if path.starts_with('/') {
        // Absolute: first segment is empty, skip it and start from root
        if segments.len() < 2 {
            return None;
        }
        let mut out: Vec<String> = Vec::new();
        // First real segment must match a root node
        let first = segments[1];
        let root = document_root.iter().find(|n| n.name == first)?;
        out.push(first.to_string());
        let mut current = root;
        for seg in &segments[2..] {
            if seg.is_empty() {
                continue;
            }
            current = current.accessible_child(seg)?;
            out.push(seg.to_string());
        }
        Some((out, current))
    } else {
        // Relative: start from current_path, apply '../' hops, then descend
        let mut base: Vec<String> = current_path.to_vec();
        // Remove current node (we want to resolve from the chart node's parent for sibling lookup)
        if !base.is_empty() {
            base.pop();
        }
        let mut idx = 0usize;
        while idx < segments.len() && segments[idx] == ".." {
            if base.is_empty() {
                return None;
            }
            base.pop();
            idx += 1;
        }
        // Resolve base to node
        let mut current = resolve_path_vec_to_node(document_root, &base)?;
        let mut out = base;
        for seg in &segments[idx..] {
            if seg.is_empty() {
                continue;
            }
            current = current.accessible_child(seg)?;
            out.push(seg.to_string());
        }
        Some((out, current))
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
fn freeze_if_it_was_asked_for(node: &mut OverseerNode, asked_where_it_is_new: bool) {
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
fn asks_to_freeze_here(node: &OverseerNode, document_root: &[OverseerNode], current_path: &[String]) -> bool {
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

fn resolve_path_vec_to_node<'a>(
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


/// A node that stands for something happening rather than something on screen.
///
/// Kept in step with `isEventHandlerName` and `isActionName` in the renderer, which say the same
/// thing about the same names. A row template holds these inside a button rather than beside its
/// fields, so in practice this catches nothing - it is here so that a template written the other
/// way does not grow a column with no cells in it.
fn is_event_or_action_name(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(
        n.as_str(),
        "click" | "hold" | "change" | "dblclick"
            | "set" | "inc" | "dec" | "toggle" | "clear" | "clear_list" | "ensure_in_list"
            | "ensure" | "remove" | "append" | "move" | "sort" | "set_now" | "set_now_ts"
            | "activate" | "deactivate"
    )
}

/// Whether a node is hidden by its declaration rather than by a formula.
///
/// The distinction the whole table rests on. `hidden=true` is bookkeeping - a field that exists
/// to be read by other formulas and is never drawn - and it gets no column. `hidden=$(kids == 0)`
/// is a field that is drawn on some rows and not others, and it must get one: without a column of
/// its own the rows that lack it would slide left and stop lining up with the rows that have it.
fn is_always_hidden(node: &OverseerNode) -> bool {
    match node.parameters.get("hidden") {
        Some(OverseerValue::Boolean(b)) => *b,
        Some(OverseerValue::String(s)) => s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn css_size_text(value: &OverseerValue) -> Option<String> {
    match value {
        OverseerValue::CssSize(size) => Some(size.to_string()),
        OverseerValue::String(s) if !s.is_empty() => Some(s.clone()),
        OverseerValue::Integer(i) => Some(format!("{}px", i)),
        _ => None,
    }
}

/// The columns a table draws, read off the entry template.
///
/// It has to come from the template rather than from the rows, for two reasons. A row only shows
/// the fields it currently has, and which those are differs from row to row - a leaf has no
/// percentage, a task with children has no finish button - so no single row knows the full set.
/// And a list with nothing in it has no rows at all, which is exactly when a heading is worth
/// most.
///
/// Each column carries what the renderer needs and nothing else: the field's name, to match a
/// cell to a column; its label, which becomes the heading; its width, which moves from the cell
/// to the column because a percentage on a grid item is a percentage of its own column; whether
/// it takes a line of its own below the rest; whether it is a separator; and where in its cell
/// the field says its value sits (`alignment`), which its heading follows.
///
/// A mark has no name of its own - every one is called `mark` - so two of them in a row would be
/// one column. A mark's column is named by its place among the template's marks instead,
/// `mark#0`, `mark#1`, and the page counts the marks of a row the same way. A separator is a
/// column only while it runs down the row; one laid along it (`layout="horizontal"`) rules a
/// line of its own across the row, as `span="row"` does, and its column takes no room unless it
/// asks for a width: the line it draws sits on the edge between its neighbours.
fn table_columns(template: &OverseerNode) -> String {
    let mut columns = Vec::new();
    let mut marks = 0;
    for child in &template.children {
        if is_event_or_action_name(&child.name)
            || is_always_hidden(child)
            || crate::contexts::is_context(child)
        {
            continue;
        }
        let label = match child.parameters.get("label") {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => String::new(),
        };
        let is_separator = child.node_type == "mark"
            && matches!(
                child.parameters.get("type"),
                Some(OverseerValue::String(s)) if s == "separator"
            );
        let along_the_row =
            is_separator && calculate_effective_layout(child, Some("horizontal")) == "horizontal";
        let width = child
            .parameters
            .get("width")
            .and_then(css_size_text)
            .unwrap_or_else(|| if is_separator { "0px".to_string() } else { String::new() });
        let spans_the_row = along_the_row
            || matches!(
                child.parameters.get("span"),
                Some(OverseerValue::String(s)) if s == "row"
            );
        let name = if child.node_type == "mark" {
            marks += 1;
            format!("mark#{}", marks - 1)
        } else {
            child.name.to_string()
        };
        // A node lifted with `on-top` lies over the row rather than in a column of it.
        if matches!(crate::spellings::param(&child.parameters, "on-top", &["on_top"]), Some(OverseerValue::Boolean(true))) {
            continue;
        }
        // Where a field says its value sits, its heading sits too, so the two line up.
        let align = match child.parameters.get("alignment") {
            Some(OverseerValue::String(s)) if child.node_type != "mark" => s.clone(),
            _ => String::new(),
        };
        columns.push(serde_json::json!({
            "name": name,
            "label": label,
            "width": width,
            "span": spans_the_row,
            "separator": is_separator,
            "align": align,
        }));
    }
    serde_json::to_string(&columns).unwrap_or_else(|_| "[]".to_string())
}

thread_local! {
    /// The templates whose instances `resolve_node_templates` is inside of, innermost last.
    static INSTANTIATING: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The templates `as_a_template` is working out, innermost last.
    static WORKING_OUT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The templates the blocks of the instances `resolve_node_templates` is inside of wrote
    /// onto, innermost last - see `BroughtIn`.
    static BROUGHT_IN: std::cell::RefCell<Vec<BroughtIn>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The templates an instance of another file's node holds that its block wrote onto, as merged,
/// and the file it was made from.
///
/// The base's own references were settled to its file when it was read - see `bases::settle` -
/// so a list of the base, `entry=<Card>`, names `<base.os/Card>`, and finding that in the file
/// gave the base's `Card` as written: what the instance's `- Card { +string extra }` wrote reached
/// `Card` and none of its entries. A template inside the node an instance brings in is the
/// document's own, so while the walk is inside the instance, a reference to one of these finds the
/// merged one. Each pass works from a copy taken before it, where the instance is not made yet, so
/// it is kept here rather than looked for there. Only templates the block wrote onto are kept,
/// which a document that overrides none pays nothing for.
#[derive(Clone)]
struct BroughtIn {
    file: String,
    templates: Vec<OverseerNode>,
}

/// The template the block of an instance the walk is inside of wrote onto, which a reference
/// names - by the base's file and its name, as the base's own references are settled, or by its
/// name alone, as the document names it.
fn brought_in(path: &str) -> Option<OverseerNode> {
    let found = crate::bases::reference(path);
    if found.entry.is_some() {
        return None;
    }
    BROUGHT_IN.with(|stack| {
        let stack = stack.borrow();
        stack.iter().rev().find_map(|instance| {
            let template = instance.templates.iter().find(|t| t.name == found.name)?;
            match &found.file {
                None => Some(template.clone()),
                Some(file) if *file == instance.file || crate::bases::path_of(file) == instance.file => {
                    Some(template.clone())
                }
                Some(_) => None,
            }
        })
    })
}

/// As `bases::find_or_why`, finding first a template an instance the walk is inside of wrote
/// onto - see `BroughtIn` - and refusing a node nothing can be made from, such as a list.
fn find_template_or_why(all_nodes: &[OverseerNode], path: &str) -> Result<Option<OverseerNode>, String> {
    let found = match brought_in(path) {
        Some(found) => Some(found),
        None => crate::bases::find_or_why(all_nodes, path)?,
    };
    match found.as_ref().and_then(|found| crate::bases::why_no_template(all_nodes, path, found)) {
        Some(why) => Err(why),
        None => Ok(found),
    }
}

/// What an instance of another file's node, just made, keeps for the walk inside it: the
/// templates of the base its block wrote onto, as merged - see `BroughtIn`. Each is marked
/// `OVERRIDDEN_TEMPLATE` where it stands, so that an action appending to a list of the instance
/// finds it there - see `ActionExecutor::template_for`.
fn overridden_templates(
    made: &mut OverseerNode,
    base: &OverseerNode,
    written: &[OverseerNode],
    file: &str,
) -> Option<BroughtIn> {
    fn referenced(node: &OverseerNode, file: &str, names: &mut Vec<String>) {
        let mut note = |path: &str| {
            for one in crate::bases::references(path) {
                let found = crate::bases::reference(&one);
                if found.entry.is_none() && found.file.as_deref() == Some(file) && !names.contains(&found.name) {
                    names.push(found.name);
                }
            }
        };
        if let Some(path) = node.template() {
            note(path);
        }
        for value in node.parameters.values() {
            if let OverseerValue::Template(path) = value {
                note(path);
            }
        }
        for child in &node.children {
            referenced(child, file, names);
        }
    }
    fn written_names(nodes: &[OverseerNode], names: &mut std::collections::HashSet<String>) {
        for node in nodes {
            if !node.name.is_empty() {
                names.insert(node.name.to_string());
            }
            written_names(&node.children, names);
        }
    }
    fn mark<'a>(nodes: &'a mut [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        for node in nodes.iter_mut() {
            if node.name == name && node.node_type != "-" {
                node.parameters
                    .insert(marks::OVERRIDDEN_TEMPLATE.to_string(), OverseerValue::Boolean(true));
                return Some(node);
            }
            if let Some(found) = mark(&mut node.children, name) {
                return Some(found);
            }
        }
        None
    }
    let mut names = Vec::new();
    referenced(base, file, &mut names);
    if names.is_empty() {
        return None;
    }
    let mut touched = std::collections::HashSet::new();
    written_names(written, &mut touched);
    let templates: Vec<OverseerNode> = names
        .iter()
        .filter(|name| touched.contains(*name))
        .filter_map(|name| mark(&mut made.children, name).map(|found| plain_template(found.clone())))
        .collect();
    (!templates.is_empty()).then(|| BroughtIn { file: file.to_string(), templates })
}

/// The template a reference names that `instance`, made from another file's node, holds and its
/// block wrote onto, as it stands in the worked-out document - see `BroughtIn`. Nothing for any
/// other node.
pub(crate) fn overridden_in(instance: &OverseerNode, path: &str) -> Option<OverseerNode> {
    let Some(OverseerValue::String(from)) = instance.parameters.get(crate::bases::FROM) else {
        return None;
    };
    let found = crate::bases::reference(path);
    let same_file = match &found.file {
        None => true,
        Some(file) => file == from || crate::bases::path_of(file) == *from,
    };
    if found.entry.is_some() || !same_file {
        return None;
    }
    fn marked<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        nodes.iter().find_map(|node| {
            if node.name == name && node.parameters.contains_key(marks::OVERRIDDEN_TEMPLATE) {
                return Some(node);
            }
            marked(&node.children, name)
        })
    }
    marked(&instance.children, &found.name).map(|node| plain_template(node.clone()))
}

/// All of them at once, as the walk into `instance` kept them - see `BroughtIn`.
fn brought_in_by(instance: &OverseerNode) -> Option<BroughtIn> {
    let Some(OverseerValue::String(file)) = instance.parameters.get(crate::bases::FROM) else {
        return None;
    };
    fn marked(nodes: &[OverseerNode], found: &mut Vec<OverseerNode>) {
        for node in nodes {
            if node.parameters.contains_key(marks::OVERRIDDEN_TEMPLATE) {
                found.push(plain_template(node.clone()));
            } else {
                marked(&node.children, found);
            }
        }
    }
    let mut templates = Vec::new();
    marked(&instance.children, &mut templates);
    (!templates.is_empty()).then(|| BroughtIn { file: file.clone(), templates })
}

/// A node of a made instance as a template to make others from: without the marks that say it was
/// made, as `as_a_template` leaves one.
fn plain_template(mut node: OverseerNode) -> OverseerNode {
    if let Some(OverseerValue::String(original)) = node.parameters.get(marks::ORIGINAL_TYPE) {
        if node.parameters.contains_key(marks::FROM_TEMPLATE) {
            node.node_type = crate::types::Name::new(original);
        }
    }
    node.parameters.retain(|key, _| {
        !matches!(
            key.as_str(),
            marks::OVERRIDDEN_TEMPLATE | marks::FROM_TEMPLATE | marks::EXPLICIT_OVERRIDES | crate::bases::FROM
        )
    });
    node
}

/// A template as what is made from it should get it: when it is itself an instance - `<Thing>
/// Movie { ... }` - a copy of it made from its own template first.
///
/// Each pass works from a copy of the document taken before the pass, where such a template is
/// still only the overrides it wrote, and what was copied from that was never revisited: an entry
/// of `entry=<Movie>` had none of Thing's fields, and a button Movie relabelled had no click. Its
/// bookkeeping as an instance is taken off, so that the copy reads as a plain template of the type
/// it comes down to. A template that comes back round to itself is used as it is written.
pub(crate) fn as_a_template(
    template: OverseerNode,
    path: &str,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> OverseerNode {
    let key = crate::bases::short(path);
    if template.template().is_none() || WORKING_OUT.with(|on| on.borrow().contains(&key)) {
        return template;
    }
    WORKING_OUT.with(|on| on.borrow_mut().push(key));
    let mut worked = template.clone();
    resolve_node_templates(&mut worked, all_nodes, missed);
    WORKING_OUT.with(|on| {
        on.borrow_mut().pop();
    });
    if worked.template().is_some() {
        return template;
    }
    if let Some(OverseerValue::String(original)) = worked.parameters.get(marks::ORIGINAL_TYPE) {
        worked.node_type = crate::types::Name::new(original);
    }
    worked.parameters.retain(|key, _| {
        !marks::is_template_key(key)
            && !matches!(
                key.as_str(),
                marks::ORIGINAL_TYPE
                    | marks::FROM_TEMPLATE
                    | marks::EXPLICIT_OVERRIDES
                    | marks::OVERRIDDEN_TEMPLATE
                    | crate::bases::FROM
            )
    });
    worked
}

// Where the walk of `resolve_node_templates` is, named as an address names it: the steps so far,
// and the names met at each level, for `addressing::Level`. What windows a list a template gave
// needs its address - see `window_the_list`.
thread_local! {
    static WALKED: std::cell::RefCell<(Vec<String>, Vec<crate::addressing::Level>)> =
        const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

/// Step the walk into a node about to be resolved, unless it is a wrapper, which is no step.
fn step_into(node: &OverseerNode) -> bool {
    if crate::addressing::is_wrapper(node) {
        return false;
    }
    WALKED.with(|w| {
        let (trail, levels) = &mut *w.borrow_mut();
        if levels.is_empty() {
            levels.push(crate::addressing::Level::default());
        }
        let segment = levels.last_mut().expect("a level").segment(&node.name);
        trail.push(segment);
        levels.push(crate::addressing::Level::default());
    });
    true
}

fn step_out(stepped: bool) {
    if stepped {
        WALKED.with(|w| {
            let (trail, levels) = &mut *w.borrow_mut();
            trail.pop();
            levels.pop();
        });
    }
}

/// What one reference stacked on a template gives: the parameters and the elements the node it
/// names writes, and the file it was read from, if another.
struct Stacked {
    parameters: Vec<(crate::types::Name, OverseerValue)>,
    children: Vec<OverseerNode>,
    file: Option<String>,
}

/// A template with more stacked on it, and what went wrong on the way: `<Card, Fancy>` is `Card`
/// with what `Fancy` writes merged onto it, and an entry written `- <Catalog/[apple]> { }` is made
/// from its list's template with what that entry writes merged onto it.
pub(crate) struct StackedTemplate {
    pub(crate) template: OverseerNode,
    pub(crate) errors: Vec<String>,
    pub(crate) files: Vec<String>,
}

/// A reference that goes through a mount of the document, written as the place it names in the
/// mount's file: with `mount FOODS (source="foods.os/food_catalog/Catalog")`, `FOODS/Catalog/[apple]`
/// is `foods.os/food_catalog/Catalog/[apple]`. Read from the mount's `source` alone, and never from
/// what the mount holds, which is brought in only after the templates are worked out.
fn through_a_mount(all_nodes: &[OverseerNode], reference: &str) -> Result<String, String> {
    fn mount_named<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        for node in nodes {
            if node.node_type == "mount" {
                if node.name == name {
                    return Some(node);
                }
                continue;
            }
            if let Some(found) = mount_named(&node.children, name) {
                return Some(found);
            }
        }
        None
    }
    let parsed = crate::bases::reference(reference);
    if parsed.file.is_some() || parsed.path.len() < 2 {
        return Ok(reference.to_string());
    }
    let Some(mount) = mount_named(all_nodes, &parsed.path[0]) else {
        return Ok(reference.to_string());
    };
    let Some(OverseerValue::String(source)) = mount.parameters.get("source") else {
        return Err(format!(
            "mount '{}' gives its source by a formula, and a template cannot be named through it",
            mount.name
        ));
    };
    let (file, mut place) = crate::actions::split_mount_source(source);
    // The mount holds the node its source names, so the mount's name stands for what holds that
    // node in its file.
    place.pop();
    place.extend(parsed.path[1..].iter().cloned());
    let mut node = place.join("/");
    if let Some(key) = &parsed.entry {
        node = format!("{}/[{}]", node, key);
    }
    Ok(match file {
        Some(file) => format!("{}/{}", file, node),
        None => node,
    })
}

/// What a list entry writes, as the elements of a block: its own lines, and nothing its list's
/// template gave it. An entry not worked out yet holds exactly that; one that is has it picked
/// out again, each element by what marks it as the entry's own.
fn what_an_entry_writes(entry: &OverseerNode) -> Vec<OverseerNode> {
    fn written(children: &[OverseerNode]) -> Vec<OverseerNode> {
        let mut out = Vec::new();
        for child in children {
            if !child.parameters.contains_key(marks::TEMPLATE_NODE) {
                out.push(child.clone());
                continue;
            }
            // A named element finds its field through unnamed nodes, so what is written inside
            // one is given as though it stood beside it.
            if child.node_type != "list" && is_unnamed(child) {
                out.extend(written(&child.children));
                continue;
            }
            let value = match child.parameters.get("value") {
                Some(value)
                    if matches!(
                        child.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
                        Some(OverseerValue::Boolean(true))
                    ) && child.parameters.get(marks::TEMPLATE_VALUE) != Some(value) =>
                {
                    Some(value.clone())
                }
                _ => None,
            };
            let parameters: Vec<(crate::types::Name, OverseerValue)> = child
                .parameters
                .iter()
                .filter(|(key, value)| {
                    key.as_str() != "value"
                        && !key.starts_with('_')
                        && child.parameters.get(&marks::template_of(key)) != Some(*value)
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let inside = if child.node_type == "list" {
                child
                    .children
                    .iter()
                    .filter(|entry| !is_a_given_entry(entry))
                    .cloned()
                    .collect()
            } else {
                written(&child.children)
            };
            if value.is_none() && parameters.is_empty() && inside.is_empty() {
                continue;
            }
            let mut one = OverseerNode::new_with_type("-".to_string(), Some(child.name.to_string()));
            for (key, value) in parameters {
                one.parameters.insert(key, value);
            }
            if let Some(value) = value {
                one.parameters.insert("value".to_string(), value);
                one.set_raw_value_literal(child.raw_value_literal().map(str::to_string));
            }
            one.children = inside;
            out.push(one);
        }
        out
    }
    if entry.node_type == "-" {
        entry.children.clone()
    } else {
        written(&entry.children)
    }
}

/// What a stacked reference gives. `Ok(None)` when it names a node of the document that is not
/// there.
fn what_is_stacked(
    reference: &str,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> Result<Option<Stacked>, String> {
    let reference = through_a_mount(all_nodes, reference)?;
    let parsed = crate::bases::reference(&reference);
    let file = parsed.file.as_deref().map(crate::bases::path_of);
    let own = |parameters: &crate::types::Params, with_value: bool| -> Vec<(crate::types::Name, OverseerValue)> {
        parameters
            .iter()
            .filter(|(key, _)| !key.starts_with('_') && (with_value || key.as_str() != "value"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    if parsed.entry.is_some() {
        let Some((entry, entry_template)) = crate::bases::find_entry_or_why(all_nodes, &parsed)? else {
            return Ok(None);
        };
        let mut holder = OverseerNode::new_with_type("-".to_string(), None);
        holder.children = what_an_entry_writes(&entry);
        // An element the entry writes with a dash has the type its own list's template gives
        // it, which matters for one the template it is stacked on has no field for.
        if let Some(path) = entry_template {
            if let Some(template) = crate::bases::find(all_nodes, &path) {
                let template = as_a_template(template, &path, all_nodes, missed);
                infer_dash_types_from_template(&mut holder, &template);
            }
        }
        return Ok(Some(Stacked {
            parameters: own(&entry.parameters, false),
            children: holder.children,
            file,
        }));
    }
    let Some(template) = find_template_or_why(all_nodes, &reference)? else {
        return Ok(None);
    };
    let template = as_a_template(template, &reference, all_nodes, missed);
    Ok(Some(Stacked {
        parameters: own(&template.parameters, true),
        children: template.children,
        file,
    }))
}

/// A template with each of `stack` merged onto it in turn, as an instance's own block is merged:
/// a named element finds the field of its name and gives it its value and the parameters it
/// states, and one that matches nothing is added. What comes out is one template, and an
/// instance of it tells what it inherited from what it wrote exactly as with any other: nothing
/// the stack gave is the instance's own, so none of it is written back with the instance.
///
/// A reference that cannot be had is said in `errors`, and the rest are still applied.
pub(crate) fn with_stacked(
    template: &OverseerNode,
    stack: &[String],
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> StackedTemplate {
    fn as_read_nowhere(node: &mut OverseerNode) {
        node.source_snapshot = None;
        node.set_source_id(None);
        node.set_source_fingerprint(None);
        node.leading_blank_lines = 0;
        node.param_order.clear();
        node.authored_dash = false;
        node.set_child_original_index(None);
        for child in node.children.iter_mut() {
            as_read_nowhere(child);
        }
    }
    fn as_given(children: &mut [OverseerNode]) {
        for (position, child) in children.iter_mut().enumerate() {
            for mark in [
                marks::WRITTEN_AT,
                marks::WRITTEN_UP,
                marks::EXPLICIT_CHILD_OVERRIDE,
            ] {
                child.parameters.remove(mark);
            }
            child.set_child_original_index(Some(position));
            as_given(&mut child.children);
        }
    }
    let mut made = StackedTemplate {
        template: template.clone(),
        errors: Vec::new(),
        files: Vec::new(),
    };
    for reference in stack {
        let stacked = match what_is_stacked(reference, all_nodes, missed) {
            Ok(Some(stacked)) => stacked,
            Ok(None) => {
                made.errors.push(format!("no '{}' to stack", reference));
                continue;
            }
            Err(why) => {
                // The file is kept all the same: one missing now is read once it is there.
                if let Ok(through) = through_a_mount(all_nodes, reference) {
                    if let Some(file) = crate::bases::reference(&through).file {
                        made.files.push(crate::bases::path_of(&file));
                    }
                }
                made.errors.push(why);
                continue;
            }
        };
        if let Some(file) = stacked.file {
            if !made.files.contains(&file) {
                made.files.push(file);
            }
        }
        for (key, value) in stacked.parameters {
            made.template.parameters.insert(key, value);
        }
        let mut children = stacked.children;
        // Merged without where they were read from: the fields stay the template's, text and
        // all, and only what they hold changes.
        for child in children.iter_mut() {
            as_read_nowhere(child);
        }
        merge_node(&mut made.template, &children, all_nodes);
    }
    as_given(&mut made.template.children);
    made
}

/// What is stacked on the list's template for one entry, `- <Catalog/[apple]> { }`, as written.
pub(crate) fn stack_of_entry(entry: &OverseerNode) -> Option<Vec<String>> {
    match entry.parameters.get(crate::bases::STACKED) {
        Some(OverseerValue::Template(stack)) | Some(OverseerValue::String(stack)) => {
            Some(crate::bases::references(stack)).filter(|stack| !stack.is_empty())
        }
        _ => None,
    }
}

/// Says on a node made from a stack what could not be had of it, and which files it was read
/// from - for `bases::held`, which works the document out again when one of them changes.
pub(crate) fn note_the_stack(node: &mut OverseerNode, errors: &[String], files: &[String]) {
    if !errors.is_empty() {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(errors.join("; ")),
        );
    }
    if files.is_empty() {
        return;
    }
    let mut from: Vec<String> = match node.parameters.get(crate::bases::FROM) {
        Some(OverseerValue::String(from)) => from.lines().map(str::to_string).collect(),
        _ => Vec::new(),
    };
    for file in files {
        if !from.contains(file) {
            from.push(file.clone());
        }
    }
    node.parameters.insert(
        crate::bases::FROM.to_string(),
        OverseerValue::String(from.join("\n")),
    );
}

/// Resolves templates for a single node and its children: a list's entries, a grid's or a
/// calendar's cells, the node itself when it is an instance of a template, and then everything
/// under it.
/// Returns true if any progress was made in this pass, and adds to `missed` the name of each
/// template it was asked for and could not find.
fn resolve_node_templates(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    let mut local_progress = false;

    // Out of view: neither this nor anything under it is instantiated. Returning before the
    // recursion is what makes the saving real - a day left out holds its own list of meals.
    if not_worked_out(node) {
        return false;
    }

    debug_resolver!(
        "[RESOLVER] Resolving node: {} (type: {})",
        node.name,
        node.node_type
    );

    if node.node_type == "list" && make_list_entries(node, all_nodes, missed) {
        local_progress = true;
    }
    if matches!(node.node_type.as_str(), "grid" | "array") && make_grid_cells(node, all_nodes, missed) {
        local_progress = true;
    }
    if node.node_type == "calendar" && make_calendar_cells(node, all_nodes, missed) {
        local_progress = true;
    }
    let mut brought_in = None;
    let instantiating = make_instance(node, all_nodes, missed, &mut brought_in);
    if instantiating.is_some() {
        local_progress = true;
    }

    // Recursively process children
    if let Some(key) = &instantiating {
        INSTANTIATING.with(|above| above.borrow_mut().push(key.clone()));
    }
    let bringing_in = brought_in.is_some();
    if let Some(brought_in) = brought_in {
        BROUGHT_IN.with(|stack| stack.borrow_mut().push(brought_in));
    }
    for child in node.children.iter_mut() {
        let stepped = step_into(child);
        if resolve_node_templates(child, all_nodes, missed) {
            local_progress = true;
        }
        step_out(stepped);
    }
    if instantiating.is_some() {
        INSTANTIATING.with(|above| {
            above.borrow_mut().pop();
        });
    }
    if bringing_in {
        BROUGHT_IN.with(|stack| {
            stack.borrow_mut().pop();
        });
    }

    debug_resolver!(
        "[RESOLVER] Finished resolving node: {} (final type: {}) - progress: {}",
        node.name,
        node.node_type,
        local_progress
    );
    local_progress
}

/// Makes the entries of a list from its `entry=`, a template or a field type, and says whether
/// any of them changed.
fn make_list_entries(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    // Before anything is made from the template, so an entry kept in a part is made as one
    // written in the document is - see `parts`. A list with a window reads only as much as
    // that needs, and one a template gave is windowed here - see `window_the_list`. Not in a
    // template being made ready to copy, which is at no address of the document.
    let address = WALKED.with(|w| w.borrow().0.join("/"));
    let windowed = window_of(node).is_some();
    if windowed && WORKING_OUT.with(|on| on.borrow().is_empty()) {
        if !WINDOWED.with(|w| w.borrow().contains(&address)) {
            let trail: Vec<String> = address.split('/').map(str::to_string).collect();
            window_the_list(node, all_nodes, &trail);
        }
    } else {
        crate::parts::bring_in(node, &address, None, &[]);
    }
    // A list asked to draw as a table needs its column set worked out before anything else,
    // while the template is in reach. Done first so that nothing here is holding a borrow on
    // the parameters being written to.
    let wants_a_table = matches!(
        node.parameters.get("view"),
        Some(OverseerValue::String(view)) if view == "table"
    );
    if wants_a_table {
        let template_path = match node.parameters.get("entry") {
            Some(OverseerValue::Template(path)) => Some(path.clone()),
            _ => None,
        };
        if let Some(path) = template_path {
            if let Some(template_node) = find_template_or_why(all_nodes, &path).ok().flatten() {
                let template_node = as_a_template(template_node, &path, all_nodes, missed);
                let columns = table_columns(&template_node);
                node.parameters
                    .insert(marks::COLUMNS.to_string(), OverseerValue::String(columns));
            }
        }
    }

    match node.parameters.get("entry").cloned() {
        Some(OverseerValue::Template(template_path)) => {
            make_entries_from_template(node, &template_path, all_nodes, missed)
        }
        Some(OverseerValue::String(type_name)) => make_entries_of_type(node, &type_name),
        _ => false,
    }
}

/// Makes each entry of a list from the list's template, `<../Task>`, `<Task>` or `<base.os/Task>`
/// for one of another file, and says whether any of them changed. A template that is not there
/// yet is named in `missed`, to be tried again on the next pass.
fn make_entries_from_template(
    node: &mut OverseerNode,
    template_path: &str,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    let reference = crate::bases::reference(template_path);
    let found = find_template_or_why(all_nodes, template_path);
    if let Err(why) = &found {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(why.clone()),
        );
    }
    let found = found
        .ok()
        .flatten()
        .map(|template_node| as_a_template(template_node, template_path, all_nodes, missed));
    let Some(template_node) = found else {
        // One in another file is there or not whatever this document comes to hold.
        if reference.file.is_none() {
            missed.push(reference.name.clone());
        }
        return false;
    };
    // What the parts it has not read are made from, for their summaries.
    crate::partsums::keep_template(node, &template_node);
    let style = style_of(node);
    let mut progress = false;
    let mut resolved_children = Vec::with_capacity(node.children.len());
    // The template's copy is made once for all the entries when there are two or more to make,
    // and only once one needs it: a list of one entry or none gains nothing from sharing.
    let to_make = node
        .children
        .iter()
        .filter(|item| !not_worked_out(item) && item.node_type == "-")
        .take(2)
        .count();
    let mut shared_copy: Option<Vec<OverseerNode>> = None;
    for (idx, list_item) in node.children.iter().enumerate() {
        // Out of view: kept exactly as it was written, with no template copied onto it and
        // nothing under it touched. This is where the window earns most of what it saves - the
        // guard in `resolve_node_templates` only stops the walk from *descending* into such an
        // entry, and a list instantiates its own children here rather than by walking into them.
        if not_worked_out(list_item) || list_item.node_type != "-" {
            resolved_children.push(list_item.clone());
            continue;
        }
        // An entry with more stacked on the list's template is made from the two together - see
        // `with_stacked`.
        let stacked = stack_of_entry(list_item)
            .map(|stack| with_stacked(&template_node, &stack, all_nodes, missed));
        let template = stacked.as_ref().map_or(&template_node, |stacked| &stacked.template);
        let copy = if stacked.is_none() && to_make > 1 {
            Some(shared_copy.get_or_insert_with(|| template_copy(&template_node)).as_slice())
        } else {
            None
        };
        let mut made = OverseerNode {
            name: entry_name(list_item, &template.name, idx),
            ..Default::default()
        };
        if !list_item.children.is_empty() {
            made.parameters = list_item.parameters.clone();
            instantiate(&mut made, template, Made::Entry(&style), copy);
            if write_entry_block(&mut made, list_item, all_nodes, missed) {
                progress = true;
            }
        } else if let Some(value) = list_item.parameters.get("value") {
            made.parameters.insert("value".to_string(), value.clone());
            instantiate(&mut made, template, Made::Value(&style), copy);
            keep_its_own_text(&mut made, list_item);
        } else {
            instantiate(&mut made, template, Made::Entry(&style), copy);
            keep_its_own_text(&mut made, list_item);
        }
        infer_dash_types_from_template(&mut made, template);
        if let Some(stacked) = &stacked {
            note_the_stack(&mut made, &stacked.errors, &stacked.files);
            if let Some(stack) = list_item.parameters.get(crate::bases::STACKED) {
                made.parameters
                    .insert(crate::bases::STACKED.to_string(), stack.clone());
            }
        }
        resolved_children.push(made);
    }
    // Only claim progress if this actually changed something. Rebuilding a templated list
    // produces the same children once it has settled, and reporting that as progress meant the
    // enclosing loop could never converge - every document containing a templated list ran the
    // full ten passes, every time it was resolved.
    if node.children != resolved_children {
        node.children = resolved_children;
        progress = true;
    }
    progress
}

/// Gives `made` the entry's own text, rather than its template's: what it wrote is given back from
/// it, as an instance's is - see `file_ops::rewrite_written` - and what stands beside it is found
/// by where it was read. An entry that wrote nothing, `- { }`, was read somewhere too.
fn keep_its_own_text(made: &mut OverseerNode, list_item: &OverseerNode) {
    if let Some(snap) = list_item
        .source_snapshot
        .as_ref()
        .filter(|snap| matches!(snap.origin, crate::types::SnapshotOrigin::Parsed))
    {
        made.source_snapshot = Some(snap.clone());
        made.set_source_fingerprint(list_item.source_fingerprint());
        made.source_key = list_item.source_key;
    }
}

/// Merges what an entry wrote in its block, `- { ... }`, into `made`, its copy of the template,
/// and says whether an instance inside it was made on the way.
fn write_entry_block(
    made: &mut OverseerNode,
    list_item: &OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    // Placed after the children the entry writes, whose places the parser gave them.
    for (place, child) in made.children.iter_mut().enumerate() {
        child.set_child_original_index(Some(place));
    }
    // The walk is at the list here, and steps into the entry only once every entry is made:
    // stepped into for the instances it expands, and put back as it was.
    let walked = WALKED.with(|w| w.borrow().clone());
    let stepped = step_into(made);
    let progress = expand_unnamed_instances(made, all_nodes, missed);
    step_out(stepped);
    WALKED.with(|w| *w.borrow_mut() = walked);
    merge_node(made, &list_item.children, all_nodes);
    keep_its_own_text(made, list_item);
    for written in list_item.children.iter() {
        if let Some(child) = made.children.iter_mut().find(|c| c.name == written.name) {
            propagate_override_metadata(written, child);
        }
    }
    progress
}

/// Carries what an entry's block wrote onto the field it was merged into, down through its
/// children: that its value was written there, and where.
fn propagate_override_metadata(src: &OverseerNode, dst: &mut OverseerNode) {
    // If source was dash-authored and has a simple value override, mark destination
    if src.authored_dash && src.parameters.contains_key("value") {
        dst.authored_dash = true;
    }
    if src.parameters.contains_key("value") {
        // Remove template value marker so serializer treats it as explicit
        dst.parameters.remove(marks::TEMPLATE_VALUE);
        dst.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
    }
    if let Some(idx) = src.child_original_index() {
        dst.set_child_original_index(Some(idx));
    }
    for child_src in &src.children {
        if let Some(child_dst) = dst.children.iter_mut().find(|c| c.name == child_src.name) {
            propagate_override_metadata(child_src, child_dst);
        }
    }
}

/// Gives each entry of a list of a field type, `entry=string`, that type, and says whether any
/// of them changed.
fn make_entries_of_type(node: &mut OverseerNode, type_name: &str) -> bool {
    let style = style_of(node);
    let mut resolved_children = Vec::with_capacity(node.children.len());
    for (idx, list_item) in node.children.iter().enumerate() {
        let value = match list_item.parameters.get("value") {
            Some(value) if !not_worked_out(list_item) => value,
            _ => {
                resolved_children.push(list_item.clone());
                continue;
            }
        };
        // The entry as it was read, given the list's type - not a new node in its place. A new
        // one had no source to be written back from, so the list could not be replayed as
        // written and every entry came out at the list's own depth, and the gap after the list
        // went. It never showed while the parser dropped these values, because an entry with no
        // value was kept as it was.
        let mut resolved_item = list_item.clone();
        resolved_item.node_type = crate::types::Name::new(type_name);
        resolved_item.parameters.insert("value".to_string(), value.clone());
        // Named the way `append` names the ones it adds, rather than every entry answering to
        // `-`: an address has to tell them apart.
        resolved_item.name = entry_name(list_item, type_name, idx);
        if list_item.source_snapshot.is_none() {
            resolved_item.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
        }
        resolved_children.push(resolved_item);
    }
    if node.children != resolved_children {
        node.children = resolved_children;
        return true;
    }
    false
}

/// What an entry of a list is called: the name it was given, else `<Template>__n` by its place,
/// counted from 1 - the name `append` gives the ones it adds.
fn entry_name(entry: &OverseerNode, template: &str, place: usize) -> crate::types::Name {
    if entry.name.is_empty() || entry.name == "-" {
        format!("{}__{}", template, place + 1).into()
    } else {
        entry.name.clone()
    }
}

/// The indent and the newline a node was written with, for what is made under it with no text
/// of its own.
type Style = (Option<String>, Option<String>);

fn style_of(node: &OverseerNode) -> Style {
    node.source_snapshot
        .as_ref()
        .map(|snap| (snap.indent_unit().map(str::to_string), snap.newline().map(str::to_string)))
        .unwrap_or((None, None))
}

/// What `instantiate` makes.
#[derive(Clone, Copy)]
enum Made<'a> {
    /// A list entry written with a block, `- { ... }` or `- { }`. It is made new: it takes its
    /// template's source snapshot, or one in the list's style when the template has none.
    Entry(&'a Style),
    /// A list entry written as a value alone, `- "a"`, made new as an entry is. It is given
    /// neither the template's children nor the marks of what the template gave: the writer
    /// writes an entry as its value alone only while nothing says it was made from a template.
    Value(&'a Style),
    /// An instance, `<Card> one { ... }`. It keeps the source snapshot it was read with, and each
    /// child of the template that has none is given one in the instance's style.
    Instance,
}

/// Makes `made` a copy of `template` with what it wrote over it: the one step behind every list
/// entry and every instance made from a template. `made` comes with its name and the parameters
/// it wrote. It leaves with the template's name as its type, the template's parameters under its
/// own, each the template gave marked `_template_<key>`, and copies of the template's children
/// marked as the template's - so the writer leaves out whatever was not written. The children
/// it wrote are the caller's to merge in.
///
/// `copy` is the template's children as `template_copy` makes them, when the caller makes many
/// nodes from the same template and has made it once for all of them.
fn instantiate(made: &mut OverseerNode, template: &OverseerNode, kind: Made, copy: Option<&[OverseerNode]>) {
    let marked = !matches!(kind, Made::Value(_));
    made.node_type = crate::types::Name::new(&template.name);
    let written = std::mem::take(&mut made.parameters);
    let mut parameters = crate::types::Params::new();
    for (key, value) in &template.parameters {
        // What laying the template out put on it is laying out's to work out for the made node,
        // where it sits. Copied, a template laid out before the node was made - one a step of a
        // calendar makes a day's meals from, or the second working out of an open - left its own
        // layout on the node as the template's, where one made before layout has none.
        if is_layout_mark(key) {
            continue;
        }
        parameters.insert(key.clone(), value.clone());
        // After the parameter, so the mark is a bit beside it rather than a copy of its value.
        if marked {
            parameters.insert(marks::template_of(key), value.clone());
        }
    }
    for (key, value) in &written {
        // Nor what laying it out as written put on it: an entry of a day kept as written, or of a
        // list a square sets aside, is laid out as a dash, a field with a label beside it.
        if is_layout_mark(key) {
            continue;
        }
        parameters.remove(&marks::template_of(key));
        parameters.insert(key.clone(), value.clone());
    }
    // What the template was, a div say, so it is drawn and read as one.
    parameters.insert(
        marks::ORIGINAL_TYPE.to_string(),
        OverseerValue::String(template.node_type.to_string()),
    );
    if marked {
        parameters.insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
        made.children = match copy {
            Some(copy) => copy.to_vec(),
            None => {
                let mut children = template.children.clone();
                for child in children.iter_mut() {
                    mark_as_template_copy(child);
                }
                children
            }
        };
    }
    made.parameters = parameters;
    if let Made::Entry(style) | Made::Value(style) = kind {
        made.is_hierarchy_transparent = template.is_hierarchy_transparent;
        made.adopt_template_snapshot(template);
        if made.source_snapshot.is_none() {
            made.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
            // The children are marked as the template's before they come here, so the snapshots
            // just made for them are made the template's too, as marking them after did.
            for child in made.children.iter_mut() {
                snapshots_as_template_clones(child);
            }
        }
    }
    if let Made::Instance = kind {
        let style = style_of(made);
        for child in made.children.iter_mut().filter(|c| c.source_snapshot.is_none()) {
            child.synthesize_snapshot_with_style_recursive(style.0.clone(), style.1.clone());
        }
    }
}

/// The template's children as each node made from it holds them: copies marked as the template's,
/// with their parameters shared - see `Params::share` - so that every node made from this copy
/// shares them rather than holding them over again. Made once for a list's entries, which are
/// thousands of copies of the same few dozen nodes in a large catalogue.
fn template_copy(template: &OverseerNode) -> Vec<OverseerNode> {
    fn share(node: &mut OverseerNode) {
        node.parameters.share();
        for child in node.children.iter_mut() {
            share(child);
        }
    }
    let mut children = template.children.clone();
    for child in children.iter_mut() {
        mark_as_template_copy(child);
        share(child);
    }
    children
}

/// What `mark_template_child_recursive` does to the snapshots of a node and of everything under it.
fn snapshots_as_template_clones(node: &mut OverseerNode) {
    if let Some(existing_snapshot) = node.source_snapshot.clone() {
        let fingerprint = existing_snapshot.fingerprint;
        node.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing_snapshot));
        node.set_source_fingerprint(Some(fingerprint));
    }
    for child in node.children.iter_mut() {
        snapshots_as_template_clones(child);
    }
}

/// Marks a fresh copy of what a template holds as the template's, and clears the marks of an
/// override it carried from the template: only what the copy's own instance writes sets them.
pub(crate) fn mark_as_template_copy(node: &mut OverseerNode) {
    mark_template_child_recursive(node);
    node.parameters.remove(marks::EXPLICIT_CHILD_OVERRIDE);
}

/// Makes `node` from its template when it is an instance of one, `<Colorful> Instance { ... }`:
/// a copy of the template with the instance's own block merged onto it. Gives the template's key
/// when it was made, for the walk into its children.
fn make_instance(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
    brought_in: &mut Option<BroughtIn>,
) -> Option<String> {
    let template_path = node.template()?.to_string();
    let template_path = &template_path;
    let reference = crate::bases::reference(template_path);
    let template_name = reference.name.as_str();
    let key = crate::bases::short(template_path);
    // An instance the template's own text holds, of a template already being copied above it,
    // would be copied again inside every copy, without end. One the document wrote is finite
    // however deep it goes, so only the first kind is refused.
    let copied_from_template_text = node.parameters.contains_key(marks::TEMPLATE_NODE);
    let found = if copied_from_template_text
        && INSTANTIATING.with(|above| above.borrow().contains(&key))
    {
        Err(format!("'{}' holds an instance of itself", template_name))
    } else {
        find_template_or_why(all_nodes, template_path)
    };
    if let Err(why) = &found {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(why.clone()),
        );
    }
    let found = found
        .ok()
        .flatten()
        .map(|template_node| as_a_template(template_node, template_path, all_nodes, missed));
    // `<Card, Fancy>`: what follows the first is stacked on it - see `with_stacked`.
    let (_, stack) = crate::bases::first_and_stacked(template_path);
    let mut stack_errors = Vec::new();
    let mut stack_files = Vec::new();
    let found = found.map(|template_node| {
        if stack.is_empty() {
            return template_node;
        }
        let made = with_stacked(&template_node, &stack, all_nodes, missed);
        stack_errors = made.errors;
        stack_files = made.files;
        made.template
    });
    let instantiating = found.as_ref().map(|_| key);
    if let Some(template_node) = found {
        let instance_children = std::mem::take(&mut node.children);
        instantiate(node, &template_node, Made::Instance, None);
        // Preserve the original template path for serialization (<T> I { ... })
        node.parameters.insert(
            marks::TEMPLATE_ORIGIN.to_string(),
            OverseerValue::Template(template_path.clone()),
        );
        if !instance_children.is_empty() {
            // Taken from the children in their order: this list is stored on the node and read
            // back by the serializer, so an order that varied between runs (as a HashMap's keys
            // once did here) would make resolving the same document twice produce two different
            // results.
            let override_names: Vec<String> =
                instance_children.iter().map(|o| o.name.to_string()).collect();
            // Record explicit override names on the instance for serializer to consult
            node.parameters.insert(
                marks::EXPLICIT_OVERRIDES.to_string(),
                OverseerValue::String(override_names.join(",")),
            );
            // Under the instance's own key, as the walk into its children will be.
            if let Some(key) = &instantiating {
                INSTANTIATING.with(|above| above.borrow_mut().push(key.clone()));
            }
            // Progress is claimed whatever this expands, as the instance itself is made. The walk
            // is put back as it was afterwards, as `write_entry_block` does: what the expansion
            // stepped into it met at this level, and the walk into the children that follows met
            // each of them a second time, as `Days#1` - a calendar in an unnamed card of a base
            // worked its range out at an address that is not there.
            let walked = WALKED.with(|w| w.borrow().clone());
            expand_unnamed_instances(node, all_nodes, missed);
            WALKED.with(|w| *w.borrow_mut() = walked);
            if instantiating.is_some() {
                INSTANTIATING.with(|above| {
                    above.borrow_mut().pop();
                });
            }
            merge_node(node, &instance_children, all_nodes);
            if let Some(file) = &reference.file {
                let file = crate::bases::path_of(file);
                *brought_in = overridden_templates(node, &template_node, &instance_children, &file);
            }
        }

        infer_dash_types_from_template(node, &template_node);

        // Important: clear template reference so this instance isn't reprocessed in subsequent
        // passes. Without this, later passes would treat inherited template children as explicit
        // overrides.
        node.set_template(None);
    } else if reference.file.is_none() && node.parameters.get(crate::bases::ERROR).is_none() {
        missed.push(template_name.to_string());
    }
    // Whether the copy was made or not: a base missing now is to be read again once it is there.
    if let Some(file) = &reference.file {
        node.parameters.insert(
            crate::bases::FROM.to_string(),
            OverseerValue::String(crate::bases::path_of(file)),
        );
    }
    note_the_stack(node, &stack_errors, &stack_files);
    instantiating
}

pub use crate::marks::GRID_MADE;

/// A grid's size, `columns` by `rows`, when both are whole numbers above 0. An array is a grid
/// of one row, `length` long.
pub fn grid_size(node: &OverseerNode) -> Option<(usize, usize)> {
    let size = |key: &str| match node.parameters.get(key) {
        Some(OverseerValue::Integer(n)) if *n > 0 => Some(*n as usize),
        _ => None,
    };
    if node.node_type == "array" {
        return Some((size("length")?, 1));
    }
    Some((size("columns")?, size("rows")?))
}

/// The value a field of a plain type holds before anything is written to it.
fn empty_value_of(type_name: &str) -> OverseerValue {
    match type_name {
        "int" => OverseerValue::Integer(0),
        "float" => OverseerValue::Float(0.0),
        "bool" | "checkbox" => OverseerValue::Boolean(false),
        _ => OverseerValue::String(String::new()),
    }
}

/// Fills a grid with its cells: `columns` x `rows` copies of its `entry=`, named `A1`, `B1`, ...
/// row by row, with what the grid's block writes matched onto them by name, as an instance's
/// block is matched onto its template. So a grid is an instance of a template made of its cells:
/// only what the block wrote is saved, and a cell set since is written into the block as
/// `- C5 { ... }`, as an instance's inherited field is.
///
/// An array is made the same way, as one row: its elements are named by the column letters
/// alone, `A`, `B`, ...
///
/// Returns whether it made them. A template not there yet is waited for, as a list waits.
fn make_grid_cells(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    if node.parameters.contains_key(GRID_MADE) {
        return false;
    }
    let refuse = |node: &mut OverseerNode, why: String| {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        node.parameters
            .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
        true
    };
    let kind = node.node_type.clone();
    let array = kind == "array";
    let Some((columns, rows)) = grid_size(node) else {
        let why = if array {
            format!("array '{}' needs length=, a whole number above 0", node.name)
        } else {
            format!("grid '{}' needs columns= and rows=, each a whole number above 0", node.name)
        };
        return refuse(node, why);
    };
    let cell = match cell_of_entry(node, all_nodes, missed) {
        Err(why) => return refuse(node, why),
        Ok(None) => return false,
        Ok(Some(cell)) => cell_made_ready(node, &cell),
    };
    let mut cells = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for column in 0..columns {
            let name = if array {
                crate::addressing::element_name(column)
            } else {
                crate::addressing::cell_name(column, row)
            };
            cells.push(named(&cell, name));
        }
    }

    let written = std::mem::take(&mut node.children);
    let outside: Vec<&str> = written
        .iter()
        .map(|w| w.name.as_str())
        .filter(|name| {
            !crate::addressing::place_in(&kind, name)
                .is_some_and(|(column, row)| column < columns && row < rows)
        })
        .collect();
    if !outside.is_empty() {
        let why = if array {
            format!(
                "array '{}' is {} long, and has no element {}",
                node.name,
                columns,
                outside.join(", ")
            )
        } else {
            format!(
                "grid '{}' is {} by {}, and has no cell {}",
                node.name,
                columns,
                rows,
                outside.join(", ")
            )
        };
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
    }
    node.children = cells;
    node.parameters
        .insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
    node.parameters
        .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    if !written.is_empty() {
        let names: Vec<String> = written.iter().map(|w| w.name.to_string()).collect();
        node.parameters.insert(
            marks::EXPLICIT_OVERRIDES.to_string(),
            OverseerValue::String(names.join(",")),
        );
        merge_node(node, &written, all_nodes);
    }
    true
}

/// What every cell of a grid, an array or a calendar is made from: a copy of its `entry=`, a
/// template or a field type. `Ok(None)` while the template is not there yet, which is waited for
/// as a list waits; `Err` says why there is nothing to make cells from.
fn cell_of_entry(
    node: &OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> Result<Option<OverseerNode>, String> {
    match node.parameters.get("entry").cloned() {
        Some(OverseerValue::Template(path)) => match find_template_or_why(all_nodes, &path)? {
            None => {
                if crate::bases::reference(&path).file.is_none() {
                    missed.push(crate::bases::reference(&path).name.clone());
                }
                Ok(None)
            }
            Some(found) => {
                let template = as_a_template(found, &path, all_nodes, missed);
                let mut cell = template.clone();
                cell.adopt_template_snapshot(&template);
                cell.node_type = crate::types::Name::new(&template.name);
                cell.parameters.insert(
                    marks::ORIGINAL_TYPE.to_string(),
                    OverseerValue::String(template.node_type.to_string()),
                );
                Ok(Some(cell))
            }
        },
        Some(OverseerValue::String(type_name)) if crate::bases::is_type(&type_name) => {
            let mut cell = OverseerNode::new_with_type(type_name.clone(), None);
            cell.parameters
                .insert("value".to_string(), empty_value_of(&type_name));
            Ok(Some(cell))
        }
        _ => Err(format!(
            "{} '{}' needs entry=, a template or a field type",
            node.node_type, node.name
        )),
    }
}

/// One cell of `node`, named `name`, made from `cell` as `cell_of_entry` gave it: something the
/// template gave, and so not saved until something is set in it.
fn one_cell(node: &OverseerNode, cell: &OverseerNode, name: String) -> OverseerNode {
    named(&cell_made_ready(node, cell), name)
}

/// A copy of a cell made ready by `cell_made_ready`, named `name`.
fn named(ready: &OverseerNode, name: String) -> OverseerNode {
    let mut one = ready.clone();
    one.name = name.into();
    one
}

/// A cell of `node` as `one_cell` makes it, but for its name - made once for all the cells of a
/// grid or a calendar, each then a copy of it, rather than marked through again for each: a year
/// of days cost a walk of the whole template per day.
fn cell_made_ready(node: &OverseerNode, cell: &OverseerNode) -> OverseerNode {
    let (indent_unit, newline) = style_of(node);
    let mut one = cell.clone();
    one.is_hierarchy_transparent = false;
    mark_as_template_copy(&mut one);
    if one.source_snapshot.is_none() {
        one.synthesize_snapshot_with_style_recursive(indent_unit, newline);
    }
    one
}

pub use crate::marks::CALENDAR_RANGE;
pub use crate::marks::IN_VIEW;
pub use crate::marks::DRAWN_BY_STYLE;

/// Whether this is a day drawn by its style alone - see `DRAWN_BY_STYLE`.
pub fn drawn_by_style(node: &OverseerNode) -> bool {
    matches!(node.parameters.get(DRAWN_BY_STYLE), Some(OverseerValue::Boolean(true)))
}

/// Sets the lists of a day drawn as a square aside as written, `day` being its calendar's address
/// and its own name - or, without one, takes them back for making as any other day's.
///
/// A square is coloured by a few fields of its day, and a day's lists - the meals of a food
/// tracker - were most of what making a year of squares cost: an entry made from its template for
/// each, and a document grown by all of them to be kept and sent. A list set aside is left as the
/// day wrote it, as a day out of view is, and walked past by everything that walks the document. A
/// read going into one brings the day in, and the document is worked out again with the day made
/// whole - see `note_reached`; one by address, from the server, wants the day, and so never finds
/// it a square.
fn set_lists_aside(children: &mut [OverseerNode], day: Option<(&str, &str)>) {
    for child in children.iter_mut() {
        if child.node_type == "list" {
            match day {
                Some((calendar, name)) => {
                    child
                        .parameters
                        .insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(calendar.to_string()));
                    child
                        .parameters
                        .insert(BROUGHT_IN_WITH.to_string(), OverseerValue::String(name.to_string()));
                }
                None => {
                    if child.parameters.remove(BROUGHT_IN_WITH).is_some() {
                        child.parameters.remove(NOT_WORKED_OUT);
                    }
                }
            }
        } else {
            set_lists_aside(&mut child.children, day);
        }
    }
}

/// Whether a calendar draws its days as a year, each a square of its style.
fn draws_a_year(calendar: &OverseerNode) -> bool {
    matches!(calendar_param(calendar, "view", "layout"), Some(OverseerValue::String(s)) if s.trim().eq_ignore_ascii_case("year"))
}

/// What a calendar writes under its parameter's name, or else under the old one it is still read
/// by (see `spellings.rs`).
pub fn calendar_param<'a>(calendar: &'a OverseerNode, name: &str, old: &str) -> Option<&'a OverseerValue> {
    calendar.parameters.get(name).or_else(|| calendar.parameters.get(old))
}

/// The most days a calendar shows at once: ten years. A range wider than that is a mistake, and
/// would make a cell for every one of its days.
const LONGEST_RANGE: i64 = 3660;

/// The date a parameter of a calendar holds - written, or worked out at the calendar's place.
fn calendar_date(
    node: &OverseerNode,
    key: &str,
    path: &[String],
    root: &[OverseerNode],
) -> Result<Option<chrono::NaiveDate>, String> {
    let Some(value) = node.parameters.get(key) else { return Ok(None) };
    let value = match value {
        OverseerValue::Formula(formula) => {
            let context = crate::formula_evaluator::EvaluationContext::new_with_current(node, path.to_vec(), root);
            crate::formula_evaluator::FormulaEvaluator::evaluate_formula(formula, &context)
                .map_err(|_| format!("calendar '{}': {}= could not be worked out", node.name, key))?
        }
        other => other.clone(),
    };
    let text = match &value {
        OverseerValue::Date(s) | OverseerValue::Timestamp(s) | OverseerValue::String(s) => s.trim().to_string(),
        _ => String::new(),
    };
    text.get(..10)
        .and_then(crate::addressing::date_of)
        .map(Some)
        .ok_or_else(|| format!("calendar '{}': {}= is not a date", node.name, key))
}

/// The day a calendar's weeks start on, as the nearest `week_start` says it, counted from Monday.
///
/// Read as a formula reading the name would, at the calendar's place: a document's own
/// `context week_start` on the way up is met there. The calendar is made while its template is
/// copied, before the copies of the contexts are put in, so where nothing on the way up says it
/// the environment's is taken - the settings', settled, else the day the page reported.
fn calendar_week_start(node: &OverseerNode, path: &[String], root: &[OverseerNode]) -> Result<u32, String> {
    let context = crate::formula_evaluator::EvaluationContext::new_with_current(node, path.to_vec(), root);
    let said = match crate::formula_evaluator::FormulaEvaluator::evaluate_formula(crate::environment::WEEK_START, &context) {
        Ok(OverseerValue::String(said)) if said == crate::environment::SYSTEM => crate::environment::first_weekday().to_string(),
        Ok(OverseerValue::String(said)) => said,
        _ => crate::environment::week_start(),
    };
    crate::environment::a_day(&said)
        .and_then(|day| crate::environment::DAYS.iter().position(|d| *d == day))
        .map(|at| at as u32)
        .ok_or_else(|| format!("calendar '{}': week_start is a day of the week, not '{}'", node.name, said))
}

/// The first and the last day a calendar shows: `from=` and `to=`, or the `period=` - a `day`, a
/// `week` from the `week_start` (see `calendar_week_start`), a `month` or a `year` - that holds
/// `at=`, today when it says nothing.
/// `from=` and `to=` each win over what the period would give.
pub fn calendar_range(
    node: &OverseerNode,
    path: &[String],
    root: &[OverseerNode],
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
    use chrono::Datelike;
    let from = calendar_date(node, "from", path, root)?;
    let to = calendar_date(node, "to", path, root)?;
    let span = match calendar_param(node, "period", "span") {
        Some(OverseerValue::String(s)) => Some(s.trim().to_string()),
        Some(_) => return Err(format!("calendar '{}': period= is day, week, month or year", node.name)),
        None => None,
    };
    let spanned = match span.as_deref() {
        None => None,
        Some(span) => {
            let at = match calendar_date(node, "at", path, root)? {
                Some(at) => at,
                None => crate::formula_evaluator::FormulaEvaluator::pinned_now()
                    .with_timezone(&chrono::Local)
                    .date_naive(),
            };
            let first = match span {
                "day" => at,
                "week" => {
                    let start = calendar_week_start(node, path, root)?;
                    let back = (at.weekday().num_days_from_monday() + 7 - start) % 7;
                    at - chrono::Duration::days(back as i64)
                }
                "month" => at.with_day(1).expect("every month has a first"),
                "year" => chrono::NaiveDate::from_ymd_opt(at.year(), 1, 1).expect("every year has a first"),
                other => {
                    return Err(format!(
                        "calendar '{}': period= is day, week, month or year, not {}",
                        node.name, other
                    ))
                }
            };
            let last = match span {
                "day" => at,
                "week" => first + chrono::Duration::days(6),
                "month" => {
                    let (year, month) = if at.month() == 12 { (at.year() + 1, 1) } else { (at.year(), at.month() + 1) };
                    chrono::NaiveDate::from_ymd_opt(year, month, 1).expect("a month") - chrono::Duration::days(1)
                }
                _ => chrono::NaiveDate::from_ymd_opt(at.year(), 12, 31).expect("every year has a last"),
            };
            Some((first, last))
        }
    };
    let (from, to) = match (from, to, spanned) {
        (Some(from), Some(to), _) => (from, to),
        (from, to, Some((first, last))) => (from.unwrap_or(first), to.unwrap_or(last)),
        _ => {
            return Err(format!(
                "calendar '{}' needs from= and to=, or period=",
                node.name
            ))
        }
    };
    if to < from {
        return Err(format!("calendar '{}': to= is before from=", node.name));
    }
    if (to - from).num_days() >= LONGEST_RANGE {
        return Err(format!(
            "calendar '{}' shows more than {} days",
            node.name, LONGEST_RANGE
        ));
    }
    Ok((from, to))
}

/// The range as `CALENDAR_RANGE` holds it.
fn said_range(range: &Result<(chrono::NaiveDate, chrono::NaiveDate), String>) -> String {
    match range {
        Ok((from, to)) => format!("{}..{}", from, to),
        Err(why) => why.clone(),
    }
}

pub use crate::marks::VIEW_OF;
pub use crate::marks::VIEW_AT;
pub use crate::marks::IN_VIEW_OF;
pub use crate::marks::VIEW_PARAMETER;

/// The address `of=` names, from the view at `address` - see `named_address`.
fn view_target_address(view: &OverseerNode, address: &str, root: &[OverseerNode]) -> Option<String> {
    named_address(view, "of", address, root)
}

/// The address a parameter of the node at `address` names - a calendar's `of=` or `events=`:
/// `../Days` from the node's place, as a formula's path steps over named nodes only; `/log/Days`
/// from the nearest ancestor holding `log`; a bare `Days` on the node and then up through its
/// ancestors. Nothing for an address no node is at.
fn named_address(node: &OverseerNode, parameter: &str, address: &str, root: &[OverseerNode]) -> Option<String> {
    let said = match node.parameters.get(parameter) {
        Some(OverseerValue::String(s)) => s.trim().to_string(),
        _ => return None,
    };
    let at: Vec<&str> = address.split('/').filter(|s| !s.is_empty()).collect();
    let exists = |candidate: &str| crate::addressing::find(root, candidate).is_some();
    let joined = |prefix: &[&str], rest: &str| {
        if prefix.is_empty() { rest.to_string() } else { format!("{}/{}", prefix.join("/"), rest) }
    };
    if let Some(anchored) = said.strip_prefix('/') {
        let first = anchored.split('/').next().unwrap_or("");
        return (0..at.len())
            .rev()
            .map(|end| (joined(&at[..end], first), joined(&at[..end], anchored)))
            .find(|(holder, _)| exists(holder))
            .map(|(_, target)| target)
            .filter(|target| exists(target));
    }
    if said.starts_with("..") || said.starts_with("./") || said == "." {
        let mut steps: Vec<&str> = at.clone();
        for step in said.split('/').filter(|s| !s.is_empty()) {
            match step {
                "." => {}
                ".." => {
                    steps.pop()?;
                }
                other => steps.push(other),
            }
        }
        let target = steps.join("/");
        return exists(&target).then_some(target);
    }
    (0..=at.len())
        .rev()
        .map(|end| joined(&at[..end], &said))
        .find(|target| exists(target))
}

/// Whether anything in the document is a view, asked before walking it with addresses.
fn holds_a_view(nodes: &[OverseerNode]) -> bool {
    nodes
        .iter()
        .any(|n| (n.node_type == "calendar" && n.parameters.contains_key("of")) || holds_a_view(&n.children))
}

pub use crate::marks::EVENTS_OF;
pub use crate::marks::EVENTS_PROBLEM;

/// Marks each calendar with `events=` with the address of the list it names, `_events_of`, for
/// the page to draw that list's entries over the days, or says why it cannot: the name is no list,
/// or neither the calendar nor the list says `start=`. Worked out with the document's shape, as
/// the addresses are; the page reads the entries' days itself.
pub fn mark_calendar_events(nodes: &mut [OverseerNode]) {
    fn holds_events(nodes: &[OverseerNode]) -> bool {
        nodes
            .iter()
            .any(|n| (n.node_type == "calendar" && n.parameters.contains_key("events")) || holds_events(&n.children))
    }
    if !holds_events(nodes) {
        return;
    }
    // Found by address over the tree as it stands, then put on each calendar by which node it is:
    // the walk reads the tree, and nothing changes it in between.
    let mut found: std::collections::HashMap<*const OverseerNode, Result<String, String>> = std::collections::HashMap::new();
    crate::addressing::walk(nodes, &mut |address, node| {
        if node.node_type != "calendar" || !node.parameters.contains_key("events") {
            return;
        }
        let target = named_address(node, "events", address, nodes);
        let list = target.as_deref().and_then(|at| crate::addressing::find(nodes, at)).filter(|t| t.node_type == "list");
        let said_start = |n: &OverseerNode| matches!(n.parameters.get("start"), Some(OverseerValue::String(s)) if !s.trim().is_empty());
        let result = match (list, target) {
            (Some(list), Some(at)) if said_start(node) || said_start(list) => Ok(at),
            (Some(_), _) => Err(format!("calendar '{}': events= needs start= on the calendar or the list", node.name)),
            _ => Err(format!("calendar '{}': events= names no list", node.name)),
        };
        found.insert(node as *const OverseerNode, result);
    });
    fn put(nodes: &mut [OverseerNode], found: &std::collections::HashMap<*const OverseerNode, Result<String, String>>) {
        for node in nodes.iter_mut() {
            if node.node_type == "calendar" {
                match found.get(&(node as *const OverseerNode)) {
                    Some(Ok(at)) => {
                        node.parameters.insert(EVENTS_OF.to_string(), OverseerValue::String(at.clone()));
                        node.parameters.remove(EVENTS_PROBLEM);
                    }
                    Some(Err(why)) => {
                        node.parameters.remove(EVENTS_OF);
                        node.parameters.insert(EVENTS_PROBLEM.to_string(), OverseerValue::String(why.clone()));
                    }
                    None => {
                        node.parameters.remove(EVENTS_OF);
                        node.parameters.remove(EVENTS_PROBLEM);
                    }
                }
            }
            put(&mut node.children, found);
        }
    }
    put(nodes, &found);
}

/// The views of the calendar at `target`, each with its address.
fn views_of<'a>(target: &str, root: &'a [OverseerNode]) -> Vec<(String, &'a OverseerNode)> {
    if !holds_a_view(root) {
        return Vec::new();
    }
    let mut views = Vec::new();
    // Into only what holds a view: asked of a calendar every time a write is settled, and naming
    // every node of a food tracker to find its three views was a third of a second.
    crate::addressing::walk_into(root, &|_, node| holds_a_view(&node.children), &mut |address, node| {
        if node.node_type == "calendar"
            && node.parameters.contains_key("of")
            && !not_worked_out(node)
            && view_target_address(node, address, root).as_deref() == Some(target)
        {
            views.push((address.to_string(), node));
        }
    });
    views
}

/// A view's range, worked out at its own place.
fn view_range(
    view: &OverseerNode,
    address: &str,
    root: &[OverseerNode],
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
    let path = crate::addressing::name_path(root, address)
        .unwrap_or_else(|| address.split('/').map(str::to_string).collect());
    calendar_range(view, &path, root)
}

/// What `CALENDAR_RANGE` holds for a calendar: its range, and the range of each of its views, which
/// it makes cells for too - so a view's range moving makes the calendar it shows again.
fn calendar_said(node: &OverseerNode, address: &str, path: &[String], root: &[OverseerNode]) -> String {
    let mut said = said_range(&calendar_range(node, path, root));
    if !node.parameters.contains_key("of") {
        for (view_address, view) in views_of(address, root) {
            said.push_str(&format!("; {}={}", view_address, said_range(&view_range(view, &view_address, root))));
        }
    }
    said
}

/// The parameters a view's own `entry=` gives the days it shows, over those of the template the
/// calendar's days are made from: the view's `entry=` is a template made from that one, and only
/// what it sets differently is read - `<Day> HeatDay (background-color=$(...))` colours the days
/// of one view alone. Nothing for a view that names no `entry=`. A template not made from the
/// calendar's, or one adding fields of its own, is said as a problem on the view. The contexts it
/// declares are no fields: they are drawn on the days of that view alone - see `contexts`.
fn view_parameters(
    view: &OverseerNode,
    target: &OverseerNode,
    root: &[OverseerNode],
) -> Result<Vec<(crate::types::Name, OverseerValue)>, String> {
    let Some((own, days)) = view_template(view, target, root)? else { return Ok(Vec::new()) };
    let mut given: Vec<(crate::types::Name, OverseerValue)> = own
        .parameters
        .iter()
        .filter(|(key, value)| {
            !key.starts_with('_') && key.as_str() != "value" && days.parameters.get(key.as_str()) != Some(*value)
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    given.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(given)
}

/// A view's own `entry=` template and the one the days of the calendar it shows are made from,
/// for what the view gives its days over theirs - see `view_parameters`. Nothing for a view that
/// names no `entry=`, or names the days' own.
pub fn view_template(
    view: &OverseerNode,
    target: &OverseerNode,
    root: &[OverseerNode],
) -> Result<Option<(OverseerNode, OverseerNode)>, String> {
    let Some(entry) = view.parameters.get("entry") else { return Ok(None) };
    let not_made_from = || {
        format!(
            "calendar '{}': its entry= is to be a template made from the entry= of '{}'",
            view.name, target.name
        )
    };
    let (OverseerValue::Template(own_path), Some(OverseerValue::Template(days_path))) = (entry, target.parameters.get("entry")) else {
        return Err(not_made_from());
    };
    let days_name = crate::bases::reference(days_path).name;
    if crate::bases::short(own_path) == crate::bases::short(days_path) {
        return Ok(None);
    }
    let own = crate::bases::find_or_why(root, own_path)?.ok_or_else(not_made_from)?;
    let days = crate::bases::find_or_why(root, days_path)?.ok_or_else(not_made_from)?;
    // Up its chain of templates, as written or as made: a template made from another names it,
    // and once copied is typed by it.
    let mut base = own.clone();
    let mut made_from = false;
    for _ in 0..16 {
        let next = match base.template() {
            Some(path) => crate::bases::reference(path).name,
            None if base.parameters.contains_key(marks::ORIGINAL_TYPE) => base.node_type.to_string(),
            None => break,
        };
        if next == days_name {
            made_from = true;
            break;
        }
        match crate::bases::find_or_why(root, &next).ok().flatten() {
            Some(found) => base = found,
            None => break,
        }
    }
    if !made_from {
        return Err(not_made_from());
    }
    let fields: std::collections::HashSet<&str> = days.children.iter().map(|c| c.name.as_str()).collect();
    let added: Vec<&str> = own
        .children
        .iter()
        .filter(|c| !crate::contexts::is_context(c))
        .map(|c| c.name.as_str())
        .filter(|name| !name.is_empty() && !fields.contains(name))
        .collect();
    if !added.is_empty() {
        return Err(format!(
            "calendar '{}': its entry= styles the days of '{}' and adds no fields, not {}",
            view.name,
            target.name,
            added.join(", ")
        ));
    }
    Ok(Some((own, days)))
}

/// Settles a view - a calendar with `of=` - which holds no cells: the calendar it shows makes
/// them, for its own range and every view's, and marks each with the views it is in view for -
/// see `make_calendar_cells`. Here the view's own range is worked out, and what is wrong with
/// it said: an `of=` that names no calendar, or names another view; days written in its own
/// block; an `entry=` that is no template made from the days'.
///
/// Returns whether it changed anything.
fn make_calendar_view(node: &mut OverseerNode, address: &str, path: &[String], all_nodes: &[OverseerNode]) -> bool {
    let range = calendar_range(node, path, all_nodes);
    let said = said_range(&range);
    let target_address = view_target_address(node, address, all_nodes);
    let target = target_address
        .as_deref()
        .and_then(|at| crate::addressing::find(all_nodes, at))
        .filter(|t| t.node_type == "calendar");
    // One that found none last time looks again once there is one: a view and its calendar inherited
    // together are met before the calendar is made, and a range that never moves, `today()`'s,
    // left the view saying that it names none.
    let shows_days = target.is_some_and(|target| !target.parameters.contains_key("of"));
    if node.parameters.contains_key(GRID_MADE)
        && matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
        && (node.parameters.contains_key(VIEW_OF) || !shows_days)
    {
        return false;
    }
    let mut problems = Vec::new();
    if let Err(why) = &range {
        problems.push(why.clone());
    }
    match target {
        None => problems.push(format!("calendar '{}': of= names no calendar", node.name)),
        Some(target) if target.parameters.contains_key("of") => problems.push(format!(
            "calendar '{}' shows '{}', which shows another calendar's days itself",
            node.name, target.name
        )),
        Some(target) => {
            if let Err(why) = view_parameters(node, target, all_nodes) {
                problems.push(why);
            }
        }
    }
    if !node.children.is_empty() {
        problems.push(format!(
            "calendar '{}' shows the days of another and holds none of its own",
            node.name
        ));
    }
    match (target, &target_address) {
        (Some(target), Some(at)) if !target.parameters.contains_key("of") => {
            node.parameters.insert(VIEW_OF.to_string(), OverseerValue::String(at.clone()));
        }
        _ => {
            node.parameters.remove(VIEW_OF);
        }
    }
    node.parameters.insert(VIEW_AT.to_string(), OverseerValue::String(address.to_string()));
    if problems.is_empty() {
        node.parameters.remove(crate::bases::ERROR);
    } else {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(problems.join("; ")));
    }
    node.parameters.insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    node.parameters.insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
    true
}

/// Fills a calendar with its cells: one for each day in view and one for each day its block
/// wrote, made from its `entry=` and named by the date, `2026-11-04`, in date order. As a grid's,
/// a cell is an instance's inherited field: only what the block wrote is saved, and a cell set
/// since is written into the block. Unlike a grid's, every date is a cell the calendar may hold -
/// the range is only what is in view - so a day written outside it is kept with nothing said, and
/// only a name that is no date is a problem.
///
/// The range may be a formula - `today()`, a date a button steps - so it is worked out here, at
/// the calendar's place in the document, and the calendar is made again whenever what it gives
/// moves: the days now in view are added, and of the cells already there those written or set are
/// kept, with any held or reached; the rest, copies of the template for days no longer in view,
/// go, so that a calendar holds what it would have opened with.
/// Not in a template being made ready to copy, which is at no address of the document: each copy
/// is made where it lands.
///
/// Returns whether it changed anything.
fn make_calendar_cells(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    if !WORKING_OUT.with(|on| on.borrow().is_empty()) {
        return false;
    }
    let address = WALKED.with(|w| w.borrow().0.join("/"));
    let path = crate::addressing::name_path(all_nodes, &address)
        .unwrap_or_else(|| address.split('/').map(str::to_string).collect());
    if node.parameters.contains_key("of") {
        return make_calendar_view(node, &address, &path, all_nodes);
    }
    let range = calendar_range(node, &path, all_nodes);
    let said = calendar_said(node, &address, &path, all_nodes);
    let made = node.parameters.contains_key(GRID_MADE);
    if made
        && matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
        && !wakes_a_day(node, &address)
    {
        return false;
    }
    let cell = match cell_of_entry(node, all_nodes, missed) {
        Err(why) => {
            node.parameters
                .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
            node.parameters
                .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
            node.parameters
                .insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
            return true;
        }
        Ok(None) => return false,
        Ok(Some(cell)) => cell_made_ready(node, &cell),
    };
    // Each view's days, with what its own `entry=` gives them - see `make_calendar_view`.
    type View = (String, Option<(chrono::NaiveDate, chrono::NaiveDate)>, Vec<(crate::types::Name, OverseerValue)>, bool);
    let views: Vec<View> = views_of(&address, all_nodes)
        .into_iter()
        .map(|(at, view)| {
            let range = view_range(view, &at, all_nodes).ok();
            let given = view_parameters(view, node, all_nodes).unwrap_or_default();
            (at, range, given, draws_a_year(view))
        })
        .collect();
    let days_of = |range: &(chrono::NaiveDate, chrono::NaiveDate)| {
        let (from, to) = *range;
        from.iter_days().take_while(move |day| *day <= to)
    };
    let mut wanted: std::collections::BTreeSet<chrono::NaiveDate> = std::collections::BTreeSet::new();
    if let Ok(own) = &range {
        wanted.extend(days_of(own));
    }
    for (_, view_range, _, _) in &views {
        if let Some(view_range) = view_range {
            wanted.extend(days_of(view_range));
        }
    }
    // And a day an interaction is about - the server reading or writing a day nobody wrote, out
    // of view - made as an action's `calendar_day_cell` would, so that it can be reached at all.
    // It is kept and not drawn: the range below says it is out of view.
    let asked_for = days_wanted_of(&address);
    wanted.extend(asked_for.iter().copied());
    // A written day that no range holds, and that nothing reaches, is kept as it was written: no
    // template copied onto it and no formula of it worked out, as an entry out of a list's window.
    // A history grows a day at a time and is read a few days at a time, and working out every day
    // ever written on every read made the food tracker's reads grow with its history. A formula
    // that reads such a day - `at(date)`, a total over the days - reaches it, and the document is
    // worked out again with it made - see `note_reached`.
    let kept_as_written = |child: &OverseerNode| {
        crate::addressing::date_of(&child.name).is_some_and(|day| !wanted.contains(&day))
            && !is_held(&address, &child.name)
    };
    let in_view: Vec<chrono::NaiveDate> = wanted.iter().copied().collect();
    if made {
        // A day kept as written that is now in view, or reached, is made a cell like any other.
        let (woken, kept): (Vec<OverseerNode>, Vec<OverseerNode>) = std::mem::take(&mut node.children)
            .into_iter()
            .partition(|c| not_worked_out(c) && !kept_as_written(c));
        // A day nobody wrote or set that no range holds now is let go: it is a copy of the
        // template, and a fresh open would not have made it. Kept, a calendar held across days
        // gained a cell for every day it was held, and one whose clock went back kept every day
        // after the new today.
        let written_names: std::collections::HashSet<&str> = match node.parameters.get(marks::EXPLICIT_OVERRIDES) {
            Some(OverseerValue::String(names)) => names.split(',').collect(),
            _ => std::collections::HashSet::new(),
        };
        let kept: Vec<OverseerNode> = kept
            .into_iter()
            .filter(|c| {
                let Some(day) = crate::addressing::date_of(&c.name) else { return true };
                wanted.contains(&day)
                    || written_names.contains(c.name.as_str())
                    || not_worked_out(c)
                    || is_held(&address, &c.name)
                    || set_or_written(c)
            })
            .collect();
        node.children = kept;
        let held: std::collections::HashSet<chrono::NaiveDate> = node
            .children
            .iter()
            .filter_map(|c| crate::addressing::date_of(&c.name))
            .collect();
        for day in &in_view {
            if !held.contains(day) && !woken.iter().any(|w| w.name == crate::addressing::date_name(*day)) {
                let one = named(&cell, crate::addressing::date_name(*day));
                node.children.push(one);
            }
        }
        // Merged where the block wrote it, as the first make would have - the writer gives the
        // block back by those places.
        for mut written in woken {
            written.parameters.remove(NOT_WORKED_OUT);
            written.parameters.remove(IN_VIEW);
            written.parameters.retain(|key, _| !key.starts_with(IN_VIEW_OF));
            let place = written_here(&written).unwrap_or(0);
            let mut one = named(&cell, written.name.to_string());
            merge_into_field(&mut one, &written, all_nodes);
            mark_written(&mut one, place, 0);
            node.children.push(one);
        }
    } else {
        let written = std::mem::take(&mut node.children);
        let mut days: std::collections::BTreeSet<chrono::NaiveDate> = in_view.iter().copied().collect();
        days.extend(
            written
                .iter()
                .filter(|w| !kept_as_written(w))
                .filter_map(|w| crate::addressing::date_of(&w.name)),
        );
        node.children = days
            .into_iter()
            .map(|day| named(&cell, crate::addressing::date_name(day)))
            .collect();
        node.parameters
            .insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
        if !written.is_empty() {
            let names: Vec<String> = written.iter().map(|w| w.name.to_string()).collect();
            node.parameters.insert(
                marks::EXPLICIT_OVERRIDES.to_string(),
                OverseerValue::String(names.join(",")),
            );
            // A day kept as written has no cell to merge into, and is kept as the block wrote it.
            merge_node(node, &written, all_nodes);
            for day in node.children.iter_mut() {
                if !day.parameters.contains_key(marks::TEMPLATE_NODE) && kept_as_written(day) {
                    day.parameters
                        .insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(address.clone()));
                }
            }
        }
    }
    // Days in date order; what is no day, kept from the block, after them as it was written.
    node.children
        .sort_by_key(|c| crate::addressing::date_of(&c.name).map_or((1, None), |day| (0, Some(day))));
    let (first, last) = match &range {
        Ok((from, to)) => (Some(*from), Some(*to)),
        Err(_) => (None, None),
    };
    let own_year = draws_a_year(node);
    for child in node.children.iter_mut() {
        if let Some(day) = crate::addressing::date_of(&child.name) {
            let seen = first.is_some_and(|f| f <= day) && last.is_some_and(|l| day <= l);
            child.parameters.insert(IN_VIEW.to_string(), OverseerValue::Boolean(seen));
            child.parameters.retain(|key, _| {
                !key.starts_with(IN_VIEW_OF)
                    && !key.starts_with(VIEW_PARAMETER)
                    && !key.strip_prefix(marks::COMPUTED_PREFIX).is_some_and(|k| k.starts_with(VIEW_PARAMETER))
            });
            // Whether a year draws the day as a square, and whether anything draws it in full.
            let (mut as_square, mut in_full) = (seen && own_year, seen && !own_year);
            for (at, view_range, given, year) in &views {
                let seen = view_range.is_some_and(|(f, l)| f <= day && day <= l);
                child
                    .parameters
                    .insert(format!("{}{}", IN_VIEW_OF, at), OverseerValue::Boolean(seen));
                if seen {
                    as_square |= *year;
                    in_full |= !*year;
                    for (key, value) in given {
                        child
                            .parameters
                            .insert(format!("{}{}@{}", VIEW_PARAMETER, at, key), value.clone());
                    }
                }
            }
            let held = is_held(&address, &child.name);
            if as_square && !in_full && !asked_for.contains(&day) && !held {
                child.parameters.insert(DRAWN_BY_STYLE.to_string(), OverseerValue::Boolean(true));
                let name = child.name.clone();
                set_lists_aside(&mut child.children, Some((&address, &name)));
                child.parameters.remove(READS_NOTED);
            } else {
                child.parameters.remove(DRAWN_BY_STYLE);
                set_lists_aside(&mut child.children, None);
                // A day worked out in full, in view or not: what reads it from outside is what
                // the next working out guesses it will reach - the day shown now among the
                // grid's after a step to another. Worked out only because it is held, it is one
                // the guess woke - see `Guessing`.
                if not_worked_out(child) {
                    child.parameters.remove(READS_NOTED);
                } else {
                    let only_held = held && !in_full && !asked_for.contains(&day);
                    note_reads_of(child, &address, only_held);
                }
            }
        }
    }
    let not_days: Vec<&str> = node
        .children
        .iter()
        .map(|c| c.name.as_str())
        .filter(|name| crate::addressing::date_of(name).is_none())
        .collect();
    let mut problems = Vec::new();
    if let Err(why) = &range {
        problems.push(why.clone());
    }
    if !not_days.is_empty() {
        problems.push(format!(
            "calendar '{}' holds days, and {} is none",
            node.name,
            not_days.join(", ")
        ));
    }
    if problems.is_empty() {
        node.parameters.remove(crate::bases::ERROR);
    } else {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(problems.join("; ")),
        );
    }
    node.parameters
        .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    node.parameters
        .insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
    true
}

/// Whether this is a mark laying a document out puts on a node - see `resolve_layout_parameters`.
fn is_layout_mark(key: &str) -> bool {
    key == marks::EFFECTIVE_LAYOUT || key == marks::LABEL_LAYOUT || key == marks::EFFECTIVE_ALIGNMENT
}

/// Lets a calendar a base gave go back to unmade, before a document's block writes days into it.
///
/// The base's calendar arrives made, its days copies of the template for the range the base
/// worked out - none, when the range is a formula of the base's that did not work out there. The
/// days the block wrote then had no cell to be merged into and were added bare, and the calendar,
/// made already, was not made again: a written day held only what it wrote. Unmade, the calendar
/// is made with the block's days as one the document wrote itself.
fn unmake_calendar(calendar: &mut OverseerNode) {
    if calendar.parameters.remove(GRID_MADE).is_none() {
        return;
    }
    calendar.parameters.remove(CALENDAR_RANGE);
    calendar.parameters.remove(marks::FROM_TEMPLATE);
    calendar.parameters.remove(marks::EXPLICIT_OVERRIDES);
    calendar
        .children
        .retain(|day| crate::addressing::date_of(&day.name).is_none() || set_or_written(day));
}

/// Whether a calendar's cell, or anything in it, was written in the block or set since it was
/// made: what a calendar keeps of a day that has left its range - see `make_calendar_cells`.
fn set_or_written(cell: &OverseerNode) -> bool {
    [marks::WRITTEN_AT, marks::FREEZE_PENDING, marks::EXPLICIT_OVERRIDES, marks::EXPLICIT_CHILD_OVERRIDE]
        .iter()
        .any(|mark| cell.parameters.contains_key(mark))
        || cell.children.iter().any(set_or_written)
}

/// Whether a calendar keeps as written, or draws by its style alone, a day that is held or wanted
/// now, and so has to be made again for it - see `make_calendar_cells`.
fn wakes_a_day(node: &OverseerNode, address: &str) -> bool {
    if !node.children.iter().any(|c| not_worked_out(c) || drawn_by_style(c)) {
        return false;
    }
    let wanted = days_wanted_of(address);
    node.children.iter().any(|c| {
        (not_worked_out(c) || drawn_by_style(c))
            && (is_held(address, &c.name)
                || crate::addressing::date_of(&c.name).is_some_and(|day| wanted.contains(&day)))
    })
}

/// The cell of a day a calendar has none for - one out of view nobody wrote, which an action
/// names to set - made from the calendar's entry, for `add_calendar_day` to put in. Made while the
/// document is only read, so that the caller need not copy it to hold the calendar mutably while
/// the entry's template is looked up elsewhere in it.
pub fn calendar_day_cell(calendar: &OverseerNode, day: &str, root: &[OverseerNode]) -> Option<OverseerNode> {
    crate::addressing::date_of(day)?;
    if calendar.children.iter().any(|c| c.name == day) {
        return None;
    }
    let Ok(Some(cell)) = cell_of_entry(calendar, root, &mut Vec::new()) else { return None };
    let mut one = one_cell(calendar, &cell, day.to_string());
    one.parameters.insert(IN_VIEW.to_string(), OverseerValue::Boolean(false));
    Some(one)
}

/// Puts a day's cell made by `calendar_day_cell` in its place among the calendar's days. Returns
/// whether it did.
pub fn add_calendar_day(calendar: &mut OverseerNode, one: OverseerNode) -> bool {
    let Some(date) = crate::addressing::date_of(&one.name) else { return false };
    if calendar.children.iter().any(|c| c.name == one.name) {
        return false;
    }
    let at = calendar
        .children
        .iter()
        .position(|c| crate::addressing::date_of(&c.name).is_none_or(|other| other > date))
        .unwrap_or(calendar.children.len());
    calendar.children.insert(at, one);
    true
}

/// Whether a calendar's range has moved since its cells were made - a guarded date stepped by a
/// button, a day turned over - so that the document has to be made again for the days now in
/// view. Writing a value is otherwise no change of shape, and the paths that work out only what
/// a write reached ask this.
pub fn calendars_moved(nodes: &[OverseerNode]) -> bool {
    !moved_calendars(nodes, true).is_empty()
}

/// The address of each calendar whose range has moved since its cells were made - see
/// `calendars_moved` - or of the first one only, for a caller that only asks whether there is one.
fn moved_calendars(nodes: &[OverseerNode], first_only: bool) -> Vec<String> {
    // Asked after every write, so a document without a calendar is told so by a walk that builds
    // no paths.
    fn holds_one(children: &[OverseerNode]) -> bool {
        children.iter().any(|c| c.node_type == "calendar" || holds_one(&c.children))
    }
    if !holds_one(nodes) {
        return Vec::new();
    }
    fn walk(
        children: &[OverseerNode],
        root: &[OverseerNode],
        trail: &mut Vec<String>,
        level: &mut crate::addressing::Level,
        first_only: bool,
        moved: &mut Vec<String>,
    ) {
        for node in children {
            if first_only && !moved.is_empty() {
                return;
            }
            if not_worked_out(node) {
                continue;
            }
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                trail.push(level.segment(&node.name));
            }
            if node.node_type == "calendar" {
                let address = trail.join("/");
                let path = crate::addressing::name_path(root, &address)
                    .unwrap_or_else(|| trail.clone());
                let said = calendar_said(node, &address, &path, root);
                if !matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
                    || wakes_a_day(node, &address)
                {
                    moved.push(address);
                }
            } else if wrapper {
                walk(&node.children, root, trail, level, first_only, moved);
            } else {
                walk(&node.children, root, trail, &mut crate::addressing::Level::default(), first_only, moved);
            }
            if !wrapper {
                trail.pop();
            }
        }
    }
    let mut moved = Vec::new();
    walk(nodes, nodes, &mut Vec::new(), &mut crate::addressing::Level::default(), first_only, &mut moved);
    moved
}

// Following a calendar whose range moved, rather than working the document out whole.
//
// A step of the day shown moves a calendar's range, and the days in view are others. Working the
// whole document out again for that cost a food tracker as much as opening it: every meal of
// every day held, for the two days that changed. So the calendar is made again where it is, as a
// working out would make it, the days that came into view are made from its template, and only
// what reads the calendar or those days is worked out - which the dependency graph says, and only
// the caller holds it. A caller that has it lends it here for as long as it works out a change.
thread_local! {
    static CALENDAR_READERS: std::cell::RefCell<Option<Box<CalendarReaders>>> =
        const { std::cell::RefCell::new(None) };
    static CALENDARS_WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A question for the dependency graph: which paths to work out.
pub type AskTheGraph = dyn Fn(&crate::dependencies::Graph) -> Vec<String>;

/// The graph lent by a caller, asked a question - see `following_calendars_by`. `None` when there
/// is no graph to ask.
pub type CalendarReaders = dyn Fn(&AskTheGraph) -> Option<Vec<String>>;

/// Work out a change with the graph `readers` lends to ask, should a calendar's range move - see
/// `resolve_specific_fields`. Without it a moved calendar is worked out whole, as it always was.
pub fn following_calendars_by<T>(
    readers: impl Fn(&AskTheGraph) -> Option<Vec<String>> + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let was = CALENDAR_READERS.with(|r| r.borrow_mut().replace(Box::new(readers)));
    let done = work();
    CALENDAR_READERS.with(|r| *r.borrow_mut() = was);
    done
}

/// Work a moved calendar out whole while this runs, whatever a caller lends - for a test that
/// compares following it with what working the document out whole gives.
pub fn working_calendars_out_whole<T>(work: impl FnOnce() -> T) -> T {
    let was = CALENDARS_WHOLE.with(|w| w.replace(true));
    let done = work();
    CALENDARS_WHOLE.with(|w| w.set(was));
    done
}

/// Whether a day is worked out in full: neither kept as written nor drawn by its style alone.
fn in_full(day: &OverseerNode) -> bool {
    !not_worked_out(day) && !drawn_by_style(day)
}

/// Whether a day is worked out only as far as the square a year draws it as - see `DRAWN_BY_STYLE`.
fn a_square(day: &OverseerNode) -> bool {
    !not_worked_out(day) && drawn_by_style(day)
}

/// The marks making a calendar puts on a day for what shows it, which a day's contexts and the
/// readers of the calendar may go by. Not what a view's parameters worked out to, which making it
/// takes off every day - see `calendars_again`.
fn view_marks(day: &OverseerNode) -> Vec<(String, OverseerValue)> {
    let mut marks: Vec<(String, OverseerValue)> = day
        .parameters
        .iter()
        .filter(|(key, _)| {
            let key: &str = key.as_ref();
            key == IN_VIEW
                || key == DRAWN_BY_STYLE
                || key == NOT_WORKED_OUT
                || key.starts_with(IN_VIEW_OF)
                || key.starts_with(VIEW_PARAMETER)
        })
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect();
    marks.sort_by(|a, b| a.0.cmp(&b.0));
    marks
}

/// Make every calendar whose range moved again where it is, and the days that came into view from
/// its template, as a working out would, with the days `guess` holds held. Gives the paths to work
/// out: every node of a day made or shown differently, and what the graph says reads the calendar,
/// any of its days that changed, or any the guess holds.
/// `None` for what this cannot decide - a calendar a mount brought in, a day holding a mount, a
/// template that could not be found, no graph to ask - and the document is then worked out whole,
/// which starts from what was made here and makes nothing of it differently.
fn calendars_again(
    nodes: &mut [OverseerNode],
    guess: &[(String, String)],
) -> Option<std::collections::HashSet<String>> {
    let moved = moved_calendars(nodes, false);
    // A calendar a mount brought in is made in its own file - see `FormulaEvaluator::outside_mounts`.
    let not_mounted = crate::formula_evaluator::FormulaEvaluator::outside_mounts(
        nodes,
        moved.iter().map(|at| (at.clone(), String::new())).collect(),
    );
    if not_mounted.len() != moved.len() {
        return None;
    }
    let mut changed: Vec<String> = Vec::new();
    let mut under: Vec<String> = Vec::new();
    let mut targets: std::collections::HashSet<String> = std::collections::HashSet::new();
    for address in &moved {
        let at = crate::addressing::indices_at_path(nodes, address)?;
        let segments: Vec<String> = address.split('/').map(str::to_string).collect();
        // Its days taken out while it is made, so the rest of the document is read where it is,
        // without a copy of the whole - as `window_again` does.
        let mut calendar = {
            let slot = crate::addressing::node_at_indices_mut(nodes, &at)?;
            let days = std::mem::take(&mut slot.children);
            let mut calendar = slot.clone();
            calendar.children = days;
            calendar
        };
        let squares_before: std::collections::HashSet<String> = calendar
            .children
            .iter()
            .filter(|day| a_square(day))
            .map(|day| day.name.to_string())
            .collect();
        let before: std::collections::HashMap<String, (bool, Vec<(String, OverseerValue)>)> = calendar
            .children
            .iter()
            .map(|day| (day.name.to_string(), (in_full(day), view_marks(day))))
            .collect();
        let walked = WALKED.with(|w| {
            std::mem::replace(&mut *w.borrow_mut(), (segments.clone(), vec![crate::addressing::Level::default()]))
        });
        let mut missed = Vec::new();
        make_calendar_cells(&mut calendar, nodes, &mut missed);
        // The days that came into view, made from the template as the working out's walk makes
        // them once their calendar has made them its cells.
        let mut made = Vec::new();
        for day in calendar.children.iter_mut() {
            // A square that was one already has its colour, and one that was worked out in full is
            // made; one new to the range is made as any day is, or it would be drawn without its
            // colour.
            let was_full = before.get(day.name.as_str()).is_some_and(|(full, _)| *full);
            let still_a_square = a_square(day) && squares_before.contains(day.name.as_str());
            if not_worked_out(day) || was_full || still_a_square {
                continue;
            }
            let mut trail = segments.clone();
            trail.push(day.name.to_string());
            WALKED.with(|w| *w.borrow_mut() = (trail, vec![crate::addressing::Level::default()]));
            for _ in 0..10 {
                if !resolve_node_templates(day, nodes, &mut missed) {
                    break;
                }
            }
            let one = std::slice::from_mut(day);
            hold_numbers_as_declared(one);
            crate::spellings::report(one);
            crate::entry_picker::report(one);
            made.push(day.name.clone());
        }
        WALKED.with(|w| *w.borrow_mut() = walked);
        let holds_a_mount = calendar.children.iter().any(|day| made.contains(&day.name) && holds_mount(day));
        if let Some(slot) = crate::addressing::node_at_indices_mut(nodes, &at) {
            *slot = calendar;
        }
        if !missed.is_empty() || holds_a_mount {
            return None;
        }
        changed.push(address.clone());
        let calendar = crate::addressing::node_at_path(nodes, address)?;
        let mut shown_otherwise = Vec::new();
        for day in &calendar.children {
            let path = format!("{}/{}", address, day.name);
            let full = in_full(day);
            // What a view's parameters come to on the day - the colour of its square - is taken
            // off every day the calendar is made again with, and worked out with the day's own
            // formulas.
            if !not_worked_out(day) && day.parameters.iter().any(|(key, _)| key.starts_with(VIEW_PARAMETER)) {
                targets.insert(path.clone());
            }
            match before.get(day.name.as_str()) {
                // Made just now, or shown otherwise than it was: every node of it is worked out,
                // and what reads it.
                _ if made.contains(&day.name) => shown_otherwise.push(path),
                Some((was_full, marks)) if full && (!was_full || *marks != view_marks(day)) => {
                    shown_otherwise.push(path)
                }
                // Out of view now, and kept: what reads it reads it as it is kept.
                Some((true, _)) if !full => {
                    changed.push(path.clone());
                    under.push(path.clone());
                    targets.extend(paths_within(day, &path));
                }
                _ => {}
            }
        }
        // Let go of: what read it reads nothing there now.
        for (name, (was_full, _)) in &before {
            if *was_full && !calendar.children.iter().any(|day| &day.name == name) {
                let path = format!("{}/{}", address, name);
                changed.push(path.clone());
                under.push(path);
            }
        }
        for path in shown_otherwise {
            let at = crate::addressing::indices_at_path(nodes, &path)?;
            crate::contexts::resolve_contexts_within(nodes, &at);
            lay_out_within(nodes, &at);
            let day = crate::addressing::node_at_path(nodes, &path)?;
            if a_square(day) {
                // Its style alone, not the fields under it - see `DRAWN_BY_STYLE`.
                targets.insert(path.clone());
                for context in day.children.iter().take_while(|c| crate::contexts::is_copy(c)) {
                    targets.extend(paths_within(context, &format!("{}/{}", path, context.name)));
                }
            } else {
                targets.extend(paths_within(day, &path));
            }
            changed.push(path.clone());
            under.push(path);
        }
    }
    // And what reads a day the guess holds from outside it, read again for the guess to be checked
    // - see `resolve_specific_fields`. Not what reads it from inside, a day's totals reading its
    // meals: nothing in it changed.
    let held: Vec<String> = guess
        .iter()
        .filter(|(list, _)| moved.contains(list))
        .map(|(list, day)| format!("{}/{}", list, day))
        .collect();
    let ask = move |graph: &crate::dependencies::Graph| {
        let mut reached = changed.clone();
        reached.extend(graph.read_under_any(&under));
        let mut paths = graph.nodes_to_work_out_again(&reached);
        paths.extend(graph.read_from_outside_of(&held));
        paths
    };
    targets.extend(CALENDAR_READERS.with(|r| r.borrow().as_ref().map(|readers| readers(&ask)))??);
    if profile_enabled() {
        eprintln!(
            "[PHASE]   calendars made again in place: {} moved, {} path(s) to work out",
            moved.len(),
            targets.len()
        );
    }
    Some(targets)
}

/// Whether a mount is anywhere in this node - read only when the whole document is worked out.
fn holds_mount(node: &OverseerNode) -> bool {
    node.node_type == "mount" || node.children.iter().any(holds_mount)
}

/// Recursively infer '-' typed override children using the corresponding template node structure.
fn infer_dash_types_from_template(instance: &mut OverseerNode, template: &OverseerNode) {
    // For each child in instance, find matching template child by name
    for child in instance.children.iter_mut() {
        if let Some(t_child) = template.children.iter().find(|t| t.name == child.name) {
            if child.node_type == "-" {
                debug_resolver!(
                    "[RESOLVER]     Resolving '-' type for {}: {} -> {}",
                    child.name,
                    child.node_type,
                    t_child.node_type
                );
                child.parameters.insert(
                    marks::ORIGINAL_TYPE.to_string(),
                    OverseerValue::String(child.node_type.to_string()),
                );
                child.node_type = t_child.node_type.clone();
            }
            // Recurse for grandchildren
            if !child.children.is_empty() {
                infer_dash_types_from_template(child, t_child);
            }
        }
    }
}

/// Resolves layout parameters for all nodes, calculating effective layout based on parent and parameter values
/// Lay out the node at these indices, and everything in it, as a whole pass would.
///
/// What it inherits is the layout of the nearest container above it, whose own was settled when
/// the document was laid out. Followed by indices rather than names, since a div without a name is
/// no step of an address and still a container whose layout its children inherit.
fn lay_out_within(nodes: &mut [OverseerNode], at: &[usize]) {
    let Some((&last, above)) = at.split_last() else { return };
    let mut parent_layout: Option<String> = None;
    let mut level = nodes;
    for &index in above {
        let Some(node) = level.get_mut(index) else { return };
        if lays_out(node) {
            if let Some(OverseerValue::String(layout)) = node.parameters.get(marks::EFFECTIVE_LAYOUT) {
                parent_layout = Some(layout.clone());
            }
        }
        level = &mut node.children;
    }
    let Some(node) = level.get_mut(last) else { return };
    resolve_layout_parameters(std::slice::from_mut(node), parent_layout.as_deref());
}

/// Containers support layout. Template instances count as containers when their _original_type
/// is div/list.
fn lays_out(node: &OverseerNode) -> bool {
    node.node_type == "div"
        || node.node_type == "list"
        || matches!(node.parameters.get(marks::ORIGINAL_TYPE), Some(OverseerValue::String(t)) if t == "div" || t == "list")
}

fn resolve_layout_parameters(nodes: &mut [OverseerNode], parent_layout: Option<&str>) {
    for node in nodes.iter_mut() {
        if lays_out(node) {
            let effective_layout = calculate_effective_layout(node, parent_layout);

            // Store the calculated layout in parameters for the renderer to use
            node.parameters.insert(
                marks::EFFECTIVE_LAYOUT.to_string(),
                OverseerValue::String(effective_layout.clone()),
            );

            // Optional alignment across the secondary axis: near|center|far
            if let Some(OverseerValue::String(align)) = node.parameters.get("alignment") {
                let a = match align.as_str() {
                    "near" | "center" | "far" => align.clone(),
                    _ => "near".to_string(),
                };
                node.parameters
                    .insert(marks::EFFECTIVE_ALIGNMENT.to_string(), OverseerValue::String(a));
            }
            debug_resolver!(
                "[RESOLVER] Node {} effective layout: {}",
                node.name,
                effective_layout
            );

            // Recursively resolve children with this node's effective layout
            if !node.children.is_empty() {
                resolve_layout_parameters(&mut node.children, Some(&effective_layout));
            }
        } else {
            // A field is not a container, but it does arrange two things: its label and its
            // value. That arrangement alternates with the nesting exactly as a div's does -
            // label above the value inside a horizontal row, beside it inside a vertical
            // column - so it is the same calculation, and `layout` on the field overrides it
            // with the same vocabulary: horizontal, vertical, inherit, opposite.
            //
            // Under its own key rather than `_effective_layout`, and the children still
            // inherit the *parent's* layout rather than this one. A field is not a layout
            // parent for whatever is nested under it - a handler, an override - and making it
            // one would flip the arrangement of anything below without being asked to.
            //
            // Kept only when the label goes beside the value. Above it is what the page does when
            // the key is absent, and it was on nearly every field of every document - 8,600 on the
            // food tracker - to say the default.
            if calculate_effective_layout(node, parent_layout) == "horizontal" {
                node.parameters.insert(
                    marks::LABEL_LAYOUT.to_string(),
                    OverseerValue::String("horizontal".to_string()),
                );
            } else {
                node.parameters.remove(marks::LABEL_LAYOUT);
            }

            // For non-container nodes, just pass through the parent layout to children
            if !node.children.is_empty() {
                resolve_layout_parameters(&mut node.children, parent_layout);
            }
        }
    }
}

/// Calculate the effective layout for a node based on its layout parameter and parent layout
fn calculate_effective_layout(node: &OverseerNode, parent_layout: Option<&str>) -> String {
    // Check if node has explicit layout parameter
    if let Some(OverseerValue::String(layout_value)) = node.parameters.get("layout") {
        match layout_value.as_str() {
            "vertical" => return "vertical".to_string(),
            "horizontal" => return "horizontal".to_string(),
            // Along the row and on to the next when the row runs out. Unlike `horizontal`,
            // which wraps whatever widths its children happen to have, this fits as many
            // equal columns as there is room for - so a list of cards is three across on a
            // wide window and one on a narrow one, without the document naming a width.
            "flow" => return "flow".to_string(),
            "inherit" => {
                return parent_layout.unwrap_or("vertical").to_string();
            }
            "opposite" => {
                return match parent_layout.unwrap_or("vertical") {
                    "vertical" => "horizontal".to_string(),
                    "horizontal" => "vertical".to_string(),
                    _ => "horizontal".to_string(), // Default opposite of vertical
                };
            }
            _ => {
                debug_resolver!(
                    "[RESOLVER] Unknown layout value: {}, defaulting to opposite",
                    layout_value
                );
            }
        }
    }

    // Default behavior: opposite to parent (or horizontal if no parent)
    match parent_layout.unwrap_or("vertical") {
        "vertical" => "horizontal".to_string(),
        "horizontal" => "vertical".to_string(),
        _ => "horizontal".to_string(),
    }
}

/// Merges override fields into a template clone.
/// Helper: find the path (indices) to a named field within a node's accessible hierarchy,
/// treating transparent nodes (unnamed divs, tabs) as invisible containers.
fn find_accessible_child_path(node: &OverseerNode, target_name: &str) -> Option<Vec<usize>> {
    for (i, child) in node.children.iter().enumerate() {
        if child.name == target_name {
            return Some(vec![i]);
        }
        if child.is_hierarchy_transparent {
            if let Some(mut subpath) = find_accessible_child_path(child, target_name) {
                let mut path = vec![i];
                path.append(&mut subpath);
                return Some(path);
            }
        }
    }
    None
}

/// Helper: get a mutable reference to a child using an index path
fn get_child_mut_by_path<'a>(
    node: &'a mut OverseerNode,
    path: &[usize],
) -> Option<&'a mut OverseerNode> {
    if path.is_empty() {
        return None;
    }
    let mut current: *mut OverseerNode = node as *mut _;
    // SAFETY: We ensure at most one mutable reference is active by walking iteratively.
    for (depth, &idx) in path.iter().enumerate() {
        unsafe {
            let current_ref = &mut *current;
            if idx >= current_ref.children.len() {
                return None;
            }
            let child_ptr: *mut OverseerNode = &mut current_ref.children[idx];
            if depth == path.len() - 1 {
                return Some(&mut *child_ptr);
            } else {
                current = child_ptr;
            }
        }
    }
    None
}

fn adopt_source_metadata(target: &mut OverseerNode, source: &OverseerNode) {
    if let Some(snapshot) = source.source_snapshot.clone() {
        target.source_snapshot = Some(snapshot);
    }
    if source.source_key.is_some() {
        target.source_key = source.source_key;
    }
    if let Some(fp) = source.source_fingerprint() {
        target.set_source_fingerprint(Some(fp));
    }
    if source.leading_blank_lines > 0 {
        target.leading_blank_lines = source.leading_blank_lines;
    }
    if !source.param_order.is_empty() {
        target.param_order = source.param_order.clone();
    }
    if source.authored_dash {
        target.authored_dash = true;
    }
    if let Some(idx) = source.child_original_index() {
        target.set_child_original_index(Some(idx));
    }
}

/// Whether a node was written without a name of its own. The parser names such a node after its
/// type (`div { }` is a div called `div`), so the two being the same is what unnamed looks like.
fn is_unnamed(node: &OverseerNode) -> bool {
    node.name.is_empty() || node.name == node.node_type
}

/// Whether an unnamed override can stand for an unnamed template node: the same type, or `-`,
/// which stands for any. An instance in the template answers to its template's type as well.
fn unnamed_types_match(wanted: &OverseerNode, candidate: &OverseerNode) -> bool {
    wanted.node_type == "-"
        || wanted.node_type == candidate.node_type
        || matches!(
            candidate.parameters.get(marks::ORIGINAL_TYPE),
            Some(OverseerValue::String(t)) if *t == wanted.node_type
        )
}

/// Every node of `node` an override can reach by walking it, in document order: the children, and
/// what is inside the unnamed ones. Paths compare in the same order, so the first path at or after
/// a cursor is the next node the walk comes to.
fn walk_paths(node: &OverseerNode, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    for (i, child) in node.children.iter().enumerate() {
        prefix.push(i);
        out.push(prefix.clone());
        if child.node_type != "list" && (child.is_hierarchy_transparent || is_unnamed(child)) {
            walk_paths(child, prefix, out);
        }
        prefix.pop();
    }
}

/// The next unnamed node at or after `cursor` that `wanted` can stand for. Named nodes are walked
/// past: an unnamed override never lands on a named field.
fn find_unnamed_from(
    container: &OverseerNode,
    cursor: &[usize],
    wanted: &OverseerNode,
) -> Option<Vec<usize>> {
    let mut paths = Vec::new();
    walk_paths(container, &mut Vec::new(), &mut paths);
    paths.into_iter().find(|path| {
        path.as_slice() >= cursor
            && get_child_by_path(container, path)
                .map(|candidate| is_unnamed(candidate) && unnamed_types_match(wanted, candidate))
                .unwrap_or(false)
    })
}

fn get_child_by_path<'a>(node: &'a OverseerNode, path: &[usize]) -> Option<&'a OverseerNode> {
    let mut current = node;
    for &idx in path {
        current = current.children.get(idx)?;
    }
    Some(current)
}

/// The position just after the node at `path`, at its own depth.
fn after(path: &[usize]) -> Vec<usize> {
    let mut next = path.to_vec();
    if let Some(last) = next.last_mut() {
        *last += 1;
    }
    next
}

/// Expands the unnamed instances in a fresh copy of a template, through the wrappers around
/// them, before a block is merged onto it.
///
/// An unnamed instance adds no step, so a block names what is inside it as though it sat beside
/// it: an entry of `Row` writes `- count` for the `count` of the `<Box> { }` that `Row` holds.
/// A pass resolves from a copy of the document taken as it starts, in which that instance is
/// still unexpanded and holds nothing, so `count` was not found, and the entry's value was kept
/// as a stray field the read never reached. Expanded here by the same call the walk into the
/// children would make, which then finds them made and leaves them be. A named instance needs
/// nothing: a block reaches into it by its name, and its block is merged when it is expanded.
fn expand_unnamed_instances(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    let mut progress = false;
    for child in node.children.iter_mut() {
        if !crate::addressing::is_wrapper(child) {
            continue;
        }
        if child.template().is_some() {
            if resolve_node_templates(child, all_nodes, missed) {
                progress = true;
            }
        } else if expand_unnamed_instances(child, all_nodes, missed) {
            progress = true;
        }
    }
    progress
}

/// Merges an instance's block into a clone of its template, walking the two together.
///
/// A named element finds its field by name, in any order and through unnamed nodes, as it always
/// has. Unnamed elements and `+` elements follow a cursor through the template instead: an unnamed
/// one lands on the next unnamed node of its type, a `+` one is put in where the cursor is, and any
/// match moves the cursor to just after what it matched. So `tab { } tab { div (background=#eee) }`
/// reaches the second tab's div, and a `+` after `- name = ...` lands right after `name`. An element
/// that matches nothing is kept, after the inherited elements of its own block, and does not move
/// the cursor.
pub(crate) fn merge_node(template: &mut OverseerNode, overrides: &[OverseerNode], root: &[OverseerNode]) {
    debug_resolver!(
        "[RESOLVER] Merging overrides into template with {} fields (transparent-aware)",
        template.children.len()
    );

    let mut cursor: Vec<usize> = vec![0];
    let mut unmatched: Vec<OverseerNode> = Vec::new();

    for (position, override_field) in overrides.iter().enumerate() {
        if override_field.authored_plus {
            let (index, parent_path) = cursor.split_last().expect("the cursor is never empty");
            let parent = if parent_path.is_empty() {
                Some(&mut *template)
            } else {
                get_child_mut_by_path(template, parent_path)
            };
            if let Some(parent) = parent {
                let index = (*index).min(parent.children.len());
                let mut added = override_field.clone();
                mark_written(&mut added, position, parent_path.len());
                parent.children.insert(index, added);
                cursor = parent_path.to_vec();
                cursor.push(index + 1);
            }
            continue;
        }

        // `StepTasks { ... }` names the field `StepTasks` the way `div { }` leaves a div unnamed:
        // which one it is shows only in what the template has, so a typeless-looking element that
        // finds no unnamed node of its type is looked up by name too - but only lands on a named field.
        let path = if is_unnamed(override_field) {
            find_unnamed_from(template, &cursor, override_field).or_else(|| {
                if override_field.name == "-" {
                    return None;
                }
                find_accessible_child_path(template, &override_field.name).filter(|path| {
                    get_child_by_path(template, path)
                        .map(|found| !is_unnamed(found))
                        .unwrap_or(false)
                })
            })
        } else {
            find_accessible_child_path(template, &override_field.name)
        };

        match path {
            Some(path) => {
                if let Some(template_field) = get_child_mut_by_path(template, &path) {
                    // A mount holds what its file brings in, so there is nothing of the template's
                    // node to merge it into: it takes the node's place whole, a template's empty
                    // default for a mount an instance may give. Merged, it kept the template's type
                    // and was never brought in as a mount.
                    if override_field.node_type == "mount" {
                        *template_field = override_field.clone();
                    } else {
                        merge_into_field(template_field, override_field, root);
                    }
                    mark_written_unless_marked(template_field, override_field, position, path.len() - 1);
                }
                cursor = after(&path);
            }
            None => {
                debug_resolver!(
                    "[RESOLVER]   Override '{}' had no matching field in template; kept after the inherited ones",
                    override_field.name
                );
                let mut kept = override_field.clone();
                mark_written_unless_marked(&mut kept, override_field, position, 0);
                unmatched.push(kept);
            }
        }
    }

    template.children.extend(unmatched);
}

/// Records on a node that the instance's block wrote it: `_written_at` is where in the block,
/// and `_written_up` how many unnamed nodes it sits below the block's own node, since a named
/// element finds its field through them and a `+` lands wherever the cursor is. The writer reads
/// both to give back the block as it was written, whatever the template put around it.
fn mark_written(node: &mut OverseerNode, position: usize, up: usize) {
    node.parameters.insert(
        marks::WRITTEN_AT.to_string(),
        OverseerValue::Integer(position as i64),
    );
    node.parameters
        .insert(marks::WRITTEN_UP.to_string(), OverseerValue::Integer(up as i64));
}

/// Marks a node as `mark_written` does, unless what was merged into it carries a mark already.
///
/// Every copy of a template is stripped of its marks, so a mark that reaches a block's merge was
/// put there by a block of this document around it - a document made from a base, writing
/// `- Places { ... }` through an unnamed `<Section> { }` instance the base holds, which is merged
/// first and then has the instance's own block merged over it. That block is the base's text, and
/// marking the node again with its place there had the writer look for `- Places` in the wrong
/// block: the override was given back as read, and the entry appended to it was lost.
fn mark_written_unless_marked(node: &mut OverseerNode, merged: &OverseerNode, position: usize, up: usize) {
    match (merged.parameters.get(marks::WRITTEN_AT), merged.parameters.get(marks::WRITTEN_UP)) {
        (Some(at), Some(up)) => {
            let (at, up) = (at.clone(), up.clone());
            node.parameters.insert(marks::WRITTEN_AT.to_string(), at);
            node.parameters.insert(marks::WRITTEN_UP.to_string(), up);
        }
        _ => mark_written(node, position, up),
    }
}

/// Whether a node was written into the block of the node it is a direct child of, and where.
fn written_here(node: &OverseerNode) -> Option<usize> {
    match (
        node.parameters.get(marks::WRITTEN_AT),
        node.parameters.get(marks::WRITTEN_UP),
    ) {
        (Some(OverseerValue::Integer(at)), Some(OverseerValue::Integer(0))) => Some(*at as usize),
        _ => None,
    }
}

/// Whether a node was written with a `{ }` block of its own, as it was read.
fn writes_a_block(node: &OverseerNode) -> bool {
    node.source_snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.open().is_some())
}

/// Whether an element of an override says `base=none`. A bare `none` reads as the border style of
/// that name, which is the word written all the same.
pub(crate) fn starts_over(node: &OverseerNode) -> bool {
    match node.parameters.get("base") {
        Some(OverseerValue::BorderStyle(style)) if **style == crate::types::BorderStyle::None => true,
        Some(OverseerValue::String(word)) => word.trim() == "none",
        _ => false,
    }
}

/// Applies one override to the template field it matched: its value, its own parameters, and its
/// block, merged by the same walk.
fn merge_into_field(template_field: &mut OverseerNode, override_field: &OverseerNode, root: &[OverseerNode]) {
    debug_resolver!(
        "[RESOLVER]   Merging field: {} (template type: {}, override type: {})",
        template_field.name,
        template_field.node_type,
        override_field.node_type
    );

    adopt_source_metadata(template_field, override_field);

    // The override's own parameters win over the template's, as an instance's do at its root,
    // and lose their template marker so that they persist - unless the override was itself given
    // by a template. An instance copied with the template that holds it, `<Nutrients> per_100g`
    // in a list's entry template, brings that template's block along, and a field the block
    // restyles keeps the style as the template's: an edit of the field in one entry writes the
    // value alone, not the style beside it.
    let given = |key: &str, value: &OverseerValue| {
        override_field.parameters.get(&marks::template_of(key)) == Some(value)
    };
    for (key, value) in override_field.parameters.iter() {
        if key == "value" || key == "entry" || key.starts_with('_') {
            continue;
        }
        template_field.parameters.insert(key.clone(), value.clone());
        let marker = marks::template_of(key);
        if given(key, value) {
            template_field.parameters.insert(marker, value.clone());
        } else {
            template_field.parameters.remove(&marker);
        }
    }

    // Override a simple value (e.g., name = "...")
    if let Some(val) = override_field.parameters.get("value") {
        debug_resolver!("[RESOLVER]     Setting value: {:?}", val);
        // Always set the value from the explicit override
        template_field
            .parameters
            .insert("value".to_string(), val.clone());
        // Preserve original raw numeric/text literal formatting if present on override
        if override_field.raw_value_literal().is_some() {
            template_field.set_raw_value_literal(override_field.raw_value_literal().map(str::to_string));
        }
        // Treat presence in source as an explicit override even if equal to template default
        template_field.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
        debug_resolver!(
            "[RESOLVER] set explicit override (value) on '{}'",
            template_field.name
        );
        // Remove template marker for value if present so serializers won't treat it as inherited
        if template_field.parameters.contains_key(marks::TEMPLATE_VALUE) {
            template_field.parameters.remove(marks::TEMPLATE_VALUE);
        }
        // Propagate authored dash provenance so serializer can retain concise form
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
        // Preserve original sibling ordering if override carried an index (use existing if already set)
        if template_field.child_original_index().is_none()
            && override_field.child_original_index().is_some()
        {
            template_field.set_child_original_index(override_field.child_original_index());
        }
    }

    // `base=none` starts the element over: what it inherited inside it goes, and its own block,
    // merged below, is all it holds - so a part of a document can drop a block it was handed, a
    // theme's every backdrop layer, without naming each thing in it. `base=<node>` starts it from
    // that node's block instead, found as a context's `base=` is.
    if starts_over(override_field) {
        template_field.children.clear();
    } else if let Some(OverseerValue::Template(path)) = override_field.parameters.get("base") {
        let refused = match crate::bases::find_or_why(root, path) {
            Ok(Some(start)) => {
                // Given, as a template's children are: the writer leaves them to the node they
                // came from.
                template_field.children = start.children;
                for child in template_field.children.iter_mut() {
                    mark_template_child_recursive(child);
                }
                None
            }
            Ok(None) => Some(format!("no '{}' to start from", crate::bases::reference(path).name)),
            Err(why) => Some(why),
        };
        if let Some(why) = refused {
            template_field
                .parameters
                .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        }
        // What it holds now is no template's, so the writer is told the element is the
        // instance's own, to be written as it was.
        template_field
            .parameters
            .insert(marks::EXPLICIT_CHILD_OVERRIDE.to_string(), OverseerValue::Boolean(true));
    }

    // If this field is a list, handle entry inheritance and recursive merge
    if template_field.node_type == "list" {
        // If override does not specify entry, inherit from template
        if !override_field.parameters.contains_key("entry") {
            if let Some(entry) = template_field.parameters.get("entry") {
                template_field
                    .parameters
                    .insert("entry".to_string(), entry.clone());
            }
        } else if let Some(entry) = override_field.parameters.get("entry") {
            // The override's template is its own, to be written back, unless a template gave the
            // override too - the same rule as every other parameter above. Left marked as the
            // template's, it was dropped on the first save and the list read from the template's
            // entry again.
            template_field
                .parameters
                .insert("entry".to_string(), entry.clone());
            let marker = marks::template_of("entry");
            if given("entry", entry) {
                template_field.parameters.insert(marker, entry.clone());
            } else {
                template_field.parameters.remove(&marker);
            }
        }
        // A list's entries inherit as a div's children do: the template's stay, marked as given
        // (see `GIVEN_ENTRY`), and the instance's come after them. The walk does not go into
        // them, since an entry the instance writes is its own and never edits one the template
        // gave. A list written with an empty block, or named only to set its parameters, adds
        // nothing.
        if !override_field.children.is_empty() || writes_a_block(override_field) {
            template_field
                .children
                .retain(is_a_given_entry);
            template_field
                .children
                .extend(override_field.children.iter().cloned());
            template_field.parameters.insert(
                marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
                OverseerValue::Boolean(true),
            );
            debug_resolver!(
                "[RESOLVER] set explicit override (list children) on '{}'",
                template_field.name
            );
        }
        // Preserve dash-authored style from the override for list containers too,
        // so the serializer can emit "- name { ... }" instead of "list name { ... }" when authored that way.
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
    } else if !override_field.children.is_empty() {
        if template_field.node_type == "calendar" {
            unmake_calendar(template_field);
        }
        // For non-list container nodes, deep-merge override children rather than replacing the
        // entire children array. This preserves defaults for siblings that are not overridden.
        // Mark the container as having explicit child overrides
        template_field.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
        debug_resolver!(
            "[RESOLVER] deep-merging {} child override(s) into container '{}'",
            override_field.children.len(),
            template_field.name
        );
        // Recursively merge into this container field
        merge_node(template_field, &override_field.children, root);
        let overridden = override_field.children.len();
        // If the override container itself was dash-authored, propagate to template_field
        if override_field.authored_dash {
            template_field.authored_dash = true;
        }
        if template_field.child_original_index().is_none()
            && override_field.child_original_index().is_some()
        {
            template_field.set_child_original_index(override_field.child_original_index());
        }
        // Each child the block wrote takes its place in the block. Found by what the walk
        // marked rather than by name: unnamed nodes are named after their type, so every `div`
        // of the block took the place of the first one.
        let mut next_idx = overridden;
        for ch in template_field.children.iter_mut() {
            if let Some(seq) = written_here(ch) {
                if override_field.children.get(seq).is_some_and(|o| o.authored_dash) {
                    ch.authored_dash = true;
                }
                ch.set_child_original_index(Some(seq));
                continue;
            }
            if ch.child_original_index().is_none() {
                ch.set_child_original_index(Some(next_idx));
                next_idx += 1;
            } else {
                ch.set_child_original_index(Some(ch.child_original_index().unwrap() + overridden));
            }
        }
    }
}

/// Mark a node and its subtree as template-derived by adding _template_ markers for present params
fn mark_template_child_recursive(node: &mut OverseerNode) {
    if let Some(existing_snapshot) = node.source_snapshot.clone() {
        let fingerprint = existing_snapshot.fingerprint;
        node.source_snapshot = Some(NodeSourceSnapshot::template_clone_of(&existing_snapshot));
        node.set_source_fingerprint(Some(fingerprint));
    } else {
        node.set_source_fingerprint(None);
    }
    node.set_source_id(None);
    // What the template's own instances wrote is the template's now, not this instance's.
    node.parameters.remove(marks::WRITTEN_AT);
    node.parameters.remove(marks::WRITTEN_UP);
    node.parameters.remove(crate::file_ops::EDITED_HERE);
    // Mark a simple flag to indicate this whole node is from a template
    node.parameters
        .insert(marks::TEMPLATE_NODE.to_string(), OverseerValue::Boolean(true));
    // Every parameter of its own is the template's, so the writer leaves it out.
    node.parameters.mark_given(|k| !k.starts_with('_'));
    let is_a_list = node.node_type == "list";
    for child in node.children.iter_mut() {
        mark_template_child_recursive(child);
        if is_a_list {
            child
                .parameters
                .insert(GIVEN_ENTRY.to_string(), OverseerValue::Boolean(true));
        }
    }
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

fn collect_paths_below(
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


/// Per-formula timing, aggregated by formula text. Enabled with OVERSEER_PROFILE=1.
///
/// Wall-clock totals said the evaluator was slow but not which formulas cost the time, and
/// the two documents that hurt most differ by 14x per pass at identical node counts - so the
/// cost is in what the formulas do, not how many nodes there are.
static PROFILE_FORMULAS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (u64, f64)>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub fn profile_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("OVERSEER_PROFILE").is_ok())
}

fn profile_record_formula(src: &str, elapsed: std::time::Duration) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut map) = PROFILE_FORMULAS.lock() {
        let entry = map.entry(src.to_string()).or_insert((0, 0.0));
        entry.0 += 1;
        entry.1 += elapsed.as_secs_f64() * 1000.0;
    }
}

/// What a pass changed, with OVERSEER_PROFILE=1: every value that came out different from what it
/// held when the pass began.
///
/// A pass after the first changes only what the first could not finish, so what it moved is the
/// list of chains still a step behind - which is the question every attempt at fewer passes has
/// turned on, and which a count of passes cannot answer.
static PROFILE_MOVED: std::sync::LazyLock<std::sync::Mutex<Vec<String>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(Vec::new()));

fn profile_note_moved(path: &[String], key: &str, was: Option<&OverseerValue>, now: &OverseerValue) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut moved) = PROFILE_MOVED.lock() {
        let short = |v: String| v.chars().take(40).collect::<String>();
        moved.push(format!(
            "{}#{}  {} -> {}",
            path.join("/"),
            key,
            short(format!("{:?}", was)),
            short(format!("{:?}", now))
        ));
    }
}

/// Say what the pass just finished moved, by field and value, and forget it.
fn profile_report_moved(pass: usize) {
    if !profile_enabled() {
        return;
    }
    let Ok(mut moved) = PROFILE_MOVED.lock() else { return };
    if pass > 1 && !moved.is_empty() {
        let mut by_field: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for key in moved.iter() {
            let key = key.split("  ").next().unwrap_or(key);
            let field = key.rsplit('/').next().unwrap_or(key).to_string();
            *by_field.entry(field).or_insert(0) += 1;
        }
        let mut rows: Vec<(String, usize)> = by_field.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let shown: Vec<String> = rows.iter().take(12).map(|(f, n)| format!("{} x{}", f, n)).collect();
        eprintln!("[PROFILE]   moved {} values: {}", moved.len(), shown.join(", "));
        for key in moved.iter().filter(|k| !k.contains(marks::TEMPLATE_PREFIX)).take(8) {
            eprintln!("[PROFILE]     e.g. {}", key);
        }
    }
    moved.clear();
}

/// Report the most expensive formulas and clear the tally.
pub fn profile_report_formulas(label: &str) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut map) = PROFILE_FORMULAS.lock() {
        let mut rows: Vec<(String, u64, f64)> =
            map.iter().map(|(k, (n, ms))| (k.clone(), *n, *ms)).collect();
        rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        let total: f64 = rows.iter().map(|r| r.2).sum();
        eprintln!("[PROFILE] {}: {:.1} ms across {} distinct formulas", label, total, rows.len());
        for (src, count, ms) in rows.iter().take(8) {
            // On one line, since a formula written over several would break the report up.
            let shown: String = src.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(76).collect();
            eprintln!(
                "[PROFILE]   {:>8.1} ms  {:>5} calls  {:>6.3} ms/call  {}",
                ms, count, ms / *count as f64, shown
            );
        }
        map.clear();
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
    static WORKED_OUT_WHOLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

thread_local! {
    static TEMPLATE_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
    static PASSES_TAKEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The nodes that read something in doubt while the last pass worked them out - see
    /// `FormulaEvaluator::doubts`. Everything else that pass stored is final.
    static DOUBTED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// The same, only for these nodes - named as the resolver names them, a wrapper by its container.
fn forget_worked_out_values_at(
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
    static KEPT_NODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
struct Keeping(Vec<crate::formula_evaluator::KeptMount>);

impl Keeping {
    fn of(nodes: &[OverseerNode]) -> Keeping {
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
fn is_kept(path: &[String], node: &OverseerNode) -> bool {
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

fn evaluate_formulas_in_document_multi_pass(nodes: &mut Vec<OverseerNode>) {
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

/// Selective formula evaluation that only processes specific field paths
fn evaluate_formulas_for_specific_fields(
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

#[cfg(test)]
mod tests_inheritance_bug7 {
    use super::*;
    use crate::parser::parse_document;

    // Bug 7: When creating node from template, parent node should inherit the template's parameters (not only children)
    #[test]
    fn template_instance_parent_inherits_parameters() {
        let input = r#"
        tab Root {
            div Templates {
                div Colorful (background-color=#123456, font-color=#eeeeee) {
                    string Title (value="Hello")
                }
            }
            <Colorful> Instance {}
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the instance node
        fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
            for n in nodes {
                if n.name == name {
                    return Some(n);
                }
                if let Some(f) = find(&n.children, name) {
                    return Some(f);
                }
            }
            None
        }
        let inst = find(&nodes, "Instance").expect("instance exists");

        // Expect parent-level parameters copied from template (and marked _from_template)
        assert_eq!(inst.node_type, "Colorful");
        assert!(matches!(
            inst.parameters.get(marks::FROM_TEMPLATE),
            Some(OverseerValue::Boolean(true))
        ));
        assert!(matches!(
            inst.parameters.get("background-color"),
            Some(OverseerValue::Color(_))
        ));
        assert!(matches!(
            inst.parameters.get("font-color"),
            Some(OverseerValue::Color(_))
        ));

        // And child inherited (Title) exists
        let title = inst
            .children
            .iter()
            .find(|c| c.name == "Title")
            .expect("title child");
        assert_eq!(title.node_type, "string");
        assert!(
            matches!(title.parameters.get("value"), Some(OverseerValue::String(v)) if v == "Hello")
        );
    }
}

#[cfg(test)]
mod tests_aggregate_inherited_fields_persistence {
    use super::*;
    use crate::parser::parse_document;

    // This test ensures that editing inherited template fields (A,B) in list items triggers recomputation of C and total
    // without overwriting the aggregate node's formula value with a literal, across multiple selective edits.
    #[test]
    fn aggregate_formula_not_clobbered_across_two_selective_edits() {
        let input = r#"
        tab main {
            int total (value=$(L.map(|x| x/C).sum()))
            list L (entry=<T>) {
                <T> T__1 {}
            }
            div T {
                div { int A (value=2) }
                int B (value=3)
                int C (value=$(A*B))
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Helper: locate paths
        fn find<'a>(nodes: &'a [OverseerNode], path: &str) -> Option<&'a OverseerNode> {
            let mut cur: &[OverseerNode] = nodes;
            let mut found: Option<&OverseerNode> = None;
            for seg in path.split('/') {
                found = cur.iter().find(|n| n.name == seg);
                cur = &found?.children;
            }
            found
        }

        // Local helper to get mutable node by slash path
        fn find_node_by_path_mut<'a>(
            nodes: &'a mut [OverseerNode],
            path: &str,
        ) -> Option<&'a mut OverseerNode> {
            let parts: Vec<&str> = path.split('/').collect();
            let mut current: &mut [OverseerNode] = nodes;
            for (i, part) in parts.iter().enumerate() {
                let idx = current.iter().position(|n| n.name == *part)?;
                if i == parts.len() - 1 {
                    return Some(&mut current[idx]);
                }
                let next: *mut Vec<OverseerNode> = &mut current[idx].children as *mut _;
                // Safety: we only hold one mutable reference path at a time
                unsafe {
                    current = &mut *next;
                }
            }
            None
        }

        // Confirm initial total formula intact and computed shadow present
        let total = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(total.parameters.get("value"), Some(OverseerValue::Formula(s)) if s.contains("map(|x| x/C).sum()"))
        );
        let _initial_total_val = total.parameters.get(marks::COMPUTED_VALUE).cloned();

        // Simulate first selective edit: change A from 2 -> 5
        {
            let a_path = "main/L/T__1/A";
            if let Some(a_node) = find_node_by_path_mut(&mut nodes, a_path) {
                a_node
                    .parameters
                    .insert("value".to_string(), OverseerValue::Integer(5));
            }
            // What reads A, named rather than worked out: this test is about the
            // aggregate keeping its formula across selective edits, and the graph that used to
            // supply these was replaced.
            let to_update: std::collections::HashSet<String> = ["main/L/T__1/C", "main/total"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            resolve_specific_fields(&mut nodes, &to_update);
        }

        let total_after_first = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(
                total_after_first.parameters.get("value"),
                Some(OverseerValue::Formula(_))
            ),
            "Formula should persist after first edit"
        );
        let _after_first_val = total_after_first.parameters.get(marks::COMPUTED_VALUE).cloned();
        // NOTE: We expect this to change after selective propagation fix; current focus is persistence, so we don't assert difference yet.

        // Second selective edit: change B 3 -> 4
        {
            let b_path = "main/L/T__1/B";
            if let Some(b_node) = find_node_by_path_mut(&mut nodes, b_path) {
                b_node
                    .parameters
                    .insert("value".to_string(), OverseerValue::Integer(4));
            }
            // What reads B, named rather than worked out: this test is about the
            // aggregate keeping its formula across selective edits, and the graph that used to
            // supply these was replaced.
            let to_update: std::collections::HashSet<String> = ["main/L/T__1/C", "main/total"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            resolve_specific_fields(&mut nodes, &to_update);
        }

        let total_after_second = find(&nodes, "main/total").unwrap();
        assert!(
            matches!(
                total_after_second.parameters.get("value"),
                Some(OverseerValue::Formula(_))
            ),
            "Formula should persist after second edit"
        );
        let _after_second_val = total_after_second
            .parameters
            .get(marks::COMPUTED_VALUE)
            .cloned();
        // Similarly, skip asserting change pending selective propagation bug resolution.
        // Ensure still formula after two edits
        assert!(matches!(
            total_after_second.parameters.get("value"),
            Some(OverseerValue::Formula(_))
        ));
    }
}

#[cfg(test)]
mod tests_nested_named_container_defaults_in_list_items {
    use super::*;
    use crate::parser::parse_document;

    // When a list item template has a named container (e.g., per_item)
    // with several default fields, providing an override for one child
    // (e.g., per_item/calories) must preserve the defaults of the other
    // children (e.g., per_item/weight) in the resolved instance.
    #[test]
    fn list_item_named_container_preserves_sibling_defaults_on_child_override() {
        let input = r#"
        tab Root {
            div MealRecord (hidden=true) {
                div per_item {
                    float calories = 0.0
                    float weight = 100.0
                }
            }
            list Intake (entry=<MealRecord>) {
                - {
                    - per_item {
                        - calories = 250.0
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find Intake list item (resolved MealRecord)
        let root = nodes
            .iter()
            .find(|n| n.name == "Root")
            .expect("root present");
        let intake = root
            .children
            .iter()
            .find(|n| n.name == "Intake")
            .expect("intake present");
        assert_eq!(intake.node_type, "list");
        assert_eq!(intake.children.len(), 1);
        let item = &intake.children[0];
        assert_eq!(item.node_type, "MealRecord");

        // Access per_item fields
        let per_item = item
            .children
            .iter()
            .find(|c| c.name == "per_item")
            .expect("per_item present");
        // calories should be overridden
        let calories = per_item
            .children
            .iter()
            .find(|c| c.name == "calories")
            .expect("calories present");
        assert!(
            matches!(calories.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 250.0).abs() < 1e-6)
        );
        // weight should remain from template default (100.0)
        let weight = per_item
            .children
            .iter()
            .find(|c| c.name == "weight")
            .expect("weight present");
        assert!(
            matches!(weight.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 100.0).abs() < 1e-6)
        );
        // And weight should still be marked as template-derived (has _template_value)
        assert!(
            weight.parameters.contains_key(marks::TEMPLATE_VALUE),
            "weight should keep template marker since it wasn't overridden"
        );
    }

    // Multiple overrides in the same named container should not drop other defaults
    #[test]
    fn list_item_named_container_multiple_sibling_overrides_preserve_other_defaults() {
        let input = r#"
        tab Root {
            div T (hidden=true) {
                div group {
                    float a = 1.0
                    float b = 2.0
                    float c = 3.0
                    string label = "x"
                }
            }
            list L (entry=<T>) {
                - {
                    - group {
                        - a = 10.0
                        - c = 30.0
                        - label = "over"
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(list.children.len(), 1);
        let item = &list.children[0];
        assert_eq!(item.node_type, "T");
        let group = item.children.iter().find(|c| c.name == "group").unwrap();
        let a = group.children.iter().find(|c| c.name == "a").unwrap();
        let b = group.children.iter().find(|c| c.name == "b").unwrap();
        let c = group.children.iter().find(|c| c.name == "c").unwrap();
        let label = group.children.iter().find(|c| c.name == "label").unwrap();
        assert!(
            matches!(a.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 10.0).abs() < 1e-6)
        );
        assert!(
            matches!(c.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 30.0).abs() < 1e-6)
        );
        assert!(
            matches!(label.parameters.get("value"), Some(OverseerValue::String(v)) if v == "over")
        );
        // Non-overridden 'b' should remain default and carry template marker
        assert!(
            matches!(b.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 2.0).abs() < 1e-6)
        );
        assert!(b.parameters.contains_key(marks::TEMPLATE_VALUE));
    }

    // Deeply nested containers: overrides at inner level should preserve defaults of siblings at the same inner level
    #[test]
    fn list_item_deep_nested_container_child_override_preserves_inner_sibling_defaults() {
        let input = r#"
        tab Root {
            div T (hidden=true) {
                div outer {
                    div inner {
                        float x = 1.0
                        float y = 2.0
                    }
                    float z = 3.0
                }
            }
            list L (entry=<T>) {
                - {
                    - outer {
                        - inner {
                            - x = 10.0
                        }
                    }
                }
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let root = nodes.iter().find(|n| n.name == "Root").unwrap();
        let list = root.children.iter().find(|n| n.name == "L").unwrap();
        assert_eq!(list.children.len(), 1);
        let item = &list.children[0];
        assert_eq!(item.node_type, "T");
        let outer = item.children.iter().find(|c| c.name == "outer").unwrap();
        let inner = outer.children.iter().find(|c| c.name == "inner").unwrap();
        let x = inner.children.iter().find(|c| c.name == "x").unwrap();
        let y = inner.children.iter().find(|c| c.name == "y").unwrap();
        let z = outer.children.iter().find(|c| c.name == "z").unwrap();
        // Override applied
        assert!(
            matches!(x.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 10.0).abs() < 1e-6)
        );
        // Sibling default preserved with template marker
        assert!(
            matches!(y.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 2.0).abs() < 1e-6)
        );
        assert!(y.parameters.contains_key(marks::TEMPLATE_VALUE));
        // Unaffected cousin at outer level should remain default
        assert!(
            matches!(z.parameters.get("value"), Some(OverseerValue::Float(f)) if (*f - 3.0).abs() < 1e-6)
        );
        assert!(z.parameters.contains_key(marks::TEMPLATE_VALUE));
    }
}

/// The paths a pass works out, ordered so that whether any of them begins with a path is one
/// lookup rather than a look at each.
struct Targets<'a> {
    ordered: std::collections::BTreeSet<&'a str>,
}

impl<'a> Targets<'a> {
    fn new(paths: &'a std::collections::HashSet<String>) -> Self {
        Targets { ordered: paths.iter().map(String::as_str).collect() }
    }

    /// Whether some target is `path` or begins with it. Every string that begins with `path`
    /// sorts at or after it and before anything that does not, so the first target from `path`
    /// on is the one to ask.
    fn begins_one(&self, path: &str) -> bool {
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
fn one_pass_over(nodes: &mut Vec<OverseerNode>, targets: &std::collections::HashSet<String>) -> bool {
    let targets = Targets::new(targets);
    let root: *mut [OverseerNode] = nodes.as_mut_slice();
    let mut moved = false;
    FormulaEvaluator::begin_pass_over(root);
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
                &targets,
                level,
            ) {
                moved = true;
            }
        }
    }
    FormulaEvaluator::end_pass_memo();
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
                let context = EvaluationContext::new_with_current_and_parent(
                    node,
                    _parent_ptr.as_ref(),
                    current_path.to_vec(),
                    document,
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
                        OverseerValue::Formula(f) => FormulaEvaluator::work_out_once(current_path, declared, || {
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
                        FormulaEvaluator::work_out_once(current_path, "value", || {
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

// Note: child formula evaluation is handled via recursively_evaluate_node_formulas above

/// Compute UI sort keys for list items when a list declares sort-by (lambda or expression)
///
/// Every key is worked out against the document as it stands and only then written, so no key
/// sees another this phase wrote. That used to be done by evaluating against a clone of the whole
/// worked-out document, which cost more than the keys themselves.
fn compute_list_ui_sort_keys(nodes: &mut [OverseerNode]) {
    let mut keys: Vec<(Vec<usize>, OverseerValue)> = Vec::new();
    let mut at = Vec::new();
    let mut top = crate::addressing::Level::default();
    for (i, node) in nodes.iter().enumerate() {
        at.push(i);
        let (mut current_path, mut fresh) = crate::addressing::top_step(node, &mut top);
        let level = if crate::addressing::is_wrapper(node) { &mut top } else { &mut fresh };
        collect_sort_keys(node, &mut at, &mut current_path, nodes, level, &mut keys);
        at.pop();
    }
    for (at, key) in keys {
        let mut entry = &mut nodes[at[0]];
        for &c in &at[1..] {
            entry = &mut entry.children[c];
        }
        // Store as internal UI-only key
        entry.parameters.insert(marks::UI_SORT_KEY.to_string(), key);
    }
}

/// The sort keys under `node`, each with the child indices that lead to its entry from the
/// document's top.
fn collect_sort_keys(
    node: &OverseerNode,
    at: &mut Vec<usize>,
    current_path: &mut Vec<String>,
    document_root: &[OverseerNode],
    // Numbers this node's children in the path - see `addressing::Level`.
    level: &mut crate::addressing::Level,
    keys: &mut Vec<(Vec<usize>, OverseerValue)>,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};

    // Nor in a day drawn as a square, whose lists are not drawn - see `DRAWN_BY_STYLE`.
    if not_worked_out(node) || drawn_by_style(node) {
        return;
    }

    // For list nodes, if sort-by parameter is present (as Formula or String), compute per-item keys
    if node.node_type == "list" {
        if let Some(sort_expr_val) = crate::spellings::param(&node.parameters, "sort-by", &["sort_by"]) {
            if let Some(sort_src) = crate::entry_picker::lambda_of(sort_expr_val) {
                let parsed = FormulaEvaluator::parse_lambda(&sort_src);
                for (idx, child) in node.children.iter().enumerate() {
                    // Build context for evaluating against the child; bind as current and provide parent
                    let mut path = current_path.clone();
                    path.push(child.name.to_string());
                    let ctx = EvaluationContext::new_with_current_and_parent(
                        child,
                        Some(node),
                        path,
                        document_root,
                    );
                    let key = parsed
                        .as_ref()
                        .ok()
                        .and_then(|expr| {
                            FormulaEvaluator::evaluate_parsed_lambda_on_item(expr, &ctx, child).ok()
                        })
                        .unwrap_or(OverseerValue::Integer(idx as i64));
                    let mut entry_at = at.clone();
                    entry_at.push(idx);
                    keys.push((entry_at, key));
                }
            }
        }
    }

    // Recurse into children - a wrapper is no step of the path, see `addressing::Level`.
    for (c, child) in node.children.iter().enumerate() {
        at.push(c);
        if crate::addressing::is_wrapper(child) {
            collect_sort_keys(child, at, current_path, document_root, level, keys);
        } else {
            current_path.push(level.segment(&child.name));
            collect_sort_keys(
                child,
                at,
                current_path,
                document_root,
                &mut crate::addressing::Level::default(),
                keys,
            );
            current_path.pop();
        }
        at.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;
    use crate::types::Color;

    #[test]
    fn test_layout_resolution_vertical() {
        let input = r#"div Container (layout=vertical) {
            div child1 { string field = "First" }
            div child2 { string field = "Second" }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        assert_eq!(
            container.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );

        // Children should alternate to horizontal
        let child1 = &container.children[0];
        let child2 = &container.children[1];
        assert_eq!(
            child1.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            child2.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_horizontal() {
        let input = r#"div Container (layout=horizontal) {
            div child1 { string field = "First" }
            div child2 { string field = "Second" }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        assert_eq!(
            container.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );

        // Children should alternate to vertical
        let child1 = &container.children[0];
        let child2 = &container.children[1];
        assert_eq!(
            child1.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child2.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_inherit() {
        let input = r#"div Outer (layout=horizontal) {
            div Inner (layout=inherit) {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_opposite() {
        let input = r#"div Outer (layout=horizontal) {
            div Inner (layout=opposite) {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_layout_resolution_default_alternation() {
        let input = r#"div Outer {
            div Inner {
                div child { string field = "Test" }
            }
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let outer = &nodes[0];
        let inner = &outer.children[0];
        let child = &inner.children[0];

        // Default should be horizontal for root, then alternate
        assert_eq!(
            outer.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            inner.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            child.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn test_template_resolution() {
        let input = r#"
        div Task (hidden=true) {
            string description = ""
            checkbox complete = false
        }
        
        <Task> my_task {
            string description = "My custom task"
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // After resolution, we should still have both nodes (template and instance)
        // But hidden templates may be filtered out in actual rendering, not in tests
        debug_resolver!("Number of nodes after resolution: {}", nodes.len());
        for _node in nodes.iter() {
            debug_resolver!("Node {}: {} (type: {})", i, node.name, node.node_type);
        }

        // The environment's `me` stands in front of the document's own nodes, as a copy
        nodes.retain(|node| !crate::contexts::is_copy(node));

        // Find the resolved task (it should be the second node, or the only non-hidden one)
        let resolved_task = if nodes.len() == 2 {
            &nodes[1] // Both template and instance present
        } else {
            &nodes[0] // Only instance present (template filtered out)
        };

        debug_resolver!("Resolved task children: {}", resolved_task.children.len());
        for _child in resolved_task.children.iter() {
            debug_resolver!("  Child {}: {} (type: {})", i, child.name, child.node_type);
        }

        assert_eq!(resolved_task.node_type, "Task");
        // New behavior: copy all template fields, then merge overrides
        assert_eq!(resolved_task.children.len(), 2);
        // description should be overridden
        let description = resolved_task
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        assert_eq!(
            description.parameters.get("value"),
            Some(&OverseerValue::String("My custom task".to_string()))
        );
        // checkbox should be present with default value from template
        let complete = resolved_task
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete")
            .unwrap();
        assert_eq!(
            complete.parameters.get("value"),
            Some(&OverseerValue::Boolean(false))
        );
    }

    #[test]
    fn test_overrides_persist_through_unnamed_div_in_template() {
        // Template Bug has an unnamed div grouping fields. Instance overrides should persist.
        let input = r#"
        div Bug {
            string description = ""
            div {
                int storypoints = 1
                int priority = 0
                checkbox fixed = false
            }
        }

        list BugList (entry=<Bug>) {
            - {
                - description = "override text"
                - storypoints = 5
                - priority = 2
                - fixed = true
            }
        }
        "#;

        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find BugList list entry
        let bug_list = nodes
            .iter()
            .find(|n| n.name == "BugList")
            .expect("list present");
        assert_eq!(bug_list.node_type, "list");
        assert_eq!(bug_list.children.len(), 1);
        let item = &bug_list.children[0];
        // After resolution, list entry should be of type Bug with fields accessible (transparent unnamed div)
        assert_eq!(item.node_type, "Bug");
        // Fetch children in a transparent-aware way and verify overrides
        let children = item.get_accessible_children();
        let desc = children
            .iter()
            .copied()
            .find(|c| c.name == "description")
            .expect("description field");
        assert_eq!(
            desc.parameters.get("value"),
            Some(&OverseerValue::String("override text".to_string()))
        );
        let sp = children
            .iter()
            .copied()
            .find(|c| c.name == "storypoints")
            .expect("storypoints field");
        assert_eq!(sp.parameters.get("value"), Some(&OverseerValue::Integer(5)));
        let pr = children
            .iter()
            .copied()
            .find(|c| c.name == "priority")
            .expect("priority field");
        assert_eq!(pr.parameters.get("value"), Some(&OverseerValue::Integer(2)));
        let fx = children
            .iter()
            .copied()
            .find(|c| c.name == "fixed")
            .expect("fixed field");
        assert_eq!(
            fx.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );

        // Serialize and reparse to simulate a round-trip; overrides should persist
        let ser = crate::file_ops::FileOperations::serialize_nodes(&nodes).unwrap();
        let mut nodes2 = parse_document(&ser).unwrap().1;
        resolve_document(&mut nodes2);
        let bug_list2 = nodes2.iter().find(|n| n.name == "BugList").unwrap();
        let item2 = &bug_list2.children[0];
        let ch2 = item2.get_accessible_children();
        let f_desc = ch2
            .iter()
            .copied()
            .find(|c| c.name == "description")
            .expect("desc2");
        assert_eq!(
            f_desc.parameters.get("value"),
            Some(&OverseerValue::String("override text".to_string()))
        );
        let f_sp = ch2
            .iter()
            .copied()
            .find(|c| c.name == "storypoints")
            .expect("sp2");
        assert_eq!(
            f_sp.parameters.get("value"),
            Some(&OverseerValue::Integer(5))
        );
        let f_pr = ch2
            .iter()
            .copied()
            .find(|c| c.name == "priority")
            .expect("pr2");
        assert_eq!(
            f_pr.parameters.get("value"),
            Some(&OverseerValue::Integer(2))
        );
        let f_fx = ch2
            .iter()
            .copied()
            .find(|c| c.name == "fixed")
            .expect("fx2");
        assert_eq!(
            f_fx.parameters.get("value"),
            Some(&OverseerValue::Boolean(true))
        );
    }

    #[test]
    fn test_effective_layout_on_template_instance_container() {
        // Template declares a div; instance should be treated as container using _original_type
        let input = r#"
        div Outer (layout=vertical) {
            div Task (hidden=true) {
                string description = ""
            }
            <Task> my_task {
                string description = "Hello"
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the instance 'my_task' under Outer
        let outer = &nodes[0];
        let instance = outer
            .children
            .iter()
            .find(|c| c.name == "my_task")
            .expect("instance present");
        // Because parent layout is vertical, effective layout for children should be horizontal
        assert_eq!(
            instance.parameters.get(marks::EFFECTIVE_LAYOUT),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
    }

    #[test]
    fn a_style_stays_on_the_node_it_is_given_to() {
        let input = r#"div Container (font-color=blue, font-size=16px, background-color=red) {
            div Inner {
                string field = "Test"
            }
            string direct (font-color=green) = "Direct child"
        }"#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        let container = &nodes[0];
        let inner = &container.children[0];
        let field = &inner.children[0];
        let direct = &container.children[1];

        assert_eq!(
            container.parameters.get("font-color"),
            Some(&OverseerValue::Color(Box::new(Color::Named("blue".to_string()))))
        );
        for node in [inner, field, direct] {
            for param in ["font-size", "background-color"] {
                assert!(!node.parameters.contains_key(param), "{} was handed {}", node.name, param);
                assert!(!node.parameters.contains_key(&marks::template_of(param)));
            }
        }
        assert!(!inner.parameters.contains_key("font-color"));
        assert!(!field.parameters.contains_key("font-color"));
        assert_eq!(
            direct.parameters.get("font-color"),
            Some(&OverseerValue::Color(Box::new(Color::Named("green".to_string()))))
        );
    }

    #[test]
    fn test_serialize_standalone_template_instance_keeps_override_shorthand() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
        }
        <T> I {
            - A = 3
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // Expect concise override retained and inherited field omitted in the instance
        assert!(out.contains("<T> I {"));
        assert!(out.contains("- A = 3"));
        // Template block contains int B; instance should not add another occurrence
        let count_int_b = out.matches("int B").count();
        assert_eq!(
            count_int_b, 1,
            "should not serialize inherited B inside instance"
        );
        // Ensure the instance did not expand to concrete type assignment
        assert!(!out.contains("int A = 3"));
    }

    #[test]
    fn test_explicit_equal_override_is_preserved() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
        }
        <T> I {
            - B = 2
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // The explicit override of B should be preserved as a concise override
        assert!(out.contains("<T> I {"));
        assert!(
            out.contains("- B = 2"),
            "explicit override equal to default must persist"
        );
        // And it should not expand to a full field or duplicate the template field
        let count_int_b = out.matches("int B").count();
        assert_eq!(
            count_int_b, 1,
            "template field 'int B' should not be duplicated inside instance"
        );
    }

    #[test]
    fn test_instance_does_not_serialize_inherited_child() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div T {
            int A = 1
            int B = 2
            int C = 3
        }
        <T> I {
            - A = 3
            - B = 2
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // C should only appear in the template block, not inside the instance
        let count_int_c = out.matches("int C").count();
        assert_eq!(
            count_int_c, 1,
            "inherited C must not be serialized inside instance"
        );
        assert!(
            !out.contains("- C = 3"),
            "concise override for C must not appear since C was not overridden"
        );
    }

    #[test]
    fn test_inherited_styling_not_serialized_on_children() {
        use crate::file_ops::FileOperations;
        let input = r#"
        div Exercise (background-color=#ffcccc) {
            string Name = "Pushups"
            div History {
                list items(entry=div) {
                    div E1 { string when = "2024-01-01" }
                    div E2 { string when = "2024-01-02" }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let out = FileOperations::serialize_nodes(&nodes).expect("serialize");
        // Parent Exercise should have background-color emitted once
        assert!(out.contains("div Exercise (background-color=#ffcccc)"));
        // Children should not have background-color persisted
        let child_bc_mentions = out.matches("background-color").count();
        assert_eq!(
            child_bc_mentions, 1,
            "inherited background-color should not be serialized on children"
        );
    }

    #[test]
    fn test_background_color_formula_computes() {
        // Use r## to allow embedded sequences like "#abcd" without terminating the raw string
        let input = r##"
        div D (background-color=$(days_since(test_date) >= 1 ? "#4b0a0aff" : "#bba0a0ff")) {
            timestamp test_date(format="elapsed") = "2025-08-10T19:33:55.706634+00:00"
        }
        "##;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let d = &nodes[0];
        // Should have a computed background-color shadow
        assert!(d.parameters.contains_key("_computed_background-color"));
        let comp = d.parameters.get("_computed_background-color").unwrap();
        // Since test_date is at least 1 day before now, expect the first color branch
        match comp {
            OverseerValue::Color(color) => assert_eq!(**color, Color::Hex("#4b0a0aff".to_string())),
            OverseerValue::String(s) => assert_eq!(s, "#4b0a0aff"),
            _ => panic!("unexpected computed color: {:?}", comp),
        }
    }

    #[test]
    fn test_mount_defaults_and_validation() {
        let input = r#"
        div Root {
            mount M1 (source="history.os") { }
            mount M2 { }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let m1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "M1")
            .unwrap();
        let m2 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "M2")
            .unwrap();
        // M1: has source -> status defaults to 'unloaded'; lazy defaults true via _computed_lazy
        assert_eq!(
            m1.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("unloaded".to_string()))
        );
        assert_eq!(
            m1.parameters.get(marks::COMPUTED_LAZY),
            Some(&OverseerValue::Boolean(true))
        );
        // M2: missing source -> error status and _mount_error present
        assert_eq!(
            m2.parameters.get(marks::MOUNT_STATUS),
            Some(&OverseerValue::String("error".to_string()))
        );
        assert!(m2.parameters.get(marks::MOUNT_ERROR).is_some());
    }

    #[test]
    fn test_parent_bg_depends_on_child_formula_computes_on_load() {
        // Parent background-color references a child field that itself is a formula.
        let input = r##"
        div Parent (background-color=$(score > 0 ? "inherit" : "#000000ff")) {
            int score = $(1)
        }
    "##;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let parent = &nodes[0];
        let bg = parent
            .parameters
            .get("_computed_background-color")
            .cloned()
            .expect("bg computed");
        match bg {
            OverseerValue::String(_) | OverseerValue::Color(_) => {}
            other => panic!("unexpected bg: {:?}", other),
        }
    }

    #[test]
    fn test_chart_series_computed_simple() {
        let input = r#"
        div Root {
            div Data {
                div a { int t = 1 int v = 2 }
                div b { int t = 2 int v = 3 }
            }
            chart C {
                plot P1 (source="/Root/Data", x=$(x/t), y=$(x/v), color=red)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds should exist
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_X_MIN),
            Some(OverseerValue::Float(1.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_X_MAX),
            Some(OverseerValue::Float(2.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_Y_MIN),
            Some(OverseerValue::Float(2.0))
        ));
        assert!(matches!(
            chart.parameters.get(marks::COMPUTED_Y_MAX),
            Some(OverseerValue::Float(3.0))
        ));
        // Plot series should be computed
        let plot = chart.children.iter().find(|c| c.name == "P1").unwrap();
        let series = plot.parameters.get(marks::COMPUTED_SERIES).cloned().unwrap();
        match series {
            OverseerValue::String(s) => {
                assert!(s.contains("[1,2]"));
                assert!(s.contains("[2,3]"));
            }
            _ => panic!("expected string json series"),
        }
    }

    #[test]
    fn test_chart_series_with_timestamp_x_strings() {
        let input = r#"
        div Root {
            list History (entry=record) {
                - { string time = "2025-08-10T19:33:55.706634+00:00" float weight = 9.6 }
                - { string time = "2025-08-12T10:53:02.760779800+00:00" float weight = 10.2 }
            }
            chart C {
                plot P (source="/Root/History", x=$(|x| x/time), y=$(|x| x/weight))
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds must be computed and increasing in x
        let xmin = match chart.parameters.get(marks::COMPUTED_X_MIN) {
            Some(crate::types::OverseerValue::Float(f)) => *f,
            _ => -1.0,
        };
        let xmax = match chart.parameters.get(marks::COMPUTED_X_MAX) {
            Some(crate::types::OverseerValue::Float(f)) => *f,
            _ => -1.0,
        };
        assert!(xmax > xmin);
        // Plot should have _computed_series
        let plot = chart
            .children
            .iter()
            .find(|c| c.node_type == "plot")
            .unwrap();
        let ser = plot.parameters.get(marks::COMPUTED_SERIES);
        assert!(matches!(ser, Some(crate::types::OverseerValue::String(_))));
    }

    #[test]
    fn test_chart_series_with_processed_list_source() {
        let input = r#"
        div Root {
            list History (entry=record) {
                - { string time = "2025-08-10T19:33:55.706634+00:00" int reps = 12 }
                - { string time = "2025-08-12T10:53:02.760779800+00:00" int reps = 18 }
                - { string time = "2025-08-12T11:00:00.000000000+00:00" int reps = 22 }
            }
            chart C {
                // Use a processed list: only items with reps > 15
                plot P (source=$(/Root/History.filter(|x| x/reps > 15)), x=$(|x| x/time), y=$(|x| x/reps))
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let root = &nodes[0];
        let chart = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "chart")
            .unwrap();
        // Bounds must be computed
        assert!(chart.parameters.get(marks::COMPUTED_X_MIN).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_X_MAX).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_Y_MIN).is_some());
        assert!(chart.parameters.get(marks::COMPUTED_Y_MAX).is_some());
        // Plot should have _computed_series with two points (reps 18 and 22)
        let plot = chart
            .children
            .iter()
            .find(|c| c.node_type == "plot")
            .unwrap();
        if let Some(OverseerValue::String(s)) = plot.parameters.get(marks::COMPUTED_SERIES) {
            // Count occurrences of opening bracket '[' minus 1 for the array start, or parse
            let series: Vec<(f64, f64)> = serde_json::from_str(s).expect("valid series json");
            assert_eq!(series.len(), 2);
        } else {
            panic!("expected _computed_series string");
        }
    }

    /// The series a document's one plot draws, as (x, y) pairs.
    fn series_of_the_plot(input: &str) -> Vec<(f64, f64)> {
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        fn plot_in(node: &OverseerNode) -> Option<&OverseerNode> {
            if node.node_type == "plot" {
                return Some(node);
            }
            node.children.iter().find_map(plot_in)
        }
        let plot = nodes.iter().find_map(plot_in).expect("a plot");
        match plot.parameters.get(marks::COMPUTED_SERIES) {
            Some(OverseerValue::String(s)) => serde_json::from_str(s).expect("valid series json"),
            other => panic!("expected _computed_series string, got {:?}", other),
        }
    }

    #[test]
    fn a_plot_source_filter_reads_dot_dot_from_the_chart() {
        let series = series_of_the_plot(
            r#"
        div Root {
            int threshold = 15
            list History (entry=record) {
                - { int t = 1 int reps = 12 }
                - { int t = 2 int reps = 18 }
                - { int t = 3 int reps = 22 }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > ../threshold)), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 18.0), (3.0, 22.0)]);
    }

    #[test]
    fn a_plot_source_finds_an_entry_by_its_key() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record, key="name") {
                - { string name = "a" int t = 1 int reps = 12 }
                - { string name = "b" int t = 2 int reps = 18 }
            }
            chart C {
                plot P (source=$(/Root/History.find("b")), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 18.0)]);
    }

    #[test]
    fn a_plot_source_filters_then_finds() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record, key="name") {
                - { string name = "a" int t = 1 int reps = 12 }
                - { string name = "b" int t = 2 int reps = 18 }
                - { string name = "c" int t = 3 int reps = 22 }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > 15).find("c")), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(3.0, 22.0)]);
    }

    #[test]
    fn a_plot_source_reaches_a_list_through_an_unnamed_div() {
        let series = series_of_the_plot(
            r#"
        div Root {
            int factor = 10
            div {
                list History (entry=record) {
                    - { int t = 1 int reps = 12 }
                    - { int t = 2 int reps = 18 }
                }
            }
            chart C {
                plot P (source=$(/Root/History.filter(|x| x/reps > 15)), x=$(|x| x/t), y=$(|x| x/reps * ../../factor))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(2.0, 180.0)]);
    }

    #[test]
    fn a_plot_source_by_path_alone_draws_every_entry() {
        let series = series_of_the_plot(
            r#"
        div Root {
            list History (entry=record) {
                - { int t = 1 int reps = 12 }
                - { int t = 2 int reps = 18 }
            }
            chart C {
                plot P (source=$( /Root/History ), x=$(|x| x/t), y=$(|x| x/reps))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(1.0, 12.0), (2.0, 18.0)]);
    }

    #[test]
    fn a_plot_source_draws_the_days_of_a_calendar() {
        let series = series_of_the_plot(
            r#"
        div Root {
            div (hidden=true) {
                div Day {
                    int n = 0
                    int twice = $(n * 2)
                }
            }
            calendar Days (entry=<Day>, from="2026-11-01", to="2026-11-04") {
                - 2026-11-02 {
                    - n = 3
                }
                - 2026-11-04 {
                    - n = 5
                }
            }
            chart C {
                plot P (source=$(/Root/Days.cells().filter(|d| d/n > 0)), x=$(|d| d/n), y=$(|d| d/twice))
            }
        }
        "#,
        );
        assert_eq!(series, vec![(3.0, 6.0), (5.0, 10.0)]);
    }

    #[test]
    fn a_plot_source_gives_the_logical_path_of_its_list() {
        let input = r#"
        div Root {
            div {
                list History (entry=record, key="name") {
                    - { string name = "a" int reps = 12 }
                    - { string name = "b" int reps = 18 }
                }
            }
            chart C { }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        super::resolve_document(&mut nodes);
        let chart_path = vec!["Root".to_string(), "C".to_string()];
        for source in [
            "/Root/History",
            "History",
            "../History",
            "/Root/History.filter(|x| x/reps > 15)",
            "History.find(\"b\")",
        ] {
            let ctx = EvaluationContext::new(chart_path.clone(), &nodes);
            let (path, _) = FormulaEvaluator::evaluate_list_source_nodes(source, &ctx)
                .unwrap_or_else(|e| panic!("{}: {:?}", source, e));
            assert_eq!(path, vec!["Root".to_string(), "History".to_string()], "{}", source);
        }
    }

    // Note: additional integration tests for templated list items can be added once renderer/runtime semantics are finalized.

    #[test]
    fn test_formulas_inside_on_blocks_are_skipped_on_resolve() {
        // Ensure formulas within action payloads aren't evaluated during resolve (avoids recursion/crash)
        let input = r#"
div Root {
    string input = "Hello"
    list L (entry=string) { }
    button Create {
        on click {
            append(list="/Root/L") { - value = $(/Root/input) }
        }
    }
}
"#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        // Just resolving should not evaluate the formula inside on click block
        resolve_document(&mut nodes);
        // Find the on click node under Create and ensure its child parameter is still a Formula (no _computed_value)
        let root = &nodes[0];
        let btn = root
            .children
            .iter()
            .find(|c| c.name == "Create")
            .expect("Create button present");
        let on_click = btn
            .children
            .iter()
            .find(|c| c.node_type == "on" && c.name == "click")
            .expect("on click present");
        // Under on click, there's an append action with a child override node having value as Formula
        let append = on_click.children.first().expect("append action present");
        assert_eq!(append.node_type, "append");
        let ov = append.children.first().expect("override child present");
        // It should keep a Formula for 'value' and not have a computed shadow
        match ov.parameters.get("value") {
            Some(OverseerValue::Formula(_)) => {}
            other => panic!("expected raw Formula in action payload, got {:?}", other),
        }
        assert!(
            ov.parameters.get(marks::COMPUTED_VALUE).is_none(),
            "no computed shadow should be created under on-blocks"
        );
    }
}
