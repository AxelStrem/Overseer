# Overseer Language Syntax Specification

## Overview

Overseer uses a custom domain-specific language (DSL) designed for defining hierarchical data structures with embedded logic, styling, and user interface elements. The syntax emphasizes minimal cognitive overhead while providing powerful features for personal data management.

## Core Philosophy

- **Unified hierarchy**: Data, styling, and logic coexist in the same structure
- **Minimal cognitive overhead**: Reduce the mental effort required to read and write code
- **Human-readable**: Files should be easily editable by technical users
- **Self-contained**: Everything needed for a feature is defined in one place

---

## Basic Syntax Rules

### 1. Node Declaration

```overseer
type NodeName (param=value, param=value) {
    // content
}
```

- **type**: Node type (e.g., `div`, `string`, `list`, `tab`, `int`, `float`) or `-` for automatically inferred type
- **NodeName**: Optional identifier for the node; Nodes with no name are transparent for the hierarchy, their children can be accessed as if they are immediate children of the parent node.
- **parameters**: Optional configuration in parentheses. A parameter's name is in kebab-case, `sort-by`, `key-field`; an action's name is a node type and stays in snake_case, `ensure_in_list`, `set_in_list`
- **content**: Nested nodes or values within braces

#### Type Inference with `-`

The `-` character can be used to automatically infer types in contexts where the type is determinable:

```overseer
// In templated nodes - type inferred from template field
div TaskTemplate (hidden=true) {
    string name = ""
    int priority = 0
}

list Tasks (entry=<../TaskTemplate>) {
    - {  // Type inferred as Task from entry= parameter
        - name = "Complete project"      // Type inferred as string
        - priority = 5                   // Type inferred as int
    }
}

// In lists with vanilla types
list Phases (entry=string) {
    - "Phase 1: Core File Operations"   // Type inferred as string
    - "Phase 2: Basic Content Display"  // Type inferred as string
}
```

#### Examples:
```overseer
// Named node with parameters
div Tasks (background-color=#F0F0F0, border-style=solid 1px gray) {
    // content
}

// Unnamed node
div {
    // content  
}

// Node without parameters
string TaskName {
    // content
}

// Simple data field
int Priority = 5

// Auto-inferred types in list entries
list Items (entry=string) {
    - "First item"    // string inferred from entry=string
    - "Second item"   // string inferred from entry=string
}

// Node created from a template
<../TaskTemplate> my_task {
    - name = "A new templated task"
}
```

#### Text that cannot be read

A line that cannot be read - a string without its closing quote, a `{` never closed, a stray word - does not stop the rest of the document from being read. It is passed over and left in the file as it stands, and the page says so in red on the nearest node, with its line: `The text on line 2 has no closing quote: string name = "A page`.

Inside a block it is the rest of the line, from where reading failed, that is passed over: `int a = 1 ?? note` still gives `a`. A `{` on that part of the line takes the block it opens with it, up to its `}`. A name stands on the same line as its type, so a word alone on a line is a node without a name and takes nothing from the line below.

Blocks can stand 200 deep inside one another. One deeper than that is passed over whole and left in the file in the same way.

### 2. Data Types

#### Primitive Types:
- `string`: Text data (single line)
- `textbox`: A box to type into - see "A form that fills an entry"
- `text`: Multi-line text with markdown support
- `int`: Integer numbers
- `float`: Floating-point numbers
- `date`: Date values, `"2026-10-18"`
- `timestamp`: A moment, RFC 3339 with its offset, `"2026-10-18T09:30:00+04:00"` - see "Showing
  values"
- `bool`: Boolean true/false, drawn as a checkbox
- `tags`: Several labels out of a list of them, drawn as chips - see "Tags"
- `enum`: One value out of a list of them, drawn as a chip and picked from that list - see "Enum"

#### Numbers

A number is written `12` or `-3`; a point or an exponent makes it a float: `1.5`, `1.`, `.5`,
`2e3`, `1.5E-7`. `inf`, `-inf` and `nan` are floats too, as whole words - like `true`, they are
values, not text, so a string that says `inf` is quoted; `info` is still a word. Formulas read
numbers the same way.

The field's type has the last word: `float x = 1` holds the float 1, and `int x = 1e3` the whole
number 1000. A float that is not whole stays one in an `int` field, as written. A float the engine
writes into a document is written so that it reads back the same: `1e20` and `1e-9` with an
exponent, infinity as `inf`.

#### Strings

A string is written in double quotes, and may run over several lines: a line break inside the
quotes is part of the value, as `\n` whether the file's lines end in `\n` or `\r\n`, and is
written back as the document's own line break. `\"`, `\\`, `\n`, `\t` and `\r` stand for a
quote, a backslash, a line break, a tab and a carriage return. When a string changes, it is
written back the way it was written: a value written over several lines keeps its line breaks
as lines, escaping only the rest, and any other - one written on one line, or one the document
did not hold before, as in an entry an `append` adds - is written on one line, its line breaks
as `\n`.

A parameter's value may also be a word without quotes: `key=title`, `layout=horizontal`. The
keywords - `true`, `false`, `null`, `none`, `default`, `auto`, `fit-content` and the colour
names - are keywords only as whole words, so `key=author` and `label=redish` are words.

`view="progress"` draws an `int` or a `float` as a bar, filled as far as its value goes: full at
`limit=`, which is `1` for a float - a share - and `100` for an int - a percentage. A value
outside 0 to the limit is drawn at the nearer end. The bar is the theme's `accent` on its `line`,
and `color=` fills it otherwise. It lies across its field, and stands upright, filling from the
bottom, when the field itself says `layout="vertical"` - that also puts the label above it, as on
any field; the layout a field takes from its container never turns a bar. A bar lying across a field
that states its `height` is that thick, the field edge to edge - a thin line along the bottom of a
card is `height=3px, width=100%`. The bar shows no
figure: a field beside it that reads it, `int shown (label="Done", suffix="%") = $(../done)`,
says the number, and `hover-text` can say it on request.

```overseer
float share (label="Read", view="progress") = 0.4
int pages (label="Pages", view="progress", limit=412, color=#16a34a) = 120
int level (view="progress", layout="vertical", height=120px) = 70
```

`view="icons"` draws an `int` as a row of icons, filled up to its value - a rating, a difficulty, an
energy level. Pressing the nth icon sets the number to n, as one change with whatever the field's
`on change` does. `limit=` says how many there are, `5` unless it says and 100 at most, `icon=` which
icon of the library, `star-filled` unless it says, and `color=` the colour of the filled ones, the
theme's `warning` unless it says; `font-size` sizes them. A value past the limit fills them all, and
one below 1 none. Where the field may not be changed the icons are drawn and cannot be pressed.

```overseer
int rating (label="Rated", view="icons") = 4
int effort (label="Effort", view="icons", icon="bolt-filled", limit=3, color=#dc2626) = 2
```

#### Container Types:
- `div`: Generic container for grouping and visual placement and styling
- `list`: Collection with CRUD operations and two entry types:
  - **Template node entries**: `list Tasks (entry=<../TaskTemplate>)` - structured objects following a template
  - **Vanilla type entries**: `list Names (entry=string)` - simple primitive values

  Entries of either kind can share a line: `list Names (entry=string) { - "Eve" - "Mallory" }` holds
  two. The dash of the next entry has a space on both sides, so `- well-known` is one value.

  A word alone after a dash is a value only where there is no field to name: in the block of an
  entry or an instance whose template has a node of that name, `- Comments` names the node and says
  nothing about it, as `- Comments { }` does.
- `grid`: A fixed number of cells in rows and columns, each made from one template or type - see
  "Grids"
- `array`: A grid of one row: a fixed number of elements, each made from one template or type -
  see "Arrays"
- `calendar`: A cell for every day, each made from one template or type and named by its date,
  showing the days in a range - see "Calendars"
- `tab`: One page of a tab system, anywhere a node can stand - in a div, a list, another tab.
  The tabs that share a parent are one system: a bar of their labels and one page showing at a
  time, drawn where the first of them stands. Two systems at one level are two divs. At the top of
  a document the parent is the document, and the bar is the page-wide one.
  - The parent's `layout` places the bar: above the pages when vertical, beside them when
    horizontal. A system of one tab draws no bar.
  - The header shows the tab's `label`, which may be a formula - a list whose entry template is a
    tab draws one page per entry, each headed by, say, `label=$(date)`.
  - A tab's own `hover-text` is what its header says. A parameter is the tab's alone, so what the
    tab holds says nothing of it.
  - Which tab is showing belongs to the viewer: kept for the session, never written to the file.
  - An unnamed tab, like an unnamed div, is no step of any address: putting part of a document on
    `tab (label="Rules") { ... }` changes nothing a formula, an action or the bot refers to.

#### List Entry Types

Lists support two distinct entry patterns:

**Template Node Lists** - for structured data:
```overseer
// Define a template (usually hidden)
div TaskTemplate (hidden=true) {
    string name = ""
    int priority = 0
    bool completed = false
}

// List using the template
list Tasks (entry=<../TaskTemplate>) {
    - {  // Type inferred as Task
        - name = "Complete project"
        - priority = 5
        - completed = false
    }
    - {  // Another Task entry
        - name = "Review code"
        - priority = 3
        - completed = true
    }
}
```

**Vanilla Type Lists** - for simple values:
```overseer
list Phases (entry=string) {
    - "Phase 1: Core File Operations"    // Type inferred as string
    - "Phase 2: Basic Content Display"   // Type inferred as string
    - "Phase 3: Interactive Editing"     // Type inferred as string
}

list Priorities (entry=int) {
    - 1    // Type inferred as int
    - 5    // Type inferred as int
    - 10   // Type inferred as int
}
```

#### Interactive Types:
- `button`: Clickable button with actions
- `chart`: A line, pie or bar chart of what its `plot`s say (see "Charts")
- `image`: A picture kept beside the document (see "Images")
- `audio`: A sound kept beside the document, drawn as a player (see "Sounds")
- `mark`: Something drawn with no value of its own, such as a grip (see "Marks")

#### Other nodes:
- `on <event>`: What happens when the node it is written in is pressed or changed: a block of
  actions (see "Actions and Events")
- `mount`: Another document's node brought in under a name (see "Mounting another document")
- `context`: A name handed down to everything inside a container (see "Contexts")

### 3. Value Assignment

```overseer
type FieldName = value
```

#### Examples:
```overseer
string Header = "My Task"
int Priority = 10
date Created = $(today())
bool Completed = false
enum Status (vocabulary="/Statuses") = "active"
```

A field that states no value has its type's empty one, or its template's (see "Templates and
Inheritance"): an entry of a list writes only what differs from the template it is made from.
`= null` says so outright - a field written that way states no value, and reads its `fallback`
or `default` if it has one (see "Showing values").

### 4. Formulas

Formulas use `$()` syntax and are evaluated at runtime:

```overseer
int DaysUntilDue = $(-days_since(../Due))
string Summary = $("Priority: " + ../Priority + ", Due: " + ../Due)
float Average = $(../Tasks/Data.average(Priority))
```

A formula can stand wherever a value can - a field's value, a parameter, an action's argument -
and is worked out again whenever what it reads changes.

Text in a formula is quoted, and a bracket inside it is part of the text: `$("a)" + "b")` is one
formula, `"a)b"`. It takes the escapes a document's strings do (see "Data Types"): `\"`, `\\`,
`\n`, `\t` and `\r`, so `$(acc + "\n")` adds a line break and `$("say \"hi\"")` holds quotes. An
escape nobody defined keeps both of its characters, so `"C:\Users"` says what it shows.

A formula can hold brackets 100 deep inside one another, and 1,000 operators in all; one past either
is an invalid formula.

#### Operators:
- Arithmetic: `+`, `-`, `*`, `/`, `%`; a `-` before a value negates it (`-day_of_month(showing)`, `-(a + b)`, `-Items.count()`), and an empty value stays empty
- Comparison: `>`, `<`, `>=`, `<=`, `==`, `!=`. Moments are compared by when they are, whatever
  offset each is written with: `"2026-01-01T12:00:00+02:00" == "2026-01-01T10:00:00Z"`
- Logic: `&&`, `||`, `!`
- Conditional: `condition ? value_if_true : value_if_false`, and `a ?: b` for `a` when it holds,
  else `b`
- String concatenation: `+` joins two values when either is text that does not read as a number
  (`"the id " + 7` is `"the id 7"`, and an empty field joins as nothing); otherwise it adds them
  (`"5" + "3"` is `8`)
- A colour can be written bare in a formula, `$(done ? #30a14e : "")`, and reads as the text
  `"#30a14e"`

#### Functions:

A moment can be given as a `date`, a `timestamp`, or text holding either; one with no offset is
taken as UTC, and a bare date as its midnight.

| function | |
| --- | --- |
| `today()` | the date today, in the local time zone |
| `now()` | the moment now, a timestamp |
| `days_since(x)`, `minutes_since(x)` | whole days or minutes from `x` to now, negative when `x` is still to come - `minutes_since(due) > 0` is overdue |
| `date_add_days(x, n)` | `n` days after `x`: a date stays a date, a timestamp a timestamp |
| `date_add_hours(x, n)` | `n` hours after `x`, a timestamp; `n` may be fractional, and is kept to the second: `date_add_hours(now(), 90 / 3600)` is a minute and a half from now |
| `date_add_months(x, n)` | the same day `n` months after `x`, or the last day of a month that is too short: a month after 31 January is 28 or 29 February. A date stays a date; a timestamp goes by its local day and keeps its local time. All three are an error when the result is outside the years 0000 to 9999 |
| `same_day(a, b)` | whether two moments fall on the same local day |
| `weekday(x)`, `day_of_month(x)`, `month_of(x)` | of the local day: 1 for Monday to 7 for Sunday; 1 to 31; 1 to 12 |
| `day(x)`, `week(x)`, `month(x)`, `year(x)` | the local day, ISO week, month or year `x` falls in, as text that sorts in time order: `"2026-11-03"`, `"2026-W45"`, `"2026-11"`, `"2026"`. A week belongs to the ISO year of its Thursday, so 2026-12-31 is `"2026-W53"` and 2027-01-04 is `"2027-W01"` |
| `minutes_of_day(x)` | minutes since local midnight, for a time of day |
| `millis_since_epoch(x)` | the moment as a number, for sorting by it |
| `depth()` | how deep the entry the formula is in stands in its tree, 0 at the top - see "Drawing a list as a tree" |
| `column()`, `row()` | the place, from 0, of the grid cell the formula is in - see "Grids" |
| `index()` | the place, from 0, of the array element the formula is in - see "Arrays" |
| `date()` | the date of the calendar cell the formula is in - see "Calendars" |
| `fresh_key(list, ...)` | a key no entry of the keyed lists given holds - see "A form that fills an entry" |
| `length(x)` | how many characters the text of `x` has - letters, not bytes, so `"привет"` is 6 - and 0 when it is empty: `Comments.sum(\|c\| length(c/body))` is how much was written |
| `quoted(x)` | `x` as a string literal, in quotes, with its quotes, backslashes, line breaks and tabs escaped as a save writes them - for text that composes a document: `$("tab main (label=" + quoted(../title) + ") {}")` |
| `random(seed, ..., n)` | a whole number from 0 to `n - 1`, fixed by its seed: every argument but the last. The same seed gives the same number on every pass and every machine, so it stays put until the seed changes - `random(today(), Quotes.count())` is a quote of the day; for a fresh draw on demand, seed it with a timestamp an action sets |
| `pow(x, y)`, `exp(x)`, `ln(x)` | `x` to the power `y`, `e` to the power `x`, and the natural logarithm of `x`. A whole result is a whole number, as arithmetic gives: `pow(10, 2)` is `100`. What has no real result is a formula error that says why - `ln(0)`, a negative `x` to a power that is not whole, a result too large to hold. `1 / (1 + pow(10, (b - a) / 400))` is the chance a rating `a` beats a rating `b` |

### 5. Path References

Use filesystem-like paths to reference other nodes. A path starts from the node the formula
belongs to - a field, or for a parameter or an action, the node that carries it:

```overseer
./Data/Header        // this node's own Data, and its Header - and only this node's
../Task              // the parent's Task: `..` is one step up
../../Statistics     // the grandparent's Statistics
Data/Header          // Data looked for on this node, then on each ancestor in turn
/Tasks/Data          // from the nearest ancestor holding a Tasks, else the top of the document
```

`./` and a bare name find the same thing when it is there. The difference is what happens when
it is not: a bare name goes on looking through every ancestor, up to the top of the document, and
`./` stops, so it names this node's field or nothing. Action paths take the same forms -
`set (path="./done")`.

A path finds what it says and nothing else. A bare name is a child of this node or of an
ancestor, never something deeper below one; every other step is a child of the node the step
before it reached. A name that is not there - misspelt, or moved into a named div - is a problem
shown on the field, never some other node of that name found further up or further down.

A path that ends in `.name` reads a parameter of the node it reaches rather than its value:
`$(../title.label)`, `$(../stage.color)`. A bare name is looked for among parameters too: on this
node and then on each ancestor, its children before its parameters, so `$(label)` reads the label
of the node it sits on, unless the node has a child called `label`. The last step of any path is
read the same way: `$(../box/limit)` is `box`'s child `limit`, else its parameter `limit`.

A div with no name is layout and nothing else, and is no step of any path. A field in a row inside
`div Box` counts `..` from Box, exactly as it would outside the row, so grouping fields for the
look of them changes nothing they read. The div's own parameters and actions are its container's
business: `./show` on one reads the container's `show`, and its `..` is the container's parent.

Another document is reached through a mount rather than a path - see "Mounting another document".

### 6. Entries of a list

An entry of a list is named in one of three ways, and which one depends on who is naming it.

- **By its key, `[key]`.** A list that says `key="handle"` names each entry by what its `handle`
  holds: `project/Items/[parser]/stage`. This is the address the page, the server API
  ([API.md](API.md)) and `scripts/preview.mjs` use, and an action's path takes it too,
  `set (path="../Modules/[Oscillator]/inputs")`. It stays the entry's whatever is added or
  removed around it. A `/`, `[`, `]` or `\` inside a key is escaped with `\`.
- **By its place, `[n]`**, in an action's path: `../Comments[0]` the first entry, `[-1]` the last,
  counting from the end when the number is negative (see "Opening a field for editing").
- **By its template and place, `<Template>__n`.** An entry written without a name is named after
  its list's template and its place, counted from 1: `History/Bought__1`, `Bought__2`. In a list
  without a key this is the entry's address, and it shifts when an entry before it is removed -
  the reason `key=` is worth declaring. In a list of plain values the type stands for the
  template: `string__1`, `int__2`. Actions and formulas can name an entry this way too.

Two nodes of one name at one level are `name` and `name#1`, in an address as in a path and in an
action's path as in a formula's. A div with no name is looked through as it is everywhere: two
`card`s each in a row of its own are `card` and `card#1`.

A formula does not index a list. It reaches entries through the list's methods: `find` for an
entry by its key, `filter` for those that match, `first` for the first of what is left. A path
can go on from what a method gives, and end in a method again, read left to right.

```overseer
int points = $(/project/Items.find("parser")/points)
int subtasks = $(/project/Items.find("parser")/parts.count())
string first_open = $(Items.filter(|x| x/stage != "done").map(|x| x/title).first(""))
```

Actions that change a list name their entry by a key field and value instead -
`remove (list="/project/Items", key-field="handle", key-value=$(../handle))` - see "Actions and
Events". A button in an entry can take its entry away without a key, `remove (path="..")`, which
works for a list that has none, and whatever the entries beside it hold.

A list keyed by a date or a timestamp can say `key-precision="day"`: then two moments on the same
UTC day are one key, so an action that finds an entry by `key-value=$(now())` finds the day's
entry whatever the time.

#### A div that shows another node

A div that says `link=` draws another node in its own place: the node's parameters where the div
says none of its own, and everything under it. What is typed or pressed inside goes to the node
it shows, at that node's address, so the div is a view and holds nothing itself. A day picked by
a date, shown and filled in where the picker is:

```overseer
div (hidden=true) {
    div Day (layout="horizontal") {
        timestamp day (label="Day", precision="day") = $(today())
        int glasses (label="Glasses") = 0
        string note (label="Note") = ""
    }
}

tab water (label="Water", mutable=true) {
    list Days (entry=<Day>, key="day", key-precision="day", hidden=true)

    div picker {
        timestamp picked (label="Day", precision="day", mutable="guarded") = $(today())

        div shown (link="/water/Days[key=$(../picked)]", phantom-materialize="append-on-edit") {
            note (label="How it went")
        }
    }
}
```

- **The path** is written as a path is (see "Path References"): `/` at the start starts from the top
  of the document, and anything else from the div's parent, with `..` one step up and `name#1`
  the second of two siblings of one name.
- **An entry of a list** is a step written onto the list's name:
  - `Days[0]` - the entry at that place, counted from 0, as an action's path counts;
  - `Days[glasses=3]` - the first entry whose `glasses` holds that value, which may be quoted;
  - `Days[key=...]` - the entry whose key holds it, `key` standing for whichever field the list's
    `key=` names.

  A value is compared as the list's `key-precision` reads it, and an empty one names no entry.
- **A `$(...)` in the link** is worked out from the div itself, so `../picked` is the div's
  sibling, and the link follows it: pick another day and the div shows that day.
- **The div's children** change how what it shows is drawn, never the node itself. A child named
  as a node under the target gives that node its own parameters - above, `note` is labelled "How
  it went" here and "Note" in the list - and children under it do the same one level down. A child
  that names nothing there is not drawn. The div's own `on` blocks stay its own.
- **A link that leads to a further link** is followed up to six deep.

The node shown is a container: a div, or an entry made from a template. A link to a single field
or to an entry of a list of plain values draws nothing.

When a `key=` step or a field step names an entry the list does not have yet, the div shows what
that entry would be: the list's `entry` template, with the key filled in. `phantom-materialize`
says when that entry is made:

| value | the entry is made |
| --- | --- |
| `none` (the default) | never - the preview cannot be changed into anything |
| `append-on-edit`, `prepend-on-edit` | by the first edit or press inside the div, at the end of the list or at its start; making it and the edit are one change, which one undo takes back |
| `append-on-access`, `prepend-on-access` | as soon as the div is drawn |

The day a person has not recorded yet is shown ready to fill in, and is written only once they
write in it. Which end of the list it goes to matters only to the file, because the list
is read in the order its `sort-by` says.

The server works out the entry a link names even when the list's `window` leaves it out (see
"Showing part of a list").

### 7. Lists

A list in a formula is a chain of methods, each taking what the one before it left. A method that
looks at each entry takes a lambda, `|x| ...`, where `x` is the entry and `x/field` one of its
fields; in a list of plain values `x` is the value.

| method | |
| --- | --- |
| `filter(\|x\| condition)` | the entries the condition holds for |
| `map(\|x\| expression)` | what the expression gives for each entry |
| `find(key)` | the entry of a keyed list holding that key |
| `first()`, `first(default)` | the first of them, or the default when there are none - also when a path follows, `.first("")/title` |
| `count()` | how many there are; it takes no lambda - `filter(...).count()` counts the ones that match |
| `sum()`, `sum(\|x\| x/field)` | their sum, or the sum of what the lambda gives |
| `avg()`, `average()`, and with a lambda | their mean |
| `max()`, `min()`, and with a lambda | the largest and smallest of them, or of what the lambda gives - numbers, dates, timestamps or text |
| `reduce(start, \|acc, x\| expression)` | folds them into one value, from `start` |

```overseer
int open = $(/project/Items.filter(|x| x/stage != "done").count())
int points = $(/project/Items.sum(|x| x/points))
float average = $(Readings.avg(|x| x/systolic))
date latest = $(Readings.max(|x| x/day))
```

`sum`, `avg`, `average`, `max` and `min` also take an expression without a lambda, worked out with
each entry as the node it is read from: `Tasks.average(priority)` is `Tasks.average(|x| x/priority)`.
In it `x` is the entry, or the value in a list of plain values, `Scores.sum(x * 2)` - unless the
entry has a field named `x`, which is then what `x` reads.

