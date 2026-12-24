//! Serves Overseer documents over HTTP.
//!
//! Run with:
//!
//! ```text
//! cargo run --features server --bin overseer-server -- --root ../examples
//! ```
//!
//! It answers what documents exist and what one resolves to, and writes them. It reuses
//! `app_api`, the same code the desktop app runs, so a document cannot mean one thing here
//! and another there.
//!
//! It binds to localhost unless told otherwise, and beyond it refuses to start without a token
//! (`OVERSEER_TOKEN` or `--token-file`) unless `--open` says that everyone who can reach it may
//! read and write the documents. Every flag has an environment variable too, for a container;
//! DEPLOYING.md lists them.
//!
//! Given an accounts file (`OVERSEER_ACCOUNTS` or `--accounts`), people sign in to it as
//! themselves too - see `overseer::accounts`. The token goes on meaning the service: whoever
//! holds it may do anything, and may say whom it acts for.
//!
//! Given a folder of examples (`OVERSEER_EXAMPLES` or `--examples`), it serves those to anyone at
//! all under `/examples/`, with no token or sign-in, to read and never to change.

use axum::extract::{ConnectInfo, Path, State};
use axum::http::HeaderMap;
use axum::body::Body;
use axum::http::header;
use axum::response::Response;
use axum::routing::post;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use axum::{routing::get, Router};
use axum::Extension;
use overseer::access::Asker;
use overseer::accounts::{AccountError, Accounts, User};
use overseer::server::{
    from_environment, is_loopback, is_switched_on, refuse_to_start, Access, DocumentRoot, Expect,
    KnownHosts, RequestError, SourceSince,
};
use overseer::sign_in_limit::{counted_address, SignInLimit};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;

// Under a folder of its own: a file beside this one would be taken for a binary of its own.
#[path = "server/mcp.rs"]
mod mcp;

#[derive(Clone)]
struct Service {
    documents: Arc<DocumentRoot>,
    /// Where the built frontend lives, when one is being served.
    frontend: Option<Arc<std::path::PathBuf>>,
    access: Arc<Access>,
    /// The people who may sign in, when the server keeps any.
    accounts: Option<Arc<Accounts>>,
    /// The wrong passwords given lately, and who has to wait for them.
    sign_in_limit: Arc<SignInLimit>,
    /// Passwords being hashed - see `turn_to_hash`.
    hashing: Arc<tokio::sync::Semaphore>,
}

/// Who a request comes from, once the access check has let it in.
#[derive(Clone)]
enum Caller {
    /// Holds the server's token, or the server asks for none: everything is open to it.
    Service,
    /// Someone signed in, or the service acting for them.
    Person(User),
    /// Nobody signed in, on a server that keeps accounts: what is shared with everyone is
    /// theirs to read, and nothing else - see `overseer::access`.
    Stranger,
    /// Anyone at all, looking at the examples: theirs to read, and none of them to change.
    Visitor,
}

impl Caller {
    fn asker(&self) -> Asker {
        match self {
            Caller::Service => Asker::Anyone,
            Caller::Person(user) => Asker::Person(user.username.clone()),
            Caller::Stranger => Asker::Stranger,
            Caller::Visitor => Asker::Visitor,
        }
    }
}

/// Every request to the examples comes from a visitor, whoever sent it: nothing there is theirs
/// to change, the token's holder included.
async fn as_visitor(mut request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    request.extensions_mut().insert(Caller::Visitor);
    next.run(request).await
}

/// What a stranger is told of anything not shared with everyone, there or not.
fn sign_in_first() -> (StatusCode, Json<serde_json::Value>) {
    respond(RequestError::SignIn)
}

/// What lets the frontend run against this server rather than the desktop app.
const BRIDGE: &str = include_str!("../bridge.js");

/// The shared worker that holds one stream of changes for every tab of a browser - see the bridge.
const WATCH_WORKER: &str = include_str!("../watch_worker.js");

/// Where the bridge states the largest body this server takes, so the page can say how large a
/// request was before sending it: a body refused by the limit is answered with a dropped
/// connection, which the browser reports only as a failure to reach the server.
const BRIDGE_LIMIT_MARK: &str = "__API_MOST_BYTES__";

/// The most a command's body may weigh: room for the largest image or sound kept, in base64, and
/// the JSON around it. A sound is the larger - a long recording from a markdown editor - and a
/// body sized for images alone refused one of a few minutes before its own cap was ever asked.
const API_MOST_BYTES: usize = {
    let image = overseer::app_api::IMAGE_MOST_BYTES as usize;
    let sound = overseer::app_api::AUDIO_MOST_BYTES as usize;
    let largest = if image > sound { image } else { sound };
    largest.div_ceil(3) * 4 + 1024 * 1024
};

#[derive(serde::Deserialize)]
struct CommandBody {
    /// The document the caller is working on, so what it mounts can be resolved.
    #[serde(default)]
    document: Option<String>,
    /// Which viewer is asking, so what they are looking at is kept apart from what everyone
    /// else is. Absent means a caller with no view of its own - a script, or the bot.
    #[serde(default)]
    session: Option<String>,
    /// The scheme the page is in, light or dark, which a `mode` of "system" stands for - see
    /// `overseer::environment`. Absent for a caller with no page, which is drawn light.
    #[serde(default)]
    scheme: Option<String>,
    /// The first day of the week in the page's locale, which a `week_start` of "system" stands
    /// for. Absent for a caller with no page, whose weeks start on Monday.
    #[serde(default)]
    week_start: Option<String>,
    /// The document the page has open beside the one this is about - the drawer's neighbour -
    /// which `host/open` describes. Absent where nothing is drawn beside another.
    #[serde(default)]
    open: Option<String>,
    #[serde(default)]
    args: serde_json::Value,
}

async fn command(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    Path(cmd): Path<String>,
    Json(body): Json<CommandBody>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    // A page read for a link's preview: network, not documents, so it is waited for here rather
    // than on a blocking thread. Only for someone the server knows - a stranger or a visitor to
    // the examples could otherwise have it read any page they liked - and anyone else is answered
    // nothing, and sees the plain link.
    if cmd == "link_preview" {
        let url = body.args.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let preview = match caller {
            Caller::Service | Caller::Person(_) => overseer::link_preview::preview(url).await,
            Caller::Stranger | Caller::Visitor => None,
        };
        return json_bytes(&json!({ "result": preview }));
    }
    let documents = service.documents.clone();
    let person = match &caller {
        Caller::Person(user) => Some(user.clone()),
        _ => None,
    };
    let admin = person.as_ref().is_some_and(|user| user.admin);
    // Read from the store the accounts hold in memory, for `me/keys`: a few names and dates.
    let keys = match (&person, &service.accounts) {
        (Some(user), Some(accounts)) => accounts
            .keys(&user.username)
            .into_iter()
            .map(|key| overseer::environment::Key {
                name: key.name,
                made: key.made,
                used: key.used,
            })
            .collect(),
        _ => Vec::new(),
    };
    let asked = cmd.clone();
    // What a visitor is looking at is kept apart from what the same tab looked at in someone's
    // documents, where a document of the same name may be quite another.
    let session = match (&caller, body.session) {
        (Caller::Visitor, Some(session)) => Some(format!("examples:{}", session)),
        (_, session) => session,
    };
    // Resolving is CPU work, long enough on a large document to block the thread it lands on.
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            // The document open beside is described in the same scopes the page's own requests
            // for it are worked out in: its label may be a formula, read from the tree the cache
            // holds, which is handed only to an environment that sees it as that tree was seen.
            let within = || {
                overseer::environment::seen_as(body.scheme.as_deref(), || {
                    overseer::environment::weeks_start_on(body.week_start.as_deref(), || {
                        let open = body.open.as_deref().map(|name| documents.open_beside(name));
                        overseer::environment::beside(open, || {
                            documents.command_raw_for(
                                session.as_deref().unwrap_or(""),
                                body.document.as_deref(),
                                &cmd,
                                &body.args,
                            )
                        })
                    })
                })
            };
            overseer::environment::as_admin(admin, || overseer::environment::with_keys(keys, within))
        })
    })
    .await
    .map_err(|e| respond(RequestError::Failed(format!("command panicked: {}", e))))?;
    let result = outcome.map_err(respond)?;
    // Who the person is lives in the accounts, which the documents know nothing of. A small
    // answer, so it is read back to add them.
    if asked == "access" {
        let mut answer: serde_json::Value = serde_json::from_str(result.get())
            .map_err(|e| respond(RequestError::Failed(format!("could not read the answer back: {}", e))))?;
        if let Some(answer) = answer.as_object_mut() {
            answer.insert("person".into(), json!(person));
        }
        return json_bytes(&json!({ "result": answer }));
    }
    #[derive(serde::Serialize)]
    struct Answered<'a> {
        result: &'a serde_json::value::RawValue,
    }
    json_bytes(&Answered { result: &result })
}

/// An answer written straight to the bytes it is sent as.
///
/// `Json(json!(..))` builds a `serde_json::Value` of the answer first, which for a worked-out
/// document is about nineteen times the size of its text, all of it held at once.
fn json_bytes<T: serde::Serialize>(
    value: &T,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let bytes = serde_json::to_vec(value)
        .map_err(|e| respond(RequestError::Failed(format!("could not encode the answer: {}", e))))?;
    Ok(([(header::CONTENT_TYPE, "application/json")], bytes).into_response())
}

/// One address, two audiences: the rendered document for a browser, the data for a program.
async fn document_or_page(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    Path(name): Path<String>,
) -> Response {
    // A stranger following a link to what is not shared with everyone is better served by the
    // way in than by a page that cannot open it.
    if wants_a_page(&headers) && matches!(caller, Caller::Stranger) {
        let documents = service.documents.clone();
        let asked = name.clone();
        let public = tokio::task::spawn_blocking(move || {
            documents.as_asker(Asker::Stranger, || documents.resolve(&asked).is_ok())
        })
        .await
        .unwrap_or(false);
        if !public {
            return to_sign_in(&uri);
        }
    }
    if wants_a_page(&headers) && service.frontend.is_some() {
        return index(State(service), Extension(caller), uri).await;
    }
    match document(State(service), Extension(caller), Path(name)).await {
        Ok(json) => json.into_response(),
        Err(err) => err.into_response(),
    }
}

