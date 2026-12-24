//! What a request is worked out under: who asks, what their account and their page say, and which
//! document is worked on.
//!
//! A server makes one [`Request`] at its door, the same way for every route, and works under it with
//! [`access::answering`](crate::access::answering). Further in, a piece of work that is about
//! another document, or under other settings, is done under a copy with those fields changed - see
//! [`changed`] - so nothing else of the request is lost on the way.
//!
//! The process has one of its own too, [`HERE`]: the desktop app has one window, and what its page
//! or its open document said holds until it says otherwise. A field the request does not say is
//! read from there - see [`said`].

use crate::access::{Asker, Asking};
use crate::environment::{Key, Open};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A field is `None` where nobody said. It is copied for every document mounted, so what is long
/// or shared by the whole request is held behind an `Arc`.
#[derive(Clone)]
pub struct Request {
    /// Who asks, and of which root. Nobody said means everything may be read and changed.
    pub(crate) asking: Option<Arc<Asking>>,
    /// Whether whoever asks runs the server - something its accounts know, and no document does.
    pub(crate) admin: Option<bool>,
    /// The keys of whoever asks, which the accounts hold too.
    pub(crate) keys: Option<Arc<Vec<Key>>>,
    /// The scheme the page that asks is in.
    pub(crate) scheme: Option<String>,
    /// The first day of the week in that page's locale, one of `environment::DAYS`.
    pub(crate) week_start: Option<&'static str>,
    /// The document that page has open beside the one asked about.
    pub(crate) open: Option<Arc<Open>>,
    /// The settings file documents are drawn through.
    pub(crate) settings: Option<PathBuf>,
    /// The folder document-relative paths resolve against. `Some(None)` is told that there is
    /// none, which is not the same as not being told.
    pub(crate) folder: Option<Option<PathBuf>>,
    /// The file of the document worked on, told or not in the same way.
    pub(crate) file: Option<Option<PathBuf>>,
}

impl Request {
    const fn nothing_said() -> Request {
        Request {
            asking: None,
            admin: None,
            keys: None,
            scheme: None,
            week_start: None,
            open: None,
            settings: None,
            folder: None,
            file: None,
        }
    }

    /// A request of `asker`, whose documents are in folders under `root`.
    pub fn of(asker: Asker, root: &Path) -> Request {
        Request { asking: Some(Arc::new(Asking::new(asker, root))), ..Request::nothing_said() }
    }

    /// What the server's accounts know of whoever asks: whether they run it, and their keys.
    pub fn with_account(self, admin: bool, keys: Vec<Key>) -> Request {
        Request { admin: Some(admin), keys: Some(Arc::new(keys)), ..self }
    }

    /// What the page that asks reported of itself. Anything but a day is left out.
    pub fn from_page(self, scheme: Option<String>, week_start: Option<&str>) -> Request {
        Request { scheme, week_start: week_start.and_then(crate::environment::a_day), ..self }
    }
}

thread_local! {
    /// What the work under way on this thread is done under. Work is synchronous, and is handed in
    /// as a closure, so this is never held across an await and met by unrelated work.
    static NOW: RefCell<Request> = const { RefCell::new(Request::nothing_said()) };
}

/// What this process works under where a request says nothing: the desktop app's window, and the
/// settings a server starts with.
static HERE: Mutex<Request> = Mutex::new(Request::nothing_said());

/// Work under `request`, and nothing of the one before it.
pub(crate) fn under<T>(request: Request, f: impl FnOnce() -> T) -> T {
    let _before = crate::scoped::put(&NOW, request);
    f()
}

/// Work under the present request with something of it changed.
pub(crate) fn changed<T>(change: impl FnOnce(&mut Request), f: impl FnOnce() -> T) -> T {
    let mut request = NOW.with(|now| now.borrow().clone());
    change(&mut request);
    under(request, f)
}

/// Read something of the present request alone. `read` only takes a field out: the request is
/// borrowed while it runs, and anything that works out a document would change it.
pub(crate) fn now<T>(read: impl FnOnce(&Request) -> T) -> T {
    NOW.with(|now| read(&now.borrow()))
}

/// Read a field of the present request, or the process's own where the request does not say it.
pub(crate) fn said<T>(read: impl Fn(&Request) -> Option<T>) -> Option<T> {
    now(&read).or_else(|| read(&HERE.lock()))
}

/// Have the process say something from now on.
pub(crate) fn say_here(change: impl FnOnce(&mut Request)) {
    change(&mut HERE.lock());
}
