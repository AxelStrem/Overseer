# Deploying Overseer

Overseer runs three ways: as a desktop app over documents on your own disk, as a server on a
machine at home, or as a server on a hosting service. The server is `overseer-server`, built from
`src-tauri` with the `server` feature; it serves the documents in one folder, the JSON API
([API.md](API.md)) and, given a built page, the same page the desktop app draws.

## The desktop app

```bash
npm install
npm run tauri:dev        # or `npm run tauri:build` for an installer
```

It opens documents from your disk and needs nothing else. See [DEVELOPMENT.md](DEVELOPMENT.md)
for the toolchain.

## A server at home

Build the page and the server, then point the server at a folder of documents:

```bash
npm install && npm run build
cd src-tauri && cargo build --release --features server --bin overseer-server
./target/release/overseer-server --root /srv/documents --frontend ../dist --bind 0.0.0.0 --open
```

A tagged release on GitHub carries a prebuilt server
(`overseer-server-<tag>-<target>`, for Linux x86-64 and Windows x86-64) and the built page
(`overseer-page-<tag>.zip`). Unpack the page into a folder and give it as `--frontend`, and nothing
has to be built. macOS is not built for now: build the server from source there, as above.

A browser keeps the page's scripts and styles for good, since a changed one has another name, and
the icons for a day; it asks for the index every time, so a new release is seen on the next load.
The build puts compressed copies (`.br`, `.gz`) beside the larger files, and the server sends
those as they are: keep them together.

Every machine on the network can then open `http://<server>:4747/` and read and change the
documents. `--open` is what allows that: without a token the server refuses to listen anywhere
but `127.0.0.1` unless it is asked to by name, and it prints a warning when it is. Leave `--open`
out and set `OVERSEER_TOKEN` instead to require a token on the network too.

Without a token or accounts, a web page someone on the network visits could make its own name point
at the server and read the documents through their browser. Give the names the server is opened by,
as `--hosts tower,docs.example` or `OVERSEER_HOSTS`, and it refuses every other name. An address
such as `192.168.1.5` and `localhost` always work and need no listing. Bound to `127.0.0.1` the server
checks this without being told, so a name for it - one a reverse proxy on the same machine passes
on, or `host.docker.internal` - has to be listed. With a token or accounts the names are not
checked: a page of another site has no way to sign in.

Or with the image, from the root of this repository:

```bash
docker build -t overseer .
docker run -d -p 4747:4747 -v /srv/documents:/data -e OVERSEER_OPEN=1 overseer
```

The page says which build it is under the drawer's status line: its version, and the commit it
was built from. The build leaves `.git` out, so the commit is handed in -
`docker build --build-arg OVERSEER_COMMIT="$(git rev-parse HEAD)" -t overseer .` - and without it
the page shows the version alone.

## Unraid

Each release is an image, `ghcr.io/axelstrem/overseer:<version>` and `:latest`, for
`linux/amd64`. It runs with accounts: people sign in, and each program gets a key of an account
rather than the server's token. The package's `:buildcache` tag is the build's cache, not an
image to run.

- **Template**: on the Docker tab, under Template repositories, add
  `https://github.com/AxelStrem/Overseer/tree/master/docker/unraid` and save (or put
  [`docker/unraid/overseer.xml`](docker/unraid/overseer.xml) in
  `/boot/config/plugins/dockerMan/templates-user/`). Then Add Container and pick `overseer`.
- **Compose** (the Compose Manager plugin): [`docker/compose.yaml`](docker/compose.yaml), with
  `OVERSEER_TOKEN` and `OVERSEER_ADMIN` in an `.env` beside it, as its header says.

Either way:

1. Set `OVERSEER_TOKEN` to `openssl rand -hex 32` and keep it; it is for emergencies, never for
   a program. Set `OVERSEER_ADMIN` to your username and `TZ` to your time zone.
2. Start it, and find the join link in the log: `docker logs overseer 2>&1 | grep join`. Open
   `http://<tower>:4747/join?invite=...` from it, and make the account.
3. Keys for programs - Claude, AgentLoop - are made in the page's account drawer, under "Keys".
   A loop that should see only some documents gets an account of its own, by an invite from
   yours, and those documents are shared with it in your `sharing.os`.