/// The same for an example: the page for a browser, the document for a program.
async fn example_or_page(
    State(service): State<Service>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    Path(name): Path<String>,
) -> Response {
    if wants_a_page(&headers) && service.frontend.is_some() {
        return index(State(service), Extension(Caller::Visitor), uri).await;
    }
    match document(State(service), Extension(Caller::Visitor), Path(name)).await {
        Ok(json) => json.into_response(),
        Err(err) => err.into_response(),
    }
}

async fn bridge() -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
        // The document being viewed is named in the URL, so this must not be reused across
        // documents from cache.
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(BRIDGE.replace(BRIDGE_LIMIT_MARK, &API_MOST_BYTES.to_string())))
        .expect("static response")
}

async fn watch_worker() -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
        // A tab of a newer page must not be handed an older worker.
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(WATCH_WORKER))
        .expect("static response")
}

/// For the page's scripts and styles: each is named after its content, so a changed one has
/// another name, and the one a browser holds is right for good.
///
/// `private`, here and for the icons, because it is the browser that is to keep them: a proxy
/// that did would hand them to those the access check refuses.
const KEPT_FOR_GOOD: &str = "private, max-age=31536000, immutable";

/// For the icons, whose names stay when their drawing changes: used as they are for a day, and
/// for a month after it while the browser asks behind the page's back whether they changed.
const KEPT_FOR_A_DAY: &str = "private, max-age=86400, stale-while-revalidate=2592000";

/// For the index, which names the scripts of the release it belongs to: kept without asking, it
/// would keep a new release from whoever has the old one.
const ASKED_FOR_EVERY_TIME: &str = "no-cache";

/// The built page's folders beside its index, with how long a browser may keep what is in each.
const PAGE_FOLDERS: [(&str, &str); 2] = [("assets", KEPT_FOR_GOOD), ("icons", KEPT_FOR_A_DAY)];

/// The files of a folder of the built page, each answer saying how long it may be kept. A file
/// the build compressed ahead is sent so to whoever takes it; the rest are compressed on the way
/// out like any other answer.
fn page_files(dir: &std::path::Path, kept: &'static str) -> Router {
    let files = tower_http::services::ServeDir::new(dir)
        .precompressed_br()
        .precompressed_gzip();
    Router::new()
        .fallback_service(files)
        .layer(axum::middleware::map_response(move |mut response: Response| async move {
            let status = response.status();
            let headers = response.headers_mut();
            // A missing file may be there after the next release, so its absence is not kept.
            if status.is_success() || status == StatusCode::NOT_MODIFIED {
                headers.insert(header::CACHE_CONTROL, header::HeaderValue::from_static(kept));
            }
            response
        }))
}

/// The frontend's own index, with the bridge inserted ahead of the application.
///
/// Injected here rather than committed into the page so the built frontend stays exactly what
/// the desktop app ships - one build, serving both.
async fn index(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    uri: axum::http::Uri,
) -> Response {
    // The list of documents is no stranger's: what is shared with everyone is reached by its link.
    if matches!(caller, Caller::Stranger) && uri.path() == "/" {
        return to_sign_in(&uri);
    }
    let Some(frontend) = service.frontend.as_ref() else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::from(
                "No frontend was built. Run `npm run build`, then start with --frontend ../dist
",
            ))
            .expect("static response");
    };
    match std::fs::read_to_string(frontend.join("index.html")) {
        Ok(html) => {
            let tag = "<script src=\"/__overseer/bridge.js\"></script>";
            let injected = match html.find("</head>") {
                Some(at) => format!("{}{}{}", &html[..at], tag, &html[at..]),
                None => format!("{}{}", tag, html),
            };
            Response::builder()
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, ASKED_FOR_EVERY_TIME)
                .body(Body::from(injected))
                .expect("static response")
        }
        Err(e) => Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::from(format!("could not read the frontend: {}", e)))
            .expect("static response"),
    }
}


/// The name of the cookie a browser carries once it has presented the token.
const TOKEN_COOKIE: &str = "overseer_token";

/// The name of the cookie a browser carries once someone has signed in.
const SESSION_COOKIE: &str = "overseer_session";

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    cookie_named(headers, TOKEN_COOKIE)
}

fn cookie_named(headers: &HeaderMap, wanted: &str) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == wanted)
        .map(|(_, value)| value.to_string())
}

/// Refuse a request that calls the server by a name it does not go by - see `KnownHosts`.
///
/// Only `Host` is read. A forwarded name would be no evidence: a page that has made its own name
/// point here may send any other header it likes. A request without `Host` is no browser's.
async fn require_known_host(
    State(hosts): State<Arc<KnownHosts>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let expected = request
        .headers()
        .get_all(header::HOST)
        .iter()
        .all(|host| host.to_str().is_ok_and(|host| hosts.expects(host)));
    if !expected {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "this server does not go by that name: open it as localhost, or add the \
                          name to OVERSEER_HOSTS (--hosts)"
            })),
        )
            .into_response();
    }
    next.run(request).await
}

/// Let in what has presented the token or signed in, and say who it is; refuse the rest.
///
/// Applied to everything, including the frontend's own files: the point is that a stranger who
/// finds the port learns nothing, and serving them the application would be a start.
async fn require_access(
    State(service): State<Service>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let headers = request.headers();
    // Without a token or accounts there is no cookie another site's page would have to do without:
    // it could make the browser of whoever visits it write here, and the browser says that it did.
    if !service.access.is_restricted()
        && service.accounts.is_none()
        && !request.method().is_safe()
        && headers.get("sec-fetch-site").is_some_and(|v| v == "cross-site")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "requests from other sites are not taken here" })),
        )
            .into_response();
    }
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let cookie = cookie_token(headers);
    let caller = if service.access.is_restricted()
        && service.access.permits(bearer.as_deref(), cookie.as_deref())
    {
        // Only the token may say whom it acts for: from anyone else the header would be a way
        // to become someone without their password.
        match acting_for(headers) {
            None => Some(Caller::Service),
            Some(username) => match service.accounts.as_ref().and_then(|a| a.user(&username)) {
                Some(user) => Some(Caller::Person(user)),
                None => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "error": "there is no account of that name" })),
                    )
                        .into_response()
                }
            },
        }
    } else if let Some(accounts) = service.accounts.as_ref() {
        // A program presents a key of the account it acts as. A key that is not one - revoked,
        // or mistyped - is refused outright rather than let in as a stranger, so the program
        // learns of it instead of quietly seeing only what is public.
        if let Some(key) = bearer.as_deref().and_then(bearer_secret) {
            return match accounts.by_key(key, chrono::Utc::now()) {
                Some(user) => {
                    request.extensions_mut().insert(Caller::Person(user));
                    next.run(request).await
                }
                None => (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "the key is not known" })),
                )
                    .into_response(),
            };
        }
        // Nobody signed in is still let through, as a stranger: each document says whether it
        // is shared with everyone, and the page has to load for one that is to be drawn.
        Some(
            cookie_named(headers, SESSION_COOKIE)
                .and_then(|token| accounts.session(&token, chrono::Utc::now()))
                .map_or(Caller::Stranger, Caller::Person),
        )
    } else if !service.access.is_restricted() {
        Some(Caller::Service)
    } else {
        None
    };
    if let Some(caller) = caller {
        request.extensions_mut().insert(caller);
        return next.run(request).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "a token is required" })),
    )
        .into_response()
}

/// Send a browser to sign in, and back here afterwards.
fn to_sign_in(uri: &axum::http::Uri) -> Response {
    let here = uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    redirect(&format!("/signin?next={}", escaped_for_query(&here)), None)
}

/// What an `Authorization: Bearer ...` header presents.
fn bearer_secret(value: &str) -> Option<&str> {
    value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The account the token says it acts for, in `X-Overseer-As`.
fn acting_for(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-overseer-as")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_lowercase())
        .filter(|v| !v.is_empty())
}

/// Exchange a token in the address for a cookie, so a browser can follow links afterwards.
///
/// This runs before the check above, because presenting the token is how a browser gets in.
async fn sign_in(
    State(service): State<Service>,
    headers: HeaderMap,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let presented = params.get("token").map(|s| s.as_str());
    if !service.access.permits(None, presented) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "that is not the token" })),
        )
            .into_response();
    }
    let next = staying_here(params.get("next").map(|s| s.as_str()));
    let cookie = format!(
        // HttpOnly: no part of the page needs to read this, and nothing that cannot read it
        // can leak it. SameSite=Strict: another site must not be able to ride the session.
        "{}={}; Path=/; HttpOnly; SameSite=Strict{}",
        TOKEN_COOKIE,
        presented.unwrap_or_default(),
        if over_https(&headers) { "; Secure" } else { "" }
    );
    Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, next)
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .expect("static response")
}


/// Refuse to bounce anywhere but back into this server. A browser reads `\` as `/` and passes over
/// a tab or a line break, so an address holding any of them may lead elsewhere - and a line break
/// is no header at all.
fn staying_here(next: Option<&str>) -> &str {
    match next {
        Some(next)
            if next.starts_with('/')
                && !next.starts_with("//")
                && !next.contains(|c: char| c == '\\' || c.is_control()) =>
        {
            next
        }
        _ => "/",
    }
}

/// Text as it may stand in a query string, every character but the plainest escaped.
fn escaped_for_query(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect()
}

fn escaped_for_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn redirect(to: &str, cookie: Option<String>) -> Response {
    let mut response = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, to);
    if let Some(cookie) = cookie {
        response = response.header(header::SET_COOKIE, cookie);
    }
    response.body(Body::empty()).expect("static response")
}

/// Whether the browser's request came over HTTPS, as the proxy in front of the server says.
fn over_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

