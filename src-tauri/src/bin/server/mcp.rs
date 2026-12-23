//! The server as an MCP server, at `/mcp`: what lets an agent in any MCP client - Claude Code,
//! VS Code, Cursor - list, read, make and change documents on this server with an account's key,
//! once the server is named in the client's settings.
//!
//! The transport is MCP's "Streamable HTTP" at its simplest: every message is a `POST`, every
//! answer one JSON body, and nothing is kept between requests - no session, no event stream. A
//! tool is a thin call of what the `/v1` routes call, made as the key's account, so it reaches
//! exactly what that account may and writes as the routes write. API.md's "Agents: `/mcp`" says
//! how a client is set up.

use super::{respond, Caller, Service};
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::Extension;
use overseer::server::{Expect, RequestError};
use serde_json::{json, Value};

/// The versions of the protocol this server answers in, oldest first. A client asking for one of
/// them is answered in it; any other, in the newest.
const PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2025-06-18", "2025-11-25"];

/// What an agent is told when it first connects, before it has called anything.
const INSTRUCTIONS: &str = "This is an Overseer server. Overseer documents (.os files) are plain-text trees of \
fields, lists, formulas and buttons that the server draws as pages. Before writing or changing a document, \
call `guide` and read it: it teaches the language in a page. Documents are named by their path, such as \
`projects/plan.os`; a name without a person's folder in front is in the key's own account's folder. \
`create_document` never writes over a document that is there; to change a document's text, `read_source` \
it and `replace_source` with the version read. Values are written with their type, as {\"String\": \"milk\"}, \
{\"Integer\": 2}, {\"Float\": 2.5}, {\"Boolean\": true}, {\"Date\": \"2026-10-18\"}.";

const GUIDE: &str = include_str!("../../../../AGENTS.md");
const REFERENCE: &str = include_str!("../../../../.claude/skills/overseer-documents/reference.md");
const SYNTAX: &str = include_str!("../../../../overseer_syntax_specification.md");
const API: &str = include_str!("../../../../API.md");

/// One message of JSON-RPC, as much of it as is read here.
#[derive(serde::Deserialize)]
struct Message {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Value,
}

fn answer(id: Value, result: Value) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn failure(id: Value, code: i64, message: &str) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })).into_response()
}

fn refused_with(status: StatusCode, said: &str) -> Response {
    (status, Json(json!({ "error": said }))).into_response()
}

/// Whether a request that says where it comes from comes from this server's own pages.
///
/// A web page anywhere can make a browser post to a server on the browser's own machine; MCP asks a
/// server to refuse any `Origin` it does not expect. Agents' clients send none. A page that makes
/// its own name point here has an `Origin` that matches, and is refused by its `Host` instead - see
/// `require_known_host`.
fn from_here(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let origin_host = origin.split_once("://").map(|(_, rest)| rest).unwrap_or(origin).trim_end_matches('/');
    let said = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim);
    // Behind a proxy the address the browser used is the forwarded one.
    [said("x-forwarded-host"), said(header::HOST.as_str())]
        .into_iter()
        .flatten()
        .any(|host| host.eq_ignore_ascii_case(origin_host))
}

/// `GET /mcp`: a server with no event stream to offer answers this, as the transport allows.
pub async fn no_stream() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response()
}

