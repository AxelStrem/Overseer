//! An agent reaches the server through MCP at `/mcp`, with a key of an account: it learns the
//! language from the server, makes a document, reads and changes it, and reaches nothing the
//! account could not reach through the API.
//!
//!   cargo test --features server --test it an_agent_works_a_server_over_mcp::

use crate::common::shared;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

const TOKEN: &str = "the-service-token-of-this-test";

const SHARING: &str = "div (hidden=true) {\n    div Share {\n        string document = \"\"\n        string with = \"\"\n        bool edit = false\n        bool read_source = false\n        bool edit_source = false\n    }\n}\n\nlist Shares (entry=<Share>) {\n    - {\n        - document = \"foods.os\"\n        - with = \"bob\"\n        - read_source = true\n    }\n}\n";

const FOODS: &str = "tab foods (mutable=true) {\n    string apple = \"Apple\"\n}\n";

const SHOPPING: &str = "div (hidden=true) {\n    div Item {\n        string name = \"\"\n        int amount = 1\n    }\n}\n\ntab shopping (mutable=true) {\n    string note = \"\"\n    list List (entry=<Item>, key=\"name\") { }\n}\n";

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

fn start(port: u16, name: &str) -> (Server, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("overseer-mcp-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("documents");
    write(&root, "ap31/sharing.os", SHARING);
    write(&root, "ap31/foods.os", FOODS);
    write(&root, "ap31/private.os", "string entry = \"a secret\"\n");
    write(&root, "bob/weight.os", "int kg = 80\n");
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
    (Server { child, port, bootstrap }, root)
}

struct Answer {
    status: u16,
    headers: String,
    body: String,
}

fn ask(port: u16, method: &str, path: &str, headers: &[String], body: Option<(&str, &str)>) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let mut request = format!("{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n", method, path, port);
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
    let mut whole = String::new();
    BufReader::new(stream).read_to_string(&mut whole).expect("read");
    let (head, body) = whole.split_once("\r\n\r\n").unwrap_or((&whole, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    // A chunked body, as axum sends one of unknown length, is put back together.
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut rest = body;
        let mut joined = String::new();
        while let Some((size, after)) = rest.split_once("\r\n") {
            let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if size == 0 {
                break;
            }
            joined.push_str(&after[..size]);
            rest = &after[size + 2..];
        }
        joined
    } else {
        body.to_string()
    };
    Answer { status, headers: head.to_string(), body }
}

fn session_of(answer: &Answer) -> String {
    answer
        .headers
        .lines()
        .find_map(|l| {
            let value = l.strip_prefix("set-cookie: ").or_else(|| l.strip_prefix("Set-Cookie: "))?;
            let token = value.strip_prefix("overseer_session=")?.split(';').next()?;
            (!token.is_empty()).then(|| token.to_string())
        })
        .expect("signed in")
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

fn make_key(port: u16, session: &str) -> String {
    let made = ask(port, "POST", "/account/keys", &[cookie(session)], Some(("application/json", "{\"name\":\"agent\"}")));
    assert_eq!(made.status, 200, "{}", made.body);
    let key = made.body.split("\"key\":\"").nth(1).unwrap().split('"').next().unwrap();
    format!("Authorization: Bearer {}", key)
}

/// A key of `ap31`'s account and one of `bob`'s.
fn keys(server: &Server) -> (String, String) {
    let ap31 = session_of(&form(
        server.port,
        "/join",
        &format!("invite={}&name=Dmitrii&password=a+good+password", invite_token(&server.bootstrap)),
    ));
    let made = ask(server.port, "POST", "/account/invite", &[cookie(&ap31)], Some(("application/json", "{}")));
    let link = made.body.split("\"link\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let bob = session_of(&form(
        server.port,
        "/join",
        &format!("invite={}&username=bob&name=Bob&password=bobs+password", invite_token(&link)),
    ));
    (make_key(server.port, &ap31), make_key(server.port, &bob))
}

fn rpc(port: u16, headers: &[String], method: &str, params: Value) -> Answer {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let mut headers = headers.to_vec();
    headers.push("Accept: application/json, text/event-stream".into());
    ask(port, "POST", "/mcp", &headers, Some(("application/json", &body)))
}

/// A tool's result: whether it was an error, and its texts.
fn call(port: u16, key: &str, tool: &str, arguments: Value) -> (bool, Vec<String>) {
    let answer = rpc(port, &[key.to_string()], "tools/call", json!({ "name": tool, "arguments": arguments }));
    assert_eq!(answer.status, 200, "{}", answer.body);
    let said: Value = serde_json::from_str(&answer.body).expect("JSON");
    let result = &said["result"];
    let texts = result["content"]
        .as_array()
        .unwrap_or_else(|| panic!("no content in {}", answer.body))
        .iter()
        .map(|c| c["text"].as_str().unwrap().to_string())
        .collect();
    (result["isError"] == true, texts)
}

fn done(port: u16, key: &str, tool: &str, arguments: Value) -> Vec<String> {
    let (failed, texts) = call(port, key, tool, arguments);
    assert!(!failed, "{} failed: {:?}", tool, texts);
    texts
}

#[test]
fn an_agent_learns_the_language_and_makes_and_changes_a_document() {
    let _shared = shared();
    let (server, root) = start(4901, "make");
    let port = server.port;
    let (ap31, _) = keys(&server);

    let hello = rpc(port, std::slice::from_ref(&ap31), "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
    assert_eq!(hello.status, 200, "{}", hello.body);
    let hello: Value = serde_json::from_str(&hello.body).unwrap();
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert!(hello["result"]["capabilities"]["tools"].is_object());
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("guide"));

    let listed: Value = serde_json::from_str(&rpc(port, std::slice::from_ref(&ap31), "tools/list", json!({})).body).unwrap();
    let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for tool in [
        "guide", "whoami", "list_documents", "read_source", "create_document", "replace_source", "read_node",
        "search", "set_value", "append", "remove", "press", "undo", "put_file",
    ] {
        assert!(names.contains(&tool), "{} is not listed: {:?}", tool, names);
    }

    assert!(done(port, &ap31, "guide", json!({}))[0].contains("What a document is"));
    assert!(done(port, &ap31, "guide", json!({ "topic": "reference" }))[0].len() > 1000);
    assert!(done(port, &ap31, "whoami", json!({}))[0].contains("\"username\":\"ap31\""));

    // Made in the account's own folder, and never over one that is there.
    let made = done(port, &ap31, "create_document", json!({ "document": "lists/shopping.os", "source": SHOPPING }));
    assert!(made[0].contains("\"document\":\"ap31/lists/shopping.os\""), "{:?}", made);
    assert_eq!(std::fs::read_to_string(root.join("ap31/lists/shopping.os")).unwrap(), SHOPPING);
    let (failed, said) = call(port, &ap31, "create_document", json!({ "document": "lists/shopping.os", "source": "int x = 1\n" }));
    assert!(failed, "{:?}", said);
    assert_eq!(std::fs::read_to_string(root.join("ap31/lists/shopping.os")).unwrap(), SHOPPING);
    let (failed, said) = call(port, &ap31, "create_document", json!({ "document": "broken.os", "source": "tab t {\n    string name = \"open\n}\n" }));
    assert!(failed && said[0].contains("line 2"), "{:?}", said);
    assert!(!root.join("ap31/broken.os").exists());
    assert!(done(port, &ap31, "list_documents", json!({}))[0].contains("ap31/lists/shopping.os"));

    // Written through the document's own lists and fields, and taken back.
    done(port, &ap31, "append", json!({ "document": "lists/shopping.os", "list": "shopping/List", "fields": { "name": { "String": "milk" }, "amount": { "Integer": 2 } } }));
    done(port, &ap31, "set_value", json!({ "document": "lists/shopping.os", "address": "shopping/note", "value": { "String": "before noon" } }));
    let node = done(port, &ap31, "read_node", json!({ "document": "lists/shopping.os", "address": "shopping/List/[milk]/amount" }));
    assert!(node[0].contains("\"Integer\":2"), "{:?}", node);
    let found = done(port, &ap31, "search", json!({ "document": "lists/shopping.os", "list": "shopping/List", "text": "MIL" }));
    assert!(found[0].contains("\"total\":1") && found[0].contains("shopping/List/[milk]"), "{:?}", found);
    assert!(std::fs::read_to_string(root.join("ap31/lists/shopping.os")).unwrap().contains("before noon"));
    done(port, &ap31, "undo", json!({ "document": "lists/shopping.os" }));
    assert!(!std::fs::read_to_string(root.join("ap31/lists/shopping.os")).unwrap().contains("before noon"));
    let (failed, said) = call(port, &ap31, "set_value", json!({ "document": "lists/shopping.os", "address": "shopping/note", "value": "bare" }));
    assert!(failed && said[0].contains("type"), "{:?}", said);

    // The text, read as itself and replaced only at the version read.
    let read = done(port, &ap31, "read_source", json!({ "document": "lists/shopping.os" }));
    let about: Value = serde_json::from_str(&read[0]).unwrap();
    assert!(read[1].contains("milk"), "{:?}", read);
    let version = about["version"].as_str().unwrap().to_string();
    let replaced = read[1].replace("amount = 1", "amount = 3");
    let (failed, said) = call(port, &ap31, "replace_source", json!({ "document": "lists/shopping.os", "source": replaced, "version": "not-it" }));
    assert!(failed, "{:?}", said);
    done(port, &ap31, "replace_source", json!({ "document": "lists/shopping.os", "source": replaced, "version": version }));
    assert!(std::fs::read_to_string(root.join("ap31/lists/shopping.os")).unwrap().contains("amount = 3"));

    let kept = done(port, &ap31, "put_file", json!({ "document": "lists/shopping.os", "path": "notes/read.txt", "text": "hello" }));
    assert!(kept[0].contains("\"path\":\"notes/read.txt\""), "{:?}", kept);
}

#[test]
fn an_agent_reaches_only_what_its_account_may() {
    let _shared = shared();
    let (server, root) = start(4902, "reach");
    let port = server.port;
    let (_, bob) = keys(&server);

    let read = done(port, &bob, "read_source", json!({ "document": "ap31/foods.os" }));
    assert_eq!(read[1], FOODS);
    let (failed, _) = call(port, &bob, "set_value", json!({ "document": "ap31/foods.os", "address": "foods/apple", "value": { "String": "Pear" } }));
    assert!(failed);
    let (failed, said) = call(port, &bob, "read_source", json!({ "document": "ap31/private.os" }));
    assert!(failed && !said[0].contains("secret"), "{:?}", said);
    let (failed, _) = call(port, &bob, "create_document", json!({ "document": "ap31/planted.os", "source": "int x = 1\n" }));
    assert!(failed);
    assert!(!root.join("ap31/planted.os").exists());
    let listed = done(port, &bob, "list_documents", json!({}));
    assert!(listed[0].contains("bob/weight.os") && !listed[0].contains("private.os"), "{:?}", listed);
}

#[test]
fn mcp_is_refused_without_a_key_from_another_site_and_to_the_servers_token() {
    let _shared = shared();
    let (server, _) = start(4903, "refused");
    let port = server.port;
    let (ap31, _) = keys(&server);

    assert_eq!(rpc(port, &[], "tools/list", json!({})).status, 401);
    assert_eq!(rpc(port, &["Authorization: Bearer osk_made-up".into()], "tools/list", json!({})).status, 401);
    assert_eq!(rpc(port, &[format!("Authorization: Bearer {}", TOKEN)], "tools/list", json!({})).status, 403);
    assert_eq!(rpc(port, &[ap31.clone(), "Origin: https://elsewhere.example".into()], "tools/list", json!({})).status, 403);
    assert_eq!(rpc(port, &[ap31.clone(), format!("Origin: http://127.0.0.1:{}", port)], "tools/list", json!({})).status, 200);

    // A notification is heard with nothing to say, and there is no stream to open.
    let heard = ask(port, "POST", "/mcp", std::slice::from_ref(&ap31), Some(("application/json", "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}")));
    assert_eq!(heard.status, 202, "{}", heard.body);
    assert_eq!(ask(port, "GET", "/mcp", std::slice::from_ref(&ap31), None).status, 405);
    let unknown: Value = serde_json::from_str(&rpc(port, &[ap31], "resources/list", json!({})).body).unwrap();
    assert_eq!(unknown["error"]["code"], -32601);
}
