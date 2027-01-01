//! Serving documents over HTTP.
//!
//! The logic lives here rather than in the request handlers so it can be tested without a
//! socket, and so the handlers stay thin enough to read. Everything here is about *which*
//! document, and whether the caller is allowed to ask for it; what a document is remains
//! [`crate::app_api`]'s business, shared with the desktop app so the two cannot drift.

use crate::marks;
use crate::actions::ActionExecutor;
use crate::app_api;
use crate::page_commands;
use crate::docmgr::manager::DocumentManager;
use crate::types::*;
use std::path::{Component, Path, PathBuf};

/// What a document of the libraries bases are found in is named by, before its path there:
/// `library:projects/project_template.os` - see `Documents::library_file`.
pub const LIBRARY: &str = "library:";

/// Whether a name is an account's username.
type IsAccount = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// The directory documents are served from. Nothing outside it is reachable.
#[derive(Clone)]
pub struct DocumentRoot {
    root: PathBuf,
    /// Whether a name is someone's username, when the server keeps accounts: the first part of a
    /// document's name that is one names that person's folder - see `named`.
    accounts: Option<IsAccount>,
}

impl std::fmt::Debug for DocumentRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentRoot")
            .field("root", &self.root)
            .field("accounts", &self.accounts.is_some())
            .finish()
    }
}

/// The documents whoever asks can reach, as `DocumentRoot::listing` answers.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Listing {
    /// Every one of them, each by its full name.
    pub documents: Vec<String>,
    /// Their own.
    pub mine: Vec<String>,
    /// What others share with them, by owner.
    pub shared: std::collections::BTreeMap<String, Vec<String>>,
    /// What is shared with everyone, theirs included.
    pub public: Vec<String>,
}

/// One entry of a `sharing.os` and what it comes to, as `DocumentRoot::sharing_reach` answers.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Reach {
    /// The entry as written.
    pub document: String,
    pub with: String,
    pub can: String,
    /// The documents it covers now, each by its full name.
    pub documents: Vec<String>,
    /// The accounts it is with, and `everyone` if it is.
    pub people: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum RequestError {
    /// The name is not one this server will look up, regardless of what is on disk.
    Rejected(String),
    NotFound(String),
    Failed(String),
    /// A press the document said no to, with the sentence it gave - see `refuse`.
    Refused(String),
    /// Nobody is signed in, and what was asked for is not shared with everyone - or is not
    /// there, which is answered the same way.
    SignIn,
    /// The document is shared with whoever asked to read, and they asked to change it.
    ReadOnly(String),
    /// A write that said what it expected of the document - there, at a version, or not there at
    /// all - and found otherwise.
    Stale(String),
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestError::Rejected(m)
            | RequestError::NotFound(m)
            | RequestError::Failed(m)
            | RequestError::Refused(m)
            | RequestError::ReadOnly(m)
            | RequestError::Stale(m) => write!(f, "{}", m),
            RequestError::SignIn => write!(f, "sign in"),
        }
    }
}

impl RequestError {
    /// What running an event or an instruction failed with, for whoever asked: a refusal - the
    /// document's own, or a write too large to keep - is passed on as its sentence, anything else
    /// is a failure described by `doing`.
    fn from_event(doing: &str, error: OverseerError) -> RequestError {
        match error {
            OverseerError::Refused(said) => RequestError::Refused(said),
            other => RequestError::Failed(format!("{}: {}", doing, other)),
        }
    }

    /// What writing a value the caller gave failed with. One its field cannot hold, or a key taken,
    /// is refused by a sentence, and here it is the asker's mistake: no press said no.
    fn of_a_value(doing: &str, error: OverseerError) -> RequestError {
        match error {
            OverseerError::Refused(said) => RequestError::Rejected(said),
            other => RequestError::from_event(doing, other),
        }
    }

    /// What one of the page's commands failed with - see `page_commands`. As `from_event`, but a
    /// command asked of what it cannot do - an argument missing or malformed, an event nothing
    /// declares - is the asker's mistake, and said as one.
    fn of_command(doing: &str, error: OverseerError) -> RequestError {
        match error {
            OverseerError::ValidationError(said) => RequestError::Rejected(said),
            other => RequestError::from_event(doing, other),
        }
    }
}

