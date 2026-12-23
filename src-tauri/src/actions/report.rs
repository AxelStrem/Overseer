//! What an action changed, noted as it runs and handed to whoever ran it.

use crate::formula_evaluator::FormulaEvaluator;
use crate::types::OverseerValue;
use super::pressing::shape_moved;

/// What an action touched.
///
/// An action reported nothing until now, so the only safe thing to do after one was to serialize
/// the document, parse it again and resolve the lot - because an append or a remove moves the
/// addresses of everything after it, and nothing said whether this action was that kind. Most are
/// not: a `set`, an `inc`, a `toggle` change one value, and the dependency graph already knows
/// what reads it.
#[derive(Default, Debug, Clone)]
pub struct Changed {
    /// The addresses whose values moved, named the way the dependency graph names them.
    pub fields: Vec<String>,
    /// Whether the shape of the document changed - an entry added, removed or reordered. When it
    /// did, every address after the change may mean something else.
    pub structural: bool,
    /// The changes of shape that can be followed, in the order they were made: an entry made in a
    /// list or taken out of one. The graph can be carried through those - see
    /// `app_api::follow_the_shape` - rather than the whole document worked out again.
    pub shapes: Vec<Shape>,
    /// The changes of shape already followed between two actions of the press - see
    /// `app_api::settle_so_far` - and so no longer in `shapes`, which is what is still to follow.
    /// They are changes all the same: a list with parts or in a mount that one reached is written
    /// to its files, and finishing a project's item, whose append to History was followed before
    /// the item was taken out of Items, wrote the record into the document rather than its part.
    pub followed: Vec<Shape>,
    /// Whether the shape moved in a way `shapes` does not say - a list cleared, reordered or
    /// copied into, a mount brought in. Then nothing short of working the document out whole will
    /// do, which is what every change of shape did before `shapecost`.
    pub shape_unknown: bool,
    /// Whether a write landed on a parameter rather than a value - `set (path="cal:span")`. A
    /// parameter can say what a node is - a calendar's span, a mount's file - where a value only
    /// says what it holds, so a tree written so is measured again when it is held - see
    /// `document_cache::own_nodes_as_taken`.
    pub parameters_written: bool,
    /// Whether a field was given back to its template, whose value for it only the document's text
    /// leads to - see `app_api::read_again_from_its_text`.
    pub read_again: bool,
    /// Writes the document said belong to whoever is looking rather than to the document -
    /// `mutable="guarded"`, in force here or anywhere above. They are named and their values
    /// carried out rather than written down, and the caller decides where a viewer's state
    /// lives. The document is left exactly as it was.
    pub view_state: Vec<(String, OverseerValue)>,
    /// Whether anything ran that could have changed the document.
    ///
    /// A press whose handler only asked for a field to be opened, or whose `if` let nothing
    /// through, leaves the document exactly as it was - and working it out again anyway cost as
    /// much as opening it, which on tasks.os is most of a second between tapping and typing.
    ///
    /// Erring towards yes, because a no skips working the document out: every action but those
    /// two says yes, so does noting any change, and so does every way into this module that
    /// changes a document without an action - a write, an entry made or taken out.
    pub acted: bool,
    /// A field the press asked to have opened for editing, by address - see `start_editing`.
    ///
    /// Opening one is the page's business, so the action names it and the page does it. An
    /// address rather than child indices, because a later action in the same press may add or
    /// remove entries, and the indices are only worked out once the document has settled.
    pub start_editing: Option<String>,
    /// Divs the press asked to have folded, unfolded or toggled, by address and in order - see
    /// `fold`. A fold is a view, never a fact, so like opening a field it is the page's to do.
    pub folds: Vec<(String, FoldHow)>,
    /// Boxes that narrow a list, by address, and what the press asked each to hold - see
    /// `narrow`. What such a box holds is a view, as a fold is, so it too is the page's to do.
    pub narrowings: Vec<(String, String)>,
    /// Operations the press asked the host for, in order - see `call`. The host is whoever shows
    /// the document, so like a fold they are the page's to do, after the press's writes.
    pub calls: Vec<Call>,
}