/// `POST /mcp`: one JSON-RPC message, answered at once.
pub async fn serve(
    State(service): State<Service>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !from_here(&headers) {
        return refused_with(StatusCode::FORBIDDEN, "requests from other sites are not taken here");
    }
    match &caller {
        Caller::Person(_) => {}
        // The server's own token stands for no one, and is not to be handed to an agent: on a
        // server that keeps accounts, an agent works with a key of its person's account. A server
        // with none has no keys to give, and whoever reaches it may do anything already.
        Caller::Service if service.accounts.is_none() => {}
        Caller::Service => {
            return refused_with(
                StatusCode::FORBIDDEN,
                "use a key of an account (Authorization: Bearer osk_...), not the server's token",
            )
        }
        Caller::Stranger | Caller::Visitor => {
            return refused_with(StatusCode::UNAUTHORIZED, "a key is required: Authorization: Bearer osk_...")
        }
    }
    let message: Value = match serde_json::from_slice(&body) {
        Ok(message) => message,
        Err(_) => return failure(Value::Null, -32700, "the body is not JSON"),
    };
    if message.is_array() {
        return failure(Value::Null, -32600, "batches are not taken; send one message at a time");
    }
    let Ok(message) = serde_json::from_value::<Message>(message) else {
        return failure(Value::Null, -32600, "not a JSON-RPC request");
    };
    let Some(method) = message.method else {
        // A client's answer to something asked of it; nothing is ever asked, so nothing to do.
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(id) = message.id else {
        // A notification, `notifications/initialized` among them: heard, and nothing to say.
        return StatusCode::ACCEPTED.into_response();
    };
    match method.as_str() {
        "initialize" => {
            let asked = message.params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(PROTOCOL_VERSIONS.last().unwrap());
            answer(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "overseer", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => answer(id, json!({})),
        "tools/list" => answer(id, json!({ "tools": tools() })),
        "tools/call" => {
            let Some(name) = message.params.get("name").and_then(Value::as_str) else {
                return failure(id, -32602, "say which tool, as 'name'");
            };
            let arguments = message.params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !tools().iter().any(|t| t["name"] == name) {
                return failure(id, -32602, &format!("there is no tool named '{}'", name));
            }
            let result = match call(&service, &caller, name, arguments).await {
                Ok(content) => json!({ "content": content, "isError": false }),
                Err(said) => json!({ "content": [text(said)], "isError": true }),
            };
            answer(id, result)
        }
        _ => failure(id, -32601, &format!("'{}' is not a method this server knows", method)),
    }
}

fn text(said: impl Into<String>) -> Value {
    json!({ "type": "text", "text": said.into() })
}

fn as_json(value: &impl serde::Serialize) -> Result<Vec<Value>, String> {
    serde_json::to_string(value).map(|s| vec![text(s)]).map_err(|e| format!("could not encode the answer: {}", e))
}

/// A refusal as the routes word it, which never names a path on disk.
fn said(error: RequestError) -> String {
    let (_, Json(body)) = respond(error);
    body["error"].as_str().unwrap_or("it went wrong").to_string()
}

fn string_arg(arguments: &Value, name: &str) -> Result<String, String> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("'{}' is required, as a string", name))
}

fn optional_arg<T: serde::de::DeserializeOwned + Default>(arguments: &Value, name: &str) -> Result<T, String> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| format!("'{}' is not right: {}", name, e)),
    }
}

/// Runs `work` on the document root as the caller, off the async threads, as the routes do.
async fn as_caller<T: Send + 'static>(
    service: &Service,
    caller: &Caller,
    work: impl FnOnce(&overseer::server::DocumentRoot) -> Result<T, RequestError> + Send + 'static,
) -> Result<T, String> {
    let documents = service.documents.clone();
    let asker = caller.asker();
    tokio::task::spawn_blocking(move || documents.as_asker(asker, || work(&documents)))
        .await
        .map_err(|e| format!("the tool panicked: {}", e))?
        .map_err(said)
}