The files belong to `PUID:PGID`, `99:100` by default, Unraid's `nobody:users`. From outside the
network, put it behind a reverse proxy with HTTPS, or reach it over a VPN such as Tailscale.

With accounts, the proxy should send `X-Forwarded-For` with the caller's address last, as Caddy and
Traefik do by themselves and nginx does with
`proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`. Wrong passwords are counted by it
(see "Accounts" in [API.md](API.md)). Without it everyone behind the proxy has one address, and
ten wrong passwords from a stranger keep the account's owner from signing in for a quarter of an
hour.

## A hosting service

Railway, Render, Fly, Heroku and the like can build the `Dockerfile` in this repository directly.

1. Attach a volume at `/data`. Without one the documents live inside the container and are lost
   on the next deploy.
2. Decide who may read them:
   - `OVERSEER_TOKEN` set to a long random string requires it on every request, as
     `Authorization: Bearer <token>` or as the `overseer_token` cookie. A browser gets the cookie
     by opening `https://<your-domain>/auth?token=<token>` once.
   - `OVERSEER_OPEN=1` serves without one, to anyone who finds the address.
   - `OVERSEER_ACCOUNTS=/data/overseer-accounts.json` lets people sign in as themselves, and
     `OVERSEER_ADMIN=<username>` names who may invite them: until that account exists, the
     server's log holds a link to make it. Keep the file out of the documents folder - it holds
     password hashes, and it need not travel with a backup of the documents. A token can be set
     beside it, for a program such as a bot; see [API.md](API.md). With accounts, each person's
     documents are in a folder of the documents named by their username, and they share them
     through a `sharing.os` there - see "Whose documents" in [API.md](API.md).

   With none of these, the server refuses to start and says which to set.
3. Nothing to do about the port: the host hands the container `PORT`, and the server listens on
   it.

To put documents on the volume, copy them in with the host's tools, or start empty and create
them from the page.

## Running things beside Overseer