An argument a method does not take is an error, as one it lacks is.

What comes to nothing is empty, and joins as nothing: `first()`, `max()`, `min()` and `avg()` of
no entries, a list that is not there, and what a `map` lambda gives for an entry it fails on.
`sum`, `avg`, `max()` and `min()` pass over what is empty: `Tasks.map(|x| x/due).min()` is the
earliest date there is, whichever tasks have none. `max()` and `min()` are empty only when there is
nothing else.

A `tags` field read by a formula is a list of its labels (see "Tags").

#### A parameter that picks from each entry

A parameter that takes a value from each entry of a list takes either the name of a field or a
lambda, and the two say the same: `sort-by="title"` is `sort-by=$(|x| x/title)`. These are a
list's `sort-by` and `parts`, a plot's `x` and `y`, the `sort` action's `by`, a board's `by`, a
canvas's `x` and `y`, a tree's `tree`, and the `by` of a box that narrows a list. A list sorted by
a moment, by `sort-by` or by `sort`, is in the order they happened, whatever offsets they are
written with.

```overseer
list Tasks (entry=<Task>, view="board", by="stage", sort-by=$(|x| x/points > 3 ? 0 : 1)) { }
list Lanes (entry=<Task>, view="board", by=$(|x| x/stage)) { }
```

A board, a canvas and a tree write the field back - a drop into a column, a card dragged, an entry
moved under another - and a narrowing box searches it, so there a lambda must read one field of
the entry, and means that field. One that works something out, `by=$(|x| x/points > 3 ? "big" :
"small")`, has no field to write: the list shows a problem saying so, and is drawn as though the
parameter were not there.

#### Showing part of a list

A long history costs what it costs to resolve, and most of it is not on screen. `window` says
how many entries to keep, `sort-by` says which ones those are — and the window is applied
before the entries are instantiated, so the rest is work never done rather than work thrown
away.

```overseer
list History (entry=<Day>, key="day", window=3,
              sort-by=$(|x| 0 - millis_since_epoch(x/day))) { }
```

What is left out is still in the file and still saved; it is simply not resolved. A note under
the list says how many entries that was. A list a template gives is windowed as one the document
writes.

A window decides what is drawn, not what the list holds. Anything that reaches an entry left out
finds it as it would be in view, with its template and its formulas worked out: a total over the
whole list, a `find` of an old entry by its key, a read of one by its address, a button writing
to one, a div whose `link=` names one by its key. Only what is reached is worked out - a `find` pays for the entry it finds, a sum for every
entry it adds up - and the list still draws its window.

A reader can ask for more: the note under the list offers one window more each time it is
pressed. That is kept for the reader alone, as long as they are looking - the file, every other
page and the bot still see the window the document states, and nothing is written or taken back.
A chip naming an entry the list does not draw asks for that entry alone, kept in view for the
reader the same way.

#### Showing the last few entries

A list read from its end - the comments on a task, a log - can keep what came earlier out of the
way. `show-last` says how many of its last entries to show:

```overseer
list Comments (entry=<Comment>, show-last=2) { }
```

The entries keep their order. A line over them says how many earlier ones there are, with a
button that shows them all and puts them away again. That is how somebody is looking, as a fold
is: the page keeps it for that tab and nothing is written. An entry just added is shown beside
those already on the page, so the one being answered stays in sight until the list is next drawn.
What leads to an earlier entry - a chip naming it, `start_editing` - shows them all, and a box
that narrows the list searches them too.

Only the page leaves anything out: the list is worked out whole, and formulas and the server's
answers have every entry. For a history too long to work out, there is `window`. A list with a `view` or
a `tree`, or whose entries are tabs, is always shown whole.

#### Keeping a list in parts

A history that grows without end can keep its entries in files of their own. `parts` says, as a
formula over an entry, which part it belongs to, and each part is a file beside the document,
under its name: the parts of `History` in `overseer.os` are `overseer.parts/History/<part>.os`.

```overseer
list History (entry=<Finished>, key="handle", parts=$(|x| week(x/finished_at))) { }
```

It is still one list. Its entries are addressed, read and written exactly as though the document
held them - `project/History/[handle]` - and its formulas see all of them: the document's own
first, as it writes them, then each part's, in the order of the parts' names.

Each entry lives in the part its key names, and the document holds none of them. There is nothing
to move from one file to another as time goes on: a write to the list puts each entry where its key
says, so a new week simply starts a new file, and an entry whose key changes moves to its new part.
Either is one change, and one undo takes it back - a part the change made is taken away again. A
part holds the list and its entries as the document's writer writes them, against the document's
template, so what an entry leaves out is still its template's:

```overseer
list History {
    - {
        - handle = "stages"
        - finished_at = "2026-11-02T22:45:50Z"
    }
}
```

An entry the document itself holds - one written before the list had parts - goes to its part the
next time the list is written, so giving a list `parts` and writing it once moves it into parts. An
entry whose key cannot be worked out, or cannot name a file (empty, starting with a dot, or holding
`/`, `\`, `:` or the like), stays in the document, and the list says why. A part left with no
entries is kept, empty. A part that does not parse as a whole - a merge left half-done - is never
written over: the list says which, its entries are not read, and an entry that belongs in it waits
in the document until it reads again. The `.parts` folder holds no documents of its own, and the
server does not list what is in it.

A list keeps its parts beside the file it is in, so a list a template gives keeps them beside each
document made from it. The folder is named by the list alone, so two lists with parts in one
document need names of their own: two of one name are not written to their parts, and say so. A
list in a mounted document is read without its parts.

A list with parts and a `window` reads its parts from the newest back, as many as its window needs,
and an older one only when "more" reaches it: a part nothing reaches is never read into the list, and nothing in
its entries is worked out. So the window is taken from the last parts by name, which is the newest
when the parts are periods (`week`, `month`) and `sort-by` puts the newest first. The note under the
list says how many entries are left out in all: those of the parts it left are counted from what the
server keeps of each part, made once and again only when the part changes, so a part counted is not
read on the next open. Whatever reads the list as a whole still sees all of it:

- a formula anywhere in the document, or in a template it is made from, that names the list -
  a `find` in it, a `reduce` over it, a `link` or a `context` naming it - has every part read,
  unless a summary answers it (below). A name in an action is not counted: an action that looks
  in the list for an entry it has not read runs again with every part read;
- a read of the list or of anything in it over the API, and a write to an entry, have every part
  read; an append to the list does not, and puts the entry into its part as it is on disk.

An append checks its key against the entries the list has read.

A total over the list does not need its parts read. A chain of `filter` and `map` ending in
`count()`, `sum`, `min`, `max` or `avg` is answered from the entries the list has read and from
a summary of each part it has not: what the chain makes of that part's entries. `fresh_key` reads
the keys of the parts the same way. A summary is made the first time a part is needed, and made
again only when the part changes, so an append to this week's part leaves the older ones' summaries
as they were. A chain is summarised when each of its lambdas reads only its entry: the entry's
fields, constants, and functions of them that read nothing else (`week`, `same_day`,
`millis_since_epoch` and the like, but not `today`, `now` or `days_since`). One condition of the
first filter may compare one of these with the reader instead, joined to the rest by `&&`: a field,
or a function of the entry's fields alone, such as `day(x/finished_at)`. A summary then keeps what
each entry gave under what that side gives for it, and each reader looks up its own value. That
condition may instead ask whether a `tags` field of the entry holds the reader's value,
`x/labels.filter(|t| t == ../tag).count() > 0`: the entry is then kept under each of its tags, once
however often it holds one:

```overseer
int kids = $(/project/History.filter(|x| x/parent == ../handle && x/status != "cancelled").count())
float done = $(/project/History.filter(|x| x/parent == ../handle).map(|x| x/points).sum())
int that_day = $(/project/History.filter(|x| day(x/finished_at) == ../day).sum(|x| x/points))
int tagged = $(/project/History.filter(|x| x/labels.filter(|t| t == ../tag).count() > 0).sum(|x| x/points))
timestamp last = $(/project/History.map(|x| x/finished_at).max())
```

A chart's plot over the list draws one point per entry without its parts read either, when its
`source` is a chain of `filter`s over it and those filters and its `x` and `y` each read only the
entry, as above. The parts not read give their points from a summary, and the
entries the list holds are drawn as they are. A bar or pie plot, and a plot whose lambdas read
anything beyond the entry, has every part read:

```overseer
chart per_task (curve="trend") {
    plot cost (source=$(/project/History.filter(|x| x/status != "cancelled")),
               x=$(|x| x/finished_at), y=$(|x| x/Agents/Work.sum(|r| r/cost)))
}
```

Any other formula naming the list has every part read, and gives the same answer. A lambda that
reads the clock, `.map(|h| minutes_since(h/done_at)).min()`, is the usual case: it can be written as
`minutes_since(... .map(|h| h/done_at).max())`. The list then says which formula made it read
everything (the preview lists that among its problems, and `OVERSEER_PROFILE` prints it). A field of
the entry that a formula works out, read by the chain, has every part read too.

A `vocabulary` naming the list, its own or a `context vocabulary` (its value, or an element of its block), does not have its parts read
either. What a chip is drawn from - each entry's key, `name`, `title`, `color`, `icon` and `shape` - is
summarised the same way for the parts not read, so a `<#key>` naming an old entry draws as it would
with every part read. That entry is not in the page until its chip is pressed, which reads the list
back as far as it and then shows it. A
field the template works out by a formula is worked out again for each of those entries when the
formula reads only the fields beside it (`../status`) and what it names from the document's top -
a closed item's chip in its status's colour,
`$(/project/Statuses.filter(|s| s/tag == ../status).map(|s| s/color).first())`. Any other formula
there has the vocabulary read every part.

#### Moving entries by hand

`movable=true` lets a list's entries be dragged: to another place in the list, or into another
movable list whose entries are made from the same template, which is how a board of columns is
built - or into a lane of a movable board, which also gives it the lane's value (see "Drawing a
list as a board"). A drag is a write, so it needs writes allowed there (`mutable`). A list drawn in an order
of its own (`sort-by`) takes an entry dropped into it from elsewhere and puts it where its order
says. By hand, its entries are reordered only among those its order ties: those it draws in the
order the file has them, so that is the order a drag writes. The entry moves in one change: it is
never in both lists or in neither, and one undo puts it back.

On a list drawn as a tree, `movable=true` keeps an entry among its siblings, and
`movable="anywhere"` lets it go anywhere in the tree - see "Drawing a list as a tree". A tree's
entries are not dragged into other lists, nor theirs into it.

An entry can say it stays where it is with `movable=false` of its own, usually in its template and
often as a formula, while the rest of its list moves around it:

```overseer
div Item (movable=$(pinned == false)) {
    string title = ""
    bool pinned = false
}
```

Together the two keep pinned entries on top while the rest are dragged around below them:

```overseer
list Items (entry=<Item>, movable=true, sort-by=$(|x| x/pinned == true ? 0 : 1)) { }
```

```overseer
list Todo (entry=<Card>, movable=true) { }
list Doing (entry=<Card>, movable=true) { }
list Done (entry=<Card>, movable=true) { }
```

`copyable=true` lets a list's entries be copied by dragging: the entry stays where it is, and a
copy of it, with every value it writes, goes where it is dropped. The copy can go into the list
itself, or into any list or lane of a board made from the same template that says `movable=true`
or `copyable=true`. A list that says both moves an entry when it is dragged, and copies it when it
is dragged with Ctrl held, or Option on a Mac. One that says only `copyable=true` copies with
every drag, as a palette does. The key counts at the moment the entry is let go, and the dragged
entry shows a "+" while the drag would copy. A keyed list never takes a copy whose key it already
holds, so its own entries are copied only into other lists. An entry that says `movable=false`
can still be copied. A copy is one change, and one undo takes it back. Copying is not available
on trees, canvases or touch screens, where there is no key to hold.

```overseer
list Palette (entry=<Card>, key="name", copyable=true) { }
list Week (entry=<Card>, movable=true, copyable=true) { }
```

An entry is picked up by what lies around its values - the space of the entry and of its fields,
their labels, the gaps between them - never by a value itself, so a value's text can still be
selected. On a phone an entry is picked up by holding it still for a moment, since a finger that
moves at once is scrolling. A grip in the entry (`mark (type="grip")`, see "Marks") picks it up
from anywhere, and at once under a finger.

#### Sorting a table by its columns

`sortable` names the fields a reader may sort a table by. Each of their headings shows a sort
icon, and a click on it turns the column's sort from none to descending, to ascending, and back
to none. The column clicked last decides first, and the ones sorted before it break its ties.
With no column sorted, the list is in the order of the document again. A list with an order of its
own (`sort-by`) keeps it first, and a column sort orders the entries it ties: what it keeps on top
stays on top.

```overseer
list Items (entry=<Item>, view="table", header=true, movable=true,
            sortable="handle, stage, flags, points") { }
```

A sort is how somebody is looking, like a fold: it lasts as long as the page is open, and
nothing of it reaches the document. An `enum` sorts in the order its vocabulary lists its values,
and `tags` as a number with a bit for each tag it holds, a tag later in the vocabulary taking a
higher bit; numbers, dates and timestamps sort by value and anything else as text. An empty value
goes last whichever way the column sorts. While a reader has a list sorted, its entries cannot be
dragged, even if it is `movable`. Outside a table view `sortable` does nothing.

#### Drawing a list as a board

`view="board"` draws one list in columns, by the value its entries hold in an `enum` field named
by `by`: one column for each value of the field's vocabulary, in the order the vocabulary lists
them, headed by the value's chip and how many entries it shows. A value the vocabulary does not
hold gets a column of its own at the end, so nothing in the file goes unseen - with an empty
vocabulary, that column is the whole board. A `by` that names a field which is not an `enum` has
no values to make columns of, and the list is drawn as an ordinary list.

```overseer
list Tasks (entry=<Task>, view="board", by="stage") { }
```

Dragging an entry into another column writes that value into its field, exactly as picking it
from the field's chip would: the field's `on change` runs with it as one change, `mutable` is
respected, and a value the field `withhold`s takes no drop. Nothing moves in the list itself -
an entry stands in its column where it stands in the list - so a filter, `sort-by` and `window`
work on a board as on any list. Unlike `movable=true`, which moves entries between lists, this
keeps every entry in one list and moves it by what it says.

The lanes stand side by side as columns. `layout="vertical"` stacks them as rows instead, each
headed by a band in its value's colour, with its entries running across and wrapping - the shape
of a tier list.

A board that also says `movable=true` keeps an order within its lanes, and trades entries with
the movable lists made from the same template. An entry dropped among a lane's entries is moved
there and takes the lane's value, in one change: the field's `on change` runs with it, and one
undo takes all of it back. An entry dragged out of the board into a plain list is only moved,
and keeps its value.

```overseer
list Ranked (entry=<Food>, view="board", by="tier", layout="vertical", movable=true) { }
list Unranked (entry=<Food>, layout="horizontal", movable=true) { }
```

#### Drawing a list as a canvas

`view="canvas"` draws one list as cards on an open area, each at the position its entry holds in
two number fields named by `x` and `y`, in pixels from the area's top left. Related entries can be
grouped by where they stand rather than by a column.

```overseer
div Card (layout="vertical") {
    string title = ""
    float x (hidden=true) = 0
    float y (hidden=true) = 0
}

list Notes (entry=<Card>, view="canvas", x="x", y="y") { }
```

Dragging a card to another spot writes both fields as one change: each field's `on change` runs
in it, one undo takes all of it back, and `mutable` is respected as for a board. Nothing moves in
the list itself, so a filter, `narrows`, `sort-by` and `window` work on a canvas as on any list.
Several cards are moved together by picking them first - a click with Ctrl, Cmd or Shift held
picks a card or lets go of it, and a band dragged with the mouse on the bare area picks every card
it touches; Escape or a click on the bare area lets go of them all. Dragging one of the picked
cards carries the others by as much, and letting go writes every one of them as one change, one
undo taking it all back. A finger moves one card at a time.

An entry stands where its two fields say, the template's values included: a new entry is placed
at the template's values, and several may stand piled there until they are dragged apart. The
area grows to hold its farthest card and scrolls both ways, by touch too. A card is the entry
drawn as anywhere else, as wide as its template's `width` says, or 220px.

`lines=` names fields of the entries that name other entries of the same list by their key - a
`string` or an `enum` holding one, a `tags` holding several - and the canvas joins each card to
the cards it names with a line drawn under them. The field, as the template writes it, says how
its lines look: `line-color`, `line-style` (`solid`, `dashed` or `dotted`), and `line-arrow=true`
for a relation one way, drawn with a head at the card named, or at both ends when the two cards
name each other. A relation without an arrow is mutual, and is drawn once for a pair whichever
side names it. Pointed at, a line says what joins the cards, with the field's label: "SEARCH needs
TAGS". A key that names no entry, and a card filtered out, draw no line.
Since the field can be a formula, any rule for which cards are joined is a field of the entry.

```overseer
div Idea (layout="vertical") {
    string name = ""
    tags needs (vocabulary="/Ideas", line-arrow=true) = ""
    tags clashes (vocabulary="/Ideas", line-color="#be123c", line-style="dashed") = ""
    float x (hidden=true) = 0
    float y (hidden=true) = 0
}

list Ideas (entry=<Idea>, key="name", view="canvas", x="x", y="y", lines="needs, clashes") { }
```

`w=` and `h=` name two more number fields, which size each card in pixels, whatever its template's
width says. A card of such a canvas has a grip at its bottom right corner: dragging it resizes the
card, no smaller than 40px either way, and letting go writes both fields as one change, as a drop
writes its place, with `mutable` respected. Without them a card sizes itself.

`under=` names other lists, by their addresses and separated by commas, each drawn as a canvas of
its own, to be drawn on this canvas's area behind its cards and their lines - areas marking which
cards belong together, swimlanes, a picture to place cards over. Each is placed and sized by its
own fields, and is drawn there instead of at its own place in the document. An entry drawn under
another canvas is dragged by its first node shown - its title, or a row holding it - or by a grip
anywhere in it; the rest of it is the bare area of the canvas it lies under, where a band starts
and a click lets go of the picked cards. Dragged with Alt or Shift held, it carries the cards whose
top left corner stands inside it, and the drop writes them all as one change.

```overseer
div Zone (layout="vertical", background-color="#2563eb14") {
    string title (font-weight="bold") = "zone"
    float x (hidden=true) = 0
    float y (hidden=true) = 0
    float w (hidden=true) = 400
    float h (hidden=true) = 300
}

list Notes (entry=<Card>, view="canvas", x="x", y="y", under="/Zones") { }
list Zones (entry=<Zone>, key="title", view="canvas", x="x", y="y", w="w", h="h") { }
```

#### Drawing a list as a timeline

`view="timeline"` draws one list across days, a column a day: each entry is a bar from the day
in the `date` or `timestamp` field named by `start` to the day in the one named by `end`, the
days of the month and the months themselves named above. Bars that overlap are put in lanes of
their own, each in the first lane free on its first day, and the others share one. A lane is as
tall as its tallest bar. A timestamp counts as the day it falls on. An entry with no end, or an
end before its start, is one day, and one with no start is not drawn.

```overseer
div Kind (layout="horizontal") {
    string tag = ""
    string color = "#6b7280"
}
list Kinds (entry=<Kind>, key="tag", hidden=true) {
    - {
        - tag = "game"
        - color = "#2563eb"
    }
    - {
        - tag = "art"
        - color = "#d97706"
    }
}

div Jam (layout="horizontal", background-color=$(kind == "game" ? "#dbeafe" : "#fde68a")) {
    string title (label="", font-color="#1e293b", mutable=false) = ""
    date starts (hidden=true) = ""
    date ends (hidden=true) = ""
    enum kind (hidden=true, vocabulary="/Kinds") = "game"
}

list Jams (entry=<Jam>, key="title", view="timeline", start="starts", end="ends", from=$(../showing), to=$(date_add_days(../showing, 41))) { }
```

A bar is the entry drawn from its template, as anywhere else, so the template says everything
about it: its colour and border by its style, which can be formulas of the entry; what it shows
by its fields; what a press does by `on click` and `on hold` on it; what it says on hover by
`hover-text`; and more about it in a `foldable` div, or in one that also says `float=true` and
opens over the page beside the bar. The days decide a bar's width, whatever its template's
`width` says, and what does not fit in its days is cut off at its end.

The days shown are said as a calendar says its range (see "Calendars"): `from=` and `to=`, which
may be formulas, or `period=` - `"day"`, `"week"`, `"month"` or `"year"` - holding `at=`, today when
it says nothing. A range read from a guarded date moves with buttons that step it, for whoever
pressed. With none of them, the timeline runs from the first start to the last end among its
entries. A bar that runs on past the range is drawn cut square on that side, and one with none of
its days in it is not drawn. Weekends are shaded, today is marked with a line, and `header=false`
leaves the names of the days and months out. The days scroll sideways where they are wider than
the page.

Where the entries may be changed, a bar dragged sideways moves its entry by whole days, its start
and its end alike, and a bar dragged by either side moves that side alone, never past the other;
an entry with no end that is stretched gets one. Each drag is one change, with each field's
`on change` run in it, and a timestamp keeps its time of day. A timeline's entries are not
reordered by dragging, whatever `movable` says.

Nothing moves in the list itself, so a filter, `narrows`, `sort-by` and `window` work on a timeline
as on any list, and a bar the filter hides keeps no lane. A `start` that names no `date` or
`timestamp` field of the entries has no days to lay them on, and the list is drawn as an ordinary
list.

#### Drawing a list as a tree

`tree=` draws a list as an outline: each entry under its parent, indented by its depth, with lines
joining it to its parent and a chevron on each entry that has children. It names what makes the
hierarchy, which can be either of two things:

- **A list inside each entry** that holds its children, made from the same template - the entries
  nest in the file, and a total over a branch is a plain `sum`:

  ```overseer
  div Part (layout="horizontal") {
      string name = ""
      int own = 1
      int total = $(own + Parts.sum(|x| x/total))
      list Parts (entry=<Part>, key="name") { }
  }

  list Parts (entry=<Part>, key="name", tree="Parts") { }
  ```

- **A field of each entry naming its parent's key** - the entries stand side by side in the file,
  as a project tracker's items do, and an entry keeps its address whatever its parent:

  ```overseer
  list Items (entry=<Item>, key="handle", tree="parent") { }
  ```

Either way the tree is drawn as one run of rows, each as wide as the list allows at its depth,
and each entry keeps its own address - `o/Parts/[Car]/Parts/[Engine]/name` for a nested one. The
order is worked out as it is drawn, and nothing in the file has to keep it: an entry stands under
its parent, and siblings stand in the order the list shows them, so `sort-by` and a column a
reader sorts by order the siblings under each parent, and a child never leaves its parent. An
entry whose parent is not in the list is drawn at the top, and so is the first of a cycle of
entries naming each other, so nothing in the file goes unseen.

`depth()`, in any formula inside an entry of a tree - a field of it, or a parameter of the entry
itself - is how deep that entry stands, 0 at the top: how many lists of the tree it is nested in,
or how many parents up its chain goes. A chain that meets a parent not in the list, or a cycle,
ends there, and every entry of a cycle is 0. Outside an entry of a tree it is an error. The
indent is the tree's own, `indent=`, and a `margin-left` of a row does not change it.

```overseer
string details (hidden=$(depth() > 1)) = ""
```

A tree that is also `view="table"` keeps its columns aligned: each row is as wide as the table,
and only one column stands in by depth and carries the lines and chevrons - the column of the
list's `key`, since that is what a parent names, or the first column where the key is not one.
The elbow comes in at the middle of the row's first line, below which the row's own lines (a
`span="row"` field, a fold opened) may follow.

A chevron folds the branch under its entry away and brings it back. The fold is how somebody is
looking, never written: it is kept by the entry's key, in that tab, as a foldable div's is.

A box narrowing a tree looks at every depth. An entry that matches is shown with its ancestors,
which are dimmed where they do not match themselves, and the rest of the tree is hidden. `window` counts top-level branches, each kept whole, and the
note under the list says how many branches it left out.

`indent=` on the list is how far each depth stands in (`18px` unless the theme's `tree` key says
otherwise). The theme's `tree` key says how the lines look: `indent`, `color` (the theme's `line`
where it says none), `thickness` (`1px`), `style` (`solid`, `dashed`, `dotted`, or `none` for no
lines), and `elbow`, how far down a row its line comes in - the middle of the row unless it says,
such as `"14px"`. Without lines, the chevrons and the indent show the hierarchy alone, and in a
table the whole row stands in by its depth - its frame, colours and shadow with it - while the
key's column gives up the room, so the columns after it stay aligned. `stand` says which of a
table's parts stands in: `"column"`, the key's column, with the lines drawn in it (where there are
lines), or `"row"`, the whole row (where there are none). A table that says `stand = "row"` and
draws lines draws them in the gutter its rows leave on the left, where no row lies: each parent's
line half an indent before its children's edge, coming into each child at its first line.

