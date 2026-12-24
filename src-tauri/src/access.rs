//! Who may read and change which document, when a server keeps accounts.
//!
//! The root holds a folder per person, and a person owns what is in theirs. What they let others
//! reach is written in their own `sharing.os`, an ordinary document: a list whose entries say a
//! `document` (named within their folder; several, separated by commas; or a folder, ending in
//! `/`, for everything under it), who it is `with` (usernames, groups the same document defines,
//! or `everyone` for anyone at all, signed in or not) and what more than reading in the page they
//! may do with it: `edit` it in the page, `read_source` - read its text - and `edit_source`, write
//! its text, which includes the other two. An entry that ticks none still lets them read it in the
//! page. Every entry is asked, and any one that allows is enough, so where entries overlap the
//! widest wins. `sharing.os` itself is never shared, whatever it says,
//! so only its owner reads or changes it.
//!
//! The question is asked of every file a request reaches - the document named, what it mounts and
//! the bases its templates come from - so it is asked where those are read, inside the engine,
//! rather than only where a request arrives. Whoever serves the request says who is asking with
//! [`answering`]; outside that, as in the desktop app, everything may be read and changed.

use crate::marks;
use crate::request::Request;
use parking_lot::Mutex;
use std::cell::{Cell, RefCell};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

/// The file in a person's folder that says what they share.
pub const SHARING: &str = "sharing.os";

/// Who shares with anyone at all, in `with`.
pub const EVERYONE: &str = "everyone";

/// What a write to a document shared only to be read is refused with.
pub const READ_ONLY: &str = "this document is shared with you to read, not to change";

/// What reading the text of a document shared only to be seen in the page is refused with.
pub const NO_SOURCE: &str = "this document's text is not shared with you";

/// What writing the text of a document shared without it is refused with.
pub const NO_EDIT_SOURCE: &str = "this document is not shared with you to write its text";

/// Who a request comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Asker {
    /// The server's own token, or no server at all: every file is open to it.
    Anyone,
    /// Someone with an account, by username.
    Person(String),
    /// Nobody signed in, who reaches only what is shared with everyone.
    Stranger,
    /// Anyone at all, looking at documents served for everyone to read: every file under the
    /// root is theirs to read, and none to change.
    Visitor,
}

/// What is wanted of a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    /// Read it in the page, or through the routes that read its values.
    Read,
    /// Change it in the page, or through the routes that write its values.
    Edit,
    /// Read its text as it is written - `GET /v1/source`.
    ReadSource,
    /// Write its whole text - `PUT /v1/source`.
    EditSource,
}

impl Need {
    /// Whether it changes the file.
    pub fn writes(self) -> bool {
        matches!(self, Need::Edit | Need::EditSource)
    }
}

/// Who asks, for as long as the request lasts - see `request`.
pub(crate) struct Asking {
    asker: Asker,
    /// The folder the people's folders are in.
    root: PathBuf,
    /// What was answered of the files asked about over and over - see `may_read_still`.
    read: Mutex<std::collections::HashMap<String, bool>>,
}

impl Asking {
    pub(crate) fn new(asker: Asker, root: &Path) -> Asking {
        Asking { asker, root: root.to_path_buf(), read: Mutex::default() }
    }
}