async fn call(service: &Service, caller: &Caller, name: &str, arguments: Value) -> Result<Vec<Value>, String> {
    let a = &arguments;
    match name {
        "whoami" => match caller {
            Caller::Person(user) => as_json(&super::account_json(user)),
            _ => as_json(&json!({ "username": null, "note": "this server keeps no accounts" })),
        },
        "list_documents" => as_json(&as_caller(service, caller, |d| Ok(d.listing())).await?),
        "read_source" => {
            let document = string_arg(a, "document")?;
            let source = as_caller(service, caller, move |d| d.source(&document)).await?;
            // The text goes as itself, not escaped inside JSON, for an agent to read as written.
            let mut about = json!(source);
            let text_of = about.as_object_mut().and_then(|o| o.remove("text"));
            let body = text_of.as_ref().and_then(Value::as_str).unwrap_or("").to_string();
            Ok(vec![text(about.to_string()), text(body)])
        }
        "create_document" | "replace_source" => {
            let document = string_arg(a, "document")?;
            let source = string_arg(a, "source")?;
            let expect = if name == "create_document" {
                Expect::Absent
            } else {
                Expect::Version(vec![string_arg(a, "version")?])
            };
            as_json(&as_caller(service, caller, move |d| d.put_source(&document, &source, expect)).await?)
        }
        "read_node" => {
            let (document, address) = (string_arg(a, "document")?, string_arg(a, "address")?);
            as_json(&as_caller(service, caller, move |d| d.read_at(&document, &address)).await?)
        }
        "search" => {
            let (document, list, text) = (string_arg(a, "document")?, string_arg(a, "list")?, string_arg(a, "text")?);
            let by: Option<String> = optional_arg(a, "by")?;
            let limit: Option<usize> = optional_arg(a, "limit")?;
            as_json(&as_caller(service, caller, move |d| d.search(&document, &list, &text, by.as_deref(), limit)).await?)
        }
        "set_value" => {
            let (document, address) = (string_arg(a, "document")?, string_arg(a, "address")?);
            let value: overseer::types::OverseerValue = serde_json::from_value(
                a.get("value").cloned().ok_or("'value' is required, with its type: {\"String\": \"milk\"}")?,
            )
            .map_err(|_| "'value' goes with its type: {\"String\": \"milk\"}, {\"Integer\": 2}".to_string())?;
            as_json(&as_caller(service, caller, move |d| d.set_at(&document, &address, value)).await?)
        }
        "append" => {
            let (document, list) = (string_arg(a, "document")?, string_arg(a, "list")?);
            let fields: std::collections::HashMap<String, overseer::types::OverseerValue> = optional_arg(a, "fields")?;
            let with: Option<String> = optional_arg(a, "with")?;
            as_json(
                &as_caller(service, caller, move |d| d.append_at_with(&document, &list, &fields, with.as_deref()))
                    .await?,
            )
        }
        "remove" => {
            let (document, address) = (string_arg(a, "document")?, string_arg(a, "address")?);
            let expect: std::collections::HashMap<String, overseer::types::OverseerValue> = optional_arg(a, "expect")?;
            as_json(&as_caller(service, caller, move |d| d.remove_at(&document, &address, &expect)).await?)
        }
        "press" => {
            let (document, address) = (string_arg(a, "document")?, string_arg(a, "address")?);
            let event = optional_arg::<Option<String>>(a, "event")?.unwrap_or_else(|| "click".to_string());
            as_json(&as_caller(service, caller, move |d| d.run_event(&document, &address, &event)).await?)
        }
        "undo" => {
            let document = string_arg(a, "document")?;
            as_json(&as_caller(service, caller, move |d| d.undo(&document)).await?)
        }
        "put_file" => {
            use base64::Engine;
            let (document, path) = (string_arg(a, "document")?, string_arg(a, "path")?);
            let bytes = match (a.get("text").and_then(Value::as_str), a.get("base64").and_then(Value::as_str)) {
                (Some(text), None) => text.as_bytes().to_vec(),
                (None, Some(encoded)) => base64::engine::general_purpose::STANDARD
                    .decode(encoded.trim())
                    .map_err(|_| "'base64' is not base64".to_string())?,
                _ => return Err("give the file as 'text' or as 'base64', one of them".into()),
            };
            let sha256 = super::sha256_of(&bytes);
            let kept = path.clone();
            as_caller(service, caller, move |d| d.keep_file(&document, &path, &bytes)).await?;
            as_json(&json!({ "path": kept, "sha256": sha256 }))
        }
        "guide" => {
            let topic: Option<String> = optional_arg(a, "topic")?;
            let said = match topic.as_deref().unwrap_or("guide") {
                "guide" => GUIDE,
                "reference" => REFERENCE,
                "syntax" => SYNTAX,
                "api" => API,
                other => return Err(format!("there is no topic '{}': guide, reference, syntax or api", other)),
            };
            Ok(vec![text(said)])
        }
        _ => Err(format!("there is no tool named '{}'", name)),
    }
}

fn document_property() -> Value {
    json!({
        "type": "string",
        "description": "The document's name, its path such as `projects/plan.os`; without a person's folder in front, it is in the key's own account's folder."
    })
}

fn address_property(what: &str) -> Value {
    json!({
        "type": "string",
        "description": format!("{}: the names from the document's top node down, joined by `/`; a keyed list's entry is `[key]`, as `tracker/Items/[scan]/stage`. Take addresses from `read_node`'s answers rather than building them.", what)
    })
}