impl DocumentRoot {
    /// The documents under this folder, drawn through the settings beside them. A request through
    /// it says its settings, so two in one process, as the tests run them, each draw in their own.
    /// Making them the process's own as well, for what is worked out outside any request, is the
    /// server's to do for the one folder it serves: done here, every folder opened - the examples
    /// a server serves beside its own, a test's - would put its settings on the whole process.
    pub fn new(root: impl AsRef<Path>) -> std::io::Result<Self> {
        Ok(Self {
            root: root.as_ref().canonicalize()?,
            accounts: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    /// The same, with each person's documents in a folder of their own: `is_account` says
    /// whether a name is someone's username - see `access`.
    pub fn with_accounts(mut self, is_account: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.accounts = Some(std::sync::Arc::new(is_account));
        self
    }

    /// Work as `asker`: every name is then theirs to resolve, and every file reached - mounts and
    /// bases included - one they may read, or change - see `access`.
    pub fn as_asker<T>(&self, asker: crate::access::Asker, f: impl FnOnce() -> T) -> T {
        crate::access::within(asker, &self.root, f)
    }

    /// What a request of `asker` is worked out under, for a server to add what it knows of them -
    /// see `request` - and work on with `access::answering`.
    pub fn request_of(&self, asker: crate::access::Asker) -> crate::request::Request {
        crate::request::Request::of(asker, &self.root)
    }

    /// The name a document has under the root, as whoever is asking means it.
    ///
    /// A name whose first part is someone's username is in that person's folder; anything else a
    /// person names is in their own, so `tasks.os` is each person's own tasks and a subfolder of
    /// theirs stays theirs. The full name always works, so a subfolder that happens to share a
    /// username is still reached as `me/that/x.os`.
    pub fn named(&self, name: &str) -> String {
        match crate::access::asker() {
            crate::access::Asker::Person(me) => {
                let is_account = |first: &str| self.accounts.as_ref().is_some_and(|f| f(first));
                match name.split_once('/') {
                    Some((first, _)) if is_account(first) => name.to_string(),
                    _ => format!("{}/{}", me, name),
                }
            }
            _ => name.to_string(),
        }
    }

    /// The one spelling of a document's name, whichever way whoever is asking wrote it: `named`
    /// for anything under the root, a library's document as it was written - it is in nobody's
    /// folder. What is kept for a viewer is kept under this, so a document opened at its short
    /// address and at its full one is one document to them, with one set of what they look at.
    pub fn full_name(&self, name: &str) -> String {
        if name.starts_with(LIBRARY) || name == crate::drawer::LIBRARY_NAME {
            return name.to_string();
        }
        self.named(name)
    }

    /// Work in a document's folder, under the settings this server keeps beside its documents -
    /// see `environment`. Every document it works out is drawn through them.
    ///
    /// Named by the document's file rather than its folder: a list that keeps its entries in parts
    /// keeps them beside the file, under its name - see `parts`.
    fn within<T>(&self, document: Option<PathBuf>, f: impl FnOnce() -> T) -> T {
        crate::environment::with_file(self.settings_file(), || DocumentManager::with_document_file(document, f))
    }

    /// The list of documents kept to hand for whoever is asking: the server's own, or a person's
    /// in their folder - see `menu`.
    fn menu_file(&self) -> std::result::Result<PathBuf, RequestError> {
        match crate::access::asker() {
            crate::access::Asker::Anyone => Ok(self.root.join(crate::menu::FILE)),
            crate::access::Asker::Person(me) => Ok(self.root.join(me).join(crate::menu::FILE)),
            crate::access::Asker::Stranger | crate::access::Asker::Visitor => Err(RequestError::SignIn),
        }
    }

    /// Where the settings whoever is asking sees every document through are kept: a person's in
    /// their own folder, beside their documents; the server's own, at the root, for the token
    /// and for a stranger.
    pub fn settings_file(&self) -> PathBuf {
        match crate::access::asker() {
            crate::access::Asker::Person(me) => self.root.join(me).join(crate::environment::FILE),
            _ => self.root.join(crate::environment::FILE),
        }
    }

    /// The file a requested name refers to.
    ///
    /// A name arrives from the network, so it is checked rather than trusted. Parent
    /// components are refused outright instead of being normalized away - `a/../../b` can be
    /// made to look harmless by normalizing, and there is no legitimate reason to write it.
    /// The resolved path is then confirmed to still sit under the root, which is what catches
    /// a symlink pointing somewhere else entirely.
    pub fn resolve(&self, name: &str) -> std::result::Result<PathBuf, RequestError> {
        self.resolve_for(name, crate::access::Need::Read)
    }

    /// The document a page has open, as `host/open` tells another document of it: what whoever is
    /// asking may do with it - as `access` answers - and whether undo would take anything back.
    /// One they may not open is named and nothing more, as one that is not there would be.
    pub fn open_beside(&self, name: &str) -> crate::environment::Open {
        let (can, path) = match self.resolve_for(name, crate::access::Need::Edit) {
            Ok(path) => ("edit", Some(path)),
            Err(RequestError::ReadOnly(_)) => ("read", self.resolve(name).ok()),
            Err(_) => ("", None),
        };
        let undoable = path
            .as_deref()
            .filter(|_| can == "edit")
            .and_then(crate::undo::beside)
            .is_some_and(|(folder, file)| crate::undo::depth(&folder, &file) > 0);
        let stem = Path::new(name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Only a document the asker may read tells them what its tab is called.
        let label = path
            .as_deref()
            .and_then(|path| self.within(Some(path.to_path_buf()), || crate::menu::label_in(path)))
            .unwrap_or_else(|| stem.clone());
        // Named as whoever is asking names it: `tasks.os` for their own, whichever way the page
        // wrote it, so that it reads the same as the documents their drawer keeps.
        let own = match crate::access::asker() {
            crate::access::Asker::Person(me) => name
                .strip_prefix(&format!("{}/", me))
                .filter(|rest| self.named(rest) == name),
            _ => None,
        };
        crate::environment::Open {
            path: own.unwrap_or(name).to_string(),
            name: stem,
            label,
            can: can.to_string(),
            source: self.source_access(name).unwrap_or_default().to_string(),
            undoable,
        }
    }

    /// What whoever is asking may do with a document's text - `"edit"`, `"read"`, or nothing -
    /// for the page's source editor, which the text accesses guard rather than `edit`.
    pub fn source_access(&self, name: &str) -> Option<&'static str> {
        match self.resolve_for(name, crate::access::Need::EditSource) {
            Ok(_) => Some("edit"),
            Err(RequestError::ReadOnly(_)) => {
                self.resolve_for(name, crate::access::Need::ReadSource).ok().map(|_| "read")
            }
            Err(_) => None,
        }
    }

    /// The same, for whoever is asking, to do `need` with it - see `access`.
    ///
    /// What is refused answers as what is missing does, so nobody learns from an error what is
    /// there and not shared with them: "sign in" to a stranger, "no document" to a person. Only
    /// a document someone may read, and asked to change, says why it is refused.
    pub fn resolve_for(
        &self,
        name: &str,
        need: crate::access::Need,
    ) -> std::result::Result<PathBuf, RequestError> {
        // The drawer's base, for whoever has none of their own: the one file of the library a
        // page may open, and only to read - see `drawer`.
        if name == crate::drawer::LIBRARY_NAME {
            let file = crate::drawer::base_file()
                .ok_or_else(|| RequestError::NotFound(format!("no document '{}'", name)))?;
            return if need.writes() { Err(RequestError::ReadOnly(crate::access::READ_ONLY.into())) } else { Ok(file) };
        }
        let asker = crate::access::asker();
        if let Some(rest) = name.strip_prefix(LIBRARY) {
            return self.library_file(rest, need);
        }
        let hidden = || match asker {
            crate::access::Asker::Stranger => RequestError::SignIn,
            crate::access::Asker::Visitor => RequestError::NotFound(format!("no example '{}'", name)),
            _ => RequestError::NotFound(format!("no document '{}'", name)),
        };
        let path = self.resolve_name(&self.named(name)).map_err(|e| match e {
            RequestError::NotFound(_) => hidden(),
            other => other,
        })?;
        if crate::access::may(&path, need) {
            return Ok(path);
        }
        if need != crate::access::Need::Read && crate::access::may(&path, crate::access::Need::Read) {
            let why = match need {
                crate::access::Need::ReadSource => crate::access::NO_SOURCE,
                crate::access::Need::EditSource => crate::access::NO_EDIT_SOURCE,
                _ => crate::access::READ_ONLY,
            };
            return Err(RequestError::ReadOnly(why.into()));
        }
        Err(hidden())
    }

    /// A document of the libraries bases are found in, named as `/v1/source` names a document's
    /// bases: `library:projects/project_template.os`. Only to read.
    ///
    /// Anyone signed in may read one, whether or not a document of theirs is made from it: any
    /// document may be made from any of them, and the templates that ship with Overseer are
    /// published with it. A library in someone's folder is read on the terms of that folder, as a
    /// base is - see `access`.
    fn library_file(&self, rest: &str, need: crate::access::Need) -> std::result::Result<PathBuf, RequestError> {
        let missing = || RequestError::NotFound(format!("no document '{}{}'", LIBRARY, rest));
        if crate::access::asker() == crate::access::Asker::Stranger {
            return Err(RequestError::SignIn);
        }
        let file = crate::environment::with_file(self.settings_file(), || {
            if !crate::bases::is_document(Path::new(rest)) {
                return Err(RequestError::Rejected(format!("'{}{}' is not an Overseer document", LIBRARY, rest)));
            }
            crate::bases::library_file(rest).ok_or_else(missing)
        })?;
        if !crate::access::may(&file, crate::access::Need::Read) {
            return Err(missing());
        }
        if need.writes() {
            return Err(RequestError::ReadOnly(crate::access::READ_ONLY.into()));
        }
        Ok(file)
    }

    /// The names a document's bases are read by: `library:<path>` for one found in a library,
    /// the document's own name for one under the root whose text whoever is asking may read. A
    /// base anywhere else is not named.
    fn base_names(&self, path: &Path, text: &str) -> Vec<String> {
        let Ok((_, nodes)) = crate::parser::parse_document(text) else {
            return Vec::new();
        };
        let beside = path.parent().map(Path::to_path_buf).unwrap_or_default();
        self.within(Some(path.to_path_buf()), || {
            crate::bases::files_of(&nodes, &beside)
                .into_iter()
                .filter_map(|file| {
                    if let Ok(relative) = file.strip_prefix(&self.root) {
                        if !crate::access::may(&file, crate::access::Need::ReadSource) {
                            return None;
                        }
                        let name = relative.to_string_lossy().replace('\\', "/");
                        return Some(name);
                    }
                    crate::bases::library_name(&file).map(|name| format!("{}{}", LIBRARY, name))
                })
                .collect()
        })
    }

    fn resolve_name(&self, name: &str) -> std::result::Result<PathBuf, RequestError> {
        let relative = self.checked_name(name)?;
        let candidate = self.root.join(relative);
        let resolved = crate::writelock::real_path(&candidate)
            .map_err(|_| RequestError::NotFound(format!("no document '{}'", name)))?;
        if !resolved.starts_with(&self.root) {
            // Reported as missing rather than refused: which paths exist outside the root is
            // not something a caller needs to learn from the error it gets back.
            return Err(RequestError::NotFound(format!("no document '{}'", name)));
        }
        Ok(resolved)
    }

    /// A name from the network as a path under the root, refused unless it is a plain relative
    /// path of names to an Overseer document. Nothing is looked up on disk.
    fn checked_name<'a>(&self, name: &'a str) -> std::result::Result<&'a Path, RequestError> {
        if name.is_empty() {
            return Err(RequestError::Rejected("no document named".into()));
        }
        let relative = Path::new(name);
        if relative.is_absolute() {
            return Err(RequestError::Rejected(format!(
                "'{}' is an absolute path; documents are named relative to the root",
                name
            )));
        }
        for component in relative.components() {
            match component {
                Component::Normal(_) => {}
                _ => {
                    return Err(RequestError::Rejected(format!(
                        "'{}' contains a path component that is not a name",
                        name
                    )))
                }
            }
        }
        // What counts as a document is said beside the settings of whoever is asking - see
        // `bases::document_extensions`.
        if !crate::environment::with_file(self.settings_file(), || crate::bases::is_document(relative)) {
            return Err(RequestError::Rejected(format!(
                "'{}' is not an Overseer document",
                name
            )));
        }
        Ok(relative)
    }

    /// Every document whoever is asking may read, each by its full name.
    pub fn list(&self) -> Vec<String> {
        self.listing().documents
    }

    /// The documents whoever is asking may read, theirs and others', and what is public.
    pub fn listing(&self) -> Listing {
        use crate::access::{allows, Asker, Need};
        let asker = crate::access::asker();
        let mut listing = Listing::default();
        // Everything served to visitors is theirs to read, and nobody's to own.
        if asker == Asker::Visitor {
            listing.documents = self.everything();
            return listing;
        }
        for name in self.everything() {
            // A file at the root is the server's - its directory of people, its settings - and
            // read by everyone, but nobody's document to open from the list.
            if asker != Asker::Anyone && !name.contains('/') {
                continue;
            }
            let relative = Path::new(&name);
            let owner = name.split('/').next().unwrap_or_default().to_string();
            let public = allows(&self.root, &Asker::Stranger, relative, Need::Read);
            if public && asker != Asker::Anyone {
                listing.public.push(name.clone());
            }
            match &asker {
                Asker::Anyone => listing.documents.push(name),
                Asker::Person(me) if *me == owner => {
                    listing.mine.push(name.clone());
                    listing.documents.push(name);
                }
                Asker::Person(_) if allows(&self.root, &asker, relative, Need::Read) => {
                    listing.shared.entry(owner).or_default().push(name.clone());
                    listing.documents.push(name);
                }
                Asker::Stranger if public => listing.documents.push(name),
                _ => {}
            }
        }
        listing
    }

    /// What each entry of this person's `sharing.os` comes to now: the documents of theirs it
    /// covers, each by its full name, and the accounts it is with, its groups' members spelt out.
    pub fn sharing_reach(&self, owner: &str) -> Vec<Reach> {
        let sharing = crate::access::sharing_of(&self.root.join(owner));
        let prefix = format!("{}/", owner);
        let theirs: Vec<String> = self
            .everything()
            .into_iter()
            .filter(|name| name.strip_prefix(&prefix).is_some_and(|inside| inside != crate::access::SHARING))
            .collect();
        sharing
            .shares
            .iter()
            .map(|share| Reach {
                document: share.document.clone(),
                with: share.with.clone(),
                can: share.can(),
                documents: theirs
                    .iter()
                    .filter(|name| {
                        let inside = &name[prefix.len()..];
                        share.documents().iter().any(|entry| crate::access::covers(entry, inside))
                    })
                    .cloned()
                    .collect(),
                people: sharing.people(share),
            })
            .collect()
    }

    /// Every document under the root, named as the service would ask for it.
    fn everything(&self) -> Vec<String> {
        // A folder is entered once, however many symbolic links lead to it: a link back to a
        // folder above would otherwise walk the tree again at every level, and two such links
        // would never let the walk end. A hidden file or folder - the `.git` a sync keeps, the
        // `.undo` stores - is never a document, and can be far larger than all of them.
        fn walk(
            dir: &Path,
            root: &Path,
            extensions: &[String],
            entered: &mut std::collections::HashSet<std::path::PathBuf>,
            out: &mut Vec<String>,
        ) {
            let Ok(real) = std::fs::canonicalize(dir) else {
                return;
            };
            if !entered.insert(real) {
                return;
            }
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                if path.is_dir() {
                    // A list's parts are its document's, read with it, and no documents of their own.
                    if !crate::parts::is_a_parts_folder(&path) {
                        walk(&path, root, extensions, entered, out);
                    }
                } else if extension.is_some_and(|e| extensions.contains(&e)) {
                    if let Ok(relative) = path.strip_prefix(root) {
                        out.push(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        let extensions = crate::environment::with_file(self.settings_file(), crate::bases::document_extensions);
        let mut out = Vec::new();
        walk(&self.root, &self.root, &extensions, &mut std::collections::HashSet::new(), &mut out);
        out.sort();
        out
    }

    /// Read and resolve a document, the way opening it in the app would.
    pub fn open(&self, name: &str) -> std::result::Result<Vec<OverseerNode>, RequestError> {
        self.open_for("", name)
    }

    /// The document as one viewer sees it.
    ///
    /// The file is the same for everyone; what differs is the handful of fields the document
    /// marked as the viewer's - which day is being shown, what is folded. Those are held apart
    /// from the text and applied here, so two people can look at different days and neither
    /// writes their looking into the record.
    ///
    /// An empty session is a viewer with no view of its own, which is what the bot is.
    pub fn open_for(
        &self,
        session: &str,
        name: &str,
    ) -> std::result::Result<Vec<OverseerNode>, RequestError> {
        let path = self.resolve(name)?;
        let text = crate::writelock::read_to_string(&path)
            .map_err(|e| RequestError::Failed(format!("could not read '{}': {}", name, e)))?;
        // Naming the document is what lets its mounts resolve against its own directory, and
        // what keeps two documents being served at once from deciding for each other. Named in
        // full, as what is kept for the viewer is - see `full_name`.
        let full = self.full_name(name);
        self.within(Some(path.clone()), || app_api::load_document_for(text, &full, session))
        .map_err(|e| RequestError::Failed(format!("could not resolve '{}': {}", name, e)))
    }

    /// The same, lent to `look` rather than handed over: read where it is held when it is current,
    /// without a copy - see `app_api::with_document_for`.
    pub fn with_opened_for<R>(
        &self,
        session: &str,
        name: &str,
        look: impl FnOnce(&[OverseerNode]) -> R,
    ) -> std::result::Result<R, RequestError> {
        let path = self.resolve(name)?;
        let text = crate::writelock::read_to_string(&path)
            .map_err(|e| RequestError::Failed(format!("could not read '{}': {}", name, e)))?;
        let full = self.full_name(name);
        self.within(Some(path.clone()), || app_api::with_document_for(text, &full, session, look))
            .map_err(|e| RequestError::Failed(format!("could not resolve '{}': {}", name, e)))
    }
}


/// What running an event did.
#[derive(serde::Serialize)]
pub struct EventOutcome {
    /// Where `node` is afterwards - or where it was, when there is none.
    pub address: String,
    /// What the event was run on *belongs to*, afterwards.
    ///
    /// A button is not interesting; what it did to its surroundings is. Pressing an exercise's
    /// Done button leaves that exercise with a new `last_done` - returning the button would
    /// only describe the button, and the caller would have to ask again to learn anything.
    pub node: Option<OverseerNode>,
    pub child_addresses: Vec<String>,
    /// True when the event removed the thing it was run on - a delete button, say.
    pub gone: bool,
}

impl DocumentRoot {
    /// Run an event a document declares, such as pressing a button.
    ///
    /// The document decides what may happen: this runs an `on <event>` block that is already
    /// written there, rather than offering a way to do anything the document does not describe.
    ///
    /// Addressed like everything else, though actions resolve a path of names rather than an
    /// address - the translation happens here so a caller never has to know there are two.
    pub fn run_event(
        &self,
        name: &str,
        address: &str,
        event: &str,
    ) -> std::result::Result<EventOutcome, RequestError> {
        // What surrounds the button, or the node itself when it has nothing above it.
        let reported = crate::addressing::parent_address(address).unwrap_or(address);
        let left = std::cell::RefCell::new(crate::pressed::Left::default());
        let (_, (gone, found)) = self.edit(name, address, |nodes| {
            let path = crate::addressing::name_path(nodes, address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })?;
            // Refused rather than run, when there is nothing there to run. Every press used to
            // answer 200 with the surrounding node, whether or not the node had the handler -
            // so pressing `.../bought/click`, with the event written into the address, looked
            // exactly like pressing `.../bought`. It was accepted three times in a row, the
            // shopping list never changed, and the only conclusion available was that the
            // document was broken.
            if let Some(node) = crate::addressing::find(nodes, address) {
                if !responds_to(node, event) {
                    return Err(RequestError::Rejected(describe_no_handler(node, address, event)));
                }
            }
            crate::pressed::mark(nodes, address, reported);
            let ran = ActionExecutor::execute_event(nodes, &path, event);
            *left.borrow_mut() = crate::pressed::take_off(nodes, address, reported);
            ran.map_err(|e| {
                RequestError::from_event(&format!("could not run '{}' on '{}'", event, address), e)
            })
        }, |nodes| {
            // Whether the thing pressed is still there, asked of the thing pressed. It used to be
            // read off whether what surrounds it was, which is the same question for a button
            // that removes the entry it sits on - but a pressed entry that removes itself is
            // surrounded by its list, which stays, and it answered that nothing had gone.
            //
            // And asked of the node itself, not of its address: a press can change the key in
            // that, or leave another entry standing there - see `pressed`.
            let left = left.borrow();
            let gone = left.pressed.as_ref().and_then(|way| way.follow(nodes)).is_none();
            let found = left
                .around
                .as_ref()
                .and_then(|way| way.follow(nodes))
                .map(|(now, node)| (child_addresses(&now, node), answered(node), now));
            (gone, found)
        })?;

        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "event",
            "address": address,
            "event": event,
        }));

        match found {
            Some((child_addresses, node, now)) => Ok(EventOutcome {
                child_addresses,
                node: Some(node),
                address: now,
                gone,
            }),
            // Some buttons exist to remove the thing they sit on, and then there is nothing
            // left to describe.
            None => Ok(EventOutcome {
                address: reported.to_string(),
                node: None,
                child_addresses: Vec::new(),
                gone: true,
            }),
        }
    }
}

/// Whether an address names something the document everyone is shown has worked out: it, and
/// everything above it, in view.
///
/// A list's window leaves old days out, and a write to one needs a resolve that brings it back -
/// which is not the document anyone else would have got, and so not the one held for its text.
/// An address that cannot be found here at all is left to the long way, which says what is wrong
/// with it.
fn wholly_in_view(nodes: &[OverseerNode], address: &str) -> bool {
    let parts: Vec<&str> = address.split('/').collect();
    (1..=parts.len()).all(|reach| {
        crate::addressing::find(nodes, &parts[..reach].join("/"))
            .is_some_and(|node| !crate::resolver::not_worked_out(node) && !crate::resolver::drawn_by_style(node))
    })
}

/// Whether working the document out again, keeping an address in view, could find something there
/// that this tree does not have.
///
/// Only a few things are left out of a tree to be brought back for an address: an entry the window
/// kept as written, and anything under it; a day drawn by its style alone; the entries of parts a
/// list has not read; and a day of a calendar that nobody wrote, made only when it is asked for -
/// see `resolver::keeping_in_view`. An address that falls off the tree anywhere else names nothing,
/// and a second working-out - the whole document, under a key nothing is cached by - would only
/// find that again: a mistyped address cost a food tracker two seconds to refuse.
fn could_be_brought_into_view(nodes: &[OverseerNode], address: &str) -> bool {
    // The nodes on the way, as the walk names them, so a key holding a slash is one step.
    let mut on_the_way: Vec<(String, &OverseerNode)> = Vec::new();
    let enter = |candidate: &str, _: &OverseerNode| {
        address.strip_prefix(candidate).is_some_and(|rest| rest.starts_with('/'))
    };
    crate::addressing::walk_into(nodes, &enter, &mut |candidate, node| {
        if candidate == address || enter(candidate, node) {
            on_the_way.push((candidate.to_string(), node));
        }
    });
    let Some((reached, last)) = on_the_way.iter().max_by_key(|(candidate, _)| candidate.len()) else {
        return false;
    };
    if reached == address {
        return true;
    }
    let left_out = on_the_way.iter().any(|(_, node)| {
        crate::resolver::not_worked_out(node)
            || crate::resolver::drawn_by_style(node)
            || crate::parts::leaves_parts_unread(node)
    });
    let next = address[reached.len() + 1..].split('/').next().unwrap_or("");
    left_out || (last.node_type == "calendar" && crate::addressing::date_of(next).is_some())
}

/// Whether an address is, or goes through, a list holding only the newest of its parts: a read of
/// the list is a read of all of it, and an entry it has not read is in no part it holds - see
/// `resolver::parts_wanted`.
fn reaches_unread_parts(nodes: &[OverseerNode], address: &str) -> bool {
    let parts: Vec<&str> = address.split('/').collect();
    (1..=parts.len()).any(|reach| {
        crate::addressing::find(nodes, &parts[..reach].join("/"))
            .is_some_and(crate::parts::leaves_parts_unread)
    })
}

/// Whether a list holds only the newest of its parts and knows its entries by their place alone:
/// the places it gives them are then not those a read of it gives, which counts every part.
fn counts_only_what_it_holds(node: &OverseerNode) -> bool {
    crate::parts::leaves_parts_unread(node) && crate::addressing::key_field(node).is_none()
}

/// Whether an address names an entry by its place in a list holding only the newest of its parts,
/// or something in such an entry. Another entry stands at that place among those held, so what is
/// found there is not what the address means until every part is read.
fn placed_among_unread_parts(nodes: &[OverseerNode], address: &str) -> bool {
    let parts: Vec<&str> = address.split('/').collect();
    (1..parts.len()).any(|reach| {
        crate::addressing::find(nodes, &parts[..reach].join("/")).is_some_and(counts_only_what_it_holds)
    })
}

/// Whether a write to an address can start from this tree: what it names is worked out there, or
/// is nowhere, and the write is then refused.
fn can_be_written_from(nodes: &[OverseerNode], address: &str) -> bool {
    !placed_among_unread_parts(nodes, address)
        && (wholly_in_view(nodes, address) || !could_be_brought_into_view(nodes, address))
}

/// A file beside a document that was refused, as a request answers it.
fn refused_file(refused: app_api::IconRefused) -> RequestError {
    match refused {
        app_api::IconRefused::NotAName(m) => RequestError::Rejected(m),
        app_api::IconRefused::Missing(m) => RequestError::NotFound(m),
    }
}

/// Pull a string argument, accepting either spelling the frontend might send.
fn arg_str(args: &serde_json::Value, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| args.get(*n).and_then(|v| v.as_str()).map(|s| s.to_string()))
}

