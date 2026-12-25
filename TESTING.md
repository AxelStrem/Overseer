# Testing Guide

## The two suites

Overseer is tested from both sides of the Tauri IPC boundary:

- **Rust** (`src-tauri/`) — the language core: parser, resolver, formula evaluator,
  actions, and the serializer. Unit tests live beside the code they cover; the
  cross-cutting ones live in `src-tauri/tests/it/`, one module a file, built together as
  the one test binary `it` so the crate is linked once for all of them.
- **JavaScript** (`tests/`) — the renderer and app shell, run under jsdom with
  Vitest. These drive the real DOM the app builds and assert on what the user
  would see, with the backend stubbed.

`npm test` runs both, builds the desktop app, and prints a combined summary. The build is
there because the desktop binary is gated behind a feature `cargo test` does not turn on -
so the suite once stayed green while the app would not link.

```bash
npm run check         # what the change needs, the slow Rust tests left out
npm run check:full    # the same with the slow ones
npm test              # both suites, and the desktop build
npm run test:js       # Vitest only
npm run test:rust     # the Rust suite, with cargo-nextest
npm run test:rust:watch
npm run test:verbose  # the Rust suite with each test's output shown

cd src-tauri && cargo nextest run --features server <name>        # Rust tests whose name contains <name>
cd src-tauri && cargo nextest run --features server -E 'binary(it)' <file>::  # one file of the integration tests
npx vitest run -c tests/vitest.config.mjs <file>   # single spec
```

The Rust suite runs under [cargo-nextest](https://nexte.st) (`brew install cargo-nextest`, or
`cargo install cargo-nextest --locked`): every test in a process of its own, so nothing a test
leaves in the process reaches another, and the tests that need the process alone run side by
side. `cargo test` still runs the same tests, a binary at a time.

VS Code: Command Palette → "Tasks: Run Task" → "Test: Run All Tests".

### Which tests a change needs

`npm run check` while working, `npm run check:full` once when the change is done. Both read from git
which files changed - the uncommitted work, new files included, or the last commit when there is
none - and run the suite of each side that reads them, one after the other: Rust, the page's, both,
or neither for a change to a document such as `README.md`. They differ in the Rust tests:

- `check` runs the quick set, which leaves out the tests that take over 2 s. The set is the `quick`
  profile in `src-tauri/.config/nextest.toml`; a test that has grown slow is added there.
- `check:full` runs every one. After a change to `src/` alone it runs the few Rust tests that read
  the page's sources, which `check` only mentions.

```bash
npm run check -- --since master    # everything changed since the branch left master
npm run check -- --rust            # the Rust suite, whatever changed; --page for the page's
```

With the tests built, a side takes about a minute; building Rust after an edit comes on top. Before
the build it runs `npm run prune` (see "Old builds" in [DEVELOPMENT.md](DEVELOPMENT.md)), so now and
then that build is a long one. It stops and says `npm ci` when `node_modules` is not what
`package-lock.json` says. Without cargo-nextest it falls back to `cargo test`, which has no quick set.

Which paths each suite reads is listed in `scripts/check.mjs`. A test that begins to read a file from
the other side needs that file there. CI runs everything on every push, whatever changed.

Under `cargo test` the modules of `it` run on threads of one process, and share what the crate keeps for the
whole process: the snapshots of every parse, the documents it holds worked out, the view state,
the folder of the current document, the overrides of its caches. Every test holds
`common::PROCESS`: alone, with `common::serial()`, when it sets or resets any of that or relies on
nobody else touching it, and beside the others, with `common::shared()`, otherwise - so a
`SourceRegistry::reset` never lands in the middle of another test's save. A new test takes one of
the two as its first line. A file that cannot share a process at all - it counts what the caches hold, sets
an environment variable the crate reads on every call, or changes the working directory - stays
a binary of its own beside `it/`, run with `cargo test --test <file>`.

## How the JS specs talk to the backend

`@tauri-apps/api` reaches the backend through `window.__TAURI_INTERNALS__`, which
does not exist under jsdom. Two mechanisms cover that:

- Specs that assert on backend calls install their own mock:
  `vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))`, then drive
  `invoke.mockImplementation(...)` to play the role of the Rust side.
- Specs that only exercise UI behaviour rely on the shared bridge in
  `tests/helpers/tauri-bridge.js`, installed globally by
  `tests/setup-tauri-internals.js`, which makes an unmocked `invoke` resolve
  quietly instead of throwing.

`bootstrapMinimalDom()` swaps in a fresh JSDOM instance, so it re-installs the
bridge itself. If you build a window some other way, install the bridge on it.