/// The cookie that keeps someone signed in, or with no token, the one that ends it.
///
/// SameSite=Lax rather than the token cookie's Strict: a link to a document, followed from a
/// message, should open it rather than ask to sign in again. Secure when the request came over
/// HTTPS, as it does through Railway's proxy, and not otherwise, so that a server on a laptop
/// can still be signed in to.
fn session_cookie(headers: &HeaderMap, token: Option<&str>) -> String {
    let lasts = match token {
        Some(_) => overseer::accounts::SESSION_LASTS.num_seconds(),
        None => 0,
    };
    format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        SESSION_COOKIE,
        token.unwrap_or_default(),
        lasts,
        if over_https(headers) { "; Secure" } else { "" }
    )
}

/// The eye the page's own pages are drawn over, faint behind a form page's card: written into the
/// page, as nothing else may be fetched before signing in.
const FORM_PAGE_EYE: &str = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' \
fill='none' stroke='%23808890' stroke-opacity='0.14' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E\
%3Cpath d='M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0'/%3E\
%3Ccircle cx='12' cy='12' r='3'/%3E%3C/svg%3E\")";

/// A page of its own, needing nothing else from the server: it is shown to people who cannot
/// yet be given anything else, the application's own styles included.
fn form_page(status: StatusCode, title: &str, said: Option<&str>, body: &str) -> Response {
    let said = said
        .map(|s| format!("<p class=\"said\">{}</p>", escaped_for_html(s)))
        .unwrap_or_default();
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>{title} - Overseer</title><style>\
body{{font-family:system-ui,sans-serif;background:#f6f7f8 {eye} center/auto 70vh no-repeat fixed;\
color:#1f2329;display:flex;flex-direction:column;align-items:center;padding:12vh 16px;margin:0;\
min-height:100vh;box-sizing:border-box}}\
.mark{{font-size:22px;font-weight:300;letter-spacing:.3em;text-transform:uppercase;margin:0 0 20px;\
padding-left:.3em;opacity:.8}}\
main{{background:#fff;border-radius:12px;padding:28px;width:100%;max-width:340px;box-sizing:border-box;\
box-shadow:0 1px 3px #0002}}\
h1{{font-size:20px;margin:0 0 18px}}label{{display:block;font-size:13px;margin:12px 0 4px}}\
input{{box-sizing:border-box;width:100%;padding:8px 10px;font:inherit;border:1px solid #cdd0d4;\
border-radius:6px}}button{{margin-top:20px;width:100%;padding:9px;font:inherit;border:0;\
border-radius:6px;background:#3d5f8a;color:#fff;cursor:pointer}}\
.said{{color:#b91c1c;font-size:14px}}.fixed{{font-weight:600}}\
@media (prefers-color-scheme:dark){{body{{background-color:#131416;color:#e9eaec}}\
main{{background:#1b1d20}}input{{background:#131416;color:inherit;border-color:#2e3135}}\
button{{background:#4d6d96}}}}\
</style></head><body><div class=\"mark\">Overseer</div><main><h1>{title}</h1>{said}{body}</main></body></html>",
        eye = FORM_PAGE_EYE,
        title = escaped_for_html(title),
        said = said,
        body = body,
    );
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(html))
        .expect("static response")
}

fn no_accounts() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "this server keeps no accounts" })),
    )
        .into_response()
}

type Fields = std::collections::HashMap<String, String>;

fn field<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).map(|s| s.as_str()).unwrap_or("")
}

/// A link to a node - `/doc/ap31/x.os#project/Items/[scan]` - followed by someone not signed in
/// arrives here with the node after `#`, which a browser keeps through a redirect but never sends
/// the server: put back on where the form goes after, unless what it goes to names one already.
const SIGN_IN_KEEPS_THE_NODE: &str = "<script>(function(){var f=document.forms[0],n=f&&f.elements.next;\
if(n&&location.hash&&n.value.indexOf('#')<0)n.value+=location.hash})()</script>";

fn sign_in_form(status: StatusCode, next: &str, said: Option<&str>) -> Response {
    form_page(
        status,
        "Sign in",
        said,
        &format!(
            "<form method=\"post\" action=\"/signin\">\
<input type=\"hidden\" name=\"next\" value=\"{next}\">\
<label for=\"username\">Username</label>\
<input id=\"username\" name=\"username\" autocomplete=\"username\" autocapitalize=\"none\" required autofocus>\
<label for=\"password\">Password</label>\
<input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"current-password\" required>\
<button>Sign in</button></form>{keep_the_node}",
            next = escaped_for_html(next),
            keep_the_node = SIGN_IN_KEEPS_THE_NODE,
        ),
    )
}

async fn sign_in_page(
    State(service): State<Service>,
    axum::extract::Query(params): axum::extract::Query<Fields>,
) -> Response {
    if service.accounts.is_none() {
        return no_accounts();
    }
    sign_in_form(StatusCode::OK, staying_here(params.get("next").map(|s| s.as_str())), None)
}

/// How many passwords are hashed at once: half the cores, so that a flood of sign-ins leaves the
/// other half to everyone else, and no more than four, since each takes about 19 MB while it runs.
fn hashes_at_once() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get() / 2).clamp(1, 4)
}

/// How long a request waits for its turn to hash before it is told to come back.
const LONGEST_WAIT_TO_HASH: std::time::Duration = std::time::Duration::from_secs(5);

/// Wait for a turn to hash a password, held for as long as what is given back is kept.
async fn turn_to_hash(service: &Service) -> Result<tokio::sync::SemaphorePermit<'_>, HeldBack> {
    match tokio::time::timeout(LONGEST_WAIT_TO_HASH, service.hashing.acquire()).await {
        Ok(Ok(turn)) => Ok(turn),
        _ => Err(HeldBack::Busy),
    }
}

/// Why a password is not looked at now, right or wrong.
enum HeldBack {
    /// Too many wrong ones, and how long is left to wait.
    Wrong(chrono::Duration),
    /// Too many being hashed already.
    Busy,
}

impl HeldBack {
    fn said(&self) -> String {
        match self {
            HeldBack::Wrong(left) => {
                let minutes = (left.num_seconds() + 59) / 60;
                let minutes = minutes.max(1);
                let s = if minutes == 1 { "" } else { "s" };
                format!("too many wrong passwords: try again in {} minute{}", minutes, s)
            }
            HeldBack::Busy => "the server is busy: try again in a moment".to_string(),
        }
    }

    /// `response`, saying when to come back.
    fn answer(&self, mut response: Response) -> Response {
        let seconds = match self {
            HeldBack::Wrong(left) => left.num_seconds().max(0) as u64 + 1,
            HeldBack::Busy => LONGEST_WAIT_TO_HASH.as_secs(),
        };
        response.headers_mut().insert(header::RETRY_AFTER, seconds.into());
        response
    }
}

/// The address a request's wrong passwords are counted under.
fn address_of(connection: SocketAddr, headers: &HeaderMap) -> std::net::IpAddr {
    let forwarded = headers.get_all("x-forwarded-for").iter().next_back().and_then(|v| v.to_str().ok());
    counted_address(connection.ip(), forwarded)
}

/// A turn to hash the password someone signs in with, once it is counted. It is looked at twice:
/// first so that whoever has to wait is told at once and takes no turn from anyone, and again when
/// the turn comes, since others sent beside it may have been wrong by then.
async fn turn_to_sign_in<'a>(
    service: &'a Service,
    username: &str,
    from: std::net::IpAddr,
) -> Result<tokio::sync::SemaphorePermit<'a>, HeldBack> {
    let limit = &service.sign_in_limit;
    if let Some(left) = limit.sign_in_wait(username, from, chrono::Utc::now()) {
        return Err(HeldBack::Wrong(left));
    }
    let turn = turn_to_hash(service).await?;
    limit.try_sign_in(username, from, chrono::Utc::now()).map_err(HeldBack::Wrong)?;
    Ok(turn)
}

/// The same for the current password, given to change it.
async fn turn_to_change<'a>(
    service: &'a Service,
    username: &str,
) -> Result<tokio::sync::SemaphorePermit<'a>, HeldBack> {
    let limit = &service.sign_in_limit;
    if let Some(left) = limit.change_wait(username, chrono::Utc::now()) {
        return Err(HeldBack::Wrong(left));
    }
    let turn = turn_to_hash(service).await?;
    limit.try_change(username, chrono::Utc::now()).map_err(HeldBack::Wrong)?;
    Ok(turn)
}

// Hashing a password takes a few tens of milliseconds of one core. That is done where the
// request is, rather than on the blocking pool, which is two threads wide and may be in the
// middle of a long resolve: a sign-in should not wait half a minute behind someone's tracker.
async fn sign_in_with_password(
    State(service): State<Service>,
    ConnectInfo(connection): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Form(fields): axum::extract::Form<Fields>,
) -> Response {
    let Some(accounts) = service.accounts.as_ref() else {
        return no_accounts();
    };
    let next = staying_here(fields.get("next").map(|s| s.as_str()));
    let username = field(&fields, "username");
    let from = address_of(connection, &headers);
    let _turn = match turn_to_sign_in(&service, username, from).await {
        Ok(turn) => turn,
        Err(held) => return held.answer(sign_in_form(StatusCode::TOO_MANY_REQUESTS, next, Some(&held.said()))),
    };
    let signed_in = accounts.sign_in(username, field(&fields, "password"), chrono::Utc::now());
    // A session that could not be written down is no wrong password.
    if !matches!(signed_in, Err(AccountError::Refused(_))) {
        service.sign_in_limit.sign_in_was_right(username, from);
    }
    match signed_in {
        Ok((_, token)) => redirect(next, Some(session_cookie(&headers, Some(&token)))),
        Err(AccountError::Refused(said)) => sign_in_form(StatusCode::UNAUTHORIZED, next, Some(&said)),
        Err(AccountError::Failed(said)) => {
            sign_in_form(StatusCode::INTERNAL_SERVER_ERROR, next, Some(&said))
        }
    }
}

async fn sign_out(State(service): State<Service>, headers: HeaderMap) -> Response {
    if let (Some(accounts), Some(token)) =
        (service.accounts.as_ref(), cookie_named(&headers, SESSION_COOKIE))
    {
        let _ = accounts.sign_out(&token, chrono::Utc::now());
    }
    redirect("/signin", Some(session_cookie(&headers, None)))
}

