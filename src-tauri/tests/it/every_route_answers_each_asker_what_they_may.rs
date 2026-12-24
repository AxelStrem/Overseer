//! Every route and every command of the page, asked by everyone who can ask: nobody learns of a
//! document that is not shared with them, not even that it is there, and nobody changes one they
//! may only read. Through the real server, as whether a route asks at all is how it is wired.
//!
//!   cargo test --features server --test it every_route_answers_each_asker_what_they_may::

use crate::common::shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const TOKEN: &str = "the-service-token-of-this-test";
const FORM: &str = "application/x-www-form-urlencoded";
const JSON: &str = "application/json";

const SHARING: &str = r#"div (hidden=true) {
    div Share {
        string document = ""
        string with = ""
        bool edit = false
    }
}

list Shares (entry=<Share>) {
    - {
        - document = "seen.os"
        - with = "bob"
    }
    - {
        - document = "worked.os"
        - with = "bob"
        - edit = true
    }
    - {
        - document = "public.os"
        - with = "everyone"
    }
}
"#;

struct Server {
    child: Child,
    port: u16,
    dir: PathBuf,
    bootstrap: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn document(says: &str) -> String {
    format!(
        concat!(
            "div (hidden=true) {{\n    div Row {{\n        string name = \"\"\n    }}\n}}\n",
            "tab t (mutable=true) {{\n",
            "    string s = \"{}\"\n",
            "    list Rows (entry=<Row>, key=\"name\") {{\n        - {{\n            - name = \"one\"\n        }}\n    }}\n",
            "    button b {{\n        on click {{\n            set (path=\"../s\") = \"pressed\"\n        }}\n    }}\n",
            "}}\n"
        ),
        says
    )
}

/// `kept` is whether it asks for a token and keeps accounts, or is open to whoever reaches it.
fn start(port: u16, name: &str, kept: bool) -> Server {
    let dir = std::env::temp_dir().join(format!("overseer-routes-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("documents");
    write(&root, "ap31/sharing.os", SHARING);
    for name in ["private", "seen", "worked", "public"] {
        write(&root, &format!("ap31/{}.os", name), &document(&format!("{} words", name)));
    }
    write(&root, "bob/own.os", &document("bob's words"));
    write(&dir, "examples/shown.os", &document("shown words"));
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let mut command = Command::new(env!("CARGO_BIN_EXE_overseer-server"));
    command.args(["--root", &at("documents"), "--port", &port.to_string(), "--frontend", &at("none")]);
    command.args(["--examples", &at("examples")]);
    command.env_remove("OVERSEER_TOKEN").env_remove("OVERSEER_ACCOUNTS").env_remove("OVERSEER_ADMIN");
    if kept {
        command.args(["--accounts", &at("accounts.json"), "--admin", "ap31"]).env("OVERSEER_TOKEN", TOKEN);
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("the server should start");
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut bootstrap = String::new();
    let mut line = String::new();
    while out.read_line(&mut line).unwrap_or(0) > 0 {
        if let Some(token) = line.split("/join?invite=").nth(1) {
            bootstrap = token.split_whitespace().next().unwrap().to_string();
        }
        if line.starts_with("listening on") {
            break;
        }
        line.clear();
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut out, &mut std::io::sink());
    });
    Server { child, port, dir, bootstrap }
}

struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (said, value) = line.split_once(": ")?;
            said.eq_ignore_ascii_case(name).then_some(value)
        })
    }

    fn session(&self) -> String {
        let cookie = self.header("set-cookie").unwrap_or_else(|| panic!("no session: {} {}", self.head, self.body));
        format!("Cookie: {}", cookie.split(';').next().unwrap())
    }
}