Import `invoke` from `@tauri-apps/api/core`. The Tauri v1 path
(`@tauri-apps/api/tauri`) no longer resolves, and a spec that mocks it silently
fails to intercept anything.

## The JS specs share their workers

Starting jsdom takes far longer than most specs do, so spec files run one after another in the same
few workers, each worker with one window. Before each file `tests/setup-tauri-internals.js` puts
the page back as the worker first had it (`tests/helpers/page_as_new.js`):

- mocks, spies, stubbed globals and fake timers are undone, and the modules in `src/` are loaded
  anew, so that a file's `vi.mock` is the one they get;
- properties put on the window, `document`, `navigator` and the common DOM prototypes are taken
  off, or given their old value;
- listeners on the window and `document`, and timers, are removed;
- storage, the address, the head, the body and their attributes are cleared.

Two things it cannot undo: work a file started and did not wait for, which may finish during the
next one, and a change to a prototype it does not name - add that one to its list. A property a
spec defines on the window needs `configurable: true`, or the next file stops with its name.

A test that fails only now and then may depend on which files ran before it. Shuffle them to find
out, and give the seed it prints to see the same order again:

```bash
npx vitest run -c tests/vitest.config.mjs --sequence.shuffle.files --sequence.seed=7
npx vitest run -c tests/vitest.config.mjs --isolate   # each file alone: does it pass then?
```

## Fixtures

Serializer and round-trip tests read `.os` documents from two places, and the
distinction matters:

- **`examples/`** holds live user data that changes whenever the app is used.
  Only assertions that hold for *any* content may read it — for example
  `exercise_round_trip_preserves_text`, which asserts that an untouched
  parse → resolve → serialize returns the file byte-for-byte, whatever it contains.
- **`src-tauri/tests/fixtures/`** holds frozen documents. Anything that targets a
  specific node, line, or value belongs here, because an assertion anchored to
  live data breaks the next time the user edits their document rather than when
  the code regresses.

`src-tauri/tests/fixtures/serializer/` is auto-discovered by
`serializer_golden.rs`; every `.os` file dropped there joins the golden corpus.
Fixtures for a single test go directly in `fixtures/`.

### The writer's golden texts

An untouched save mostly gives back the text as it was read, so the round trip
alone leaves the part of the writer that rebuilds a node from its value nearly
unexercised. `the_writer_rebuilds_every_example_the_same_way.rs` loads every
`.os` file under `examples/` and `library/` with the clock held at one moment,
gives every plain field a new value of its type, appends an entry to every list
and removes its first, saves, and compares the text with
`src-tauri/tests/fixtures/writer_golden/<path with / as __>.os`. A missing text
is written the first time. A change to the writer that changes one shows up as
the first line that differs; read it, and when the difference is meant, write
them afresh:

```bash
UPDATE_GOLDEN=1 cargo test --test it the_writer_rebuilds
```

Editing or adding an example changes its golden text too, so the same command
follows such an edit; the diff of the golden is then the example's own.

### Your own documents

`real_documents_round_trip.rs` also round-trips documents that are not in the
repository - the ones a person actually keeps, which a parser or serializer change
can damage in ways no example shows. It reads every `.os` file at the top of each
folder named in `OVERSEER_REAL_DOCS`, separated as in `PATH` (`;` on Windows, `:`
elsewhere):

```bash
OVERSEER_REAL_DOCS="E:/docs;E:/docs/projects" cargo test --test it real_documents_round_trip:: -- --nocapture
```

Without it the test prints that no folders were named and passes; the examples and
the library are round-tripped either way.

## Recording known bugs

A reproducible bug that is not being fixed yet is worth a test marked
`#[ignore = "known bug: ..."]`, describing the observed behaviour. It stays out
of the red, documents the defect precisely, and turns into the regression test
by deleting one line. See `src-tauri/tests/it/comment_trivia.rs`.

On the JS side the equivalent is `it.skip` with a description of the expected
outcome — see `tests/weight_tracker_amount_calories_total_ui_bug.spec.js`.

## In the real page

The specs draw with jsdom against a fake backend, which has no layout and no real server. What a
person will see - a layout, a press and what it writes - is checked in the real page as well,
with `scripts/preview.mjs` (see "Seeing a document" in `DEVELOPMENT.md`).

## Speed and memory

A change made for speed or memory is measured before and after it with `scripts/bench.mjs`, the
same way each time. It is slow, and is part of neither suite. It needs the release server:

```bash
cd src-tauri && cargo build --release --features server --bin overseer-server && cd ..
node scripts/bench.mjs --out before.json          # on the code before the change
node scripts/bench.mjs --compare before.json      # after it: each number beside its change
```