The server does nothing with documents by itself: they sit in storage until a person or a program
changes them. What should happen on a schedule or in answer to a change - a sync of the documents
to a Git remote ([overseer-git-sync](https://github.com/AxelStrem/overseer-git-sync) is one), a
bot that answers questions about them from a messenger - is a separate
workload on the same machine, its own image released from its own repository. Overseer ships none
of it, and the desktop app never hears of it. It ships what a workload needs to attach: this
contract.

A workload comes in by the API, by the files, or both.

- **By the API.** The workload has an account of its own, made by an invite from yours with the
  `bot` flag, and a key of it ("Keys" in [API.md](API.md)). The documents it is to reach are
  shared with it in your `sharing.os` ("Whose documents"), and it reaches nothing else. By
  convention it reads the server's address from `OVERSEER_URL` and the key from `OVERSEER_KEY`.
  `GET /v1/watch` tells it when a document changed, so it need not poll; what it writes goes
  through the same writer as the page, with undo, and is logged in `overseer-writes.jsonl`.
- **By the files.** The workload mounts the same folder that Overseer has at `/data` - one folder
  per person, with the server's own settings file beside them - `rw` for one that writes, such as
  a sync pulling from a remote, `ro` for one that only reads. It runs as the same `PUID` and
  `PGID` as Overseer, so each can write what the other wrote. The server notices a file changed
  from outside within a couple of seconds, so a pull into the folder does not confuse it.

The schedule is the workload's: a loop in its own process, a cron inside its container, whatever
it prefers. A host that runs one service per volume (Railway, Render) cannot mount `/data` into
a second service, and a workload there uses the API only. Where one container is all there is,
a workload can still ride along as an image built `FROM ghcr.io/axelstrem/overseer:latest` that
adds it, rebuilt on each release.

Each workload is updated on its own, from its own `:latest` tag, by whatever updates Overseer:
`docker compose pull && docker compose up -d`, Watchtower, or Unraid as below.
[`docker/compose.yaml`](docker/compose.yaml) has a commented-out service to start from.

### On Unraid

Unraid's Docker tab runs one container per template, and a template cannot bring a second
container along, so each workload ships a template of its own, from its own repository, as
[`docker/unraid/overseer.xml`](docker/unraid/overseer.xml) ships from this one.

1. Add the workload's template repository under Template repositories once, and add its container
   as Overseer's was added. What is typed into the template - paths, a remote, a deploy key,
   `OVERSEER_URL`, `OVERSEER_KEY` - is kept in
   `/boot/config/plugins/dockerMan/templates-user/` and reused on every update.
2. Install *Auto Update Applications* from Community Applications and turn it on for the
   containers. It updates on a schedule every one it is told to - Overseer and its workloads
   alike - by pulling the new image and recreating the container with the settings it has.
3. A workload that works on the files gets a Path in its template whose default is Overseer's own,
   `/mnt/user/appdata/overseer/documents`, in `rw` mode, and `PUID` and `PGID` defaulting to `99`
   and `100`. A git sync needs nothing else.
4. A workload that uses the API needs an address for the server. Unraid's default `bridge`
   network does not resolve container names, so it is either `http://<tower>:4747`, or
   `docker network create overseer` once and that network chosen as the Network type of both
   templates, where `http://overseer:4747` works.

What a workload's template should carry to match `overseer.xml`: a Path named `Documents` for the
folder, targeting `/documents` or wherever the workload reads it; `PUID`, `PGID` and `TZ` with
`overseer.xml`'s defaults; `OVERSEER_URL`, and `OVERSEER_KEY` with `Mask="true"`, where it uses
the API; and its repository, registry and support links in the same fields.

The Compose Manager plugin is the other route: one stack lists `overseer` and its workloads
together, with a shared network and the same folder mounted into each. That is closer to one
bundle, but an update is a `docker compose pull && docker compose up -d` of the stack, from its
button or a scheduled job of the User Scripts plugin, not Auto Update Applications.

## Memory, and letting the service sleep

A document the server has worked out is kept in memory, so that opening it again is quick, up to
a budget; past it, the least recently used is let go and written to a folder on disk, from which
reading it back costs about a third of working it out again. On a host that charges for memory,
these are the settings to turn:

- `OVERSEER_CACHE_MB` - how much worked-out documents may take in memory. 64 for the server,
  512 for the desktop app; `0` keeps nothing, and every request works its document out afresh.
  Beside it the server keeps the parsed parts of lists, the mounted files worked out and the
  parsed bases, each up to a quarter of this budget and never less than 16 MB; past that, what
  was used least lately is read from its file again when next asked for.
  A long list is what makes a document heavy: held worked out, each entry costs about 24 KB for
  a template of forty nodes, the foods of `library/calories/foods_template.os`. So a catalogue of
  1,000 foods (24 MB) is kept at the default, and one of 10,000 (240 MB) is not, and is read back
  from the disk cache instead; keeping it in memory takes a budget of about 256.
- `OVERSEER_DISK_CACHE` - the folder for what is let go, by default `overseer-cache` in the
  system's temporary folder. Set it empty to keep nothing on disk. It holds the summaries of a
  list's parts too, in `sums/`, which spare a server that has just started reading old parts.
  A container's temporary folder starts empty every time it starts, so on a host with a volume
  put it there, outside the documents folder - `/data/overseer-cache` beside `/data/documents`.
  A restart, or a wake-up from sleep, then reads back what it had instead of working it out
  again: a server asked to stop, with SIGTERM or Ctrl-C, first writes down the documents it still
  holds in memory, those used last first, for as long as its five seconds allow. One that is killed
  outright keeps only what had left memory before. Its files are only ever `.json`. The documents
  worked out are named by the sources the server was built from, the time zone and the page's
  icons, so a release that changes only the page or the guides keeps them. One that changes the
  server finds none of them it can use, and the old ones go as the folder is trimmed to its
  budget. The summaries in `sums/` are named by how they are made, which a release seldom changes,
  so a deploy keeps them and reads no old part.
  On Linux the server tells the kernel not to keep these files in its file cache once they are
  written or read, so the folder adds nothing to the container's `file` memory. That does not
  work on a folder held in memory (tmpfs): its files show as `shmem` and stay there.
- `OVERSEER_DISK_CACHE_MB` - how much that folder may hold, 512 by default; `0` turns it off. A
  large worked-out document takes 12-15 MB there, and the summaries up to an eighth of the
  budget. 256 is room for about fifteen such documents: enough for one person's, and better on
  a small volume, which the folder shares with the documents and any history of them.
- `OVERSEER_IDLE_MINUTES` - how long a document may go unused before it leaves memory, 30 by
  default; `0` keeps it for as long as there is room. Used means read, pressed, written, or
  caught up by a page somebody uses: a tab that is hidden, or that nobody has touched for 15
  minutes, asks nothing until somebody returns to it, and does not keep the document. Checked once a minute; what goes - the document, and the parts, mounted files,
  bases and summaries nothing has read meanwhile - is written to the disk folder as above, and the memory is
  handed back to the system. The first request after a quiet stretch reads the document back
  from there, and an open page goes on catching up by its changes.
- `MALLOC_ARENA_MAX` - how many heaps the C allocator keeps. The image sets `2`: by default it
  keeps one per busy thread and never gives them back, and a server that holds little at rest
  can sit on gigabytes. Without it, set it yourself when running the binary on Linux.

The server also hands free memory back to the system after every request.

To see where the memory goes, read the server's log. Every 15 minutes, it prints a `memory` line:
- what the server holds now and the most it has held (`rss`);
- what of that its own allocations hold (`heap`), with the most they held since the last line
  and since start. `rss` is larger by what the allocator keeps free for later and by the
  program itself; a spike on the host's graph shows as the peak since the last line in the
  first line printed after it;
- on Linux, what the container holds in all, and what that is made of:
  - `anon`, the programs' own memory;
  - `file`, the file cache, with how much of it the kernel takes back first when it needs the
    room (`inactive`) and how much it would rather keep (`active`), and the parts of those still
    to be written to the disk (`dirty`) or held in memory-only files (`shmem`);
  - `kernel`, what the kernel keeps for the container - mostly `slab`, its records of the files
    and folders read, of which `reclaimable` it can give up as easily as the file cache;
  - `sock`, network buffers, and `other`, whatever of the total the rest leave unnamed;

  a part under 4 MB is left out. Where the container's cgroup is the older kind (v1), the line
  says only `anon` and `file`;
- what the other processes in the container hold, by name;
- what each of the server's caches is keeping. Beside the documents, parts, mounted files and
  bases there are:
  - `frames`: the copies of mounted files that a host works its mounted nodes' formulas out in.
    A frame is held once for the whole server, and goes when the mounted file it was made from
    goes.
  - `summaries`: what totals over a long history read of its older parts. They go when unused, and
    are read back from the disk folder.
  - `icons`: the names of the page's icons, and the list of them while a document reads it whole.
  - `snapshots`: the source text of the last parses (up to 32 documents, and every one still
    held), which a save uses to give back the bytes it was given. They go when unused. It is counted in the documents' figure as well, while a
    document is held.

  Each figure is an estimate that errs high, by a quarter or more.

The same line is printed after a request that took more than five seconds (once a minute at
most), and after one that grew the heap by more than 200 MB however quickly it ran, starting with
what the request did:

```
memory after /v1/event took 5.2 s, grew 840 MB (heap 300 -> 1140, alongside /doc/tasks): rss ...
```

`grew` is how far the heap rose above what it held when the request began: the most the server
held at any moment while it ran, less what it held at the start. The heap is one for all
requests, so when others ran at the same time their allocations are in the figure too, and
`alongside` names them; with nothing alongside, the figure is the request's own.

`OVERSEER_MEMORY_LOG` sets how many minutes apart the lines are, and `0` stops them all.
`OVERSEER_MEMORY_GROWTH_MB` sets how much a request has to grow the heap to be printed, and `0`
prints the line after every request.

Stopping the whole service when nobody uses it - Railway's serverless mode, Fly's auto-stop,
Render's free tier - is a setting of the host, not of Overseer, and it is safe to turn on: the
documents are on the volume, and the first request after a wake-up reads its documents back
from the disk cache if that is on the volume too, or works them out again if not.

## Pages the server reads

A string saying `view="preview"` is drawn as the picture and title of the page it links to, and
the server is what reads that page: the only time it reaches out to an address a document names.
Anyone who can write a document could name an address only the server can reach - the network it
sits in, the router, the machine itself - so it reads only `http` and `https`, looks the name up
itself and connects only to a public address (never loopback, private, link-local, unique-local,
carrier-grade NAT or set-aside ranges), and checks each of up to five redirects the same way. It
uses no proxy from its environment, waits 5 seconds at most and reads at most 1 MB. It reads only
for someone signed in, or anyone on a server without accounts; a visitor to the examples, or a
stranger reading what is shared with everyone, sees the plain link. Only the picture's address is
kept: the reader's browser loads the picture, without a referrer.

What it read is kept by address for 30 days, and a page it could not read for a day, in
`link-previews/previews.json` under `OVERSEER_DISK_CACHE` - outside the documents folder, so the
sync never carries it - and in memory only when that is turned off. `OVERSEER_LINK_PREVIEWS=off`
stops it reading pages at all, and every preview is drawn as its plain link. The desktop app reads
pages the same way.

## Every setting

A flag wins over its variable.

| flag | variable | default | |
| --- | --- | --- | --- |
| `--root DIR` | `OVERSEER_ROOT` | `../examples` (`/data` in the image) | the folder of documents; the server keeps its own settings file there too |
| `--frontend DIR` | `OVERSEER_FRONTEND` | `../dist` (`/app/frontend` in the image) | the built page; without one only the API is served |
| `--bind ADDR` | `OVERSEER_BIND` | `127.0.0.1` (`0.0.0.0` in the image) | the address to listen on |
| `--port N` | `OVERSEER_PORT`, then `PORT` | `4747` | the port |
| `--hosts NAMES` | `OVERSEER_HOSTS` | none | the names the server is opened by, commas between, when it has no token or accounts; `localhost` and addresses always work. Bound to `127.0.0.1` it refuses any other name; bound elsewhere, only once this is set |
| `--token-file PATH` | `OVERSEER_TOKEN` | none | the token a request has to carry |
| `--open` | `OVERSEER_OPEN=1` | off | serve beyond `127.0.0.1` without a token |
| `--accounts PATH` | `OVERSEER_ACCOUNTS` | none | the file of accounts people sign in with; without it, nobody signs in |
| `--admin NAME` | `OVERSEER_ADMIN` | none | the account that may invite others, made by a link printed at start-up |
| `--examples DIR` | `OVERSEER_EXAMPLES` | none | example documents shown to anyone at `/examples/`, with no sign-in, read-only; unset, none are |
| | `OVERSEER_LIBRARY` | the checkout it was built from, else `library` beside the binary (`/app/library` in the image) | the templates shipped in `library/`, and in the image the games of `examples/games/`, which the gallery copies |
| | `OVERSEER_CACHE_MB` | `64` | see above |
| | `OVERSEER_DISK_CACHE` | system temp folder | see above |
| | `OVERSEER_DISK_CACHE_MB` | `512` | see above |
| | `OVERSEER_IDLE_MINUTES` | `30` | see above |
| | `OVERSEER_MEMORY_LOG` | `15` | minutes between the `memory` lines in the log; `0` for none |
| | `OVERSEER_MEMORY_GROWTH_MB` | `200` | how far a request grows the heap to have a `memory` line printed after it; `0` for every request |
| | `OVERSEER_LINK_PREVIEWS` | on | `off` stops the server reading pages for links drawn as previews; see below |
| | `OVERSEER_DEPENDENCY_GRAPH` | on | `0` stops recording what each value was worked out from: a first open is a little quicker, every later one much slower |
| | `TZ` | `UTC` | the time zone a document's dates are read in |
| | `PUID`, `PGID` | the image's own user | in the image: the user and group the server runs as, and its folders are given to; never `0` |

For diagnosis only: `OVERSEER_PROFILE` prints what formulas cost, how long each phase of an open
or a write took, and how many parts of lists it parsed and summaries it read from `sums/` or
made; and `OVERSEER_DEBUG_SNAPSHOTS`
reports each node that a save is about to reformat.
