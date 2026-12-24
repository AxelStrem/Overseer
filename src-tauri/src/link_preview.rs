//! What a link to a page is drawn as, with `view="preview"`: the page's picture and its title.
//!
//! The server reads the page, not the reader's browser: a site refuses a page's cross-origin
//! reads, and the site should not learn who is reading the document. Only the picture's address
//! is kept, and the reader's browser loads it as it loads any picture from an `http(s)` address,
//! without a referrer.
//!
//! Reading any address someone writes into a document lets whoever writes one point the server
//! at what only it can reach - the network it sits in, the machine itself. So only `http` and
//! `https` are read, every address a name resolves to must be a public one, the connection goes
//! to the address that was checked, and every redirect is checked again. Proxies named in the
//! environment are not used: a proxy would look the name up itself, past the check.
//!
//! What was read is kept by address, in memory and in a file in the disk cache's folder - never
//! beside the documents, which are synced by commits - so a list of three hundred cards does not
//! read three hundred pages each time it is opened.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// What is read of a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    /// The address asked about, as asked.
    pub url: String,
    /// The page's title, or nothing when it names none.
    pub title: Option<String>,
    /// The address of its picture, `http(s)` only, or nothing when it names none.
    pub image: Option<String>,
}

/// How long what was read is kept before the page is read again.
const KEPT_DAYS: i64 = 30;
/// How long a page that could not be read is left before it is tried again.
const FAILURE_KEPT_HOURS: i64 = 24;
/// How much of a page is read: its `<head>` is all that is wanted, and comes first.
const MOST_BYTES: usize = 1024 * 1024;
const MOST_REDIRECTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(5);
/// How many pages are read at once, however many cards a list asks for.
const AT_ONCE: usize = 4;
/// How many addresses are kept; past it, those read longest ago go.
const MOST_KEPT: usize = 5000;
const LONGEST_TITLE: usize = 300;
const LONGEST_ADDRESS: usize = 2048;
/// Named for what it is, and "like TwitterBot" as Telegram's reader says it is: sites that turn
/// away readers they do not know - IMDb answers them with a challenge - let a link preview's in.
const USER_AGENT: &str = "OverseerLinkPreview/1.0 (like TwitterBot)";

/// Whether this server reads pages at all: `OVERSEER_LINK_PREVIEWS=off` turns it off, and every
/// preview is drawn as its plain link.
pub fn enabled() -> bool {
    !matches!(
        std::env::var("OVERSEER_LINK_PREVIEWS").map(|v| v.trim().to_ascii_lowercase()),
        Ok(v) if v == "off" || v == "false" || v == "0" || v == "no"
    )
}

/// The preview of a page, read once and then kept - or nothing, for a page that cannot be read,
/// or when reading pages is turned off.
pub async fn preview(url: &str) -> Option<Preview> {
    if !enabled() {
        return None;
    }
    static PREVIEWS: OnceLock<Previews> = OnceLock::new();
    PREVIEWS
        .get_or_init(|| Previews::new(Options { file: kept_file(), allow_loopback: false }))
        .preview(url)
        .await
}

fn kept_file() -> Option<PathBuf> {
    let (folder, _) = crate::document_disk::setting()?;
    Some(folder.join("link-previews").join("previews.json"))
}

/// How a `Previews` reads and keeps.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The file what was read is kept in, or nothing to keep it in memory only.
    pub file: Option<PathBuf>,
    /// Lets loopback addresses through, for tests that serve a page from this machine. Never set
    /// by the apps.
    pub allow_loopback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// When it was read, in seconds since 1970.
    at: i64,
    preview: Option<Preview>,
}

/// Pages read and kept, and the client reading them.
pub struct Previews {
    options: Options,
    client: Option<reqwest::Client>,
    kept: parking_lot::Mutex<HashMap<String, Kept>>,
    /// One lock an address, so the same page asked for by two cards at once is read once.
    reading: parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    at_once: tokio::sync::Semaphore,
}

