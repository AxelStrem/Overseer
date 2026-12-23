//! The page's scripts and styles are named after their content, so a browser may keep them for
//! good; its icons it keeps for a day; the index it asks for every time, or a new release would
//! reach nobody. What the build compressed ahead is sent as it is to whoever takes it. None of
//! it opens the access check.
//!
//!   cargo test --features server --test it the_pages_own_files_say_how_long_to_keep_them::

use crate::common::shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

const TOKEN: &str = "the-service-token-of-this-test";
const BEARER: &str = "Authorization: Bearer the-service-token-of-this-test";
const FOR_GOOD: &str = "private, max-age=31536000, immutable";
const FOR_A_DAY: &str = "private, max-age=86400, stale-while-revalidate=2592000";

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(port: u16, name: &str, with_examples: bool) -> Server {
    let dir = std::env::temp_dir().join(format!("overseer-page-files-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let write = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("documents/tasks.os", "string mine = \"my own tasks\"\n");
    write("examples/tasks.os", "string shown = \"an example\"\n");
    write("frontend/index.html", "<html><head></head><body></body></html>");
    // The copies say which they are, so an answer shows which of the three was sent.
    write("frontend/assets/page-1a2b.js", "the plain copy");
    write("frontend/assets/page-1a2b.js.br", "the brotli copy");
    write("frontend/assets/page-1a2b.js.gz", "the gzip copy");
    write("frontend/icons/eye.svg", &format!("<svg>{}</svg>", " ".repeat(200)));
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let mut command = Command::new(env!("CARGO_BIN_EXE_overseer-server"));
    command
        .args(["--root", &at("documents"), "--frontend", &at("frontend"), "--port", &port.to_string()])
        .env("OVERSEER_TOKEN", TOKEN)
        .env_remove("OVERSEER_EXAMPLES")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if with_examples {
        command.args(["--examples", &at("examples")]);
    }
    let mut child = command.spawn().expect("the server should start");
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while out.read_line(&mut line).unwrap_or(0) > 0 {
        if line.starts_with("listening on") {
            break;
        }
        line.clear();
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut out, &mut std::io::sink());
    });
    Server { child, port }
}

struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Answer {
    /// Every value the header was sent with, in order.
    fn header(&self, name: &str) -> Vec<&str> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
            .collect()
    }
}

fn get(server: &Server, path: &str, headers: &[&str]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
    let mut request = format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n", path);
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).expect("write");
    let mut whole = Vec::new();
    stream.read_to_end(&mut whole).expect("read");
    let whole = String::from_utf8_lossy(&whole).into_owned();
    let (head, body) = whole.split_once("\r\n\r\n").unwrap_or((&whole, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    Answer { status, head: head.to_string(), body: body.to_string() }
}

/// What holds of the page's files however they are reached.
fn files_say_how_long(server: &Server, who: &[&str]) {
    let with = |more: &'static str| who.iter().copied().chain([more]).collect::<Vec<_>>();

    let plain = get(server, "/assets/page-1a2b.js", who);
    assert_eq!((plain.status, plain.body.as_str()), (200, "the plain copy"));
    assert_eq!(plain.header("cache-control"), [FOR_GOOD]);
    for (accepts, encoding, body) in [
        ("Accept-Encoding: gzip, deflate, br", "br", "the brotli copy"),
        ("Accept-Encoding: gzip", "gzip", "the gzip copy"),
    ] {
        let packed = get(server, "/assets/page-1a2b.js", &with(accepts));
        assert_eq!(packed.body, body);
        assert_eq!(packed.header("content-encoding"), [encoding]);
        assert_eq!(packed.header("vary"), ["accept-encoding"], "{}", packed.head);
        assert_eq!(packed.header("content-type"), ["text/javascript"]);
        assert_eq!(packed.header("cache-control"), [FOR_GOOD]);
    }

    let icon = get(server, "/icons/eye.svg", &with("Accept-Encoding: gzip, br"));
    assert_eq!(icon.status, 200);
    assert_eq!(icon.header("cache-control"), [FOR_A_DAY]);
    assert_eq!(icon.header("content-encoding"), ["gzip"], "compressed as it goes");
    assert_eq!(icon.header("vary"), ["accept-encoding"], "{}", icon.head);

    let since = format!("If-Modified-Since: {}", icon.header("last-modified")[0]);
    let mut asking_again = who.to_vec();
    asking_again.push(&since);
    let unchanged = get(server, "/icons/eye.svg", &asking_again);
    assert_eq!(unchanged.status, 304);
    assert_eq!(unchanged.header("cache-control"), [FOR_A_DAY]);

    for missing in ["/assets/page-old.js", "/icons/none.svg"] {
        let missing = get(server, missing, who);
        assert_eq!(missing.status, 404);
        assert!(missing.header("cache-control").is_empty(), "{}", missing.head);
    }
    assert_eq!(get(server, "/__overseer/bridge.js", who).header("cache-control"), ["no-store"]);
}

#[test]
fn each_kind_of_file_says_how_long_it_may_be_kept() {
    let _shared = shared();
    let server = start(47931, "kinds", false);
    files_say_how_long(&server, &[BEARER]);
    for index in ["/", "/index.html"] {
        let index = get(&server, index, &[BEARER]);
        assert_eq!(index.status, 200);
        assert_eq!(index.header("cache-control"), ["no-cache"]);
    }
    let document = get(&server, "/doc/tasks.os", &[BEARER, "Accept: text/html"]);
    assert_eq!(document.header("cache-control"), ["no-cache"]);
}

#[test]
fn the_files_stay_behind_the_token() {
    let _shared = shared();
    let server = start(47932, "token", false);
    for path in ["/assets/page-1a2b.js", "/icons/eye.svg", "/index.html"] {
        let refused = get(&server, path, &[]);
        assert_eq!(refused.status, 401, "{}", path);
        assert!(refused.header("cache-control").is_empty(), "{}", refused.head);
    }
}

#[test]
fn the_files_say_the_same_to_anyone_once_examples_are_public() {
    let _shared = shared();
    let server = start(47933, "examples", true);
    files_say_how_long(&server, &[]);
    assert_eq!(get(&server, "/index.html", &[]).status, 401);
}