/// The operations a `call` may ask for. The page has one of each, or says it has not - the
/// desktop has no accounts, the browser opens no files from the disk.
pub const OPERATIONS: &[&str] = &[
    "open", "undo", "look", "save_profile", "change_password", "make_key", "drop_key", "invite",
    "reset_password", "sharing", "sharing_reach", "sign_out", "copy", "fold_drawer", "source", "open_file", "new_file", "new_document", "describe",
];

/// One operation asked of the host: which, with what, and the guarded field, by address, that
/// what it answers is written into.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Call {
    pub name: String,
    pub args: std::collections::BTreeMap<String, serde_json::Value>,
    pub into: Option<String>,
}

impl Changed {
    /// Every change of shape the press made, followed already or not, in the order it made them.
    pub fn every_shape(&self) -> impl Iterator<Item = &Shape> {
        self.followed.iter().chain(self.shapes.iter())
    }

    /// Every address whose value moved in the document the press worked on: the document's, and
    /// the viewer's as well. A viewer's value is not written down, but it was written into the
    /// tree the caller is about to show, and what reads it has to be worked out again just the
    /// same. Left out, a press that moved only a viewer's values reached nothing through the
    /// graph, and the document was worked out whole for it.
    pub fn moved(&self) -> Vec<String> {
        let mut moved = self.fields.clone();
        for (address, _) in &self.view_state {
            if !moved.contains(address) {
                moved.push(address.clone());
            }
        }
        moved
    }

    /// The entries the press made, each as its list and its name were then, when that and
    /// writing values is all it did: nothing taken out or moved, no mount brought in, no
    /// parameter written. Nothing made, for a press that wrote values alone.
    pub fn entries_made(&self) -> Option<Vec<(&str, &str)>> {
        if self.shape_unknown || self.parameters_written {
            return None;
        }
        self.every_shape()
            .map(|shape| match shape {
                Shape::Added { list, entry } => Some((list.as_str(), entry.as_str())),
                Shape::Removed { .. } => None,
            })
            .collect()
    }
}

/// What a fold action asks of the div it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FoldHow {
    Fold,
    Unfold,
    Toggle,
}

/// An entry made in a list or taken out of one, named the way the dependency graph names them.
///
/// `entry` is what the entry was called at that moment. In a list that names its entries by place
/// that is not what the text calls it afterwards - see `resolver::name_entries_as_parsed` - and
/// the settle works out the difference.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Added { list: String, entry: String },
    Removed { list: String, entry: String },
}

impl Shape {
    pub fn list(&self) -> &str {
        match self {
            Shape::Added { list, .. } | Shape::Removed { list, .. } => list,
        }
    }
}

/// A write whose actions change the document worked out for `text`, whose graph says what reads
/// what - see `follow_against`.
pub struct Following {
    pub text: String,
    /// The graph, once a change of shape has been followed with it between two actions. Taken
    /// out of the cache for the rest of the write, because it describes the document as it is
    /// becoming rather than the text it was held under - and a write that fails halfway leaves
    /// no graph behind rather than a wrong one.
    pub graph: Option<crate::dependencies::Graph>,
    /// How many of the report's fields a settle between actions has already seen to.
    pub fields_settled: usize,
    /// And of the viewer's values. A guarded press writes nothing else, and a settle at the end
    /// that saw to them all again redid everything the settle between actions had done.
    pub viewers_settled: usize,
}

thread_local! {
    /// Whether whoever asked is going to work the document out afterwards - see
    /// `caller_will_settle_it`.
    static CALLER_SETTLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// See `follow_against`.
    static FOLLOWING: std::cell::RefCell<Option<Following>> = const { std::cell::RefCell::new(None) };
    /// Collected here rather than returned, because an action runs six levels down through
    /// `if` blocks and mount handlers, and threading a return through all of them would touch
    /// every arm to say nothing. The same shape as `dependencies::start_recording`.
    pub(super) static REPORT: std::cell::RefCell<Option<Changed>> = const { std::cell::RefCell::new(None) };
}

/// Start noting what actions change. Anything previously noted is discarded.
///
/// For a caller that does not work the document out afterwards, so the event settles it itself.
pub fn start_reporting() {
    CALLER_SETTLES.with(|it| it.set(false));
    FOLLOWING.with(|f| *f.borrow_mut() = None);
    REPORT.with(|r| *r.borrow_mut() = Some(Changed::default()));
}