`movable=true` on a tree lets an entry be dragged among its siblings, its whole branch with it.
`movable="anywhere"` also lets it go anywhere in the tree: the gap between rows it is let go in
says where, and how far right or left it was carried, one depth for each `indent`, how deep - as in
an outliner. In a tree whose entries hold their children, that moves the entry into its new
parent's list; in one by a parent field, it writes the parent field and moves the entry in the file
next to its new siblings, as one change with the field's `on change` run in it. Its children stay
where they are in the file, since they name it. An entry never goes under itself or its own branch:
that is refused even when asked for some other way than a drag, as is a parent change under
`movable=true`. A tree by a parent field kept in an order of its own (`sort-by`) moves the same way,
but only to where that order puts it among its new siblings - the file's order decides only among
the ones it ties with; a nested one kept in an order is not moved at all.

```overseer
list Parts (entry=<Part>, key="name", tree="Parts", movable="anywhere") { }
```

### 8. Grids

A grid holds `columns` x `rows` cells, every one made from its `entry=` - a template, or a field
type such as `int` - without being written. Each cell is named by its place, spreadsheet-style:
column letters `A`..`Z`, `AA`.., and the row from 1, so `C5` is the third column of the fifth row.
What the grid's block writes overrides only the cell it names, matched as an instance's block is
matched onto its template:

```overseer
grid Rota (entry=<Shift>, columns=5, rows=3) {
    - C2 {
        - who = "Bob"
        - hours = 6
    }
}
grid Steps (entry=int, columns=7, rows=2) {
    - A1 = 8200
}
```

- **Only what is written is saved.** A cell set since - by an action, the API or a person in the
  page - is written into the block as `- C5 { ... }` (or `- C5 = 3` for a grid of a type), among
  the others in the order of their places.
- **The size** is a whole number above 0 each, written as it is - not a formula. A grid has at most
  10,000 cells: a larger one is not made, and is said as a problem on the grid. A cell written for
  a place outside the grid, say after it was made smaller, stays in the file, is not drawn, and is
  said as a problem on the grid.
- **A cell's address** is a step like any other: `week/Rota/C2/who`. An action may also name a
  cell by its place, column then row, each counted from 0 as `[n]` counts a list's entries:
  `set (path="../Rota[2,1]/who")` is `set (path="../Rota/C2/who")`. A grid has no entries to
  `append`, `remove` or `move`.
- **A formula** reaches the cells through the grid's methods, which give a list the list methods
  then work on, row by row:

  | method | |
  | --- | --- |
  | `cells()` | every cell |
  | `row(n)`, `column(n)` | the cells of one row, or one column, from 0 |
  | `at(column, row)` | one cell, from 0 - its value, or `at(...)/field` one of its fields |

  ```overseer
  int hours = $(Rota.cells().sum(|s| s/hours))
  int wednesday = $(Rota.column(2).sum(|s| s/hours))
  int monday = $(Steps.at(0, 0))
  ```

  A place outside the grid is an error, as a field that is not there is.
- **A cell's own place**: `column()` and `row()`, in any formula inside a cell, give the cell's
  place from 0 - the numbers `at()` takes - so the template every cell is made from can reach a
  neighbour. They are plain functions, not the grid's `row(n)` and `column(n)`, and outside a cell
  they are an error.

  ```overseer
  int right = $(Rota.at(column() + 1, row())/hours)
  ```
- **The page** draws the cells in their rows and columns, headed by the column letters and the row
  numbers; `header=false` leaves the headings out.

### 9. Arrays

An array is a grid of one row: `length` elements, every one made from its `entry=`, named by the
column letters alone - `A`, `B`, ... `Z`, `AA`.. - so `C` is the third. Everything a grid's cells
do, its elements do: only what is written is saved, an element set since is written into the block
as `- C { ... }` (or `- C = 3`), `length=` is a whole number above 0 written as it is, 10,000 at
most, and an element written past the end stays in the file, is not drawn, and is said as a problem.

```overseer
array Week (entry=int, length=7) {
    - C = 8200
}
```

- **An element's address** is `Week/C`; an action may also name it by its place from 0, as
  `[n]` counts a list's entries: `set (path="../Week[2]")` is `set (path="../Week/C")`. An array
  has no entries to `append`, `remove` or `move`.
- **A formula** reaches the elements through `cells()`, every one, and `at(n)`, one by its place
  from 0 - its value, or `at(n)/field` one of its fields. A place past the end is an error.
- **An element's own place**: `index()`, in any formula inside an element, gives its place from
  0, the number `at()` takes; outside an element it is an error.

  ```overseer
  int before = $(index() > 0 ? Week.at(index() - 1) : 0)
  ```
- **The page** draws the elements in one row headed by their letters; `layout="vertical"` draws
  them in one column with the letters to the left, and `header=false` leaves the letters out.

### 10. Calendars

A calendar holds a cell for every day, each made from its `entry=` - a template, or a field type
such as `int` - without being written, and named by its date. What its block writes overrides
only the day it names:

```overseer
calendar Days (entry=<Day>, from=$(date_add_days(today(), -364)), to=$(today())) {
    - 2026-11-04 {
        - commits = 5
    }
}
calendar Steps (entry=int, period="month") {
    - 2026-11-03 = 8200
}
```

- **Only what is written is saved.** A day set since - by an action, the API or a person in the
  page - is written into the block as `- 2026-11-05 { ... }` (or `- 2026-11-05 = 3` for a
  calendar of a type), among the others in date order.
- **The range** is which days are in view, not which days the calendar holds: every date is a
  cell it may hold. `from=` and `to=` name the first and the last day, and may be formulas. Or
  `period=` - `"day"`, `"week"` (seven days from the `week_start`, see "The day a week starts on"),
  `"month"` or `"year"` - names the one that holds `at=`, today when it says nothing; a `from=` or `to=` beside it wins over what the period gives.
  A day written outside the range stays in the file and is kept with nothing said - it is history
  - and comes into view when the range does. Until then it costs nothing: a written day that
  neither the range nor any view's range holds is not worked out, as an entry out of a list's
  window is not. Anything that reaches it - `at(date)`, a read or a write of it by its address, a
  button setting it - finds it worked out, with its template and its formulas, and only what is
  reached is worked out. A day in view is worked out as it is drawn - see "A view".
  A name in the block that is no date is said as a
  problem on the calendar, as is a range that is not one, or one longer than ten years.
- **Moving the range** needs nothing more: the range reads a date the document keeps, and its
  buttons step it. A guarded date steps for whoever pressed, and the file stays as it was.

  ```overseer
  date showing (mutable="guarded") = $(today())

  calendar Week (entry=<Day>, from=$(date_add_days(../showing, -6)), to=$(../showing)) { }

  button back (label="Back a week") {
      on click {
          set (path="../showing") = $(date_add_days(../showing, -7))
      }
  }
  ```
- **A day's address** is a step like any other: `log/Days/2026-11-04/commits`. An action may also
  name a day by a date in brackets, written or worked out where the action is:
  `set (path="../Days[$(today())]/commits") = 1`. A day out of view is set like any other, and
  kept; so is one the server reads or writes (see [API.md](API.md)), and a day nobody wrote reads
  as the calendar's `entry=` has it. A calendar has no entries to `append`, `remove` or `move`.
- **A formula** reaches the days through the calendar's methods:

  | method | |
  | --- | --- |
  | `cells()` | the days in view, in date order |
  | `at(date)` | one day, in view or not - its value, or `at(date)/field` one of its fields |

  ```overseer
  int this_week = $(Days.cells().sum(|d| d/commits))
  int monday = $(Steps.at("2026-11-02"))
  ```

  A day out of view that nobody wrote reads as the template has it, or as the type's empty value.
- **A day's own date**: `date()`, in any formula inside a cell, gives the cell's date - the value
  `at()` takes - so the template every day is made from can reach the day before. Outside a cell
  it is an error.

  ```overseer
  int before = $(Days.at(date_add_days(date(), -1))/commits)
  ```
- **The page** draws the days in view as `view=` says, each day from its template:

  | view | |
  | --- | --- |
  | `agenda` | one day to a row, its date to the left - when it says nothing |
  | `day` | the first day in view, headed by its date |
  | `week` | seven columns, the `week_start` first, each day headed by its weekday and date |
  | `month` | weeks as rows of seven columns, the `week_start` first, the weekdays named above and each day's date over it; the days of the neighbouring months that fill a week are left blank |
  | `year` | a heatmap: weeks as columns and weekdays as rows, each day a small square, the months named above the week each begins in; a day shows its date on hover, and a field its value too, and scrolls sideways where the page is narrower |

  A day of the heatmap takes its colour from its template's own style, worked out from its value:
  `div Day (background-color=$(commits > 3 ? "#30a14e" : "")) { int commits = 0 }`. Its
  shape too: `border-radius="50%"` draws it as a dot, `"0 50%"` as a leaf.
  `header=false` leaves the dates and names out.
- **A view** is a calendar with `of=`, naming another calendar by path as a formula would: it
  keeps no days of its own and draws that calendar's days with its own range, `view=` and
  `header=`. The same days can so be drawn several ways at once - the day picked in full, the last
  week as an agenda, the year as a heatmap:

  ```overseer
  div (hidden=true) {
      div Day { int kcal = 0 }
      <Day> HeatDay (background-color=$(kcal > ../../target ? "#e5534b" : "#30a14e")) { }
  }

  calendar Days (entry=<Day>, period="day", at=$(../selected), view="day") { }
  calendar Recent (of="../Days", from=$(date_add_days(today(), -6)), to=$(today()), view="agenda")
  calendar Year (of="../Days", entry=<HeatDay>, from=$(date_add_days(today(), -364)), to=$(today()), view="year")
  ```

  A day in a view is the calendar's own: its address is `Days/2026-11-04`, an edit or a press in
  it writes there, and `date()` and its paths read as in the calendar. The calendar holds a day
  for its own range and for every view's. `Recent.cells()` gives the days in the view's range,
  and `Recent.at(date)` any day of the calendar; the days have no address under the view.

  A view's own `entry=`, a template made from the days' and adding no fields, styles the days in
  that view alone: only the parameters it sets differently are read, worked out at each day as
  the day's own are. Without it, a view draws the days as the calendar does.

  It may declare contexts as well, drawn on the days of that view alone: worked out at each day
  as though the day declared them, so a formula in one reads the day's fields. A heatmap's square
  can so carry an icon of its own, as a backdrop layer:

  ```overseer
  <Day> Meatless (background-color=$(meat ? "" : "#30a14e")) {
      context theme {
          - backdrop (base=none) {
              - leaf {
                  - kind = "icon"
                  - source = $(meat ? "" : "leaf")
                  - size = "80%"
              }
          }
      }
  }
  ```

  The calendar and the other views draw the same day without them, and a lookup from the day
  meets only its own contexts.

  A day is worked out as it is drawn. One in the calendar's own range, or in the range of a
  view drawing it as an agenda, a day, a week or a month, is worked out in full. One that only a
  `view="year"` draws - the calendar's own or a view's - is a square of its style, and only its
  own formulas are worked out: its style, and a field's value. Its lists are kept as the day
  wrote them, and no entry of them is made. A formula reading a field of such a day still finds
  it worked out; one reading into its lists has the day worked out in full first. A day read,
  written or picked into a range that draws it in full is worked out in full. So a heatmap over a long range costs what its style reads, and a
  document whose day is heavy keeps that cheap: a total written on the day, say, rather than a
  formula over its meals.

  Said as a problem on the view: an `of=` that names no calendar, or names another view; days
  written in its own block; an `entry=` that is not a template made from the days'.
- **A list's entries over the days**: `events=` names a list by path, as `of=` names a calendar,
  and a calendar drawn by `week` or `month` draws its entries as bars across their days, under
  each week's dates. An entry's days run from its `start=` field to its `end=` field - `date` or
  `timestamp` fields, named on the calendar beside `events=` or else on the list, as a timeline
  names them (see "Drawing a list as a timeline"). An entry with no end, or one before its start,
  is one day; one with no start, or none of whose days are in view, is not drawn.

  ```overseer
  div (hidden=true) {
      div Kind (layout="horizontal") {
          string tag = ""
          string color = "#6b7280"
      }
      div Trip (background-color=$(kind == "work" ? "#d0e4ff" : "#ffe2c4")) {
          string title (font-color="#1e293b") = ""
          enum kind (hidden=true, vocabulary="/Kinds") = "rest"
          date starts (hidden=true) = ""
          date ends (hidden=true) = ""
      }
  }

  list Kinds (entry=<Kind>, key="tag", hidden=true) {
      - {
          - tag = "work"
          - color = "#2563eb"
      }
      - {
          - tag = "rest"
          - color = "#d97706"
      }
  }
  list Trips (entry=<Trip>, key="title", start="starts", end="ends") { }
  calendar Days (entry=int, period="month", at=$(../showing), view="month", events="../Trips")
  ```

  A bar is the entry, drawn from its template at its own address: its style colours it, its
  fields show in it, its `on click` is pressed from it, and a `float` of it opens over the page.
  An entry crossing a week row is drawn once for each row, each piece the whole entry cut square
  on the side it runs on, as is a side past the days in view. Each row packs its bars into lanes
  of its own, so a bar may stand in a different lane in each. A box that narrows the list narrows
  its bars too. The `agenda`, `day` and `year` views draw no bars.

  Said as a problem on the calendar: an `events=` that names no list, and a list whose entries
  neither the calendar nor the list names a `start=` for.

## Advanced Features

### 1. Templates and Inheritance

A template is an ordinary node, usually kept in a hidden div. An instance is written with the
template's name in angle brackets in its type's place, and a list's `entry=` makes every entry
an instance of it:

```overseer
tab Tasks {
    div (hidden=true) {
        div Task (background-color=$(Priority > 20 ? "#fee2e2" : "#ffffff")) {
            string Header = ""
            int Priority = 0
            date Due = ""
            bool Completed = false
        }
    }

    <Task> pinned {
        - Header = "Read the specification"
    }

    list Data (entry=<Task>) {
        - {
            - Header = "Learn Overseer"
            - Priority = 5
            - Due = "2025-07-30"
        }
    }
}
```

