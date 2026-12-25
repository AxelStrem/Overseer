# Architecture

How a `.os` file becomes a screen, and why the parts are split where they are.

## The shape of it

One library, two front ends. `src-tauri/src/lib.rs` holds the language — parsing, resolving,
evaluating, serializing — and knows nothing about either. On top of it sit the desktop app
(`main.rs`, Tauri commands, a webview running `src/`) and the HTTP server
(`bin/server.rs`, axum). Both are cargo features and neither is on by default, so `cargo build`
gives the library alone, which is what the tests use.

Everything either front end does goes through `app_api.rs`. That split is not cosmetic: before
it, the commands lived in the binary where no test could reach them, and a bug that mangled
documents lived in the gap between what the tests assumed and what the commands did.

The page's own commands are worked out once more, in `page_commands.rs`: each takes the arguments
as the page sent them, as JSON, and reads them into a struct of its own, so the desktop's Tauri
command and the server's arm only say which document it is and who may change it. What the page
is showing is applied there to every command that works the document out, through either door.

What the page is answered is written through `types::ForThePage`, leaner than the form `/v1`,
MCP and the disk cache read and write: no notes on how to write the document back, and its
plain values - string, integer, float, boolean - bare, the node's type saying which, where
everywhere else a value carries its tag (`{"String": "milk"}`). Null goes as `{"Null": null}`,
and every other kind keeps its tag. The page reads either form (`plainOf`), and tags what it
sends back; `types::FromThePage` reads an answer back, for the tests.

A formula whose value is worked out goes without its text, as `{"Formula": true}` beside its
`_computed_` value: the page draws the value and needs only to know a formula is there. When a
person opens such a field to edit, the editor asks `read_overseer_formula` for the text, read
from the resolved document at the field's path, and keeps it on the mark. A formula with no
value beside it - an action's - keeps its text.

An `on` block goes with its actions only when the page reads them: a `fold`, `unfold`,
`toggle_fold`, `narrow`, `call` or `button` somewhere in it, for the presses the page works out
itself, the fold a button shows as pressed, and the clicks that open a document. Any other goes
as its event alone, with no children: the page asks only whether a node has it, and the server
runs it from its own tree.

An entry made from a template, after an entry of the same type, goes with only what differs from
that one, and says so (`thin`); a child at the same place under it, of the same name and type as
that one's child there, goes against that child without saying so. A parameter it lacks is sent
`null`, and `is_hierarchy_transparent` only when it differs. Each answer stands alone - the first
entry of a list, and a node sent by itself, go whole - and the page fills every answer in as it
comes (`fillThinned`, from `ask`), so nothing that draws a node sees one thinned. `GET
/doc/<name>`, read by others than the page, sends every entry whole (`types::ForAReader`).

## The pipeline

```
text ──parser──► nodes ──resolver──► resolved nodes ──renderer──► DOM
                              │                  ▲
                              │                  │
                         formula_evaluator   actions (a button was pressed)
                              │
                         dependencies (what each value came from)

resolved nodes ──file_ops + source_registry──► text again, byte for byte
```

**Resolving** is repeated passes rather than one: templates instantiate entries, entries
inherit, formulas read values that other formulas produce. A pass that changes nothing ends it.

**Serializing** is not "print the tree". `source_registry.rs` remembers where every node came
from in the original text, so comments, blank lines and authored spacing survive a save. Two
rules follow from how it writes: parameters go on one line, and an entry's fields go in the
order its template declares them. A document written any other way reformats itself the first
time anything writes to it.

A template instance, or a list entry, resolves into the whole template with what it wrote merged
in, so it is not written from that tree. The resolver's walk marks each node the instance's text
wrote (`_written_at`, its place in the block, and `_written_up`, how many unnamed nodes below the
block it landed), and the writer gives the instance back from its own text: each written element
that changed spliced in where it stands, and what was set since on what only the template gave
added as an override in the nearest written block around it. A node keeps the mark of the
outermost block that wrote it: a document made from a base writes through an unnamed instance the
base holds, and that instance's own block, the base's text, is merged over it afterwards. The
writer walks through an unnamed instance as through an unnamed div, since neither is a step of
any address. For the block's merge to find what such an instance holds, the unnamed instances in
the copy of the template are expanded before the block is merged onto it: a pass resolves from a
copy of the document taken as it starts, in which an instance a template holds is still empty.

