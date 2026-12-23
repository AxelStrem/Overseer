//! `GET /v1/source` gives a document's text as it is written, and its version, to whoever may
//! read the document's text - for a program that reads documents with a parser of its own, as the
//! agentic loop's tracker scripts do. Someone a document is shared with only to see in the page is
//! refused it. A caller that already holds the text's version is told so, and not sent the text
//! again.
//!
//! `PUT /v1/source` writes a document's whole text as given, making it if it is not there. It
//! never replaces a document unless told which version it is replacing, and only someone who may
//! write a document's text writes it: editing it in the page is not enough.
//!
//!   cargo test --features server --test it a_documents_text_is_read_and_written_as_given::

use crate::common::shared;
use overseer::access::Asker;
use overseer::server::{DocumentRoot, Expect, RequestError};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

const TOKEN: &str = "the-service-token-of-this-test";

const SHARING: &str = "div (hidden=true) {\r\n    div Share {\r\n        string document = \"\"\r\n        string with = \"\"\r\n        bool edit = false\r\n        bool read_source = false\r\n        bool edit_source = false\r\n    }\r\n}\r\n\r\nlist Shares (entry=<Share>) {\r\n    - {\r\n        - document = \"foods.os\"\r\n        - with = \"bob\"\r\n        - edit = true\r\n        - read_source = true\r\n    }\r\n    - {\r\n        - document = \"log.os\"\r\n        - with = \"bob\"\r\n        - read_source = true\r\n    }\r\n    - {\r\n        - document = \"seen.os, edited.os\"\r\n        - with = \"bob\"\r\n    }\r\n    - {\r\n        - document = \"edited.os\"\r\n        - with = \"bob\"\r\n        - edit = true\r\n    }\r\n}\r\n";

// CRLF, a comment and a field left to its template: what a parser of the text has to see as it
// is, and what a resolved read would not give back.
const FOODS: &str = "// the catalogue\r\ntab foods (mutable=true) {\r\n    string apple = \"Apple\"\r\n}\r\n";

// A list that keeps each entry in a part of its own, as a history keeps a week in each.
const LOG: &str = "div (hidden=true) {\r\n    div Done {\r\n        string handle = \"\"\r\n    }\r\n}\r\n\r\nlist History (entry=<Done>, key=\"handle\", parts=$(|x| x/handle)) { }\r\n";
const PART_A: &str = "list History {\r\n    - {\r\n        - handle = \"a\"\r\n    }\r\n}\r\n";
const PART_B: &str = "list History {\r\n    - {\r\n        - handle = \"b\"\r\n    }\r\n}\r\n";