/// Held by whoever starts reporting, so that a change that fails before its report is taken leaves
/// none behind: the next one on this thread would find itself reported, or think its caller
/// settles it.
#[must_use]
pub fn reporting_ends_here() -> ReportingEnds {
    ReportingEnds
}

pub struct ReportingEnds;

impl Drop for ReportingEnds {
    fn drop(&mut self) {
        CALLER_SETTLES.with(|it| it.set(false));
        let _report = REPORT.with(|r| r.borrow_mut().take());
    }
}

/// Say that the document these actions change is the one worked out for this text, as the cache
/// holds it - so the graph held for the text describes it, and a change of shape can be followed
/// through the graph rather than the document worked out whole. Said after reporting starts, and
/// forgotten when it next does.
///
/// Only a caller holding exactly that document may say it: one worked out for a viewer, or with
/// something held in view, is not what the graph was recorded against.
///
/// Forgotten when the guard goes, so a write that fails halfway leaves nothing behind for the next
/// thing this thread runs to follow a different document with.
#[must_use]
pub fn follow_against(text: &str) -> FollowingGuard {
    FOLLOWING.with(|f| {
        *f.borrow_mut() = Some(Following { text: text.to_string(), graph: None, fields_settled: 0, viewers_settled: 0 })
    });
    FollowingGuard
}

pub struct FollowingGuard;

impl Drop for FollowingGuard {
    fn drop(&mut self) {
        FOLLOWING.with(|f| *f.borrow_mut() = None);
    }
}

/// Stop following, and take what was being followed.
pub(crate) fn stop_following() -> Option<Following> {
    FOLLOWING.with(|f| f.borrow_mut().take())
}

/// Carry on following, with what a settle between actions made of it.
pub(crate) fn keep_following(following: Following) {
    FOLLOWING.with(|f| *f.borrow_mut() = Some(following));
}

/// What the report says so far, for a settle between actions: the fields, the changes of shape not
/// yet seen to, and whether one could not be said.
pub(crate) fn report_so_far() -> Option<(Vec<String>, Vec<Shape>, bool)> {
    REPORT.with(|r| {
        r.borrow()
            .as_ref()
            .map(|changed| (changed.fields.clone(), changed.shapes.clone(), changed.shape_unknown))
    })
}

/// The viewer's values written so far, for a settle between actions - see `Changed::moved`. Not
/// counted as the fields are, so all of them are settled each time: a few values worked out twice.
pub(crate) fn viewers_so_far() -> Vec<String> {
    REPORT.with(|r| {
        r.borrow()
            .as_ref()
            .map(|changed| changed.view_state.iter().map(|(address, _)| address.clone()).collect())
            .unwrap_or_default()
    })
}

/// The first `seen` changes of shape have been seen to, and are not the caller's to settle again.
pub(crate) fn shapes_seen_to(seen: usize) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            let seen: Vec<Shape> = changed.shapes.drain(..seen.min(changed.shapes.len())).collect();
            changed.followed.extend(seen);
        }
    });
}

/// Stop, and take what was noted. `None` when nobody asked.
pub fn take_report() -> Option<Changed> {
    REPORT.with(|r| r.borrow_mut().take())
}

/// Whether what has been noted so far reaches the document itself - a value written down, or its
/// shape moved - rather than only what the viewer is looking at. See `app_api::run_on_load_at`.
pub fn wrote_the_document() -> bool {
    REPORT.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|changed| !changed.fields.is_empty() || changed.structural)
    })
}

/// A parameter was written rather than a value - see `Changed::parameters_written`.
pub(super) fn note_parameter_written() {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.parameters_written = true;
        }
    });
}

/// What was written can only be told by reading the document's text again - see
/// `Changed::read_again`.
pub(super) fn note_read_again() {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.read_again = true;
        }
    });
}

/// One value moved, at this address.
pub(super) fn note_field(address: String) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.acted = true;
            if !changed.fields.contains(&address) {
                changed.fields.push(address);
            }
        }
    });
}