A context (`context theme { ... }`) is the other thing the writer gives back from text rather than
from the tree. Once templates are instantiated, `contexts.rs` works out what each container that
declares one sees - the context from above with the container's declarations merged onto it by the
same merge an instance uses - and puts a copy of each in front of that container's children,
marked `_context_copy`. A copy holds only what its container changes: the keys declared there,
those that read them or a context that changed, and what those read, so that a theme overridden in a
list's template is not the whole theme once per entry. A key that reads the document is kept only
where what it reads could be something else than at the copy above - a node of that name on a level
walked down since that copy, a relative step, or a function of the place such as `depth()`. Being first, a copy is what the ordinary
climb of a formula's lookup meets, and a key it does not hold is looked for further up - by a bare
path as by any climb, and by `/` and `..` paths through `past_a_copy`; the page's variables inherit
the same way;
searches that go down into other containers, method chains, and the page leave contexts out. The
declarations themselves are left as they were read, and are not worked out where they stand, so
the writer takes the copies out and writes the rest as it would any node. An entry of a list holds
no declaration it took unchanged from the list's template: the walk takes those out first, comparing
each with the template's, found as `append` finds it, and works the entry's copies out from the
template's declarations, with any the entry changed in their place. An entry with more stacked on
its template keeps its own. A write into such an entry's context - a `set` from an action, or one
over the server - first gives the entry back its own copy of the declaration (`contexts::bring_back`),
so the write is said in the entry's block as it always was. The page reads a few
contexts itself - `theme`, and `vocabulary`, `hide-labels` and `hover-text` for a field that does
not say its own - by climbing from the field and looking only at each container's leading children,
where the copies are.

Above a document's top is the environment, `environment.rs`: the context declarations of the
user's `settings.os`, read with their references settled where that file is, and worked out as the
visible contexts the document's top starts from. Where the document declares nothing at its top,
its copies of them go last rather than first, so no node of the document moves. A `mode` saying
`"system"` is made the scheme the request reported, and a `week_start` saying `"system"` - there
whether or not the settings say it - the first weekday of the page's locale, Monday where none was
reported. The server scopes each request to the settings beside its documents and to the scheme
and first weekday the page sent; the desktop app keeps them for the process. A calendar's
`period="week"` reads the `week_start` as it makes its cells, before the copies are put in, so it
looks for a declaration on its way up and takes the environment's where it meets none.
A mounted file is worked out on its own, without the environment, with its own mounts read from
its folder; a file that comes round to one already being read has that mount refused. In its host,
a formula of anything the mount brought in is worked out in the file's frame: its worked-out
document, with the contexts the host has at the mount after its top, at the node's place there -
so its absolute paths, the names above it and its mounts are the file's own, and it sees the
environment through its host. The frame is made the first time a pass asks for it and kept until
the file changes; a mount keeps how the files its file's own mounts read stood, so a host is as
current as all of them. A frame differs from the file worked out on its own only in the host's
contexts beside its top and in the clock, so the file is recorded as it is worked out, and a name
looked for at its top is noted there. The host takes as they are the values that looked up none of
its contexts' names at the top, read no clock, and read nothing that did: only the rest is worked
out again in the frame. A read that reaches past a window of a mounted list is held in the file
too, at its place there, and the file read again with it before the host's next round. A worked-out document
is held under its text, its folder, and the mode it came to, and is let go once `settings.os` or a
theme it is based on changes, as for the files its mounts and bases read.

## The modules