fn join_form(
    status: StatusCode,
    invite: &str,
    invited: &overseer::accounts::Invited,
    said: Option<&str>,
) -> Response {
    let (title, who) = match (&invited.username, invited.resets) {
        (Some(username), true) => (
            "A new password",
            format!("<p>For <span class=\"fixed\">{}</span></p>", escaped_for_html(username)),
        ),
        (Some(username), false) => (
            "Join",
            format!(
                "<p>As <span class=\"fixed\">{}</span></p>\
<label for=\"name\">Display name</label><input id=\"name\" name=\"name\" required>",
                escaped_for_html(username)
            ),
        ),
        (None, _) => (
            "Join",
            "<label for=\"username\">Username</label>\
<input id=\"username\" name=\"username\" autocomplete=\"username\" autocapitalize=\"none\" \
pattern=\"[a-z0-9_\\-]+\" title=\"lower case letters, digits, - and _\" required autofocus>\
<label for=\"name\">Display name</label><input id=\"name\" name=\"name\" required>"
                .to_string(),
        ),
    };
    form_page(
        status,
        title,
        said,
        &format!(
            "<form method=\"post\" action=\"/join\">\
<input type=\"hidden\" name=\"invite\" value=\"{invite}\">{who}\
<label for=\"password\">Password</label>\
<input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"new-password\" minlength=\"{shortest}\" required>\
<button>{title}</button></form>",
            invite = escaped_for_html(invite),
            who = who,
            shortest = overseer::accounts::SHORTEST_PASSWORD,
            title = if invited.resets { "Set the password" } else { "Join" },
        ),
    )
}

fn invite_gone() -> Response {
    form_page(
        StatusCode::GONE,
        "This invite cannot be used",
        Some("It has been used already, or it has expired. Ask for a new one."),
        "",
    )
}

async fn join_page(
    State(service): State<Service>,
    axum::extract::Query(params): axum::extract::Query<Fields>,
) -> Response {
    let Some(accounts) = service.accounts.as_ref() else {
        return no_accounts();
    };
    let invite = field(&params, "invite");
    match accounts.invited(invite, chrono::Utc::now()) {
        Some(invited) => join_form(StatusCode::OK, invite, &invited, None),
        None => invite_gone(),
    }
}

async fn join_with_invite(
    State(service): State<Service>,
    headers: HeaderMap,
    axum::extract::Form(fields): axum::extract::Form<Fields>,
) -> Response {
    let Some(accounts) = service.accounts.as_ref() else {
        return no_accounts();
    };
    let invite = field(&fields, "invite");
    let now = chrono::Utc::now();
    let Some(invited) = accounts.invited(invite, now) else {
        return invite_gone();
    };
    let _turn = match turn_to_hash(&service).await {
        Ok(turn) => turn,
        Err(held) => {
            let form = join_form(StatusCode::TOO_MANY_REQUESTS, invite, &invited, Some(&held.said()));
            return held.answer(form);
        }
    };
    match accounts.join(
        invite,
        field(&fields, "username"),
        field(&fields, "name"),
        field(&fields, "password"),
        now,
    ) {
        Ok((user, token)) => {
            // Someone whose password was being guessed gets in by a reset, and starts afresh.
            service.sign_in_limit.clear(&user.username);
            redirect("/", Some(session_cookie(&headers, Some(&token))))
        }
        Err(AccountError::Refused(said)) => {
            join_form(StatusCode::BAD_REQUEST, invite, &invited, Some(&said))
        }
        Err(AccountError::Failed(said)) => {
            join_form(StatusCode::INTERNAL_SERVER_ERROR, invite, &invited, Some(&said))
        }
    }
}

fn account_refusal(error: AccountError) -> (StatusCode, Json<serde_json::Value>) {
    match error {
        AccountError::Refused(said) => (StatusCode::BAD_REQUEST, Json(json!({ "error": said }))),
        AccountError::Failed(said) => {
            (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": said })))
        }
    }
}

fn signed_in(caller: &Caller) -> Result<&User, (StatusCode, Json<serde_json::Value>)> {
    match caller {
        Caller::Person(user) => Ok(user),
        Caller::Service => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "this is the server's token, not an account" })),
        )),
        Caller::Stranger | Caller::Visitor => Err(sign_in_first()),
    }
}

/// An account as `/account/me` answers it: its chip's colour as `color`, and as `colour`, the old
/// spelling, for a while.
fn account_json(user: &User) -> serde_json::Value {
    let mut said = json!(user);
    if let Some(fields) = said.as_object_mut() {
        let colour = fields.get("colour").cloned().unwrap_or(serde_json::Value::Null);
        fields.insert("color".to_string(), colour);
    }
    said
}

/// Who is signed in.
async fn me(Extension(caller): Extension<Caller>) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    Ok(Json(account_json(signed_in(&caller)?)))
}

#[derive(serde::Deserialize)]
struct OwnChange {
    #[serde(default)]
    name: Option<String>,
    /// The chip's colour, `#rrggbb` or `#rgb`; empty for the default.
    #[serde(default)]
    color: Option<String>,
    /// The old spelling of `color`, taken for a while; `color` wins where both are given.
    #[serde(default)]
    colour: Option<String>,
    /// A library icon for the chip, such as `bot`; empty for none.
    #[serde(default)]
    icon: Option<String>,
    /// The chip's shape, such as `tag`; empty for the default.
    #[serde(default)]
    shape: Option<String>,
    /// Whether the account is a bot rather than a person.
    #[serde(default)]
    bot: Option<bool>,
    #[serde(default)]
    password: Option<String>,
    /// The password now, which a new one needs.
    #[serde(default)]
    current: Option<String>,
}

/// Change one's own display name, chip, whether the account is a bot, or password. A request with a
/// password is counted, and every refusal of one counts as a wrong password, whatever it was for.
async fn change_me(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    Json(body): Json<OwnChange>,
) -> Response {
    let username = match &caller {
        Caller::Person(user) if service.accounts.is_some() && body.password.is_some() => &user.username,
        _ => return change_own(&service, &caller, &headers, &body).into_response(),
    };
    let _turn = match turn_to_change(&service, username).await {
        Ok(turn) => turn,
        Err(held) => {
            let said = Json(json!({ "error": held.said() }));
            return held.answer((StatusCode::TOO_MANY_REQUESTS, said).into_response());
        }
    };
    let changed = change_own(&service, &caller, &headers, &body);
    if !matches!(changed, Err((StatusCode::BAD_REQUEST, _))) {
        service.sign_in_limit.change_was_right(username);
    }
    changed.into_response()
}

fn change_own(
    service: &Service,
    caller: &Caller,
    headers: &HeaderMap,
    body: &OwnChange,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let accounts = service.accounts.as_ref().ok_or_else(|| {
        (StatusCode::NOT_FOUND, Json(json!({ "error": "this server keeps no accounts" })))
    })?;
    let user = signed_in(caller)?;
    let password = body
        .password
        .as_deref()
        .map(|new| (body.current.as_deref().unwrap_or(""), new));
    // The accounts check an icon's name; only the server that serves the page can see whether
    // the library has it.
    if let (Some(icon), Some(frontend)) = (body.icon.as_deref().map(str::trim), service.frontend.as_ref()) {
        if !icon.is_empty() && overseer::accounts::valid_icon(icon).is_ok() && !frontend.join("icons").join(format!("{}.svg", icon)).is_file() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("the icon library has no icon named '{}'", icon) })),
            ));
        }
    }
    let changed = accounts
        .change_own(
            &user.username,
            body.name.as_deref(),
            body.color.as_deref().or(body.colour.as_deref()),
            body.icon.as_deref(),
            body.shape.as_deref(),
            body.bot,
            password,
            cookie_named(headers, SESSION_COOKIE).as_deref(),
            chrono::Utc::now(),
        )
        .map_err(account_refusal)?;
    Ok(Json(account_json(&changed)))
}

fn keeps_accounts(service: &Service) -> Result<&Accounts, (StatusCode, Json<serde_json::Value>)> {
    service.accounts.as_deref().ok_or_else(|| {
        (StatusCode::NOT_FOUND, Json(json!({ "error": "this server keeps no accounts" })))
    })
}

/// One's own keys, by name, when each was made and last used.
async fn keys(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let accounts = keeps_accounts(&service)?;
    let user = signed_in(&caller)?;
    Ok(Json(json!({ "keys": accounts.keys(&user.username) })))
}

#[derive(serde::Deserialize)]
struct KeyAsked {
    name: String,
}

/// Make a key for a program to act as oneself with, and answer it - the only time it is shown.
async fn make_key(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    Json(body): Json<KeyAsked>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let accounts = keeps_accounts(&service)?;
    let user = signed_in(&caller)?;
    let key = accounts
        .make_key(&user.username, &body.name, chrono::Utc::now())
        .map_err(account_refusal)?;
    Ok(Json(json!({ "name": body.name.trim(), "key": key })))
}

/// Revoke one of one's own keys.
async fn revoke_key(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let accounts = keeps_accounts(&service)?;
    let user = signed_in(&caller)?;
    if !accounts
        .revoke_key(&user.username, &name, chrono::Utc::now())
        .map_err(account_refusal)?
    {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "there is no key of that name" })),
        ));
    }
    Ok(Json(json!({ "revoked": name })))
}

/// Make one's own `sharing.os`, unless there is one, and answer its full name.
async fn start_sharing(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let user = signed_in(&caller)?;
    let folder = service.documents.path().join(&user.username);
    overseer::access::start_sharing(&folder)
        .map_err(|e| respond(RequestError::Failed(format!("could not make the sharing document: {:?}", e.kind()))))?;
    Ok(Json(json!({
        "document": format!("{}/{}", user.username, overseer::access::SHARING),
    })))
}

/// What each entry of one's own `sharing.os` comes to now - see `DocumentRoot::sharing_reach`.
async fn sharing_reach(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let user = signed_in(&caller)?;
    let owner = user.username.clone();
    let documents = service.documents.clone();
    let shares = tokio::task::spawn_blocking(move || documents.sharing_reach(&owner))
        .await
        .map_err(|e| respond(RequestError::Failed(format!("reading what is shared panicked: {}", e))))?;
    Ok(Json(json!({ "shares": shares })))
}