thread_local! {
    /// Whether anything was refused since the request began - see `refused_any`.
    static REFUSED: Cell<bool> = const { Cell::new(false) };
    /// The folder whose `sharing.os` is being worked out, if one is. What it is made from is then
    /// what is in that folder and in the libraries, whoever happened to ask: read on the asker's
    /// terms it would need the terms being worked out, without end, and what was held of it would
    /// be as they were allowed.
    static SHARING_READ: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Work on `request`, as whoever serves it made it at its door.
pub fn answering<T>(request: Request, f: impl FnOnce() -> T) -> T {
    let _refused = crate::scoped::put_value(&REFUSED, false);
    crate::request::under(request, f)
}

/// Work as `asker`, whose documents are in folders under `root`, with the rest of what is said
/// left as it is.
pub fn within<T>(asker: Asker, root: &Path, f: impl FnOnce() -> T) -> T {
    let asking = std::sync::Arc::new(Asking::new(asker, root));
    let _refused = crate::scoped::put_value(&REFUSED, false);
    crate::request::changed(|request| request.asking = Some(asking), f)
}

/// Who is asking, taken out of the request: answering what they may do can work out a
/// `sharing.os`, which changes the request for as long as it takes.
fn asking() -> Option<std::sync::Arc<Asking>> {
    crate::request::now(|request| request.asking.clone())
}

/// Who is asking, where a server said; `Anyone` otherwise.
pub fn asker() -> Asker {
    asking().map_or(Asker::Anyone, |asking| asking.asker.clone())
}

/// The folder the people's folders are in, where a server said.
pub fn root() -> Option<PathBuf> {
    asking().map(|asking| asking.root.clone())
}

/// Whether something this request reached was kept from it. A document worked out without a
/// file its asker may not read is not the document as its owner sees it, and is not kept for
/// anyone else to be handed - see `document_cache`.
pub fn refused_any() -> bool {
    REFUSED.with(Cell::get)
}

/// Whether whoever is asking may do `need` with this file.
///
/// A file that is not there is allowed: reading it fails as a missing file does, which is
/// what a refusal must look like anyway. One outside the root is open to the token alone, but
/// for the libraries bases are found in, which every document may be made from: a mount or a base
/// may name any path, and what else is on the server's disk - the documents themselves, beside
/// the examples a visitor is shown - is not for whoever writes one.
pub fn may(file: &Path, need: Need) -> bool {
    if let Some(folder) = SHARING_READ.with(|held| held.borrow().clone()) {
        return !need.writes()
            && (crate::bases::in_a_library(file)
                || matches!((crate::writelock::real_path(file), folder.canonicalize()), (Ok(file), Ok(folder)) if file.starts_with(&folder)));
    }
    let Some(asking) = asking() else {
        return true;
    };
    let allowed = (|| {
        // Asked again when there is no answer: the one remembered may be from before the file was
        // made. A file that is there and whose path cannot be told is refused, since whose it is
        // cannot be told either.
        let file = match crate::bases::canonical(file).map_or_else(|| crate::writelock::real_path(file), Ok) {
            Ok(file) => file,
            Err(e) => return !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::PermissionDenied),
        };
        let Ok(within_root) = file.strip_prefix(&asking.root) else {
            // The templates that ship with Overseer are read by every document a server works
            // out, and a page may open the drawer's base itself - see `drawer` - but nothing a
            // request does changes them for everyone.
            return if asking.asker == Asker::Anyone {
                !need.writes() || !crate::drawer::in_shipped_library(&file)
            } else {
                !need.writes() && crate::bases::in_a_library(&file)
            };
        };
        // The directory of people is the server's to write, from its accounts, and nobody's
        // through a document - the token's included, or a name could be changed past the profile.
        if need.writes() && within_root == Path::new(crate::people::FILE) {
            return false;
        }
        if asking.asker == Asker::Anyone {
            return true;
        }
        if asking.asker == Asker::Visitor {
            return !need.writes();
        }
        allows(&asking.root, &asking.asker, within_root, need)
    })();
    if !allowed {
        REFUSED.with(|r| r.set(true));
    }
    allowed
}

/// Whether whoever is asking may write `part` through `document`: a file of the document's own
/// parts folder, `<doc>.parts/<list>/<part>.os` beside it, is written by whoever may change the
/// document. Anything else is asked of the file itself.
///
/// The part's own file is not opened up by this - `allows` still refuses it by its name to all but
/// its owner, so a part is only ever changed as its document says.
pub fn may_write_part(part: &Path, document: &Path) -> bool {
    let through = (|| {
        let list = part.parent()?;
        let parts = list.parent()?;
        let stem = document.file_stem()?.to_string_lossy();
        // `file_name` is none for `..`, so neither step can climb out of the parts folder.
        part.file_name()?;
        list.file_name()?;
        if parts.file_name()? != std::ffi::OsStr::new(&format!("{}.parts", stem)) {
            return None;
        }
        let beside = parts.parent()?.canonicalize().ok()?;
        Some(beside == document.parent()?.canonicalize().ok()?)
    })()
    .unwrap_or(false);
    if through {
        may(document, Need::Edit)
    } else {
        may(part, Need::Edit)
    }
}

