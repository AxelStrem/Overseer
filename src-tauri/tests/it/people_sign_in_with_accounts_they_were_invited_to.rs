//! A server that keeps accounts lets people in by the invite, the password and the session it
//! gave them, and the token in as the service, which alone may say whom it acts for.
//!
//! The accounts themselves are tested in `an_account_is_made_by_an_invite_used_once`; this is
//! about whether the server applies them, so it makes real requests to the real binary.
//!
//!   cargo test --features server --test it people_sign_in_with_accounts_they_were_invited_to::

use crate::common::shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

const TOKEN: &str = "the-service-token-of-this-test";

struct Server {
    child: Child,
    port: u16,
    /// The join link the server printed for its admin.
    bootstrap: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(port: u16, name: &str) -> Server {
    let dir = std::env::temp_dir().join(format!("overseer-signin-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // A root of its own: a server with accounts writes its directory of people there.
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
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
    // Whatever else it says is drained, so that a full pipe never stops it.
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
    /// The value of the session cookie the answer sets.
    fn session(&self) -> Option<String> {
        self.headers.lines().find_map(|l| {
            let value = l.strip_prefix("set-cookie: ").or_else(|| l.strip_prefix("Set-Cookie: "))?;
            let value = value.strip_prefix("overseer_session=")?;
            let token = value.split(';').next()?;
            (!token.is_empty()).then(|| token.to_string())
        })
    }

    fn location(&self) -> Option<&str> {
        self.headers
            .lines()
            .find_map(|l| l.strip_prefix("location: ").or_else(|| l.strip_prefix("Location: ")))
    }
}

fn ask(port: u16, method: &str, path: &str, headers: &[String], body: Option<(&str, &str)>) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n",
        method, path
    );
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    if let Some((kind, body)) = body {
        request.push_str(&format!("Content-Type: {}\r\nContent-Length: {}\r\n\r\n{}", kind, body.len(), body));
    } else {
        request.push_str("\r\n");
    }
    stream.write_all(request.as_bytes()).expect("write");
    let mut whole = String::new();
    BufReader::new(stream).read_to_string(&mut whole).expect("read");
    let (head, body) = whole.split_once("\r\n\r\n").unwrap_or((&whole, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or_else(|| panic!("no status in '{}'", head));
    Answer {
        status,
        headers: head.to_string(),
        body: body.to_string(),
    }
}

fn get(port: u16, path: &str, headers: &[String]) -> Answer {
    ask(port, "GET", path, headers, None)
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

/// Join as the admin by the link printed at start-up, and give back the session.
fn join_admin(server: &Server) -> String {
    let token = invite_token(&server.bootstrap);
    let page = get(server.port, &server.bootstrap, &[]);
    assert_eq!(page.status, 200);
    assert!(page.body.contains("ap31"), "the form names the account it makes");
    let joined = form(
        server.port,
        "/join",
        &format!("invite={}&name=Dmitrii&password=a+good+password", token),
    );
    assert_eq!(joined.status, 303, "{}", joined.body);
    joined.session().expect("joining signs in")
}

#[test]
fn the_admin_joins_by_the_printed_link_once() {
    let _shared = shared();
    let server = start(4811, "bootstrap");
    let session = join_admin(&server);
    let me = get(server.port, "/account/me", &[cookie(&session)]);
    assert_eq!(me.status, 200);
    assert!(me.body.contains("\"username\":\"ap31\""), "{}", me.body);
    assert!(me.body.contains("\"name\":\"Dmitrii\""), "{}", me.body);
    assert!(me.body.contains("\"admin\":true"), "{}", me.body);
    assert_eq!(get(server.port, "/documents", &[cookie(&session)]).status, 200);

    let again = form(
        server.port,
        "/join",
        &format!("invite={}&name=Someone&password=another+password", invite_token(&server.bootstrap)),
    );
    assert_eq!(again.status, 410);
    assert!(again.session().is_none());
}

#[test]
fn nothing_is_reachable_without_signing_in() {
    let _shared = shared();
    let server = start(4812, "closed");
    assert_eq!(get(server.port, "/documents", &[]).status, 401);
    assert_eq!(get(server.port, "/documents", &[cookie("made-up")]).status, 401);
    // A person following a link is sent to sign in, and back where they were going afterwards.
    let page = get(server.port, "/doc/tasks/tasks.os", &["Accept: text/html".into()]);
    assert_eq!(page.status, 303);
    assert_eq!(page.location(), Some("/signin?next=/doc/tasks/tasks.os"));
    assert_eq!(get(server.port, "/signin", &[]).status, 200);
}

#[test]
fn the_password_signs_in_and_signing_out_ends_it() {
    let _shared = shared();
    let server = start(4813, "password");
    join_admin(&server);

    let wrong = form(server.port, "/signin", "username=ap31&password=not+it&next=/");
    assert_eq!(wrong.status, 401);
    assert!(wrong.session().is_none());
    assert!(wrong.body.contains("wrong username or password"));

    let right = form(server.port, "/signin", "username=ap31&password=a+good+password&next=%2Fdoc%2Fx.os");
    assert_eq!(right.status, 303);
    assert_eq!(right.location(), Some("/doc/x.os"));
    let session = right.session().expect("a session cookie");
    assert_eq!(get(server.port, "/documents", &[cookie(&session)]).status, 200);

    let out = ask(server.port, "POST", "/signout", &[cookie(&session)], None);
    assert_eq!(out.status, 303);
    assert_eq!(get(server.port, "/documents", &[cookie(&session)]).status, 401);
}

#[test]
fn an_admin_invites_and_resets_and_nobody_else_may() {
    let _shared = shared();
    let server = start(4814, "invites");
    let admin = join_admin(&server);
    let json = "application/json";

    let made = ask(server.port, "POST", "/account/invite", &[cookie(&admin)], Some((json, "{}")));
    assert_eq!(made.status, 200, "{}", made.body);
    let link = made.body.split("\"link\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let joined = form(
        server.port,
        "/join",
        &format!("invite={}&username=alice&name=Alice&password=alice+password", invite_token(&link)),
    );
    let alice = joined.session().expect("Alice is signed in");

    let refused = ask(server.port, "POST", "/account/invite", &[cookie(&alice)], Some((json, "{}")));
    assert_eq!(refused.status, 403);

    let reset = ask(
        server.port,
        "POST",
        "/account/invite",
        &[cookie(&admin)],
        Some((json, "{\"reset\":\"alice\"}")),
    );
    let link = reset.body.split("\"link\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert!(get(server.port, &link, &[]).body.contains("A new password"));
    let renewed = form(server.port, "/join", &format!("invite={}&password=a+new+one+for+alice", invite_token(&link)));
    assert_eq!(renewed.status, 303);
    assert_eq!(get(server.port, "/documents", &[cookie(&alice)]).status, 401, "a reset signs out");
    assert_eq!(form(server.port, "/signin", "username=alice&password=a+new+one+for+alice").status, 303);
}

#[test]
fn only_the_token_may_act_for_someone() {
    let _shared = shared();
    let server = start(4815, "acting");
    let admin = join_admin(&server);
    let bearer = format!("Authorization: Bearer {}", TOKEN);
    let as_admin = "X-Overseer-As: ap31".to_string();

    let me = get(server.port, "/account/me", &[bearer.clone(), as_admin.clone()]);
    assert_eq!(me.status, 200);
    assert!(me.body.contains("\"username\":\"ap31\""), "{}", me.body);
    // The token alone is the service, which is no account.
    assert_eq!(get(server.port, "/account/me", std::slice::from_ref(&bearer)).status, 400);
    assert_eq!(get(server.port, "/documents", std::slice::from_ref(&bearer)).status, 200);
    assert_eq!(
        get(server.port, "/documents", &[bearer, "X-Overseer-As: nobody".into()]).status,
        403
    );

    // From anyone else the header changes nothing.
    assert_eq!(get(server.port, "/documents", std::slice::from_ref(&as_admin)).status, 401);
    let invite = ask(server.port, "POST", "/account/invite", &[cookie(&admin)], Some(("application/json", "{}")));
    let link = invite.body.split("\"link\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let alice = form(
        server.port,
        "/join",
        &format!("invite={}&username=alice&name=Alice&password=alice+password", invite_token(&link)),
    )
    .session()
    .unwrap();
    let still_alice = get(server.port, "/account/me", &[cookie(&alice), as_admin]);
    assert!(still_alice.body.contains("\"username\":\"alice\""), "{}", still_alice.body);
}

#[test]
fn a_chip_colour_is_answered_as_color_and_taken_in_either_spelling() {
    let _shared = shared();
    let server = start(4816, "chip_colour");
    let session = join_admin(&server);
    let json = |body: &str| {
        ask(server.port, "POST", "/account/me", &[cookie(&session)], Some(("application/json", body)))
    };

    let changed = json(r##"{"color": "#ff8800"}"##);
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert!(changed.body.contains("\"color\":\"#ff8800\""), "{}", changed.body);
    assert!(changed.body.contains("\"colour\":\"#ff8800\""), "the old spelling beside it: {}", changed.body);

    assert_eq!(json(r##"{"colour": "#123456"}"##).status, 200, "the old spelling is still taken");
    let me = get(server.port, "/account/me", &[cookie(&session)]);
    assert!(me.body.contains("\"color\":\"#123456\""), "{}", me.body);

    let both = json(r##"{"color": "#abcdef", "colour": "#000000"}"##);
    assert!(both.body.contains("\"color\":\"#abcdef\""), "color wins: {}", both.body);
}

/// A form sent as if a proxy on this machine had passed it on from `address`.
fn form_from(address: &str, port: u16, path: &str, body: &str) -> Answer {
    let from = format!("X-Forwarded-For: {}", address);
    ask(port, "POST", path, &[from], Some(("application/x-www-form-urlencoded", body)))
}

/// The seconds an answer says to wait before trying again.
fn retry_after(answer: &Answer) -> Option<u64> {
    answer.headers.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("retry-after: ")?.trim().parse().ok())
}

const WRONG: &str = "username=ap31&password=not+the+one";
const RIGHT: &str = "username=ap31&password=a+good+password";

#[test]
fn after_ten_wrong_passwords_an_address_has_to_wait() {
    let _shared = shared();
    let server = start(4817, "wrong_passwords");
    join_admin(&server);
    for name in ["ap31", "nobody"] {
        let wrong = format!("username={}&password=not+the+one", name);
        for _ in 0..10 {
            assert_eq!(form_from("8.8.4.4", server.port, "/signin", &wrong).status, 401);
        }
        let refused = form_from("8.8.4.4", server.port, "/signin", &wrong);
        assert_eq!(refused.status, 429, "{} is refused as any name is", name);
        assert!(refused.body.contains("too many wrong passwords: try again in 15 minutes"), "{}", refused.body);
        assert!(retry_after(&refused).is_some_and(|s| s > 0 && s <= 15 * 60), "{}", refused.headers);
    }
    let right = form_from("8.8.4.4", server.port, "/signin", RIGHT);
    assert_eq!(right.status, 429, "the right password does not show itself by its answer");
    assert!(right.session().is_none());
    assert_eq!(form_from("1.1.1.1", server.port, "/signin", RIGHT).status, 303, "another address is not held back");
    // Only the last entry is the proxy's own word; what stands before it, the caller may have sent.
    assert_eq!(form_from("1.1.1.1, 8.8.4.4", server.port, "/signin", RIGHT).status, 429);
}

#[test]
fn wrong_passwords_sent_at_once_are_counted_like_any_others() {
    let _shared = shared();
    let server = start(4818, "at_once");
    join_admin(&server);
    let port = server.port;
    let sent: Vec<_> = (0..30)
        .map(|_| std::thread::spawn(move || form_from("8.8.4.4", port, "/signin", WRONG).status))
        .collect();
    let answers: Vec<u16> = sent.into_iter().map(|t| t.join().unwrap()).collect();
    let tried = answers.iter().filter(|s| **s == 401).count();
    assert!(tried <= 10, "{} of 30 were tried: {:?}", tried, answers);
    assert!(answers.iter().all(|s| *s == 401 || *s == 429), "{:?}", answers);
}

#[test]
fn the_current_password_cannot_be_guessed_without_limit_either() {
    let _shared = shared();
    let server = start(4819, "current_password");
    let session = join_admin(&server);
    let change = |current: &str| {
        let body = format!("{{\"password\":\"another password\",\"current\":\"{}\"}}", current);
        ask(server.port, "POST", "/account/me", &[cookie(&session)], Some(("application/json", &body)))
    };
    // Strangers held back at the way in do not hold back the person who is already inside.
    for _ in 0..11 {
        form(server.port, "/signin", WRONG);
    }
    assert_eq!(form(server.port, "/signin", RIGHT).status, 429);
    for _ in 0..10 {
        assert_eq!(change("not it").status, 400);
    }
    let refused = change("a good password");
    assert_eq!(refused.status, 429);
    assert!(refused.body.contains("\"error\":\"too many wrong passwords"), "{}", refused.body);
    assert!(retry_after(&refused).is_some(), "{}", refused.headers);
    // What needs no password goes on working.
    let renamed =
        ask(server.port, "POST", "/account/me", &[cookie(&session)], Some(("application/json", "{\"name\":\"D\"}")));
    assert_eq!(renamed.status, 200, "{}", renamed.body);
}

#[test]
fn a_reset_link_lets_someone_held_back_in() {
    let _shared = shared();
    let server = start(4820, "reset_clears");
    let session = join_admin(&server);
    for _ in 0..10 {
        form(server.port, "/signin", WRONG);
    }
    assert_eq!(form(server.port, "/signin", RIGHT).status, 429);
    let reset = ask(
        server.port,
        "POST",
        "/account/invite",
        &[cookie(&session)],
        Some(("application/json", "{\"reset\":\"ap31\"}")),
    );
    let link = reset.body.split("\"link\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let renewed = form(server.port, "/join", &format!("invite={}&password=a+newer+password", invite_token(&link)));
    assert_eq!(renewed.status, 303);
    assert_eq!(form(server.port, "/signin", "username=ap31&password=a+newer+password").status, 303);
}