fn ask(server: &Server, method: &str, path: &str, headers: &[&str], body: Option<(&str, &str)>) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
    // A stream of changes never ends; what it says at once is all that is asked of it here.
    let patience = std::time::Duration::from_secs(if path.contains("/watch") { 1 } else { 60 });
    stream.set_read_timeout(Some(patience)).unwrap();
    let mut request = format!("{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n", method, path);
    for header in headers {
        request.push_str(&format!("{}\r\n", header));
    }
    if let Some((kind, _)) = body {
        request.push_str(&format!("Content-Type: {}\r\n", kind));
    }
    let body = body.map(|(_, body)| body).unwrap_or("");
    request.push_str(&format!("Content-Length: {}\r\n\r\n{}", body.len(), body));
    stream.write_all(request.as_bytes()).expect("write");
    let mut whole = Vec::new();
    let mut some = [0u8; 8192];
    while let Ok(read) = stream.read(&mut some) {
        if read == 0 {
            break;
        }
        whole.extend_from_slice(&some[..read]);
    }
    let whole = String::from_utf8_lossy(&whole).into_owned();
    let (head, body) = whole.split_once("\r\n\r\n").unwrap_or((&whole, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    Answer { status, head: head.to_string(), body: body.to_string() }
}

/// The sessions of `ap31`, who runs the server, and `bob`.
fn ap31_and_bob(server: &Server) -> (String, String) {
    let join = |invite: &str, name: &str| {
        let body = format!("invite={}&username={}&name={}&password=a+good+password", invite, name, name);
        ask(server, "POST", "/join", &[], Some((FORM, &body))).session()
    };
    let ap31 = join(&server.bootstrap, "ap31");
    let made = ask(server, "POST", "/account/invite", &[&ap31], Some((JSON, "{}")));
    let link = made.body.split("invite=").nth(1).unwrap().split('"').next().unwrap().to_string();
    let bob = join(&link, "bob");
    (ap31, bob)
}

/// What a way in does: read a document, or change it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Does {
    Reads,
    ReadsText,
    Writes,
    WritesText,
}