#[derive(serde::Deserialize)]
struct InviteAsked {
    /// The account to send a new password to; absent, an invite for someone new.
    #[serde(default)]
    reset: Option<String>,
}

/// Make an invite, or a link that sets a new password. Only an admin, or the token, may.
async fn invite(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    Json(body): Json<InviteAsked>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let accounts = service.accounts.as_ref().ok_or_else(|| {
        (StatusCode::NOT_FOUND, Json(json!({ "error": "this server keeps no accounts" })))
    })?;
    match &caller {
        Caller::Person(user) if !user.admin => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "only an admin may invite" })),
            ));
        }
        Caller::Stranger | Caller::Visitor => return Err(sign_in_first()),
        Caller::Person(_) | Caller::Service => {}
    }
    if let Some(username) = body.reset.as_deref() {
        if accounts.user(&username.trim().to_lowercase()).is_none() {
            return Err((
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "there is no account of that name" })),
            ));
        }
    }
    let now = chrono::Utc::now();
    let token = accounts
        .invite(body.reset.as_deref(), false, now)
        .map_err(account_refusal)?;
    Ok(Json(json!({
        "link": format!("/join?invite={}", token),
        "expires": (now + overseer::accounts::INVITE_LASTS).to_rfc3339(),
    })))
}

/// Which node an operation is about.
///
/// Both a document name and an address contain slashes, so neither belongs in the path -
/// query parameters escape them properly and leave the address readable in a log.
#[derive(serde::Deserialize)]
struct Target {
    document: String,
    address: String,
}

#[derive(serde::Deserialize)]
struct WriteBody {
    /// Fields to set on the new entry, for an append.
    #[serde(default)]
    fields: std::collections::HashMap<String, overseer::types::OverseerValue>,
    /// What the new entry is made from on top of its list's template, for an append: a
    /// reference as a document writes it, `Catalog/[apple]`.
    #[serde(default)]
    with: Option<String>,
    /// The value, for a set.
    #[serde(default)]
    value: Option<overseer::types::OverseerValue>,
}

/// Read the subtree at an address: a catalogue, a day, one food's portion weight.
async fn read_at(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(target): axum::extract::Query<Target>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let view = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.read_at(&target.document, &target.address))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("reading panicked: {}", e))))?
        .map_err(respond)?;
    // The view itself, not wrapped again: it already carries the node, its address and the
    // addresses of its children, and a caller reaching through two "node" keys to find the
    // first one is a sign the shape is wrong.
    Ok(Json(json!(view)))
}

/// What `GET /v1/search` is asked: the list, the text, and optionally the fields to look in and
/// how many entries to answer with.
#[derive(serde::Deserialize)]
struct SearchQuery {
    document: String,
    address: String,
    q: String,
    #[serde(default)]
    by: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

/// The entries of a list that match a text - see `DocumentRoot::search`. A client looking one
/// thing up in a large catalogue is sent the few entries that match, not the whole list.
async fn search_at(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(asked): axum::extract::Query<SearchQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let found = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            documents.search(&asked.document, &asked.address, &asked.q, asked.by.as_deref(), asked.limit)
        })
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("searching panicked: {}", e))))?
        .map_err(respond)?;
    Ok(Json(json!(found)))
}

#[derive(serde::Deserialize)]
struct SourceQuery {
    document: String,
    /// The version the caller already holds, as `If-None-Match` says it too.
    #[serde(default)]
    since: Option<String>,
}

/// A document's text as it is written - see `DocumentRoot::source`.
///
/// A caller that names the version it holds, by `since` or `If-None-Match`, is answered
/// `304 Not Modified` with no body while the text is still that version: a program reading the
/// same large document again and again is sent it only when it changed. Refusals come first, so a
/// 304 tells nothing to whoever may not read the document.
async fn read_source(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    axum::extract::Query(which): axum::extract::Query<SourceQuery>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let document = which.document;
    let mut held: Vec<String> = Vec::new();
    held.extend(which.since);
    if let Some(value) = headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) {
        held.extend(value.split(',').map(str::to_string));
    }
    let is_held = move |tag: &str| {
        held.iter().any(|version| version.trim().trim_start_matches("W/").trim_matches('"') == tag)
    };
    let since = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.source_unless(&document, is_held))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("reading panicked: {}", e))))?
        .map_err(respond)?;
    Ok(match since {
        SourceSince::Unchanged(tag) => {
            (StatusCode::NOT_MODIFIED, [(header::ETAG, format!("\"{}\"", tag))]).into_response()
        }
        SourceSince::Changed(source) => {
            ([(header::ETAG, format!("\"{}\"", source.tag))], Json(json!(source))).into_response()
        }
    })
}

/// Write a document's whole text, the request's body - see `DocumentRoot::put_source`. What the
/// caller expects of it comes as HTTP says: `If-Match` with the version or ETag it is replacing,
/// `If-None-Match: *` for one that must not be there yet. Answered `201` for a document made.
async fn write_source(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    axum::extract::Query(which): axum::extract::Query<Which>,
    body: axum::body::Bytes,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let text = String::from_utf8(body.to_vec())
        .map_err(|_| respond(RequestError::Rejected("the text is not UTF-8".into())))?;
    let said = |name| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim);
    let expect = match (said(header::IF_MATCH), said(header::IF_NONE_MATCH)) {
        (Some(_), Some(_)) => {
            return Err(respond(RequestError::Rejected("send If-Match or If-None-Match, not both".into())));
        }
        (None, Some("*")) => Expect::Absent,
        (None, Some(_)) => {
            return Err(respond(RequestError::Rejected("If-None-Match takes only * here".into())));
        }
        (Some(held), None) => Expect::Version(
            held.split(',').map(|v| v.trim().trim_start_matches("W/").trim_matches('"').to_string()).collect(),
        ),
        (None, None) => Expect::Anything,
    };
    let documents = service.documents.clone();
    let put = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.put_source(&which.document, &text, expect))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("writing panicked: {}", e))))?
        .map_err(respond)?;
    let status = if put.created { StatusCode::CREATED } else { StatusCode::OK };
    let tag = format!("\"{}\"", put.version);
    Ok((status, [(header::ETAG, tag)], Json(json!(put))).into_response())
}

/// Which file beside which document `/v1/file` is asked for.
#[derive(serde::Deserialize)]
struct FileQuery {
    doc: String,
    path: String,
}

fn sha256_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{:02x}", b)).collect()
}

/// A file kept beside a document, as its bytes, with their sha256 as the version - see
/// `DocumentRoot::kept_file`. A caller already holding that version is told so and nothing more.
async fn read_file(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    axum::extract::Query(which): axum::extract::Query<FileQuery>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.kept_file(&which.doc, &which.path))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("reading panicked: {}", e))))?
        .map_err(respond)?;
    let sha256 = sha256_of(&bytes);
    let tag = format!("\"{}\"", sha256);
    let held = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|v| v.trim().trim_start_matches("W/").trim_matches('"') == sha256));
    if held {
        return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response());
    }
    Ok((
        [(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::ETAG, tag)],
        bytes,
    )
        .into_response())
}

/// Keep the request's body as a file beside a document, at the path named, in place of what was
/// there - see `DocumentRoot::keep_file`.
async fn keep_file(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(which): axum::extract::Query<FileQuery>,
    body: axum::body::Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let path = which.path.clone();
    let sha256 = sha256_of(&body);
    tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.keep_file(&which.doc, &which.path, &body))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("writing panicked: {}", e))))?
        .map_err(respond)?;
    Ok(Json(json!({ "path": path, "sha256": sha256 })))
}

/// Remove a file kept beside a document.
async fn drop_file(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(which): axum::extract::Query<FileQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let path = which.path.clone();
    tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.drop_file(&which.doc, &which.path))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("removing panicked: {}", e))))?
        .map_err(respond)?;
    Ok(Json(json!({ "removed": path })))
}

/// Append an entry to the list at an address.
async fn append_at(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(target): axum::extract::Query<Target>,
    Json(body): Json<WriteBody>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            documents.append_at_with(&target.document, &target.address, &body.fields, body.with.as_deref())
        })
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("writing panicked: {}", e))))?
        .map_err(respond)?;
    json_bytes(&outcome)
}

/// Set the value at an address.
async fn set_at(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(target): axum::extract::Query<Target>,
    Json(body): Json<WriteBody>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let Some(value) = body.value else {
        return Err(respond(RequestError::Rejected("'value' is required".into())));
    };
    let documents = service.documents.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.set_at(&target.document, &target.address, value))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("writing panicked: {}", e))))?
        .map_err(respond)?;
    json_bytes(&outcome)
}


/// Remove the entry at an address.
async fn remove_at(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(target): axum::extract::Query<Target>,
    // Optional, and optional on purpose: a list with a key addresses its entries by that key
    // and cannot go stale, so insisting would be noise. Sent, it is checked - see `remove_at`.
    // Taken as bytes, since an empty body is none whatever its headers call it, and one that
    // cannot be read must not pass for none: the entry would go unchecked.
    body: axum::body::Bytes,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let expect = if body.is_empty() {
        Default::default()
    } else {
        serde_json::from_slice::<WriteBody>(&body)
            .map_err(|e| respond(RequestError::Rejected(format!("what the entry should hold cannot be read: {}", e))))?
            .fields
    };
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            documents.remove_at(&target.document, &target.address, &expect)
        })
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("writing panicked: {}", e))))?
        .map_err(respond)?;
    json_bytes(&outcome)
}


#[derive(serde::Deserialize)]
struct EventBody {
    event: String,
}

/// Press something the document declares - a button's `on click`, say.
async fn run_event(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(target): axum::extract::Query<Target>,
    Json(body): Json<EventBody>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            documents.run_event(&target.document, &target.address, &body.event)
        })
    })
    .await
    .map_err(|e| respond(RequestError::Failed(format!("the event panicked: {}", e))))?
    .map_err(respond)?;
    json_bytes(&outcome)
}

/// Take back the last write to a document.
async fn undo(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::Query(which): axum::extract::Query<Which>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let documents = service.documents.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.undo(&which.document))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("the undo panicked: {}", e))))?
        .map_err(respond)?;
    Ok(Json(outcome))
}