`<Task>` names the template by its name; a path, `<../Task>`, or a file (see "A template from
another file") says where to look when the name alone is not enough. An instance writes only what
differs from its template: `Completed` is `false` in both instances above without saying so.

A template can itself be an instance of another - `<Task> Errand { - Priority = 10 }` in the
hidden div - and what is made from it, an instance or a list's entry, gets everything both give:
the fields, buttons and actions of `Task`, with what `Errand` changed or added on them.

A template can be a single field or a button as well as a container. An instance of one is that
field or button, with the template's parameters under its own:

```overseer
div (hidden=true) {
    int Stars (view="icons", icon="star", limit=5) = 0
    button Small (padding=2, margin=0) { }
}

<Stars> rating (label="Rating") = 4
<Small> clear (icon="x") {
    on click { set (path="../rating") = 0 }
}
```

A `list`, `grid`, `array`, `calendar`, `chart`, `mount`, `context` or `plot` cannot be a template.
A reference to one is refused, saying why, and so is an action that would make an entry from one.
To use one again, give it a name in a div and make the div the template:

```overseer
div (hidden=true) {
    div Person { string name = "" }
    div Team { list People (entry=<Person>, layout="vertical") { } }
}

<Team> editors {
    - People {
        - { - name = "Ann" }
    }
}
```

An instance's type is its template's name, so a template cannot be named after a type - `tags`,
`list`, `button` and the rest under "Reserved Keywords", in any case. A reference to one is
refused, saying why, as a reference to a missing node is: nothing is copied, and the instance is
drawn as a div holding what it was written with.

A document holds at most 200,000 nodes made from templates or brought in by mounts, counting
everything in every instance, entry, cell, day and mount - a few lines can ask for far more, with
a grid in each cell of a grid, or templates that each hold several of another. What would go past
that is not made: a list, a grid or an instance is kept as written, a calendar keeps the days its
block wrote, a mount holds nothing, and each says so as a problem. The rest of the document works.
The same goes for what would stand inside more than 400 others.

#### How an instance is matched onto its template

An instance - `<Card> c { ... }`, or an entry of a list with `entry=` - starts as a copy of its
template. An instance written without a name, `<Card> { ... }`, is a wrapper, as an unnamed div
is: it adds no step to any address, and what it holds is named as though it sat in its parent.
What an instance writes is matched onto the copy:

- A **named** element finds the field of its name, in any order and through unnamed nodes, and
  overrides its value, its parameters and, element by element, its block.
- An **unnamed** element lands on the next unnamed node of the same type (`-` stands for any type),
  walking the template in the order it is written and into unnamed nodes. It never lands on a named
  node. An empty block, `tab { }`, matches a node and keeps all of it.
- A **`+`** in the type's place marks an element new to the instance, put in where the walk has got
  to: `+ subtitle = "s"` (its type inferred), `+int count = 0`, `+div { ... }`,
`+<Card> extra { ... }`. It never combines
  with `-`.
- Every match moves the walk to just after what it matched, so a `+` written after `- name = ...`
  lands right after `name`, and a `+` written first lands before everything.
- An element that matches nothing, written without `+`, is kept after the inherited elements of
  its own block.
- An element that says **`base=none`** starts over: what the template had inside it goes, and its
  own block, if it writes one, is all it holds. `- parts (base=none)` empties `parts` and keeps the
  rest of the instance as the template has it. **`base=<node>`** starts it from that node's block
  instead, found as a template is, and its own block is matched onto that.
- A **`mount`** that finds the node of its name takes its place whole: what it holds is its file's, so nothing of
  the template's node is kept. A template can hold an empty `div people { list People { } }` for
  documents that mount no directory, and one that writes `mount people (...)` reads its own.

```overseer
div (hidden=true) {
    div Card {
        string name = ""
        tab (label="About") {
            string description = ""
        }
        tab (label="Notes") {
            div { string notes = "" }
            div { string links = "" }
        }
    }
}

<Card> card {
    - name = "Overseer"
    +string subtitle = "a language for documents"
    tab { }
    tab {
        div { }
        div (background-color=#eee) { }
    }
    - owner = "me"
}
```

`subtitle` goes right after `name`; the second tab's second div gets the background; `owner`,
which the template does not have, comes last. Named elements are enough for most instances: the
walk, and the template's unnamed layout it relies on, matter only for reaching an unnamed node or
placing an element among the inherited ones. A list's entries inherit as a div's children do: the
template's come first, and the entries an instance writes in the list's block come after them -
`- Items { }`, or `- Items (label="Mine")` with no block, adds none. The walk does not go into the
entries: an entry the instance writes is a new one, never an edit of one the template gave. The
template's entries are the template's to change: they are not written into the instance's file,
and in the instance they cannot be edited, moved or removed. An entry added in the instance -
appended, prepended, moved or sorted - always stays after them.

A list that wants none of the template's entries says `base=none`, as any element does: it holds
only the entries its own block writes, and they are the instance's own.

```overseer
<Project> mine {
    - Stages (base=none) {
        - {
            - name = "idea"
        }
    }
}
```

Saving gives an instance back as it was written, with only what changed since: a value edited
where the instance wrote it is changed there, and one edited on something only the template gave
becomes an override in the nearest block the instance wrote around it - inside the unnamed step
that reached it (`div (background-color=#eee) { - links = "..." }`), inside a named override
(`- Deep (x=2) { - inner = "..." }`), or on the instance itself, after the element written before
it. A parameter set on a named node the template gave is written as `- Deep (x=3)`.

#### Stacking templates

An instance can be made from more than one template. The references stand in the one pair of
brackets, separated by commas, and are applied left to right: the first is what the instance is,
each one after it is merged onto what came before, and the instance's own block comes last.

```overseer
div (hidden=true) {
    div Card {
        string title (label="Title") = ""
        string note = "plain"
        int size = 1
    }
    div Fancy (background="#eee") {
        string note (font-weight="bold") = "fancy"
        string ribbon = "gold"
    }
    div Big {
        int size = 3
    }
}

<Card, Fancy> one {
    - title = "One"
}
<Card, Fancy, Big> two {
    - note = "mine"
}
```

`one` is a `Card` whose `note` reads "fancy" in bold, with a `ribbon` and Fancy's background;
`two` has all that, a `size` of 3, and its own `note`. A template after the first is merged
exactly as an instance's block is (see "How an instance is matched onto its template"): an
element finds the field of its name and gives it its value and the parameters it states, and one
that matches nothing is added. So each gives what it writes - a plain template everything it
holds, and a template made from another what the two come to.

In a list the dash already stands for the list's template, and what is stacked on it for one
entry follows the dash: `- <Fancy, Big> { - title = "in a list" }`. An entry made from the list's
template alone stays `- { ... }`, and `<Other> { ... }` in a list is still an entry made from
`Other` instead of the list's template. A stacked entry always has a block, empty or not -
`- <Fancy> { }` - since a dash with a bracketed name and nothing after it is an entry whose value
is that name.

A reference after the first can also name an entry of a keyed list, `List/[key]`. An entry gives
only its own lines - the values it writes - and nothing of its list's template, so what is made
from it keeps its own look:

```overseer
div (hidden=true) {
    div Food (layout="horizontal") {
        string handle (label="Handle", width=15%) = ""
        string name (label="Name", width=25%) = ""
        float kcal (label="kcal per 100 g") = 100
    }
    div Meal {
        string name (label="") = ""
        float kcal (hidden=true) = 0
        float grams = 100
        float eaten = $(grams * kcal * 0.01)
    }
}

list Catalog (entry=<Food>, key="handle") {
    - {
        - handle = "apple"
        - name = "Apple"
        - kcal = 52
    }
}

list Meals (entry=<Meal>) {
    - <Catalog/[apple]> {
        - grams = 180
    }
    - {
        - name = "Soup"
        - kcal = 40
    }
}
```

The first meal is a `Meal` named "Apple" with 52 kcal and its own 180 g; `name` keeps the empty
label `Meal` gave it, and `handle`, which `Meal` has no field for, is added as the string the
catalogue declares. A value the catalogue entry leaves to its own template is not brought along:
the meal has `Meal`'s value there, so defaults the two should share belong in a template both are
made from. The list is found by its place when the reference gives one from the top of the
document or file (`food_catalog/Catalog/[apple]`), and otherwise by its name, as a template is.
An entry can only follow a template: `<Catalog/[apple]> x { }` is refused.

The list can be in another file, `<Meal, foods.os/food_catalog/Catalog/[apple]>`, and where the
document mounts it (see "Mounting another document") the reference can go through the mount:
with `mount FOODS (source="foods.os/food_catalog/Catalog")`, `- <FOODS/Catalog/[apple]> { }` names
the same entry. The mount's `source` says where to look - it has to be written out, not a
formula - and the file is read as written, whether or not the mount is loaded. A catalogue kept in
parts is not looked through.

Nothing a stack gave is the instance's own. Saving gives the instance back as it was written,
`- <FOODS/Catalog/[apple]> {` and all, and a value edited on something the stack gave becomes an
override in the instance's block, as with a single template. A reference that names nothing is
said on the instance as a missing template is, and the rest of the stack is still applied. A
document is worked out again when a file something was stacked from changes; within one document,
what was made from an entry follows a change to it at once, as an instance follows a change to
its template: a value set on a template is the value of everything made from it that does not
write its own, in the same change.

`append` and `prepend` take what to stack as `with=` (see "Actions").

#### A template from another file

A template reference can start with a file: `<project_base.os/project>` names the node `project`
of `project_base.os`. It works wherever a template goes - an instance's type, a list's `entry=`,
an action's `template=` - and the file is looked for next to the document, or as a path from
there (`<lib/project_base.os/project>`).

```overseer
<project_base.os/project> project {
    - name = "Overseer"
    - Items {
        - {
            - title = "a"
        }
    }
}
```

The base is read as it is written, not worked out on its own: its node is copied in like any
template, so its formulas run on the deriving document's data. A reference inside the base means
what it means there - a bare `<Task>` that names a node of the base names that one, and a file it
names is looked for next to the base. A bare reference the base does not define is left for the
deriving document to supply. A template that holds an instance of itself, in one file or across
several, is refused, as is a reference to a file that is not there or a node it does not have;
the instance is then kept as written. So is a list in a template that gives entries made from that
same template, or a grid, an array or a calendar there with such cells: each would hold another
without end. A list of its own template that gives no entry is fine, as a tree of tasks is, and
holds what the document writes. A document is worked out again once a base it was made from
changes, or a file that base was made from, or a missing base appears.

An instance brings the base's node into the document, with all it holds. A template inside that
node is then one of the document's own, named as any is - `<Synth>` or `<patch/Synth>`, inside
the instance or anywhere after it - so a file names the base once, at the top:

```overseer
<brocessor/v200.os/patch> patch {
    - Processors {
        <Synth> {
            - vol = 0.5
        }
    }
}
```

What the instance's block writes onto such a template is what everything inside the instance is
made from: `- Card { +string extra = "" }` gives `extra` to each entry of the base's
`list Items (entry=<Card>)`, to the entries an action of the base appends there, and to what a
bare `<Card>` names. Another instance of the same base that does not write onto `Card` keeps the
base's.

What the base keeps outside the node the instance names is not brought in.

A file that is not next to the document is looked for in libraries: first the user's own, then
the templates that ship with Overseer - its `library` folder - so any document, wherever it is,
can be made from one of them: `<projects/project_template.os/project>`. The user's libraries are
the folders `libraries.txt`, beside `settings.os`, names a line each, looked in in that order; a
line that is blank or starts with `#` is passed over, and a folder not written in full is beside
the file. A program that ships bases of its own adds its folder there, and the user's documents
inherit from them without anything being copied. A file of the same name next to the document is
used first, and one put there later takes over, as one put in a library looked in earlier does;
a change to `libraries.txt` is followed too. A path that climbs out of the folder (`../`) is never
looked for in a library, and nothing a document does writes to one. The server and the desktop
app carry the shipped folder with them; `OVERSEER_LIBRARY` names another.

A document is usually a `.os` file. A program that saves its own files as Overseer text under an
extension of its own, as Brocessor does its `.brot` patches, names that extension in
`extensions.txt`, also beside `settings.os`: one a line, with or without the dot, and lines that
are blank or start with `#` passed over. Such a file then opens, is listed and is saved back under
its own name as any document is. A base or a mount still names a `.os` file.

Unnamed instances need no block: `<project_base.os/tab1>` on three lines gives three tabs. Being
wrappers, they put what they hold at their parent's address, so a `<tags.os/tag_list>` panel in
`project` has its list at `/project/Labels`, and the same field in two of them is `note` and
`note#1`. Named ones keep their addresses apart, `a/note` and `b/note`.

A base's absolute paths (`/project/Items`) assume the name of its root node, so an instance that
uses them keeps that name, or the base uses relative paths (`../Items`).

### 2. Contexts

A context is a name whose value is handed down the hierarchy. `context <name>` declares it for
everything inside the container it is written in, and a declaration nearer down overrides it for
everything inside *that* container:

```overseer
context accent = "#2563eb"
context theme {
    - surface = "#ffffff"
    - text = "#1e293b"
    - line = $(text + "33")
}

tab project (label="Project") {
    div Sidebar {
        context theme {
            - surface = "#16203a"
            - text = "#f1f5f9"
        }
        string title (background-color=$(theme/surface)) = "Inbox"
    }
    string color = "#e11d48"
    context accent = $(color)
}
```

- **It is read like any other name**: `$(accent)`, `$(theme/surface)`. A formula finds the nearest
  context of that name above it, as it finds any name, by climbing. A context is not one of the
  things its container holds: a method chain over the container does not count it, and the page
  does not draw it. What it holds is read as anything else is: a list in a context is counted,
  filtered and gone through with the list methods, `$(c/themes.count())`, wherever the context
  is declared.
- **It covers its whole container**, wherever the line sits among the container's children. A
  context written in an unnamed div or tab belongs to the container around it, as everything else
  written there does. The ones written at the top of a document cover the whole document.
- **An override changes only what it names**, the way an instance changes its template: a named
  element replaces the one it matches, `+` adds one, a value replaces the value, and `base=<node>`
  starts from another node rather than from the context above. An element inside it can start over
  too, as an instance's can (see "How an instance is matched onto its template"): `context theme {
  - backdrop (base=none) }` drops every layer of the backdrop above without naming one, and
  `- backdrop (base=<sunset>)` takes the layers of a node `sunset` - a `context sunset { ... }` at
  the document's top, say - in their place. Two declarations of one name in the same container
  merge in the order they are written.
- **Its formulas are worked out where it is used.** In the example the sidebar's `line` is worked
  out from the sidebar's `text`, though only the outer theme says how. A container that declares a
  context has every context that reads it worked out again there - and every context that reads
  one of those - so a theme that reads `$(mode == "dark" ? ... : ...)` follows a
  `context mode = "dark"` written below it. A context that reads none of them is worked out where
  it was declared, or where something it reads was last declared again: a container that declares
  `context hover-text = true` changes nothing of what `$(accent)` is inside it. Within a context
  the same goes for its keys: a key that reads nothing changed has the value it has above. A key
  that reads a name which is neither a key of the context nor a context is worked out again, for
  that name may be another node there.
- **Templates and mounts** see the contexts of where they are used: an instance's body, or an entry
  of a list, sees those around the instance; a mounted document sees those of the document that
  mounts it. A context a template declares is declared again in every instance.
- **A name is one thing in its scope.** Any name can be a context, and inside a container that sees
  one the document declared, a node of the same name is refused, saying why.
- **It is saved as written**: the declarations are the document's text, and what a container sees
  is worked out from them each time the document is.
- **It is addressed by its declaration**, once: `project/Sidebar/theme/surface` is the line the
  document wrote, and a write there changes it. What a container sees, worked out, has no address
  of its own, and a node read over the server does not list it among its children. A context a
  list's template declares is addressed at the template: an entry that did not change it lists
  none of its own, and a write into it there - `Items/[one]/theme/accent` - makes it the entry's
  own, said in the entry's block.
- **Some names the page reads itself**: `theme` and `week_start` (below), and `vocabulary`,
  `hide-labels` and `hover-text`, which say how the fields inside a container are drawn (see
  "Tags", "Hiding Labels" and "Saying More When Asked"). A field's own parameter of the same name
  is that field's alone, and wins over the context for it.

#### The theme and the mode

Every document is worked out inside the user's own choice of look, which is two contexts kept in a
document of their own, `settings.os` - beside the documents a server serves, and in the desktop
app's settings folder:

```overseer
context theme (base=<themes/default.os/theme>) {
    - accent = "#e11d48"
}
context mode = "system"
context week_start = "system"
```

- **They are seen at the top of every document**, before anything the document declares, so a
  document's own `context theme { - accent = red }` changes one key and keeps the rest, and a part
  of it can change more for what is inside that part. A mounted document sees them through the one
  that mounts it. Where there is no `settings.os` yet, it is as though it held
  `context theme (base=<themes/default.os/theme>) { }`, `context mode = "system"` and
  `context week_start = "system"`.
- **A theme is a `context theme`** in a file of its own. Those that ship with Overseer are in its
  library's `themes` folder; one in a `themes` folder beside `settings.os`, or in a user's library,
  is offered beside them, and takes the place of a shipped one of the same name. Its keys are `background`, `surface`,
  `text`, `muted`, `line`, `accent`, `success`, `warning`, `danger`, `font`, `mono`, `radius`,
  `size`, `leading`, `numerals`, `motion` and `backdrop` (below). `font` is the font of the page, and `mono`
  the one the values of `string` and number fields, code in markdown and the markdown editor are
  drawn in - a monospace font, unless a theme says otherwise: `- mono = $(font)` draws values in
  the page's font. `size` is the size of the text (`14px`), which values and text follow and labels,
  headings, chips and buttons do not - their kinds say theirs; `leading` the height of a line, as
  a factor of the size (`1.6`); `numerals` is `proportional` or `tabular`, digits of one width so
  that figures line up down a column; `motion` is `full`, the default, or `none`, which stills every
  node's `motion` and `ease`, every backdrop layer's `motion`, and draws a hold's fill without moving. The shipped theme keeps each mode's colours under `light`
  and `dark` and picks one by `mode`, as `- surface = $(mode == "dark" ? dark/surface :
  light/surface)`, so `context theme { - dark { - surface = "#000" } }` changes the dark colour
  alone and the light one stays as it was. `light` and `dark` are keys of the theme, not kinds of
  element. A theme that leaves a key out leaves that part of the page as it is drawn without one.
- **A theme can bring its own fonts**, so that `font` and `mono` need not name one installed where
  the page is opened. `fonts` holds a key for each family, its name the one `font` and `mono` call
  it by and its value a font file - `.woff2`, `.woff`, `.ttf` or `.otf` - by a path relative to the
  `themes` folders, the one beside `settings.os` looked in first and then the libraries':

  ```overseer
  context theme {
      - fonts {
          - plex_sans = "fonts/plex-sans.woff2"
      }
      - font = "plex_sans, sans-serif"
  }
  ```

  For a theme in its own file the path is beside it, wherever the key is written. One family is
  one file, which a variable font fills with all its weights. A file missing, or outside those
  folders, is left out, and the next family `font` names is drawn instead.
- **A key that holds keys says how one kind of element looks**, and a container overrides one of
  them as it does any key: `context theme { - checkbox { - style = switch } }` draws the `bool`
  fields inside it as switches rather than boxes, and `style = box` inside that draws
  them as boxes again. The kinds a theme says something about:
  - `checkbox`: `style`, `box` or `switch`.
  - `button`: `hover`, how it answers the pointer over it - `background` (its colour lights up),
    `border`, `glow`, `lift`, `grow` or `none`.
  - `separator`: `style` (`solid`, `dashed`, `dotted`), `thickness` (`1px`), `color` (the theme's
    `line` where it says none) and `length` - `full`, or a size such as `60%` or `12px` for a
    short line in the middle.
  - `audio`: `style`, `bar` (the default) or `compact` - a player as its button and its time,
    without the bar. It takes `accent` for the button and the part played, `line` for the rest of
    the bar, `muted` for the time, `surface` for its ground and `radius` for its corners, round
    where it says none.
    `request`, `transcription` to show a box on each sound in a markdown text asking for it to be
    transcribed (see "Sounds"); a project tracker's comments say it.
  - `markdown`: `sign`, `me` to sign each click on a task's box, a selector's option or a vote's
    in a markdown text with the chip of whoever is signed in (see "Sounds", where a markdown
    text's tasks and options follow); a project tracker's comments say it. `numbers`, the colour
    a numbered list's numbers are drawn in, in the text and in its editor - where it says none,
    the text's own; bullets and a task's box are drawn as they are.
  - `field`: `value-frame` - `box`, each value in a padded frame of its own that shows under the
    pointer, or `none`, the value as text; `spacing`, the space above and below a field (`8px`);
    `number-align`, `start` or `end` (the default), where a number sits in its field.
  - `table`: `frame`, `box` or `none` - the frame and padding around the whole table;
    `heading { size, weight, case, tracking, rule }` - the heading row's text size (`11px`), its
    weight (`400` to `700`, `600`), `case` (`as-written` or `upper`), `tracking`, the space
    between letters in em (`0.03`), and `rule`, the line under it (`none`, or a thickness, `1px`);
    `row { padding, rule, pointed }` - the space above and below a row's cells (`8px`), `rule`,
    which draws the rows as lines of the table rather than as cards, with a line of that thickness
    in `line` under each (`none` for none), and `pointed`, `none` or `tint`, shading the row under
    the pointer or, on a touch screen, the one last tapped - the shade fades in and out, over the
    row's own colour and backdrop, and comes at once where `motion = none`; the whole row is shaded
    wherever in it the pointer is, over a button or a field as well, and a row that is pressed
    (see "A whole entry as the thing you press") is shaded too; `cell-padding`, the space after each
    cell's content, where by default there is `6px` on either side; `detail`, how a `span="row"`
    line is drawn - `frame` as anything else, `bar` (a bar in `accent` down its side, on
    `surface`) or `plain`; and `detail-padding`, the space around that line's content.
  - `chip`: `size` (`11px`), `padding` (`1px 7px`), `label` - the text on a chip coloured by its
    vocabulary, where by default it is light or dark, whichever reads on the colour - and
    `remove` and `add`, the × that takes a tag off and the + of a `tags` field: `always`,
    `pointed` (only on the field, or the table row, under the pointer or last tapped) or `never`.
    The chips of a box that narrows a list are chips like any.
  - `button`: `height` (as tall as its padding makes it), `padding` (`8px 16px`), `spacing` (the
    space above and below, `8px`), `size` and `weight` of the label (`14px`, `500`), `style` -
    `solid`, filled with its colour; `outline`, a border in `line` and the label in `muted`, both
    in `accent` under the pointer; or `plain`, no border or fill and the label in `accent` - and
    `label`, the label's colour on a solid button, where by default it is whichever of light and
    dark reads on the button. A button the document colours itself keeps its colours whatever
    the `style`.
  - `tab`: `size` (`14px`), `weight` and `padding` (`8px 16px`) of a tab's label.
  - `chart`: `frame`, `box` or `none` - the frame and padding around a chart; `none` for charts
    that stand in a card of the document's own, which frames them.
  - `tree`: `indent` (`18px`), `color`, `thickness`, `style` (`none`: no lines), `elbow` and `stand` (`row` or `column`) of a list drawn as a tree
    (see "Drawing a list as a tree").
  - `hold`: `style`, how a press held on a node with `on hold` is shown while it lasts - `fill`,
    `ring` or `none`; `color`, what it is drawn in; and `particles`, `dots` or `none` (see "on
    hold").

  Sizes are written as text, `"14px"`; weights and factors as numbers. A `table` and a `tab` bar
  can also say how the kinds inside them look: `- table { - button { - height =
  "22px" } }` gives the buttons in a table their own size and leaves every other button as it
  was, and `- table { - field { - spacing = "0px" } }` packs its rows. A container inside the
  table that says how buttons look is nearer to them still, and wins.
- **A kind can also have the theme's general keys of its own**:
  `context theme { - button { - accent = "#7c3aed" } - chip { - muted = "#475569" } }` draws the
  buttons violet and the uncoloured chips slate, and leaves everything else in the theme. Each
  kind's own key wins over the general one. That holds inside a part that changes only the general
  `accent`, too, since that part's theme still holds the `button` key from above. A kind's key
  reaches what is drawn inside that element, and another kind inside it starts again from the
  container's theme: a `table` key changes the table's heading and rows, not the fields in it -
  unless it holds that kind's keys, as above. The kinds are `button`, `checkbox`, `chip` (tags and
  enums), `tab` (a tab bar and its tabs), `table` (a list drawn as a table), `field`, `chart`,
  `separator`, `tree`, `audio` and `markdown`. Each of them changes what its look takes from the theme, and nothing
  it draws in a fixed way: a solid button's label is light or dark to read on its colour whatever
  its `text`, and `button/label` says otherwise.
- **`backdrop` is what is painted over `background`**: layers, each a key of its own, drawn in the
  order written with the first on top, and the `background` colour under them all. A layer has a
  `kind`, `gradient`, `icon` or `text`; one of a kind the page does not draw, `none` among them,
  is left out.

  ```overseer
  context theme {
      - backdrop {
          - glow {
              - kind = "gradient"
              - from = $(accent + "55")
              - to = "transparent"
              - angle = 135
              - center = "20%"
          }
          - base {
              - kind = "gradient"
              - from = $(background)
              - to = $(surface)
          }
      }
  }
  ```

  A `gradient` goes from `from` to `to` in a straight line along `angle`, in degrees (`180`, top to
  bottom, where it says none). `center` is where along that line the middle of the blend falls
  (`50%`), and `sharpness` how short the blend is: `0%` across the whole length, `100%` a hard edge
  between the two colours. A layer's colours are formulas like any of the theme's, so they follow
  `mode`. A gradient fills the whole box unless it is given a `size`: then it fills a square that
  high (`width` makes it wider, as an icon's does) at `position`, and keeps that size however
  large the box grows - a corner of a card that stays a corner when the card unfolds,
  `- size = "18px"`, `- position = "right top"`, `- angle = 225`, `- sharpness = "100%"`.

  An `icon` draws one icon over the box: `source` is what `<icon=...>` takes - a library icon's
  name, or an SVG beside the document - and a formula like any key, so each entry of a list can
  draw its own. `color` is what the icon is drawn in (the theme's `text` where it says none, and
  where that is `inherit`, the colour it inherits; an
  SVG of the document's keeps its own colours unless given one), `opacity` how strongly, `0` to `1`
  (`1`), `size` how high, of the box's height (`100%`; larger, and the box crops it), and
  `position` where, as CSS places a background (`center`; `right -10% center` puts it partly past
  the right edge; `left calc(14% - 24px) center`, a little before a point). A `source` there is no icon of draws nothing.
  An icon is as wide as it is high; `width` stretches it to another width, of the box's width or
  a length (`"64px"`), so an armchair can be drawn out into a bench.

  ```overseer
  - mark {
      - kind = "icon"
      - source = "user"
      - opacity = 0.08
      - size = "180%"
      - position = "right center"
  }
  ```

  A `text` layer draws words over the box, on one line: `text` is what it says, a formula like any
  key, and draws nothing when empty. `color`, `opacity` and `position` are as an icon's; `size`
  is how high the line is (`1em`, as high as the box's own letters), and `weight` is `bold` or a
  number for bolder letters. A stamp in a card's corner, a watermark, or who is at work on an item:

  ```overseer
  - worker_mark {
      - kind = $(worker != "" ? "text" : "none")
      - text = $(worker)
      - color = "#22c55e"
      - size = "11px"
      - position = "right 4px top 0"
  }
  ```

  A layer of any kind can move on its own, in the page alone, for as long as its `motion` says
  so: `turn` turns it round and round (a gradient's angle; an icon on its own middle, where it
  stands), `drift` moves it back and forth (a
  gradient along its angle, an icon from side to side), `breathe` fades it out a little and
  back, and `appear` fades it in from nothing, once, and leaves it. `period` is how long one round
  takes - `"20s"`, `"800ms"`, or a number of seconds - and is 60 seconds for a turn, 20 for a
  drift, 8 for a breath and 4 for an appearance where it says none.

  An `icon` layer can also `sparkle`: it is drawn as `count` small copies (12 where it says none),
  each `size` high (`5%` of the box's height where it says none), at a place picked at random,
  fading in and out once a `period` (6 seconds) and turning up somewhere else each time, each at
  its own moment. Its `source` can name several icons, comma-separated, and a library name ending
  in `*` stands for every library icon whose name starts so - `"eye-*"` for `eye-off`,
  `eye-closed` and the rest - and each copy is one of them. Stilled, a sparkle draws nothing: its
  copies are only ever where and while they show. A gradient does not sparkle, and is drawn still.

  ```overseer
  - stars {
      - kind = "icon"
      - source = "star, sparkles"
      - opacity = 0.3
      - size = "3%"
      - count = 24
      - motion = "sparkle"
  }
  ```

  Like every key,
  `motion` can be a formula, `$(running ? "turn" : "none")`, and a name the page does not know
  moves nothing. The theme's `motion = none`, or a system set to reduce motion, stills it.

  ```overseer
  - glow {
      - kind = "gradient"
      - from = "#22c55e2e"
      - to = "transparent"
      - motion = "turn"
      - period = "40s"
  }
  ```

  Being keys, layers are overridden by name - `- backdrop { - glow { - to = "red" } }`
  changes one and keeps the others, `+` adds one, `- glow { - kind = "none" }` hides one - and
  `- backdrop (base=none)` starts over with none, or with only the layers its own block writes;
  `- backdrop (base=<sunset>)` with the layers of `sunset`, written once and used anywhere. The
  page is painted with the document's backdrop, and a container whose theme makes a backdrop other
  than the one it sits in is painted with its own, on its own background colour, so the one around
  it does not show through. A `button` key can hold a `backdrop` of its own, painted over the
  button's colour in whatever state it is in.
- **`mode` is `"light"`, `"dark"` or `"system"`**, and `"system"` is the scheme the page is in -
  the browser's, or the computer's - sent with every request, and light where nothing says.
- **`theme` is the name the page draws through.** The resolved theme of the document's top is the
  look of the whole page; a container that changes it is drawn in its own, its text in the theme's
  `text` and, where it differs from the one around it, its background in its `background`. Any
  other name is the document's own, `mode` included as a value it can read.
- **They are the document's only until it uses the name for something else.** A field named `mode`
  is that field for itself and what is inside it, where a context the document declares itself
  would be refused: a document that never asked for a theme cannot be told its names are taken.
- **The drawer chooses them**: a theme from those there are, Light, Dark or System, and the day a
  week starts on. The mode and the day are written to `settings.os` as values; the theme as the `base=` of its `context theme`, so the keys
  the user changed inside the block stay as they were, now changing the theme chosen.
- **On a server that keeps accounts, each person has their own**: `settings.os` in their folder,
  beside their documents, so each sees every document - another's included - in their own look.
  Nobody signed in sees the server's, at its root.

#### The day a week starts on

`week_start` is a context of the environment beside the theme and the mode: the day a week starts
on, `"monday"` to `"sunday"`. A calendar's `period="week"`, and the weeks its `week`, `month` and
`year` views are drawn in, start on the `week_start` it sees, and a formula reads it as any
name, `$(week_start)`:

```overseer
tab (label="This week") {
    context week_start = "sunday"
    calendar Steps (entry=int, period="week", view="week") { }
}
```

- **`"system"` is the first day of the week where the page is** - in its locale, sent with every
  request as the scheme is - and Monday where nothing says, as for the bot. A formula reads the day
  it stands for, never `"system"`.
- **It is there whether or not settings are in force**, `"system"` where they do not say it, so a
  person's settings choose it for every document they see, and a document, a tab or any container
  changes it for what is inside, as any context.
- `weekday` and the other formula functions number the days from Monday whatever it says: a
  number of a day is not a way of drawing weeks.

#### Who is looking

`me` is a context of the environment beside the theme and the mode: `me/handle` is the username of
whoever is looking, `me/name` what they are called, and `me/admin` whether they run the server -
may invite others and give someone a new password. `me/written_name` is the name as they wrote
it, markup and all, for a profile that changes it. `me/color`, `me/icon` and `me/shape` are
their chip as the directory of people below draws it - a colour they did not choose is the
directory's own, and `me/bot` is whether the directory says their account is a bot. `me/keys` lists the keys they made to reach the server from scripts and bots, keyed
by `name`, each with `made` and `used`, the timestamps it was made and last used - empty where it
never was; the keys themselves are never in it. They are all empty and false where nobody is
signed in, and in the desktop app. `me` is there whether or not settings are in force, so a document worked
out on its own reads it as empty and does not fail on it; a mounted document sees the `me` of the
place it is mounted at.

A document names people by username and shows them by name through the server's directory,
`people.os` at its root: a list `People` keyed by `tag`, one entry per account with its `name` - and its `color`, `icon` and `shape`, where the person chose them, and
`bot = true` for an account marked as a bot, so that a reader can tell bots from people. The
server writes it from its accounts, everyone may read it, and nobody changes it through a document
- a person changes their own name, chip colour, chip icon, chip shape and whether the account is a bot in their profile. The name is markdown, as any
vocabulary entry's is (see "Tags"), and `me/name` is it as plain text. Mounted, it is a vocabulary like any other, so
a field holding `ap31` and a `<@ap31>` in any text draw that person's chip with the name they have
now; renamed, they are shown by the new name everywhere, and no document is written for it:

```overseer
mount people (source="../people.os/People", lazy=false, hidden=true, mutable=false) { }

