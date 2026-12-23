use overseer::link_preview::{public, read_page, Options, Preview, Previews};
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn page(url: &str) -> reqwest::Url {
    reqwest::Url::parse(url).unwrap()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn only_public_addresses_are_read() {
    for refused in [
        "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1",
        "0.0.0.0", "224.0.0.1", "255.255.255.255", "198.18.0.1",
        "::1", "::", "fc00::1", "fd12::1", "fe80::1", "ff02::1",
        "::ffff:127.0.0.1", "::ffff:192.168.0.1", "64:ff9b::a00:1",
        "64:ff9b:1::a00:1", "2002:a00:1::1", "2001:0:a00:1::1",
    ] {
        assert!(!public(ip(refused)), "{} should be refused", refused);
    }
    for allowed in ["8.8.8.8", "93.184.215.14", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
        assert!(public(ip(allowed)), "{} should be read", allowed);
    }
}

#[test]
fn a_pages_og_tags_give_its_title_and_picture() {
    let html = r#"<html><head><title>Plain</title>
        <meta property="og:title" content="Life Is Beautiful &amp; more &#x2B50;">
        <meta content='/poster.jpg' property='og:image'/>
        </head></html>"#;
    let (title, image) = read_page(html, &page("https://example.com/title/tt1/"));
    assert_eq!(title.as_deref(), Some("Life Is Beautiful & more \u{2B50}"));
    assert_eq!(image.as_deref(), Some("https://example.com/poster.jpg"));
}

#[test]
fn without_og_tags_the_twitter_ones_and_the_title_are_read() {
    let html = "<head><TITLE>\n  A   page\n</TITLE><meta name=\"twitter:image\" content=\"https://img.example.com/a.png\"></head>";
    let (title, image) = read_page(html, &page("https://example.com/"));
    assert_eq!(title.as_deref(), Some("A page"));
    assert_eq!(image.as_deref(), Some("https://img.example.com/a.png"));
}

#[test]
fn a_picture_that_is_not_http_is_left_out() {
    let html = r#"<meta property="og:image" content="javascript:alert(1)"><meta property="og:title" content="T">"#;
    let (title, image) = read_page(html, &page("https://example.com/"));
    assert_eq!(title.as_deref(), Some("T"));
    assert_eq!(image, None);
}

/// A server on this machine answering every request with what `answer` gives for its path, and
/// counting the requests.
fn serve(runtime: &tokio::runtime::Runtime, answer: fn(&str, u16) -> String) -> (u16, Arc<AtomicUsize>) {
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    runtime.spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let counted = counted.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 8192];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                counted.fetch_add(1, Ordering::SeqCst);
                let _ = socket.write_all(answer(&path, port).as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (port, asked)
}

fn html(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

fn redirect(to: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", to)
}

fn site(path: &str, port: u16) -> String {
    match path {
        "/movie" => html(r#"<head><meta property="og:title" content="A Movie"><meta property="og:image" content="/p.jpg"></head>"#),
        "/moved" => redirect(&format!("http://127.0.0.1:{}/movie", port)),
        "/inside" => redirect("http://10.0.0.1/"),
        "/metadata" => redirect("http://169.254.169.254/latest/"),
        "/picture" => "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 3\r\nConnection: close\r\n\r\nPNG".into(),
        "/loop" => redirect("/loop"),
        _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    }
}

fn this_machine(file: Option<std::path::PathBuf>) -> Previews {
    Previews::new(Options { file, allow_loopback: true })
}

#[test]
fn a_page_is_read_once_and_then_kept() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, asked) = serve(&runtime, site);
    let previews = this_machine(None);
    let url = format!("http://127.0.0.1:{}/movie", port);
    let first = runtime.block_on(previews.preview(&url));
    assert_eq!(
        first,
        Some(Preview {
            url: url.clone(),
            title: Some("A Movie".into()),
            image: Some(format!("http://127.0.0.1:{}/p.jpg", port)),
        })
    );
    assert_eq!(runtime.block_on(previews.preview(&url)), first);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_redirect_is_followed_and_its_picture_is_made_whole_against_where_it_landed() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = serve(&runtime, site);
    let previews = this_machine(None);
    let read = runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/moved", port))).unwrap();
    assert_eq!(read.title.as_deref(), Some("A Movie"));
    assert_eq!(read.image, Some(format!("http://127.0.0.1:{}/p.jpg", port)));
}

#[test]
fn a_redirect_into_a_private_network_is_not_followed() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = serve(&runtime, site);
    let previews = this_machine(None);
    assert_eq!(runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/inside", port))), None);
    assert_eq!(runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/metadata", port))), None);
}

#[test]
fn endless_redirects_and_what_is_not_a_page_give_no_preview() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = serve(&runtime, site);
    let previews = this_machine(None);
    assert_eq!(runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/loop", port))), None);
    assert_eq!(runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/picture", port))), None);
    assert_eq!(runtime.block_on(previews.preview(&format!("http://127.0.0.1:{}/missing", port))), None);
}

#[test]
fn this_machine_and_other_schemes_are_never_asked() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, asked) = serve(&runtime, site);
    let previews = Previews::new(Options::default());
    for url in [
        format!("http://127.0.0.1:{}/movie", port),
        format!("http://localhost:{}/movie", port),
        format!("http://[::1]:{}/movie", port),
        format!("http://[::ffff:127.0.0.1]:{}/movie", port),
        "file:///etc/passwd".to_string(),
        "ftp://example.com/".to_string(),
    ] {
        assert_eq!(runtime.block_on(previews.preview(&url)), None, "{}", url);
    }
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn what_was_read_is_kept_in_its_file_and_read_again_once_stale() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, asked) = serve(&runtime, site);
    let folder = std::env::temp_dir().join(format!("overseer_link_previews_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("previews.json");
    let url = format!("http://127.0.0.1:{}/movie", port);

    let read = runtime.block_on(this_machine(Some(file.clone())).preview(&url));
    assert!(read.is_some());
    // Another server started on the same folder finds it kept.
    assert_eq!(runtime.block_on(this_machine(Some(file.clone())).preview(&url)), read);
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    // Read long ago: stale, and read again.
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept[&url]["at"] = serde_json::json!(0);
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    assert_eq!(runtime.block_on(this_machine(Some(file.clone())).preview(&url)), read);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_page_that_could_not_be_read_is_not_asked_again_at_once() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, asked) = serve(&runtime, site);
    let previews = this_machine(None);
    let url = format!("http://127.0.0.1:{}/missing", port);
    assert_eq!(runtime.block_on(previews.preview(&url)), None);
    assert_eq!(runtime.block_on(previews.preview(&url)), None);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
