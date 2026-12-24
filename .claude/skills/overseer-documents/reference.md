# Overseer quick reference

This is a summary of `overseer_syntax_specification.md`. When the two differ, the specification
is right. The section names below are the specification's, for reading further.

## Node types

| type | holds |
| --- | --- |
| `string`, `textbox` | one line of text; a textbox is a box to type into, with `placeholder`, `vocabulary`, `limit`, `view="secret"` |
| `text` | several lines; `markdown=true` draws it as markdown |
| `int`, `float` | numbers; `inf`, `-inf`, `nan` are floats; `view="progress"` draws a bar up to `limit`, `view="icons"` an `int` as a row of icons to press |
| `bool` | true / false, drawn as a checkbox |
| `date`, `timestamp` | `"2026-10-18"`; RFC 3339 with an offset, `"2026-10-18T09:30:00+04:00"` |
| `enum` | one handle from `vocabulary="/path/List"` ("Enum") |
| `tags` | several handles, `"perf, ui"`, from a `vocabulary` ("Tags") |
| `image` | a picture kept beside the document ("Images") |
| `audio` | a sound kept beside the document, drawn as a player ("Sounds") |
| `div`, `tab` | containers; unnamed ones are layout only; `div (link="/path")` draws that node in its place, `phantom-materialize="append-on-edit"` makes a linked entry that is not there yet once it is written in |
| `list` | entries from `entry=<Template>` or `entry=string`/`int`/...; `key=` names the key field ("Lists") |
| `grid`, `array`, `calendar` | fixed cells: `columns`/`rows`; `length`; a cell per day ("Grids", "Arrays", "Calendars") |
| `button`, `chart`, `mark` | pressable; a chart of `plot`s; a grip or separator |
| `mount` | another document's node under a name: `mount FOODS (source="foods.os/catalog/Catalog")` |
| `context` | a name handed down to everything inside a container ("Contexts") |

## Common parameters

- **Content**: `label`, `hidden`, `mutable` (`true`/`false`/`"guarded"`), `placeholder`,
  `hover-text`, `icon`, `foldable`, `folded`, `markdown`.
- **Values**: `precision`, `format="trim"`, `prefix`, `suffix`, `limit`, `color`, `view`.
- **Layout**: `layout` (`vertical`, `horizontal`, `flow`), `spacing`, `margin*`, `alignment`,
  `width`, `height`, `min-width`, `max-width`, `overflow`, `offset-x`/`offset-y` (a shift that
  moves nothing around it, a per cent of the node's own size), `on-top=true` with `anchor`
  (`"top right"`, `"bottom"`, `"center"`: laid over its parent, out of the flow).
- **Style**: `background-color`, `font-size`, `font-weight`, `font-color`, `border-style`,
  `border-radius`, `shadow`, `hide-labels`.
- **Lists**: `entry`, `key`, `view` (`table`, `board`, `canvas`, `timeline`), `sort-by`, `window`, `parts`,
  `tree`, `movable`, `sortable`, `copyable`, `header`, `sticky`; a canvas's `x`, `y` and `lines`
  (fields naming other entries by key, each styled by its own `line-color`, `line-style`,
  `line-arrow`), `w` and `h` (size fields, resized by a corner grip) and `under` (other canvas
  lists drawn behind its cards); a timeline's `start` and `end` (date or timestamp fields, each
  entry a bar across its days, drawn from its template) and the days it shows, `from` and `to` or
  `period` and `at`, as a calendar's.
- **Calendars**: `entry`, `from` and `to` or `period` and `at`, `view` (`agenda`, `day`, `week`,
  `month`, `year`), `header`, `of` (a view of another calendar's days), `events` (a list whose
  entries are drawn as bars over a `week` or `month`, from their `start` field to their `end`,
  said on the calendar or the list).
- **Top-level nodes**: `tick` (how often `on tick` runs).

Any parameter can be a formula: `background-color=$(late ? "#fee2e2" : "#ffffff")`.

## Formula operators

`+ - * / %`, unary `-`, `> < >= <= == !=`, `&& || !`, `cond ? a : b`. `+` joins text when either
side is text that doesn't read as a number.

## Formula functions

| function | gives |
| --- | --- |
| `today()`, `now()` | the local date; the moment now |
| `days_since(x)`, `minutes_since(x)` | whole days or minutes from `x` to now, negative in the future |
| `date_add_days(x, n)`, `date_add_hours(x, n)`, `date_add_months(x, n)` | `x` moved on; hours may be fractional, kept to the second; months keep the day, or take a shorter month's last |
| `same_day(a, b)` | whether two moments share a local day |
| `weekday(x)`, `day_of_month(x)`, `month_of(x)` | 1 (Monday) to 7; 1 to 31; 1 to 12 |
| `day(x)`, `week(x)`, `month(x)`, `year(x)` | sortable text: `"2026-11-03"`, `"2026-W45"`, `"2026-11"`, `"2026"` |
| `minutes_of_day(x)`, `millis_since_epoch(x)` | minutes since midnight; the moment as a number |
| `random(seed, ..., n)` | 0 to n-1, fixed by its seed |
| `pow(x, y)`, `exp(x)`, `ln(x)` | x to the power y; e to the power x; the natural logarithm - refused where there is no real result |
| `length(x)` | characters of x's text, 0 when empty |
| `quoted(x)` | x as a string literal, escaped as a save writes it - for composing a document's text |
| `fresh_key(list, ...)` | a key that no entry of the given keyed lists holds |
| `depth()` | an entry's depth in a tree list |
| `index()`; `column()`, `row()` | an array element's place; a grid cell's place, from 0 |
| `date()` | a calendar cell's own date |

