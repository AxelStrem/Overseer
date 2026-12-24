//! The commands the page sends, worked out once for both of the places it runs.
//!
//! The page is one build. In the desktop app its `invoke` reaches the Tauri commands in
//! `main.rs`; in a browser, `bridge.js` posts the same call to the server, and
//! `DocumentRoot::answer` takes it. Each command used to be written out in both: Tauri's with
//! typed parameters, the server's picking the same arguments out of JSON by hand. The two drifted -
//! one door applied what the page is showing to a command and the other did not, one read an
//! argument the other ignored - and nothing noticed, because nothing compared them.
//!
//! So each command here takes the arguments as the page sent them, as JSON, and reads them into a
//! struct of its own: what a command takes is said once, and both doors read it the same way.
//! What the page is showing (`shown_version`, `shown_read_from`) is part of every one that works
//! the document out, and applied here, so neither door can leave it out.
//!
//! What stays a door's own, on purpose:
//! - **Which document, and who may.** The server has many documents and many people: it resolves
//!   the name it is given under its root, checks the asker may read or change it, and passes the
//!   file's path and its full name. The desktop app has the one file the window opened, named by
//!   its path, and whoever is at the computer may do anything with it.
//! - **A document with no name.** The server refuses to work one out (`parse_overseer_content`),
//!   since a mount is written relative to the document that declares it and the server cannot
//!   guess which that is. The desktop works out a new document nobody has saved yet, which has no
//!   folder and so mounts nothing.
//! - **Watching.** What an open's mounts read is the server's to watch - see `watch` - and the
//!   server is handed the document to look at before its tabs are cut to stubs.
//! - **How a failure is said.** Each returns an `OverseerError`; the server says it as a
//!   `RequestError`, the desktop hands it to the page as it is.

use crate::app_api::{self, EntryWanted, EntryWrite, ResolvedDocument, ResolvedUpdate, ValueWrite};
use crate::types::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The arguments as one spelling each.
///
/// The page sends some arguments in both spellings at once - `shown_version` and `shownVersion`,
/// `entry_path` and `entryPath` - so that either door finds the one it reads; and Tauri's own
/// convention is the camelCase one. A struct with an alias for each would refuse an argument
/// given twice, so the names are made snake_case first, and where both were sent the snake_case
/// one is kept. Only the top level: what is inside an argument is the argument's own type's to
/// read, and those take either spelling of their fields.
pub fn spelled_once(args: &serde_json::Value) -> serde_json::Value {
    let Some(given) = args.as_object() else { return args.clone() };
    let mut once = serde_json::Map::with_capacity(given.len());
    for (name, value) in given.iter().filter(|(name, _)| !name.chars().any(|c| c.is_ascii_uppercase())) {
        once.insert(name.clone(), value.clone());
    }
    for (name, value) in given.iter().filter(|(name, _)| name.chars().any(|c| c.is_ascii_uppercase())) {
        once.entry(snake_case(name)).or_insert_with(|| value.clone());
    }
    serde_json::Value::Object(once)
}

fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            snake.push('_');
            snake.push(c.to_ascii_lowercase());
        } else {
            snake.push(c);
        }
    }
    snake
}

/// A command's arguments read into what it takes. A missing or malformed one is the caller's
/// mistake, and said as one.
fn read<T: DeserializeOwned>(command: &str, args: &serde_json::Value) -> Result<T> {
    serde_json::from_value(spelled_once(args)).map_err(|e| {
        OverseerError::ValidationError(format!("'{}' was not given what it takes: {}", command, e))
    })
}

/// The text the page is showing, which a change it sends is described against - see
/// `app_api::describing_for` and `app_api::reading_for`. Held for as long as the command runs.
#[derive(Deserialize, Default)]
struct Shown {
    #[serde(default)]
    shown_version: Option<String>,
    #[serde(default)]
    shown_read_from: Option<String>,
}

struct Showing {
    _version: app_api::Showing,
    _reads: app_api::ShowingReads,
}

impl Shown {
    fn apply(&self) -> Showing {
        Showing {
            _version: app_api::describing_for(self.shown_version.clone()),
            _reads: app_api::reading_for(self.shown_read_from.clone()),
        }
    }
}

/// A command that takes nothing beyond what the page is showing.
#[derive(Deserialize)]
struct Nothing {
    #[serde(flatten)]
    shown: Shown,
}

#[derive(Deserialize)]
struct Values {
    values: Vec<ValueWrite>,
    #[serde(flatten)]
    shown: Shown,
}

/// Set values, each named by the path of node names the page speaks in, as one change - see
/// `app_api::write_values_at`.
pub fn write_values(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Values { values, shown } = read("write_overseer_values", args)?;
    let _showing = shown.apply();
    app_api::write_values_at(path, document, values, session).map(|update| app_api::for_the_page(path, update))
}