tab notes (mutable=true) {
    context vocabulary = "@/people/People"
    enum author (vocabulary="/people/People") = ""
    string by = $(/people/People.find(author)/name)

    button sign {
        on click {
            set (path="../author") = $(me/handle)
        }
    }
}
```

The mount's `source` is relative to the document, as always: `../people.os` from a document in a
person's folder, `../../people.os` from one in a folder of theirs.

#### What it is shown in

`host` is a context of the environment beside `me`, there in the same way, and says what the
document is shown in:

- `host/kind`: `"browser"` for a page the server serves, `"desktop"` in the app.
- `host/accounts`: whether people sign in here - true on a server that keeps accounts, where a
  `me/handle` that is empty means nobody has signed in yet, and false on one that does not and in
  the app.
- `host/themes`: the themes there are to choose from (see "The theme and the mode"), a list keyed by
  `tag`, each with the `name` a person reads, so a vocabulary - `enum look (vocabulary="/host/themes")`
  picks one. `host/theme` is the one the settings chose, empty where they name none by its file.
- `host/chosen_mode` and `host/chosen_week_start`: the mode and the first weekday the settings
  chose, as they say them - `"system"` where they follow the computer, where `mode` and
  `week_start` are what that stands for.
- `host/icons`: the names of the library's icons (see "Icons"), a list keyed by `tag` with each
  entry's `icon` the same name, so a vocabulary whose chips draw the icon before its name. It is
  there only for a document that names `host/icons` somewhere, a formula or a `vocabulary`: the
  others are worked out without it. A document that names it only as a `vocabulary` is given the
  names as the vocabulary's chips and picks, and not as entries: thousands of them would be
  worked out and sent with each open. A formula reading it has the entries.
- `host/open`: the document the page has open beside this one, as a drawer is drawn beside the
  document it is about. `path` is its name as whoever is looking names it - `tasks.os` for their
  own, `bob/notes.os` for one of Bob's - as a drawer keeps it, `name` the file's name without
  its extension, `label` what it is called - the label of the tab it is wrapped in, as a
  tracker's is, and its `name` where it has none or whoever is looking may not read it - `can` what whoever is looking may do with it - `"edit"`, `"read"`, or empty where
  they may not open it - `source` what they may do with its text, under the text accesses of
  sharing - `read_source`, `edit_source`, see [API.md](API.md) - rather than `can`: `"edit"`,
  `"read"`, or empty - and `undoable` whether undo would
  take a write to it back. It is said by
  the page with each request, and is empty and false where nothing is open beside the document;
  a document that reads it is worked out again whenever it says something else.

```overseer
tab drawer {
    string here (label="Open") = $(host/open/label)
    enum look (label="Look", vocabulary="/host/themes", view="select") = $(host/theme)
    div (hidden=$(!host/open/undoable)) {
        button undo (label="Undo") { }
    }
    div (hidden=$(!me/admin)) {
        button invite (label="Invite someone") { }
    }
}
```

### 3. Actions and Events

A document changes itself through what it says happens when something is pressed or changed. An
`on <event>` block, written inside the node it belongs to, holds actions, run one after another
when the event comes:

```overseer
int count = 0
button add (label="+1") {
    on click {
        inc (path="../count")
    }
}
enum stage (vocabulary="/Stages") = "open" {
    on change {
        if (cond=$(../stage == "done")) {
            set (path="../finished") = $(today())
        }
    }
}
date finished = ""
```

#### Events

- `click` - a button pressed, or a div that carries it pressed anywhere (see "A whole entry as the
  thing you press").
- `hold` - a press held down on a button or a div (see "A tap or a hold").
- `dblclick` - a button or a div double-clicked, or double-tapped on a phone (see "A double click").
- `change` - a field's value changed by hand: typed, picked from a chip, or ticked. The new value is written
  first, and the handler and the value are one change, so the handler reads what was just chosen
  and one undo takes back both.
- `load`, `unload` - on a `mount`; without a block of its own, a mount loads and unloads what it
  names.
- `load` on a top-level node of a document, named - each time the page opens the document, before
  anything is pressed. Not when it is saved, worked out again, or caught up after something else
  wrote it; programs writing through the server never run it. Opening a document never writes it,
  so `on load` may write only fields that are `mutable="guarded"` (see "Who may change what"),
  for whoever opened it: a load that writes anything else is refused whole, and the page says so.
  It is no change to take back.

```overseer
tab board (mutable=true) {
    timestamp started (mutable="guarded") = ""

    on load {
        set (path="/board/started") = $(now())
    }
}
```
- `tick` on a top-level node of a document, named - on each beat of a clock the page keeps while
  the document is open, as often as the node's `tick=` says: a number of seconds, or with its unit,
  `tick="250ms"`. Nothing, `0` or an empty value is a stopped clock, and since `tick=` can be a
  formula, a flag starts and stops it. Like `on load`, a tick may write only fields that are
  `mutable="guarded"`, so each viewer's clock steps their own state and the file is never
  written; a tick that writes anything else is refused whole, and that clock stops. A tick waits
  for the one before it to be answered, and none comes while the page is hidden,
  or once nobody has touched it for 15 minutes, until somebody does.

```overseer
tab life (mutable=true, tick=$(running ? "250ms" : 0)) {
    bool running (mutable="guarded") = false
    int generation (mutable="guarded") = 0

    button go (label="Start / stop") {
        on click {
            toggle (path="/life/running")
        }
    }

    on tick {
        inc (path="/life/generation")
    }
}
```

#### Actions

A path is found as a formula's is (see "Path References"), from the node that carries the
block - so a button's `../` is the node the button sits in. `path="../node.param"` names a
parameter of the node rather than its value. An entry of a list is named in a path by its key,
`../Items/[parser]/stage`, or by its place, `../Comments[-1]/body`, and by a key field and value
in the actions that change a list; `key-field` is the list's own `key` where it names none. A
value is written after the action, `= value`, and can be a formula.

| action | what it does |
| --- | --- |
| `set (path) = value` | writes the value; `mode="formula"` writes a formula as itself, to be worked out where it lands, and `mode` takes no other word than that and `value`. With no value and a path that names a node, `from-list` with `key-field` and `key-value`, or `from-path`, writes a copy of that entry or node over it - its parameters and what it holds - and refuses the press when there is none |
| `inc (path, by)`, `dec (path, by)` | adds or takes away `by`, 1 unless it says; `by` can be a formula |
| `toggle (path)` | turns a `bool` over |
| `clear (path)` | removes what the field holds, so its template's or type's value stands |
| `append (list, template, with, value, from) { ... }`, `prepend (...)` | a new entry at the end or the front, made from the list's template, its fields set by the block - `- field = value` - or by `from`, which can also name a list to copy every entry of (see "A form that fills an entry"); `template=` naming another node than the list's template fills the entry from it by name, before the block; `with=` stacks more on the template for this entry, `with=<Catalog/[apple]>` or a formula that gives the reference as text, `with=$("Catalog/[" + ../picked + "]")` (see "Stacking templates") - empty text stacks nothing, and a reference that names nothing refuses the press; a list of plain values, or one whose template is a field, takes `value=`, which can be a formula, and any other refuses it |
| `ensure_in_list (list, key-field, key-value, template, position)` | the entry holding that key, made from the list's template if there is none, and filled by name from the node `template=` names, if it names another - at the end, or the front with `position="first"` |
| `set_in_list (list, key-field, key-value, field) = value` | writes one field of the entry holding that key |
| `remove (list, key-field, key-value)` | takes away the entry holding that key |
| `remove (path)` | takes away the entry the path names, found as `set`'s is: `remove (path="..")` in a button of an entry takes away that entry, whether or not its list has a key, at any depth. A path that names no entry of a list refuses the press, and so does a `path` given together with `list` or a key |
| `move (from, key-field, key-value, to, at)` | moves the entry to another list, or to place `at` in its own - counted from 0 at the front, or from the end when negative as `[-1]` is, `at=-1` the last place; a place past either end is that end. `to` and `at` can be formulas |
| `sort (list, by, order, stable)` | puts the entries in the order `by` gives - a field's name, `by="title"`, or a lambda, `by=$(\|x\| x/title)` - `asc` or `desc`, and writes that order. Keys of several kinds go empty text first, then numbers, then text, and no value last |
| `clear_list (list)` | takes away every entry but those the template gives |
| `if (cond) { ... }` | runs the actions inside when the condition holds (see below) |
| `each (in, as) { ... }` | runs the actions inside once for each item of a list (see "Going through a list") |
| `press (path)` | runs another node's `on click` as part of this press (see "Pressing another node") |
| `refuse = "why"` | stops the press and writes nothing (see "Saying no to a press") |
| `start_editing (path)` | opens a field for typing (see "Opening a field for editing") |
| `fold (path)`, `unfold (path)`, `toggle_fold (path)` | folds a div away or brings it back (see "Folding a div away") |
| `narrow (path) = value` | puts a value in a box that narrows a list, or empties it when it holds that already (see "Narrowing a list") |
| `call (name, into) { ... }` | asks whoever shows the document for an operation - open a document, sign out, copy (see "Asking the host for an operation") |
| `load_mount (path)`, `unload_mount (path)` | brings in, or lets go of, what a mount names |

A press is one change: every action in it is written together, and one undo takes back all of
it. An action that fails - a path that names nothing, say, a key no entry of the list holds, or one
two entries hold, so that which one is meant is not clear - refuses the whole press, and nothing of
it is written; so does an action of a name the table does not have. A press that should take an
entry away only if it is there says so: `if (cond=$(../Tasks.filter(|x| x/handle == ../handle).count() > 0)) { remove (...) }`.

What an action writes has to fit where it goes, and a press that would write anything else is
refused:

- **The field's type.** A value that reads as the type is written as it: `"12"` in an `int` is 12,
  `"3,5"` in a `float` is 3.5, `"yes"` in a `bool` is `true`, and a moment in a `date` is its day.
  One that does not - `"words"` in an `int` - refuses. Text, `tags` and an `enum` take any value,
  every field can be emptied, and a number that is not whole stays as it is in an `int`.
- **The key of a list.** An entry's key cannot be emptied, or be one another entry of the list
  holds, whether an `append` brings the entry or a `set` changes it. It is looked at with every
  action, so two entries trade keys through a third value.

The same holds for what is typed in the page - the field goes back to what it held, and why is said
beside it - and for a value sent to the server's API.

#### Going through a list

`each (in=$(list), as="t") { ... }` runs its actions once for each item of the list the formula
names - `$(../Tasks)`, `$(../Tasks.filter(|x| x/urgent))`, the values of a `tags` field - in
order. Inside, `t` names the item: in formulas, as a lambda's name does (`$(t/title)`), and as
the first step of a path (`path="t/done"`). Without `as`, the item is `item`. The list is worked
out once, before the first round; an entry an earlier round took away is passed over, and the
rest are found by their key, so a list the rounds change should have one. A formula that ends in
a value - `.count()`, `.sum()` - names no list, and is refused.

```overseer
button tick_urgent (label="Tick urgent") {
    on click {
        each (in=$(../Tasks.filter(|x| x/urgent)), as="t") {
            set (path="t/done") = true
        }
    }
}
```

#### Pressing another node

`press (path="../add")` runs that node's `on click` within this press: it is the same change,
and one undo takes back both. The pressed node's actions read and write from where they are
written, and the names an `each` gave are not theirs. A node with no `on click` is refused.

A press may press nodes that press others, and come back round: a node already pressed in this
press - the one pressed by hand included - is passed over. That is what lets a cell with nothing
around it open its neighbours, which open theirs, each once. Presses nested more than 512 deep
refuse the press.

Writing a field with `set` does not run that field's `on change`; `press` is how one handler runs
another.

```overseer
button open (label="Open") {
    on click {
        set (path="../opened") = true
        if (cond=$(../around == 0)) {
            each (in=$(/board/Cells.filter(|x| !x/opened && x/near_me)), as="c") {
                press (path="c/open")
            }
        }
    }
}
```

#### Who may change what

`mutable` says what a person may change by hand in the page: `true`, the change is the
document's and is written to it; `false`, it is not offered; `"guarded"`, it is changed for
whoever is looking and never written - which day a tracker shows, what a box holds while it is
typed into. It is inherited, so a tab says it once for everything inside, and it can be a
formula. A document that says nothing is for reading, and a value it does not know says nothing,
so the node takes what is above it. An entry a list's template gives is never changed by hand in
the instance, whatever it says (see "How an instance is matched onto its template"). A drag is a
change by hand too, and needs writes allowed there.

Actions, and programs writing through the server, are not held back by it: the document said what
they do. An action that writes a guarded field changes it for whoever pressed, and the file keeps
what it said. A press that changed only such fields, or nothing at all - an `if` that let nothing
through - leaves the file as it was, with no step to take back.

```overseer
tab Tasks (mutable=true) {
    date showing (mutable="guarded") = $(today())
    int total (mutable=false) = $(Items.count())
}
```

#### Conditional actions inside action blocks

You can conditionally execute actions inside any `on ... {}` block using an `if` action node. The condition is provided via the `cond` parameter (usually a formula) and, when truthy, the nested actions will run. When falsy, the nested actions are skipped.

Syntax:

```overseer
on click {
    if (cond=$(/* boolean expression here */)) {
        // any number of nested actions
        set (path="../flag", mode="value") = true
        append (list="../Items", template="<Item>") {
            - name = "Created"
        }
    }
}
```

Notes:
- `cond` should evaluate to a boolean. Standard formula comparisons and logical operations are supported. An `if` without a `cond` runs nothing.
- Nested content of `if { ... }` must be actions; field assignments inside action blocks follow the usual `- field = value` rules when used within `append`/`prepend` object initializers.
- This conditional is available only within action contexts (inside an `on` block, or another `if` or `each`).

#### Saying no to a press

`refuse` stops a press and says why. Nothing the press did is written - the actions before it
included - and the sentence is what whoever pressed is told: the page shows it beside the button
until something is typed or pressed, and the bot is answered with it. Boxes keep what was typed, so
it can be put right. The sentence can be a formula; a `refuse` with none, or an empty one, says
`refused`.

```overseer
button add (label="+ task") {
    on click {
        if (cond=$(../handle == "")) {
            refuse = "say an id"
        }
        if (cond=$(/project/Items.filter(|x| x/handle == ../handle).count() > 0)) {
            refuse = "this id is taken, say another"
        }
        append (list="/project/Items", from="..")
    }
}
```

#### A form that fills an entry

A `textbox` is a field drawn as a box to type into. It takes the cursor with one tap, where a
string is edited with a double one, and `placeholder` says what goes in it while it is empty.
Given a `vocabulary`, it picks tags from that list instead of being typed into - the same chips
and picker as a `tags` field - and what is picked is held the same way as anything typed.

Any keyed list is a vocabulary, so a box picks a handle out of a catalogue the same way. `limit`
says how many keys it holds: with `limit=1` it holds one, offers no `+` once that is picked, and
its chip is pressed to pick another in its place, as an enum's is. `by` names the fields of the
catalogue's entries its picker finds in (see "Tags"), where by default it looks in the key, the
`name` and the `title`. The box shows the food's name and holds its handle:

```overseer
textbox food (placeholder="food", vocabulary="/tracker_v2/FOODS/Catalog", limit=1, by="handle, name, sub_name") = ""
```

A string or a textbox saying `view="color"` holds a colour, written `#rrggbb` - the `color` of
every tag list's entries. The string is drawn with a square of its colour before the code, and a
tap on the square opens the browser's own colour picker; what is picked is written exactly as a
typed code would be, so `mutable` and `on change` hold as they do for typing, and the code can
still be edited with a double tap. A value that is not a colour code draws an empty square. The
textbox becomes the picker itself, and holds what is picked like anything typed.

```overseer
string color (label="", view="color", width=30%) = "#6b7280"
```

A string saying `view="preview"` holds a link to a page, and is drawn as a small card of the
page's picture and title, the way a chat app draws a link; pressing the card opens the page. The
server reads the page - its `og:image` and `og:title`, else `twitter:image` and `<title>` - and the
reader's browser loads only the picture, without saying where from. Until the page is read, and
for one that cannot be, the field is its plain address. Where the field may be changed the address
stays under the card, small, to be edited with a double tap as any string is.

```overseer
string imdb (label="IMDb", view="preview") = "https://www.imdb.com/title/tt0118799/"
```

