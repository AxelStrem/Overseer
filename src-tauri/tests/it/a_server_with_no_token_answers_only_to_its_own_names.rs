//! A server that asks nobody who they are answers only to the names it is known by.
//!
//! A web page can make its own name point at this machine (DNS rebinding), and the browser then
//! takes the server for that page's own site. The name is still in `Host`, which a page cannot
//! change, so that is where such a request is told apart. These are real requests, since the check
//! has to stand in front of everything the server serves, not only its documents.

use crate::common::shared;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

const DOCUMENT: &str = "tab t (label=\"T\", mutable=true) {\n    int n = 1\n}\n";

struct Server {
    child: Child,
    port: u16,
    root: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A server on a folder of its own holding `d.os`, with these variables and no others that decide
/// who may ask.
fn start(port: u16, settings: &[(&str, &str)]) -> Server {
    let root = std::env::temp_dir().join(format!("overseer_names_{}_{}", std::process::id(), port));
    std::fs::create_dir_all(&root).expect("a folder for the documents");
    std::fs::write(root.join("d.os"), DOCUMENT).expect("a document");
    let mut command = Command::new(env!("CARGO_BIN_EXE_overseer-server"));
    command.args(["--root", root.to_string_lossy().as_ref(), "--port", &port.to_string()]);
    for name in [
        "OVERSEER_TOKEN",
        "OVERSEER_ACCOUNTS",
        "OVERSEER_ADMIN",
        "OVERSEER_BIND",
        "OVERSEER_OPEN",
        "OVERSEER_HOSTS",
    ] {
        command.env_remove(name);
    }
    let child = command
        .envs(settings.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server should start");
    let server = Server { child, port, root };
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return server;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the server never began listening on {}", port);
}

/// The whole answer, status line and all, to a request that gives exactly these headers.
fn ask(server: &Server, method: &str, path: &str, headers: &[&str], body: &str) -> String {
    let mut request = format!("{} {} HTTP/1.1\r\nConnection: close\r\n", method, path);
    for header in headers {
        request.push_str(&format!("{}\r\n", header));
    }
    if !body.is_empty() {
        request.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    request.push_str(body);
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
    stream.write_all(request.as_bytes()).expect("write");
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    String::from_utf8_lossy(&answer).into_owned()
}

fn status(answer: &str) -> u16 {
    answer
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status in '{}'", answer))
}

const WRITE: &str = "/v1/node?document=d.os&address=t/n";
const TWO: &str = r#"{"value": {"Integer": 2}}"#;
const READ: &str = "/v1/source?document=d.os";

#[test]
fn another_name_is_refused_on_everything() {
    let _shared = shared();
    let server = start(4961, &[]);
    let evil = "Host: evil.example:4961";
    let read = ask(&server, "GET", READ, &[evil], "");
    assert_eq!(status(&read), 403, "a document was given to another name: {}", read);
    assert!(read.contains("OVERSEER_HOSTS"), "the refusal does not name the setting: {}", read);
    for path in ["/", "/documents", "/doc/d.os", "/assets/none.js", "/signin", "/auth?token=x"] {
        assert_eq!(status(&ask(&server, "GET", path, &[evil], "")), 403, "'{}' was served", path);
    }

    assert_eq!(status(&ask(&server, "POST", WRITE, &[evil], TWO)), 403);
    assert_eq!(std::fs::read_to_string(server.root.join("d.os")).unwrap(), DOCUMENT);

    // Its page and this server look like one site to `/mcp`, which compares the two.
    let list = r#"{"jsonrpc": "2.0", "id": 1, "method": "tools/list"}"#;
    let origin = "Origin: http://evil.example:4961";
    assert_eq!(status(&ask(&server, "POST", "/mcp", &[evil, origin], list)), 403);
}

#[test]
fn this_machines_own_names_are_answered() {
    let _shared = shared();
    let server = start(4962, &[]);
    for host in ["localhost:4962", "127.0.0.1:4962", "[::1]:4962", "docs.localhost"] {
        let answer = ask(&server, "GET", READ, &[&format!("Host: {}", host)], "");
        assert_eq!(status(&answer), 200, "'{}' was refused: {}", host, answer);
    }
    let own = ["Host: localhost:4962"];
    let answer = ask(&server, "POST", WRITE, &own, TWO);
    assert_eq!(status(&answer), 200, "a write was refused: {}", answer);
}

#[test]
fn a_forwarded_name_does_not_stand_in_for_the_real_one() {
    let _shared = shared();
    let server = start(4963, &[]);
    // The page that made its name point here may send any header but `Host`.
    let headers = ["Host: evil.example", "X-Forwarded-Host: localhost", "Forwarded: host=localhost"];
    assert_eq!(status(&ask(&server, "GET", READ, &headers, "")), 403);
}

#[test]
fn a_name_it_was_told_of_is_answered() {
    let _shared = shared();
    let server = start(4964, &[("OVERSEER_HOSTS", "docs.example, tower")]);
    for (host, expected) in
        [("docs.example", 200), ("tower:4964", 200), ("localhost", 200), ("evil.example", 403)]
    {
        let answer = ask(&server, "GET", READ, &[&format!("Host: {}", host)], "");
        assert_eq!(status(&answer), expected, "'{}': {}", host, answer);
    }
}

#[test]
fn with_a_token_any_name_will_do() {
    let _shared = shared();
    let server = start(4965, &[("OVERSEER_TOKEN", "a-secret"), ("OVERSEER_HOSTS", "docs.example")]);
    let headers = ["Host: elsewhere.example", "Authorization: Bearer a-secret"];
    assert_eq!(status(&ask(&server, "GET", READ, &headers, "")), 200);
}

#[test]
fn an_open_server_checks_names_once_it_is_told_them() {
    let _shared = shared();
    let open = [("OVERSEER_BIND", "0.0.0.0"), ("OVERSEER_OPEN", "1")];
    let untold = start(4966, &open);
    assert_eq!(status(&ask(&untold, "GET", READ, &["Host: tower:4966"], "")), 200);
    let told = start(4967, &[open[0], open[1], ("OVERSEER_HOSTS", "tower")]);
    assert_eq!(status(&ask(&told, "GET", READ, &["Host: tower:4967"], "")), 200);
    assert_eq!(status(&ask(&told, "GET", READ, &["Host: evil.example"], "")), 403);
}