struct Server {
    child: Child,
    port: u16,
    bootstrap: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write(root: &std::path::Path, name: &str, text: &str) {
    let file = root.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn start(port: u16, name: &str) -> Server {
    let dir = std::env::temp_dir().join(format!("overseer-source-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("documents");
    write(&root, "ap31/sharing.os", SHARING);
    write(&root, "ap31/foods.os", FOODS);
    write(&root, "ap31/private.os", "string entry = \"a secret\"\r\n");
    write(&root, "ap31/seen.os", "string entry = \"shown\"\r\n");
    write(&root, "ap31/edited.os", "string entry = \"shown\"\r\n");
    write(&root, "bob/weight.os", "int kg = 80\r\n");
    write(&root, "ap31/log.os", LOG);
    write(&root, "ap31/log.parts/History/a.os", PART_A);
    write(&root, "ap31/log.parts/History/b.os", PART_B);
    write(&root, "ap31/private.parts/History/b.os", PART_B);
    let mut child = Command::new(env!("CARGO_BIN_EXE_overseer-server"))
        .args([
            "--root",
            root.to_string_lossy().as_ref(),
            "--port",
            &port.to_string(),
            "--accounts",
            dir.join("accounts.json").to_string_lossy().as_ref(),
            "--admin",
            "ap31",
        ])
        .env("OVERSEER_TOKEN", TOKEN)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server should start");
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut bootstrap = String::new();
    let mut line = String::new();
    while out.read_line(&mut line).unwrap_or(0) > 0 {
        if let Some(at) = line.find("/join?invite=") {
            bootstrap = line[at..].split_whitespace().next().unwrap().to_string();
        }
        if line.starts_with("listening on") {
            break;
        }
        line.clear();
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut out, &mut std::io::sink());
    });
    assert!(!bootstrap.is_empty(), "the server printed no join link for its admin");
    Server { child, port, bootstrap }
}

struct Answer {
    status: u16,
    headers: String,
    body: String,
}

impl Answer {
    fn session(&self) -> Option<String> {
        self.headers.lines().find_map(|l| {
            let value = l.strip_prefix("set-cookie: ").or_else(|| l.strip_prefix("Set-Cookie: "))?;
            let token = value.strip_prefix("overseer_session=")?.split(';').next()?;
            (!token.is_empty()).then(|| token.to_string())
        })
    }

    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }
}

fn ask(port: u16, method: &str, path: &str, headers: &[String], body: Option<(&str, &str)>) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let mut request = format!("{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n", method, path);
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    match body {
        Some((kind, body)) => request.push_str(&format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
            kind,
            body.len(),
            body
        )),
        None => request.push_str("\r\n"),
    }
    stream.write_all(request.as_bytes()).expect("write");
    let mut whole = Vec::new();
    BufReader::new(stream).read_to_end(&mut whole).expect("read");
    let whole = String::from_utf8_lossy(&whole).to_string();
    let (head, body) = whole.split_once("\r\n\r\n").unwrap_or((&whole, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    // Small answers come whole; a chunked one is undone so the body is the JSON alone.
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body;
        while let Some((size, after)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 {
                break;
            }
            out.push_str(&after[..n]);
            rest = &after[n + 2..];
        }
        out
    } else {
        body.to_string()
    };
    Answer { status, headers: head.to_string(), body }
}

fn form(port: u16, path: &str, body: &str) -> Answer {
    ask(port, "POST", path, &[], Some(("application/x-www-form-urlencoded", body)))
}

fn cookie(session: &str) -> String {
    format!("Cookie: overseer_session={}", session)
}

fn invite_token(link: &str) -> &str {
    link.split("invite=").nth(1).unwrap()
}

fn json(body: &str) -> Option<(&str, &str)> {
    Some(("application/json", body))
}

/// `ap31` by the printed link, `bob` by ap31's invite, and a key of bob's - a program acting as
/// bob, as the loop acts as its agent's account.
fn bobs_key(server: &Server) -> String {
    let ap31 = form(
        server.port,
        "/join",
        &format!("invite={}&name=Dmitrii&password=a+good+password", invite_token(&server.bootstrap)),
    )
    .session()
    .expect("ap31 joins");
    let made = ask(server.port, "POST", "/account/invite", &[cookie(&ap31)], json("{}"));
    let link = made.json()["link"].as_str().unwrap().to_string();
    let bob = form(
        server.port,
        "/join",
        &format!("invite={}&username=bob&name=Bob&password=bobs+password", invite_token(&link)),
    )
    .session()
    .expect("bob joins");
    let key = ask(server.port, "POST", "/account/keys", &[cookie(&bob)], json("{\"name\":\"loop\"}"));
    assert_eq!(key.status, 200, "{}", key.body);
    format!("Authorization: Bearer {}", key.json()["key"].as_str().unwrap())
}

fn source(port: u16, document: &str, headers: &[String]) -> Answer {
    ask(port, "GET", &format!("/v1/source?document={}", document), headers, None)
}