A textbox saying `view="secret"` holds a password. It is drawn masked, and what is typed into it
goes with no press: a formula reading it sees only what the file says it starts with. Its one use
is to be handed to an operation by a `call` that names it (see "Asking the host for an
operation"), after which it is emptied.

What is typed belongs to whoever is typing, and is never written to the file - the way
`mutable="guarded"` works. The file says what the box starts with, through the usual means, a
value or a formula, and that is all it ever says. A press sends the text along, so actions can
read it; nothing else does.

A textbox that says `on change` is pressed by its own text: once what is typed is committed -
Enter, or leaving the box - its actions run with the text sent along, as a button's would. One
that picks from a `vocabulary` is pressed by each pick, with what it holds then. A
drawer's path box looks up the document's title that way, before anything is added:

```overseer
textbox path (placeholder="document path") = "" {
    on change {
        call (name="describe", into="../described") {
            - path = $(../path)
        }
    }
}
```

`from` on `append` or `prepend` fills the new entry from another node instead of naming each
field in the block:

```overseer
div NewTask (layout="horizontal") {
    textbox title (placeholder="what") = ""
    textbox points (placeholder="points") = ""

    button add (label="add") {
        on click {
            append (list="/project/Items", from="..") {
                - added = $(now())
            }
        }
    }
}
```

The entry is still made from the list's template; the source only supplies values. Fields are
matched by name - and by the names of the divs they sit in, with unnamed wrappers ignored on both
sides - and each value is converted to the type the template gives that field: text to a number, a
date or a flag, `3,5` as well as `3.5`. A value that cannot be converted, or an empty one, is left
out, so the template's default stands. A field the block names itself is the block's. Fields the
template does not have are ignored, and so is a field the template works out by a formula: it keeps
its formula. A field the source works out is copied as what it works out to.

The source can be a list entry as well as a form, and its lists come along too. A list is matched
by name the way a field is, and each of its entries becomes an entry of the new entry's list of the
same name - made from that list's own template and filled by name in the same way, so a list nested
deeper still comes along as well, in order. This is how a project item closes and reopens: each
handler is one copy between the open list and the closed one, so a field or a list added to both
templates later goes both ways without being named in either.

```overseer
append (list="/project/History", from="..") {
    - finished_at = $(now())
    - status = $(../stage)
}
```

`from` can name a list, and then every entry of it is copied, in its order, each one as a copy
from that entry would be - `prepend` puts them at the front in the same order. The block applies to
every copy. A list of plain values, or one whose template is a field, copies its values, into another
such list; `from` naming one field gives its value to such a list too. A key the target already
holds refuses the press, as for one entry; to put the copies in place of what a list holds, empty it
first, in the same press:

```overseer
button archive (label="Archive all") {
    on click {
        clear_list (list="/shelf/Archive")
        append (list="/shelf/Archive", from="/shelf/Books") {
            - archived = $(today())
        }
    }
}
```

The source is read as the press has left it so far: a list copied into itself is copied once, and a
list emptied earlier in the press copies nothing.

The textboxes a copy read are emptied afterwards - back to what they start with - and a textbox
anywhere else keeps what was typed into it.

A textbox can start from a formula, and then it offers what the formula works out until something
is typed over it - and offers it again, worked out anew, once a copy has emptied it. The project
documents' id box offers a short code for the next item this way:

```overseer
textbox handle (placeholder="id") = $(fresh_key(/project/Items, /project/History))
```

`fresh_key(list, ...)` gives four letters and digits that no entry of the keyed lists it is given
holds as its key, leaving out `0`, `o`, `1` and `l`, which read as one another. It is made from
the keys already used rather than at random: it stays the same while the lists do, rather than
changing each time the document is worked out, and moves on once an entry is added.

#### Narrowing a list

A textbox that says `narrows` hides the entries of that list it does not match, as it is typed
into, and `by` names the fields it is matched against. Typed text is found in any of them - the
fields, not what is on screen, which is formatted and sometimes hidden - and a name that is a list
or a div searches every field under it, so naming a list of comments finds an entry by anything
said in them. Given a `vocabulary`, the box picks values instead: an entry must hold every one
picked when the field holds tags, and any of them when it holds one value - an `enum`, or a
`string` such as a key. A list narrowed by several boxes shows the entries every one of them lets
through.

A program reading a document through the server searches a list the same way, without a box:
`GET /v1/search` answers with the entries holding every word of a text, the closest first (see
API.md).

On a list drawn as a tree, a box that says `branch=true` brings everything under an entry it
matches along with it, at every depth: given an entry's key, it shows that one branch of the tree.
The other boxes then narrow within it.

```overseer
div Narrow (layout="horizontal", spacing=10) {
    textbox find (placeholder="find", narrows="/project/Items", by="title, handle, Comments", width=20%) = ""
    textbox stage (placeholder="stages", vocabulary="/project/Stages", narrows="/project/Items", by="stage") = ""
    textbox labels (placeholder="tags", vocabulary="/project/Labels", narrows="/project/Items", by="labels") = ""
}
```

What such a box holds is a view, as a fold is: it is never written, never sent with a press and
never emptied by one, it can be typed into where nothing else in the document can be changed, and
it keeps what it holds while the page is open. A tree keeps a match's ancestors in sight, dimmed,
and a board's columns count what they show.

`narrow (path) = value` puts a value in such a box from a press, and like `fold` writes nothing. A
box that holds that value already lets go of it instead, so the entry of a tree that picks itself
when it is pressed is pressed again to show the whole list:

```overseer
div Narrow (layout="horizontal") {
    textbox branch (vocabulary="/project/Items", narrows="/project/Items", by="handle", branch=true) = ""
}

div Item (layout="horizontal") {
    on click {
        narrow (path="/project/Narrow/branch") = $(./handle)
    }
    string handle = ""
    string parent (hidden=true) = ""
}
```

Anything but a box that narrows a list is refused as its target.

#### A whole entry as the thing you press

A div can carry `on click` as well as a button can, and then the whole of it is pressed wherever
it is touched - on a phone, a row of a list is a much bigger target than a button at the end of
it.

```overseer
div Item (layout="horizontal") {
    timestamp added (hidden=true) = "2026-01-01T00:00:00Z"
    string handle (hidden=true) = ""
    string name = $(/shopping/Types.filter(|x| x/handle == ../handle)/name)
    float amount = 1

    on click {
        append (list="/shopping/History") {
            - handle = $(handle)
            - amount = $(amount)
        }
        remove (list="/shopping/List", key-field="added", key-value=$(added))
    }
}
```

The actions run from the div's own place, one level down from where a button inside it would
stand - so `$(./amount)` is the entry's own field, where a button would say `$(../amount)`. A bare
`$(amount)` finds it too, but would go on to an ancestor's `amount` if the entry had none.

The actions of a press run one after another, and each reads the document as the ones before it
left it. An action that takes away the entry being pressed - a `remove`, or a `move` to another
place - does not stop the ones after it: they go on reading the entry's fields as they were when
it left, so a trash button can remove an entry from every list that might hold it, in any order.
What they write still goes to the document, so writing to a field of the entry taken away refuses
the press: that entry is no longer in it.

Something inside the div that can be changed keeps its own taps, and nothing reaches the div: a
field that can be edited, a checkbox that can be ticked, a button with an `on click` of its own, a
link. Anything that cannot be changed lets the tap through to the div - a worked-out value, a
field declared `mutable=false`, a checkbox that only shows something, a date, a group or a button
with no action of its own. A worked-out value inside a pressable div does not open its formula on
a double tap either, since its taps are the div's. An entry inside another pressable entry takes
the tap itself, and the outer one does not see it.

#### A tap or a hold

`on hold` sits beside `on click` on a button or a div, and tells a tap from a press held down: a
press held still for the node's `hold` time runs `on hold`, and one let go sooner runs `on click`.
A press that moves off the node, or that turns into a scroll, runs neither. On a computer a
right-click is a hold at once, and from the keyboard Enter or Space held down is one. `hold=` is a number
of seconds, or says its unit - `hold="2s"`, `hold="600ms"`; without it a hold is 0.6 seconds,
about as long as a phone's own long press. A div with `on hold` and no `on click` is pressable
too, and a tap on it does nothing.

```overseer
div Cell (hold="2s") {
    bool flagged = false
    bool open = false

    on click {
        toggle (path="./flagged")
    }

    on hold {
        set (path="./open") = true
    }
}
```

A hold is run as a click is: from the node's own place, as one change and one step to take back.
While a press is held, the theme's `hold { style }` can show it: `fill` fills the node from the
bottom over the hold time, `ring` draws a ring that closes over it, and `none`, the default, shows
nothing. Both are drawn in its `color`, as written, or else in the theme's `accent`, faint for a
fill. `particles = dots` sends dots out from the middle of the node for as long as the press
lasts, with any `style` or none, and draws none where motion is stilled. Each goes away as soon as
the press is let go, moves off or becomes the hold.
`press` runs another node's `on click`, never its `on hold`. On an entry of a movable list, a
long press that begins dragging the entry is a drag, and not a hold.

#### A double click

`on dblclick` on a button or a div runs on a double click, or a double tap on a phone, anywhere on
it that a tap would reach (see "A whole entry as the thing you press"): a field that can be edited
there keeps its own double tap, which edits it, and a worked-out value passes it on. The clicks
that make up a double click are clicks as ever, so a node with both `on click` and `on dblclick`
runs its click on each of them and then the double click. A div that only says `on dblclick` is
not drawn as something to press, since a single tap on it does nothing. A double click is run as a
click is: from the node's own place, as one change and one step to take back. A project tracker's
rows say it, to copy a link to the row:

```overseer
div Item {
    string handle = ""

    on dblclick {
        call (name="copy") {
            - link = $("project/Items/[" + handle + "]")
        }
    }
}
```

#### Opening a field for editing

`start_editing` opens a field as though it had been double-tapped, with the cursor in it:

```overseer
div Task (layout="vertical") {
    div (layout="horizontal") {
        string title = ""
        button note (icon="note") {
            on click {
                start_editing (path="../comment")
            }
        }
    }
    string comment (hidden=$(comment == "")) = ""
}
```

It is for a field with nowhere to tap. A comment hidden while it is empty takes no room, so the task
stays one line, and the button beside it opens it. A hidden field is shown for as long as it is
open, and hidden again if it is closed as empty as it was.

The path is found by the same rules as any other action's, and a field that is not there refuses
the press. It changes nothing by itself - the field is written when something is typed into it -
so a press that only opens a field is answered without working the document out again. After
other actions in the same block, the field opens once they have run.

An action's path can name an entry of a list by its place, `[0]` the first and `[-1]` the last,
counting from the end when the number is negative. A list without a key has nothing else to
name an entry by, and this is how a press reaches the entry it has just made - one press adds a
comment and opens it for typing:

```overseer
button add (label="add comment") {
    on click {
        append (list="../Comments") {
            - at = $(now())
        }
        start_editing (path="../Comments[-1]/body")
    }
}
```

A place past either end names nothing, and the press is refused.

#### Folding a div away

A div that says `foldable=true` can be folded away and brought back. With a label, the label is
drawn as a header with a chevron, and pressing it anywhere folds the div or unfolds it: folded,
the header stays and everything under it goes. Without a label there is nothing to press, so the
div folds away whole and only an action brings it back. Either way what is folded is simply not
drawn, and what is around it closes up.

```overseer
div Task (layout="vertical") {
    string title = ""
    div Notes (foldable=true, folded=true, label="Notes") {
        list Comments (entry=<Comment>) { }
    }
}
```

`folded` says where it starts, open unless it is said. A fold is how somebody is looking at the
document, not something the document says: the page keeps it, for that tab, through a redraw
and a reload, and the file, the bot and anyone else looking never see it. It is kept by where
the div is, and inside a list with a `key` by the entry's key, so it stays with its item when the
list is sorted or filtered.

`fold`, `unfold` and `toggle_fold` do the same from any action block, with `path` found as any
other action's is. A target that is not a foldable div refuses the press. Like `start_editing`
they change nothing in the document, so a press that only folds is answered without working it
out again. A button whose press opens a div - `toggle_fold` or `unfold` - is drawn pressed while
the div is open, so a row of such buttons says which of its sections are showing.

```overseer
button notes (label="notes") {
    on click {
        toggle_fold (path="../Notes")
    }
}
```

`folded` can be a formula, and that is how one press folds many divs. A fold made by hand holds
only while the document goes on saying what it said when the fold was made; once `folded` reads
otherwise, the div follows the document again. So a guarded flag, turned over by a button, folds
or opens every div that reads it, and each can still be opened by hand afterwards:

```overseer
bool fold_all (mutable="guarded") = false

button all (label="fold all") {
    on click {
        toggle (path="/project/fold_all")
    }
}

div Notes (foldable=true, folded=$(/project/fold_all), label="Notes") { ... }
```

`hidden=true` wins over any fold.

A foldable div that also says `float=true` is drawn over the page while it is open, instead of
in its place: nothing around it moves to make room. It is put just below what opened it - the
button whose press unfolded it - or above it when there is no room below, and always inside the
window; opened by anything else, it floats where it would have been drawn. A press anywhere
outside it folds it again, and so does Escape, so opening a second one folds the first. A press
inside it leaves it open, as a picker needs; a menu folds itself by ending its buttons' actions
with `fold`. Its fold is the viewer's like any other, but it is not kept past a reload.

```overseer
div Item (layout="horizontal") {
    string title = ""
    button more (label="…") {
        on click {
            toggle_fold (path="../menu")
        }
    }
    div menu (foldable=true, folded=true, float=true) {
        button rename (label="Rename") {
            on click {
                start_editing (path="../../title")
                fold (path="..")
            }
        }
    }
}
```

#### Asking the host for an operation

`call` asks whoever shows the document - the page in a browser, or the desktop app - for one
operation out of a fixed set: going to another document, signing out, changing a password,
copying a line. Its arguments are written in its block as an append's fields are, `- name =
value`, and can be formulas; `into=` names a guarded field for what the operation answers.

```overseer
div (mutable="guarded") {
    string key_name (label="Name") = ""
    string said = ""
}

button make (label="Make a key") {
    on click {
        call (name="make_key", into="../said") {
            - name = $(../key_name)
        }
    }
}

button tasks (label="My tasks") {
    on click {
        call (name="open") {
            - path = "tasks/tasks.os"
        }
    }
}
```

The press only names the operation; the host runs it once the press is answered, after
everything else the press did, and calls in one press run in the order they are written. Nothing
is written to the document by the call itself and nothing joins its undo. The arguments are
worked out where the call is, so a formula reads what the actions before it left.

What an operation answers - a sentence, a key, a link - is written into the `into` field as though
typed there, and so is the sentence a refused operation answers with. The field has to be
guarded, here or above (see "Who may change what"): what an operation answers belongs to whoever asked,
never to the document, and a call into any other field refuses the press. A refused operation with
no `into` is said on the status line. So is what `copy` answers, which nothing else would show. A refused operation never stops the calls after it.

The host checks each request as it would one made by hand - the current password, whether the
person is an admin - so a document can ask for nothing its viewer could not already do. A name
that is not in the table refuses the press; an operation the host does not have - an account on
the desktop, a file from the disk in a browser - answers that it is not available here.

| operation | arguments | answers | host |
| --- | --- | --- | --- |
| `open` | `path`, the document as the host names it - in a browser, every document there is to open where it names none; the address it goes to names the document in full, `/doc/<username>/tasks.os` for a person's own `tasks.os` | | both |
| `undo` | | | both |
| `look` | `theme`, `mode` (`light`, `dark`, `system`), `week_start` (a day, or `system`), any of them | | both |
| `save_profile` | `name`, `color`, `icon`, `shape`, `bot` - the account is a bot when it is `true`, a person otherwise, so a call that leaves it out makes the account a person's | `Saved.` | browser |
| `change_password` | `current`, `password` | `Changed.` | browser |
| `make_key` | `name` | the key, shown only this once | browser |
| `drop_key` | `name` | `Revoked "name".` | browser |
| `invite` | | a link to join, good for one person | browser |
| `reset_password` | `person`, a username | a link that sets their new password | browser |
| `sharing` | none: the person's sharing document is opened, made the first time | | browser |
| `sharing_reach` | | what each entry of the person's sharing document comes to, a line each: the documents it covers and who it is with | browser |
| `sign_out` | | | browser |
| `copy` | `text`: put on the clipboard; or `link`, an address in the document, as the API writes it - the clipboard gets a link to the document as the page shows it, by its full name, opening at that node (see API.md); an empty one links the document itself. A link is browser only | `Copied.` | both |
| `fold_drawer` | `folded`, turned over if left out | | both |
| `source` | `open`, turned over if left out | the document's source is shown under it, to edit as text, or taken away; nothing where the viewer may not read its text (`host/open/source`) | both |
| `describe` | `path`, a document as `open` names it | what it is called, as `host/open/label` says of an open one; nothing for one the viewer may not read, or one with no label | both |
| `new_document` | `path`, the new document as `open` names it - `.os` is added when it has no extension; a person's own folder unless it names a folder shared with them to `edit_source`. `text`, what it starts as, or `from`, a document the viewer may read whose text it starts as a copy of (`library:examples/games/life.os`); one empty tab when neither is given. `open`, `false` to stay where the press was | the document is made and opened, never over one already there, and refused when the server cannot read its text; with `open=false`, its full name, so that one press can make a second document naming it | browser |
| `open_file`, `new_file` | | | desktop |

In a browser, `open`, `sharing` and `new_document` go to their document in a new tab when the press
was a middle click or a Ctrl+click (Cmd+click on a Mac), as a link would, and the page stays where
it is. Only what calls one of them answers the middle button; on anything else it does nothing.
A plain press of `open` shows its document in the page already running, drawer and all, at the
document's own address, and the browser's back and forward move between the documents shown so.

A secret textbox (see "A form that fills an entry") is handed to an operation by naming it,
`<path>`, rather than read with a formula. The host reads what is typed into it and passes that
straight to the operation, so a password reaches neither the document nor the server's memory of
the viewer; the box is emptied once the operation has run. Naming anything but a secret textbox
this way refuses the press.

```overseer
div (mutable="guarded") {
    textbox current (placeholder="current password", view="secret") = ""
    textbox password (placeholder="new password", view="secret") = ""
    string said = ""
}

button change (label="Change the password") {
    on click {
        call (name="change_password", into="../said") {
            - current = <../current>
            - password = <../password>
        }
    }
}
```

A press made over the server's API (`/v1/event`) runs no calls: there is no page to run them.

### 4. Fields and Marks

What a field shows besides its value - icons, chips, pictures, charts - and the nodes drawn with
no value at all.

#### Showing values

A number is shown as it is unless the field says otherwise: `precision` gives the digits after the
point, `format="trim"` drops the zeros that leaves at the end, and `prefix` and `suffix` go either
side of it. What is stored is the number alone.

```overseer
float weight (precision=1, suffix=" kg") = 82.46          // 82.5 kg
float portions (precision=2, format="trim") = 1.5          // 1.5
int price (prefix="$") = 12                                // $12
```

A `timestamp` is stored as a moment and shown in the viewer's own time zone: by `precision`,
`seconds` unless it says `minutes`, `hours` or `days` (`second`, `minute`, `hour` and `day` say
the same), or by `format` - `date`, `time` (to the `precision` given), `datetime` or `iso`, the
local date and time as `2026-10-18T09:30:00`, without an offset.

```overseer
timestamp eaten (format="time", precision="minutes") = "2026-10-18T09:30:00+04:00"   // 09:30
```

`shown` gives the text a field is drawn as in place of its value, on any field that holds one. A
column of counts that is mostly zeros reads best with the zeros left blank:

```overseer
int main (label="Main", shown=$(main == 0 ? "" : main)) = 0
string note (shown=$(note == "" ? "?" : note)) = ""
```

What `shown` gives is the whole text: no `precision`, `format`, `prefix` or `suffix` is added to
it. A number it gives back is drawn as the formula gives it, so a formula that wants a precision
writes it itself. An enum is drawn as the text instead of its chip, and is still pressed to pick.
`shown` is only how the field looks. The value stays what it is in the file, in formulas, in a
box that narrows a list, when a list is sorted by it and when an entry is copied (`append` with `from=`), and
editing the field opens on the value, not on the text.

A field that states no value - none written, or `null` - reads its `fallback`, and failing that its
`default`: a value or a formula, worked out where the field stands, that both the page and every
formula reading the field take as its value until something is written in it. Writing a value
ends it; clearing the field brings it back.

```overseer
float portions (fallback=$(grams / portion_weight), default=1) = null
float grams (fallback=$(portions * portion_weight)) = null
```

`fallback` is tried first, and `default` when the fallback gives nothing.

`freeze=true` keeps what a formula gave at the moment its entry was made: in a new entry the field
is written with the value its formula works out, and from then on it states that value rather than
following the formula. A calendar's day is made when something is first written in it, and its
fields marked `freeze=true` are written then. A day's target that starts as yesterday's, and stays what it was once
yesterday changes, is a formula with `freeze=true`.

#### Icons

A button can show an icon, alone or in front of its label: `icon` names one from the library
that comes with Overseer. An icon is drawn in the colour of the text around it.

```overseer
button add (icon="plus", label="Add") { }
button note (icon="note") { }
```

Names are lower case, words joined by `-`. The library holds Overseer's own icons - `cross`,
`check`, `arrow-up`, `arrow-down`, `arrow-left`, `arrow-right`, `ellipsis-h`, `ellipsis-v`,
`burger`, `note` - then every icon of [Lucide](https://lucide.dev/icons) and of
[Tabler](https://tabler.io/icons) under their own names, Tabler's filled ones with `-filled`
added (`heart-filled`). Where two have the same name, the first in that order is the one drawn. A
name the library does not have leaves an empty space the size of an icon. An icon-only button
says its name on hover. A button wider than what it shows - given a `width`, or stretched across
a vertical div - keeps its icon and label together in its middle.

The names are a vocabulary every document can pick from, `host/icons` (see "What it is shown
in"), so a field holding an icon's name picks one with a search, its chip drawn with the icon:

```overseer
enum icon (label="Icon", vocabulary="/host/icons") = "carrot"
```

##### Icons in text

Any text a document shows can hold an icon, written `<icon=name>` where the icon goes: a label, a
value, a tab's label, a button's label, a tag or enum name, hover text, markdown.

```overseer
string due (label="<icon=clock> Due") = "today"
button add (label="<icon=plus>") { }
- {
    - tag = "veg"
    - name = "<icon=carrot> vegetable"
}
text note (markdown=true) = "<color=red | <icon=alarm-clock> **late**>"
```

The text is kept as written - in the file, in formulas, in the editor - and only drawing turns
the tag into the icon. `icon="plus"` on a button is the short way of writing a label of
`<icon=plus>`; a button or a chip that shows only icons says its name, or its tag, on hover.
Anything else in angle brackets stays text. Where only text can go - the window's title - the
icons are left out.

A document can bring its own icons: a name with a `/` in it, or ending in `.svg`, is the path of
an SVG file relative to the document's own folder. It is drawn in its own colours. After the name,
`color=` draws any icon - the library's or the document's - in one colour instead of the text's.

```overseer
string carrot (label="<icon=icons/carrot.svg> Carrot") = "fresh"
string late (label="<icon=alarm-clock color=#E91E63> Late") = "2 days"
string pantry (label="<icon=icons/jar.svg color=gray> Pantry") = "full"
```

Only the document's folder and the folders under it can be reached: a path that starts at a root
or a drive, or holds `..` or a `:`, names no icon on any system, and nor does a file that is not `.svg` or is larger than
256 KB. Such a name, like one the library does not have, leaves an empty space where the icon
would be. The SVG is drawn as a picture, so nothing it carries runs.

##### Chips in text

Any text a document shows can name an entry of a vocabulary (see "Tags"), written `<#key>`: it is
drawn as that entry's chip, with its name, its colour and its `title` on hover - the chip a `tags`
field holding the key would draw. The key is looked up in the text's own field's `vocabulary`, or
else the nearest `context vocabulary`, so a container that names a list once lets everything inside
mention its entries:

```overseer
tab project (label="Project") {
    context vocabulary = "/project/Items, /project/History"
    ...
    text body (markdown=true) = "Waits on <#parser>, as <#escape> did."
}
```

A key no vocabulary holds is drawn as a plain chip of the word. As with icons, the text is kept as
written - in the file, in formulas, in the editor - and a box that narrows a list matches the key inside it. Inside
markdown code, `` `<#key>` `` stays text, and so does `` `<icon=name>` ``.

`#` is one of eight marks, `# @ $ : % ~ ^ +`, and each names entries of its own lists: those a
vocabulary writes with that mark in front of their path. A path with no mark is `#`'s, so text can
name a task as `<#parser>` and a person as `<@ap31>` side by side:

```overseer
tab project (label="Project") {
    context vocabulary = "/project/Items, /project/History, @/people/People"
    ...
    text body (markdown=true) = "<@ap31> asks whether <#parser> is done."
}
```

Each mark is looked up on its own: the field's own `vocabulary` if it names a list for that mark,
else the nearest `context vocabulary` that does. A container that says only
`context vocabulary = "@/guests/People"` changes who `<@...>` names inside it and leaves `<#...>` as
it was above. A field picks from its unmarked lists; the other marks are for text.

A mark typed in the text editor followed by a letter or more - `#pa` - opens a drop-down of the
entries whose key begins with what follows it, then those whose key, `name` or `title` holds it,
and picking one writes the chip in its place. It offers the entries of every list the mark's
vocabulary names, the first list's before the rest, so a project's text can mention a closed item
as readily as an open one. That includes the entries of the parts a list has not read, whose chips
the server summarises (see "Keeping a list in parts"), so the whole history is offered without being read.

A `context vocabulary` can also be a block whose elements each name lists, marks and all. It merges
as any context does (see "Contexts"), so each layer of a document - a template, an instance made
from it, a mounted document, a container inside - adds its own element with `+` or replaces one by
name, and keeps what the others said. A value, which a value written on the same container
replaces, cannot do that:

```overseer
div (hidden=true) {
    tab Project {
        context vocabulary {
            - items = "/project/Items, /project/History"
            - people = "@/project/people/People"
        }
        ...
    }
}

<Project> project {
    context vocabulary {
        + docs = "%/project/Docs"
        - people = "@/team/People"
    }
}
```

The lists of a mark are those of the nearest value naming any for it, then those its elements name.

Pressing a chip that stands for an entry - in text, in a `tags` field, or an `enum` with nothing to
pick - shows the entry: the folds and tabs around it open, it is scrolled into view and marked for
a moment. An entry past its list's `window`, or in a part the list has not read, is read in first,
for this reader alone, as "show more" would. An entry a narrowing box hides, or one in a list the
page does not draw, is not shown, and the chip says why on hover.

#### Images

An `image` shows a picture the document keeps beside it: its value is the path of a PNG, JPEG,
WebP or GIF file relative to the document's own folder.

```overseer
image plate (width=50%) = "images/plate.jpg"
image shelf (label="The pantry shelf") = "images/shelf.png"
```

It is drawn as large as it is given room for, keeping its proportions: `width` and `height` size
it, as they size any node. Its label heads it and says what the picture is to whoever cannot see
it; without one, its name does. The same paths are reached as an icon's, under the document's
folder and nowhere else, and a file larger than 8 MB is refused. A path that cannot be reached, or
a file that is not there, leaves an empty space. A picture is fetched only when it is drawn, so one
inside a folded div costs nothing until the div is opened. Markdown text shows the same images,
`![plate](images/plate.jpg)` (see "Markdown Text Formatting").

A picture pasted or dropped into the editor of a markdown text is kept beside the document, in
`images/<document name>/` under a name made from the time, such as
`images/tracker/20261014-153012.png`, and the text gets `![](images/tracker/20261014-153012.png)`
where the caret is. The same types and the same 8 MB hold as for a picture shown. A text that
says `markdown=false`, and a one-line field, take no pictures, since there the reference would
only be words. Removing the reference from the text leaves the file where it is.

#### Sounds

An `audio` plays a sound the document keeps beside it: its value is the path of an MP3, M4A, AAC,
Ogg, Opus, WebM, WAV or FLAC file relative to the document's own folder.

```overseer
audio memo (label="Voice memo") = "sounds/memo.webm"
```

It is drawn as a small player - a button that plays and pauses, the bar of what has been played,
which a press moves to that point, and the time - and the theme's `audio` kind says how it looks.
Its label heads it; without one, its name says what it is to whoever cannot see it. The paths are
reached and refused as an image's are (see "Images"), with a limit of 16 MB, and a sound is
fetched only when its player is drawn. One that cannot be reached is a player that does not play.
Starting one sound stops any other on the page. A press on a player is the player's alone: it
does not open the text it is in for editing, nor press the entry it belongs to.

A markdown text plays the same sounds, written as a picture is, `![memo](sounds/memo.webm)`: a
reference whose path ends in a sound's extension is drawn as its player. A sound dropped or pasted
into the editor of a markdown text is kept as a picture is, in `sounds/<document name>/` under a
name made from the time, and the text gets `![](sounds/journal/20261123-091500.webm)` where the
caret is. The editor has a `Record` button too, which records from the microphone until it is
pressed again, then keeps the recording the same way. It records at a rate meant for a voice, so
an hour fits in the limit, and stops and keeps the recording by itself as it nears it. Saving the
editor while it records keeps the recording and saves the text with it; cancelling drops the
recording, and the status bar says so. A recording that cannot reach its text is never let go
silently: refused, a note at the foot of the page says why and offers to send it again or to
download it; kept after its editor closed, the note gives its reference to put in by hand. A browser lets a page use the microphone only over HTTPS or on the machine itself,
and where it cannot the button is not shown.

Where the theme's `audio/request` is `transcription`, a sound in a markdown text has a box beside
its time asking for it to be transcribed, and the box is kept in the sound's alt text:
`![transcribe](...)` asks for a transcription, `![transcribed](...)` says one was made - its box
is drawn ticked and cannot be changed - and any other alt text asks for nothing. Ticking or
unticking the box rewrites that one reference, to `transcribe` or to nothing, and writes the text
as an edit of it would be - only a text that may be changed and holds what is drawn, not a
formula's result. A sound recorded with the editor's `Record` button there is written ticked, and
one dropped or pasted in unticked. Nothing in Overseer transcribes: the mark is for whoever reads
the document, such as an agent loop working a tracker.

A list item that starts with `[ ]` or `[x]` is a task, drawn with a box ticked as it is written,
and a done task's words struck through - a checklist is a list of them, and a single checkbox a
list of one:

```overseer
text packing (markdown=true, mutable=true) = "- [x] passport
- [ ] charger
    - [ ] the long cable
- [ ] Agree with the plan"
```

A click on a box rewrites that task's `[ ]` to `[x]`, or back, and nothing else of the text, and
writes the text as an edit of it would be - its `on change` runs, and one undo takes it back. Only
a text that may be changed and holds what is drawn takes clicks, not a formula's result; anywhere
else the boxes are drawn and cannot be clicked. A task written in code is text, and is no task.

A list item that starts with `( )` or `(x)` is an option of a selector, drawn as a round button,
and one that starts with `(+)` or `(+n)` an option of a vote, drawn as a button with its count -
`(+)` counts none:

```overseer
text lunch (markdown=true, mutable=true) = "Where:
- ( ) Pizza
- (x) Noodles

What next:
- (+2) Hiking
- (+) Cinema"
```

A click on a selector's option marks it `(x)` and clears every other option of the same list - an
option of another list, or of a list nested in it, keeps its mark. A click on a vote's option adds
one to its count, and nothing takes one back. Both rewrite only the lines they mark and write the
text as a click on a task's box does, in the same texts; a list may mix options with plain items.

Where the theme's `markdown/sign` is `me` and someone is signed in - `me/handle` is not empty -
each click also says who made it, with their chip at the end of the line. Ticking a task adds
`<@handle>` (once), and unticking it takes every chip at its end off: `- [x] buy milk <@ap31>`.
Choosing an option moves the chip with the choice - the chosen line ends with the chooser's
alone, and the other options of the list with none: `- (x) Option B <@ap31>`. A vote adds one
and the voter's chip, `- (+2) Option A <@bob> <@ap31>`, and a second click by the same person
takes it back, one less and their chip gone; `(+1)` goes back to `(+)`. Elsewhere, or with
nobody signed in, a click writes only its mark. The run of person chips a task or an option
ends with is drawn as their icons alone, the full chip on hover, whether or not the theme signs;
an author's own `<@bob>` at the very end of an option is taken for one of them.

#### Marks

A `mark` is drawn and nothing more: it is unnamed, holds no value, and, like an unnamed `div`, is
no step of any address, so it can be added to or taken out of a document without changing a
formula. Its `type` says what it draws.

`grip` is the place an entry of a movable list, or a card of a board, is dragged by: a press on it
lifts the entry whatever lies around it, and a finger on it drags at once. Where the entry cannot be
dragged - its list is not movable or is sorted with nowhere else to drop into, or the entry says
`movable=false` - it is drawn faint and lifts nothing.

```overseer
div Card (layout="vertical") {
    div (layout="horizontal") {
        mark (type="grip")
        string title = ""
    }
    text notes = ""
}
```

In a list drawn as a table a grip has a column of its own.

`separator` is a line. It runs across the way its parent lays things out - down a horizontal row,
along a vertical column - and its own `layout` turns it the other way. How it is drawn is the
theme's (see "The theme and the mode"): solid, dashed or dotted, how thick, what colour, and whether
it runs the whole way or is a short line in the middle.

```overseer
div Row (layout="horizontal") {
    string name = ""
    mark (type="separator")
    int count = 0
    mark (type="separator", layout="horizontal")
}
```

In a list drawn as a table the rules between columns are separators the entry declares, one for
each place a rule is wanted. Each has a column of its own that takes no room unless it asks for a
`width`, so its line sits on the edge between its neighbours, and the same separator lines up from
row to row and on through the heading. One laid along the row, as the last one above, is a line of
its own across the row, under it or over it as it comes last or first.

A `mark` of a type the page does not know draws nothing.

#### Showing a time as a duration

A `timestamp` draws as an absolute moment by default, or as a duration either side of now:

```overseer
timestamp last_done (format="elapsed") = "2026-09-14T18:00:00+04:00"   // "4d 3h 05:12"
timestamp deadline (format="remaining") = "2026-09-20T09:00:00+04:00"  // "02:03:04"
```

The duration is drawn as a clock: `mm:ss`, with hours in front once there are any and `4d 3h` in
front once there are days. `clock` draws it otherwise - `seconds`, the seconds alone;
`hh:mm:ss`, hours however many; `long`, `4 days 3 hours 05:12`:

```overseer
timestamp since (format="elapsed", clock="long") = "2026-09-14T18:00:00+04:00"   // "4 days 3 hours 05:12"
```

`elapsed` and `remaining` are values of the same `format` that draws a moment as a `date`, a
`time`, a `datetime` or `iso`, so a timestamp has one parameter saying how it is shown. A moment on the other side of now
- one still to come for `elapsed`, one gone by for `remaining` - is drawn with a `-` in front.

Both redraw once a second without the document changing, which is the point: the value stored
is the moment, and only its reading moves. There is no timer node - there was one, and it also
fired actions on a schedule, which only worked while the app happened to be open. Anything that
has to happen whether or not a document is open belongs outside the document; state that moves on
a clock while somebody watches - a game's step - is `on tick` (see "Events"), and is theirs.

#### Tags

A `tags` field holds several labels in one string, drawn as chips and matched against a
vocabulary elsewhere in the document. A label not in the vocabulary still shows, marked as no
longer listed — the field really does hold it.

```overseer
div Label (layout="horizontal") {          // the vocabulary: a handle, a name, a colour
    string tag = ""
    string name = ""
    string color = "#6b7280"
}
list Labels (entry=<Label>, key="tag") { }

tags labels (vocabulary="/project/Labels", width=24%) = "perf, correctness"
```

An entry of the vocabulary is known by its list's `key` - `tag` when the list names none - so a
list of tasks keyed by `handle` serves as well as a tag list. Its `title`, where it has one, is
what its chip says on hover - over whatever its field's `hover-text` says (see "Saying More
When Asked") - and its `icon`, where it names one of the library's icons (see
"Icons"), is drawn before its name - a person's chosen icon, a stage's or a label's alike. Its
`shape`, where it names one of the shapes below, is the shape of its chip wherever it is drawn,
over the shape the field asks for - so a person's chip looks the same in a column of owners, in a
mention in a comment and in the drawer.