fn values_property(what: &str) -> Value {
    json!({
        "type": "object",
        "description": format!("{}, by field name, each with its type: {{\"title\": {{\"String\": \"milk\"}}, \"amount\": {{\"Integer\": 2}}}}", what),
        "additionalProperties": { "type": "object" }
    })
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

/// Every tool, as `tools/list` describes it.
fn tools() -> Vec<Value> {
    let document = document_property();
    vec![
        tool(
            "guide",
            "How to write Overseer documents. Read it before writing or changing one. Topics: `guide` (the short guide, the default), `reference` (every function, method, action and address form on a page), `syntax` (the whole specification), `api` (the server's HTTP API).",
            json!({ "topic": { "type": "string", "enum": ["guide", "reference", "syntax", "api"] } }),
            &[],
        ),
        tool("whoami", "The account this key acts as.", json!({}), &[]),
        tool(
            "list_documents",
            "Every document this account can reach, by full name, and the same grouped into `mine`, `shared` (by owner) and `public`.",
            json!({}),
            &[],
        ),
        tool(
            "read_source",
            "A document's text as it is written, with its version: first a JSON line saying which document and version, then the text itself.",
            json!({ "document": document }),
            &["document"],
        ),
        tool(
            "create_document",
            "Make a new document from its whole text. It never writes over a document that is there, and refuses text the parser cannot read, naming the lines; nothing is written then.",
            json!({ "document": document, "source": { "type": "string", "description": "The document's whole text." } }),
            &["document", "source"],
        ),
        tool(
            "replace_source",
            "Write a document's whole text in place of what is there, if it is still the version read with `read_source`; otherwise it is refused, and the document is to be read again.",
            json!({
                "document": document,
                "source": { "type": "string", "description": "The document's whole new text." },
                "version": { "type": "string", "description": "The version `read_source` gave." }
            }),
            &["document", "source", "version"],
        ),
        tool(
            "read_node",
            "The node at an address, worked out, with its children and their addresses.",
            json!({ "document": document, "address": address_property("The node") }),
            &["document", "address"],
        ),
        tool(
            "search",
            "The entries of a list that hold a text, closest first: each word of it found, case aside, in the entry's key and its text fields, or in the fields `by` names. Each comes as read_node gives it. Rather than reading a large list whole to find one entry in it.",
            json!({
                "document": document,
                "list": address_property("The list"),
                "text": { "type": "string", "description": "What to look for, as a person would type it: \"chicken wrap\"." },
                "by": { "type": "string", "description": "The fields to look in, comma-separated: \"name, labels\". A list or a div named searches every field under it. Left out, the key and every text field." },
                "limit": { "type": "integer", "description": "How many entries to answer with; 20 if left out, 200 at most. `total` says how many matched in all." }
            }),
            &["document", "list", "text"],
        ),
        tool(
            "set_value",
            "Set a field's value, as a person editing it in the page would. The value goes with its type: {\"String\": \"milk\"}, {\"Integer\": 2}, {\"Float\": 2.5}, {\"Boolean\": true}, {\"Date\": \"2026-10-18\"}, {\"Timestamp\": \"2026-10-18T12:00:00Z\"}.",
            json!({
                "document": document,
                "address": address_property("The field"),
                "value": { "type": "object", "description": "The value with its type, as {\"String\": \"milk\"}." }
            }),
            &["document", "address", "value"],
        ),
        tool(
            "append",
            "Add an entry to a list, made from the list's template with the fields given.",
            json!({
                "document": document,
                "list": address_property("The list"),
                "fields": values_property("The new entry's fields that differ from the template"),
                "with": { "type": "string", "description": "Optional: another entry the new one is made from too, as a document writes it, `Catalog/[apple]`." }
            }),
            &["document", "list"],
        ),
        tool(
            "remove",
            "Remove a list's entry.",
            json!({
                "document": document,
                "address": address_property("The entry"),
                "expect": values_property("Optional: fields the entry must still hold, so a list without a key, whose addresses shift, removes the one meant")
            }),
            &["document", "address"],
        ),
        tool(
            "press",
            "Run what the document says happens on an event of a node - a button's `on click`, say. Nothing more than the document declares can be done this way.",
            json!({
                "document": document,
                "address": address_property("The node"),
                "event": { "type": "string", "description": "The event, `click` when not given." }
            }),
            &["document", "address"],
        ),
        tool(
            "undo",
            "Take back the last write to a document, whoever made it.",
            json!({ "document": document }),
            &["document"],
        ),
        tool(
            "put_file",
            "Keep a file beside a document - an image it shows, a script it names - in place of what was at that path. Give it as `text` or as `base64`.",
            json!({
                "document": document,
                "path": { "type": "string", "description": "Where, beside the document: `images/plan.png`." },
                "text": { "type": "string", "description": "The file, when it is text." },
                "base64": { "type": "string", "description": "The file's bytes in base64, when it is not." }
            }),
            &["document", "path"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(), value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn a_request_without_an_origin_or_from_the_servers_own_host_is_taken() {
        assert!(from_here(&with(&[("host", "my.server")])));
        assert!(from_here(&with(&[("host", "my.server:4747"), ("origin", "http://my.server:4747")])));
        assert!(from_here(&with(&[("host", "127.0.0.1:4747"), ("x-forwarded-host", "my.server"), ("origin", "https://my.server")])));
    }

    #[test]
    fn a_request_from_another_site_is_not() {
        assert!(!from_here(&with(&[("host", "127.0.0.1:4747"), ("origin", "https://evil.example")])));
        assert!(!from_here(&with(&[("host", "my.server"), ("origin", "null")])));
    }
}