| | |
| --- | --- |
| `parser.rs` | text to nodes |
| `types.rs` | `OverseerNode`, `OverseerValue` — what everything else passes around |
| `scoped.rs` | what a thread is told for the length of one piece of work, put back when it is over |
| `request.rs` | what a request is worked out under: who asks, what their account and page say, which document |
| `interned.rs` | `Name`, a parameter's name held once for the whole process and shared by every node that has it |
| `resolver.rs` | the order a document is worked out in: structure, templates, then values, in rounds. It hands out every name the rest uses; its parts are in `resolver/` |
| `resolver/` | `templates.rs` and `merge.rs`, instances and what they write; `windows.rs` and `reach.rs`, which slice of a list is in view and what was read past it; `passes.rs` and `selective.rs`, every formula worked out, or only what a change reached; `layout.rs`, `grid.rs`, `calendar.rs`, `charts.rs`, `sort_keys.rs`, `vocabularies.rs`, `profile.rs`, what each is named for |
| `contexts.rs` | what each container sees of the contexts declared above it |
| `environment.rs` | the user's theme and mode, seen at the top of every document |
| `formula_evaluator.rs` | `$(...)`: arithmetic, comparisons, and the `filter`/`map`/`sum` chains |
| `formula_evaluator/` | its parts: `parse` reads a formula, `paths` follows its paths, `functions` and `methods` are what it calls, each found in a table (`FUNCTIONS`, `METHODS`), `values` its operators and conversions, `grids` the picks from a grid or a calendar, `indexes` and `summaries` the filters and chains answered without reading every entry, `vocabulary` how values are named and drawn, `pass` what one pass keeps, `frames` the mounted files' own documents |
| `actions.rs` | what a button does: an event run, the dispatch on an action's name, and each action's parameters read. Its parts are in `actions/` |
| `actions/` | `finding.rs`, a node by its path; `values.rs`, a field set, counted up, toggled or cleared; `entries.rs`, `overrides.rs`, `style.rs` and `order.rs`, a list's entries, what is written in them, how, and in what order; `entry_calls.rs`, what the server and the page ask of an entry; `mounts.rs`; `report.rs`, what was changed; `pressing.rs`, what a press under way keeps; `typed_text.rs`, text not written yet |
| `addressing.rs` | stable addresses, so a thing read can be written afterwards |
| `dependencies.rs` | what each computed value was worked out from: each path held once per graph, its edges both ways as numbers over those paths |
| `document_cache.rs` | what has already been worked out, kept while it is worth keeping |
| `document_disk.rs` | what the cache lets go of, kept on disk until it is asked for again |
| `delta.rs` | what changed between two resolves, so the UI redraws two nodes not the document |
| `file_ops.rs` | reading, writing, and the serializer |
| `source_registry.rs` | where each node came from in the text |
| `docmgr/` | which document is open, so a mount resolves against its own directory |
| `app_api.rs` | the entry points both front ends call |
| `page_commands.rs` | the page's commands, their arguments read the same way for both front ends |
| `server.rs`, `bin/server.rs` | the same, over HTTP |

Much of what a request needs - who is asking, which document, what a press has changed - is kept in
thread-locals. The server runs requests side by side on threads it uses again, and one that panics is
caught and answered with an error, so none of these is cleared by a line after the work: it is held
by a guard, from `scoped.rs` or one of its own, which puts back what was there however the work ends.

What a request says of itself is one value, `Request` in `request.rs`: who asks, whether they run the
server, their keys, the scheme and first weekday of their page, the document open beside, the settings
file, and the document worked on. The server makes it in one place for every route and for MCP
(`request_of` in `bin/server.rs`), so a document reads the same `me` whichever way it is asked for;
work on another document inside it is done under a copy with those fields changed. The process keeps
one more, for the desktop app's window, which a field no request said is read from.

What a pass over the formulas keeps is no thread-local but a value, `Pass` in
`formula_evaluator/pass.rs`: its answers, its indexes, where each node is, the frames of what is
mounted, and what is being worked out at the moment, which is how a circle is met. Every
`EvaluationContext` carries it, as `Reads`, with the document lent to it for as long as one node is
worked out: the pass writes the document between nodes, so it keeps no reference into it. An action
and the charts make one each, which keeps less; a context made with none is worked out on its own.
The walk that makes instances from templates has the same, `Walk` in `resolver/templates.rs`, handed
down as an argument. So a document worked out in the middle of another's pass or walk, as a
`sharing.os` can be, has its own.

What is kept for the whole process is keyed by the file or the person it is for, or is the desktop
app's alone, which has one document open and one person at it.

A write holds its document from the reading it starts from to the end (`writelock.rs`). One change
can write other files too - what the document mounts, the parts of its lists - and which ones is
known only once it has been worked out. Nobody waits for a file while holding another, or two
documents that mount each other could wait for ever: when one of the others is busy, or no longer
stands as it did when it was read, nothing is written, everything is let go of, and the change is
made again from the start with all of those files taken first, in one order
(`app_api::until_nothing_moved`). So what a change does may run more than once, and what must happen
once - the viewer's values kept, a file written, the journal - comes after the files are held and
checked. If one of them then cannot be written, those before it are put back. Undo takes the files
of its step the same way.