#[derive(serde::Deserialize)]
struct Which {
    document: String,
}

/// The most documents one `/v1/watch` stream follows; each is looked at every couple of seconds.
const MOST_WATCHED: usize = 64;

/// Hear each time a document's file changes, as its version - see `overseer::watch`.
///
/// `document=` names one: a `changed` event with the version it has now, then one per version
/// after, each led by a `read` event when its mounts read files. `documents=`, repeated, names
/// several in one stream, so a browser's tabs can share one connection - over plain HTTP it opens
/// at most six to a server, and a stream holds one for good. Each is then a `heard` event of JSON
/// naming its document, and one that cannot be watched is a `refused` event, not the stream's end.
/// Only versions: what a page shows depends on who is looking, so each asks for its own catch-up.
/// Reading is enough to listen, since a document shared only to be read still moves.
async fn watch(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
) -> Result<
    axum::response::sse::Sse<
        impl futures_util::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>,
    >,
    (StatusCode, Json<serde_json::Value>),
> {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use futures_util::StreamExt;
    use overseer::watch::Heard;
    use tokio::sync::broadcast::error::RecvError;
    let mut one: Option<String> = None;
    let mut several: Vec<String> = Vec::new();
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match key.as_ref() {
            "document" => one = Some(value.into_owned()),
            "documents" if !several.iter().any(|s| s.as_str() == value.as_ref()) => several.push(value.into_owned()),
            _ => {}
        }
    }
    let tagged = one.is_none();
    let names = match (one, several.len()) {
        (Some(one), 0) => vec![one],
        (None, 1..=MOST_WATCHED) => several,
        (None, n) if n > MOST_WATCHED => {
            return Err(respond(RequestError::Rejected(format!(
                "at most {} documents are watched in one stream",
                MOST_WATCHED
            ))))
        }
        _ => return Err(respond(RequestError::Rejected("name one `document`, or several `documents`".into()))),
    };
    let documents = service.documents.clone();
    let listened = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || {
            names
                .into_iter()
                .map(|name| {
                    let listening = documents.resolve(&name).map(|path| overseer::watch::listen(&path));
                    (name, listening)
                })
                .collect::<Vec<_>>()
        })
    })
    .await
    .map_err(|e| respond(RequestError::Failed(format!("watching panicked: {}", e))))?;

    let mut refused = Vec::new();
    let mut each = Vec::new();
    for (name, listening) in listened {
        let (now, listening) = match listening {
            Ok(listening) => listening,
            Err(error) if !tagged => return Err(respond(error)),
            Err(error) => {
                let (_, Json(body)) = respond(error);
                let said = serde_json::json!({ "document": name, "error": body["error"] });
                refused.push(Ok(Event::default().event("refused").data(said.to_string())));
                continue;
            }
        };
        let heard = futures_util::stream::unfold((Some(now), listening), move |(first, mut listening)| {
            let name = name.clone();
            async move {
                if let Some(heard) = first {
                    return Some(((name, heard), (None, listening)));
                }
                loop {
                    match listening.recv().await {
                        Ok(heard) => return Some(((name, heard), (None, listening))),
                        // Versions missed only mean the next one is newer still.
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => return None,
                    }
                }
            }
        });
        each.push(heard.boxed());
    }
    let said = move |(name, heard): (String, Heard)| {
        let mut events = Vec::new();
        if tagged {
            let said = serde_json::json!({ "document": name, "version": heard.version, "read_from": heard.read_from });
            events.push(Ok(Event::default().event("heard").data(said.to_string())));
            return events;
        }
        // What the document's mounts read goes as an event of its own, ahead of the version, so a
        // page that knows only `changed` goes on reading the version alone - see `watch::Heard`.
        if !heard.read_from.is_empty() {
            events.push(Ok(Event::default().event("read").data(heard.read_from)));
        }
        events.push(Ok(Event::default().event("changed").data(heard.version)));
        events
    };
    let heard = futures_util::stream::select_all(each).flat_map(move |one| futures_util::stream::iter(said(one)));
    let stream = futures_util::stream::iter(refused).chain(heard);
    // Several stay open with every one refused, or the browser would ask again at once, forever.
    let stream = if tagged { stream.chain(futures_util::stream::pending()).boxed() } else { stream.boxed() };
    // Kept alive, or a proxy in front of the server closes a quiet stream.
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// Report what went wrong without describing the filesystem to whoever asked.
///
/// A press the document refused says so in `refused` as well as `error`, so a caller can tell
/// the document's own sentence, meant for whoever pressed, from something that went wrong.
fn respond(error: RequestError) -> (StatusCode, Json<serde_json::Value>) {
    let status = match error {
        RequestError::Rejected(_) => StatusCode::BAD_REQUEST,
        RequestError::NotFound(_) => StatusCode::NOT_FOUND,
        RequestError::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        RequestError::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
        RequestError::SignIn => StatusCode::UNAUTHORIZED,
        RequestError::ReadOnly(_) => StatusCode::FORBIDDEN,
        RequestError::Stale(_) => StatusCode::PRECONDITION_FAILED,
    };
    match error {
        // A press on a document only to be read is refused in a sentence for whoever pressed
        // too: without it the page takes the long way, runs the press itself, and its save is
        // refused instead, which it can only answer with an error in place of the document.
        RequestError::Refused(said) | RequestError::ReadOnly(said) => {
            (status, Json(json!({ "error": said, "refused": said })))
        }
        other => (status, Json(json!({ "error": other.to_string() }))),
    }
}

/// What whoever asks can reach: `documents`, every one by its full name, and the same grouped
/// into `mine`, `shared` (by owner) and `public` - see `DocumentRoot::listing`.
async fn list(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if matches!(caller, Caller::Stranger) {
        return Err(sign_in_first());
    }
    let documents = service.documents.clone();
    let listing = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.listing())
    })
    .await
    .map_err(|e| respond(RequestError::Failed(format!("listing panicked: {}", e))))?;
    Ok(Json(json!(listing)))
}

/// Whether the caller is a browser asking to look at something.
///
/// The same URL serves the document either way: a person following a link gets the document
/// rendered, a program asking for data gets the data. Having one address mean two things
/// depending on a header is a small cost against having a link that shows a wall of JSON to
/// anyone who pastes it into a browser.
fn wants_a_page(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .map(|accept| accept.contains("text/html"))
        .unwrap_or(false)
}

async fn document(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Response, (StatusCode, Json<serde_json::Value>)> {
    // Resolving is CPU work rather than IO, and long enough on a large document to block the
    // runtime thread it lands on, so it runs where blocking is expected.
    let documents = service.documents.clone();
    let resolved = tokio::task::spawn_blocking(move || {
        documents.as_asker(caller.asker(), || documents.open(&name))
    })
        .await
        .map_err(|e| respond(RequestError::Failed(format!("resolving panicked: {}", e))))?
        .map_err(respond)?;
    // As the page draws it, without what only writing the document back needs, and every entry
    // whole - see `ForAReader`.
    #[derive(serde::Serialize)]
    struct Opened<T> {
        nodes: T,
    }
    let since = std::time::Instant::now();
    let bytes = serde_json::to_vec(&Opened { nodes: overseer::types::ForAReader(resolved) })
        .map_err(|e| respond(RequestError::Failed(format!("could not encode the answer: {}", e))))?;
    if overseer::resolver::profile_enabled() {
        eprintln!("[PHASE] open serialised {:.1} ms, {} bytes", since.elapsed().as_secs_f64() * 1000.0, bytes.len());
    }
    Ok(([(header::CONTENT_TYPE, "application/json")], bytes).into_response())
}

/// Hand back to the operating system the memory a request stopped needing.
///
/// Freeing memory inside a process does not return it: the allocator keeps it for the next
/// request, which is usually right and is wrong here. Resolving one large document peaks at
/// around a hundred and sixty megabytes, and the next request may be half an hour away - so
/// without this the service sits on the high-water mark of everything it has ever done, and a
/// host that bills by memory held bills for all of it.
///
/// glibc only, which is what the container runs; everywhere else this is nothing. Declared
/// directly rather than through a crate, since it is one symbol and adding a dependency to the
/// server for it would be the larger change.
///
/// Rate-limited because it walks the arenas: worth doing after a resolve that took forty
/// seconds, not after each of a hundred small reads while someone scrolls a page.
#[cfg(target_env = "gnu")]
fn release_free_memory() {
    use parking_lot::Mutex;
    use std::time::{Duration, Instant};

    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    const NOT_MORE_OFTEN_THAN: Duration = Duration::from_secs(2);

    {
        let mut last = LAST.lock();
        let now = Instant::now();
        if last.map(|then| now.duration_since(then) < NOT_MORE_OFTEN_THAN) == Some(true) {
            return;
        }
        *last = Some(now);
    }

    trim_the_allocator();
}

/// Hand what the allocator holds free back to the system, now - see `release_free_memory`.
#[cfg(target_env = "gnu")]
fn trim_the_allocator() {
    extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    // Safety: no arguments to get wrong, no pointers involved, and it is safe to call at any
    // time from any thread - it takes the allocator's own locks.
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(not(target_env = "gnu"))]
fn release_free_memory() {}

#[cfg(not(target_env = "gnu"))]
fn trim_the_allocator() {}

/// Let go of what nobody has used for `OVERSEER_IDLE_MINUTES`, checked once a minute - see
/// `overseer::document_cache::let_go_idle_everywhere`. A document let go is written to disk and
/// read back from there when next asked for, so the first request after a quiet stretch pays for
/// that read and nothing else does.
///
/// Trimmed after, once what was let go has been written out: the writes run on threads of their
/// own, and until they are done the trees they write are still held.
fn let_go_when_idle() {
    let Some(limit) = overseer::document_cache::idle_limit() else { return };
    let every = limit.min(std::time::Duration::from_secs(60));
    std::thread::spawn(move || loop {
        std::thread::sleep(every);
        let gone = overseer::document_cache::let_go_idle_everywhere(limit);
        if gone == 0 {
            continue;
        }
        overseer::document_disk::settled();
        trim_the_allocator();
        if overseer::memory_report::every().is_some() {
            eprintln!("idle: let go of {} | {}", gone, overseer::memory_report::line());
        }
    });
}

/// Print where the memory is after a request that took long enough to have needed a lot of it,
/// or that grew the heap by more than `OVERSEER_MEMORY_GROWTH_MB` however quickly it ran - see
/// `overseer::memory_report`. A slow request prints once a minute at most, so a run of slow writes
/// is not a flood; one that grew the heap that much always does, each being a spike worth putting
/// a name to. On a thread of its own, since measuring the caches walks the trees they hold.
fn report_after(grown: overseer::heap::Grown) {
    use parking_lot::Mutex;
    use std::time::{Duration, Instant};

    const SLOW: Duration = Duration::from_secs(5);
    const NOT_MORE_OFTEN_THAN: Duration = Duration::from_secs(60);
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);

    if overseer::memory_report::every().is_none() {
        return;
    }
    let grew_a_lot = overseer::heap::installed() && grown.grew() >= overseer::memory_report::growth_worth_a_line();
    if !grew_a_lot {
        if grown.took < SLOW {
            return;
        }
        let mut last = LAST.lock();
        let now = Instant::now();
        if last.is_some_and(|then| now.duration_since(then) < NOT_MORE_OFTEN_THAN) {
            return;
        }
        *last = Some(now);
    }
    let said = overseer::memory_report::after_request(&grown);
    std::thread::spawn(move || eprintln!("{} {}", said, overseer::memory_report::line()));
}

