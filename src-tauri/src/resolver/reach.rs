//! What was read from past a window while a document is worked out, and the entries held in view
//! for it: noted, guessed from the last time, and reached through links.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::{BROUGHT_IN_WITH, NOT_WORKED_OUT, READS_NOTED};
use super::calendar::drawn_by_style;
use super::windows::{leaves_anything_unworked, not_worked_out};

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
    pub(super) static REACHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static COLLECTING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static REACHED: std::cell::RefCell<std::collections::HashSet<(String, String)>> =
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
pub(super) fn note_reads_of(entry: &mut OverseerNode, list: &str, only_held: bool) {
    entry
        .parameters
        .insert(READS_NOTED.to_string(), OverseerValue::String(list.to_string()));
    if only_held && GUESSING.with(std::cell::Cell::get) {
        WOKEN.with(|woken| {
            woken.borrow_mut().insert((list.to_string(), entry.name.to_string()));
        });
    }
}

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
pub(super) type FormulaPair = (crate::types::Name, std::sync::Arc<str>);

/// What a working out reached past what a document shows - see `Guessing`.
pub(super) type Guess = Vec<(String, String)>;

/// What each document's last working out reached, by `guess_key`. Shared between threads: the
/// server works a document out on whichever thread takes the request.
static GUESSES: std::sync::Mutex<Option<std::collections::HashMap<String, Guess>>> =
    std::sync::Mutex::new(None);

/// How many documents' guesses are kept; past it they are forgotten and made again.
const GUESSES_KEPT: usize = 256;

/// What a document is known by among the guesses: the names at its top. Not its file, which a
/// write works it out without: two documents of the same names share a guess, and each one that
/// takes the other's only takes a guess that fails.
pub(super) fn guess_key(nodes: &[OverseerNode]) -> String {
    // Not the contexts a working out puts beside the top, which the text it starts from lacks.
    let top: Vec<&str> = nodes
        .iter()
        .filter(|n| !crate::contexts::is_context(n))
        .map(|n| n.name.as_str())
        .collect();
    top.join(",")
}

pub(super) fn guess_for(key: &str) -> Guess {
    GUESSES
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|g| g.get(key).cloned()))
        .unwrap_or_default()
        .into_iter()
        .filter(|(list, entry)| !is_held(list, entry))
        .collect()
}

pub(super) fn keep_guess(key: String, guess: Guess) {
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
pub(super) struct Guessing {
    was: bool,
    stuck: std::collections::HashSet<(String, String)>,
    read: std::collections::HashMap<String, std::collections::HashSet<String>>,
    woken: std::collections::HashSet<(String, String)>,
}

impl Guessing {
    pub(super) fn start() -> Self {
        Guessing {
            was: GUESSING.with(|g| g.replace(true)),
            stuck: STUCK.with(|s| std::mem::take(&mut *s.borrow_mut())),
            read: READ_FROM_OUTSIDE.with(|r| std::mem::take(&mut *r.borrow_mut())),
            woken: WOKEN.with(|w| std::mem::take(&mut *w.borrow_mut())),
        }
    }

    /// Start over, for another working out.
    pub(super) fn clear(&self) {
        STUCK.with(|s| s.borrow_mut().clear());
        READ_FROM_OUTSIDE.with(|r| r.borrow_mut().clear());
        WOKEN.with(|w| w.borrow_mut().clear());
    }

    /// Whether this guess held: nothing it held was read without being worked out, and each entry
    /// it alone worked out was read from outside - see the comment above `GUESSING`.
    pub(super) fn held(&self, guess: &[(String, String)]) -> bool {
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
    pub(super) fn read(&self) -> Vec<(String, String)> {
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
    let _reaching = crate::scoped::put_value(&REACHING, true);
    work()
}

/// Run what is the resolver's own reading of entries, which reaches nothing - see `note_reached`.
pub(super) fn not_reaching<T>(work: impl FnOnce() -> T) -> T {
    let _not_reaching = crate::scoped::put_value(&REACHING, false);
    work()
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

pub(super) fn is_held(list: &str, entry: &str) -> bool {
    HELD.with(|held| held.borrow().iter().any(|(l, e)| l == list && e == entry))
}

/// Note the entries the document's links name, as a formula reading them would.
///
/// A `link="/doc/History[key=$(../selected_date)]"` is followed by the page, in the document it is
/// sent, so the entry it names has to be in it worked out even when the list's window leaves it
/// out. The key is found the way the page finds it - each `$(...)` worked out from the link's own
/// node, then compared as the list's `key-precision` reads it - and only that entry is reached.
pub(super) fn reach_links(nodes: &[OverseerNode]) {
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

pub(super) fn plain_key(value: &OverseerValue) -> Option<String> {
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