Its `name` is inline markdown, drawn the same in every chip of it - in a field, a picker, a narrowing box
and a `<#key>` in text: bold, italic, strikethrough, code, `<color=... | ...>` and `<icon=...>`,
so a name can carry an icon or a colour on each letter. Paragraphs, links and images are not
drawn - a link is its words, since pressing a chip is the chip's - and raw HTML is text, as it is
in a text field. Where only text can go the name is read without its marks. An entry that gives
no name is drawn by its key as it stands, `__init__` and all:

```overseer
- {
    - tag = "claude"
    - name = "<icon=sparkles> <color=#d97706 | C>laude"
}
```

Several lists can be named, separated by commas: the picker offers
the first, never the entry the field is part of, and the rest only name and colour what is
already held. A mark typed in text offers all of them (see "Chips in text"). A task naming the
tasks it waits on, open or finished, each in its own colour:

```overseer
tags after (vocabulary="/project/Items, /project/History") = "parser, escape"
```

A picker offering more than a dozen chips opens with a box to find one in. Every word typed into
it must be found in a chip's key, `name` or `title` for the chip to stay; the arrow keys move
between those left, Enter picks the one lit, and Escape closes the picker. It shows the first
hundred that fit and says how many more there are, so a vocabulary of thousands - `host/icons` -
is narrowed by typing rather than drawn whole.

A `context vocabulary` (see "Contexts") is the vocabulary of every field inside its container that
names none of its own, and of the chips in their text (see "Chips in text"). A field that names its
own uses that one. So a project names its items once, on its tab, and both the field saying what a
task waits on and every comment that mentions a task draw from it, while its labels and its stage
keep their own lists:

```overseer
tab project (label="Project") {
    context vocabulary = "/project/Items, /project/History"
    ...
}
```

`shape` says how its chips are drawn: `pill`, rounded at the ends, which tags are unless told
otherwise; `box`, a rectangle with softened corners, which an `enum` is; or `slant`, a box leaning
right, its top edge ahead of its bottom one, for a third kind of label beside those two - a
project's milestones beside its tags and stages. A textbox that picks chips to narrow a list by
takes `shape` too. The other shapes are `round`, a circle around an icon alone and an ellipse
around a name; `tag`, pointed at the right; `notch`, a box with its corners cut off; `hex`,
pointed at both ends; `ticket`, with a half circle bitten out of each end; `bubbles`, a thought
bubble, its edges puffs of mixed sizes; `steps`, the same outline in upright squares; `chainsaw`, a pill with teeth
along its top and bottom; and `wave`, with waves along its top and bottom. A vocabulary entry with
a `shape` of its own is drawn in that one instead.

```overseer
tags labels (vocabulary="/project/Labels", shape="box") = "perf"
tags milestones (vocabulary="/project/Milestones", shape="slant") = "beta"
```

`chip="icon"` draws each chip as its entry's icon alone - or the first letter of its name, for an
entry without one - keeping its shape and colour, so a column of people can be as narrow as a
chip. The whole chip shows when the mouse rests on it, above whatever the field's `hover-text`
says. Only the field's own chips are drawn so: what its picker offers, and a box that narrows the
list by it, keep their names, and a value the vocabulary does not hold keeps its full, marked chip.

```overseer
enum owner (label="by", vocabulary="/project/people/People", chip="icon", width=32px) = "ap31"
```

Handed to a formula, a `tags` field reads as a list, so a document can ask what it holds:

```overseer
bool is_vegan = $(labels.filter(|t| t == "vegan").count() > 0)
```

#### Enum

One value out of a list of them: a task's stage, say. The same vocabulary a `tags` field reads -
a handle, a name, a colour - and the same chip, holding exactly one. Pressing it offers the other
values in the order the list gives them, and the one picked replaces it. A value the list does not
hold still shows, marked, as an unlisted tag does; with nothing chosen, a dashed chip is the place
to press, showing the field's `placeholder` if it has one - stated empty, `placeholder=""`, the
place says nothing until the mouse is on it. The picker never offers the entry the field is part
of. Its chip is a box rather than a
tag's pill, so the one value of a list reads apart from a set of labels beside it; `shape="pill"`
draws it as a tag.

```overseer
div Stage (layout="horizontal") {
    string tag = ""
    string name = ""
    string color = "#6b7280"
}
list Stages (entry=<Stage>, key="tag") { }

enum stage (vocabulary="/project/Stages") = "filed"
```

Stored as the plain text of the handle, so a formula compares it as the string it is:
`Items.filter(|x| x/stage == "ready").count()`.

Like any field it can say what happens when it changes, with `on change`. The value is sent with
the handler and the two are written as one change, so the handler reads the value just chosen and
one Undo takes back both - so an `if` there can act on it:

```overseer
enum stage (vocabulary="/project/Stages") = "filed" {
    on change {
        if (cond=$(../stage == "finished")) {
            append (list="/project/History") {
                - handle = $(../handle)
            }
            remove (list="/project/Items", key-field="handle", key-value=$(../handle))
        }
    }
}
```

`withhold` names values not to offer just now, separated by commas - usually a formula, as in
`withhold=$(open_kids > 0 ? "finished" : "")`, which keeps a task with work still open under it
from being finished. It changes only what the picker offers: a value held back can still be
written some other way, so a handler that must not act on it says so in its own `if`.

Once a value is picked, the picker offers only the others: an enum holds one of its values, as a
task always has a stage. `clearable=true` lets it be emptied again - the picker of a field that
holds a value then offers, first, a choice reading as its `placeholder` (a dash, when that says
nothing) that writes `""`, as any pick does, with its `on change` and one undo. So a column saying
whom an item is for can be made nobody's again:

```overseer
enum assignee (label="for", vocabulary="/project/people/People", chip="icon", placeholder="", clearable=true) = ""
```

`view="select"` draws the value as a drop-down rather than a chip: a box holding the chosen
value's name, with a caret. Pressing it opens the same picker, and everything else - `withhold`,
`placeholder`, `on change`, `mutable` - is as it is for the chip. With nothing to pick, or nothing
it may change, the box has no caret.

```overseer
enum look (label="Theme", vocabulary="/settings/Themes", view="select") = "default"
```

`view="segments"` draws every value as a button of one row, the chosen one pressed and filled with
its colour - the theme's `accent` when it has none. Pressing another chooses it, as a pick does.
What `withhold` names is greyed out and cannot be pressed, a value the list does not hold presses
none, and with nothing it may change the row is drawn but presses do nothing. A `clearable` enum's
row begins with the empty choice, pressed while the field holds nothing.

```overseer
enum mode (vocabulary="/settings/Modes", view="segments") = "system"
```

#### Charts

A `chart` draws its `plot`s, one series or one figure each. `kind` says how: `line`, unless it says
`pie`, `doughnut` (a pie with a hole) or `bar`. Its height is `aspect-ratio`'s share of its
width when it states no height: `aspect-ratio="16:9"`, `"4/3"` or a number.

A line plot reads a list: `source` names it, and `x` and `y` are lambdas giving each entry's point.
The source may narrow the list first with `filter`, `find` or `first`, as any formula does -
`source=$(/exercise/History.filter(|x| x/eid == ../shown))`, its `..` going up from the chart.

```overseer
chart trend (height=320px, width=100%) {
    plot sys (label="Systolic", color="#b42c22", source=$(/blood_pressure/History),
              x=$(|x| x/first_at), y=$(|x| x/avg_systolic))
}
```

A `height` in percent is a share of what the chart stands in; in a row it is stretched to the row,
so `height=100%` beside a list is as tall as the list. A chart has no width of its own to fit, so
with `auto`, `fit-content` or no `width` it takes a share of its row, as with `1fr`. The axes, grid and legend are drawn in the
theme's `muted` and `line`.

`curve` says how a line goes from one point to the next: `straight`, unless it says `smooth` or
`step`. A smooth line never bends past the points it joins. Said on the chart it is every plot's,
and a plot can say its own.

`curve="trend"` joins nothing: the points are drawn as dots, and a smooth line is fitted to them,
following where they tend rather than each of them. `smoothing`, from `0` to `1` and `0.5` unless
said, is the share of the plot's points each place of the line is fitted to: the more, the calmer
the line. It is said where `curve` is. The line never runs above or below the points it is
fitted to, so across a long gap between points it holds level rather than diving off the chart.
A plot of fewer than three points is drawn straight.

`x-scale="even"` on the chart gives every x its plots have one equal step, in order, so a month
without a point takes no more room than a day between two. The axis still says the real values,
and a trend is fitted to the points as they are drawn.

A click on a plot's entry in a line chart's legend steps it through three states: all of it drawn,
its curve alone without the points (so that points crowded in one place do not bury it), and
nothing; a trend's fitted line goes with its points. A plot drawing no line skips the middle state.
The chart keeps each plot's state while the document is edited.

Hovering a line chart shows, for each plot whose points reach as far as the cursor, its point
nearest the cursor's x - the slice of the chart under it. `hover="point"` on the chart shows only
the one point nearest the cursor instead.

`domain-x-min`, `domain-x-max`, `domain-y-min` and `domain-y-max` fix the axes; without them the
axes fit the points. A time on the x axis is drawn as a date, and an end of it can be said as one -
`domain-x-min=$(date_add_days(today(), -364))` shows the last year.

A pie plot is one slice, its `amount` a number; a bar plot is one bar, its `amount` drawn as a
share of its `limit`, with a line where the limit is, and `suffix` after the figures it shows. A
bar chart where no plot gives a limit draws the amounts themselves, on an axis in their units with
the `suffix` on it, and no line; in a chart where some plots give a limit, only those are drawn.

```overseer
chart macros (kind="pie", width=220px, height=150px) {
    plot protein (label="Protein", color="#4A90E2", amount=$(totals/protein * 4))
    plot fat (label="Fat", color="#e2a24a", amount=$(totals/fat * 9))
}
chart allowances (kind="bar", width=240px, height=150px) {
    plot salt (label="Salt", amount=$(totals/salt), limit=6, suffix=" g")
}
```

A pie or bar plot with a `source` reads a list as a line plot does, and draws one slice or bar per
entry, in the list's order. Its `amount`, `limit`, `label` and `color` may each be a lambda giving
the entry's own, or a plain value every entry shares. It stands among plots of their own, in its
place:

```overseer
chart tags (kind="bar", height=200px, width=100%) {
    plot each (source=$(/project/Labels), label=$(|t| t/name), color=$(|t| t/color),
               amount=$(|t| t/points_done), limit=$(|t| t/points_total), suffix=" pts")
}
```

### 5. Layout and Styling

#### Layout Parameters:
```overseer
// Layout direction control
div Container (layout=horizontal, spacing=10) {
    // Children arranged horizontally with 10px gaps
}

div Container (layout=vertical, spacing=5) {
    // Children arranged vertically with 5px gaps
}

div Container (layout=inherit) {
    // Inherits parent's layout direction
}

div Container (layout=opposite) {
    // Uses opposite of parent's layout direction
}

// Margin controls
div Element (margin=10) {
    // 10px margin on all sides
}

div Element (margin-top=5, margin-bottom=15, margin-left=0, margin-right=20) {
    // Individual margin control per side
}
```

`layout` is `horizontal`, `vertical`, `flow`, `inherit` or `opposite`; a div or list that says
none, or a value it does not know, runs the other way from its parent - across under a page that
runs down, so a top-level div without a `layout` is a row. `flow` fits as
many equal columns as there is room for and wraps the rest - three cards across on a wide window,
one on a narrow one - with `min-width` saying how narrow a column may get. On any other node
`min-width` and `max-width` are the narrowest and widest it may be drawn: with `width=fit-content`
a card grows with what it holds between the two, and its text wraps once it reaches the widest. `alignment` places the
children across the way they run: `near`, `center` or `far`. On a field in a list drawn as a
table it places the value across its cell - text, figure or chips - and the column's heading with
it: `enum stage (alignment="center")` is a column of centred chips under a centred name. `shadow` is `soft`, `lifted`,
`floating`, `none`, or a CSS shadow of its own.

```overseer
list Ideas (entry=<Card>, layout="flow", min-width=260px) { }
div Card (layout="horizontal", alignment="center", shadow="soft") { }
div Note (width=fit-content, min-width=200px, max-width=360px) { }
```

`motion` moves a node, by name: `pop` (it grows a little and settles back), `shake`, `fade` (it
appears), `burst` (dots fly out from its middle and fade, in its text colour) and `pulse`. `pulse`
runs for as long as `motion` says it. The others play once, when the value of `motion` **changes**
to them - not when the node is drawn, and not when the document is opened - so a formula says when:
`motion=$(flagged ? "pop" : "")` pops once as the flag goes in, and never again until it has come
out and gone back in. To play the same motion again, a value can carry anything after a colon,
which only makes it a new value: `motion=$("burst:" + digs)` bursts at every dig. A name the page
does not know moves nothing. The theme's `motion = none`, or a system set to reduce motion, stills
all of it. Markdown can move the letters of a run of text itself (see "Moving letters").

```overseer
div Cell (motion=$(open ? (mine ? "burst" : "fade") : (flagged ? "pop" : ""))) { }
```

`ease` makes a node's colours ease into their new values rather than change at once: its
background, text and border colours, its `shadow` and its opacity, each time any of them changes,
over the duration `ease` gives (`"900ms"`, `"0.9s"`, or a number of seconds). A change that
comes while one is still easing starts from where it had got to. Being a value like any other, it
can differ by direction - a cell of a game of life that lights up at once and dims slowly as it
dies. Size does not ease. The theme's `motion = none`, or a system set to reduce motion, turns it
off.

```overseer
div Cell (background-color=$(alive ? "#4ade80" : "#0f2a1d"), ease=$(alive ? "120ms" : "900ms")) { }
```

`offset-x` and `offset-y` draw a node shifted from where its turn puts it, without moving anything
around it: right and down, or left and up when negative. A size without a unit is in pixels, and a
per cent is of the node's own size, so `offset-x=-50%` moves it back half its width. Like any
value, an offset can be a formula, and the node follows it as it changes.

`on-top=true` lifts a node out of the flow and lays it over its parent: the parent takes no room
for it, and is the box it is placed in. `anchor` says where in that box, in the words a backdrop
icon's `position` takes, in either order - `"top right"`, `"bottom"`, `"left"`, `"center"`. An
anchor naming one side centres the node along it, and one that says nothing is the top left. The
offset then moves it from there, so a badge centred on its card's corner is anchored there and
pulled back by half its size. Lifted nodes lie over their siblings, one lifted later in the
document over one lifted before it, and under a floating div. In a list drawn as a table, a lifted
field is no column: it lies over its row.

```overseer
div Card (padding=12, border-style="solid 1px #cbd5e1") {
    string title = ""
    int unread (hidden=true) = 0
    string count (on-top=true, anchor="top right", offset-x=50%, offset-y=-50%, hidden=$(unread == 0)) = $(unread)
}

div bar (width=400px, height=12px) {
    div marker (on-top=true, anchor="left", offset-x=$(done * 4), width=4px, height=24px) { }
}
```

`view="table"` draws a list as a table, a column for each field of its entries, with `header=true`
for a heading naming them and `sticky=true` to keep the heading in view while the rows scroll. A
node of an entry that says `span="row"` is not a column but a line of its own across the row,
under the cells when it comes last and over them when it comes first - a folded thread of
comments under each task. Its `alignment` places its value along that line: `far` puts it at the
row's end, a stamp in its corner.

A table with less room than its columns need - many of them, on a phone - wraps each row into lines
instead: the cells follow one another, a column of 25% or more, or `auto`, takes a line of its own,
figures and times have their label before them, and the heading keeps only the labels a reader can
sort by. It goes back to columns once there is room.

```overseer
list Items (entry=<Item>, view="table", header=true, sticky=true) { }
div Item (layout="horizontal") {
    string title = ""
    int points = 1
    div Talk (foldable=true, folded=true, span="row", label="Talk") { }
}
```

#### Visual Styling Parameters:
```overseer
// Background colors
div Container (background-color=#FF0000) {          // Hex colors
div Container (background-color=red) {              // Named colors
div Container (background-color=rgb(0.2, 0.8, 0.5)) { // RGB triplets

// Font styling
text Content (font-size=16px, font-color=blue) {    // Pixels and named colors
text Content (font-size=120%, font-color=#333333) { // Percentages and hex
text Content (font-size=1.2em, font-color=rgb(0.1, 0.1, 0.1)) { // Em units and RGB
string title (font-weight=$(../kids > 0 ? "bold" : "normal")) = ""  // bold, normal, or 100-900

// Fixed sizing with multiple units
div FixedBox (width=200px, height=150px) {          // Pixel values
div ResponsiveBox (width=50%, height=auto) {        // Percentage and auto
div FitContent (width=fit-content, height=fit-content) { // Content-based sizing
div Thumbnail (width=48, border-radius=0) {         // A size without a unit is in pixels
div (layout=horizontal) {                           // Parts of what is left: the 200px first,
    div Main (width=2fr) {                          // then the rest split two to one, and the
    div Side (width=1fr) {                          // row filled exactly whatever its gaps
    div Logo (width=200px) {

// Overflow control
div ScrollableBox (width=200px, height=100px, overflow=auto) {
div ClampedBox (overflow-x=hidden, overflow-y=scroll) {
div (layout=horizontal) {                           // A container that scrolls takes the height
    list Exercises (width=50%, overflow-y=auto) {   // its row gives it: here the chart's, not
    chart Trend (height=800px, width=40%) {         // the list's own

// Border styling
div BorderedBox (border-style=solid 2px black) {    // Solid borders
div BorderedBox (border-style=dashed 1px red) {     // Dashed borders
div BorderedBox (border-style=dotted 3px blue) {    // Dotted borders
div BorderedBox (border-style=none) {               // No border

// Selective border controls
div TableCell (
    border-top=solid 1px gray,
    border-bottom=solid 1px gray,
    border-left=none,
    border-right=solid 2px black
) {

// Corner control
div RoundedBox (border-radius=8px) {                // Rounded corners
div SharpBox (border-radius=0px) {                  // Sharp corners
div Leaf (border-radius="0 50%") {                  // Corners as CSS rounds them
```

`border-radius` takes what CSS does: one size for every corner, or two to four in quotes, from
the top left round, `"0 50%"` for a leaf. A quoted `width` or `height` is CSS as written too,
`"calc(100% - 8px)"`.