#[test]
fn the_text_comes_as_it_is_written_with_its_version() {
    let _shared = shared();
    let server = start(4871, "text");
    let key = bobs_key(&server);
    let answer = source(server.port, "ap31/foods.os", std::slice::from_ref(&key));
    assert_eq!(answer.status, 200, "{}", answer.body);
    let read = answer.json();
    assert_eq!(read["text"].as_str().unwrap(), FOODS, "the bytes as written, CRLF and comment included");
    assert_eq!(read["document"], "ap31/foods.os");
    let version = read["version"].as_str().unwrap().to_string();
    assert!(!version.is_empty());

    // A write through the API is in the next read, under a new version.
    let set = ask(
        server.port,
        "POST",
        "/v1/node?document=ap31/foods.os&address=foods/apple",
        std::slice::from_ref(&key),
        json("{\"value\":{\"String\":\"Pear\"}}"),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    let again = source(server.port, "ap31/foods.os", &[key]).json();
    assert!(again["text"].as_str().unwrap().contains("string apple = \"Pear\""), "{}", again["text"]);
    assert!(again["text"].as_str().unwrap().starts_with("// the catalogue\r\n"), "the layout is kept");
    assert_ne!(again["version"].as_str().unwrap(), version);
}

#[test]
fn it_reaches_what_a_read_reaches_and_no_more() {
    let _shared = shared();
    let server = start(4872, "reach");
    let port = server.port;
    let key = bobs_key(&server);
    // A name of bob's own is in bob's folder, and answered by its full name.
    let own = source(port, "weight.os", std::slice::from_ref(&key));
    assert_eq!(own.status, 200, "{}", own.body);
    assert_eq!(own.json()["document"], "bob/weight.os");
    // Not shared with bob: told it is not there, as any read is.
    assert_eq!(source(port, "ap31/private.os", std::slice::from_ref(&key)).status, 404);
    // A stranger is asked to sign in, and a name that is no document is refused.
    assert_eq!(source(port, "ap31/foods.os", &[]).status, 401);
    assert_eq!(source(port, "ap31/foods.txt", &[key]).status, 400);
}

#[test]
fn a_document_shared_without_its_text_is_seen_but_not_read_as_text() {
    let _shared = shared();
    let server = start(4877, "unread");
    let port = server.port;
    let key = bobs_key(&server);
    for document in ["ap31/seen.os", "ap31/edited.os"] {
        let node = ask(port, "GET", &format!("/v1/node?document={}&address=entry", document), std::slice::from_ref(&key), None);
        assert_eq!(node.status, 200, "{} is read in the page: {}", document, node.body);
        let text = source(port, document, std::slice::from_ref(&key));
        assert_eq!(text.status, 403, "{}: {}", document, text.body);
        assert!(text.body.contains(overseer::access::NO_SOURCE), "{}", text.body);
    }
    // Editing in the page is no more than that: the edit is written, the text still kept back.
    let set = ask(port, "POST", "/v1/node?document=ap31/edited.os&address=entry", std::slice::from_ref(&key), json("{\"value\":{\"String\":\"changed\"}}"));
    assert_eq!(set.status, 200, "{}", set.body);
    assert_eq!(source(port, "ap31/edited.os", &[key]).status, 403);
}

#[test]
fn a_text_unchanged_since_the_version_held_is_not_sent_again() {
    let _shared = shared();
    let server = start(4873, "unchanged");
    let port = server.port;
    let key = bobs_key(&server);
    let first = source(port, "ap31/foods.os", std::slice::from_ref(&key));
    assert_eq!(first.status, 200, "{}", first.body);
    let version = first.json()["version"].as_str().unwrap().to_string();
    let tag = format!("\"{}\"", version);
    assert!(first.headers.to_ascii_lowercase().contains(&format!("etag: {}", tag.to_ascii_lowercase())), "{}", first.headers);

    let path = format!("/v1/source?document=ap31/foods.os&since={}", version);
    let since = ask(port, "GET", &path, std::slice::from_ref(&key), None);
    assert_eq!(since.status, 304, "{}", since.body);
    assert!(since.body.is_empty(), "a 304 carries no text: {}", since.body);
    let matched = source(port, "ap31/foods.os", &[key.clone(), format!("If-None-Match: {}", tag)]);
    assert_eq!(matched.status, 304, "{}", matched.body);
    assert!(matched.body.is_empty());

    // A version that is not the text's own gets the text, as a caller that holds none does.
    let stale = source(port, "ap31/foods.os", &[key.clone(), "If-None-Match: \"0-0\"".into()]);
    assert_eq!(stale.status, 200);
    assert_eq!(stale.json()["text"].as_str().unwrap(), FOODS);

    let set = ask(
        port,
        "POST",
        "/v1/node?document=ap31/foods.os&address=foods/apple",
        std::slice::from_ref(&key),
        json("{\"value\":{\"String\":\"Pear\"}}"),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    let after = ask(port, "GET", &path, &[key], None);
    assert_eq!(after.status, 200, "{}", after.body);
    let read = after.json();
    assert!(read["text"].as_str().unwrap().contains("string apple = \"Pear\""));
    assert_ne!(read["version"].as_str().unwrap(), version);
}

#[test]
fn a_version_held_does_not_get_past_a_refusal() {
    let _shared = shared();
    let server = start(4874, "refused");
    let port = server.port;
    let key = bobs_key(&server);
    let text = std::fs::read_to_string(
        std::env::temp_dir()
            .join(format!("overseer-source-refused-{}", std::process::id()))
            .join("documents/ap31/private.os"),
    )
    .unwrap();
    let version = overseer::app_api::version_of(&text);
    let path = format!("/v1/source?document=ap31/private.os&since={}", version);
    assert_eq!(ask(port, "GET", &path, std::slice::from_ref(&key), None).status, 404);
    assert_eq!(ask(port, "GET", &path, &[], None).status, 401);
    // Nor past one for its text alone, of a document shared to be seen in the page.
    let seen = overseer::app_api::version_of("string entry = \"shown\"\r\n");
    let path = format!("/v1/source?document=ap31/seen.os&since={}", seen);
    assert_eq!(ask(port, "GET", &path, &[key], None).status, 403);
}

#[test]
fn a_document_names_its_parts_and_whoever_reads_it_reads_them() {
    let _shared = shared();
    let server = start(4875, "parts");
    let port = server.port;
    let key = bobs_key(&server);
    let host = source(port, "ap31/log.os", std::slice::from_ref(&key));
    assert_eq!(host.status, 200, "{}", host.body);
    let read = host.json();
    assert_eq!(
        read["parts"],
        serde_json::json!({"History": ["ap31/log.parts/History/a.os", "ap31/log.parts/History/b.os"]})
    );
    assert_eq!(source(port, "ap31/foods.os", std::slice::from_ref(&key)).json()["parts"], serde_json::json!({}));
    let part = source(port, "ap31/log.parts/History/a.os", std::slice::from_ref(&key));
    assert_eq!(part.status, 200, "{}", part.body);
    assert_eq!(part.json()["text"].as_str().unwrap(), PART_A);
    // The part of a document not shared is not reached through it either.
    assert_eq!(source(port, "ap31/private.parts/History/b.os", std::slice::from_ref(&key)).status, 404);

    // Unchanged, it is answered 304 under its ETag, and a new part is not hidden by that.
    let tag = host
        .headers
        .lines()
        .find_map(|line| line.to_ascii_lowercase().starts_with("etag:").then(|| line[5..].trim().to_string()))
        .expect("an ETag");
    assert_ne!(tag.trim_matches('"'), read["version"].as_str().unwrap(), "the tag covers the parts too");
    assert_eq!(source(port, "ap31/log.os", &[key.clone(), format!("If-None-Match: {}", tag)]).status, 304);
    let root = std::env::temp_dir().join(format!("overseer-source-parts-{}", std::process::id())).join("documents");
    write(&root, "ap31/log.parts/History/c.os", PART_B.replace("\"b\"", "\"c\"").as_str());
    let after = source(port, "ap31/log.os", &[key, format!("If-None-Match: {}", tag)]);
    assert_eq!(after.status, 200, "{}", after.body);
    assert_eq!(after.json()["version"], read["version"], "the document's own text is as it was");
    assert_eq!(after.json()["parts"]["History"].as_array().unwrap().len(), 3);
}

// The writes are asked of `DocumentRoot` itself, in this process: no server, no accounts made by
// joining. Only `a_put_answers_as_http_says` goes over the wire, for the answers' codes.

const SHARED_FOR_WRITING: &str = "div (hidden=true) {\r\n    div Share {\r\n        string document = \"\"\r\n        string with = \"\"\r\n        bool edit = false\r\n        bool read_source = false\r\n        bool edit_source = false\r\n    }\r\n}\r\n\r\nlist Shares (entry=<Share>) {\r\n    - {\r\n        - document = \"shared/\"\r\n        - with = \"bob\"\r\n        - edit_source = true\r\n    }\r\n    - {\r\n        - document = \"foods.os\"\r\n        - with = \"bob\"\r\n        - read_source = true\r\n    }\r\n    - {\r\n        - document = \"page/\"\r\n        - with = \"bob\"\r\n        - edit = true\r\n        - read_source = true\r\n    }\r\n}\r\n";

const TRACKER: &str = "// made by a program\r\ntab project (mutable=true) {\r\n    string name = \"Parser\"\r\n}\r\n";

fn documents(name: &str) -> (DocumentRoot, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("overseer-put-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("documents");
    write(&root, "ap31/sharing.os", SHARED_FOR_WRITING);
    write(&root, "ap31/foods.os", FOODS);
    write(&root, "ap31/page/plan.os", TRACKER);
    write(&root, "bob/weight.os", "int kg = 80\r\n");
    let documents = DocumentRoot::new(&root).unwrap().with_accounts(|n| n == "ap31" || n == "bob");
    (documents, root)
}

fn put(documents: &DocumentRoot, asker: Asker, name: &str, text: &str, expect: Expect) -> Result<(String, bool), RequestError> {
    documents
        .as_asker(asker, || documents.put_source(name, text, expect))
        .map(|put| (put.document, put.created))
}

fn bob() -> Asker {
    Asker::Person("bob".into())
}

fn stale(answer: Result<(String, bool), RequestError>) -> bool {
    matches!(answer, Err(RequestError::Stale(_)))
}

#[test]
fn a_text_is_made_as_given_and_never_written_over_unasked() {
    let _shared = shared();
    let (documents, root) = documents("made");
    let made = put(&documents, bob(), "projects/parser.os", TRACKER, Expect::Anything);
    assert_eq!(made, Ok(("bob/projects/parser.os".into(), true)), "made in bob's own folder, folders and all");
    let file = root.join("bob/projects/parser.os");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), TRACKER, "the bytes as sent, CRLF and comment included");

    // There now: neither a plain write nor one that wants it absent replaces it.
    let other = TRACKER.replace("Parser", "Other");
    assert!(stale(put(&documents, bob(), "projects/parser.os", &other, Expect::Anything)));
    assert!(stale(put(&documents, bob(), "projects/parser.os", &other, Expect::Absent)));
    assert!(stale(put(&documents, bob(), "projects/parser.os", &other, Expect::Version(vec!["0-0".into()]))));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), TRACKER, "nothing refused was written");

    // Named by the version it replaces, it is replaced.
    let version = overseer::app_api::version_of(TRACKER);
    let replaced = put(&documents, bob(), "projects/parser.os", &other, Expect::Version(vec![version]));
    assert_eq!(replaced, Ok(("bob/projects/parser.os".into(), false)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), other);

    // A version of a document not there matches nothing.
    assert!(stale(put(&documents, bob(), "projects/none.os", TRACKER, Expect::Version(vec!["0-0".into()]))));
    assert!(!root.join("bob/projects/none.os").exists());
}