It works on a copy of its documents: a project tracker it generates from the library's template,
the same on every run (`--items` open items and `--history` finished ones in weekly parts, each
with a long conversation), a generated diary of three years of days, and the largest examples.
`--shape real` makes the tracker the shape a live one takes under an agent loop: few open items,
hundreds of finished ones in a dozen weeks with the latest the fullest, and comments of a few
kilobytes each. On each document it times a cold open, on a server just started with an empty
disk cache, as the median of five servers; the same open as the page makes it, its tabs not
shown sent as stubs, on servers of its own; an open after a restart, with the disk cache left by
those; and a warm open. It gives the size of both answers, and what the server's memory line
says after the cold open: the heap, its peak during the open, the process, and what the
document cache kept of the document. In a tracker it also times a comment appended, a stage
moved as the page moves it, and a comment's text saved, each taken back by another write before
the next - and a text saved right after an undo, which works the document out again.
`node scripts/bench.mjs --help` says what each column measures.

The page's share - drawing what it was sent, and showing a tab it was sent as a stub - is timed
in a real browser by `node scripts/preview.mjs <doc.os> --script scripts/preview_timing.mjs`. It
gives how long the main thread stays busy after each open and each tab, and every request the page
made meanwhile with its time and size, so what is the server's and what is the page's can be told
apart.

Where that drawing goes is `scripts/preview_profile.mjs`, run the same way. It turns on the
page's profile flag (`localStorage.overseerProfile`, `src/profile.js`) and opens the document again
several times. It gives each `renderNode` call's own time, without the nodes drawn inside it, added
up by node kind. It also takes a CPU profile of the open over the DevTools protocol, grouped by the
source file under `src/` that defines each function, and by function. Under the flag the page's
console also names its phases. Without the flag, none of this runs.

`--docs DIR` adds every document directly in `DIR`, with the folder copied around it. To measure
a live tracker, fetch it with `GET /v1/source` (see `API.md`) into `DIR` under its own name. Then
fetch each file its answer's `parts` names into `DIR/<name>.parts/<list>/`, and the definition its
text mounts beside it.

Where the memory goes is `tests/where_a_worked_out_documents_memory_goes.rs`. It is ignored, and
it prints rather than asserts. It opens each document it is given under an allocator that counts
every byte. It gives the peak of each phase of the open, and breaks the worked-out tree down by
kind: the node's fields and how many nodes set each, parameter slots, keys and values, the
marks the parameters hold beside their slots, the engine's own `_...` parameters in slots by what
they are for, snapshots, and identical subtrees. It breaks
the dependency graph down by its paths. It says how many nodes were read from a place of their own
and what a copy of the tree costs - bytes, blocks, time - as it is, and with the writer's
records or the children held another way. It then opens the document a second time as a request
does, and measures what the document cache keeps, the frames, the source registry, and the JSON
the page is sent, the `serde_json::Value` of it included, each as what goes when it is let go of.
Run it in release, on a copy:

```bash
OVERSEER_TREESIZE_DOC="copy/generated/tracker.os;copy/projects/project.os" \
    cargo test --release --test where_a_worked_out_documents_memory_goes -- --ignored --nocapture
```

`bench.mjs --keep` leaves the generated tracker in place to give it.

The writes have a budget in the Rust suite too:
`tests/it/a_write_to_a_large_tracker_stays_within_its_budget.rs` counts how many times each write
works a tracker out whole, the passes it takes and the parts it parses, against what they cost
when it was written. A regression in the incremental path fails it, where the benchmark would
only show it as slower. A change that lowers a count lowers the budget with it.

## Continuous integration

`.github/workflows/ci.yml` runs on every push to `master` and every pull request. It runs both suites
on Windows and Linux - `cargo nextest run --features server --no-fail-fast` in `src-tauri`, then
the page's specs - and checks that the desktop app still compiles on Linux. macOS is left out of
both for now, its lines commented out in the workflow. Windows is left out of the desktop check
because its build needs the WebView2 runtime, which isn't in the repository.
The checkout keeps line endings as committed (`core.autocrlf false`), because the serializer
tests compare bytes.

The tests need no system packages: the webview stack comes in only with the `desktop` feature.
On Linux, the desktop app itself needs, on Ubuntu:

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
    librsvg2-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev libxdo-dev libssl-dev build-essential
```

## Notes

- Serializer tests assert on exact bytes, including newline style. The golden
  corpus deliberately contains a CRLF fixture; do not normalize line endings
  when editing fixtures.
- Layout resolution alternates by depth: a node with no explicit `layout` takes
  the opposite of its parent, and a root node defaults to horizontal. Expected
  values in layout tests follow from that rule rather than from a fixed default.