/// The same, for a path as the engine keeps it.
pub fn may_read(file: &str) -> bool {
    may(Path::new(file), Need::Read)
}

/// The same, asked once per file for as long as the request lasts: for what is asked of the same
/// files again and again while one document is worked out.
pub fn may_read_still(file: &str) -> bool {
    if SHARING_READ.with(|held| held.borrow().is_some()) {
        return may_read(file);
    }
    let Some(asking) = asking().filter(|asking| asking.asker != Asker::Anyone) else {
        return true;
    };
    let known = asking.read.lock().get(file).copied();
    if let Some(known) = known {
        if !known {
            REFUSED.with(|r| r.set(true));
        }
        return known;
    }
    let allowed = may_read(file);
    asking.read.lock().insert(file.to_string(), allowed);
    allowed
}

/// The rule itself, for a file named relative to the root.
pub fn allows(root: &Path, asker: &Asker, relative: &Path, need: Need) -> bool {
    let mut parts = relative.components().filter_map(|c| match c {
        Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
        _ => None,
    });
    let Some(owner) = parts.next() else {
        return false;
    };
    let inside: Vec<String> = parts.collect();
    // A file at the root itself - the server's own settings, its journal - is no one's. The
    // directory of people and the settings a stranger is drawn in are read by everyone.
    if inside.is_empty() {
        return !need.writes()
            && (owner == crate::people::FILE || owner == crate::environment::FILE);
    }
    if let Asker::Person(me) = asker {
        if *me == owner {
            return true;
        }
    }
    let document = inside.join("/");
    if document == SHARING {
        return false;
    }
    // A part a list keeps its entries in is read by whoever may read its document, and as text by
    // whoever may read the document's - a reader of the text is sent its name with the document's.
    // Only read: it is written through its document,
    // by whoever may change that - see `may_write_part`. Nor does a share of the folder it is in
    // reach it by its own name, for the same reason. The list's folder of parts is reached the
    // same way, read and never written.
    let host = part_of(&inside);
    let sharing = sharing_of(&root.join(&owner));
    sharing.shares.iter().any(|share| {
        let reached = match &host {
            Some(host) => !need.writes() && share.documents().iter().any(|entry| covers_host(entry, host)),
            None => share.documents().iter().any(|entry| covers(entry, &document)),
        };
        reached
            && sharing.people(share).iter().any(|who| match asker {
                Asker::Person(me) => who == me || who == EVERYONE,
                Asker::Stranger => who == EVERYONE,
                Asker::Visitor => false,
                Asker::Anyone => true,
            })
            && share.grants(need)
    })
}

/// The steps of a name an entry gives in `document`, and whether it names a folder: none for one
/// that names nothing - empty, the whole folder, or with a `.` or `..` step, which could otherwise
/// reach outside the sharer's folder.
fn steps(entry: &str) -> Option<(Vec<&str>, bool)> {
    let folder = entry.ends_with('/');
    let mut steps = Vec::new();
    for step in entry.split('/') {
        match step {
            "" => {}
            "." | ".." => return None,
            step => steps.push(step),
        }
    }
    (!steps.is_empty()).then_some((steps, folder))
}

/// Whether a name an entry gives in `document` covers this document, named within its owner's
/// folder: the document itself, or, for a name ending in `/`, every document under that folder.
pub fn covers(entry: &str, document: &str) -> bool {
    let Some((steps, folder)) = steps(entry) else {
        return false;
    };
    let named: Vec<&str> = document.split('/').filter(|s| !s.is_empty()).collect();
    if named.len() < steps.len() || named[..steps.len()] != steps[..] {
        return false;
    }
    if folder {
        named.len() > steps.len()
    } else {
        named.len() == steps.len()
    }
}