The page draws a document with one class, `OverseerRenderer` in `src/renderer.js`, written in
parts: each part of what it does - tabs, lists, canvases, charts, themes, editing and the rest -
is a class of its own in `src/renderer/`, and `renderer.js` copies their methods onto
`OverseerRenderer`, so `this` in any of them is the renderer. What they share, outside the class,
is in `src/renderer/shared.js`; `renderer.js` exports whatever the rest of the page imports.

The app around it, `OverseerApp` in `src/main.js` - which opens a document, sends its edits, follows
its file and runs its clock - is written the same way, with its parts in `src/app/` and what they
share in `src/app/shared.js`. `src/install_parts.js` copies the methods for both classes, and
refuses a name defined twice.

The page can draw a second document beside the open one, in the drawer: a pane (`src/pane.js`),
an app of its own with a renderer of its own, which finds only the elements it drew and writes
its theme on its own element rather than the page's root. Every command it sends names its
document and the one open beside it, in the invoke's options; the browser bridge sends them as
the request's `document` and `open`, and the server tells the pane's document of the open one as
`host/open`. Its presses, edits, folds, clock and watch are its own; undo, the status line, and
what its `call`s do are the page's.

What the drawer draws is a document of whoever is looking (`drawer.rs`): their `drawer.os` beside
their `settings.os`, inheriting the base Overseer ships, `library/drawer/drawer.os`. The host
names it in answer to `drawer_location` - the desktop's in its settings folder, the server's in
the person's folder or at its root - and makes it the first time it is asked for, holding what
the old list of documents, `menu.os`, held: each folder there becomes an entry holding its
documents, as the drawer's list is a tree. Whoever has no folder of their own, a stranger or a
visitor, is named the base itself, `library:drawer/drawer.os`, the one library file a page may
open, and only to read; no request writes to the shipped library at all.

The page opens that drawer in the pane as it starts (`?drawer=<name>` draws another document there
instead), and keeps only the shell around it (`src/drawer.js`): folding it, Ctrl+\, lying over the
page on a narrow screen, the status line under it and the way in for a stranger. Everything the
drawer offers is the document's - keeping the open document is an `append` to its own `Places`,
the look and the account are `call`s - and what it shows of the person, the host and the open
document it reads from `me` and `host`, so a person who rewrites their drawer loses nothing the
page did for them.

A document opened from the drawer, in a browser, is shown in the page already running rather than
by starting it again, which would ask again for the drawer, the settings and the scripts. The
`open` call asks `access` for the document, which names it in full, puts its address in the bar
with `history.pushState`, and hands the switch to `OverseerApp.showInPlace`. That waits for any
write of the document being left to land, drops what belongs to it - its clock, its catch-ups, its
source editor - and gives the switch to the bridge, `window.__overseerSwitch`. From then on the
bridge's requests are about the new document, and its watch follows the new document once the page
has loaded it; the pane catches up with `host/open` once, after the switch. The bridge turns back and
forward between such addresses into the same switch. What cannot switch goes to the address as
before: a page of the examples, under a prefix of its own, or one whose last write has not landed.

The page's own pages - the one shown while a document loads, and the one an error is shown on -
are documents too, `src/pages/*.os`. They are needed exactly when there is no server to work them
out, so the page carries them worked out already, in the shipped theme, light and dark, as
`src/pages/*.json`, and fills in the error's fields itself before drawing it. A test works them out
again and fails while the two differ; run with `OVERSEER_WRITE_PAGES=1`, it writes them.

## What makes it fast enough

A real document is tens of thousands of nodes with formulas over lists, and the naive version
of all this took over a minute to open. Four things brought that down, and each is worth
knowing about because each has a cost:

- **A dependency graph.** Recording what each value read costs about a quarter of a first open
  and makes the second one almost free. On by default; `OVERSEER_DEPENDENCY_GRAPH=0` turns it
  off, for measuring against it or when a graph is suspected of holding a stale answer.
  A change works out again only what the graph says it reaches (`resolve_specific_fields`), in
  one pass: the nodes that read something in doubt while it ran - a value not yet worked out, a
  circle - are worked out once more from what the pass stored, and further passes follow only
  if one of those moves, as on an open. Charts are worked out whole once at the end of it,
  inside it rather than by its callers, since a series hangs on a plot child and the graph never
  says which charts a change reaches.