impl Previews {
    pub fn new(options: Options) -> Self {
        let kept = options.file.as_deref().map(read_kept).unwrap_or_default();
        let client = client(options.allow_loopback);
        Previews {
            options,
            client,
            kept: parking_lot::Mutex::new(kept),
            reading: parking_lot::Mutex::new(HashMap::new()),
            at_once: tokio::sync::Semaphore::new(AT_ONCE),
        }
    }

    pub async fn preview(&self, url: &str) -> Option<Preview> {
        let url = url.trim();
        if url.len() > LONGEST_ADDRESS || allowed(url, self.options.allow_loopback).is_none() {
            return None;
        }
        if let Some(kept) = self.fresh(url) {
            return kept;
        }
        let lock = self.reading.lock().entry(url.to_string()).or_default().clone();
        let _done = DoneReading { reading: &self.reading, url };
        let _reading = lock.lock().await;
        // Another card may have read it while this one waited.
        if let Some(kept) = self.fresh(url) {
            return kept;
        }
        let read = {
            let _turn = self.at_once.acquire().await.ok()?;
            match &self.client {
                Some(client) => read(client, url, self.options.allow_loopback).await,
                None => None,
            }
        };
        self.keep(url, read.clone());
        read
    }

    /// What is kept of an address and not yet stale, as `Some(kept)`.
    fn fresh(&self, url: &str) -> Option<Option<Preview>> {
        let kept = self.kept.lock();
        let it = kept.get(url)?;
        let age = now() - it.at;
        let keep_for = if it.preview.is_some() { KEPT_DAYS * 86_400 } else { FAILURE_KEPT_HOURS * 3600 };
        (age >= 0 && age < keep_for).then(|| it.preview.clone())
    }

    fn keep(&self, url: &str, preview: Option<Preview>) {
        let snapshot = {
            let mut kept = self.kept.lock();
            kept.insert(url.to_string(), Kept { at: now(), preview });
            if kept.len() > MOST_KEPT {
                let mut ages: Vec<(i64, String)> = kept.iter().map(|(k, v)| (v.at, k.clone())).collect();
                ages.sort();
                for (_, old) in ages.into_iter().take(kept.len() - MOST_KEPT) {
                    kept.remove(&old);
                }
            }
            self.options.file.as_ref().map(|_| kept.clone())
        };
        if let (Some(file), Some(kept)) = (&self.options.file, snapshot) {
            write_kept(file, &kept);
        }
    }
}

/// Lets go of an address's lock once nobody else is reading it or waiting to - also when whoever
/// asked hung up before the page was read.
struct DoneReading<'a> {
    reading: &'a parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    url: &'a str,
}

impl Drop for DoneReading<'_> {
    fn drop(&mut self) {
        let mut reading = self.reading.lock();
        // The map's own, and this one's, which is dropped after it.
        if reading.get(self.url).is_some_and(|lock| Arc::strong_count(lock) <= 2) {
            reading.remove(self.url);
        }
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn read_kept(file: &std::path::Path) -> HashMap<String, Kept> {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Written beside and moved into place, so a reader never finds half a file.
fn write_kept(file: &std::path::Path, kept: &HashMap<String, Kept>) {
    let Some(folder) = file.parent() else { return };
    if std::fs::create_dir_all(folder).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_vec(kept) else { return };
    let part = file.with_extension(format!("json.{}.part", std::process::id()));
    if std::fs::write(&part, text).is_ok() && std::fs::rename(&part, file).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// The address, if it is one this reads: `http` or `https`, and a host that is a name or a
/// public address.
fn allowed(url: &str, allow_loopback: bool) -> Option<reqwest::Url> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    match parsed.host()? {
        url::Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            // Named so on every machine, and no public site is.
            if !allow_loopback && (name == "localhost" || name.ends_with(".localhost")) {
                return None;
            }
        }
        url::Host::Ipv4(address) => reachable(IpAddr::V4(address), allow_loopback).then_some(())?,
        url::Host::Ipv6(address) => reachable(IpAddr::V6(address), allow_loopback).then_some(())?,
    }
    Some(parsed)
}

/// Whether an address is one anyone on the internet could reach: not this machine, not a private
/// or link-local network, not one set aside.
pub fn public(address: IpAddr) -> bool {
    reachable(address, false)
}

fn reachable(address: IpAddr, allow_loopback: bool) -> bool {
    match address {
        IpAddr::V4(v4) => public_v4(v4) || (allow_loopback && v4.is_loopback()),
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_v4(v6) {
                return reachable(IpAddr::V4(v4), allow_loopback);
            }
            public_v6(v6) || (allow_loopback && v6.is_loopback())
        }
    }
}

