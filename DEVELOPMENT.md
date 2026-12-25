# Development

## What you need

- **Rust** — [rustup.rs](https://rustup.rs/). On Windows this also wants the MSVC build tools,
  which the rustup installer offers to fetch.
- **Node 24**, or 22.13 and later in 22 — [nodejs.org](https://nodejs.org/).

Nothing else is installed globally. The Tauri CLI comes from `package.json`, and cargo fetches
the Rust dependencies on the first build.

```bash
npm install
```

## Running it

```bash
npm run tauri:dev            # the desktop app
npm run tauri:dev:release    # the same, optimised - worth it on a large document
npm run server               # the HTTP server instead, on 127.0.0.1:4747
npm run dev                  # the renderer alone under Vite, with no backend
```

The two halves are separate cargo features, and neither is on by default: `desktop` pulls in
Tauri, `server` pulls in axum. `cargo build` with neither builds the library and is what the
tests use.

## Seeing a document

`scripts/preview.mjs` shows a document as the page draws it, for whoever is designing one
without a window to look at - an agent, or a script. It copies the document's folder to a
temporary directory, serves the copy with the release server and the built page, opens it in
a headless Chrome or Edge, and deletes the copy afterwards, so nothing it presses reaches the
real file. It needs both built first:

```bash
npm run build
cd src-tauri && cargo build --release --features server --bin overseer-server && cd ..
node scripts/preview.mjs examples/projects/project.os            # a screenshot of the whole document
node scripts/preview.mjs examples/projects/project.os --mobile   # the same, at a phone's width
node scripts/preview.mjs examples/projects/project.os --script scripts/preview_example.mjs
```

On its own it saves a screenshot and prints what went wrong while drawing - a template or mount
that could not be had, a formula that failed, what the page threw. With `--script` it runs a
file of steps: screenshots of the whole page or of one node, presses, typing, picks and tabs,
each named by the node's address as a formula names it, and then what the file gained and lost
- what a press really wrote, which is not always what the page shows. `--help` lists the steps;
`scripts/preview_example.mjs` uses most of them. `--root` copies a folder above the document's
own, for a document that reaches files outside it; `--keep` leaves the server running for a
person to open the copy.

## Setting up for AgentLoop

`scripts/agentloop-setup.sh` is the setup script that AgentLoop runs before a loop's first
session on Linux or macOS. The owner copies it into the project's definition as its setup tool.
Without root, it installs these into the folder AgentLoop gives it, `AGENTLOOP_PROJECT_ENV`:
- Rust stable, through rustup;
- Node 24, unless the system already has it;
- a headless Chrome.

It then writes `session-env.txt` there, so every session gets them on its `PATH`, and `CHROME`
points `preview.mjs` at the browser. It skips whatever an earlier run installed. System packages
are not its to install: a C compiler and linker, `curl`, `tar`, and on Linux the libraries Chrome
loads. AgentLoop's image has them all, and the script stops and names any that are missing.
AgentLoop's image has no Node, though: there it comes from the repository's `Brewfile` -
`node@24`, and `cargo-nextest` for the Rust suite - which AgentLoop installs before the script
runs, so the script finds Node on the system and leaves it be. Where
the container allows no unprivileged user namespaces, Chrome finds no sandbox and stops at once;
`preview.mjs` then starts it again with `--no-sandbox`. By hand:

```bash
AGENTLOOP_PROJECT_ENV=$HOME/overseer-env bash scripts/agentloop-setup.sh
```

## Building for release

```bash
npm run tauri:build          # a build you can run
npm run tauri:build:release  # a build to hand to someone, WebView2 bundled
```

## Releasing

A tag `v<version>` publishes a release: the **Release** workflow (`release.yml`) builds the
binaries and the page and publishes them, and `image.yml` pushes the container image. The version
must match `src-tauri/Cargo.toml`.

The quickest way is the button: on GitHub's Actions tab, pick **Release**, press **Run
workflow** on master and choose patch, minor or major. The run raises the version in
`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `package.json` and `package-lock.json`, commits
`release: <version>` to master, tags it, pushes both, starts the image on the tag, and then builds
and publishes the release itself. If master is protected against pushes from Actions, it stops and
says so: allow `github-actions` to push, or give the workflow a token that may. Run workflow with a
tag picked instead of master rebuilds and republishes that tag.

By hand it is the same steps: raise the version in those four files, commit, tag `v<version>`, and
push the commit and the tag; the tag starts both workflows.

## Clippy

```bash
cd src-tauri && cargo clippy --release --features server --all-targets
```

It reports nothing about the code, and a change leaves it so: CI runs it, and a warning fails the run.
The version that counts is the one CI runs it on, the `rust-version` in `src-tauri/Cargo.toml`
(`rustup toolchain install 1.91 --component clippy`, then `cargo +1.91 clippy ...`); a newer one may
report more. Where a lint is wrong for one place,
allow it on that item with a `reason`, never for the whole crate. `rustup component add clippy`
installs it. AgentLoop has it from the `rust` line of the `Brewfile`, which is left unlinked so that
builds stay on rustup's toolchain. There, put `$(brew --prefix rust)/bin` first on `PATH`, and give
`CARGO_TARGET_DIR` a folder of its own, or the two compilers rebuild each other's work.

## Debug logging

Three cargo features, each printing what one stage of the pipeline decided. They are compile-time,
so an ordinary build carries none of it.

```bash
npm run tauri:dev:debug             # all three
npm run tauri:dev:debug-parser      # what the parser read
npm run tauri:dev:debug-resolver    # what templates and inheritance produced
npm run tauri:dev:debug-evaluator   # every formula and what it worked out
```

Expect a lot of output. The resolver's is per node per pass, which on a real document is
thousands of lines — useful when a value is wrong, unreadable otherwise. Redirect it to a file.

## Using a debugger

A development build carries files and lines for Overseer's own code, enough for a backtrace, and no
debugger data for its dependencies: the rest took about half the build's disk space. To look at
variables in a debugger, build with `CARGO_PROFILE_DEV_DEBUG=2` set. That brings them back for
Overseer's own code only; for a dependency, change `debug` under `[profile.dev.package."*"]` in
`src-tauri/Cargo.toml`.

## Old builds

Cargo never removes an old build, and each release builds everything of Overseer's under new names,
so `src-tauri/target/debug` grows by gigabytes a week.

```bash
npm run prune                  # clean it, if it is over 5 GB
npm run prune -- --limit 8     # another limit, in GB
npm run prune -- --dry-run     # only say what would be done
```

It removes Overseer's own development builds, and the dependencies' too only if those alone are over
the limit. The next build then compiles what was removed. While any cargo runs, or a program from
that folder, it says so and removes nothing. The release build is never touched. `npm run check` runs
it before it builds the Rust tests.

## WebView2 on Windows

Release builds bundle a fixed version of the WebView2 runtime rather than using whatever is
installed, so the app behaves the same on every machine and cannot fail with `0x80070002`.

It is not in the repository — it is about 300MB — so set it up once:

1. Download the **Fixed Version** runtime (x64) from
   [the WebView2 page](https://developer.microsoft.com/en-us/microsoft-edge/webview2/). It
   arrives as a `.cab`.
2. Expand it into `src-tauri/webview2/`:
   ```powershell
   cd src-tauri
   expand "path\to\Microsoft.WebView2.FixedVersionRuntime.<version>.x64.cab" "webview2" -F:*
   ```

`main.rs` points `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` at it, `tauri.conf.json` bundles it, and
`npm run tauri:build:release` checks it is there before starting — the version it expects is in
the `prebuild:check` script. Development builds do not need any of this.

## Tests

`npm run check` for what a change needs, `npm test` for everything. See [TESTING.md](TESTING.md).