/// An answer to the page as the JSON text it is sent as.
///
/// Written straight from what it answers with: a `serde_json::Value` of a worked-out document
/// is about nineteen times the size of its text, and an open holding one for a moment peaks
/// at that much more.
pub type Answer = Box<serde_json::value::RawValue>;

/// Every answer here goes to the page, so it is written without what only the serializer
/// reads - see `ForThePage`.
fn as_json<T: serde::Serialize>(value: T) -> std::result::Result<Answer, RequestError> {
    serde_json::value::to_raw_value(&crate::types::ForThePage(value))
        .map_err(|e| RequestError::Failed(format!("could not encode the answer: {}", e)))
}

/// A small answer already built as a value.
fn raw(value: serde_json::Value) -> std::result::Result<Answer, RequestError> {
    serde_json::value::to_raw_value(&value)
        .map_err(|e| RequestError::Failed(format!("could not encode the answer: {}", e)))
}

impl DocumentRoot {
    /// Answer one of the commands the frontend makes.
    ///
    /// The frontend speaks to the desktop app through a single call, so it can speak to this
    /// the same way and needs no knowledge of which it is talking to. The commands are the
    /// desktop's, handled by the same `app_api` code, which is what stops a document behaving
    /// differently depending on where it is opened.
    ///
    /// `document` names which document the caller is working on. It is required for anything
    /// that resolves, because a `mount` is written relative to the document that declares it,
    /// and a server has several in play - unlike the app, it cannot assume.
    pub fn command(
        &self,
        document: Option<&str>,
        cmd: &str,
        args: &serde_json::Value,
    ) -> std::result::Result<serde_json::Value, RequestError> {
        self.command_for("", document, cmd, args)
    }

    /// The same, on behalf of one viewer, as a value to look into.
    ///
    /// Read back from the text `command_raw_for` writes, so it costs a `Value` of the whole
    /// answer; the server sends that text as it is and never builds one.
    pub fn command_for(
        &self,
        session: &str,
        document: Option<&str>,
        cmd: &str,
        args: &serde_json::Value,
    ) -> std::result::Result<serde_json::Value, RequestError> {
        let text = self.command_raw_for(session, document, cmd, args)?;
        serde_json::from_str(text.get())
            .map_err(|e| RequestError::Failed(format!("could not read the answer back: {}", e)))
    }

    /// The answer on behalf of one viewer, as the JSON text it is sent as.
    ///
    /// Only some commands care. What a viewer is looking at matters to anything that works the
    /// document out or writes it; parsing a string the caller supplied does not know or need to
    /// know who asked.
    pub fn command_raw_for(
        &self,
        session: &str,
        document: Option<&str>,
        cmd: &str,
        args: &serde_json::Value,
    ) -> std::result::Result<Answer, RequestError> {
        // The page's instructions write through `app_api`, which refuses a document shared only
        // to be read in words of its own, inside whatever the instruction failed with - see
        // `access`. Said here as the refusal it is.
        self.answer(session, document, cmd, args).map_err(|e| match e {
            RequestError::Failed(said) | RequestError::Rejected(said) if said.contains(crate::access::READ_ONLY) => {
                RequestError::ReadOnly(crate::access::READ_ONLY.into())
            }
            other => other,
        })
    }