#[test]
fn a_text_reaches_only_where_its_writer_may_write() {
    let _shared = shared();
    let (documents, root) = documents("reach");
    // A folder shared for editing takes new documents too; anywhere else of ap31's does not, and says
    // what it says of a document that is there and not shared.
    assert_eq!(
        put(&documents, bob(), "ap31/shared/plan.os", TRACKER, Expect::Anything),
        Ok(("ap31/shared/plan.os".into(), true))
    );
    assert!(matches!(put(&documents, bob(), "ap31/private/plan.os", TRACKER, Expect::Anything), Err(RequestError::NotFound(_))));
    assert!(!root.join("ap31/private").exists(), "no folder is made for a write refused");
    // Shared to read, not to change.
    let version = overseer::app_api::version_of(FOODS);
    assert!(matches!(put(&documents, bob(), "ap31/foods.os", TRACKER, Expect::Version(vec![version])), Err(RequestError::ReadOnly(_))));
    // Shared to edit in the page and to read as text: still not to write as text, nor to make one beside it.
    let version = overseer::app_api::version_of(TRACKER);
    assert_eq!(
        put(&documents, bob(), "ap31/page/plan.os", "int x = 1\r\n", Expect::Version(vec![version])),
        Err(RequestError::ReadOnly(overseer::access::NO_EDIT_SOURCE.into()))
    );
    assert_eq!(std::fs::read_to_string(root.join("ap31/page/plan.os")).unwrap(), TRACKER);
    assert!(matches!(put(&documents, bob(), "ap31/page/new.os", TRACKER, Expect::Anything), Err(RequestError::NotFound(_))));
    assert!(!root.join("ap31/page/new.os").exists());
    // Nobody signed in, a path that climbs, and the shipped library.
    assert_eq!(put(&documents, Asker::Stranger, "ap31/shared/x.os", TRACKER, Expect::Anything), Err(RequestError::SignIn));
    assert!(matches!(put(&documents, bob(), "../x.os", TRACKER, Expect::Anything), Err(RequestError::Rejected(_))));
    assert!(matches!(
        put(&documents, bob(), "library:projects/project_template.os", TRACKER, Expect::Anything),
        Err(RequestError::ReadOnly(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_root_is_not_followed_into_making_folders() {
    let _shared = shared();
    let (documents, root) = documents("link");
    let outside = root.parent().unwrap().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("bob/out")).unwrap();
    assert!(put(&documents, bob(), "out/deep/x.os", TRACKER, Expect::Anything).is_err());
    assert!(!outside.join("deep").exists(), "nothing was made outside the root");
}

#[test]
fn a_text_the_parser_would_pass_over_is_refused_with_its_line() {
    let _shared = shared();
    let (documents, root) = documents("unread");
    let answer = put(&documents, bob(), "broken.os", "tab t {\r\n    string name = \"open\r\n}\r\n", Expect::Anything);
    match answer {
        Err(RequestError::Rejected(said)) => assert!(said.contains("line 2"), "{}", said),
        other => panic!("refused, not {:?}", other),
    }
    assert!(!root.join("bob/broken.os").exists());
}

#[test]
fn a_put_answers_as_http_says() {
    let _shared = shared();
    let server = start(4876, "put");
    let port = server.port;
    let token = format!("Authorization: Bearer {}", TOKEN);
    let path = "/v1/source?document=ap31/projects/t.os";
    let text = Some(("text/plain", TRACKER));

    let made = ask(port, "PUT", path, std::slice::from_ref(&token), text);
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(made.json()["document"], "ap31/projects/t.os");
    let version = made.json()["version"].as_str().unwrap().to_string();
    assert!(made.headers.to_ascii_lowercase().contains(&format!("etag: \"{}\"", version.to_ascii_lowercase())), "{}", made.headers);

    assert_eq!(ask(port, "PUT", path, std::slice::from_ref(&token), text).status, 412, "there already");
    assert_eq!(ask(port, "PUT", path, &[token.clone(), "If-None-Match: *".into()], text).status, 412);
    let other = TRACKER.replace("Parser", "Other");
    let replaced = ask(port, "PUT", path, &[token.clone(), format!("If-Match: \"{}\"", version)], Some(("text/plain", &other)));
    assert_eq!(replaced.status, 200, "{}", replaced.body);
    assert_eq!(source(port, "ap31/projects/t.os", std::slice::from_ref(&token)).json()["text"].as_str().unwrap(), other);
    assert_eq!(ask(port, "PUT", path, &[], text).status, 401, "a stranger is asked to sign in");
}

/// The page's "+ New…": a signed-in person's browser, with its session and no key, makes a
/// document by a short name in their own folder, and is refused one of a name already there.
#[test]
fn a_person_signed_in_makes_a_document_of_their_own() {
    let _shared = shared();
    let server = start(4896, "browser");
    let port = server.port;
    let ap31 = form(
        port,
        "/join",
        &format!("invite={}&name=Dmitrii&password=a+good+password", invite_token(&server.bootstrap)),
    )
    .session()
    .expect("ap31 joins");
    let path = "/v1/source?document=notes%2Fnew.os";
    let text = Some(("text/plain; charset=utf-8", "tab main (label=\"new\", mutable=true) {\n}\n"));
    let headers = [cookie(&ap31), "If-None-Match: *".to_string()];

    let made = ask(port, "PUT", path, &headers, text);
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(made.json()["document"], "ap31/notes/new.os");
    let opened = source(port, "notes/new.os", &[cookie(&ap31)]);
    assert_eq!(opened.status, 200, "{}", opened.body);
    assert_eq!(opened.json()["text"], "tab main (label=\"new\", mutable=true) {
}
");

    assert_eq!(ask(port, "PUT", path, &headers, text).status, 412, "there already");
}