A width in parts, `2fr`, is a share of what a horizontal row has left once the widths in pixels
and percent and the gaps between its children are taken: two children at `1fr` and `2fr` split it
one to two, and the row spans its container exactly however many children it has. `auto` is a
share of the rest like `1fr`, but never narrower than what it holds. A table's columns take both
the same way, and a column with no width at all is `1fr`. Parts are shares of a row, so a width in
parts outside one means nothing; there `auto` is the plain width a node would have anyway.

A height in parts is the same down a vertical column: a share of the height left once the column's
other children are drawn, never less than what the node holds. The top level of a document is such
a column, as tall as the window, so a node there with `height=1fr` fills the page down as it
already fills it across. Inside it, a row with `height=1fr` and `alignment="center"` holds what it
holds in the middle of the space left:

```overseer
div game (alignment="center", height=1fr) {
    div (layout="horizontal", spacing=16, width=fit-content) { }
    div (layout="horizontal", alignment="center", height=1fr) {
        grid Field (columns=9, rows=9) { }
    }
}
```

A style is the node's own. `background-color`, `font-color` and `font-size` given to a container
paint that container, and what is inside it is drawn in the theme, as though nothing had been said:
a background shows through what is inside it, but its text keeps the theme's colour and size. A
container whose contents should follow says so by changing the theme for them (see "Contexts"):

```overseer
div Sidebar (background-color="#16203a") {
    context theme {
        - text = "#f1f5f9"
    }
    string title = "Inbox"
}
```

The same holds for the borders, `border-radius`, `shadow` and `font-weight`. They style the node and
what it draws itself - a field's value - and never a node inside it, so `border-style=none` on a
list leaves the frames of the fields in its entries to the theme. On the node itself a parameter
wins over the theme, its kind keys included.

A width in pixels is kept. In a horizontal row too narrow for it, the row wraps it to the next line rather
than squeezing it, and a row wider than the page scrolls sideways inside a container that says
`overflow-x=auto`. A width in percent is a share of the row and shrinks with it. Together they lay out
columns of fixed-width cards that scroll rather than squash:

```overseer
div (overflow-x=auto) {
    div (layout="horizontal", width=1500px) {
        list Ideas (entry=<Card>, layout="horizontal", width=820px) { }
        list Done (entry=<Card>, layout="horizontal", width=420px) { }
    }
}
```

A stated size is the size of the box, not of what it holds. What does not fit is drawn past its
edge, as an `on-top` marker taller than its bar is meant to be, unless the box says `overflow=hidden`
to clip it or `overflow=auto` to scroll it. The fields inside keep their own spacing too, so a small
cell holds a line of text only when it says how little: `spacing=0` and `margin=0` on the cell, and
`padding=0` and `value-padding` on its fields. A coloured cell keeps the theme's text colour, so a
light one on a dark theme says `context theme { - text = "#1e293b" }` for what is inside it.

#### Hiding Labels:

A field shows its `label` beside or above its value. `hide-labels=true` on a field hides its own,
and a container can say once that the fields inside it do not, with `context hide-labels = true`
(see "Contexts"). That is what a list drawn as a table wants: the heading names the columns, so a
cell repeating the name says everything twice.

```overseer
list rows (entry=<Row>, view="table", header=true) { }

div Row (layout="horizontal") {
    context hide-labels = true
    string title (label="Title") = ""      // the label names the column, not the cell
    int points (label="Points") = 0
}
```

It reaches everything inside, so it need not be repeated on groups nested within, and a container
within that says `context hide-labels = false` shows its own fields' labels again. A field's own
`hide-labels` wins for that field. Written in an unnamed div, a context is the container's around
it; a group of fields inside a container that keeps its labels says it on each field.

The label is still part of the field, hidden rather than left out. Writing `label=""` instead
takes the name away altogether, which is worth knowing when nothing else on the screen carries
it: outside a table there is no heading, so a hidden label is not shown anywhere.

#### Saying More When Asked:

A field can carry text that is only read when somebody asks for it - the mouse resting on the
field. `hover-text="..."` says it outright; `hover-text=true` says the field's **label** instead,
which needs nothing written twice.

```overseer
float weight (label="Weight", hover-text="Measured before breakfast") = 82.5

div Row (layout="horizontal") {
    context hover-text = true
    ...
}
```

As `context hover-text`, it reaches everything inside its container, so a list's entry template
says it once and every cell answers with the name of its own column, unless a field says its own. That is the pairing worth knowing: a table takes the label out
of each cell because the heading names the column, and far down a long table the heading has
scrolled away - so the cell shows a value and nothing else. Asked with `hover-text=true`, it can
say which column it is in without showing the name on every row.

The same is true of a hidden label anywhere: `hide-labels` takes the naming off the screen, and
this is where the naming can go.

Like any parameter it can be a formula, worked out for each entry, so a column can say something of
the row it is in. A `<#key>` in it is drawn as a chip (see "Chips in text"), from the field's own
`vocabulary`:

```overseer
enum stage (vocabulary="/project/Stages", hover-text=$("At the <#" + ../stage + "> stage")) = "filed"
```

A chip says its entry's `title`, where it has one, in place of what its field says, so a column of
tags can explain itself as a whole and each tag in it on its own. A field whose text names the very
chip the mouse is on - the stage above - is talking about it already, and says both: its own text,
and the chip's title under it.

A button says it the same way, and answers `context hover-text` as a field does. `true` says its
label; a button drawn as an icon alone says its name, or the icon's where it has none:

```overseer
button drop (icon="trash-2", hover-text="Remove this record") { ... }
```

A div and a chart say only their own `hover-text`, never the context's: over any part of a div
that says nothing of its own, the div's text is what is shown, so a card a person presses can say
what pressing it does.

#### Markdown Text Formatting:
```overseer
text MarkdownContent (markdown=true) = "# Heading
**Bold text** and *italic text*

- Bullet points
- `inline code`
- [Links](https://example.com)

```code block```

> Blockquotes"

text PlainContent = "This is plain text without markdown formatting"
```

A fenced block - between lines of three backticks - is drawn as a box of code, coloured as the
language named after the opening fence (```` ```rust ````, ```` ```python ````), or as the one it
looks most like when none is named. ```` ```text ```` keeps it plain, as does a language the page
does not know. A copy button in the box's corner, shown on hover, puts what the box holds on the
clipboard; neither it nor a double-click on it opens the text for editing.

Markdown is the only markup a text field has. HTML written in one is shown as the text it is, never
drawn - a field may hold what an agent quoted from a page, and the page holds the server's token. A
link or an image goes only to an `http`, `https` or `mailto` address or to a path on the document's
own server; one to anything else is drawn as its words. A link in markdown is always its words; a link to be
drawn as its page's picture and title is a string saying `view="preview"` (see "A form that fills
an entry").

An image whose path has no scheme and no leading `/`, `![plate](images/plate.jpg)`, is one beside
the document, found and refused exactly as an `image` node's is (see "Images"). An image from an
`http` or `https` address is drawn as it is, and is not told which page asked for it. One whose path ends in a sound's extension is a player
for that sound (see "Sounds"), and one from an `http` or `https` address is a link to it.

##### Inline Color Syntax (Markdown Extension)
You can apply color to an inline span of markdown text without assigning a `font-color` parameter to the whole `text` node using the custom angle bracket form:

```
<color=#FF0000 | This text is red>
<color=blue | Named color>
<color=rgb(30,144,255) | RGB value>
```

Rules:
- Pattern: `<color=COLOR | TEXT>`
- Supported COLOR formats: `#RGB`, `#RRGGBB`, named CSS colors (e.g., `red`, `steelblue`), `rgb(...)`, `rgba(...)`, `hsl(...)`, `hsla(...)`.
- The `TEXT` portion is still parsed as markdown after color preprocessing, so you can nest formatting:

```
text Colored (markdown=true) = "Normal <color=#E91E63 | **bold pink** and *italic* inside> outside"
```

Output will render `<span style="color:#E91E63">` wrapping the inner markdown result.
- Unsupported or unsafe color values cause the tag to be stripped, leaving just `TEXT`.
- `TEXT` can hold icons, `<color=red | <icon=clock> late>` (see "Icons in text").
- Does not override or conflict with a node-level `font-color` parameter; spans simply apply inline style precedence.

Security & Sanitization:
- Only whitelisted patterns are allowed; anything else is dropped to prevent script injection via `javascript:` URIs.

Use node-level `font-color` for broad styling, and inline color syntax for emphasis or multi-colored text segments.

##### Moving letters

The same mark takes a `motion`, alone or beside a `color`, in either order. Each letter of the run
moves a little behind the one before it, for as long as the text is shown:

```overseer
text title (markdown=true) = "<motion=wave | Welcome back>, <color=#E91E63 motion=rainbow | **champion**>"
```

- `wave` - the letters rise and fall one after another.
- `jitter` - the letters tremble slightly.
- `pulse` - the letters fade and return one after another, as a node's `pulse` does.
- `rainbow` - the letters run through the colours one after another.

Only motions that go on are taken here: those a node plays once (`pop`, `shake`, `fade`, `burst`)
play as a value changes to them, and a run of text has no such moment of its own. A motion the
mark does not know moves nothing, and keeps the run's colour if it has one. Where the theme says
`motion = none`, or the system asks for less motion, the letters stand still, in the run's own
colour. Where only text can go, the mark is its text, as a colour's is.

---

## Complete Example

A list of tasks with a vocabulary of stages, a form that adds one, totals worked out from the
list, and buttons that change an entry or take it away:

```overseer
div (hidden=true) {
    div Stage (layout="horizontal") {
        string tag = ""
        string name = ""
        string color = "#6b7280"
    }
    div Task (layout="horizontal") {
        context hide-labels = true
        string handle (hidden=true) = ""
        string title (label="Task") = ""
        enum stage (label="Stage", vocabulary="/dashboard/Stages", width=12%) = "open"
        int points (label="Points", width=10%) = 1
        date due (label="Due", width=14%) = ""
        int days_left (label="Days left", width=10%) = $(due == "" ? 0 : 0 - days_since(due))

        button done (icon="check", hidden=$(stage == "done")) {
            on click {
                set (path="../stage") = "done"
            }
        }
        button drop (icon="cross") {
            on click {
                remove (list="/dashboard/Tasks", key-value=$(../handle))
            }
        }
    }
}

tab dashboard (label="Tasks", mutable=true) {
    list Stages (entry=<Stage>, key="tag", hidden=true) {
        - {
            - tag = "open"
            - name = "Open"
            - color = "#2563eb"
        }
        - {
            - tag = "done"
            - name = "Done"
            - color = "#10b981"
        }
    }

    div (layout="horizontal") {
        int open (label="Open", mutable=false) = $(Tasks.filter(|x| x/stage != "done").count())
        int points_left (label="Points left", mutable=false) = $(Tasks.filter(|x| x/stage != "done").sum(|x| x/points))
    }

    div NewTask (layout="horizontal") {
        textbox title (placeholder="a new task") = ""
        textbox points (placeholder="points", width=10%) = ""
        textbox handle (hidden=true) = $(fresh_key(/dashboard/Tasks))
        button add (label="Add") {
            on click {
                if (cond=$(../title == "")) {
                    refuse = "say what the task is"
                }
                append (list="/dashboard/Tasks", from="..")
            }
        }
    }

    list Tasks (entry=<Task>, key="handle", view="table", header=true,
               sort-by=$(|x| x/stage == "done" ? 1 : 0)) {
        - {
            - handle = "k7m2"
            - title = "Write the guide"
            - points = 3
            - due = "2026-10-25"
        }
        - {
            - handle = "p4t9"
            - title = "Read the specification"
            - stage = "done"
        }
    }
}
```

---

## File Organization

### Single File

A document is one `.os` file, and everything it needs can be in it. Two ways reach beyond it: a
template from another file (see "A template from another file"), which is how documents share a
structure - the templates that ship with Overseer are in its `library` folder - and a mount, which
is how they share data.

### Mounting another document

A `mount` pulls a node from another file in under a name of your own, and from then on it is
addressed like anything else. A catalogue shared between documents that each keep their own
history is what this is for.

```overseer
mount FOODS (source="foods.os/food_catalog/Catalog", lazy=false, mutable=false, hidden=true) { }

// and then, anywhere below:
string name = $(FOODS.filter(|f| f/handle == ../food).map(|f| f/name).first())
```

| parameter | |
| --- | --- |
| `source` | the file, then the path to the node inside it |
| `lazy` | resolve it when something asks rather than on open; a mount is lazy unless it says `lazy=false` |
| `mutable` | `true` lets writes through the mount, to the mounted file |
| `hidden` | mount it without drawing it, which is usual for a catalogue |

`source` is relative to the document that declares the mount, not to the working directory. A
`source` that names no `.os` file is a path inside the document itself.
Its path is followed as an address is, through unnamed divs and tabs, so a file can wrap what it
holds in a tab for its own page and still be mounted by the same `source`.
A mount an instance writes over a node of the same name in its template takes that node's place
(see "How an instance is matched onto its template"), so a template can give an empty default for
a mount its documents may write.

What a mount holds is addressed under the mount's name and then the node `source` names:
`FOODS/Catalog/[apple]/kcal`. A write that lands there - a press, a field edited in the page, an
append over the API - is written to the mounted file, at that node, and the host's own text is
left as it was. Only a mount with `mutable=true` lets it through; on any other the write is
refused, and neither file changes. A new entry of a mounted list is made from the mounted file's
template. Undo in the host takes the write back, unless the mounted file has been written to since,
in which case that file is left as it is.

What a mount brings in is worked out in the file it comes from. A formula there reads that file:
its absolute paths start from the file's own top, a name looked for above the mounted node is
looked for in the file, and the file's own mounts are its own, their `source` relative to it. A
plot's `source` and its lambdas are read the same way, and so is a field's `vocabulary`. A
vocabulary list of the file outside the part the mount brought in still names its chips and is
offered by the picker, read from the file; its entries are not in the host, so pressing such a
chip goes nowhere. So
a weight document can mount the food tracker's history and read a day's calories, which are a sum
over its meals, each looked up in the catalogue the tracker mounts:

```overseer
mount FOOD (source="tracker_v2.os/tracker_v2/History", lazy=false, mutable=false, hidden=true) { }
float calories = $(FOOD/History.find(../date)/totals/calories)
```

Only the contexts come from the host: a mounted document sees those of the place it is mounted at.
Nothing of the host is read from inside a mount but them. An entry a window of the mounted file
leaves out is worked out there once the host reads it, as an entry of the host's own would be. A
mounted calendar's day nobody wrote reads as the template in its own file, and a mounted view's
`of=` names a calendar of that file, so `FOOD/Days.at(date)` reads every day as the file does. Two
files that mount each other open, the mount that comes round refused.

Every mount holds a copy of its own, and all of them count toward the nodes one document may hold
(see "Templates and Inheritance"). A mount there is no room for says so and holds nothing.

A template can declare a mount, and its `source` is then read from each document made from the
template, not from the template's file. A template that cannot know the file leaves it to the
instance, which gives it as any parameter. The shipped project template keeps a tab that draws
`mount definition (source="definition.os/definition", mutable=false)`, lazy so that a tracker
without a definition asks for no file, and shown only once the mount holds something. A tracker
`p.os` says where its own definition is, `p.project.os` beside it, and has it brought in on open:

```overseer
<projects/project_template.os/project> project {
    - definition (source="p.project.os/definition", lazy=false)
}
```

The definition is made from `<projects/project_definition.os/definition>`: what the project is,
its repositories and places, the systems it runs on, its tools and its settings. Read through the
tracker it is `project/definition/definition/description`. Mounted read-only, it is written only
by its own name, by whoever may edit that file; whoever may not read it finds the mount missing.
Each of `Repos` may say where it is cloned from: `url`, the address `git clone` takes, and
`branch`, empty for the default. Whoever the definition is shared with reads them, so an address
holds no credentials and nothing of anyone's machine.
`Tools` lists the files a project's sessions run, keyed by `file`, each with its `sha256` and the
`systems` it is for (every one, when none are picked); the files themselves are kept beside the
definition in `tools/p.project/`, read and written over the server's `/v1/file` (see
[API.md](API.md)). A tool marked `setup` is the script that installs what the project's sessions
need on the systems it is for, at most one for each system; a definition without one asks for no
setup.
`Uses` names the projects this one builds on, keyed by `name`, each a tracker beside this one,
with an `about` saying what is particular to this project. `summary` is what a project is to the
projects that use it - what it offers, where its documents are, what to file into it - and is
what AgentLoop gives their sessions, beside their own `description`.

A lazy mount brings in what it names once something asks for it; `load_mount` brings it in from a
press and `unload_mount` lets it go again (see "Actions and Events").

---

## Comments

A document is meant to be read without them: names, labels and structure say what it holds. A
comment is for what they cannot say - why something is the way it is. Comments are kept where they
are when the document is saved.

```overseer
// Single line comment

/*
Multi-line comment
Can span multiple lines
*/

div Tasks {
    string Header = "Task"  // Inline comment
    
    /*
    This is a template for tasks
    Used by the list below
    */
    div (hidden=true) {
        // template content
    }
}
```

---

## Spellings read for a while

When two spellings said the same thing, one was kept. The other is still read for a while, so that
a document written with it goes on working, and the node that writes it shows a problem naming the
spelling to write - on the button or field, for one written in an action. It will stop being read.

| written | write instead |
| --- | --- |
| `key_precision=` or `keyPrecision=` on a list | `key-precision=` |
| `sort_by=` | `sort-by=` |
| `on_top=` | `on-top=` |
| `keyField=` and `keyValue=` on `set`, `ensure_in_list`, `set_in_list`, `remove` or `move` | `key-field=` and `key-value=` |
| `fromList=` and `fromPath=` on `set` | `from-list=` and `from-path=` |
| `from=` on `remove` | `list=` (`from=` stays on `move`, and on `append` and `prepend` as the list to copy from) |
| `path=` on `clear_list` | `list=` |
| the action `set_now (path)` | `set (path) = $(today())` |
| the action `set_now_ts (path, offset)` | `set (path) = $(now())`, or `$(date_add_hours(now(), seconds / 3600))` for an offset |
| `on toggle`, `on check`, `on uncheck` on a `checkbox` | `on change` on a `bool`, which runs when it is ticked or unticked, with an `if` on its value for one way only |
| `to=` on `append` or `prepend` | `list=` |
| the action `remove_from_list` | `remove` |
| `preload=true` on a mount | `lazy=false` |
| `position="prepend"` on `ensure_in_list` | `position="first"` |
| `horizontal-size=` | `width=` |
| `border=` | `border-style=`, `border-top=`, `border-bottom=`, `border-left=`, `border-right=` |
| `font-weight="bolder"` or `"lighter"` | `"bold"`, `"normal"` or a weight from `100` to `900` |
| the type `checkbox` | `bool` (the theme's `checkbox` kind, a look, stays) |
| `span=` on a calendar | `period=` (a table cell's `span="row"` stays) |
| `layout=` on a calendar | `view=` (`layout` as a direction stays) |
| `kind=` on a `string` or `textbox` | `view=` (a chart's `kind` stays) |
| `mode="elapsed"` or `"remaining"` on a `timestamp`, with a clock style in `format=` | `format="elapsed"` or `"remaining"`, with the clock style in `clock=` |
| `by="$(x/title)"` on `sort`, a formula in quotes | the field's name, `by="title"`, or a lambda, `by=$(\|x\| x/title)` |
| `- colour = ...` in a list entry or a backdrop layer, the colour of a chip or a layer | `- color = ...`, and `color` in the template the entry is made from; meanwhile a template that declares `color` draws an entry writing `colour` in the template's colour, and `me/colour` is still there beside `me/color` |

Only what the text writes is looked at: a formula that works out to an old value is not reported.

## Reserved Keywords

- **Layout**: `layout` (`vertical`, `horizontal`, `flow`, `inherit`, `opposite`), `spacing`, `margin`, `margin-top`, `margin-bottom`, `margin-left`, `margin-right`, `alignment`, `min-width`, `max-width`, `offset-x`, `offset-y`, `on-top`, `anchor`
- **Styling**: `background-color`, `font-size`, `font-weight`, `font-color`, `hide-labels`, `hover-text`, `width`, `height`, `overflow`, `overflow-x`, `overflow-y`, `shadow`, `motion`, `ease`, `value-padding`
- **Borders**: `border-style`, `border-top`, `border-bottom`, `border-left`, `border-right`, `border-radius`
- **Marks**: `type` (on a `mark`: `grip`, `separator`)
- **Content**: `label`, `markdown`, `hidden`, `mutable` (`true`, `false`, `guarded`), `placeholder`, `narrows`, `by` and `branch` (on a `textbox`), `limit` (on a `textbox` that picks), `foldable`, `folded`, `float` (on a `div`), `link` and `phantom-materialize` (on a `div`: `none`, `append-on-edit`, `prepend-on-edit`, `append-on-access`, `prepend-on-access`), `icon` (on a `button`, or an `int` drawn as icons), `freeze`, `fallback`, `default`, `hold` (how long a press is held for `on hold`), `tick` (how often `on tick` runs)
- **Values**: `precision`, `format` (`date`, `time`, `datetime`, `iso`, `elapsed`, `remaining`, on a `timestamp`), `clock` (`seconds`, `hh:mm:ss`, `mm:ss`, `long`, on an `elapsed` or `remaining` timestamp), `prefix`, `suffix`, `shown`, `view` (`progress`, on an `int` or `float`; `icons`, on an `int`; `select` and `segments`, on an `enum`; `color`, on a `string` or `textbox`; `secret`, on a `textbox`), `limit`, `color`
- **Actions**: `path`, `list`, `to`, `from`, `template`, `value`, `with`, `key-field`, `key-value`, `field`, `by`, `order`, `stable`, `at`, `position`, `mode`, `cond`, `in`, `as`, `name`, `into`, `from-list`, `from-path`
- **Calendars**: `of`, `from`, `to`, `period`, `at`, `view` (`agenda`, `year`), `events` (a list whose entries are drawn over the days), `start` and `end` (their date fields)
- **Charts**: `kind` (`line`, `pie`, `doughnut`, `bar`), `aspect-ratio`, `curve`, `smoothing`, `x-scale`, `hover`, `domain-x-min`, `domain-x-max`, `domain-y-min`, `domain-y-max`; on a `plot`: `source`, `x`, `y`, `amount`, `limit`, `suffix`, `label`, `color`
- **Lists**: `entry`, `key`, `key-precision`, `window`, `show-last`, `parts`, `sort-by`, `view` (`table`, `board`, `canvas`, `timeline`), `by`, `x` and `y` (a canvas's position fields), `w` and `h` (its size fields), `under` (the lists a canvas draws behind its cards), `lines` (the fields a canvas joins cards by; `line-color`, `line-style` and `line-arrow` on each of them), `start` and `end` (a timeline's date fields), `from`, `to`, `period` and `at` (the days a timeline shows), `tree`, `indent`, `header`, `sticky`, `movable`, `sortable` (`movable=false` on an entry: it stays where it is), `span` (`row`, on a node of a table's entry)
- **Grids**: `entry`, `columns`, `rows`, `header`
- **Arrays**: `entry`, `length`, `header`, `layout`
- **Mounts**: `source`, `lazy`, `mutable`, `hidden`
- **Enums**: `vocabulary`, `withhold`, `placeholder`, `shape`, `chip`, `clearable`
- **Tags**: `vocabulary`, `shape`, `chip` (on a `tags` or `enum` field, or a `textbox` that picks rather than takes typing)
- **Events**: `on click`, `on hold`, `on dblclick`, `on change`, `on load`, `on unload`, `on tick`
- **Nodes the engine reads by their type**: `on` (an event's block) and `plot` (a chart's series); a
  template of either name is taken for them
- **Types** (not to be a template's name): `tab`, `div`, `list`, `grid`, `array`, `calendar`, `string`, `textbox`, `text`, `tags`, `enum`, `int`, `float`, `date`, `timestamp`, `bool`, `button`, `chart`, `image`, `audio`, `mark`, `mount`, `context`
- **Contexts**: `context` (in a type's place), `base` (on a context, and `base=none` or `base=<node>` on an element of an override)

---

This specification covers the currently implemented features of the Overseer language parser and runtime engine.