    /// The document one of the page's commands is about, resolved: its file, and its name in
    /// full - see `answer`.
    fn about<'a>(&self, document: Option<&'a str>) -> std::result::Result<(String, &'a str), RequestError> {
        let named = document.ok_or_else(|| RequestError::Rejected("'document' is required".into()))?;
        Ok((self.resolve(named)?.to_string_lossy().into_owned(), named))
    }

    fn answer(
        &self,
        session: &str,
        document: Option<&str>,
        cmd: &str,
        args: &serde_json::Value,
    ) -> std::result::Result<Answer, RequestError> {
        // Saving is the browser's way of writing: it runs the action, serializes the whole
        // document, and sends the text back. The write API the bot uses is finer-grained and
        // safer, but nothing in the page speaks it - a button press there is an ordinary save.
        //
        // The hazard a whole-document save brings is that the page may be stale: the bot could
        // have recorded something since it loaded, and this text would quietly replace it. So
        // where the client tells us what it started from, that is checked first.
        // A pasted image or a recorded sound is written beside the document rather than into
        // it, so it is not one of these saves, whatever its name says; it is answered with the
        // reads below.
        if cmd.starts_with("save_") && cmd != "save_overseer_image" && cmd != "save_overseer_audio" {
            return self.save(cmd, args).and_then(raw);
        }

        let dir = match document {
            Some(name) => Some(self.resolve(name)?),
            None => None,
        };
        // Named in full from here on, so what is kept for the viewer is kept once - see
        // `full_name`. Resolved above as it was asked, so what is not there is said as asked.
        let full = document.map(|name| self.full_name(name));
        let document = full.as_deref();
        let named = document.is_some();

        self.within(dir, || match cmd {
            "load_overseer_file" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let file = self.resolve(&path)?;
                let text = crate::writelock::read_to_string(&file)
                    .map_err(|e| RequestError::Failed(format!("could not read '{}': {}", path, e)))?;
                raw(serde_json::Value::String(text))
            }
            // The text an answer named by its version rather than sent - see
            // `app_api::for_the_page`. Nothing when it is no longer kept and the file says
            // something else, and the page then builds the text from the document it holds.
            "load_overseer_text" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let version = arg_str(args, &["version"])
                    .ok_or_else(|| RequestError::Rejected("'version' is required".into()))?;
                let file = self.resolve(&path)?;
                raw(app_api::text_of_version(file.to_string_lossy().as_ref(), &version)
                    .map(serde_json::Value::String)
                    .unwrap_or(serde_json::Value::Null))
            }
            // An icon the document names beside it; the same check the desktop app makes,
            // and the document itself already resolved under the root.
            "load_overseer_icon" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let icon = arg_str(args, &["icon"])
                    .ok_or_else(|| RequestError::Rejected("'icon' is required".into()))?;
                let file = self.resolve(&path)?;
                app_api::icon_beside(&file, &icon)
                    .map(serde_json::Value::String)
                    .map_err(refused_file)
                    .and_then(raw)
            }
            // A raster image the document names beside it, checked as an icon is.
            "load_overseer_image" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let image = arg_str(args, &["image"])
                    .ok_or_else(|| RequestError::Rejected("'image' is required".into()))?;
                let file = self.resolve(&path)?;
                app_api::image_beside(&file, &image).map_err(refused_file)
                .and_then(raw)
            }
            // A sound the document names beside it, checked as an image is.
            "load_overseer_audio" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let audio = arg_str(args, &["audio"])
                    .ok_or_else(|| RequestError::Rejected("'audio' is required".into()))?;
                let file = self.resolve(&path)?;
                app_api::audio_beside(&file, &audio).map_err(refused_file)
                .and_then(raw)
            }
            // A font the theme names, looked for in the folders themes are kept in - those of
            // this server's settings, not of any one document.
            "load_overseer_font" => {
                let font = arg_str(args, &["font"])
                    .ok_or_else(|| RequestError::Rejected("'font' is required".into()))?;
                app_api::font_in_themes(&font).map_err(refused_file)
                .and_then(raw)
            }
            // An image pasted into the document's text, kept beside it under a name picked
            // here; the answer is the path the text refers to it by.
            "save_overseer_image" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let mime = arg_str(args, &["mime"])
                    .ok_or_else(|| RequestError::Rejected("'mime' is required".into()))?;
                let data = arg_str(args, &["data"])
                    .ok_or_else(|| RequestError::Rejected("'data' is required".into()))?;
                let file = self.resolve_for(&path, crate::access::Need::Edit)?;
                #[cfg(feature = "server")]
                let lighter = crate::lighter_picture::of(&mime, &data);
                #[cfg(not(feature = "server"))]
                let lighter: Option<String> = None;
                let (mime, data) = match &lighter {
                    Some(webp) => ("image/webp", webp.as_str()),
                    None => (mime.as_str(), data.as_str()),
                };
                app_api::save_image_beside(&file, mime, data)
                    .map(serde_json::Value::String)
                    .map_err(|refused| match refused {
                        app_api::IconRefused::NotAName(m) => RequestError::Rejected(m),
                        app_api::IconRefused::Missing(m) => RequestError::Failed(m),
                    })
                    .and_then(raw)
            }
            // A sound dropped into the document's text or recorded in its editor, kept beside
            // it as a pasted image is.
            "save_overseer_audio" => {
                let path = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let mime = arg_str(args, &["mime"])
                    .ok_or_else(|| RequestError::Rejected("'mime' is required".into()))?;
                let data = arg_str(args, &["data"])
                    .ok_or_else(|| RequestError::Rejected("'data' is required".into()))?;
                let file = self.resolve_for(&path, crate::access::Need::Edit)?;
                app_api::save_audio_beside(&file, &mime, &data)
                    .map(serde_json::Value::String)
                    .map_err(|refused| match refused {
                        app_api::IconRefused::NotAName(m) => RequestError::Rejected(m),
                        app_api::IconRefused::Missing(m) => RequestError::Failed(m),
                    })
                    .and_then(raw)
            }
            // Worked out by `page_commands`, which the desktop app's commands call too, so what a
            // command takes and does is said once. What is left here is the server's own: which
            // document it is, and whether the asker may - see `page_commands`.
            "parse_overseer_content" => {
                if !named {
                    return Err(RequestError::Rejected(
                        "say which document this is, so what it mounts can be found".into(),
                    ));
                }
                let named = document.unwrap_or_default();
                let at = self.resolve(named)?;
                // What its mounts were read from, for the page's watch to start from - see `watch`.
                // Before the stubs, which leave out the mounts of the tabs not shown.
                let opened = |nodes: &[OverseerNode]| {
                    crate::watch::reads(&at, &crate::actions::mounts_held(nodes))
                };
                as_json(
                    page_commands::open(args, Some(named), session, opened)
                        .map_err(|e| RequestError::of_command("could not resolve the document", e))?,
                )
            }
            // The same from the file itself, in one call: how the page opens a document.
            "open_overseer_document" => {
                let (at, named) = self.about(document)?;
                let opened = |nodes: &[OverseerNode]| {
                    crate::watch::reads(Path::new(&at), &crate::actions::mounts_held(nodes))
                };
                as_json(page_commands::open_file(args, &at, named, session, opened)
                    .map_err(|e| RequestError::of_command("could not open the document", e))?)
            }
            // A tab the page was sent as a stub, whole - see `app_api::read_tab_at`.
            "read_overseer_tab" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::read_tab(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not read the tab", e))?)
            }
            // What the fields a box narrows by hold under stubs - see `app_api::read_stub_texts_at`.
            "read_overseer_stub_texts" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::read_stub_texts(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not read what the stubs hold", e))?)
            }
            // Every record of a chip a list gives, of which an open sends the named - see
            // `app_api::chip_records_at`.
            "read_overseer_chip_records" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::chip_records(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not read the chips' records", e))?)
            }
            // The text of a formula the page was sent without it - see `app_api::formula_text_at`.
            "read_overseer_formula" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::formula_text(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not read the formula", e))?)
            }
            "parse_overseer_content_selective_update" => as_json(
                page_commands::edit_update(args)
                    .map_err(|e| RequestError::of_command("could not resolve the edit", e))?,
            ),
            "parse_overseer_content_selective_with_text" => as_json(
                page_commands::edit_with_text(args)
                    .map_err(|e| RequestError::of_command("could not resolve the document", e))?,
            ),
            // The write is not done here. A press is saved by the page, which asks for it
            // immediately now rather than waiting for somebody to press Save.
            "execute_overseer_event_update" => as_json(
                page_commands::text_event_update(args)
                    .map_err(|e| RequestError::of_command("could not run the event", e))?,
            ),
            "execute_overseer_event_with_text" => as_json(
                page_commands::text_event_with_text(args)
                    .map_err(|e| RequestError::of_command("could not run the event", e))?,
            ),
            // Those that send an instruction rather than a document. The page names what to
            // change and the backend changes what is on disk, so a write made in between - the
            // bot recording a meal, another tab - is still there afterwards.
            "move_overseer_entry" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::move_entry(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not move", e))?)
            }
            "copy_overseer_entry" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::copy_entry(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not copy", e))?)
            }
            "set_overseer_entry_fields" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::set_entry_fields(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not write", e))?)
            }
            "ensure_overseer_entry" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::ensure_entry(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not make the entry", e))?)
            }
            "write_overseer_values" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::write_values(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not write", e))?)
            }
            "run_overseer_event" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::run_event(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not run the event", e))?)
            }
            // What the page should show now that something else wrote the file - see `watch`.
            // Only read, so a document shared to be read is caught up as well.
            "catch_up_overseer_document" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::catch_up(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not catch up", e))?)
            }
            // What the document says to do when it is opened, for this viewer alone. It writes
            // nothing, so a document shared to be read runs it too.
            "run_overseer_on_load" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::run_on_load(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not run on load", e))?)
            }
            // One tick of the page's clock, for this viewer alone. Held to what `on load` is held
            // to, so a document shared to be read ticks too.
            "run_overseer_tick" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::run_tick(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not run a tick", e))?)
            }
            // One window more of a list, for this viewer alone. Only read, so a document shared
            // to be read can be read further back too.
            "show_more_of_overseer_list" => {
                let (at, named) = self.about(document)?;
                as_json(page_commands::show_more(args, &at, named, session)
                    .map_err(|e| RequestError::of_command("could not show more", e))?)
            }
            "undo_overseer_file" => {
                // The page speaks this surface and not /v1, so the command exists here too
                // rather than the page learning a second way to talk.
                let name = arg_str(args, &["path", "document"])
                    .or_else(|| document.map(|d| d.to_string()))
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                raw(self.undo(&name)?)
            }
            // Who is asking, and whether the open document is theirs to change, so the page can
            // draw it read-only and leave out what they may not do.
            "access" => {
                let asker = match crate::access::asker() {
                    crate::access::Asker::Anyone => "anyone",
                    crate::access::Asker::Person(_) => "person",
                    // Drawn as a stranger is: no profile, no list of their own.
                    crate::access::Asker::Stranger | crate::access::Asker::Visitor => "stranger",
                };
                let can = document.and_then(|name| {
                    match self.resolve_for(name, crate::access::Need::Edit) {
                        Ok(_) => Some("edit"),
                        Err(RequestError::ReadOnly(_)) => Some("read"),
                        Err(_) => None,
                    }
                });
                // Its full name - `me/x.os` for a person's own `x.os` - for the page to show, so
                // the address its owner copies is the one whoever it is shared with can open.
                // Only of a document the asker may open; already in full - see `answer`.
                let full = document.filter(|_| can.is_some());
                let source = document.and_then(|name| self.source_access(name));
                raw(serde_json::json!({ "asker": asker, "can": can, "source": source, "document": full }))
            }
            // The page's source editor: a document's text and its version, for whoever may read
            // its text - the text accesses guard it, not `edit`.
            "read_overseer_source" => {
                let name = arg_str(args, &["path"])
                    .or_else(|| document.map(|d| d.to_string()))
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let source = self.source(&name)?;
                raw(serde_json::json!({ "text": source.text, "version": source.version }))
            }
            // And its text written back, onto the version it was read at - as `PUT /v1/source`
            // writes it, with one undo step, and refused where the text would not read.
            "write_overseer_source" => {
                let name = arg_str(args, &["path"])
                    .or_else(|| document.map(|d| d.to_string()))
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                let text = arg_str(args, &["text"])
                    .ok_or_else(|| RequestError::Rejected("'text' is required".into()))?;
                let version = arg_str(args, &["version"])
                    .ok_or_else(|| RequestError::Rejected("'version' is required".into()))?;
                let put = self.put_source(&name, &text, Expect::Version(vec![version]))?;
                raw(serde_json::json!({ "version": put.version }))
            }
            // What a document calls itself - its first tab's label - for a drawer naming an entry
            // it is given only the path of. Only a document the asker may read tells them; any
            // other answers nothing, as one that is not there does.
            "document_label" => {
                let name = arg_str(args, &["path"])
                    .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
                as_json(self.resolve(&name).ok().as_deref().and_then(crate::menu::label_in).unwrap_or_default())
            }
            // A page read for a link's preview is network, not documents: the server binary
            // answers it before this, waiting on the page without holding a blocking thread. What
            // still comes here - a caller of this without that binary - is answered nothing, and
            // sees the plain link.
            "link_preview" => as_json(Option::<crate::link_preview::Preview>::None),
            // The drawer whoever is asking draws - see `drawer`: a person's own beside their
            // settings, the server's at its root, and for anyone with neither the base itself.
            "drawer_location" => match self.menu_file() {
                Ok(menu) => {
                    let file = menu.with_file_name(crate::drawer::FILE);
                    crate::drawer::ensure(&file, &menu, |path| self.resolve(path).ok())
                        .map_err(|e| RequestError::Failed(format!("the drawer: {}", e)))?;
                    as_json(crate::drawer::FILE)
                }
                Err(RequestError::SignIn) => as_json(crate::drawer::LIBRARY_NAME),
                Err(other) => Err(other),
            },
            // How every document here is drawn - see `environment`. Kept beside the documents, as
            // the menu is, whichever document the page is showing.
            "settings_read" => as_json(app_api::settings_in(&self.settings_file())),
            // Each person changes their own; the server's are no stranger's to change.
            "settings_choose" if crate::access::asker() == crate::access::Asker::Stranger
                || crate::access::asker() == crate::access::Asker::Visitor =>
            {
                Err(RequestError::SignIn)
            }
            "settings_choose" => {
                let theme = arg_str(args, &["theme"]);
                let mode = arg_str(args, &["mode"]);
                let week_start = arg_str(args, &["week_start", "weekStart"]);
                // Someone who has only just joined may have no folder yet.
                if let Some(folder) = self.settings_file().parent() {
                    std::fs::create_dir_all(folder)
                        .map_err(|e| RequestError::Failed(format!("the settings: {}", e.kind())))?;
                }
                as_json(
                    app_api::choose_settings(&self.settings_file(), theme, mode, week_start)
                        .map_err(|e| RequestError::Failed(format!("the settings: {}", e)))?,
                )
            }
            // A page reports its scheme with every request here - see the bridge - so there is
            // nothing to keep.
            "report_color_scheme" => raw(serde_json::Value::Null),
            other => Err(RequestError::Rejected(format!("no command '{}'", other))),
        })
    }
}

/// Who is allowed to ask.
///
/// One shared secret, which is the right size of mechanism for one person's documents. It is
/// checked the same way for a browser and for an agent, so there is a single rule to reason
/// about rather than a local exemption that quietly becomes the way in.
#[derive(Clone, Default)]
pub struct Access {
    token: Option<String>,
}

/// Compare without letting the time taken say how much of the token was right.
fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    // Length is not secret - it is visible from the request either way - but the contents are,
    // so every byte is looked at regardless of where the first difference is.
    let mut difference = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        difference |= x ^ y;
    }
    difference == 0
}

impl Access {
    /// Open to anyone who can reach the port. Only defensible on loopback.
    pub fn unrestricted() -> Self {
        Self { token: None }
    }

    pub fn with_token(token: impl Into<String>) -> Self {
        Self {
            token: Some(token.into()),
        }
    }

    pub fn is_restricted(&self) -> bool {
        self.token.is_some()
    }

    /// Whether a request carrying these credentials may proceed.
    ///
    /// A browser cannot be asked to set a header on a pasted link, so a cookie counts too;
    /// it is set once by visiting the address with the token and is what makes the document
    /// readable in a tab thereafter.
    pub fn permits(&self, bearer: Option<&str>, cookie: Option<&str>) -> bool {
        let Some(expected) = self.token.as_deref() else {
            return true;
        };
        let presented = bearer
            .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
            .map(str::trim)
            .or(cookie);
        presented.map(|t| same_secret(t, expected)).unwrap_or(false)
    }
}

/// Whether an address is one only this machine can reach.
pub fn is_loopback(addr: &std::net::IpAddr) -> bool {
    addr.is_loopback()
}

/// The names a server that asks nobody who they are answers to.
///
/// A web page can make its own name point at this machine, and the browser then lets it read what
/// the server answers as that page's own site (DNS rebinding). What it cannot change is the name
/// itself, which the browser sends as `Host`. So any address will do, since only a name can be
/// pointed elsewhere, and so will `localhost`, which browsers never look up; any other name has to
/// be one the server was told of.
#[derive(Debug, Clone, Default)]
pub struct KnownHosts {
    names: Vec<String>,
}

impl KnownHosts {
    /// From a list with commas between, as `--hosts` and `OVERSEER_HOSTS` give it. The error is
    /// the first part of it that is no name.
    pub fn listed(list: &str) -> std::result::Result<Self, String> {
        let mut names = Vec::new();
        for part in list.split(',').map(str::trim).filter(|part| !part.is_empty()) {
            match host_name(part) {
                Some(name) if !name.contains(['/', '*', ' ']) => names.push(name),
                _ => return Err(part.to_string()),
            }
        }
        Ok(Self { names })
    }

    /// Whether a request whose `Host` is this may be answered.
    pub fn expects(&self, host: &str) -> bool {
        let Some(name) = host_name(host) else { return false };
        name.parse::<std::net::IpAddr>().is_ok()
            || name == "localhost"
            || name.ends_with(".localhost")
            || self.names.contains(&name)
    }
}

/// The name or address in a `Host`, in lower case, without its port, the brackets of an IPv6
/// address or the dot a full name may end with. None when it is not written as a `Host` is.
fn host_name(host: &str) -> Option<String> {
    let host = host.trim();
    let (name, after) = match host.strip_prefix('[') {
        Some(rest) => {
            let (address, after) = rest.split_once(']')?;
            address.parse::<std::net::Ipv6Addr>().ok()?;
            (address, after)
        }
        None => host.split_at(host.find(':').unwrap_or(host.len())),
    };
    let port = if after.is_empty() { "" } else { after.strip_prefix(':')? };
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(name.to_ascii_lowercase())
}