/// The same, for a document named without its extension, as its parts folder names it.
fn covers_host(entry: &str, host: &str) -> bool {
    if entry.ends_with('/') {
        return covers(entry, host);
    }
    let Some((mut steps, _)) = steps(entry) else {
        return false;
    };
    let Some(last) = steps.pop() else {
        return false;
    };
    let stem = Path::new(last).with_extension("");
    let stem = stem.to_string_lossy();
    steps.push(&stem);
    covers(&steps.join("/"), host)
}

/// For a file in a document's parts folder, `<doc>.parts/<list>/<part>.os`, or the list's folder
/// itself, `<doc>.parts/<list>`: the document's name within its owner's folder, without its
/// extension. The folder is among the files a document is held from, so that a new part is
/// noticed, and a refusal of it would keep the document from being held for anyone but its owner.
fn part_of(inside: &[String]) -> Option<String> {
    let (folder, parts) = match inside {
        [folder @ .., parts, _list, _part] if parts.ends_with(".parts") => (folder, parts),
        [folder @ .., parts, _list] => (folder, parts),
        _ => return None,
    };
    let stem = parts.strip_suffix(".parts").filter(|s| !s.is_empty())?;
    Some(folder.iter().map(String::as_str).chain([stem]).collect::<Vec<_>>().join("/"))
}