fn public_v4(a: Ipv4Addr) -> bool {
    let [o0, o1, o2, _] = a.octets();
    !(o0 == 0                                   // this network
        || a.is_loopback()                      // 127/8
        || a.is_private()                       // 10/8, 172.16/12, 192.168/16
        || a.is_link_local()                    // 169.254/16
        || (o0 == 100 && (o1 & 0xc0) == 64)     // 100.64/10, carrier-grade NAT
        || (o0 == 192 && o1 == 0 && o2 == 0)    // 192.0.0/24, protocol assignments
        || (o0 == 192 && o1 == 0 && o2 == 2)    // documentation
        || (o0 == 198 && (o1 & 0xfe) == 18)     // 198.18/15, benchmarking
        || (o0 == 198 && o1 == 51 && o2 == 100) // documentation
        || (o0 == 203 && o1 == 0 && o2 == 113)  // documentation
        || o0 >= 224)                           // multicast, reserved, broadcast
}

fn public_v6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    !(a.is_unspecified()
        || a.is_loopback()
        || a.is_multicast()                     // ff00::/8
        || (s[0] & 0xfe00) == 0xfc00            // fc00::/7, unique local
        || (s[0] & 0xffc0) == 0xfe80            // fe80::/10, link-local
        || (s[0] & 0xffc0) == 0xfec0            // fec0::/10, the old site-local
        || (s[0] == 0x2001 && s[1] < 0x0200)    // 2001::/23, Teredo among it, which wraps IPv4
        || (s[0] == 0x2001 && s[1] == 0x0db8)   // documentation
        || s[0] == 0x2002                       // 2002::/16, 6to4, which wraps an IPv4 address
        || (s[0] == 0x64 && s[1] == 0xff9b)     // NAT64 within one network - see `embedded_v4`
        || s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0 // discard-only
        || s[0] == 0)                           // ::/16 - the v4-compatible and the reserved
}

/// The IPv4 address an IPv6 one stands for: mapped (`::ffff:a.b.c.d`), or translated by NAT64
/// (`64:ff9b::a.b.c.d`) - which reach the IPv4 network as that address would.
fn embedded_v4(a: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = a.segments();
    let v4 = || Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
    if s[..5] == [0, 0, 0, 0, 0] && s[5] == 0xffff {
        return Some(v4());
    }
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        return Some(v4());
    }
    None
}

/// Looks a name up, and answers only its public addresses - so the connection goes to one that
/// was checked, and a name that has none cannot be reached at all.
struct PublicOnly {
    allow_loopback: bool,
}

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allow_loopback = self.allow_loopback;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|address| reachable(address.ip(), allow_loopback))
                .collect();
            if found.is_empty() {
                return Err("the name has no public address".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn client(allow_loopback: bool) -> Option<reqwest::Client> {
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MOST_REDIRECTS {
            attempt.error("too many redirects")
        } else if allowed(attempt.url().as_str(), allow_loopback).is_none() {
            attempt.error("a redirect to an address that is not read")
        } else {
            attempt.follow()
        }
    });
    // Left to itself reqwest asks the system for its certificates, and a container may have none.
    let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .filter_map(|root| reqwest::Certificate::from_der(root).ok());
    reqwest::Client::builder()
        .tls_certs_only(roots)
        .no_proxy()
        .redirect(policy)
        .dns_resolver(Arc::new(PublicOnly { allow_loopback }))
        .timeout(TIMEOUT)
        .connect_timeout(TIMEOUT)
        .user_agent(USER_AGENT)
        .referer(false)
        .build()
        .ok()
}