/// Why a server may not start, if it may not.
///
/// Reaching beyond this machine without a token would publish a personal record to whoever
/// finds the port, so it is refused at startup rather than left as something to remember.
/// `open` is the one way past it, for a home network where everyone who can reach the port may
/// read the documents: it has to be asked for by name, so that nobody gets it by forgetting a
/// token.
pub fn refuse_to_start(bind: &std::net::IpAddr, access: &Access, open: bool) -> Option<String> {
    if !is_loopback(bind) && !access.is_restricted() && !open {
        return Some(format!(
            "refusing to listen on {} without a token: set OVERSEER_TOKEN, or pass --token-file, \
             or bind to 127.0.0.1 to keep this machine's documents on this machine - or, if \
             everyone who can reach this address may read them, pass --open (OVERSEER_OPEN=1)",
            bind
        ));
    }
    None
}

/// A setting given by the environment rather than a flag: the first of `names` that is set and
/// not empty, with the name it came from, so a bad value can be blamed on the right variable.
///
/// What a container is told comes by environment - a host such as Railway hands it `PORT` and
/// nothing else - so every flag of the server has a variable too. `env` is the lookup, so that a
/// test need not change the process's own environment.
pub fn from_environment<'a>(
    names: &[&'a str],
    env: impl Fn(&str) -> Option<String>,
) -> Option<(&'a str, String)> {
    names.iter().find_map(|name| {
        env(name)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|v| (*name, v))
    })
}