/// What a person's `sharing.os` says before they have shared anything.
pub const SHARING_STARTER: &str = "div (hidden=true) {\r
    div Share (layout=\"horizontal\") {\r
        string document (label=\"Document\") = \"\"\r
        string with (label=\"With\") = \"\"\r
        bool edit (label=\"Edit\") = false\r
        bool read_source (label=\"Read its text\") = false\r
        bool edit_source (label=\"Write its text\") = false\r
    }\r
\r
    div Group (layout=\"horizontal\") {\r
        string name (label=\"Group\") = \"\"\r
        string members (label=\"Members\") = \"\"\r
    }\r
}\r
\r
tab sharing (label=\"Sharing\", mutable=true) {\r
    text about = \"Each entry shares documents of yours: *document* names one, several separated by commas, or a folder ending in `/` for everything in it, now and later. *With* is a username, a group of yours, or `everyone` for anyone at all, signed in or not, several separated by commas. Whoever it is with may read the documents in the page; *Edit* lets them change them there too, *Read its text* lets them read the text as written - formulas, hidden fields and all - through the API, and *Write its text* lets them write the whole text, which can do everything the other two can. Where entries overlap, the widest wins.\"\r
\r
    div adding (layout=\"horizontal\") {\r
        textbox document (placeholder=\"tasks.os, or projects/\") = \"\"\r
        textbox with (placeholder=\"a username, a group, or everyone\") = \"\"\r
        bool edit (label=\"Edit\", mutable=\"guarded\") = false\r
        bool read_source (label=\"Read its text\", mutable=\"guarded\") = false\r
        bool edit_source (label=\"Write its text\", mutable=\"guarded\") = false\r
\r
        button add (label=\"Share\") {\r
            on click {\r
                append (list=\"/sharing/Shares\", from=\"..\")\r
            }\r
        }\r
    }\r
\r
    list Shares (entry=<Share>, layout=\"vertical\") { }\r
\r
    div grouping (layout=\"horizontal\") {\r
        textbox name (placeholder=\"a group's name\") = \"\"\r
        textbox members (placeholder=\"usernames, separated by commas\") = \"\"\r
\r
        button add (label=\"Add the group\") {\r
            on click {\r
                append (list=\"/sharing/Groups\", from=\"..\")\r
            }\r
        }\r
    }\r
\r
    list Groups (entry=<Group>, key=\"name\", layout=\"vertical\") { }\r
\r
    div (mutable=\"guarded\") {\r
        button reach (label=\"What it comes to\") {\r
            on click {\r
                call (name=\"sharing_reach\", into=\"../reached\")\r
            }\r
        }\r
        text reached = \"\"\r
    }\r
}\r
";

/// Make the `sharing.os` in a person's folder, unless they have one, and answer its file.
pub fn start_sharing(folder: &Path) -> std::io::Result<PathBuf> {
    let file = folder.join(SHARING);
    if !file.exists() {
        std::fs::create_dir_all(folder)?;
        // Written beside it and moved into place, so a reader never meets half a file.
        let fresh = file.with_extension("tmp");
        std::fs::write(&fresh, SHARING_STARTER.as_bytes())?;
        std::fs::rename(&fresh, &file)?;
    }
    Ok(file)
}

/// One entry of a `sharing.os`, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    /// One or more documents, separated by commas; a name ending in `/` is a folder.
    pub document: String,
    /// One or more usernames, groups or `everyone`, separated by commas.
    pub with: String,
    /// Whether it may be changed in the page.
    pub edit: bool,
    /// Whether its text may be read.
    pub read_source: bool,
    /// Whether its whole text may be written, which can do anything the other two can.
    pub edit_source: bool,
}

impl Share {
    /// Whether the entry lets whoever it is with do `need` with what it covers.
    pub fn grants(&self, need: Need) -> bool {
        match need {
            Need::Read => true,
            Need::Edit => self.edit || self.edit_source,
            Need::ReadSource => self.read_source || self.edit_source,
            Need::EditSource => self.edit_source,
        }
    }

    /// What it allows, in words: `read` when nothing more, else what it adds, as `edit, read source`.
    pub fn can(&self) -> String {
        if self.edit_source {
            return "edit source".into();
        }
        let said: Vec<&str> = [(self.edit, "edit"), (self.read_source, "read source")]
            .into_iter()
            .filter_map(|(on, word)| on.then_some(word))
            .collect();
        if said.is_empty() { "read".into() } else { said.join(", ") }
    }

    /// The names `document` gives, each as written.
    pub fn documents(&self) -> Vec<&str> {
        names(&self.document)
    }
}

/// The names in a comma-separated field, without the spaces around them.
fn names(field: &str) -> Vec<&str> {
    field.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
}

/// What a `sharing.os` says: its entries, and the groups of accounts they may name in `with`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sharing {
    pub shares: Vec<Share>,
    /// Each group's members, by username, under the group's name.
    pub groups: std::collections::BTreeMap<String, Vec<String>>,
}

impl Sharing {
    /// Who an entry is with: its usernames and `everyone`, and the members of each group it names.
    /// A group's name is the sharer's own and stands for its members even where an account has the
    /// same name, so an account made later under that name gets nothing by it.
    pub fn people(&self, share: &Share) -> Vec<String> {
        let mut people = Vec::new();
        for name in names(&share.with) {
            match self.groups.get(name) {
                Some(members) => people.extend(members.iter().cloned()),
                None => people.push(name.to_string()),
            }
        }
        people.sort();
        people.dedup();
        people
    }
}

type Stamp = Option<(std::time::SystemTime, u64)>;

/// A `sharing.os` as it was read: how it stood then, how the files it is made from did, and what
/// it says.
type Read = (Stamp, Vec<(String, String)>, Sharing);

static SHARED: LazyLock<Mutex<std::collections::HashMap<PathBuf, Read>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

/// Says whose `sharing.os` is being worked out for as long as it lives - see `SHARING_READ`.
struct SharingRead(Option<PathBuf>);

impl SharingRead {
    fn of(folder: &Path) -> Self {
        SharingRead(SHARING_READ.with(|held| held.replace(Some(folder.to_path_buf()))))
    }
}

impl Drop for SharingRead {
    fn drop(&mut self) {
        SHARING_READ.with(|held| *held.borrow_mut() = self.0.take());
    }
}

/// What the owner of this folder shares.
pub fn shared_by(folder: &Path) -> Vec<Share> {
    sharing_of(folder).shares
}

/// What the owner of this folder shares, with the groups its entries may name, read again only
/// once their `sharing.os` has changed, or a file it is made from.
pub fn sharing_of(folder: &Path) -> Sharing {
    let file = folder.join(SHARING);
    let stamp = crate::writelock::metadata(&file)
        .ok()
        .and_then(|m| m.modified().ok().map(|t| (t, m.len())));
    {
        let held = SHARED.lock();
        if let Some((then, bases, sharing)) = held.get(&file) {
            if *then == stamp && bases.iter().all(|(base, then)| crate::actions::mount_stamp(base) == *then) {
                return sharing.clone();
            }
        }
    }
    let (sharing, bases) = {
        let _reading = SharingRead::of(folder);
        crate::docmgr::manager::DocumentManager::with_document(Some(folder.to_path_buf()), || {
            crate::writelock::read_to_string(&file).ok().map(|text| read_with_bases(&text)).unwrap_or_default()
        })
    };
    SHARED.lock().insert(file, (stamp, bases, sharing.clone()));
    sharing
}

/// The entries of a `sharing.os`, worked out as any document is, so an entry that leaves an access
/// out has the template's.
pub fn read_shares(text: &str) -> Vec<Share> {
    read_sharing(text).shares
}

/// The entries and the groups of a `sharing.os`: an entry of any of its lists with a `document`
/// and a `with` is a share, and one with a `name` and `members` a group.
pub fn read_sharing(text: &str) -> Sharing {
    read_with_bases(text).0
}

/// The same, with the files its templates came from and how each stood.
fn read_with_bases(text: &str) -> (Sharing, Vec<(String, String)>) {
    let Ok((_, mut nodes)) = crate::parser::parse_document(text) else {
        return Default::default();
    };
    crate::environment::without(|| crate::resolver::resolve_document(&mut nodes));
    let mut sharing = Sharing::default();
    collect(&nodes, &mut sharing);
    let bases = crate::bases::held(&nodes);
    (sharing, bases)
}

fn collect(nodes: &[crate::types::OverseerNode], out: &mut Sharing) {
    for node in nodes {
        if node.node_type == "list" {
            for (_, entry) in crate::addressing::effective_children(node) {
                let value = |name: &str| {
                    crate::addressing::effective_children(entry)
                        .into_iter()
                        .map(|(_, child)| child)
                        .find(|child| child.name == name)
                        .and_then(|child| {
                            child
                                .parameters
                                .get(marks::COMPUTED_VALUE)
                                .or_else(|| child.parameters.get("value"))
                                .cloned()
                        })
                };
                let field = |name: &str| match value(name) {
                    Some(crate::types::OverseerValue::String(s)) => Some(s.trim().to_string()),
                    _ => None,
                };
                let ticked = |name: &str| matches!(value(name), Some(crate::types::OverseerValue::Boolean(true)));
                if let (Some(document), Some(with)) = (field("document"), field("with")) {
                    // A name written from the top of the folder, `/projects/`, is named within it.
                    let document = names(&document)
                        .into_iter()
                        .map(|name| name.trim_start_matches('/'))
                        .collect::<Vec<_>>()
                        .join(", ");
                    out.shares.push(Share {
                        document,
                        with: with.to_lowercase(),
                        // An entry written before the accesses were ticks says `can = "edit"`.
                        edit: ticked("edit") || field("can").is_some_and(|can| can.eq_ignore_ascii_case("edit")),
                        read_source: ticked("read_source"),
                        edit_source: ticked("edit_source"),
                    });
                } else if let (Some(name), Some(members)) = (field("name"), field("members")) {
                    let name = name.to_lowercase();
                    if !name.is_empty() {
                        // A member is an account: never another group, nor everyone.
                        let members = members.to_lowercase();
                        let members = names(&members)
                            .into_iter()
                            .filter(|member| *member != EVERYONE)
                            .map(str::to_string)
                            .collect();
                        out.groups.insert(name, members);
                    }
                }
            }
        } else {
            collect(&node.children, out);
        }
    }
}