/// Print where the memory is every so often, for as long as the server runs - see
/// `overseer::memory_report`.
fn report_memory_regularly() {
    let Some(every) = overseer::memory_report::every() else { return };
    std::thread::spawn(move || loop {
        std::thread::sleep(every);
        eprintln!("memory: {}", overseer::memory_report::periodic_line());
    });
}

/// Runs after every response, so nothing has to remember to ask.
async fn give_back_memory(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let watch = overseer::heap::begin(request.uri().path());
    let response = next.run(request).await;
    let grown = watch.end();
    // Should a request have worked a document out without handing it to the document cache.
    overseer::parts::let_go_of_summary_reads();
    release_free_memory();
    report_after(grown);
    response
}

// Counted, so the memory lines can say what the heap held over a stretch of time and how much each
// request made it grow - see `overseer::heap`.
#[global_allocator]
static ALLOCATOR: overseer::heap::Counting<std::alloc::System> = overseer::heap::Counting(std::alloc::System);

fn main() {
    // Tokio's blocking pool is five hundred threads by default, and every document operation
    // runs on it. That is the wrong shape for this service twice over.
    //
    // The work is serialised behind the documents anyway - one bot, one reader - so the extra
    // threads buy no throughput. And under glibc each thread that allocates is given a heap
    // arena of its own, which is never handed back: a resolve peaking at a hundred and sixty
    // megabytes on each of a dozen different threads leaves a dozen high-water marks, and the
    // service sits on their sum. That is what turned a two-hundred-megabyte peak into two
    // gigabytes held, and why it arrived in steps rather than climbing.
    //
    // Two rather than one so that a slow resolve cannot block a quick read behind it.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(2)
        // Each thread counts what it allocates on its own before passing it on - see
        // `overseer::heap` - so what a thread has not passed on is passed on before it goes.
        .on_thread_stop(overseer::heap::flush_this_thread)
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("cannot start: {}", e);
            std::process::exit(1);
        }
    };
    runtime.block_on(serve());
}