/// Whether a switch given by the environment is on: `1`, `true`, `yes` or `on`.
pub fn is_switched_on(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

/// Build the overrides for a new entry from field names, which may name a nested field.
///
/// A document writes a nested override as a nested block:
///
/// ```text
/// append (list=...) {
///     - handle = "kiwi"
///     div per_100g {
///         - calories = 61
///     }
/// }
/// ```
///
/// so `per_100g/calories` has to become that shape rather than a child literally called
/// "per_100g/calories". It cannot be set afterwards instead: a field a new entry inherits from
/// its template goes back to the template's default on the next resolve unless the entry
/// itself states it, and the default for a calorie figure is a plausible number rather than an
/// obviously missing one - so getting this wrong records a food that looks fine and is wrong.
/// Whether this node declares something to do for this event.
///
/// A handler is a child of type `on` named for the event. A mount is the one exception: it
/// loads and unloads without anyone writing that down.
fn responds_to(node: &OverseerNode, event: &str) -> bool {
    if node.node_type == "mount" && (event == "load" || event == "unload") {
        return true;
    }
    node.children
        .iter()
        .any(|child| child.node_type == "on" && child.name == event)
}

/// Why the press did nothing, and what to press instead.
fn describe_no_handler(node: &OverseerNode, address: &str, event: &str) -> String {
    let declared: Vec<&str> = node
        .children
        .iter()
        .filter(|c| c.node_type == "on")
        .map(|c| c.name.as_str())
        .collect();

    // The mistake that produced this: the event written onto the end of the address. The
    // handler is a real node, so the address resolves and nothing looks wrong.
    if address.rsplit('/').next() == Some(event) {
        if let Some(button) = address.strip_suffix(&format!("/{}", event)) {
            return format!(
                "'{}' is the handler for '{}', not something to run it on. Press '{}' instead -                  the event is a separate argument, not part of the address.",
                address, event, button
            );
        }
    }
    if declared.is_empty() {
        format!("'{}' has no '{}' to run, and declares no events at all.", address, event)
    } else {
        format!(
            "'{}' has no '{}' to run. It declares: {}.",
            address,
            event,
            declared.join(", ")
        )
    }
}

/// Refuse an entry whose key is already taken.
///
/// A list with a `key` addresses its entries by that field, so two entries sharing a value
/// share an address - and one of them is then unreachable. Worse, a reader keying them into a
/// map keeps only the last: two diary notes written in one turn, both stamped with the time of
/// the message rather than the times of the things they described, became one note by the time
/// anything read them back. Nothing failed and nothing said so.
///
/// Refused here, where the caller is told which value is taken and can pick another - a second
/// apart is enough - rather than discovered a day later in a recap that is quietly missing
/// half of what was said.
fn reject_duplicate_key(
    list: &OverseerNode,
    fields: &std::collections::HashMap<String, OverseerValue>,
) -> std::result::Result<(), RequestError> {
    let key = match list.parameters.get("key") {
        Some(OverseerValue::String(k)) if !k.is_empty() => k.clone(),
        // No key means entries are addressed by position, where duplicates are ordinary: two
        // of the same thing on a shopping list are two things to buy.
        _ => return Ok(()),
    };
    let Some(wanted) = fields.get(&key) else {
        // Nothing to collide with. The entry will take the template's default, which is its
        // own kind of trouble but not this one.
        return Ok(());
    };

    fn value_of(entry: &OverseerNode, name: &str) -> Option<OverseerValue> {
        for child in &entry.children {
            if child.name == name {
                return child
                    .parameters
                    .get(marks::COMPUTED_VALUE)
                    .or_else(|| child.parameters.get("value"))
                    .cloned();
            }
            if let Some(found) = value_of(child, name) {
                return Some(found);
            }
        }
        None
    }
    fn as_text(value: &OverseerValue) -> String {
        match value {
            OverseerValue::String(s) | OverseerValue::Timestamp(s) | OverseerValue::Date(s) => {
                s.clone()
            }
            OverseerValue::Integer(i) => i.to_string(),
            OverseerValue::Float(f) => f.to_string(),
            other => format!("{:?}", other),
        }
    }

    let taken = as_text(wanted);
    if list
        .children
        .iter()
        .filter_map(|entry| value_of(entry, &key))
        .any(|existing| as_text(&existing) == taken)
    {
        return Err(RequestError::Rejected(format!(
            concat!(
                "this list is keyed by '{}' and an entry with '{}' = {} is already in ",
                "it. Two entries with the same key share one address, and whichever is ",
                "read second is the only one anything sees. Use a different {}."
            ),
            key, key, taken, key
        )));
    }
    Ok(())
}

/// Refuse to touch an entry that is not the one the caller thinks it is.
///
/// Compared as text, because a caller sends what it read back and a figure can arrive as 1 or
/// 1.0 without meaning anything different. What matters is whether this is the same meal, not
/// whether two numbers are the same type.
fn check_expected(
    entry: &OverseerNode,
    address: &str,
    expect: &std::collections::HashMap<String, OverseerValue>,
) -> std::result::Result<(), RequestError> {
    fn as_text(value: &OverseerValue) -> String {
        match value {
            OverseerValue::String(s) => s.clone(),
            OverseerValue::Timestamp(s) | OverseerValue::Date(s) => s.clone(),
            OverseerValue::Integer(i) => i.to_string(),
            OverseerValue::Float(f) => {
                if f.fract() == 0.0 {
                    format!("{}", *f as i64)
                } else {
                    f.to_string()
                }
            }
            OverseerValue::Boolean(b) => b.to_string(),
            other => format!("{:?}", other),
        }
    }
    fn look(node: &OverseerNode, name: &str) -> Option<OverseerValue> {
        for child in &node.children {
            if child.name == name {
                return child
                    .parameters
                    .get(marks::COMPUTED_VALUE)
                    .or_else(|| child.parameters.get("value"))
                    .cloned();
            }
            if let Some(found) = look(child, name) {
                return Some(found);
            }
        }
        None
    }

    for (field, wanted) in expect {
        let found = look(entry, field);
        let matches = found.as_ref().map(as_text) == Some(as_text(wanted));
        if !matches {
            return Err(RequestError::Rejected(format!(
                "'{}' is not the entry you meant: its '{}' is {}, not {}. Read the list again - \
                 removing an entry renumbers the ones after it, so an address from a moment ago \
                 may now name something else.",
                address,
                field,
                found.as_ref().map(as_text).unwrap_or_else(|| "missing".into()),
                as_text(wanted),
            )));
        }
    }
    Ok(())
}

/// Every field name an entry made from this template could accept.
///
/// Both forms callers use: the bare name of a field anywhere in the template, and the path to
/// one - `calories` and `per_100g/calories` are the same field asked for two ways, and the
/// catalogue is written with the second.
fn accepted_field_names(
    template: &OverseerNode,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
) {
    fn walk(
        node: &OverseerNode,
        prefix: &str,
        all: &mut std::collections::BTreeSet<String>,
        settable: &mut std::collections::BTreeSet<String>,
    ) {
        for child in &node.children {
            // A layout wrapper stands for nothing a caller would name, so its children are
            // offered at the level the wrapper sits at rather than beneath it. `div` is what an
            // unnamed one is called, and naming it in an error message would only mislead.
            if child.name.is_empty() || child.name.starts_with('_') || child.name == "div" {
                walk(child, prefix, all, settable);
                continue;
            }
            let path = if prefix.is_empty() {
                child.name.to_string()
            } else {
                format!("{}/{}", prefix, child.name)
            };
            all.insert(child.name.to_string());
            all.insert(path.clone());
            // Only what is worth *suggesting*. A field the template computes is derived from
            // the others, so setting it does nothing and offering it invites a second mistake
            // immediately after the first.
            let computed = matches!(child.parameters.get("value"), Some(OverseerValue::Formula(_)));
            let container = !child.children.is_empty();
            if !computed && !container {
                settable.insert(child.name.to_string());
            }
            walk(child, &path, all, settable);
        }
    }
    let mut all = std::collections::BTreeSet::new();
    let mut settable = std::collections::BTreeSet::new();
    walk(template, "", &mut all, &mut settable);
    (all, settable)
}

/// Refuse an append that names a field the entry does not have.
///
/// Accepting one silently is how a meal became an apple. The bot was told to record "the
/// handle and one amount", wrote `handle` where the template says `food`, and the server took
/// it: the amount landed, the food did not, and the record fell back to the template's default
/// food. It resolved to a real, plausible meal that nobody ate, and the stray field was pruned
/// on the next write so nothing was left pointing at the cause.
///
/// A name is worth refusing over precisely because the caller is a model. Told which names
/// exist, it corrects itself in one step; told nothing, it invents a diagnosis - and this one
/// invented a bug in the resolver and started deleting records to work around it.
fn reject_unknown_fields(
    template: &OverseerNode,
    fields: &std::collections::HashMap<String, OverseerValue>,
) -> std::result::Result<(), RequestError> {
    let (accepted, settable) = accepted_field_names(template);
    let mut unknown: Vec<&str> = fields
        .keys()
        .map(|k| k.as_str())
        .filter(|k| !accepted.contains(*k))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort_unstable();
    let offered: Vec<&str> = settable.iter().map(|s| s.as_str()).collect();
    Err(RequestError::Rejected(format!(
        "'{}' has no field called {}. Its fields are: {}",
        template.name,
        unknown
            .iter()
            .map(|u| format!("'{}'", u))
            .collect::<Vec<_>>()
            .join(", "),
        offered.join(", ")
    )))
}


/// What a write did, for the caller to report or check.
#[derive(serde::Serialize)]
pub struct WriteOutcome {
    /// The address the caller named.
    pub address: String,
    /// The subtree after resolving.
    ///
    /// A wrong reference does not fail - a food handle that matches nothing simply leaves the
    /// derived fields at their defaults - so a caller cannot tell from a bare acknowledgement
    /// whether it recorded what it meant. Reading the result back is what turns a plausible
    /// wrong answer into something the caller can notice, and it is also what a bot needs to
    /// tell a person what it just recorded.
    pub node: OverseerNode,
    /// The address of each immediate child, in order.
    ///
    /// A caller that reads a list wants to address one of its entries afterwards, and an entry
    /// of a keyed list is addressed by its key rather than its position. Saying so here keeps
    /// that rule in one place: a client working it out for itself would be a second
    /// implementation of the addressing, free to drift from this one.
    pub child_addresses: Vec<String>,
}

/// A document's text, by its full name, with the version `watch` reports for it, and the part
/// files its lists keep their entries in, by the names this reads them under.
#[derive(serde::Serialize)]
pub struct Source {
    pub document: String,
    pub version: String,
    pub text: String,
    pub parts: std::collections::BTreeMap<String, Vec<String>>,
    /// The documents it inherits from, each by the name it is read by here - see `base_names`.
    pub bases: Vec<String>,
    /// What a reader names to be answered "unchanged": the version, and which parts there are -
    /// a new part changes it while the document's text stands as it was.
    #[serde(skip)]
    pub tag: String,
}

/// What a reader who may hold a document's text already is told - see `DocumentRoot::source_unless`.
pub enum SourceSince {
    /// It holds the text as it is now, under this tag.
    Unchanged(String),
    Changed(Source),
}

/// What a write of a document's whole text expects to find - see `DocumentRoot::put_source`.
#[derive(Clone, Debug, PartialEq)]
pub enum Expect {
    /// Nothing said: the document is made, and one already there is refused.
    Anything,
    /// `If-None-Match: *`: the document must not be there.
    Absent,
    /// `If-Match`: the document must be there, at one of these versions or tags.
    Version(Vec<String>),
}

/// A document's text as written by `put_source`.
#[derive(serde::Serialize)]
pub struct Put {
    pub document: String,
    pub version: String,
    pub created: bool,
}


/// A node, with the addresses of what is under it.
#[derive(serde::Serialize)]
pub struct NodeView {
    pub address: String,
    pub node: OverseerNode,
    pub child_addresses: Vec<String>,
}

/// What a search of a list found: the list's address, how many of its entries matched, and the
/// closest of them, each as `/v1/node` would answer it, with its key if the list has one.
#[derive(serde::Serialize)]
pub struct Searched {
    pub address: String,
    pub total: usize,
    pub entries: Vec<SearchedEntry>,
}

#[derive(serde::Serialize)]
pub struct SearchedEntry {
    pub address: String,
    pub key: Option<String>,
    pub node: OverseerNode,
    pub child_addresses: Vec<String>,
}

/// A node as an answer gives it: without the worked-out copies of contexts, which have no address
/// and are no part of what the document holds - see `contexts`. The declarations stay, so a
/// caller sees what the document says, and the children line up with `child_addresses`.
///
/// Nor which files its mounts were read from and how each stood, as the page is not told them.
fn answered(node: &OverseerNode) -> OverseerNode {
    fn leave_out_files(node: &mut OverseerNode) {
        if node.node_type == "mount" {
            for mark in [marks::MOUNT_FILE, marks::MOUNT_STAMP, marks::MOUNT_WITHIN] {
                node.parameters.remove(mark);
            }
        }
        node.children.iter_mut().for_each(leave_out_files);
    }
    let mut node = node.clone();
    crate::contexts::leave_out_copies(&mut node.children);
    leave_out_files(&mut node);
    node
}

fn not_there_to_replace(document: &str) -> RequestError {
    RequestError::Stale(format!("'{}' is not there to replace", document))
}

/// The address of each immediate child of a node sitting at `address`.
fn child_addresses(address: &str, node: &OverseerNode) -> Vec<String> {
    crate::addressing::child_segments(node)
        .into_iter()
        .map(|segment| format!("{}/{}", address, segment))
        .collect()
}

impl DocumentRoot {
    /// Write a document the browser has serialized for us.
    fn save(
        &self,
        cmd: &str,
        args: &serde_json::Value,
    ) -> std::result::Result<serde_json::Value, RequestError> {
        let name = arg_str(args, &["path"])
            .ok_or_else(|| RequestError::Rejected("'path' is required".into()))?;
        let path = self.resolve_for(&name, crate::access::Need::Edit)?;
        // From asking whether the file moved on to writing it, or a write landing in between is
        // the very thing the question exists to catch, and is lost anyway.
        let _held = crate::writelock::lock(&path);

        let text = match cmd {
            "save_overseer_file_from_text" => {
                let content = arg_str(args, &["content"])
                    .ok_or_else(|| RequestError::Rejected("'content' is required".into()))?;
                // What the page was working from. If the file no longer says that, something
                // else has written since - the bot, or another tab - and this text was built
                // without it. Refusing is the only answer that cannot lose the other write.
                app_api::refuse_if_moved_on(
                    &path,
                    &name,
                    arg_str(args, &["original"]).as_deref(),
                    arg_str(args, &["original_version", "originalVersion"]).as_deref(),
                )
                .map_err(RequestError::Rejected)?;
                let guarded: Vec<crate::app_api::GuardedRevert> = args
                    .get("guarded")
                    .and_then(|g| serde_json::from_value(g.clone()).ok())
                    .unwrap_or_default();
                crate::app_api::save_document_from_text(content, guarded).map_err(|e| {
                    RequestError::Failed(format!("could not prepare '{}': {}", name, e))
                })?
            }
            "save_overseer_file" => {
                let content = arg_str(args, &["content"])
                    .ok_or_else(|| RequestError::Rejected("'content' is required".into()))?;
                app_api::refuse_if_moved_on(
                    &path,
                    &name,
                    arg_str(args, &["original"]).as_deref(),
                    arg_str(args, &["original_version", "originalVersion"]).as_deref(),
                )
                .map_err(RequestError::Rejected)?;
                crate::app_api::canonicalize_document(&content)
            }
            other => {
                return Err(RequestError::Rejected(format!(
                    "'{}' is not something this server knows how to do",
                    other
                )))
            }
        };

        self.write_document(&path, &name, &text)?;

        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "save",
            "via": cmd,
        }));

        Ok(serde_json::Value::Null)
    }

    /// Load a document, change it, and write it back.
    ///
    /// `touching` is the address about to be written. A list may be showing only part of itself,
    /// and what it leaves out has no template copied onto it - which is the point, and would also
    /// mean a write to an older entry failing for a reason nobody could see. Naming the address
    /// before the document is resolved keeps what the write is about in view, and costs nothing:
    /// it is one more entry instantiated, not another resolve.
    ///
    /// `work` may be run more than once, each time on the document as it then stands - see
    /// `app_api::until_nothing_moved`.
    ///
    /// `answer` is shown the document once it has settled, for the caller to take what it will
    /// answer with; then the document is held for the next write, handed over rather than copied.
    fn edit<T, A>(
        &self,
        name: &str,
        touching: &str,
        work: impl FnMut(&mut Vec<OverseerNode>) -> std::result::Result<T, RequestError>,
        answer: impl Fn(&[OverseerNode]) -> A,
    ) -> std::result::Result<(T, A), RequestError> {
        self.edit_for("", name, touching, work, answer)
    }

    /// The same, on behalf of one viewer.
    ///
    /// What the work writes to a field the document marked as the viewer's does not reach the
    /// file: the action reports it instead, and it is kept against this session. So pressing
    /// "previous day" changes what this page sees and nothing else - no write, no undo point,
    /// nothing for the backup to commit, and another page still looking at its own day.
    fn edit_for<T, A>(
        &self,
        session: &str,
        name: &str,
        touching: &str,
        mut work: impl FnMut(&mut Vec<OverseerNode>) -> std::result::Result<T, RequestError>,
        answer: impl Fn(&[OverseerNode]) -> A,
    ) -> std::result::Result<(T, A), RequestError> {
        app_api::until_nothing_moved(|reaching| self.edit_once(session, name, touching, reaching, &mut work, &answer))
    }

    fn edit_once<T, A>(
        &self,
        session: &str,
        name: &str,
        touching: &str,
        reaching: &app_api::Reaching,
        work: impl FnOnce(&mut Vec<OverseerNode>) -> std::result::Result<T, RequestError>,
        answer: impl FnOnce(&[OverseerNode]) -> A,
    ) -> std::result::Result<(T, A), RequestError> {
        let path = self.resolve(name)?;
        // What is kept for the viewer is kept under one spelling - see `full_name`.
        let viewer = self.full_name(name);
        let dir = Some(path.clone());
        let app_api::Opened { as_it_stood: text, looking_at, held_for_the_viewer, viewers_text, holding: _holding } =
            app_api::Opened::open(&path, &viewer, session, true, reaching).map_err(|e| match e {
                OverseerError::IoError(why) => RequestError::Failed(format!("'{}': {}", name, why)),
                other => RequestError::Failed(other.to_string()),
            })?;
        // The text the cache holds the document worked on under, and its graph with it.
        let held_as = viewers_text.clone().unwrap_or_else(|| text.clone());
        let mut phase = app_api::Phases::new("edit");
        let (outcome, mut nodes, serialized, report, mut settled_quickly, through_mounts, before, owed_a_reading) = self.within(dir.clone(), || {
            // The quick way, taken whenever it can be: the document as it was last worked out for
            // this very text, when what the write is about is in view there. A write then works
            // out what it reaches and no more, as the page's writes do - see
            // `app_api::settle_after_change`. It used to work the whole document out before the
            // work and again after it, uncached, every time: logging a meal from a message paid
            // two full resolves of the food tracker.
            //
            // Taken rather than copied, and handed back once settled - see
            // `app_api::take_worked_out`.
            //
            // An address that names nothing, and that nothing left out of the held tree could be,
            // is taken the quick way too: the long way would work the document out whole only to
            // have the work refuse it, as it does here.
            let held_in_view = || {
                crate::document_cache::with_nodes(&held_as, |nodes| can_be_written_from(nodes, touching))
            };
            let mut in_view = (looking_at.is_empty() || viewers_text.is_some()) && held_in_view() == Some(true);
            // Nothing held for this text - an undo has just put it back, say, and what was held
            // was the tree the write before it took - and the write is nobody's own view: worked
            // out as anyone would be shown it, and held, and then taken the quick way like any
            // other. It used to go the long way, which works the document out whole to start from
            // and whole again to settle, and keeps nothing: every write after an undo paid both,
            // and so did the one after it. The long way is left for what this leaves out of view.
            //
            // A tree that could not be held is the start of the long way when what the write is
            // about is in view there, rather than worked out again.
            //
            // Worked out before the write starts reporting what it changed: working a document out
            // loads its mounts, and a mount loaded moves the document's shape. Reported as the
            // write's own, a value written was settled as an entry made, by working the document
            // out whole a second time - every write after an undo to a tracker, which mounts the
            // people who work on it.
            let mut worked_out_here = None;
            if !in_view && looking_at.is_empty() && app_api::recording_is_on() && held_in_view().is_none() {
                worked_out_here = app_api::work_out_to_hold(&text)
                    .map_err(|e| RequestError::Failed(format!("could not resolve '{}': {}", name, e)))?
                    .filter(|nodes| can_be_written_from(nodes, touching));
                in_view = held_in_view() == Some(true);
            }
            let _reporting = crate::actions::reporting_ends_here();
            crate::actions::start_reporting_and_settling();
            // And brought up to the moment before anything reads it: held from when it was last
            // worked out, what reads the clock is as old as that - see
            // `app_api::catch_up_with_the_clock`. Without a graph to say what that is, the long way.
            //
            // A page listening for the document shows the tree as it was taken, and asks to catch
            // up from it once this is written: a copy is kept for that - see
            // `document_cache::keep_superseded` - or it is sent the whole document. Not from a
            // viewer's own document, which is not what anyone else was shown.
            let mut before = None;
            let quick = if in_view { app_api::take_worked_out(&held_as) } else { None }
                .and_then(|(mut nodes, worked_out_in)| {
                    if viewers_text.is_none() && crate::watch::listened(&path) {
                        before = Some(nodes.clone());
                    }
                    app_api::catch_up_with_the_clock(&held_as, &mut nodes, worked_out_in).map(|()| nodes)
                });
            let quick_way = quick.is_some();
            // Then it holds the very document the graph for this text describes, so a change of
            // shape can be followed through the graph - see `app_api::settle_after_change`.
            let _following = quick_way.then(|| crate::actions::follow_against(&held_as));
            // The long way otherwise. Named before the document is resolved, so a list showing
            // only part of itself keeps whatever this write is about - see
            // `resolver::keeping_in_view`: someone says on Thursday that they forgot Monday's
            // dinner, and Monday is out of view in the document everyone else is shown.
            let _in_view = (!quick_way && worked_out_here.is_none()).then(|| crate::resolver::keeping_in_view(touching));
            let mut nodes = match quick.or(worked_out_here) {
                Some(nodes) => nodes,
                // Worked out as this viewer sees it, or a second press on a day button would
                // start from what the file says again and never get past the first step back.
                None => if looking_at.is_empty() {
                    app_api::load_document(text.clone())
                } else {
                    let addresses = looking_at.keys().cloned().collect();
                    app_api::resolve_selective(text.clone(), addresses, Some(looking_at))
                }
                .map_err(|e| RequestError::Failed(format!("could not resolve '{}': {}", name, e)))?,
            };
            phase.mark("load");
            let outcome = match work(&mut nodes) {
                Ok(outcome) => outcome,
                Err(refused) => {
                    // Refused before anything ran - the bot's own checks, a key already there - so
                    // what was taken is exactly what was held, and goes back. After something ran
                    // it may be half changed, and is let go.
                    let acted = crate::actions::take_report().is_some_and(|changed| changed.acted);
                    if quick_way && !acted {
                        app_api::hold_again(&held_as, nodes, None);
                    }
                    return Err(refused);
                }
            };
            let report = crate::actions::take_report();
            phase.mark("work");
            let mut through_mounts =
                app_api::mounts_to_write(&nodes, report.as_ref(), true).map_err(RequestError::ReadOnly)?;
            // A template changed along with a mount or a part: read again once those are written
            // - see `app_api::read_again_once_written`.
            let owed_a_reading = app_api::owes_a_reading_once_written(&nodes, report.as_ref());
            // What was written changes what derives from it, and the caller is about to be shown
            // the result.
            let settled_quickly = if quick_way {
                Some(app_api::settle_after_change(&mut nodes, &held_as, report.as_ref()))
            } else {
                // Read again from its text when a template changed, so that what was made from
                // it is in the answer - see `app_api::read_again_from_its_text`.
                if app_api::read_again_from_its_text(&mut nodes, report.as_ref()).is_none() {
                    // Named as the text now names them, as the quick way does - see
                    // `resolver::name_entries_as_parsed`.
                    if report.as_ref().is_some_and(|changed| changed.structural) {
                        crate::resolver::name_entries_as_parsed(&mut nodes);
                    }
                    crate::resolver::resolve_document(&mut nodes);
                }
                None
            };
            phase.mark("settle");
            app_api::parts_to_write(&mut nodes, report.as_ref(), &path, true, &mut through_mounts)
                .map_err(RequestError::ReadOnly)?;
            phase.mark("parts");
            let serialized = crate::file_ops::FileOperations::serialize_nodes(&nodes)
                .map_err(|e| RequestError::Failed(format!("could not serialize: {}", e)))?;
            phase.mark("serialize");
            Ok::<_, RequestError>((outcome, nodes, serialized, report, settled_quickly, through_mounts, before, owed_a_reading))
        })?;

        let written = app_api::write_settled(
            &app_api::WriteFor {
                path: &path,
                named: name,
                viewer: &viewer,
                session,
                as_it_stood: &text,
                held_for_the_viewer: &held_for_the_viewer,
                writing: true,
                reaching,
            },
            &serialized,
            report.as_ref(),
            through_mounts,
            &mut nodes,
        )
        .map_err(|not| match not {
            app_api::NotWritten::ReadOnly => RequestError::ReadOnly(crate::access::READ_ONLY.into()),
            app_api::NotWritten::Refused(why) => RequestError::Refused(why),
            app_api::NotWritten::Failed(e) => RequestError::Failed(e.to_string()),
        })?;
        let wrote = written.wrote;
        if wrote && (before.is_some() || crate::watch::listened(&path)) {
            self.within(dir.clone(), || app_api::keep_for_catching_up(&path.to_string_lossy(), &text, before));
        }
        phase.mark("write");
        if owed_a_reading {
            let read = self.within(dir.clone(), || app_api::read_again_once_written(&mut nodes, &serialized));
            // Held afterwards only where it was held before: the long way keeps nothing.
            if let (Some(whole), true) = (read, settled_quickly.is_some()) {
                settled_quickly = Some(Some(whole));
            }
            phase.mark("read again");
        }
        // Kept for the text the file now holds, so the next write - the bot's, or the page
        // reopening what the bot just changed - starts from it rather than from nothing. Only when
        // that text is the document as worked out: a field that is the viewer's is taken back
        // out before writing, and then the tree describes something the file does not say.
        let answered = answer(&nodes);
        if let Some(whole) = settled_quickly {
            if written.theirs {
                // Held under the file's text with the viewer's values in it, where only they look
                // - see `viewstate::worked_out`. It used to be held under the file's own text when
                // the press wrote nothing, and a flag the bot set on a guarded board was then on
                // the board of everyone who opened it.
                let file_now = if wrote { written.text.as_str() } else { text.as_str() };
                self.within(dir, || {
                    crate::app_api::keep_worked_out(&held_as, &serialized, nodes, whole)
                });
                crate::viewstate::worked_out(session, &viewer, &app_api::version_of(file_now), &serialized);
            } else if written.text == serialized {
                let now = if wrote { written.text.as_str() } else { text.as_str() };
                // In the document's own folder, which is half of what it is kept under - see
                // `document_cache::Entry::base`.
                self.within(dir, || {
                    crate::app_api::keep_worked_out(&text, now, nodes, whole)
                });
            }
        }
        phase.mark("keep");
        Ok((outcome, answered))
    }

    /// Put a document back the way it was before the last write.
    ///
    /// Not a reversal of what was done - the previous text is simply written back, which is why
    /// an append, a remove and a re-parent all cost the same and why a change of shape costs
    /// nothing extra. The step is taken off the history rather than copied, so undoing twice
    /// walks back two writes instead of swapping between the same two states.
    ///
    /// This write does not record an undo point of its own: the state it is taking back would
    /// otherwise become the newest step, and the history would never move.
    pub fn undo(&self, name: &str) -> std::result::Result<serde_json::Value, RequestError> {
        let path = self.resolve_for(name, crate::access::Need::Edit)?;
        // Within the document, for the cached copy `undo_named` puts back from the text it took
        // back to read it as this asker's settings say.
        let (steps_left, left_alone) = self
            .within(Some(path.clone()), || app_api::undo_named(&path, name))
            .map_err(|e| match e {
                OverseerError::IoError(why) => RequestError::Failed(why),
                OverseerError::ValidationError(why) => RequestError::Rejected(why),
                other => RequestError::Failed(other.to_string()),
            })?;
        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "undo",
        }));
        Ok(serde_json::json!({
            "undone": name,
            "steps_left": steps_left,
            "left_alone": left_alone,
        }))
    }

    /// Write a document, keeping what it said so the write can be taken back.
    ///
    /// For a whole text handed over - a page's save, a source put in place. An addressed edit
    /// writes through `app_api::write_settled`, and both end in `app_api::write_keeping_a_step_back`,
    /// the one place that records the step. Written beside the file and renamed over it, so a
    /// reader never sees half a document.
    fn write_document(
        &self,
        path: &std::path::Path,
        name: &str,
        text: &str,
    ) -> std::result::Result<(), RequestError> {
        // Every write the server makes itself comes through here - see `access`.
        let allowed = crate::access::may(path, crate::access::Need::Edit);
        app_api::write_keeping_a_step_back(path, name, text, allowed).map(|_| ()).map_err(|not| match not {
            app_api::NotWritten::ReadOnly => RequestError::ReadOnly(crate::access::READ_ONLY.into()),
            app_api::NotWritten::Refused(why) => RequestError::Refused(why),
            app_api::NotWritten::Failed(e) => {
                RequestError::Failed(format!("could not replace '{}': {}", name, e))
            }
        })
    }

    /// One line per write, next to the documents. Not a transaction log - the document itself
    /// is the state - but enough to answer "what did the bot put here, and when".
    fn journal(&self, entry: serde_json::Value) {
        let path = self.root.join("overseer-writes.jsonl");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            use std::io::Write;
            let _ = writeln!(file, "{}", entry);
        }
    }

    /// The subtree at an address.
    pub fn read_at(
        &self,
        name: &str,
        address: &str,
    ) -> std::result::Result<NodeView, RequestError> {
        let node = self.reaching(name, address, |nodes| {
            crate::addressing::find(nodes, address).map(answered).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })
        })?;
        Ok(NodeView {
            child_addresses: child_addresses(address, &node),
            address: address.to_string(),
            node,
        })
    }

    /// The entries of the list at an address that say what `text` asks for, the closest first -
    /// `GET /v1/search`, and see `search`. `by` names the fields looked in, as a box that narrows
    /// a list writes them; left empty, the key and every field holding text. `limit` is held to
    /// `search::MOST_LIMIT`.
    pub fn search(
        &self,
        name: &str,
        address: &str,
        text: &str,
        by: Option<&str>,
        limit: Option<usize>,
    ) -> std::result::Result<Searched, RequestError> {
        let query = crate::search::Query::new(text)
            .ok_or_else(|| RequestError::Rejected("'q' holds nothing to search for".into()))?;
        let limit = limit.unwrap_or(crate::search::DEFAULT_LIMIT).min(crate::search::MOST_LIMIT);
        let by = by.map(crate::search::fields_named).unwrap_or_default();
        self.reaching(name, address, |nodes| {
            search_in(nodes, name, address, &query, &by, limit)
        })
    }

    /// The document opened so that what `address` names is in it worked out, whole if it is a
    /// list, lent to `look` - see `read_at`. Read where it is held when what is held already has
    /// it in view, and the document is current - see `with_opened_for`.
    fn reaching<R>(
        &self,
        name: &str,
        address: &str,
        look: impl FnOnce(&[OverseerNode]) -> std::result::Result<R, RequestError>,
    ) -> std::result::Result<R, RequestError> {
        let mut look = Some(look);
        // Answered from the first opening when it reaches the address; otherwise what it says of
        // the address: whether the list is to be read whole, and whether it can be brought in at all.
        let first = self.with_opened_for("", name, |nodes| {
            // A read reaches what it names as a write does: an old day the window leaves out is
            // answered worked out, not as it was written - see `resolver::keeping_in_view`.
            // Opened again only then, since a document holding something in view is not the
            // one cached.
            let whole = reaches_unread_parts(nodes, address);
            if wholly_in_view(nodes, address) && !whole {
                let look = look.take().expect("looked at once");
                return Ok(look(nodes));
            }
            Err((whole, could_be_brought_into_view(nodes, address)))
        })?;
        let whole = match first {
            Ok(answer) => return answer,
            Err((_, false)) => {
                return Err(RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name)))
            }
            Err((whole, true)) => whole,
        };
        // A list read is read whole: `*` is in it, and is no entry.
        let wanted = if whole { format!("{}/{}", address, crate::resolver::WHOLE) } else { address.to_string() };
        let _in_view = crate::resolver::keeping_in_view(&wanted);
        let look = look.take().expect("looked at once");
        self.with_opened_for("", name, look)?
    }

    /// A document's text as it is written, and its version - for a program that reads documents
    /// as text, with a parser of its own. Only to read: changes go through the writes, which keep
    /// the document's layout. Asked of the document alone, its mounts and bases are not read; the
    /// parts its lists keep their entries in are named, each to be read as a document of its own.
    pub fn source(&self, name: &str) -> std::result::Result<Source, RequestError> {
        let (path, source) = self.source_unparsed(name)?;
        Ok(self.with_bases(&path, source))
    }

    /// The same, for a reader who may hold the text already: `held` is asked whether a tag is one
    /// it holds, and when it is, the tag is all it is told. A program asks this over and over, so
    /// it is answered without parsing the text.
    pub fn source_unless(
        &self,
        name: &str,
        held: impl Fn(&str) -> bool,
    ) -> std::result::Result<SourceSince, RequestError> {
        let (path, source) = self.source_unparsed(name)?;
        if held(&source.tag) {
            return Ok(SourceSince::Unchanged(source.tag));
        }
        Ok(SourceSince::Changed(self.with_bases(&path, source)))
    }

    /// A source with its bases named, which takes parsing its text.
    fn with_bases(&self, path: &Path, source: Source) -> Source {
        let bases = self.base_names(path, &source.text);
        Source { bases, ..source }
    }

    /// Where a document is, and all of its source that can be said without parsing it: everything
    /// but its bases, which are left empty.
    fn source_unparsed(&self, name: &str) -> std::result::Result<(PathBuf, Source), RequestError> {
        let path = self.resolve_for(name, crate::access::Need::ReadSource)?;
        let text = crate::writelock::read_to_string(&path)
            .map_err(|e| RequestError::Failed(format!("could not read '{}': {}", name, e)))?;
        // A library's document is named as it was asked for, not in the asker's folder.
        let document = if name.starts_with(LIBRARY) { name.to_string() } else { self.named(name) };
        let version = crate::app_api::version_of(&text);
        let beside = match document.rsplit_once('/') {
            Some((folder, _)) => format!("{}/", folder),
            None => String::new(),
        };
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let parts: std::collections::BTreeMap<String, Vec<String>> = crate::parts::parts_of(&path)
            .into_iter()
            .map(|(list, files)| {
                let named = files.iter().map(|file| format!("{}{}.parts/{}/{}", beside, stem, list, file)).collect();
                (list, named)
            })
            .collect();
        let tag = if parts.is_empty() {
            version.clone()
        } else {
            let listing: Vec<&str> = parts.values().flatten().map(String::as_str).collect();
            format!("{}+{}", version, crate::app_api::version_of(&listing.join("\n")))
        };
        Ok((path, Source { document, version, text, parts, bases: Vec::new(), tag }))
    }

    /// Write a document's whole text, as given, making it if it is not there - `PUT /v1/source`.
    ///
    /// Nothing is replaced unless the caller names the version it is replacing, so a program that
    /// means to start a document cannot overwrite one of the same name. Text the parser would pass
    /// over is refused rather than written, with the lines it could not read.
    pub fn put_source(&self, name: &str, text: &str, expect: Expect) -> std::result::Result<Put, RequestError> {
        if name.starts_with(LIBRARY) || name == crate::drawer::LIBRARY_NAME {
            return Err(RequestError::ReadOnly(crate::access::READ_ONLY.into()));
        }
        let unread = app_api::unreadable(text);
        if !unread.is_empty() {
            return Err(RequestError::Rejected(format!("nothing was written: {}", unread.join("; "))));
        }
        let document = self.named(name);
        let relative = self.checked_name(&document)?.to_path_buf();
        let created = !self.root.join(&relative).exists();
        let path = if created {
            self.new_document(&document, &relative, matches!(expect, Expect::Version(_)))?
        } else {
            self.resolve_for(name, crate::access::Need::EditSource)?
        };
        let _held = crate::writelock::lock(&path);
        match (std::fs::read_to_string(&path).ok(), &expect) {
            (Some(_), Expect::Absent) => {
                return Err(RequestError::Stale(format!("'{}' is there already; nothing was written", document)));
            }
            (Some(_), Expect::Anything) => {
                return Err(RequestError::Stale(format!(
                    "'{}' is there already: send its version as If-Match to replace it",
                    document
                )));
            }
            (Some(on_disk), Expect::Version(held)) => {
                let version = crate::app_api::version_of(&on_disk);
                let tag = self.source_unparsed(name).map(|(_, s)| s.tag).unwrap_or_else(|_| version.clone());
                if !held.iter().any(|v| *v == version || *v == tag) {
                    return Err(RequestError::Stale(format!(
                        "'{}' has changed since that version; read it again and write onto what it says now",
                        document
                    )));
                }
            }
            (None, Expect::Version(_)) => return Err(not_there_to_replace(&document)),
            (None, _) => {}
        }
        self.write_document(&path, &document, text)?;
        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": document,
            "operation": if created { "create" } else { "replace" },
            "via": "/v1/source",
        }));
        Ok(Put { document, version: crate::app_api::version_of(text), created })
    }

    /// Where a document not there yet is to go, for whoever is asking: refused unless they may
    /// write the text of a document of that name, and made only inside the root, its folders
    /// included. `replacing` one that was to be there is refused before any folder is made.
    ///
    /// Someone who may not is told what they are told of a document that is there and not shared
    /// with them, or the difference would say which names are taken.
    fn new_document(&self, document: &str, relative: &Path, replacing: bool) -> std::result::Result<PathBuf, RequestError> {
        use crate::access::{allows, Asker, Need};
        let asker = crate::access::asker();
        let may = match &asker {
            Asker::Anyone => relative != Path::new(crate::people::FILE) && relative != Path::new(crate::environment::FILE),
            Asker::Person(_) => allows(&self.root, &asker, relative, Need::EditSource),
            Asker::Stranger => return Err(RequestError::SignIn),
            Asker::Visitor => false,
        };
        if !may {
            return Err(match &asker {
                Asker::Person(me) if relative.components().next() != Some(Component::Normal(me.as_ref())) => {
                    RequestError::NotFound(format!("no document '{}'", document))
                }
                _ => RequestError::ReadOnly(format!("'{}' may not be made by you", document)),
            });
        }
        if replacing {
            return Err(not_there_to_replace(document));
        }
        let candidate = self.root.join(relative);
        let folder = candidate.parent().unwrap_or(&self.root);
        // The nearest folder already there decides where the rest are made: a link inside the
        // root that points out of it is not followed into making folders elsewhere.
        let existing = folder.ancestors().find(|a| a.exists()).unwrap_or(&self.root);
        let inside = |p: &Path| p.canonicalize().is_ok_and(|p| p.starts_with(&self.root));
        if !inside(existing) {
            return Err(RequestError::NotFound(format!("no document '{}'", document)));
        }
        std::fs::create_dir_all(folder)
            .map_err(|e| RequestError::Failed(format!("could not make the folder for '{}': {}", document, e)))?;
        if !inside(folder) {
            return Err(RequestError::NotFound(format!("no document '{}'", document)));
        }
        Ok(folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf()).join(candidate.file_name().unwrap_or_default()))
    }

    /// The bytes of a file kept beside a document - see `app_api::kept_file` - for whoever may
    /// read the document.
    pub fn kept_file(&self, name: &str, path: &str) -> std::result::Result<Vec<u8>, RequestError> {
        let document = self.resolve_for(name, crate::access::Need::Read)?;
        let found = app_api::kept_file(&document, path).map_err(refused_file)?;
        crate::writelock::read(&found).map_err(|_| RequestError::NotFound(format!("no file '{}'", path)))
    }

    /// Keeps a file beside a document, for whoever may change the document - see
    /// `app_api::keep_file`.
    pub fn keep_file(&self, name: &str, path: &str, bytes: &[u8]) -> std::result::Result<(), RequestError> {
        let document = self.resolve_for(name, crate::access::Need::Edit)?;
        app_api::keep_file(&document, path, bytes).map_err(refused_file)
    }

    /// Removes a file kept beside a document, for whoever may change the document.
    pub fn drop_file(&self, name: &str, path: &str) -> std::result::Result<(), RequestError> {
        let document = self.resolve_for(name, crate::access::Need::Edit)?;
        app_api::drop_file(&document, path).map_err(refused_file)
    }

    /// Append an entry to the list at an address, with the given fields.
    pub fn append_at(
        &self,
        name: &str,
        address: &str,
        fields: &std::collections::HashMap<String, OverseerValue>,
    ) -> std::result::Result<WriteOutcome, RequestError> {
        self.append_at_with(name, address, fields, None)
    }

    /// As `append_at`, the entry made from the list's template with more stacked on it: `with`
    /// as a document writes it after the dash of `- <Catalog/[apple]> { }`, one reference or
    /// several. The fields are then checked against the two together.
    pub fn append_at_with(
        &self,
        name: &str,
        address: &str,
        fields: &std::collections::HashMap<String, OverseerValue>,
        with: Option<&str>,
    ) -> std::result::Result<WriteOutcome, RequestError> {
        let stack = with.map(crate::bases::references).unwrap_or_default();
        let overrides = crate::app_api::entry_overrides(fields);

        let (_, node) = self.edit(name, address, |nodes| {
            let path = crate::addressing::name_path(nodes, address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })?;
            let target = crate::addressing::find(nodes, address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })?;
            if target.node_type != "list" {
                return Err(RequestError::Rejected(format!(
                    "'{}' is a {}, and entries can only be appended to a list",
                    address, target.node_type
                )));
            }
            // Checked against the template the list makes its entries from. A list that names
            // no template takes whatever it is given, as it always has - there is nothing to
            // check against, and refusing everything would be worse than accepting anything.
            if let Some(template_name) = target
                .parameters
                .get("entry")
                .and_then(|v| match v {
                    OverseerValue::Template(t) => Some(t.clone()),
                    OverseerValue::String(s) => Some(s.trim_matches(['<', '>']).to_string()),
                    _ => None,
                })
            {
                // Found as the entry is made from it - a template itself made from others, and
                // one a mount brought in, included - or its fields would be only what it writes.
                let indices = ActionExecutor::find_indices_by_name_path(nodes, &path).unwrap_or_default();
                if let Some(template) = ActionExecutor::template_for(nodes, &indices, &template_name) {
                    if stack.is_empty() {
                        reject_unknown_fields(&template, fields)?;
                    } else {
                        let made = crate::resolver::with_stacked(&template, &stack, nodes, &mut crate::resolver::Walk::default());
                        if let Some(why) = made.errors.first() {
                            return Err(RequestError::Rejected(format!(
                                "nothing to make the entry with: {}",
                                why
                            )));
                        }
                        reject_unknown_fields(&made.template, fields)?;
                    }
                }
            }
            reject_duplicate_key(target, fields)?;
            ActionExecutor::append_entry_with(nodes, &format!("/{}", path.join("/")), &overrides, with)
                .map_err(|e| RequestError::of_a_value("could not append", e))
        }, |nodes| crate::addressing::find(nodes, address).map(answered))?;

        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "append",
            "address": address,
            "fields": fields,
            "with": with,
        }));

        let node = node
            .ok_or_else(|| RequestError::Failed("the list vanished while being written".into()))?;
        // An append reads no more of a list's parts than its window. That is the whole answer for a
        // list with a key; without one, its entries would be numbered as if the parts left unread
        // held none, and each address would name another entry when it is read.
        if counts_only_what_it_holds(&node) {
            return self.read_at(name, address).map(|read| WriteOutcome {
                address: read.address,
                child_addresses: read.child_addresses,
                node: read.node,
            });
        }
        Ok(WriteOutcome {
            child_addresses: child_addresses(address, &node),
            address: address.to_string(),
            node,
        })
    }

    /// Set the value at an address.
    ///
    /// Answers with where the node is afterwards, which is not where it was asked for when what
    /// was set is its entry's key, or something the key is worked out from. Only the settled
    /// document says what that key is now, so the node is followed there - see `pressed`. It used
    /// to be looked for at the address asked for, and a write that had landed answered 500.
    pub fn set_at(
        &self,
        name: &str,
        address: &str,
        value: OverseerValue,
    ) -> std::result::Result<WriteOutcome, RequestError> {
        // Noted anew by each run of the work, which can run more than once - see `edit_for`.
        let way = std::cell::RefCell::new(None);
        let (_, found) = self.edit(name, address, |nodes| {
            // A context an entry took unchanged from its template is held by the template alone
            // until something writes into it - see `contexts`.
            if crate::addressing::name_path(nodes, address).is_none() {
                crate::contexts::bring_back_on_the_way(nodes, address);
            }
            let path = crate::addressing::name_path(nodes, address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })?;
            ActionExecutor::assign_value(nodes, &format!("/{}", path.join("/")), value.clone())
                .map_err(|e| RequestError::of_a_value("could not set the value", e))?;
            *way.borrow_mut() = ActionExecutor::find_indices_by_name_path(nodes, &path)
                .and_then(|at| crate::pressed::way_to(nodes, &at));
            Ok(())
        }, |nodes| {
            way.borrow()
                .as_ref()
                .and_then(|way| way.follow(nodes))
                .map(|(now, node)| (now, answered(node)))
        })?;

        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "set",
            "address": address,
            "value": value,
        }));

        let (now, node) = found.ok_or_else(|| {
            RequestError::Failed("the value was written, but its node could not be found again to answer with".into())
        })?;
        Ok(WriteOutcome {
            child_addresses: child_addresses(&now, &node),
            address: now,
            node,
        })
    }

    /// Remove the entry at an address, and answer with the list it came out of.
    ///
    /// The list rather than the entry, because the entry is gone and what a caller needs next
    /// is what remains - both to report it and to address the entries that shifted up.
    /// Take an entry out of a list, optionally checking first that it is the right one.
    ///
    /// `expect` is field values the entry must already have. It exists because entries of a
    /// list with no key are addressed by position, and removing one renumbers every entry
    /// after it - so an address read a moment ago can already name a different thing. A caller
    /// working through several removals is therefore removing the wrong ones from the second
    /// onward, and nothing about the result says so.
    ///
    /// That is not hypothetical. A cider was recorded correctly, then five removals and five
    /// appends chased each other through one evening's meals, and what survived was a lager
    /// nobody had ordered and no cider at all. With `expect`, the second removal refuses and
    /// says what is actually at that address.
    pub fn remove_at(
        &self,
        name: &str,
        address: &str,
        expect: &std::collections::HashMap<String, OverseerValue>,
    ) -> std::result::Result<WriteOutcome, RequestError> {
        let parent_address = crate::addressing::parent_address(address)
            .map(str::to_string)
            .ok_or_else(|| {
                RequestError::Rejected(format!(
                    "'{}' is a whole document rather than an entry in a list",
                    address
                ))
            })?;

        let (_, node) = self.edit(name, address, |nodes| {
            let path = crate::addressing::name_path(nodes, address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
            })?;
            let holder = crate::addressing::find(nodes, &parent_address).ok_or_else(|| {
                RequestError::NotFound(format!("nothing at '{}' in '{}'", parent_address, name))
            })?;
            if holder.node_type != "list" {
                return Err(RequestError::Rejected(format!(
                    "'{}' is in a {}, and only entries of a list can be removed",
                    address, holder.node_type
                )));
            }
            if !expect.is_empty() {
                let entry = crate::addressing::find(nodes, address).ok_or_else(|| {
                    RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name))
                })?;
                check_expected(entry, address, expect)?;
            }
            ActionExecutor::remove_entry(nodes, &format!("/{}", path.join("/")))
                .map_err(|e| RequestError::Failed(format!("could not remove: {}", e)))
        }, |nodes| crate::addressing::find(nodes, &parent_address).map(answered))?;

        self.journal(serde_json::json!({
            "at": chrono::Utc::now().to_rfc3339(),
            "document": name,
            "operation": "remove",
            "address": address,
        }));

        let node = node
            .ok_or_else(|| RequestError::Failed("the list vanished while being written".into()))?;
        Ok(WriteOutcome {
            child_addresses: child_addresses(&parent_address, &node),
            address: parent_address,
            node,
        })
    }
}

/// The entries of the list at `address` that say what `query` asks for - see `DocumentRoot::search`.
fn search_in(
    nodes: &[OverseerNode],
    name: &str,
    address: &str,
    query: &crate::search::Query,
    by: &[String],
    limit: usize,
) -> std::result::Result<Searched, RequestError> {
    let list = crate::addressing::find(nodes, address)
        .ok_or_else(|| RequestError::NotFound(format!("nothing at '{}' in '{}'", address, name)))?;
    if list.node_type != "list" {
        return Err(RequestError::Rejected(format!("'{}' in '{}' is not a list", address, name)));
    }
    let children = crate::addressing::effective_children(list);
    let (total, found) = crate::search::search(list, &children, query, by, limit);
    let key = crate::addressing::key_field(list);
    let entries = found
        .into_iter()
        .map(|found| {
            let entry = children[found.place].1;
            let segment = crate::addressing::segment_of(Some(list), &children, found.place);
            let address = format!("{}/{}", address, segment);
            SearchedEntry {
                key: key.and_then(|key| crate::addressing::key_of(entry, key)),
                child_addresses: child_addresses(&address, entry),
                address,
                node: answered(entry),
            }
        })
        .collect();
    Ok(Searched { address: address.to_string(), total, entries })
}