/// What the page should show now that something else wrote the file - see `app_api::catch_up_at`.
pub fn catch_up(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Nothing { shown } = read("catch_up_overseer_document", args)?;
    let _showing = shown.apply();
    app_api::catch_up_at(path, document, session).map(|update| app_api::for_the_page(path, update))
}

/// What the document says to do when it is opened, for this viewer alone - see
/// `app_api::run_on_load_at`.
pub fn run_on_load(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Nothing { shown } = read("run_overseer_on_load", args)?;
    let _showing = shown.apply();
    app_api::run_on_load_at(path, document, session).map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct Tick {
    /// The nodes whose `on tick` is due; none is a tick of nothing.
    #[serde(default)]
    owners: Vec<String>,
    #[serde(flatten)]
    shown: Shown,
}

/// One tick of the page's clock, for this viewer alone - see `app_api::run_on_tick_at`.
pub fn run_tick(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Tick { owners, shown } = read("run_overseer_tick", args)?;
    let _showing = shown.apply();
    app_api::run_on_tick_at(path, document, session, &owners).map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct ShowMore {
    #[serde(default)]
    list_path: Vec<String>,
    /// A key to read back as far as: the entry a pressed chip names.
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    whole_tabs: Option<Vec<Vec<usize>>>,
    #[serde(flatten)]
    shown: Shown,
}

/// One window more of a list, for this viewer alone - see `app_api::show_more_at`.
pub fn show_more(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let ShowMore { list_path, until, whole_tabs, shown } = read("show_more_of_overseer_list", args)?;
    if list_path.is_empty() {
        return Err(OverseerError::ValidationError("'list_path' is required".into()));
    }
    let _showing = shown.apply();
    app_api::show_more_at(path, document, list_path, session, until.as_deref(), whole_tabs.as_deref())
        .map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct Tab {
    tab: Vec<usize>,
    /// As a stub rather than whole - see `app_api::read_tab_at`.
    #[serde(default)]
    as_stub: bool,
    /// The text to read it from, when the page has it; else the one `shown_version` names.
    #[serde(default)]
    content: Option<String>,
    #[serde(flatten)]
    shown: Shown,
}

/// A tab the page was sent as a stub, whole - see `app_api::read_tab_at`.
pub fn read_tab(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<Option<OverseerNode>> {
    let Tab { tab, as_stub, content, shown } = read("read_overseer_tab", args)?;
    let _showing = shown.apply();
    app_api::read_tab_at(path, document, session, &tab, content, shown.shown_version.as_deref(), as_stub)
}

#[derive(Deserialize)]
struct StubTexts {
    stubs: Vec<Vec<usize>>,
    names: Vec<String>,
    /// The text to read them from, when the page has it; else the one `shown_version` names.
    #[serde(default)]
    content: Option<String>,
    #[serde(flatten)]
    shown: Shown,
}

/// What the fields of these names hold under each of the stubs the page was sent, for a box that
/// narrows a list by them - see `app_api::read_stub_texts_at`.
pub fn read_stub_texts(
    args: &serde_json::Value,
    path: &str,
    document: &str,
    session: &str,
) -> Result<Option<Vec<Option<crate::tab_stubs::Texts>>>> {
    let StubTexts { stubs, names, content, shown } = read("read_overseer_stub_texts", args)?;
    let _showing = shown.apply();
    app_api::read_stub_texts_at(path, document, session, &stubs, &names, content, shown.shown_version.as_deref())
}

#[derive(Deserialize)]
struct ChipRecords {
    /// Each list's path of names, `project/History`.
    lists: Vec<String>,
    /// The text to read them from, when the page has it; else the one `shown_version` names.
    #[serde(default)]
    content: Option<String>,
    #[serde(flatten)]
    shown: Shown,
}

/// Every record of a chip the lists named give, of which an open sends only those its text names -
/// see `app_api::chip_records_at`.
pub fn chip_records(
    args: &serde_json::Value,
    path: &str,
    document: &str,
    session: &str,
) -> Result<app_api::ChipRecords> {
    let ChipRecords { lists, content, shown } = read("read_overseer_chip_records", args)?;
    let _showing = shown.apply();
    app_api::chip_records_at(path, document, session, &lists, content, shown.shown_version.as_deref())
}

#[derive(Deserialize)]
struct FormulaText {
    /// The node's path of names, as the page writes a value to it.
    node_path: Vec<String>,
    #[serde(default = "the_value")]
    parameter: String,
    /// The text to read it from, when the page has it; else the one `shown_version` names.
    #[serde(default)]
    content: Option<String>,
    #[serde(flatten)]
    shown: Shown,
}

fn the_value() -> String {
    "value".into()
}

/// The text of a formula the page was sent without it - see `app_api::formula_text_at`.
pub fn formula_text(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<Option<String>> {
    let FormulaText { node_path, parameter, content, shown } = read("read_overseer_formula", args)?;
    let _showing = shown.apply();
    app_api::formula_text_at(path, document, session, &node_path, &parameter, content, shown.shown_version.as_deref())
}

#[derive(Deserialize)]
struct Ensure {
    wanted: EntryWanted,
    #[serde(flatten)]
    shown: Shown,
}

/// Make sure a list has the entry a view is pointed at, and apply the edit that asked for it -
/// see `app_api::ensure_entry_at`.
pub fn ensure_entry(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Ensure { wanted, shown } = read("ensure_overseer_entry", args)?;
    let _showing = shown.apply();
    app_api::ensure_entry_at(path, document, wanted, session).map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct Placing {
    entry_path: Vec<String>,
    to_list_path: Vec<String>,
    /// The entry it goes in front of; none puts it last.
    #[serde(default)]
    before: Option<Vec<String>>,
    /// A field of the entry to write where it lands - see `app_api::move_entry_at`.
    #[serde(default)]
    setting: Option<ValueWrite>,
    #[serde(flatten)]
    shown: Shown,
}

/// Move an entry to a place in a list, as a drag asks.
pub fn move_entry(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Placing { entry_path, to_list_path, before, setting, shown } = read("move_overseer_entry", args)?;
    let _showing = shown.apply();
    app_api::move_entry_at(path, document, entry_path, to_list_path, before, setting, session)
        .map(|update| app_api::for_the_page(path, update))
}

/// Put a copy of an entry at a place in a list, as a drag with the copy key held asks.
pub fn copy_entry(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Placing { entry_path, to_list_path, before, setting, shown } = read("copy_overseer_entry", args)?;
    let _showing = shown.apply();
    app_api::copy_entry_at(path, document, entry_path, to_list_path, before, setting, session)
        .map(|update| app_api::for_the_page(path, update))
}

/// Several entries as one change, or one entry's fields: the page sends `entries` for cards
/// dragged together, and `entry_path` with `settings` for one.
#[derive(Deserialize)]
struct EntryFields {
    #[serde(default)]
    entries: Option<Vec<EntryWrite>>,
    #[serde(default)]
    entry_path: Vec<String>,
    #[serde(default)]
    settings: Option<Vec<ValueWrite>>,
    #[serde(flatten)]
    shown: Shown,
}

/// Write several fields of one entry, or of several, as one change, their handlers run - see
/// `app_api::set_in_entries_at`. The fields are named from their entry.
pub fn set_entry_fields(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let EntryFields { entries, entry_path, settings, shown } = read("set_overseer_entry_fields", args)?;
    let entries = match (entries, settings) {
        (Some(entries), _) => entries,
        (None, Some(settings)) => vec![EntryWrite { entry_path, settings }],
        (None, None) => {
            return Err(OverseerError::ValidationError("'entries', or 'settings' of 'entry_path', is required".into()))
        }
    };
    let _showing = shown.apply();
    app_api::set_in_entries_at(path, document, entries, session).map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    node_path: Vec<String>,
    event_name: String,
    /// What is typed into the page's textboxes, for this press to read. Absent is nothing typed.
    #[serde(default)]
    typed: Option<Vec<ValueWrite>>,
    /// Values to write before the handler runs, in the same change. Absent is none.
    #[serde(default)]
    writing: Option<Vec<ValueWrite>>,
    #[serde(flatten)]
    shown: Shown,
}

/// Run one handler - see `app_api::run_event_at`.
pub fn run_event(args: &serde_json::Value, path: &str, document: &str, session: &str) -> Result<ResolvedUpdate> {
    let Event { node_path, event_name, typed, writing, shown } = read("run_overseer_event", args)?;
    let _showing = shown.apply();
    app_api::run_event_at(
        path,
        document,
        node_path,
        event_name,
        session,
        typed.unwrap_or_default(),
        writing.unwrap_or_default(),
    )
    .map(|update| app_api::for_the_page(path, update))
}

#[derive(Deserialize)]
struct Open {
    content: String,
    /// The tabs the page wants whole, by index path - see `tab_stubs`. None sends every tab whole.
    #[serde(default)]
    whole_tabs: Option<Vec<Vec<usize>>>,
    #[serde(flatten)]
    shown: Shown,
}

/// A document worked out from its text, as this viewer sees it, with the tabs not shown sent as
/// stubs.
///
/// `document` is the document's name, which what is kept for the viewer is kept against, or none
/// for a new one the desktop has not saved. `opened` is shown the document before it is cut to
/// stubs, which leave out the mounts of the tabs not shown.
pub fn open(
    args: &serde_json::Value,
    document: Option<&str>,
    session: &str,
    opened: impl FnOnce(&[OverseerNode]),
) -> Result<Vec<OverseerNode>> {
    let Open { content, whole_tabs, shown } = read("parse_overseer_content", args)?;
    let _showing = shown.apply();
    open_text(content, whole_tabs, document, session, opened)
}

#[derive(Deserialize)]
struct OpenFile {
    #[serde(default)]
    whole_tabs: Option<Vec<Vec<usize>>>,
    #[serde(flatten)]
    shown: Shown,
}

/// A document opened from its file: what `open` answers for the text the file holds, and that
/// text by its version, which is all a page needs of it until something goes the long way - see
/// `app_api::text_of_version`.
#[derive(Serialize)]
pub struct Opened {
    pub nodes: Vec<OverseerNode>,
    pub version: String,
}

/// The document in the file at `path`, opened by one command. A page that asked for the text and
/// sent it back up to be worked out waited for two trips, one of them carrying the document.
pub fn open_file(
    args: &serde_json::Value,
    path: &str,
    document: &str,
    session: &str,
    opened: impl FnOnce(&[OverseerNode]),
) -> Result<Opened> {
    let OpenFile { whole_tabs, shown } = read("open_overseer_document", args)?;
    let _showing = shown.apply();
    let content = crate::writelock::read_to_string(path)
        .map_err(|e| OverseerError::IoError(format!("could not read the file: {}", e)))?;
    let version = app_api::version_of(&content);
    let nodes = open_text(content, whole_tabs, Some(document), session, opened)?;
    Ok(Opened { nodes, version })
}

fn open_text(
    content: String,
    whole_tabs: Option<Vec<Vec<usize>>>,
    document: Option<&str>,
    session: &str,
    opened: impl FnOnce(&[OverseerNode]),
) -> Result<Vec<OverseerNode>> {
    // Worked out as this viewer sees it. Without that, opening a document showed what it authored
    // while the day this viewer had moved to was still being remembered - so the next press
    // stepped back from the remembered day and the display jumped a day at once.
    let mut nodes = match document {
        Some(named) => app_api::load_document_for(content, named, session)?,
        None => app_api::load_document(content)?,
    };
    opened(&nodes);
    // Before the stubs, so the text of a tab sent as one names keys too.
    crate::tab_stubs::keep_named_chip_records(&mut nodes);
    if let Some(whole) = whole_tabs {
        crate::tab_stubs::stub_unshown_tabs(&mut nodes, &whole);
    }
    Ok(nodes)
}

#[derive(Deserialize)]
struct Edit {
    content: String,
    #[serde(default)]
    changed_fields: Vec<String>,
    #[serde(default)]
    changed_field_values: Option<HashMap<String, OverseerValue>>,
    #[serde(flatten)]
    shown: Shown,
}

/// Resolve an edited text and answer with what changed, where that can be said - see
/// `app_api::resolve_selective_update`.
pub fn edit_update(args: &serde_json::Value) -> Result<ResolvedUpdate> {
    let Edit { content, changed_fields, changed_field_values, shown } =
        read("parse_overseer_content_selective_update", args)?;
    let _showing = shown.apply();
    app_api::resolve_selective_update(content, changed_fields, changed_field_values)
}

/// Resolve an edited text, answering with the whole document and its text - see
/// `app_api::resolve_selective_with_text`.
pub fn edit_with_text(args: &serde_json::Value) -> Result<ResolvedDocument> {
    let Edit { content, changed_fields, changed_field_values, shown } =
        read("parse_overseer_content_selective_with_text", args)?;
    let _showing = shown.apply();
    app_api::resolve_selective_with_text(content, changed_fields, changed_field_values)
}

#[derive(Deserialize)]
struct TextEvent {
    content: String,
    #[serde(default)]
    node_path: Vec<String>,
    event_name: String,
    #[serde(flatten)]
    shown: Shown,
}

/// Run an event on a text, answering with what changed where possible - see
/// `app_api::execute_event_update`. Nothing is written: the page saves the text it gets back.
pub fn text_event_update(args: &serde_json::Value) -> Result<ResolvedUpdate> {
    let TextEvent { content, node_path, event_name, shown } = read("execute_overseer_event_update", args)?;
    let _showing = shown.apply();
    app_api::execute_event_update(content, node_path, event_name)
}

/// Run an event on a text, answering with the whole document and its text - see
/// `app_api::execute_event_on_text`.
pub fn text_event_with_text(args: &serde_json::Value) -> Result<ResolvedDocument> {
    let TextEvent { content, node_path, event_name, shown } = read("execute_overseer_event_with_text", args)?;
    let _showing = shown.apply();
    app_api::execute_event_on_text(content, node_path, event_name)
}