async fn read(client: &reqwest::Client, url: &str, allow_loopback: bool) -> Option<Preview> {
    let address = allowed(url, allow_loopback)?;
    let mut response = client
        .get(address)
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            let v = v.to_ascii_lowercase();
            v.starts_with("text/html") || v.starts_with("application/xhtml+xml")
        })
        // A page that says nothing of what it is may still be one.
        .unwrap_or(true);
    if !html {
        return None;
    }
    let landed = response.url().clone();
    let mut body: Vec<u8> = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        let from = body.len().saturating_sub(6);
        body.extend_from_slice(&chunk);
        if body.len() >= MOST_BYTES {
            body.truncate(MOST_BYTES);
            break;
        }
        // All that is wanted is in the head; the rest of the page need not come.
        if body[from..].windows(7).any(|w| w.eq_ignore_ascii_case(b"</head>")) {
            break;
        }
    }
    let text = String::from_utf8_lossy(&body);
    let (title, image) = read_page(&text, &landed);
    if title.is_none() && image.is_none() {
        return None;
    }
    Some(Preview { url: url.to_string(), title, image })
}

/// A page's title and the address of its picture, from its `og:` tags, else its `twitter:` ones,
/// else its `<title>`. A picture's address is made whole against the page's own, and kept only if
/// it is `http(s)`.
pub fn read_page(html: &str, page: &reqwest::Url) -> (Option<String>, Option<String>) {
    static META: OnceLock<regex::Regex> = OnceLock::new();
    static ATTRIBUTE: OnceLock<regex::Regex> = OnceLock::new();
    static TITLE: OnceLock<regex::Regex> = OnceLock::new();
    let meta = META.get_or_init(|| regex::Regex::new(r"(?is)<meta\b([^>]*)>").unwrap());
    let attribute = ATTRIBUTE.get_or_init(|| {
        regex::Regex::new(r#"(?is)([a-z_:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap()
    });
    let title_tag = TITLE.get_or_init(|| regex::Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").unwrap());

    let mut tags: HashMap<String, String> = HashMap::new();
    for found in meta.captures_iter(html) {
        let mut key = None;
        let mut content = None;
        for pair in attribute.captures_iter(&found[1]) {
            let name = pair[1].to_ascii_lowercase();
            let value = pair.get(2).or(pair.get(3)).or(pair.get(4)).map(|m| m.as_str()).unwrap_or("");
            match name.as_str() {
                "property" | "name" => key = Some(value.trim().to_ascii_lowercase()),
                "content" => content = Some(value.to_string()),
                _ => {}
            }
        }
        if let (Some(key), Some(content)) = (key, content) {
            // The first of each, as a page that names two means the first.
            tags.entry(key).or_insert(content);
        }
    }
    let first = |keys: &[&str]| {
        keys.iter()
            .filter_map(|k| tags.get(*k))
            .map(|v| decode(v))
            .find(|v| !v.trim().is_empty())
    };
    let title = first(&["og:title", "twitter:title"])
        .or_else(|| title_tag.captures(html).map(|c| decode(&c[1])))
        .map(|t| tidy(&t))
        .filter(|t| !t.is_empty());
    let image = first(&["og:image", "og:image:secure_url", "og:image:url", "twitter:image", "twitter:image:src"])
        .and_then(|v| page.join(v.trim()).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .map(|u| u.to_string())
        .filter(|u| u.len() <= LONGEST_ADDRESS);
    (title, image)
}

/// Whitespace run together, and a title cut short where it is too long to draw.
fn tidy(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= LONGEST_TITLE {
        return joined;
    }
    let mut cut: String = joined.chars().take(LONGEST_TITLE - 1).collect();
    cut.push('…');
    cut
}

/// HTML's character references, as a page's attributes and title hold them.
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|i| i + 1);
        let named = match end {
            Some(end) if rest.as_bytes()[end] == b';' && end <= 12 => {
                let name = &rest[1..end];
                let character = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if name.starts_with("#x") || name.starts_with("#X") => {
                        u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                character.map(|c| (c, end + 1))
            }
            _ => None,
        };
        match named {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