async fn serve() {
    let mut root: Option<String> = None;
    let mut frontend_dir: Option<String> = None;
    let mut port: Option<String> = None;
    let mut bind: Option<String> = None;
    let mut hosts: Option<String> = None;
    let mut open = false;
    let mut accounts_file: Option<String> = None;
    let mut admin: Option<String> = None;
    let mut examples_dir: Option<String> = None;
    // Read from the environment or a file rather than an argument: a command line ends up in
    // shell history and in the process list, where a secret has no business being.
    let mut token = std::env::var("OVERSEER_TOKEN").ok().filter(|t| !t.is_empty());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = args.next(),
            "--bind" => bind = args.next(),
            "--port" => port = args.next(),
            "--hosts" => hosts = args.next(),
            "--frontend" => frontend_dir = args.next(),
            "--open" => open = true,
            "--accounts" => accounts_file = args.next(),
            "--admin" => admin = args.next(),
            "--examples" => examples_dir = args.next(),
            "--token-file" => {
                if let Some(value) = args.next() {
                    match std::fs::read_to_string(&value) {
                        Ok(t) => token = Some(t.trim().to_string()).filter(|t| !t.is_empty()),
                        Err(e) => {
                            eprintln!("cannot read the token from '{}': {}", value, e);
                            std::process::exit(2);
                        }
                    }
                }
            }
            other => {
                eprintln!("unknown argument '{}'", other);
                eprintln!(
                    "usage: overseer-server [--root DIR] [--frontend DIR] [--bind ADDR] [--port N] [--hosts NAMES] [--token-file PATH] [--accounts PATH] [--admin NAME] [--examples DIR] [--open]"
                );
                std::process::exit(2);
            }
        }
    }

    // A flag wins over the environment, so a script that passes one is not overridden by
    // whatever its host happens to set. `PORT` comes last: it is what a host such as Railway
    // hands every container, and a port asked for by name is the more deliberate of the two.
    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
    fn setting(
        flag: Option<String>,
        what: &'static str,
        names: &[&'static str],
    ) -> Option<(&'static str, String)> {
        match flag {
            Some(value) => Some((what, value)),
            None => from_environment(names, env),
        }
    }
    let root = setting(root, "--root", &["OVERSEER_ROOT"])
        .map_or_else(|| "../examples".to_string(), |(_, v)| v);
    let root = std::path::PathBuf::from(root);
    let frontend_dir = setting(frontend_dir, "--frontend", &["OVERSEER_FRONTEND"])
        .map_or_else(|| "../dist".to_string(), |(_, v)| v);
    let frontend_dir = std::path::PathBuf::from(frontend_dir);
    let bind: std::net::IpAddr = match setting(bind, "--bind", &["OVERSEER_BIND"]) {
        None => std::net::IpAddr::from([127, 0, 0, 1]),
        Some((from, value)) => match value.parse() {
            Ok(a) => a,
            Err(_) => {
                eprintln!("{} takes an address, got '{}'", from, value);
                std::process::exit(2);
            }
        },
    };
    let port: u16 = match setting(port, "--port", &["OVERSEER_PORT", "PORT"]) {
        None => 4747,
        Some((from, value)) => match value.parse() {
            Ok(p) => p,
            Err(_) => {
                eprintln!("{} takes a number, got '{}'", from, value);
                std::process::exit(2);
            }
        },
    };
    let hosts = match setting(hosts, "--hosts", &["OVERSEER_HOSTS"]) {
        None => None,
        Some((from, list)) => match KnownHosts::listed(&list) {
            Ok(hosts) => Some(hosts),
            Err(part) => {
                eprintln!("{} takes names with commas between, such as docs.example, got '{}'", from, part);
                std::process::exit(2);
            }
        },
    };
    if !open {
        open = from_environment(&["OVERSEER_OPEN"], env).is_some_and(|(_, v)| is_switched_on(&v));
    }

    let accounts = match setting(accounts_file, "--accounts", &["OVERSEER_ACCOUNTS"]) {
        None => None,
        // The documents name people by username, and draw their names from the directory.
        Some((from, path)) => match Accounts::open(&path).and_then(|a| a.with_directory(&root)) {
            Ok(accounts) => Some(Arc::new(accounts)),
            Err(e) => {
                eprintln!("cannot use the accounts that {} names: {}", from, e);
                std::process::exit(1);
            }
        },
    };
    let admin = setting(admin, "--admin", &["OVERSEER_ADMIN"]);

    let access = match token {
        Some(t) => Access::with_token(t),
        None => Access::unrestricted(),
    };
    // Accounts keep strangers out as a token does: nobody gets in without signing in.
    if let Some(reason) = refuse_to_start(&bind, &access, open || accounts.is_some()) {
        eprintln!("{}", reason);
        std::process::exit(2);
    }
    // Only open matters when it is what let the server start: with a token, or on loopback, it
    // changes nothing and a warning would only teach people to ignore warnings.
    let serving_open =
        open && !access.is_restricted() && accounts.is_none() && !is_loopback(&bind);

    match (&accounts, admin) {
        (Some(accounts), Some((from, username))) => {
            match accounts.bootstrap(&username, chrono::Utc::now()) {
                Ok(Some(invite)) => println!(
                    "there is no account '{}' yet; to make it, open /join?invite={} within 7 days",
                    username.trim().to_lowercase(),
                    invite
                ),
                Ok(None) => {}
                Err(e) => {
                    eprintln!("{} names no account that can be made: {}", from, e);
                    std::process::exit(2);
                }
            }
        }
        (None, Some((from, _))) => {
            eprintln!("{} needs accounts to be kept: set OVERSEER_ACCOUNTS or --accounts", from);
            std::process::exit(2);
        }
        _ => {}
    }

    let documents = match DocumentRoot::new(&root) {
        // With accounts, each person's documents are in a folder named for them.
        Ok(r) => {
            overseer::environment::set_file(Some(r.settings_file()));
            Arc::new(match accounts.clone() {
                Some(accounts) => r.with_accounts(move |name| accounts.user(name).is_some()),
                None => r,
            })
        }
        Err(e) => {
            eprintln!("cannot serve '{}': {}", root.display(), e);
            std::process::exit(1);
        }
    };
    println!("serving {} documents from {}", documents.list().len(), documents.path().display());

    // Unset is off: nothing is served without a token or sign-in unless this names a folder.
    let examples = match setting(examples_dir, "--examples", &["OVERSEER_EXAMPLES"]) {
        None => None,
        Some((from, dir)) => match DocumentRoot::new(&dir) {
            Ok(r) => {
                println!(
                    "serving {} examples from {} to anyone, at /examples/",
                    r.as_asker(Asker::Visitor, || r.list().len()),
                    r.path().display()
                );
                Some(Arc::new(r))
            }
            Err(e) => {
                eprintln!("cannot serve the examples {} names: {}", from, e);
                std::process::exit(1);
            }
        },
    };

    // Serving the frontend is optional: without a build there is still a usable JSON API.
    let frontend = match frontend_dir.canonicalize() {
        Ok(dir) if dir.join("index.html").exists() => {
            println!("serving the frontend from {}", dir.display());
            // `host/icons` lists what the page's build put beside its icons.
            overseer::environment::set_icons(overseer::environment::icon_names_in(&dir));
            Some(Arc::new(dir))
        }
        _ => {
            println!(
                "no frontend at {} - run `npm run build` to view documents in a browser",
                frontend_dir.display()
            );
            None
        }
    };

    let access = Arc::new(access);
    let state = Service {
        documents: documents.clone(),
        frontend: frontend.clone(),
        access: access.clone(),
        accounts: accounts.clone(),
        sign_in_limit: Arc::new(SignInLimit::default()),
        hashing: Arc::new(tokio::sync::Semaphore::new(hashes_at_once())),
    };

    let mut app = Router::new()
        .route("/documents", get(list))
        // A name may contain directories, so it is matched to the end of the path.
        .route("/doc/{*name}", get(document_or_page))
        // A pasted image travels as base64 inside the JSON, a third larger than the image, and
        // axum refuses bodies over 2 MB by default; this lets one as large as is kept through.
        .route(
            "/api/{cmd}",
            post(command).layer(axum::extract::DefaultBodyLimit::max(API_MOST_BYTES)),
        )
        // The document API: a subtree is named by an address that survives a resolve.
        .route("/v1/node", get(read_at).post(set_at))
        .route("/v1/search", get(search_at))
        .route("/v1/append", post(append_at))
        .route("/v1/remove", post(remove_at))
        .route("/v1/event", post(run_event))
        .route("/v1/undo", post(undo))
        .route("/v1/watch", get(watch))
        .route(
            "/v1/source",
            get(read_source)
                .put(write_source)
                .layer(axum::extract::DefaultBodyLimit::max(overseer::app_api::DOCUMENT_MOST_BYTES as usize)),
        )
        // A body over the cap is refused here, as 413, before it is read whole.
        .route(
            "/v1/file",
            get(read_file)
                .put(keep_file)
                .delete(drop_file)
                .layer(axum::extract::DefaultBodyLimit::max(overseer::app_api::FILE_MOST_BYTES as usize)),
        )
        // The same, for agents, as an MCP server: see `mcp`. Its body carries a document's text,
        // or a file's bytes in base64, inside JSON, so it takes what both routes take and more.
        .route(
            "/mcp",
            post(mcp::serve).get(mcp::no_stream).layer(axum::extract::DefaultBodyLimit::max(
                2 * overseer::app_api::DOCUMENT_MOST_BYTES.max(overseer::app_api::FILE_MOST_BYTES) as usize,
            )),
        )
        .route("/account/me", get(me).post(change_me))
        .route("/account/invite", post(invite))
        .route("/account/sharing", get(sharing_reach).post(start_sharing))
        .route("/account/keys", get(keys).post(make_key))
        .route("/account/keys/{name}", axum::routing::delete(revoke_key))
        .route("/", get(index));
    if examples.is_none() {
        app = app
            .route("/__overseer/bridge.js", get(bridge))
            .route("/__overseer/watch-worker.js", get(watch_worker));
    }
    if let Some(dir) = frontend.as_ref() {
        // With examples these folders are open to anyone, so they are added outside the check below.
        if examples.is_none() {
            for (part, kept) in PAGE_FOLDERS {
                app = app.nest_service(&format!("/{}", part), page_files(&dir.join(part), kept));
            }
        }
        // Everything else is what the build put beside them.
        app = app.fallback_service(page_files(dir, ASKED_FOR_EVERY_TIME));
    }
    // `layer` rather than `route_layer`: the latter covers routes but not the fallback, which
    // would have left the frontend's own files reachable without a token. A stranger who finds
    // the port should not be handed the application, never mind what it can read.
    let app = app.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        require_access,
    ));
    // Outside the access check, so a refused request gives its memory back too.
    let app = app.layer(axum::middleware::from_fn(give_back_memory));
    // Presenting the token is how a browser gets in, so this sits outside that check.
    //
    // And everything compressed on the way out, for whoever asks - a browser always does, and so
    // does the bot's client. An answer is the same few parameter names over and over: opening the
    // food tracker is 4.9 MB of JSON and 239 KB gzipped, which on a phone is the difference
    // between seconds of transfer and none worth mentioning. The default level: the fastest one
    // saves the server about 20 ms on the largest answer and sends 300 KB more for it.
    let app = Router::new()
        .route("/auth", get(sign_in))
        // The ways in for people, which have to be reachable before anyone has signed in.
        .route("/signin", get(sign_in_page).post(sign_in_with_password))
        .route("/signout", get(sign_out).post(sign_out))
        .route("/join", get(join_page).post(join_with_invite))
        .merge(app);
    // The examples, for anyone at all: outside the access check, and a root of their own, so no
    // name asked for there can reach anyone's documents - a person's own folder called
    // `examples` is still theirs, at /doc/examples/. Only what the page reads with is here;
    // nothing that writes but a press, which a visitor's asker refuses unless it moves only what
    // the document keeps for whoever is looking.
    //
    // The page has to load for someone with no token, so its own files and the bridge are
    // served to anyone too. They are the open-source build, and once the examples are public
    // there is nothing in them a stranger could learn from; the list of documents, /doc/ and
    // everything that reads or writes them stay behind the check.
    let app = match examples {
        None => app,
        Some(examples) => {
            let visiting = Service {
                documents: examples,
                frontend: frontend.clone(),
                access: access.clone(),
                accounts: None,
                sign_in_limit: state.sign_in_limit.clone(),
                hashing: state.hashing.clone(),
            };
            let examples_app = Router::new()
                .route(
                    "/api/{cmd}",
                    post(command).layer(axum::extract::DefaultBodyLimit::max(API_MOST_BYTES)),
                )
                .route("/v1/node", get(read_at))
                .route("/v1/search", get(search_at))
                .route("/v1/watch", get(watch))
                .route("/v1/source", get(read_source))
                .route("/v1/file", get(read_file))
                .route("/{*name}", get(example_or_page))
                .layer(axum::middleware::from_fn(as_visitor))
                .with_state(visiting);
            let mut app = app
                .nest("/examples", examples_app)
                .route("/__overseer/bridge.js", get(bridge))
                .route("/__overseer/watch-worker.js", get(watch_worker));
            if let Some(dir) = frontend.as_ref() {
                for (part, kept) in PAGE_FOLDERS {
                    app = app.nest_service(&format!("/{}", part), page_files(&dir.join(part), kept));
                }
            }
            app
        }
    };
    // With a token or accounts another site's page gets nowhere: the browser sends it none of this
    // server's cookies. Beyond loopback the names a network has for this machine are not known
    // here, so they are asked about only once they have been given.
    let asks_nobody = !access.is_restricted() && accounts.is_none();
    let known_hosts = if asks_nobody && (is_loopback(&bind) || hosts.is_some()) {
        Some(Arc::new(hosts.unwrap_or_default()))
    } else {
        None
    };
    let app = app.with_state(state);
    // Outside everything else, since the ways in, the examples and the page's own files are
    // outside the access check.
    let app = match known_hosts {
        Some(hosts) => app.layer(axum::middleware::from_fn_with_state(hosts, require_known_host)),
        None => app,
    };
    let app = app
        .layer(tower_http::compression::CompressionLayer::new())
        // Where a request comes from, for the wrong passwords counted by it.
        .into_make_service_with_connect_info::<SocketAddr>();

    let addr = SocketAddr::new(bind, port);
    if let Some(accounts) = accounts.as_ref() {
        println!(
            "people sign in at /signin, with the accounts kept in {}",
            accounts.path().display()
        );
    }
    if access.is_restricted() {
        println!("a token is required; a browser can present it once at /auth?token=...");
    } else if accounts.is_some() {
        println!("no token set, so only people signed in may read these documents");
    } else if serving_open {
        println!(
            "warning: serving open with no token - anyone who can reach {} may read and change these documents",
            addr
        );
    } else {
        println!("no token set, so anything on this machine may read these documents");
    }
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on {}: {}", addr, e);
            std::process::exit(1);
        }
    };
    println!("listening on http://{}", addr);
    report_memory_regularly();
    let_go_when_idle();
    if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(asked_to_stop()).await {
        eprintln!("server stopped: {}", e);
        std::process::exit(1);
    }
    tokio::task::spawn_blocking(finish_writing).await.ok();
}

/// How long the requests under way have to finish once the server is asked to stop. A watch never
/// finishes on its own, and Docker kills what is still running after ten seconds.
const STOPPING_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// Resolves on Ctrl-C or SIGTERM. Run as a container's first process the server is given no
/// default for SIGTERM, so without this `docker stop` kills it and the connections browsers keep
/// open are never closed, leaving their tabs waiting on them after a restart.
async fn asked_to_stop() {
    #[cfg(unix)]
    {
        let mut terminate = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(e) => {
                eprintln!("cannot listen for SIGTERM: {}", e);
                let _ = tokio::signal::ctrl_c().await;
                return stopping();
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    stopping();
}

fn stopping() {
    println!("stopping: closing connections, {} s for the requests under way", STOPPING_GRACE.as_secs());
    // Begun now rather than once the connections are closed: with a page open they never are, and
    // the grace below is all the time there is.
    overseer::document_cache::keep_for_the_next_start();
    std::thread::spawn(|| {
        std::thread::sleep(STOPPING_GRACE);
        println!("stopped with requests still under way");
        if !overseer::document_disk::settled_within(std::time::Duration::ZERO) {
            println!("stopped with documents still being written to the disk cache");
        }
        std::process::exit(0);
    });
}

/// Wait, within the same grace, for the documents being written to disk: those the cache let go of,
/// and those it held when the server was asked to stop - see `stopping`. One not written by then
/// is worked out again after the next start.
fn finish_writing() {
    if !overseer::document_disk::settled_within(STOPPING_GRACE) {
        println!("stopped with documents still being written to the disk cache");
    }
}
