//! Several documents are watched through one stream, so a browser's tabs can share a connection:
//! over plain HTTP a browser opens at most six to a server, and every open stream holds one.
//! Each event names its document, a document that cannot be watched is said so without ending
//! the stream, and one document named alone is watched as before.
//!
//!   cargo test --features server --test it several_documents_are_watched_in_one_stream::

use crate::common::shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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

const DOCUMENT: &str = "tab t (mutable=true) {\n    int n = 1\n}\n";

fn start(port: u16) -> Server {
    let root = std::env::temp_dir().join(format!("overseer-watch-several-{}-{}", std::process::id(), port)).join("documents");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.os"), DOCUMENT).unwrap();
    std::fs::write(root.join("b.os"), DOCUMENT).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_overseer-server"))
        .args(["--root", root.to_string_lossy().as_ref(), "--port", &port.to_string()])
        .env_remove("OVERSEER_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server should start");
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

/// A watch, open, and what it has said so far.
struct Watching {
    stream: TcpStream,
    said: String,
}

impl Watching {
    fn open(port: u16, query: &str) -> Watching {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let request =
            format!("GET /v1/watch?{} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n", query);
        stream.write_all(request.as_bytes()).unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        Watching { stream, said: String::new() }
    }

    /// Reads until `wanted` has been said, or gives up after a few seconds.
    fn until(&mut self, wanted: &str) -> &str {
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut buffer = [0u8; 4096];
        while !self.said.contains(wanted) && Instant::now() < deadline {
            if let Ok(n) = self.stream.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                self.said.push_str(&String::from_utf8_lossy(&buffer[..n]));
            }
        }
        &self.said
    }
}

fn set_n(port: u16, document: &str, n: i64) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let body = format!(r#"{{"value":{{"Integer":{}}}}}"#, n);
    let request = format!(
        "POST /v1/node?document={}&address=t/n HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        document,
        body.len(),
        body
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{}", answer);
}

fn version_of(text: &str) -> String {
    overseer::app_api::version_of(text)
}

#[test]
fn one_stream_names_each_document_it_tells_of() {
    let _shared = shared();
    let server = start(4911);
    let mut watching = Watching::open(server.port, "documents=a.os&documents=missing.os&documents=b.os");
    let first = version_of(DOCUMENT);
    let said = watching.until(r#""document":"b.os""#).to_string();
    assert!(said.starts_with("HTTP/1.1 200"), "{}", said);
    assert!(said.contains("event: refused"), "a document that is not there was not said so: {}", said);
    assert!(said.contains(r#""document":"missing.os""#), "{}", said);
    for name in ["a.os", "b.os"] {
        let heard = format!(r#""document":"{}","read_from":"","version":"{}""#, name, first);
        assert!(said.contains(&heard), "no first version of {}: {}", name, said);
    }

    set_n(server.port, "b.os", 7);
    let now = version_of(&DOCUMENT.replace("int n = 1", "int n = 7"));
    let heard = format!(r#""document":"b.os","read_from":"","version":"{}""#, now);
    let said = watching.until(&heard).to_string();
    assert!(said.contains(&heard), "the write to b.os was not told: {}", said);
    assert!(!said.contains("event: changed"), "a stream of several said an untagged event: {}", said);
}

#[test]
fn one_document_named_alone_is_watched_as_before() {
    let _shared = shared();
    let server = start(4912);
    let mut watching = Watching::open(server.port, "document=a.os");
    let first = format!("event: changed\ndata: {}", version_of(DOCUMENT));
    let said = watching.until(&first).to_string();
    assert!(said.contains(&first), "{}", said);
    assert!(!said.contains("event: heard"), "{}", said);
}

#[test]
fn a_watch_names_one_document_or_several() {
    let _shared = shared();
    let server = start(4913);
    let mut neither = Watching::open(server.port, "");
    assert!(neither.until("\r\n\r\n").starts_with("HTTP/1.1 400"), "{}", neither.said);
    let mut both = Watching::open(server.port, "document=a.os&documents=b.os");
    assert!(both.until("\r\n\r\n").starts_with("HTTP/1.1 400"), "{}", both.said);
    let many: Vec<String> = (0..65).map(|i| format!("documents=d{}.os", i)).collect();
    let mut too_many = Watching::open(server.port, &many.join("&"));
    assert!(too_many.until("\r\n\r\n").starts_with("HTTP/1.1 400"), "{}", too_many.said);
}