/// Whether whoever asked for this event is going to work the document out afterwards.
///
/// Said by the caller rather than guessed at. Three of the four callers that collect a report
/// do settle - both of `execute_event_update`'s endings resolve, `change_document` resolves or
/// asks the graph, and the bot's door resolves outright - so the resolve at the end of the event
/// is work done twice for them. `execute_event_on_text` does not, and has to be told apart.
///
/// It used to be guessed at, as "a report is being collected and the shape has not moved", and
/// the second half of that was wrong: a caller that settles does so whether the shape moved or
/// not. What it cost was exactly the case the guess was meant to protect - pressing a button
/// that appends worked the whole document out at the end of the event and again in the caller,
/// which on the food tracker was 800 ms of the 1,600 a logged meal took.
pub(super) fn caller_will_settle_it() -> bool {
    CALLER_SETTLES.with(|it| it.get()) && REPORT.with(|r| r.borrow().is_some())
}

/// A write the document says is the viewer's. Noted and not made.
fn note_view_state(address: String, value: OverseerValue) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.acted = true;
            changed.view_state.push((address, value));
        }
    });
}

/// One value written, at this address, reported as the document's or as the viewer's.
///
/// Every action that writes a single field goes through here, so none can forget to ask: `set`
/// used to be the only one that did, and a `toggle` on a guarded fold flag wrote the viewer's
/// fold into the file.
pub(super) fn note_write(viewers: bool, address: String, value: OverseerValue) {
    if viewers {
        note_view_state(address, value);
    } else {
        note_field(address);
    }
}

/// A value as the page takes it: numbers and truth as themselves, everything else as its text.
pub(super) fn plain(value: &OverseerValue) -> serde_json::Value {
    match value {
        OverseerValue::Null => serde_json::Value::Null,
        OverseerValue::Integer(i) => serde_json::Value::from(*i),
        OverseerValue::Float(f) => serde_json::Number::from_f64(*f)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(crate::numbers::write_float(*f))),
        OverseerValue::Boolean(b) => serde_json::Value::Bool(*b),
        other => serde_json::Value::String(FormulaEvaluator::value_to_string(other)),
    }
}

/// The same, for a caller that will work the document out once the event is done.
///
/// Saying so is what lets the event skip the resolve at its end. Say it only if you resolve
/// afterwards on every path out, including the one where the shape moved.
pub fn start_reporting_and_settling() {
    start_reporting();
    CALLER_SETTLES.with(|it| it.set(true));
}

thread_local! {
    /// The textboxes a copy took its values from during this press, named the way the page named
    /// them - see `hold_typed_text`.
    pub(super) static EMPTIED: std::cell::RefCell<Vec<Vec<String>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The textboxes a copy used during this press, for the page to empty. Taken once.
pub fn take_emptied() -> Vec<Vec<String>> {
    EMPTIED.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

pub(super) fn note_emptied(key: &str) {
    if let Ok(path) = serde_json::from_str::<Vec<String>>(key) {
        EMPTIED.with(|e| {
            let mut e = e.borrow_mut();
            if !e.contains(&path) {
                e.push(path);
            }
        });
    }
}

/// Something ran that may have changed the document.
pub(crate) fn note_acted() {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.acted = true;
        }
    });
}

/// The field to open for editing once the press is answered. The last one asked for wins.
pub(super) fn note_start_editing(address: String) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.start_editing = Some(address);
        }
    });
}

/// A div to fold, unfold or toggle once the press is answered, after any asked for before it.
pub(super) fn note_fold(address: String, how: FoldHow) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.folds.push((address, how));
        }
    });
}

/// A box that narrows a list, and what to put in it once the press is answered.
pub(super) fn note_narrow(address: String, value: String) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.narrowings.push((address, value));
        }
    });
}

/// An operation for the host to run once the press is answered, after any asked for before it.
pub(super) fn note_call(call: Call) {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.calls.push(call);
        }
    });
}

/// The document's shape moved, so no address can be trusted to still mean what it did.
pub(super) fn note_structural() {
    shape_moved();
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.acted = true;
            changed.structural = true;
            changed.shape_unknown = true;
        }
    });
}

/// The document's shape moved in a way that can be said - see `Shape`.
pub(super) fn note_shape(shape: Shape) {
    shape_moved();
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.acted = true;
            changed.structural = true;
            changed.shapes.push(shape);
        }
    });
}

/// Whatever a settle between actions could not follow, the caller cannot either.
pub(crate) fn note_shape_unknown() {
    REPORT.with(|r| {
        if let Some(changed) = r.borrow_mut().as_mut() {
            changed.shape_unknown = true;
        }
    });
}