- **A document cache**, byte-budgeted and least-recently-used, holding text, nodes and graph
  together. `OVERSEER_CACHE_MB` overrides the budget. The caches beside it - parsed parts,
  mounted files worked out, parsed bases - are bounded by bytes too, each up to a quarter of the
  budget with a floor, and let go of what was used least lately (`bounded`). A document resolved with part of a list
  out of view is never cached, because a write needs the whole thing.
  A document is drawn through whoever is looking - their theme, their scheme, `me` - but most
  documents read none of that outside the copies of their contexts. The graph says whether one
  does: if not, the document worked out for one person is handed to another, with only its
  contexts worked out again as they see them.
  A read of one part of a document - `/v1/node`, `/v1/search` - is lent the tree held, shared
  rather than copied, when it was worked out as the reader sees it, with no guarded view of
  theirs, and is up to the minute (`current_nodes`); otherwise it works the document out as an
  open does. A write takes the tree out whole, and copies it only when a read is still reading it.
  What it lets go of for want of room is written to a folder (`OVERSEER_DISK_CACHE`, by default
  one under the system's temporary folder; empty turns it off) and read back for about a third
  of what working it out again costs. A file holds the text, the folder and the build it was worked out by,
  and is used only when all three match and the files its mounts read have not changed. It
  carries the templates its lists with unread parts make their entries from, which the server
  otherwise holds only in memory: without them a server just started would read every part whole.
  `OVERSEER_DISK_CACHE_MB` bounds the folder, 512 by default. A server asked to stop finishes the
  files it is writing, within the grace it gives the requests under way.
  What nobody has asked for within `OVERSEER_IDLE_MINUTES` (30 by default, `0` never) goes the
  same way, swept once a minute by the server, with the parts, mounted files and bases nothing
  read meanwhile, the summaries of parts nothing asked for, the list of icons, and the trees kept
  for pages to catch up from. The source snapshots of a parse (`source_registry`) go last, and
  only once no tree of it is held: the comments after a document's last node are kept nowhere
  else, so neither the sweep nor the bound on how many parses are kept may take them from a
  document a write could still start from. Every parse of one text shares its snapshots, which is
  how the registry can tell. A page showing a text whose tree
  is gone, while it listens, has that tree worked out again from the text it was handed, and is
  sent what changed rather than the whole document.
  The summaries a total over a list with parts reads of the parts it has not read go in its
  `sums/` folder, an eighth of the budget, one file for each part, named by the part's text and
  the summariser's version and holding every chain's summary of it by the chain with its entries'
  template, so a server that has just started reads no part a summary was kept for, and one file
  for each part rather than one for each chain. Kept by the summariser's version, which a change
  to how summaries are made raises, rather than by the program's sources as the documents are: a deploy of a
  new server reads the summaries the old one wrote, where it used to read every part of every
  tracker's history again on its first open. Summaries made meanwhile are added to their part's file in the
  background, which keeps the 64 chains written last.
  A document as one viewer sees it, with their guarded values in, is held under the text it
  serializes to, which the file never holds; the viewer's state remembers that text with the
  file's version and the values it was worked out with. A press, a tick or an open of theirs,
  through the page or the API, starts from it while both still match, and what their values reach is followed through the
  graph like any other change. A write of theirs reaches the file without those values: they are
  put back to what the document's text authored on the settled tree itself, it is serialized,
  and they go back in (`without_the_viewers_values_in`), rather than the text being read and
  worked out again for it.
- **Windowed lists.** `window=3` on a list resolves three entries instead of forty-three, and
  the window is applied before templates are instantiated rather than after, so the work is
  never done. An entry made in such a list or taken out of it is followed through the graph like
  any other change of shape: the window is decided again for that list alone, an entry that
  leaves view keeps what was worked out for it, and one that comes into view is made from the
  template then.
  A calendar's range is its window: a written day that neither its range nor any view's holds
  is not worked out until something reaches it. A day that only a `view="year"` draws is
  marked `_drawn_by_style`: the formulas pass works out its own parameters - the view's style as
  `_view@<view>@<name>`, a field's value - and walks nothing under it, nor do the charts, sort
  keys and links; a read into it works out what it reaches on demand. A day held, wanted by an
  interaction, or in a range that draws it in full loses the mark, and the calendar is made again
  for it (`wakes_a_day`); the server takes such a read or write the long way, so the day comes
  back worked out. Its template is still copied, once for all the calendar's cells and each a
  copy of that, but its lists are set aside as written (`set_lists_aside`): marked
  `_not_worked_out`, with `_brought_in_with` naming the day, so nothing makes their entries or
  walks into them, and a read reaching one brings the day in and the document is worked out
  again with it held, as for a day out of view. The tree the server keeps holds the rest of the
  day; only what the page is sent leaves out what is under it (`ForThePage`, whose writing of a
  node's children skips a marked child's own), since the page draws the square and reads nothing
  more. A change reported under such a day finds no node in the page and is passed over.
  An entry a list's window leaves out, worked out or not, goes to the page the same way, cut
  down to its own fields - the leaves among its children and inside the wrappers there - at its
  place among the entries: the page draws none of it, and reads only its key and the fields a
  chip or a picker finds it by. Its conversations and records of work were most of what a
  history was sent. The tree the server keeps holds it whole, and `delta::diff` never describes
  a change inside one: an entry out of view before or after goes whole when anything in it
  differs, cut if it is still out of view, worked out in full if it came into view. The page
  passes over any change under such an entry (`outOfViewAbove`).
  Entries are named as the text would name them before a change of shape is followed
  (`name_entries_as_parsed`), and a list set aside, or a day left out, is walked past there too:
  its entries are named by place when the day is made, and nothing read them before, so a meal
  added to one day does not count as renaming the meals of every square.
  Finding out what the formulas reach takes a working out, so a document that reaches past a
  window was worked out twice every time - a grid of five weeks beside a calendar showing one
  day, each open, step of the day and meal added. What a working out reached is kept per
  document, by the names at its top, and the next one holds it from the start (`Guessing` in
  `resolver/reach.rs`). A day worked out in full, or an entry held, carries `_reads_noted`, and a read
  of it from a formula outside it is noted; the reader is the value being worked out, so a day's
  own totals reading its meals say nothing. The guess holds when nothing it held is read
  unworked out and each entry only it worked out was read; otherwise the document is worked out
  again from the start, holding what was read, so a day that left the grid is held no longer.
  A change that moves a calendar's range - a step of the day shown, the clock turning a day over -
  is followed rather than worked out whole, where the caller lends the graph
  (`following_calendars_by`). The calendar is made again where it stands, holding what the guess
  holds (`calendars_again`); each day that came into view is made from the template on its own,
  its contexts and layout given within it. What is worked out then is: every node of a day made
  or shown otherwise; each day's own parameters, since making the calendar takes off what its
  views' styles came to; what the graph says reads the calendar or any day that came, went or
  changed; and what reads a held day from outside it, so that the guess is checked as a working
  out checks it. The document is worked out whole instead when this cannot say - a calendar a
  mount brought in, a day holding a mount, a template not found, no graph - and when what was
  worked out reaches past a window, leaves a held day unread, or moves a range again.
- **An equality index** for `filter`, built per pass and keyed by the field compared, or by a
  function of the entry's own fields through functions that read nothing else, such as
  `day(x/finished_at) == ../day_key`; `same_day(x/at, ..)` is read as the comparison of two
  `day`s it is. An index holds one kind of value - strings, numbers keyed as the `f64` they are
  compared as, or booleans - and is asked only about a value of that kind: `compare_values`
  falls back to text across kinds, so `5 == "5"` while `5.0 != "5.0"`, and an index over a
  comparison that is not transitive would answer differently from the scan it replaces. Every
  condition of an `&&` an index answers narrows the entries, and only what is left asks the
  rest. A chart's series, worked out after the passes, keeps indexes while it is worked out,
  since nothing is written until it is. A list with parts it has not read, answered
  from their summaries, has the entries it holds indexed on their own, so that each reader of a
  keyed chain over it - each day of a year asking for its own day - looks its day up rather
  than walking them. Making a part's summary for a chain makes each of its entries from their
  template first, and that is most of what it costs; the entries are made once, from the whole
  template, and every chain over the part reads them until the document is worked out, rather
  than each of a tracker's thirty-odd Stats chains making them again.

## The invariant

Loading a document and saving it without touching anything gives back the same bytes, however
many times it is repeated. Every document in `examples/` and `library/` is checked that way in
`src-tauri/tests/it/real_documents_round_trip.rs`, the cycle the app goes through in
`src-tauri/tests/it/app_load_save_cycle.rs`, and the serializer's own fixtures in
`tests/fixtures/serializer/` are checked against golden files.

It is the invariant the app promises and the one most easily broken by accident, because
nothing about a wrong answer here is visible until something writes — and then it is visible
as a diff touching every entry in the document.