type Way = (Does, &'static str, String, Option<String>);

/// Every way to a document, as method, path and body, `@` standing for its name.
fn ways() -> Vec<Way> {
    use Does::*;
    let mut ways: Vec<Way> = vec![
        (Reads, "GET", "/doc/@".into(), None),
        (Reads, "GET", "/v1/node?document=@&address=t".into(), None),
        (Reads, "GET", "/v1/search?document=@&address=t/Rows&q=one".into(), None),
        (Reads, "GET", "/v1/watch?document=@".into(), None),
        (Reads, "GET", "/v1/file?doc=@&path=a.txt".into(), None),
        (ReadsText, "GET", "/v1/source?document=@".into(), None),
        (Writes, "POST", "/v1/node?document=@&address=t/s".into(), Some(r#"{"value":{"String":"new"}}"#.into())),
        (Writes, "POST", "/v1/append?document=@&address=t/Rows".into(), Some(r#"{"fields":{"name":{"String":"two"}}}"#.into())),
        (Writes, "POST", "/v1/remove?document=@&address=t/Rows/[one]".into(), None),
        (Writes, "POST", "/v1/event?document=@&address=t/b".into(), Some(r#"{"event":"click"}"#.into())),
        (Writes, "POST", "/v1/undo?document=@".into(), None),
        (Writes, "PUT", "/v1/file?doc=@&path=a.txt".into(), Some("kept".into())),
        (Writes, "DELETE", "/v1/file?doc=@&path=a.txt".into(), None),
        (WritesText, "PUT", "/v1/source?document=@".into(), Some("tab t { }\n".into())),
    ];
    let mut command = |does, name: &str, args: &str| {
        let body = format!(r#"{{"document":"@","session":"s","args":{}}}"#, args);
        ways.push((does, "POST", format!("/api/{}", name), Some(body)));
    };
    for name in ["open_overseer_document", "access", "catch_up_overseer_document", "run_overseer_on_load"] {
        command(Reads, name, "{}");
    }
    command(Reads, "load_overseer_file", r#"{"path":"@"}"#);
    command(Reads, "load_overseer_text", r#"{"path":"@","version":"x"}"#);
    command(Reads, "load_overseer_icon", r#"{"path":"@","icon":"a.svg"}"#);
    command(Reads, "load_overseer_image", r#"{"path":"@","image":"a.png"}"#);
    command(Reads, "load_overseer_audio", r#"{"path":"@","audio":"a.mp3"}"#);
    command(Reads, "document_label", r#"{"path":"@"}"#);
    command(Reads, "parse_overseer_content", r#"{"content":"tab t { }"}"#);
    command(Reads, "read_overseer_tab", r#"{"tab":[1]}"#);
    command(Reads, "read_overseer_stub_texts", r#"{"stubs":[],"names":[]}"#);
    command(Reads, "read_overseer_chip_records", r#"{"lists":[]}"#);
    command(Reads, "read_overseer_formula", r#"{"node_path":["t","s"]}"#);
    command(Reads, "run_overseer_tick", r#"{"owners":[]}"#);
    command(Reads, "show_more_of_overseer_list", r#"{"list_path":["t","Rows"]}"#);
    command(ReadsText, "read_overseer_source", r#"{"path":"@"}"#);
    command(Writes, "save_overseer_file", r#"{"path":"@","content":"tab t { }"}"#);
    command(Writes, "save_overseer_file_from_text", r#"{"path":"@","content":"tab t { }"}"#);
    command(Writes, "save_overseer_image", r#"{"path":"@","mime":"image/png","data":"AAAA"}"#);
    command(Writes, "save_overseer_audio", r#"{"path":"@","mime":"audio/mpeg","data":"AAAA"}"#);
    command(Writes, "undo_overseer_file", r#"{"path":"@"}"#);
    command(Writes, "write_overseer_values", r#"{"values":[{"node_path":["t","s"],"value":{"String":"new"}}]}"#);
    command(Writes, "run_overseer_event", r#"{"node_path":["t","b"],"event_name":"click"}"#);
    command(WritesText, "write_overseer_source", r#"{"path":"@","text":"tab t { }","version":"x"}"#);
    ways
}

/// What a way answers for this document, the document's own name aside.
fn through(server: &Server, way: &Way, name: &str, who: &[&str]) -> (u16, String) {
    let (_, method, path, body) = way;
    let body = body.as_ref().map(|b| b.replace('@', name));
    let answer = ask(server, method, &path.replace('@', name), who, body.as_deref().map(|b| (JSON, b)));
    (answer.status, answer.body.replace(name, "@"))
}

#[test]
fn what_is_not_shared_answers_as_what_is_not_there() {
    let _shared = shared();
    let server = start(47981, "hidden", true);
    let (ap31, bob) = ap31_and_bob(&server);
    let private_file = server.dir.join("documents/ap31/private.os");
    let before = std::fs::read_to_string(&private_file).unwrap();
    let key = {
        let made = ask(&server, "POST", "/account/keys", &[&bob], Some((JSON, r#"{"name":"agent"}"#)));
        format!("Authorization: Bearer {}", made.body.split("\"key\":\"").nth(1).unwrap().split('"').next().unwrap())
    };
    let token = format!("Authorization: Bearer {}", TOKEN);
    let askers: [(&str, Vec<&str>, u16); 4] = [
        ("a stranger", vec![], 401),
        ("bob", vec![&bob], 404),
        ("an agent with bob's key", vec![&key], 404),
        ("the service acting for bob", vec![&token, "X-Overseer-As: bob"], 404),
    ];
    for way in ways() {
        for (who, headers, expected) in &askers {
            let private = through(&server, &way, "ap31/private.os", headers);
            let missing = through(&server, &way, "ap31/nowhere.os", headers);
            assert_eq!(private, missing, "{} can tell them apart by {} {}", who, way.1, way.2);
            assert_eq!(private.0, *expected, "{} by {} {}: {}", who, way.1, way.2, private.1);
            // Nor `sharing.os`, which nobody but its owner reads.
            let sharing = through(&server, &way, "ap31/sharing.os", headers);
            assert_eq!(sharing, missing, "{} by {} {}", who, way.1, way.2);
        }
    }
    assert_eq!(std::fs::read_to_string(&private_file).unwrap(), before);
    let own = through(&server, &ways()[1], "ap31/private.os", &[&ap31]);
    assert!(own.0 == 200 && own.1.contains("private words"), "{:?}", own);
}

#[test]
fn a_document_only_to_be_read_is_changed_by_no_way_in() {
    let _shared = shared();
    let server = start(47982, "readers", true);
    let (_, bob) = ap31_and_bob(&server);
    let text = |name: &str| std::fs::read_to_string(server.dir.join(name)).unwrap();
    let readers: [(&str, Vec<&str>, &str, &str); 3] = [
        ("a stranger", vec![], "ap31/public.os", "documents/ap31/public.os"),
        ("bob", vec![&bob], "ap31/seen.os", "documents/ap31/seen.os"),
        ("a visitor", vec![], "shown.os", "examples/shown.os"),
    ];
    for (who, headers, name, file) in readers {
        let before = text(file);
        for mut way in ways() {
            if who == "a visitor" {
                // Only what the page reads with is served there, and a document at its own name.
                way.2 = if way.2 == "/doc/@" { "/examples/@".into() } else { format!("/examples{}", way.2) };
            }
            let (status, body) = through(&server, &way, name, &headers);
            let said = format!("{} by {} {}: {} {}", who, way.1, way.2, status, body);
            match way.0 {
                Does::Writes | Does::WritesText => assert!([403, 404, 405].contains(&status), "{}", said),
                // Visitors read the text of an example; the others were not given it.
                Does::ReadsText if who != "a visitor" => assert_eq!(status, 403, "{}", said),
                // What it asks for beside the document is not there.
                _ if ["/file?", "_icon", "_image", "_audio"].iter().any(|kept| way.2.contains(kept)) => {
                    assert!([400, 404].contains(&status), "{}", said)
                }
                _ => assert_eq!(status, 200, "{}", said),
            }
        }
        assert_eq!(text(file), before, "{} changed it", who);
        assert!(!server.dir.join(file).with_file_name("tools").exists(), "{} kept a file", who);
    }
}

#[test]
fn whoever_may_edit_writes_values_but_not_the_text() {
    let _shared = shared();
    let server = start(47983, "editors", true);
    let (_, bob) = ap31_and_bob(&server);
    for way in ways() {
        let (status, body) = through(&server, &way, "ap31/worked.os", &[&bob]);
        let said = format!("{} {}: {} {}", way.1, way.2, status, body);
        match way.0 {
            Does::ReadsText | Does::WritesText => assert_eq!(status, 403, "{}", said),
            // Some have nothing left to do by their turn: an entry gone, an undo of nothing.
            _ => assert!(![401, 403].contains(&status), "{}", said),
        }
    }
    let kept = std::fs::read_to_string(server.dir.join("documents/ap31/sharing.os")).unwrap();
    assert_eq!(kept, SHARING);
}

#[test]
fn an_account_is_only_its_own_persons() {
    let _shared = shared();
    let server = start(47984, "accounts", true);
    let (_, bob) = ap31_and_bob(&server);
    let routes = [
        ("GET", "/account/me", ""),
        ("POST", "/account/me", "{}"),
        ("GET", "/account/keys", ""),
        ("POST", "/account/keys", r#"{"name":"a"}"#),
        ("DELETE", "/account/keys/a", ""),
        ("GET", "/account/sharing", ""),
        ("POST", "/account/sharing", ""),
        ("POST", "/account/invite", "{}"),
        ("GET", "/documents", ""),
        ("POST", "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#),
    ];
    for (method, path, body) in routes {
        let stranger = ask(&server, method, path, &[], Some((JSON, body)));
        assert_eq!(stranger.status, 401, "{} {}: {}", method, path, stranger.body);
        // Nothing of an account is served among the examples.
        let visitor = ask(&server, method, &format!("/examples{}", path), &[&bob], Some((JSON, body)));
        assert!([400, 404, 405].contains(&visitor.status), "{} {}: {}", method, path, visitor.body);
        let own = ask(&server, method, path, &[&bob], Some((JSON, body))).status;
        assert_eq!(own, if path == "/account/invite" { 403 } else { 200 }, "{} {}", method, path);
    }
}

#[test]
fn a_visitor_to_the_examples_reads_none_of_the_documents_beside_them() {
    let _shared = shared();
    let server = start(47985, "beside", true);
    let there = server.dir.join("documents/ap31/private.os").to_string_lossy().replace('\\', "/");
    for file in ["../documents/ap31/private.os", &there] {
        for text in [format!("mount m (source=\"{}\", lazy=false) {{ }}", file), format!("<{}/t> x {{ }}", file)] {
            let body = serde_json::json!({ "document": "shown.os", "args": { "content": text } }).to_string();
            let answer = ask(&server, "POST", "/examples/api/parse_overseer_content", &[], Some((JSON, &body)));
            assert_eq!(answer.status, 200, "{}", answer.body);
            assert!(!answer.body.contains("private words"), "{}", text);
        }
    }
}

#[test]
fn signing_in_leads_back_into_this_server_and_nowhere_else() {
    let _shared = shared();
    let server = start(47986, "next", true);
    ap31_and_bob(&server);
    let nexts = [
        ("/doc/a.os", "/doc/a.os"),
        ("//evil.example", "/"),
        ("https://evil.example", "/"),
        ("/%5Cevil.example", "/"),
        ("/%09/evil.example", "/"),
        ("/a%0D%0Ab", "/"),
    ];
    for (next, leads) in nexts {
        let body = format!("username=bob&password=a+good+password&next={}", next);
        let person = ask(&server, "POST", "/signin", &[], Some((FORM, &body)));
        assert_eq!((person.status, person.header("location")), (303, Some(leads)), "{}", next);
        let token = ask(&server, "GET", &format!("/auth?token={}&next={}", TOKEN, next), &[], None);
        assert_eq!((token.status, token.header("location")), (303, Some(leads)), "{}", next);
        assert!(!token.header("set-cookie").unwrap().contains("Secure"), "over plain HTTP it would never come back");
    }
    let path = format!("/auth?token={}", TOKEN);
    let https = ask(&server, "GET", &path, &["X-Forwarded-Proto: https"], None);
    assert!(https.header("set-cookie").unwrap().ends_with("; Secure"));
}

#[test]
fn another_site_writes_nothing_to_a_server_open_to_this_machine() {
    let _shared = shared();
    let server = start(47987, "open", false);
    let file = server.dir.join("documents/bob/own.os");
    let before = std::fs::read_to_string(&file).unwrap();
    let remove = "/v1/remove?document=bob/own.os&address=t/Rows/[one]";
    let undo = "/v1/undo?document=bob/own.os";
    for path in [remove, undo] {
        let answer = ask(&server, "POST", path, &["Sec-Fetch-Site: cross-site"], None);
        assert_eq!(answer.status, 403, "{}", answer.body);
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    // A link from elsewhere still opens, and the page's own requests and a program's still write.
    assert_eq!(ask(&server, "GET", "/doc/bob/own.os", &["Sec-Fetch-Site: cross-site"], None).status, 200);
    assert_eq!(ask(&server, "POST", remove, &["Sec-Fetch-Site: same-origin"], None).status, 200);
    assert_eq!(ask(&server, "POST", undo, &[], None).status, 200);
}

#[test]
fn a_removal_is_checked_against_what_it_was_sent_and_never_goes_unchecked() {
    let _shared = shared();
    let server = start(47989, "removal", false);
    let file = server.dir.join("documents/bob/own.os");
    let before = std::fs::read_to_string(&file).unwrap();
    let remove = |body| ask(&server, "POST", "/v1/remove?document=bob/own.os&address=t/Rows/[one]", &[], body);
    for wrong in [
        (JSON, r#"{"fields":{"name":{"String":"two"}}}"#),
        (JSON, r#"{"fields":{"name":"#),
        (JSON, r#"{"fields":{"name":"one"}}"#),
        (JSON, "[1]"),
        // Sent as `curl -d` sends it unless told otherwise.
        (FORM, r#"{"fields":{"name":{"String":"two"}}}"#),
    ] {
        let refused = remove(Some(wrong));
        assert_eq!(refused.status, 400, "{:?}: {}", wrong, refused.body);
        assert!(refused.body.starts_with(r#"{"error":""#), "{:?}: {}", wrong, refused.body);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "{:?}", wrong);
    }
    for right in [None, Some((JSON, "")), Some((JSON, "{}")), Some((JSON, r#"{"fields":{"name":{"String":"one"}}}"#))] {
        let removed = remove(right);
        assert_eq!(removed.status, 200, "{:?}: {}", right, removed.body);
        assert_ne!(std::fs::read_to_string(&file).unwrap(), before, "{:?}", right);
        assert_eq!(ask(&server, "POST", "/v1/undo?document=bob/own.os", &[], None).status, 200);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "{:?}", right);
    }
}

#[test]
fn a_document_not_there_to_replace_leaves_no_folder_behind() {
    let _shared = shared();
    let server = start(47988, "folders", true);
    let (_, bob) = ap31_and_bob(&server);
    let path = "/v1/source?document=new/deep/x.os";
    let text = Some(("text/plain", "tab t { }\n"));
    let refused = ask(&server, "PUT", path, &[&bob, "If-Match: \"x\""], text);
    assert_eq!(refused.status, 412, "{}", refused.body);
    assert!(!server.dir.join("documents/bob/new").exists());
    assert_eq!(ask(&server, "PUT", path, &[&bob], text).status, 201);
}
