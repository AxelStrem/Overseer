# Overseer

Personal data kept in plain text, in files you own, described by a small language.

A document is a `.os` file. It says what the data is, how it is laid out, what is computed from
it and what the buttons do — all in one place, all human-readable, all in your working copy.
There is no database and no service in the middle.

```
tab tracker (label="Today", mutable=true) {
    list History (entry=<Day>, key="day", window=3, sort-by=$(|x| 0 - millis_since_epoch(x/day))) { }

    div Day (layout="horizontal", spacing=6) {
        timestamp day (format="date") = "2026-01-01T00:00:00Z"
        float calories (format="trim") = 0
        float share (label="of goal") = $(calories / 2000 * 100)
    }
}
```

## Two ways to run it

**As a desktop app.** Tauri wraps the renderer and the resolver in one window.

```bash
npm install
npm run tauri:dev
```

**As a server.** The same resolver over HTTP, so something other than a person can read and
write the documents — which is what the companion bot does.

```bash
npm run server                                   # or, directly:
cargo run --features server --bin overseer-server -- --root <documents>
```

It binds to loopback unless told otherwise. Reachable from outside, it refuses to start without
`OVERSEER_TOKEN` — a document set is someone's diary, and an open port is an open diary — unless
`--open` says that everyone who can reach it may read it, as on a home network.
[DEPLOYING.md](DEPLOYING.md) covers a home server, a hosting service and the image in
`Dockerfile`, lists every setting, and says how to run a sync or a bot beside the server without
making it part of Overseer.

## Agents

The server is an MCP server too, at `/mcp`, so an agent in Claude Code, VS Code, Cursor or any
other MCP client can make, read and change documents on it. Tell the client once where the server
is and which key to use — a key of your account, made in the page under the account drawer's Keys:

```bash
claude mcp add --scope user --transport http home https://my.server/mcp \
    --header "Authorization: Bearer osk_..."
```

After that a prompt such as "make a reading list on my home server" is enough: the agent reads the
language guide from the server, writes the document and makes it in your folder, with your key's
access and nothing more. For several servers, add one entry each — `home`, `friend` — with its own
key, and name the server in the prompt. [API.md](API.md#agents-mcp) has the setup for VS Code and
Cursor, clients that take only local servers, and what each tool does.

## The language

Nodes are typed and nest. Containers are `tab`, `div` and `list`; values are `string`, `int`,
`float`, `bool` and `timestamp`; the rest draw or do something — `text`, `button`, `chart`,
`plot`, `image`, `tags`, `textbox`, `timer`, `checkbox`, `mount`.

Four ideas carry most of the weight:

- **Templates.** A `div` declared with a name becomes the shape of a list's entries, and each
  entry says only what differs from it.
- **Formulas.** `$(...)` computes a value from others, addressed by path. `..` walks up until it
  finds the name, so moving a field between wrappers does not break what reads it.
- **Actions.** A `button` holds `on click { append ... }` or `remove`, so a document changes
  itself without anything outside it knowing its shape.
- **Mounts.** `mount` pulls another document in, so a catalogue can be shared between documents
  that each keep their own history.

[overseer_syntax_specification.md](overseer_syntax_specification.md) is the reference.

## Where things are

| | |
| --- | --- |
| `src/` | the renderer: DOM, charts, styling |
| `src-tauri/src/` | the language: parser, resolver, formula evaluator, actions, serializer |
| `src-tauri/src/bin/server.rs` | the HTTP server |
| `library/` | templates that ship with Overseer, which any document can inherit |
| `examples/` | sample documents to read and copy, several of which the tests resolve |
| `tests/`, `src-tauri/tests/` | the two suites |

## Testing

```bash
npm run check     # the tests your change needs
npm test          # both suites, and a desktop build that must link
npm run test:js   # the renderer, under jsdom
npm run test:rust # the language core
```

See [TESTING.md](TESTING.md). The one rule worth knowing up front: a save must give back the
bytes it was given, and several real documents are checked that way, because a document that
reformats itself on the first button press is a diff nobody can review.

## Reading further

- [AGENTS.md](AGENTS.md) — a short guide to the language for agents, and how to see a document
- [.claude/skills/overseer-documents](.claude/skills/overseer-documents) — the same as a Claude skill, with a quick reference and the specification, to copy wherever `.os` files are worked on
- [.claude/skills/overseer-new-tracker](.claude/skills/overseer-new-tracker) — a Claude skill that starts a project tracker for a repository on an Overseer server
- [.claude/skills/overseer-new-server](.claude/skills/overseer-new-server) — a Claude skill that stands up a server for people and AgentLoop, and checks one already running
- [overseer_syntax_specification.md](overseer_syntax_specification.md) — the DSL, node by node
- [technical_architecture.md](technical_architecture.md) — how a document becomes a screen
- [API.md](API.md) — reading and writing documents over the server, and agents working it over MCP
- [DEPLOYING.md](DEPLOYING.md) — the desktop app, a home server, a hosted one, workloads beside the server, and their settings
- [DEVELOPMENT.md](DEVELOPMENT.md) — toolchain, debug builds, WebView2
- [product_description.md](product_description.md) — what this is for, written before it existed

## Icons

The icon library is gathered at build time (`src/icons/library.mjs`, run from `vite.config.js`)
into `dist/icons/`, one SVG per name. It holds Overseer's own icons in `src/icons/` (their shapes
adapted from Lucide's), and the icons of [Lucide](https://lucide.dev) (ISC licence, copyright Lucide
Contributors) and [Tabler Icons](https://tabler.io/icons) (MIT licence, copyright Paweł Kuna).
Their licence texts are copied into `dist/icons/LICENSES/` with them. A document draws one by a
button's `icon=`, or anywhere in its text as `<icon=name>`.