## List methods (chained, read left to right)

| method | gives |
| --- | --- |
| `filter(\|x\| cond)` | the entries the condition holds for |
| `map(\|x\| expr)` | what the expression gives for each |
| `find(key)` | the entry of a keyed list holding that key |
| `first()`, `first(default)` | the first, or the default when there are none |
| `count()` | how many |
| `sum()`, `sum(\|x\| x/f)`, `avg()`/`average()` | total, mean |
| `max()`, `min()`, `max(\|x\| x/f)` | largest, smallest - of numbers, dates, timestamps or text, passing over what is empty |
| `reduce(start, \|acc, x\| expr)` | a fold |
| `cells()`, `row(n)`, `column(n)`, `at(c, r)` / `at(n)` / `at(date)` | grids, arrays, calendars |

A path can go on after a method: `Items.find("parser")/points`.

## Events

`on click` (a button, or a div that carries it), `on hold`, `on dblclick`, `on change` (a field edited by hand),
`on load` / `on unload` (a mount, or a named top-level node when the page opens it), `on tick`
(a named top-level node with `tick=`). `on load` and `on tick` may write only guarded fields.

## Actions

| action | parameters / what it does |
| --- | --- |
| `set (path, mode) = v` | write `v`; `mode="formula"` writes the formula itself; `from-list` + `key-field` + `key-value`, or `from-path`, copies a whole node over the target |
| `inc`, `dec (path, by)` | add or subtract (1 by default) |
| `toggle (path)` | flip a bool |
| `clear (path)` | drop the value, back to the template's |
| `append`, `prepend (list, template, with, value, from) { - f = v }` | a new entry; `value=` for plain lists; `from=` copies fields or a whole list |
| `ensure_in_list (list, key-field, key-value, template, position)` | the entry with that key, made from the list's template (or `template=`) if missing |
| `set_in_list (list, key-field, key-value, field) = v` | write one field of a keyed entry |
| `remove (list, key-field, key-value)` | take an entry away |
| `remove (path)` | take away the entry the path names; `remove (path="..")` in a button of an entry takes away that entry, no key needed |
| `move (from, key-field, key-value, to, at)` | to another list, or to place `at` |
| `sort (list, by, order, stable)` | reorder and write the order: `by="title"` or `by=$(\|x\| x/title)`, `order="desc"` |
| `clear_list (list)` | empty a list |
| `if (cond) { ... }` | run the inner actions when `cond` holds |
| `each (in, as) { ... }` | once per item; `t/done` inside with `as="t"` (default `item`) |
| `press (path)` | run another node's `on click` in the same change |
| `refuse = "why"` | stop the press and write nothing |
| `start_editing (path)` | open a field for typing |
| `fold`, `unfold`, `toggle_fold (path)` | fold a div |
| `narrow (path) = v` | fill or empty a box that narrows a list |
| `call (name, into) { - arg = v }` | ask the host: `open`, `open_file`, `new_file`, `new_document`, `undo`, `copy`, `look`, `describe`, `fold_drawer`, `source`, `save_profile`, `sign_out` and the account ones ("Asking the host for an operation") |
| `load_mount`, `unload_mount (path)` | bring a mount in, or let it go |

`key-field` defaults to the list's own `key`. Paths in actions start from the node carrying the
`on` block. `path="../node.param"` writes a parameter.

## Address forms

| form | where |
| --- | --- |
| `tab/div/field` | names of named nodes from the top; unnamed divs/tabs are skipped |
| `List/[key]/field` | an entry of a keyed list, everywhere (page, API, preview, templates) |
| `List/Template__n` | an entry of an unkeyed list, counted from 1, shifting on removal |
| `List[0]`, `List[-1]` | an entry by place, in action paths; never in formulas |
| `List[0]`, `List[field=value]`, `List[key=$(...)]` | an entry by place, by a field or by its key, in a div's `link=` ("A div that shows another node") |
| `List/[0]`, `List/[-1]` | an entry by place in a preview address, when no entry holds that key |
| `name#1` | the second of two siblings with one name |
| `Grid/C5`, `Array/C`, `Calendar/2026-10-20` | a grid cell, an array element, a calendar day |
| `MOUNT/Node/...` | through a mount |
| `<file.os/node>`, `<Catalog/[key]>` | a template in another file; values from a keyed entry |

## Spellings read for a while

`key_precision`/`keyPrecision`, `sort_by`, `on_top`, `keyField`, `keyValue`, `fromList`, `fromPath`, `from=` on `remove`, `path=` on `clear_list`,
the actions `set_now` and `set_now_ts` (and its `offsetSeconds`), `to=` on append, `remove_from_list`, `preload=true`,
`position="prepend"`, `horizontal-size`, `border`, `font-weight="bolder"`/`"lighter"`, the type
`checkbox` and its `on toggle`/`on check`/`on uncheck`, `span=` and `layout=` on a calendar, `kind=` on a
`string` or `textbox`, `mode="elapsed"`/`"remaining"` on a `timestamp`, `by="$(...)"` on `sort` and
`- colour = ...` in an entry still work, and show a problem naming the spelling to write - see the
specification's "Spellings read for a while". Never write them.
