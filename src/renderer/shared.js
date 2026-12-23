import { Marked } from 'marked'
import { markedHighlight } from 'marked-highlight'
import { partOnDemand } from './parts.js'
import { invoke } from '@tauri-apps/api/core'

// Debug UI is disabled unless explicitly enabled via ?debug=1 (localStorage flag ignored)
const DEBUG_MODE = (() => {
    try {
        const qs = typeof window !== 'undefined' && window.location && typeof window.location.search === 'string' ? window.location.search : ''
        return !!(qs && qs.includes('debug=1'))
    } catch { return false }
})();

// The sentence a press the document refused gave - see `refuse` - or null for anything else that
// went wrong. The desktop app hands the error over as serde writes it, `{ Refused: "..." }`, and
// the browser's bridge puts the server's `refused` on the Error it throws.
function refusalIn(e) {
    if (!e || typeof e !== 'object') return null
    if (typeof e.Refused === 'string') return e.Refused
    if (typeof e.refused === 'string') return e.refused
    return null
}

// Whether a request went unanswered - the server away, or the session over - as the browser's bridge
// marks it. Asking in another way would fail the same, so a write that meets one is given back.
const wentUnanswered = (e) => !!e && typeof e === 'object' && (e.unreached === true || e.signedOut === true)

// What is said beside a value that was not written, for any reason but a refusal.
const notSaved = (e) => {
    const why = e && e.signedOut === true ? 'you are signed out' : failureIn(e)
    return why ? `Not saved: ${why}` : 'Not saved'
}

// What a press that failed for any other reason may say to whoever pressed: the backend's own
// sentence - `remove.list required`, from a server older than the document - without the name of
// its kind of error in front. The desktop app hands the error over as serde writes it,
// `{ ValidationError: "..." }`, and the browser's bridge as an Error with the server's sentence.
// A sentence that names a file, an address on the web or something like a token is not for the
// page, and nothing is said of the error but that there was one.
const ERROR_KINDS = /^(?:Parse|IO|Serialization|Formula|Validation) error: /
const NOT_FOR_THE_PAGE = /:\/\/|[A-Za-z]:[\\/]|(?:^|\s)\/(?:home|Users|root|tmp|var|etc|srv|mnt|data)\/|\.os\b|token|key=|bearer/i
function failureIn(e) {
    let said = null
    if (typeof e === 'string') said = e
    else if (e instanceof Error) said = e.message
    else if (e && typeof e === 'object') {
        const values = Object.values(e).filter((v) => typeof v === 'string')
        if (values.length === 1) said = values[0]
    }
    said = typeof said === 'string' ? said.replace(ERROR_KINDS, '').trim() : ''
    if (!said || said.length > 240 || NOT_FOR_THE_PAGE.test(said)) return ''
    return said
}

/**
 * Markdown, and never markup of its own.
 *
 * marked passes raw HTML through as it stands, and a text field is written by whoever can write the
 * document - a project item's comments by agents among them, quoting code and pages as they go. An
 * `<img src=x onerror=...>` in one would run in the page, which holds the server's token. So raw
 * HTML is shown as the text it is, but for the span the colour syntax becomes, and a link or an
 * image goes only somewhere a page may send someone: the web, mail, or this document's own server.
 */
// A float as a number. JSON has no infinity or NaN, so the server sends those as the words a
// document writes them with.
const FLOAT_WORDS = { inf: Infinity, '-inf': -Infinity, nan: NaN }
const floatOf = (f) => (typeof f === 'string' && f in FLOAT_WORDS) ? FLOAT_WORDS[f] : Number(f)

const escapeHtml = (s) => String(s ?? '')
    .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
const COLOR_VALUE = '(#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6}|[a-zA-Z]+|rgba?\\([0-9.,\\s+%-]*\\)|hsla?\\([0-9.,\\s+%-]*\\))'
const INLINE_COLOR = new RegExp(`^<span class="md-inline-color" style="color:${COLOR_VALUE}">$|^</span>$`)
/// `<icon=name>` inside any text the page draws. The name is checked when it is drawn.
const ICON_IN_TEXT = /<icon=([^<>]*)>/g
/// `<#key>` inside any text the page draws: a chip for the entry the nearest vocabulary knows by
/// that key. In markdown it reaches the HTML escaped, as any `<` that opens no tag does. Each of
/// `CHIP_MARKS` reads its own lists - `<@ap31>` a person, say, beside `<#parser>` an item - the ones
/// a vocabulary names with that mark in front of their paths; a path with none answers `#`. They
/// are the marks markdown leaves as text: `<!x>` and `<?x>` it takes for HTML, `<&x>` it escapes
/// twice.
export const CHIP_MARKS = '#@$:%~^+'
const CHIP_IN_TEXT = /<([#@$:%~^+])([^<>\s]+)>/g
const CHIP_IN_HTML = /&lt;([#@$:%~^+])([^<>&\s]+)&gt;/g
/// Whether a text may hold a chip at all, before it is looked through for one.
const MAY_HOLD_A_CHIP = /<[#@$:%~^+][^<>\s]/

/// The lists a vocabulary's text names for one mark, without the mark, as a vocabulary of `#`
/// always wrote them: `"/p/Items, @/p/People"` names `/p/Items` for `#` and `/p/People` for `@`.
/// Empty when it names none for it.
export const listsMarked = (text, mark = '#') => String(text ?? '')
    .split(',').map(s => s.trim()).filter(Boolean)
    .map(path => CHIP_MARKS.includes(path[0]) ? [path[0], path.slice(1).trim()] : ['#', path])
    .filter(([m, path]) => m === mark && path)
    .map(([, path]) => path)
    .join(', ')
/// How many chips a picker offers before it opens with a box to find one in.
const PICKER_FINDS_FROM = 12
/// How many chips a picker with a find box draws at once: the rest are found by typing. Every
/// icon's name, a vocabulary of thousands, would freeze the page drawn whole.
const PICKER_SHOWS = 100

/// Raises a drop-down already on the page into the browser's top layer, where nothing on the
/// page is drawn over it. A z-index counts only within the nearest stacking context, and any
/// ancestor can make one - a row isolated by its moving backdrop, an opacity, a transform - which
/// would hold the drop-down under whatever is drawn after that ancestor. It stays where it is in
/// the document, so it inherits the theme around it all the same. Answers whether it was raised:
/// a browser without popovers leaves it where it is.
function raiseToTopLayer(popup) {
    if (typeof popup.showPopover !== 'function') return false
    popup.setAttribute('popover', 'manual')
    try {
        popup.showPopover()
        return true
    } catch (_) {
        popup.removeAttribute('popover')
        return false
    }
}
/// The smallest a canvas card that says its own size is resized to, either way, in pixels.
const CANVAS_MIN_SIZE = 40
/// The opening of an inline span mark of markdown, `<color=red | ...>` or `<motion=wave | ...>`.
const SPAN_MARK_IN_TEXT = /<(?:color|motion)=/
/// The ways a button can answer hover, the theme's `button/hover`; each is a class in the stylesheet.
// A grid's column by its letters, from 0: A..Z, AA.. - as the engine's `cell_name` names them.
const gridColumnLetters = (column) => {
    let letters = ''
    for (let n = column + 1; n > 0; n = Math.floor((n - 1) / 26)) {
        letters = String.fromCharCode(65 + ((n - 1) % 26)) + letters
    }
    return letters
}

// The column and the row, from 0, a cell's name such as `C5` stands for, or null.
const gridCellPlace = (name) => {
    const m = /^([A-Z]+)([1-9][0-9]*)$/.exec(String(name || ''))
    if (!m) return null
    let column = 0
    for (const c of m[1]) column = column * 26 + (c.charCodeAt(0) - 64)
    return { column: column - 1, row: Number(m[2]) - 1 }
}

// The place of a child of a grid or an array by its name, or null: an array is one row of a
// grid, its elements named by the column letters alone, `A`, `B`, ...
const gridPlaceIn = (type, name) => {
    if (type !== 'array') return gridCellPlace(name)
    const m = /^[A-Z]+$/.exec(String(name || ''))
    if (!m) return null
    let column = 0
    for (const c of m[0]) column = column * 26 + (c.charCodeAt(0) - 64)
    return { column: column - 1, row: 0 }
}

// A calendar's day by its name, `2026-11-04`, as midnight UTC in milliseconds, or null. Days are
// counted in UTC so that no time zone or change of clocks moves one into the next.
const DAY_MS = 86400000
const calendarDay = (name) => {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(name || ''))
    if (!m) return null
    const ms = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]))
    return Number.isNaN(ms) ? null : ms
}
// Monday is 0, as ISO counts; a calendar's week starts on its `week_start`, counted the same way.
const calendarWeekday = (ms) => (new Date(ms).getUTCDay() + 6) % 7
/// Lanes for bars across days, `{ a, b }` the first and last day each covers: each goes in the
/// first lane free from its start on, earlier starts first and the longer of two that start
/// together, then the order given. Returns each bar's lane, in the order given, and how many
/// lanes there are - as a timeline packs its bars and a calendar the bars of each week.
const packLanes = (bars) => {
    const order = bars.map((bar, i) => ({ ...bar, i }))
    order.sort((x, y) => x.a - y.a || (y.b - y.a) - (x.b - x.a) || x.i - y.i)
    const ends = []
    const lanes = new Array(bars.length)
    for (const bar of order) {
        let lane = ends.findIndex((end) => end < bar.a)
        if (lane < 0) { lane = ends.length; ends.push(bar.b) } else ends[lane] = bar.b
        lanes[bar.i] = lane
    }
    return { lanes, count: ends.length }
}
const WEEKDAY_NAMES = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
const WEEK_DAYS = WEEKDAY_NAMES.map(name => name.toLowerCase())
/// The first day of the week in this browser's locale, as `week_start` names it, Monday where the
/// browser cannot say. Reported to the server, which a `week_start` of "system" stands for.
export const localeWeekStart = () => {
    try {
        const locale = new Intl.Locale((typeof navigator !== 'undefined' && navigator.language) || 'en')
        const info = typeof locale.getWeekInfo === 'function' ? locale.getWeekInfo() : locale.weekInfo
        return WEEK_DAYS[((info && info.firstDay) || 1) - 1] || WEEK_DAYS[0]
    } catch (_) {
        return WEEK_DAYS[0]
    }
}
const MONTH_NAMES = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August',
    'September', 'October', 'November', 'December']
const CALENDAR_LAYOUTS = ['day', 'week', 'month', 'year', 'agenda']

const BUTTON_HOVERS = ['background', 'border', 'glow', 'lift', 'grow', 'none']

// How a backdrop layer can move on its own, and the seconds one round takes where `period` says none.
const BACKDROP_MOTIONS = { turn: 60, drift: 20, breathe: 8, appear: 4, sparkle: 6 }
/// A `sparkle` layer: how many copies it draws where `count` says none, and the most it draws, so
/// that a large number cannot fill the page with elements; and the most icons a `*` brings in.
const SPARKLE_COUNT = 12
const SPARKLE_MOST = 200
const SPARKLE_SOURCES = 32

/**
 * Where the middle of a backdrop's icon is, as a `transform-origin` of its layer's box, so that an
 * icon that turns turns on itself rather than about the middle of the box. `position` is the
 * layer's, as CSS places a background, and `size` how high the icon is: a library icon is square,
 * so it is as wide, and a share of the box's height is one of the holder's (`cqh`); `width`, where
 * the layer stretches it, is how wide instead, a share of the box's width (`cqw`). Null for a
 * place it cannot read, which then turns about the middle.
 */
export function iconTurnOrigin(position, size, width = null) {
    const high = /%$/.test(size) ? `${parseFloat(size)}cqh` : size
    const wide = width === null ? high : /%$/.test(width) ? `${parseFloat(width)}cqw` : width
    const tokens = String(position || 'center').match(/calc\([^)]*\)|\S+/g) || []
    const isEdge = (t) => ['left', 'right', 'top', 'bottom', 'center'].includes(t)
    // Each axis as an edge it is measured from and how far: the forms CSS takes, of one to four
    // values.
    const axes = { x: null, y: null }
    const axisOf = (edge) => (edge === 'left' || edge === 'right') ? 'x' : (edge === 'top' || edge === 'bottom') ? 'y' : null
    const place = (axis, edge, offset) => {
        if (!axis || axes[axis]) return false
        axes[axis] = { edge, offset }
        return true
    }
    if (tokens.length === 0 || tokens.length > 4) return null
    if (tokens.every((t) => !isEdge(t)) && tokens.length <= 2) {
        place('x', 'start', tokens[0])
        place('y', 'start', tokens[1] ?? '50%')
    } else if (tokens.length <= 2) {
        // Keywords or a length after a horizontal one, in either order: `top left`, `left 20%`.
        const [a, b] = tokens
        if (isEdge(a) && (b === undefined || isEdge(b))) {
            const second = b ?? 'center'
            const aAxis = axisOf(a) || (axisOf(second) === 'x' ? 'y' : 'x')
            const bAxis = aAxis === 'x' ? 'y' : 'x'
            if (axisOf(second) && axisOf(second) !== bAxis) return null
            place(aAxis, a, '0%')
            place(bAxis, second, '0%')
        } else if (isEdge(a) && axisOf(a) !== 'y') {
            place('x', a, '0%')
            place('y', 'start', b)
        } else if (!isEdge(a) && isEdge(b) && axisOf(b) !== 'x') {
            place('x', 'start', a)
            place('y', b, '0%')
        } else return null
    } else {
        // Each keyword, followed by its offset where one is given: `left 14px top 6px`.
        for (let i = 0; i < tokens.length; i++) {
            const edge = tokens[i]
            if (!isEdge(edge)) return null
            const offset = tokens[i + 1] !== undefined && !isEdge(tokens[i + 1]) ? tokens[++i] : '0%'
            const axis = axisOf(edge) || (axes.x ? 'y' : 'x')
            if (!place(axis, edge, offset)) return null
        }
    }
    const origin = ({ edge, offset }, side) => {
        if (edge === 'center') return '50%'
        const fromEnd = edge === 'right' || edge === 'bottom'
        // A share in a background's place is one of the room the icon leaves, not of the box.
        const along = offset.replace(/^calc/, '').replace(/(-?\d+(?:\.\d+)?)%/g, (_, n) => `((100% - ${side}) * ${parseFloat(n) / 100})`)
        return fromEnd ? `calc(100% - ${along} - ${side} / 2)` : `calc(${along} + ${side} / 2)`
    }
    return `${origin(axes.x || { edge: 'center' }, wide)} ${origin(axes.y || { edge: 'center' }, high)}`
}
/// Where an `anchor=` puts a node lifted with `on-top=true`, in the words a backdrop icon's
/// `position` takes, in either order: `top`/`bottom` for the vertical, `left`/`right` for the
/// horizontal, `center` for either. An axis the anchor does not name is centred once it names
/// anything, as CSS reads `top` alone as `top center`; an anchor that says nothing is the top left.
export function anchorSides(anchor) {
    const words = String(anchor ?? '').trim().toLowerCase().split(/\s+/).filter(Boolean)
    if (words.length === 0) return { x: 'left', y: 'top' }
    let x = null
    let y = null
    for (const word of words) {
        if (word === 'left' || word === 'right') x = word
        else if (word === 'top' || word === 'bottom') y = word
    }
    return { x: x || 'center', y: y || 'center' }
}
/// The motions a node's `motion=` can name, each a class in the stylesheet: those played once, as
/// the value changes to them, and `pulse`, which runs for as long as the value says it.
const MOTIONS_ONCE = ['pop', 'shake', 'fade', 'burst']
const MOTIONS_LOOPING = ['pulse']
/// What a node's `ease=` eases: its colours, shadow and opacity. Size would move the layout of the
/// whole page at every frame.
const EASED_PROPERTIES = ['backgroundColor', 'color', 'borderTopColor', 'borderRightColor',
    'borderBottomColor', 'borderLeftColor', 'boxShadow', 'opacity']

/// An `ease=` value as milliseconds: `"900ms"`, `"0.9s"`, or a bare number of seconds, as every
/// duration is; 0 for none.
function easeDuration(value) {
    return Math.round(millisecondsSaid(value) ?? 0)
}

/// The eased properties of an element as it is drawn now.
function easedValues(element) {
    const style = getComputedStyle(element)
    const values = {}
    for (const property of EASED_PROPERTIES) values[property] = style[property]
    return values
}
/// How the theme's `hold/style` draws a hold under way: each is a class in the stylesheet.
const HOLD_STYLES = ['fill', 'ring']
// The dots a hold under way sends out with `hold/particles = dots`, in a stream that goes round.
const HOLD_DOTS = 12
/// The dots a `burst` throws.
const BURST_DOTS = 8
/// The ways a button can be drawn, the theme's `button/style`; `solid` is the stylesheet's own.
const BUTTON_STYLES = ['outline', 'plain']
/// The kinds of element a theme says something about, and those of them that hold others - a
/// table's `button` keys are how the buttons in a table look.
const THEME_KINDS = ['button', 'checkbox', 'chip', 'tab', 'table', 'field', 'chart', 'separator', 'tree', 'audio', 'markdown']
const KINDS_HOLDING = { table: '.overseer-list.view-table', tab: '.tab-bar' }

/// A theme key said in words, as the CSS values the stylesheet reads: each is written beside the
/// key as `--ov-<key>--<part>`, and a word that means today's look writes `initial`, which leaves
/// the stylesheet to its own fallback - and undoes what a theme further out said.
const unsaid = (...parts) => Object.fromEntries(parts.map((p) => [p, 'initial']))
const THEME_WORDS = {
    numerals: (v) => ({ css: v === 'tabular' ? 'tabular-nums' : 'normal' }),
    case: (v) => ({ css: v === 'upper' ? 'uppercase' : 'none' }),
    tracking: (v) => ({ css: /^-?[\d.]+$/.test(v) ? `${v}em` : v }),
    // A rule under a table's rows draws them as lines of the table rather than as cards.
    rule: (v) => ({
        css: v === 'none' ? '0px' : v,
        border: 'none', radius: '0px', shadow: 'none', gap: '0px', side: '0px',
    }),
    // Said, it is the space after a cell's content, and none comes before it.
    'cell-padding': () => ({ start: '0px' }),
    // `compact` draws a player as its button and its time, without the bar between them.
    style: (v) => v === 'compact' ? { track: 'none' } : unsaid('track'),
    // `transcription` shows the box on a sound in a text that asks for it to be transcribed.
    request: (v) => v === 'transcription' ? { box: 'inline-flex' } : unsaid('box'),
    'value-frame': (v) => v === 'none' ? { pad: '0px', hover: 'transparent' } : unsaid('pad', 'hover'),
    frame: (v) => v === 'none' ? { border: 'none', pad: '0px' } : unsaid('border', 'pad'),
    pointed: (v) => v === 'tint'
        ? { tint: 'linear-gradient(var(--hover-tint), var(--hover-tint))' } : unsaid('tint'),
    detail: (v) => {
        if (v === 'bar') return {
            border: 'none', side: '3px solid var(--ov-accent)', shadow: 'none', radius: '0px',
            fill: 'linear-gradient(var(--ov-surface), var(--ov-surface))',
        }
        if (v === 'plain') return { border: 'none', side: 'none', shadow: 'none', radius: '0px', fill: 'none' }
        return unsaid('border', 'side', 'shadow', 'radius', 'fill')
    },
    remove: (v) => v === 'pointed' ? { rest: 'none', pointed: 'inline-block' }
        : v === 'never' ? { rest: 'none', pointed: 'none' } : unsaid('rest', 'pointed'),
    add: (v) => v === 'pointed' ? { rest: 'hidden', pointed: 'visible' }
        : v === 'never' ? { rest: 'hidden', pointed: 'hidden' } : unsaid('rest', 'pointed'),
}

/// A length of time a parameter says, in milliseconds: a number is seconds, and a string may say
/// its unit - `"2s"`, `"600ms"`. Null when it says none.
export const millisecondsSaid = (said) => {
    if (typeof said === 'number' && Number.isFinite(said) && said >= 0) return said * 1000
    const m = typeof said === 'string' ? said.trim().match(/^(\d+(?:\.\d+)?)\s*(ms|s)?$/i) : null
    if (m) return Number(m[1]) * ((m[2] || 's').toLowerCase() === 'ms' ? 1 : 1000)
    return null
}

const DRAWN_ALONE = new Set(['string', 'textbox', 'text', 'tags', 'enum', 'int', 'float', 'date',
    'timestamp', 'bool', 'checkbox', 'image', 'audio', 'button', 'mark'])

/// What kind of node this is, in lower case. An instance's type is its template's name; when the
/// template is a field, a button or a mark, the instance is one too, and `_original_type` says
/// which. An instance of a div or of anything else that holds nodes keeps its template's name.
export const kindOf = (node) => {
    const declared = plainOf(node?.parameters?._original_type)
    const kind = typeof declared === 'string' ? declared.toLowerCase() : ''
    return DRAWN_ALONE.has(kind) ? kind : String(node?.node_type || node?.type || '').toLowerCase()
}

/// Whether a node is only layout: a div with no name of its own, or a name that is only its type
/// said twice. No path names it, so what it holds belongs to its parent's level - the engine's
/// `addressing::is_wrapper`.
export const isWrapperNode = (node) => !!(node && node.is_hierarchy_transparent === true
    && (!node.name
        || String(node.name).toLowerCase()
           === String(node.node_type || node.type || '').toLowerCase()))

/// An answer of the server's with every node in it whole, filled in where it came thinned: an
/// entry made from a template, after one of the same type, is sent with only what differs from
/// that one, and says so (`thin`); a child at the same place under it, of the same name and type
/// as the other's child there, is sent against that child, without saying so. A parameter sent
/// `null` is one the node has not; `is_hierarchy_transparent` is sent only when it differs. See
/// `Against` in src-tauri/src/types.rs, which decides the same. Changed in place, and given back.
///
/// Every answer goes through here as it comes - `OverseerApp.ask` and `DocumentPane.ask` - so
/// nothing that reads a node ever sees one thinned. An answer with nothing thinned is unchanged.
export const fillThinned = (answer) => {
    fillWithin(answer)
    return answer
}

const fillWithin = (value) => {
    if (!value || typeof value !== 'object') return
    if (Array.isArray(value)) {
        for (const item of value) fillWithin(item)
        return
    }
    for (const key in value) {
        // A node's parameters hold values, never nodes.
        if (key === 'parameters') continue
        const inside = value[key]
        if (key === 'children' && Array.isArray(inside)) fillChildren(inside, null)
        else fillWithin(inside)
    }
}

const fillChildren = (children, against) => {
    for (let at = 0; at < children.length; at += 1) {
        const child = children[at]
        if (!child || typeof child !== 'object') continue
        const other = against && against[at]
        if (child.thin === true && at > 0) fillNode(child, children[at - 1])
        else if (other && other.name === child.name && other.node_type === child.node_type) fillNode(child, other)
        else fillWithin(child)
    }
}

// A value an entry takes from the one before it is its own copy: the page changes some values in
// place, and one object held by every entry would change them all.
const copyOf = (v) => (v && typeof v === 'object' ? structuredClone(v) : v)

const fillNode = (node, other) => {
    const own = node.parameters || {}
    const parameters = {}
    for (const key in other.parameters || {}) {
        if (!(key in own)) parameters[key] = copyOf(other.parameters[key])
        else if (own[key] !== null) parameters[key] = own[key]
    }
    for (const key in own) {
        if (own[key] !== null && !(key in parameters)) parameters[key] = own[key]
    }
    node.parameters = parameters
    if (!('is_hierarchy_transparent' in node)) {
        if (other.is_hierarchy_transparent === true) node.is_hierarchy_transparent = true
    } else if (node.is_hierarchy_transparent !== true) {
        delete node.is_hierarchy_transparent
    }
    delete node.thin
    if (Array.isArray(node.children)) fillChildren(node.children, Array.isArray(other.children) ? other.children : null)
}

/// A value as the server sends it, made plain: a string, number or boolean as it is - the page is
/// sent those bare, the node's type saying which - and one still in its tag, `{String: "milk"}`,
/// `{Integer: 2}`, taken out of it, as the page builds values itself and as tests write them.
/// Undefined for anything else: Null, a date, a formula, a colour.
export const plainOf = (v) => {
    if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') return v
    if (!v || typeof v !== 'object') return undefined
    return v.String ?? v.Integer ?? v.Float ?? v.Boolean
}

/// Whether a value is Null: `{Null: null}` as the server sends it to the page, or a bare null.
export const isNullValue = (v) => v === null || (typeof v === 'object' && v !== undefined && Object.prototype.hasOwnProperty.call(v, 'Null'))

/// Text with its icons taken out, for places that can only hold text: a title attribute, the
/// window's title, a search over names. A chip says its key.
export const textWithoutIcons = (s) => {
    let t = String(s ?? '')
    if (MAY_HOLD_A_CHIP.test(t)) t = t.replace(CHIP_IN_TEXT, '$2')
    if (t.indexOf('<icon=') === -1) return t
    return t.replace(ICON_IN_TEXT, ' ').replace(/\s+/g, ' ').trim()
}

/// How far a chip's ragged edges (`bubbles`, `steps`) are shifted, in pixels: drawn from its tag,
/// so two chips of the same width are not drawn alike, and one chip is drawn the same every time.
export function chipPhase(tag) {
    let hash = 0
    for (const ch of String(tag)) hash = (hash * 31 + ch.codePointAt(0)) >>> 0
    return hash % 23
}

/// The shapes a chip can be drawn in, each a class in the stylesheet: a field's `shape` puts
/// `chip-<shape>` on its row of chips, and a vocabulary entry's own `shape` puts
/// `chip-shape-<shape>` on its chip. The server keeps the same list for a person's chip.
export const CHIP_SHAPES = ['pill', 'box', 'slant', 'round', 'tag', 'notch', 'hex', 'ticket', 'bubbles', 'steps', 'chainsaw', 'wave']

/// How the library names an icon: lower-case words joined by dashes.
const LIBRARY_ICON = /^[a-z0-9]+(-[a-z0-9]+)*$/

/// What the inside of `<icon=...>` says: a library icon's name, or a path to an SVG beside the
/// document - one with a `/` in it, or ending in `.svg` - and, after it, an optional
/// `color=<colour>` to draw it in. A name the library cannot have, or a colour the page does not
/// accept, comes back as nothing, which draws an empty slot.
const iconParts = (raw) => {
    const m = /^\s*(\S+)(?:\s+color=(.+?))?\s*$/i.exec(String(raw ?? ''))
    if (!m) return {}
    const color = m[2] !== undefined && new RegExp(`^${COLOR_VALUE}$`).test(m[2].trim()) ? m[2].trim() : null
    if (m[2] !== undefined && !color) return {}
    const name = m[1]
    if (name.includes('/') || /\.svg$/i.test(name)) {
        // Only the document's folder and below, as the server and the app check again.
        const reaches = /\.svg$/i.test(name) && !/^\/|[\\:]/.test(name) &&
            name.split('/').every((part) => part && part !== '.' && part !== '..')
        return reaches ? { file: name, color } : {}
    }
    const key = name.toLowerCase()
    return LIBRARY_ICON.test(key) ? { key, color } : {}
}

// The class of the element a second document is drawn in - see `pane.js` - and how many are on
// the page. With none, the page's own document has the page to itself, and finds what it drew
// without looking at where.
export const PANE_CLASS = 'overseer-pane'
let panesOpen = 0
export const paneOpened = () => { panesOpen += 1 }
export const paneClosed = () => { panesOpen = Math.max(0, panesOpen - 1) }

// The app whose document is being drawn just now, while a renderer draws something that reads
// its file - see `drawingHere` - else the page's own.
let drawingFor = null
// Another module cannot assign this binding, so `drawingHere` sets it through here.
const setDrawingFor = (app) => { drawingFor = app }
const appDrawing = () => drawingFor || (typeof window !== 'undefined' ? window.app : null)
const askFor = (app, ...command) => (app && typeof app.ask === 'function' ? app.ask(...command) : Promise.resolve(invoke(...command)).then(fillThinned))

// What a page reads as for `view="preview"`: its title and its picture's address, or null for a
// page the server could not read (or will not read for this viewer). Asked once an address for
// the page's life, so a list drawn again, or a card scrolled past twice, asks no more - see
// `link_preview.rs`, which keeps what it read for everyone.
const linkPreviews = new Map()
export const linkPreview = (url) => {
    const address = String(url ?? '').trim()
    if (!/^https?:\/\/[^\s]+$/i.test(address)) return Promise.resolve(null)
    if (!linkPreviews.has(address)) {
        linkPreviews.set(address, Promise.resolve()
            .then(() => askFor(appDrawing(), 'link_preview', { url: address }))
            .then((answer) => (answer && (answer.title || answer.image) ? answer : null))
            .catch(() => null))
    }
    return linkPreviews.get(address)
}
export const forgetLinkPreviews = () => linkPreviews.clear()

// A document's own icons, by the document and the path it gives: the address the page draws
// them from once they have come, or the promise of one while they are on their way. An icon's
// text never becomes part of the page - it is drawn as an image or a mask, where an SVG's
// scripts do not run.
const documentIcons = new Map()
const documentIconAddress = (file) => {
    const app = appDrawing()
    const doc = (app && app.currentFile) || ''
    const at = `${doc}\n${file}`
    const known = documentIcons.get(at)
    if (typeof known === 'string' || known === null) return known
    if (!known && doc) {
        documentIcons.set(at, askFor(app, 'load_overseer_icon', { path: doc, icon: file })
            .then((svg) => typeof svg === 'string' ? URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' })) : null)
            .catch(() => null)
            .then((url) => {
                documentIcons.set(at, url)
                // Every slot drawn while it was on its way, however it was drawn.
                for (const el of document.querySelectorAll('.icon[data-icon-file]')) {
                    if (el.dataset.iconFile === file) showDocumentIcon(el, url)
                }
            }))
    }
    return undefined
}
const showDocumentIcon = (el, url) => {
    if (!url) return
    el.style.setProperty('--icon', `url("${url}")`)
    el.dataset.icon = el.dataset.iconFile
}

// The text of the icons a theme's backdrop draws, by where they come from: the SVG once it has
// come, null for one refused or missing, or the promise while it is on its way. A backdrop is a
// CSS background, which cannot be masked and coloured as an icon's span is, so the icon is drawn
// from its own text with its colour and opacity written into it.
const backdropIcons = new Map()
const backdropIconText = ({ key, file }) => {
    const app = appDrawing()
    const doc = (app && app.currentFile) || ''
    const at = key ? `/icons/${key}.svg` : `${doc}\n${file}`
    const known = backdropIcons.get(at)
    if (known !== undefined) return known
    if (!key && !doc) return null
    const asked = key
        ? (typeof fetch === 'function' ? fetch(at).then((r) => (r.ok ? r.text() : null)) : Promise.resolve(null))
        : askFor(app, 'load_overseer_icon', { path: doc, icon: file })
    const coming = asked
        .then((svg) => (typeof svg === 'string' && /<svg[\s>]/.test(svg) ? svg : null))
        .catch(() => null)
        .then((svg) => { backdropIcons.set(at, svg) })
    backdropIcons.set(at, coming)
    return coming
}

// The library's icon names, which a `sparkle` layer's `eye-*` is matched against: the list once it
// has come, or the promise while it is on its way. A page that cannot have it matches nothing.
let libraryIconNames
const iconNamesNow = () => {
    if (libraryIconNames !== undefined) return libraryIconNames
    const asked = typeof fetch === 'function'
        ? fetch('/icons/index.json').then((r) => (r.ok ? r.json() : []))
        : Promise.resolve([])
    libraryIconNames = asked
        .catch(() => [])
        .then((names) => { libraryIconNames = Array.isArray(names) ? names.filter((n) => typeof n === 'string') : [] })
    return libraryIconNames
}

// What a `sparkle` layer's `source` names, one icon or several: comma-separated, and each either
// an icon as `<icon=...>` takes it or a library name ending in `*`, for every icon whose name
// starts so. A promise while the library's names are on their way.
const sparkleSources = (said) => {
    const out = []
    let waiting = null
    for (const part of String(said ?? '').split(',').map((s) => s.trim()).filter(Boolean)) {
        const pattern = /^([a-z0-9-]*)\*$/i.exec(part)
        if (!pattern) {
            out.push(part)
            continue
        }
        const names = iconNamesNow()
        if (names instanceof Promise) {
            waiting = names
            continue
        }
        const start = pattern[1].toLowerCase()
        out.push(...names.filter((n) => n.startsWith(start)))
    }
    if (waiting) return waiting
    return Array.from(new Set(out)).slice(0, SPARKLE_SOURCES)
}

// The sparkle layers of a backdrop, short enough to compare as a variable: what they draw, and how
// many of how large. `none` for a backdrop without one.
const sparkleSignature = (layers) => {
    const said = (layers || []).filter((l) => l.sparkle)
        .map((l) => `${l.name}:${l.period}:${l.sparkle.count}:${l.sparkle.size}:${l.sparkle.images.join('')}`)
        .join('|')
    if (!said) return 'none'
    let hash = 0
    for (let i = 0; i < said.length; i++) hash = (hash * 31 + said.charCodeAt(i)) | 0
    return `s${(hash >>> 0).toString(36)}`
}

// A colour an image can be painted in: not a word that only points at another colour, such as
// `inherit` or `currentColor`, which inside an icon drawn as a background point at nothing.
const paintable = (colour) => {
    const said = colour === null || colour === undefined ? '' : String(colour).trim()
    return said && !/^(inherit|initial|unset|revert|revert-layer|currentcolor)$/i.test(said) ? said : null
}

/// Whether a path a document gives for an image may be asked for: one beside the document or
/// below, with a raster image's extension. Only the document's folder and below, as the server
/// and the app check again.
const IMAGE_EXTENSION = /\.(png|jpe?g|webp|gif)$/i
export const imageBeside = (path) => {
    const p = String(path ?? '')
    return IMAGE_EXTENSION.test(p) && !/^\/|[\\:?#]/.test(p) &&
        p.split('/').every((part) => part && part !== '.' && part !== '..')
}

/// Whether a path a document gives for a sound may be asked for: as for an image, with a sound's
/// extension in place of a picture's.
const AUDIO_EXTENSION = /\.(mp3|m4a|aac|ogg|oga|opus|webm|wav|flac)$/i
export const audioBeside = (path) => {
    const p = String(path ?? '')
    return AUDIO_EXTENSION.test(p) && !/^\/|[\\:?#]/.test(p) &&
        p.split('/').every((part) => part && part !== '.' && part !== '..')
}

/// Whether a node is the one an answer's address names, as the backend steps addresses - see
/// `addressing::segment_of`: the last step is the node's name, `#n` after it for a later one of
/// that name, `(name)` for a context's worked-out copy, and `[key]` for an entry of a keyed list,
/// which is any entry of the list it is in. A wrapper has no step: what changes on one is said
/// under its container's address. With no address to go by, nothing can be told, and it fits.
export const nodeFitsAddress = (node, parent, address) => {
    if (!node) return false
    if (typeof address !== 'string' || address === '') return true
    if (node.is_hierarchy_transparent && (!node.name || node.name === node.node_type)) return true
    const steps = address.split(/(?<!\\)\//)
    const step = steps[steps.length - 1]
    const unescaped = (s) => s.replace(/\\(.)/g, '$1')
    if (step.startsWith('[') && step.endsWith(']')) return !!parent && parent.node_type === 'list'
    if (step.startsWith('(') && step.endsWith(')')) {
        return node.node_type === 'context' && node.name === unescaped(step.slice(1, -1))
    }
    return node.name === unescaped(step.replace(/#\d+$/, ''))
}

// A theme's fonts, `- fonts { - plex_sans = "fonts/plex-sans.woff2" }`, by family and file: the
// face once it has loaded, null for one refused or missing, or the promise while it is on its way.
// A face stays here once loaded, so a theme chosen again does not fetch it again; it is on the
// page only while a theme there names it - see `nameThemeFonts` and `dropUnnamedFonts`.
const themeFonts = new Map()

// A document's own raster images, by the document and the path it gives, the way its icons are
// kept: the blob address once the bytes have come, null for one refused or missing, or the
// promise while they are on their way. Asked for only when something draws one, so an image under
// a folded div is not fetched until the div is opened.
const documentImages = new Map()
const documentImageAddress = (file) => {
    const app = appDrawing()
    const doc = (app && app.currentFile) || ''
    const at = `${doc}\n${file}`
    const known = documentImages.get(at)
    if (typeof known === 'string' || known === null) return known
    if (!known && doc) {
        documentImages.set(at, askFor(app, 'load_overseer_image', { path: doc, image: file })
            .then((got) => {
                if (!got || typeof got.data !== 'string' || !/^image\//.test(got.mime || '')) return null
                const bytes = Uint8Array.from(atob(got.data), (c) => c.charCodeAt(0))
                return URL.createObjectURL(new Blob([bytes], { type: got.mime }))
            })
            .catch(() => null)
            .then((url) => {
                documentImages.set(at, url)
                for (const img of document.querySelectorAll('img[data-image-file]')) {
                    if (img.dataset.imageFile === file) showDocumentImage(img, url)
                }
            }))
    }
    return undefined
}
const showDocumentImage = (img, url) => {
    if (url) img.src = url
    else img.classList.add('image-missing')
}

// A document's own sounds, kept as its images are: the blob address once the bytes have come, null
// for one refused or missing, or the promise while they are on their way.
const documentAudio = new Map()
const documentAudioAddress = (file) => {
    const app = appDrawing()
    const doc = (app && app.currentFile) || ''
    const at = `${doc}\n${file}`
    const known = documentAudio.get(at)
    if (typeof known === 'string' || known === null) return known
    if (!known && doc) {
        documentAudio.set(at, askFor(app, 'load_overseer_audio', { path: doc, audio: file })
            .then((got) => {
                if (!got || typeof got.data !== 'string' || !/^audio\//.test(got.mime || '')) return null
                const bytes = Uint8Array.from(atob(got.data), (c) => c.charCodeAt(0))
                return URL.createObjectURL(new Blob([bytes], { type: got.mime }))
            })
            .catch(() => null)
            .then((url) => {
                documentAudio.set(at, url)
                for (const player of document.querySelectorAll('.ov-audio[data-audio-file]')) {
                    if (player.dataset.audioFile === file) showDocumentAudio(player, url)
                }
            }))
    }
    return undefined
}
const showDocumentAudio = (player, url) => {
    const audio = player.querySelector('audio')
    if (url && audio) {
        audio.src = url
        player.classList.remove('audio-missing')
    } else {
        player.classList.add('audio-missing')
    }
}

/// A sound's time as the player shows it, `1:05`, or `1:02:05` past an hour.
export const audioTime = (seconds) => {
    const whole = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0
    const h = Math.floor(whole / 3600)
    const m = Math.floor((whole % 3600) / 60)
    const sec = String(whole % 60).padStart(2, '0')
    return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`
}

/// The player a sound beside the document is drawn as - by an `audio` node and by a markdown
/// reference alike - as HTML, since markdown is drawn as HTML: a play button, the bar of what has
/// been played, and the time. It is worked by `workAudioPlayers`, once for the whole page, so the
/// same markup plays wherever it lands. `url` is the sound's blob address, null for one refused or
/// missing, undefined while it is on its way.
///
/// A sound in a text is given `reference`: which sound of the text it is, counted from 0, and the
/// alt text it is written with. Its player then carries a box asking for it to be transcribed,
/// which the theme's `audio/request` shows (see `THEME_WORDS`). The alt text is the box's state:
/// see `SOUND_REQUESTED`.
const audioPlayerHtml = (file, name, url, reference = null) => {
    const missing = url === null || !file ? ' audio-missing' : ''
    const src = url ? ` src="${escapeHtml(url)}"` : ''
    const said = name ? ` aria-label="${escapeHtml(name)}" title="${escapeHtml(name)}"` : ''
    let numbered = ''
    let box = ''
    if (reference) {
        const state = String(reference.alt ?? '').trim()
        const done = state === SOUND_TRANSCRIBED
        numbered = ` data-audio-index="${reference.index}"`
        box = `<span class="ov-audio-request${done ? ' done' : ''}" data-requested="${done || state === SOUND_REQUESTED}" title="${done ? 'Transcribed' : 'Ask for a transcription'}">` +
            `<input type="checkbox" aria-label="Transcribe"${done || state === SOUND_REQUESTED ? ' checked' : ''}${done ? ' disabled' : ''}>` +
            `<span>${done ? 'Transcribed' : 'Transcribe'}</span></span>`
    }
    workAudioPlayers()
    return `<span class="ov-audio${missing}" data-audio-file="${escapeHtml(file)}"${numbered} role="group"${said}>` +
        '<button type="button" class="ov-audio-play" aria-label="Play"></button>' +
        '<span class="ov-audio-track"><span class="ov-audio-played"></span></span>' +
        '<span class="ov-audio-time">0:00</span>' + box +
        `<audio preload="metadata"${src}></audio></span>`
}

/// The alt texts that say what is asked of a sound in a text: `![transcribe](...)` asks for a
/// transcription, and `![transcribed](...)` says it was made - the transcript is quoted under it
/// by whoever made it. Any other alt asks for nothing.
const SOUND_REQUESTED = 'transcribe'
const SOUND_TRANSCRIBED = 'transcribed'

/// The most a recording may weigh, as the server's `AUDIO_MOST_BYTES` says: the recorder stops by
/// itself a little before it, so that what was said is kept rather than refused as too large.
const SOUND_MOST_BYTES = 16 * 1024 * 1024
const SOUND_STOPS_AT = SOUND_MOST_BYTES - 512 * 1024
/// Plenty for a voice in Opus, and about a quarter of what a browser records by default: an hour
/// of talking stays under `SOUND_MOST_BYTES`.
const SOUND_BITS_PER_SECOND = 32000

/// A size for a sentence a person reads.
const megabytes = (bytes) => `${(bytes / (1024 * 1024)).toFixed(1)} MB`

/// A markdown reference that is a sound beside the document - the same test the `image` hook
/// draws a player by.
const soundReference = (href) => {
    let file = String(href ?? '')
    try { file = decodeURI(file) } catch (_) {}
    return !/^[^/?#]*:/.test(file) && !file.startsWith('/') && audioBeside(file) ? file : null
}

/// How many sounds the text being drawn has drawn so far - see `audioPlayerHtml`.
let soundsDrawn = 0

/// `text` with its `index`-th sound (counted from 0, as they are drawn) written with the alt text
/// `alt`, and nothing else changed - or null if it has no such sound, or the sound there is not
/// `file`. The sounds are found as markdown finds them, so one written in code is never counted.
export const withSoundAlt = (text, index, alt, file = null) => {
    const source = String(text ?? '')
    const sounds = []
    try {
        markdown.walkTokens(markdown.lexer(source), (token) => {
            if (token.type === 'image' && soundReference(token.href) !== null) sounds.push(token)
        })
    } catch (_) { return null }
    const token = sounds[index]
    if (!token || (file !== null && soundReference(token.href) !== file)) return null
    // Where each reference is written: the next place its text is found after the one before.
    let from = 0
    let at = -1
    for (let i = 0; i <= index; i++) {
        at = source.indexOf(sounds[i].raw, from)
        if (at < 0) return null
        from = at + sounds[i].raw.length
    }
    // The alt text ends at the `]` that closes the `![`, past any brackets inside it.
    const raw = token.raw
    let depth = 0
    let end = -1
    for (let i = 2; i < raw.length; i++) {
        const c = raw[i]
        if (c === '\\') { i++; continue }
        if (c === '[') depth++
        else if (c === ']') {
            if (depth === 0) { end = i; break }
            depth--
        }
    }
    if (!raw.startsWith('![') || end < 0) return null
    return source.slice(0, at) + `![${alt}` + source.slice(at + end)
}

/// Every item of every list in `source`, in the order the page draws them - an item before the
/// items nested in it - each with the line of the source its bullet is on, counted from 0, and the
/// list token it is an item of. The items are found as markdown finds them, so a list written in code is never one; a control
/// written into an item's text - a task's box, say - is found on its line.
export const listItemLines = (source) => {
    const items = []
    const linesIn = (raw) => (String(raw ?? '').match(/\n/g) || []).length
    const walk = (tokens, line) => {
        for (const token of tokens || []) {
            if (token.type === 'list') {
                let at = line
                for (const item of token.items) {
                    items.push({ item, line: at, list: token })
                    walk(item.tokens, at)
                    at += linesIn(item.raw)
                }
            } else if (token.type === 'blockquote') {
                walk(token.tokens, line)
            }
            line += linesIn(token.raw)
        }
    }
    try { walk(markdown.lexer(String(source ?? '')), 0) } catch (_) { return [] }
    return items
}

/// `source` with its `line`-th line (counted from 0, as `listItemLines` counts) passed through
/// `rewrite`, and every other line and line ending as it was - or null if there is no such line,
/// or `rewrite` gives null for it.
const withLineRewritten = (source, line, rewrite) => withLinesRewritten(source, new Map([[line, rewrite]]))

/// `source` with each line `rewrites` names (by its number, counted from 0) passed through the
/// function it maps it to, and every other line and line ending as it was - or null if a line
/// named is missing, or its function gives null for it.
const withLinesRewritten = (source, rewrites) => {
    const parts = String(source ?? '').split(/(\r\n|\r|\n)/)
    for (const [line, rewrite] of rewrites) {
        if (line < 0 || line * 2 >= parts.length) return null
        const now = rewrite(parts[line * 2])
        if (now === null || now === undefined) return null
        parts[line * 2] = now
    }
    return parts.join('')
}

/// A task's box as written at the start of its line, after any quote marks and its bullet.
const TASK_BOX = /^((?:[ \t]*>)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+)\[[ xX]\]/

/// `text` with its `index`-th task (counted from 0, as they are drawn) ticked or unticked, and
/// nothing else changed - or null if it has no such task. See `listItemLines`.
export const withTaskTicked = (text, index, ticked, signer = null) => {
    const tasks = listItemLines(text).filter(({ item }) => item.task)
    const task = tasks[index]
    if (!task) return null
    return withLineRewritten(text, task.line, (line) => {
        if (!TASK_BOX.test(line)) return null
        const boxed = line.replace(TASK_BOX, (_, lead) => `${lead}[${ticked ? 'x' : ' '}]`)
        if (!signer) return boxed
        const { words, people } = signedBy(boxed)
        if (!ticked) return words
        return signedLine(words, people.includes(signer) ? people : [...people, signer])
    })
}

/// The run of person chips at the very end of a line, ` <@ap31> <@bob>`, which a signed click
/// writes - see `signedBy`.
const TRAILING_PEOPLE = /(?:[ \t]+<@[^<>&\s]+>)+[ \t]*$/

/// A line split into its words and the people who signed it: the handles of the person chips it
/// ends with, in the order written. An author's own `<@bob>` at the very end is taken for one.
const signedBy = (line) => {
    const run = TRAILING_PEOPLE.exec(line)
    if (!run) return { words: line, people: [] }
    return { words: line.slice(0, run.index), people: [...run[0].matchAll(/<@([^<>&\s]+)>/g)].map((m) => m[1]) }
}

/// `words` signed by `people`, each a chip after a space at the line's end.
const signedLine = (words, people) => words.replace(/[ \t]+$/, '') + people.map((who) => ` <@${who}>`).join('')

/// An option of a selector, `( )` or `(x)`, and one of a vote, `(+)` or `(+n)`, as written at the
/// start of its line after any quote marks and its bullet, with a space or the line's end after.
const CHOICE_MARK = /^((?:[ \t]*>)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+)\(([ xX])\)(?=[ \t]|$)/
const VOTE_MARK = /^((?:[ \t]*>)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+)\(\+(\d*)\)(?=[ \t]|$)/

/// The list items of `source` whose lines start with `mark`, in the order they are drawn. A task
/// is none of them, whatever follows its box.
const markedItems = (source, mark) => {
    const lines = String(source ?? '').split(/\r\n|\r|\n/)
    return listItemLines(source).filter(({ item, line }) => !item.task && mark.test(lines[line] ?? ''))
}

/// `text` with its `index`-th selector option (counted from 0 over the whole text, as they are
/// drawn) chosen, `(x)`, and every other option of the same list cleared, `( )`. An option of
/// another list, or of a list nested in this one, is left as it was. Null if there is no such
/// option. Chosen by `signer`, a handle, the chosen line is signed by them alone, and the other
/// options of its list by nobody.
export const withChoiceMade = (text, index, signer = null) => {
    const options = markedItems(text, CHOICE_MARK)
    const chosen = options[index]
    if (!chosen) return null
    const rewrites = new Map()
    for (const option of options) {
        if (option.list !== chosen.list) continue
        const mark = option === chosen ? 'x' : ' '
        rewrites.set(option.line, (line) => {
            const marked = line.replace(CHOICE_MARK, (_, lead) => `${lead}(${mark})`)
            if (!signer) return marked
            return signedLine(signedBy(marked).words, option === chosen ? [signer] : [])
        })
    }
    return withLinesRewritten(text, rewrites)
}

/// `text` with one more vote for its `index`-th vote option (counted from 0 over the whole text,
/// as they are drawn): `(+)` counts none, and becomes `(+1)`. Null if there is no such option.
export const withVoteAdded = (text, index) => withVoteToggled(text, index, null)

/// `text` with `signer`'s vote for its `index`-th vote option given or taken back: a line they
/// have not signed counts one more and is signed by them, and one they have counts one less and
/// loses their chip - `(+1)` going back to `(+)`. Without a signer a vote is only ever added, as
/// `withVoteAdded` says. Null if there is no such option.
export const withVoteToggled = (text, index, signer) => {
    const option = markedItems(text, VOTE_MARK)[index]
    if (!option) return null
    return withLineRewritten(text, option.line, (line) => {
        const { words, people } = signer ? signedBy(line) : { words: line, people: [] }
        const back = !!signer && people.includes(signer)
        const counted = words.replace(VOTE_MARK, (_, lead, count) => {
            const now = Math.max(0, (Number(count) || 0) + (back ? -1 : 1))
            return `${lead}(+${now || ''})`
        })
        if (!signer) return counted
        return signedLine(counted, back ? people.filter((who) => who !== signer) : [...people, signer])
    })
}

/// `text` with the control on its `line`-th line (counted from 0) pressed, as a click on it where
/// the text is drawn presses it: a `task` ticked or unticked, a `choice` made, a `vote` given or,
/// signed, taken back. Null if that line holds no such control. The formatted view of the text
/// editor presses its controls through it, by the line it draws them on.
export const withTextControlPressed = (text, kind, line, signer = null) => {
    const source = String(text ?? '')
    if (kind === 'task') {
        const index = listItemLines(source).filter(({ item }) => item.task).findIndex((t) => t.line === line)
        if (index < 0) return null
        const box = TASK_BOX.exec(source.split(/\r\n|\r|\n/)[line] ?? '')
        if (!box) return null
        return withTaskTicked(source, index, !/\[[xX]\]$/.test(box[0]), signer)
    }
    const mark = kind === 'choice' ? CHOICE_MARK : kind === 'vote' ? VOTE_MARK : null
    if (!mark) return null
    const index = markedItems(source, mark).findIndex((o) => o.line === line)
    if (index < 0) return null
    return kind === 'choice' ? withChoiceMade(source, index, signer) : withVoteToggled(source, index, signer)
}

/// An option's mark at the start of its drawn words - after the `<p>` of a loose list's item.
const DRAWN_CHOICE = /^(<p>)?\(([ xX])\)(?:[ \t]+|(?=<|\n|$))/
const DRAWN_VOTE = /^(<p>)?\(\+(\d*)\)(?:[ \t]+|(?=<|\n|$))/

/// A list item's drawn body with `control` in place of its mark: in a tight item its words are
/// wrapped in a span with the class given, up to the first block - a list nested in it, say.
const drawnWithControl = (text, found, control, wordsClass) => {
    const rest = text.slice(found[0].length)
    if (found[1]) return `<p>${control}${rest}`
    const block = rest.search(TASK_BODY_BLOCK)
    const words = block < 0 ? rest : rest.slice(0, block)
    const after = block < 0 ? '' : rest.slice(block)
    return `${control}<span class="${wordsClass}">${words}</span>${after}`
}

/// How many tasks the text being drawn has drawn so far: each box carries its number, which
/// `withTaskTicked` takes.
let tasksDrawn = 0
// Another module cannot assign these bindings, so a markdown render restarts them through here.
const restartMarkdownCounts = () => { soundsDrawn = 0; tasksDrawn = 0 }

/// The HTML before the first block in a task's drawn body - the words beside its box - and what
/// follows: a done task strikes its words through, and not the tasks nested under it.
const TASK_BODY_BLOCK = /<(?:ul|ol|p|pre|blockquote|table|h[1-6]|hr|div)[\s>]/

/// Plays, pauses and seeks every player on the page, and keeps each one's bar and time up to
/// date, from listeners on the document: a player drawn inside markdown has no code of its own.
/// A press on a player is the player's alone - it never reaches the text it sits in, which would
/// open its editor, nor the entry it belongs to. A media element's events do not bubble, so they
/// are heard on their way down.
let audioPlayersWorked = false
const workAudioPlayers = () => {
    if (audioPlayersWorked || typeof document === 'undefined') return
    audioPlayersWorked = true
    const playerOf = (target) => (target && target.closest ? target.closest('.ov-audio') : null)
    const press = (e) => {
        const player = playerOf(e.target)
        if (!player) return
        e.stopPropagation()
        if (e.type !== 'click') return
        e.preventDefault()
        // The box asking for a transcription does not tick itself: the text it sits in is
        // rewritten, and drawn again from what it then says. See `askForTranscription`.
        const box = e.target.closest('.ov-audio-request')
        if (box) {
            const input = box.querySelector('input')
            if (!input || input.disabled) return
            player.dispatchEvent(new CustomEvent('ov-audio-request', {
                bubbles: true, detail: { wanted: box.dataset.requested !== 'true' },
            }))
            return
        }
        const audio = player.querySelector('audio')
        if (!audio || player.classList.contains('audio-missing') || !audio.getAttribute('src')) return
        const track = e.target.closest('.ov-audio-track')
        if (track) {
            const box = track.getBoundingClientRect()
            if (box.width > 0 && Number.isFinite(audio.duration)) {
                audio.currentTime = Math.max(0, Math.min(1, (e.clientX - box.left) / box.width)) * audio.duration
            }
            return
        }
        if (!e.target.closest('.ov-audio-play')) return
        if (audio.paused) {
            // One sound at a time: starting one stops any other.
            for (const other of document.querySelectorAll('.ov-audio audio')) if (other !== audio && !other.paused) other.pause()
            const playing = audio.play()
            if (playing && typeof playing.catch === 'function') playing.catch(() => {})
        } else {
            audio.pause()
        }
    }
    for (const type of ['click', 'pointerdown', 'mousedown', 'touchstart', 'dblclick']) {
        document.addEventListener(type, press, true)
    }
    const show = (e) => {
        const audio = e.target
        if (!audio || audio.tagName !== 'AUDIO') return
        const player = playerOf(audio)
        if (!player) return
        const total = Number.isFinite(audio.duration) ? audio.duration : 0
        const played = player.querySelector('.ov-audio-played')
        if (played) played.style.width = total ? `${Math.min(100, (audio.currentTime / total) * 100)}%` : '0%'
        const time = player.querySelector('.ov-audio-time')
        if (time) time.textContent = audio.currentTime > 0 || !audio.paused
            ? `${audioTime(audio.currentTime)} / ${audioTime(total)}` : audioTime(total)
        player.classList.toggle('playing', !audio.paused && !audio.ended)
        const button = player.querySelector('.ov-audio-play')
        if (button) button.setAttribute('aria-label', !audio.paused && !audio.ended ? 'Pause' : 'Play')
        if (e.type === 'error') player.classList.add('audio-missing')
    }
    for (const type of ['loadedmetadata', 'durationchange', 'timeupdate', 'play', 'pause', 'ended', 'seeked', 'error']) {
        document.addEventListener(type, show, true)
    }
}

/// The attributes an icon's span is drawn with, shared by the element and the markdown's HTML.
const iconAttributes = (raw) => {
    const { key, file, color } = iconParts(raw)
    const attrs = {}
    const style = []
    if (key) {
        attrs['data-icon'] = key
        style.push(`--icon: url("/icons/${key}.svg")`)
    } else if (file) {
        attrs['data-icon-file'] = file
        // Its own colours unless it is given one: then it is a mask, as a library icon is.
        if (!color) attrs['data-own-colours'] = ''
        const url = documentIconAddress(file)
        if (url) {
            attrs['data-icon'] = file
            style.push(`--icon: url("${url}")`)
        }
    }
    if (color && (key || file)) style.push(`--icon-color: ${color}`)
    if (style.length) attrs.style = style.join('; ')
    return attrs
}

// In markdown an icon is carried through the parser as a mark of two private-use characters
// around what its tag says, and drawn once the HTML is made. As a tag it would be escaped as any
// other HTML is, and its `>` would end a `<color=... | ...>` around it. What it says is carried as
// letters, digits and `%` alone, which no markdown reads as anything.
const ICON_MARK = /([A-Za-z0-9%]*)/g
const markIcons = (s) => s.replace(ICON_IN_TEXT, (_, raw) =>
    `${encodeURIComponent(String(raw)).replace(/[^A-Za-z0-9%]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase())}`)
// An attribute - an image's description, a link's title - holds text alone, so a mark in one goes back
// to what was written, as in code. Drawn there, its span would end the attribute at its first quote.
const HTML_TAG = /<[^<>]*>/g
const writtenInTags = (html) => html.replace(HTML_TAG, (tag) => writtenInCode(tag))
const drawIconMarks = (html) => html.replace(ICON_MARK, (_, said) => {
    let raw = ''
    try { raw = decodeURIComponent(said) } catch (_) {}
    const attrs = Object.entries(iconAttributes(raw))
        .map(([name, value]) => ` ${name}="${escapeHtml(value)}"`).join('')
    return `<span class="icon" aria-hidden="true"${attrs}></span>`
})
// A mark inside code goes back to the `<icon=...>` that was written: code is where the marker is
// written about, as it is for `<#key>`, and a highlighter would otherwise split the mark apart.
const writtenIcons = (text) => text.replace(ICON_MARK, (_, said) => {
    let raw = ''
    try { raw = decodeURIComponent(said) } catch (_) {}
    return `<icon=${raw}>`
})

// `<color=#FF0000 | This text is red>` is carried through the parser as icons are: its opening and
// its closing each a mark of two private-use characters around the piece as it was written, so that
// inside code it goes back to that text, and outside it becomes the span. The text between is left
// to markdown. The colour is held to #RRGGBB, #RGB, a named colour, rgb(a)() or hsl(a)(); any other
// keeps its text and loses the tag. `<motion=wave | ...>`, alone or beside a colour, is the same
// mark.
const COLOUR_MARK = /([A-Za-z0-9%]*)/g
const markPiece = (piece) => `${encodeURIComponent(piece)
    .replace(/[^A-Za-z0-9%]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase())}`
const markColourTags = (input) => {
    if (!input || typeof input !== 'string' || !SPAN_MARK_IN_TEXT.test(input)) return input
    return input.replace(/(<(?:color|motion)=[^|>]+\|\s*)(.*?)(\s*>)/gms,
        (_, opening, inner, closing) => markPiece(opening) + inner + markPiece(closing))
}
const writtenPiece = (said) => {
    try { return decodeURIComponent(said) } catch (_) { return '' }
}
const isColour = (color) =>
    /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(color)
    || /^[a-zA-Z]+$/.test(color)
    || /^rgb(a)?\(\s*[-+]?\d{1,3}\s*,\s*[-+]?\d{1,3}\s*,\s*[-+]?\d{1,3}(\s*,\s*(0|0?\.\d+|1(\.0+)?))?\s*\)$/.test(color)
    || /^hsl(a)?\(\s*[-+]?\d{1,3}\s*,\s*\d{1,3}%\s*,\s*\d{1,3}%(\s*,\s*(0|0?\.\d+|1(\.0+)?))?\s*\)$/.test(color)
/// The motions a run of markdown can be given, `<motion=wave | ...>`: looping ones alone, since a
/// text has no moment of its own to play a one-shot motion at. Each is a class in the stylesheet,
/// which moves every letter of the run a little behind the one before it.
const TEXT_MOTIONS = ['wave', 'jitter', 'rainbow', 'pulse']
/// What the opening of a span mark says: a colour, a motion, or both, in either order.
const spanMarkParts = (opening) => {
    const parts = {}
    const said = opening.slice(1, opening.indexOf('|'))
    for (const m of said.matchAll(/(color|motion)=([\s\S]*?)(?=\s+(?:color|motion)=|\s*$)/g)) parts[m[1]] = m[2].trim()
    return parts
}
const graphemes = (s) => typeof Intl !== 'undefined' && Intl.Segmenter
    ? Array.from(new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(s), (g) => g.segment)
    : Array.from(s)
// The letters of drawn HTML, each in a span numbered on from `count.n`, so that the stylesheet can
// put each a little behind the last. Tags pass as they are, and an entity is one letter. A word's
// letters are kept on one line together.
const lettersOf = (html, count) => html.split(/(<[^>]*>)/).map((part, i) => i % 2 === 1 ? part
    : part.split(/(\s+)/).map((word, j) => {
        if (j % 2 === 1 || !word) return word
        const letters = word.split(/(&[#A-Za-z0-9]+;)/)
            .flatMap((piece, k) => k % 2 === 1 ? [piece] : graphemes(piece))
        return `<span class="md-word">${letters.map((l) =>
            `<span class="md-letter" style="--i:${count.n++}">${l}</span>`).join('')}</span>`
    }).join('')).join('')
const drawColourMarks = (html) => {
    if (html.indexOf('\ue002') === -1) return html
    // A closing closes a span only when its opening drew one. While a moving span is open its
    // letters are drawn one by one.
    const drew = []
    const count = { n: 0 }
    return html.split(COLOUR_MARK).map((part, i) => {
        if (i % 2 === 0) return drew.includes('moving') ? lettersOf(part, count) : part
        const piece = writtenPiece(part)
        if (!SPAN_MARK_IN_TEXT.test(piece)) return drew.pop() ? '</span>' : ''
        const { color, motion } = spanMarkParts(piece)
        const way = String(motion ?? '').toLowerCase()
        const moves = TEXT_MOTIONS.includes(way)
        if ((color !== undefined && !isColour(color)) || (color === undefined && !moves)) {
            drew.push(false)
            return ''
        }
        if (moves) count.n = 0
        drew.push(moves ? 'moving' : true)
        const classes = [color !== undefined && 'md-inline-color', moves && `md-motion md-motion-${way}`]
            .filter(Boolean).join(' ')
        return `<span class="${classes}"${color !== undefined ? ` style="color:${color}"` : ''}>`
    }).join('')
}
const writtenColours = (text) => text.replace(COLOUR_MARK, (_, said) => writtenPiece(said))
// Code shows its marks as the text they were written as, escaped as the rest of it is.
const writtenInCode = (text) => text
    .replace(ICON_MARK, (said) => escapeHtml(writtenIcons(said)))
    .replace(COLOUR_MARK, (said) => escapeHtml(writtenColours(said)))

// A scheme the page may follow, or none at all - a path on this server. Read with the whitespace and
// control characters a browser drops from a URL taken out, so `java\tscript:` is seen for what it is.
const safeUrl = (href) => {
    const bare = String(href ?? '').replace(/[\u0000- ]/g, '')
    return /^(https?:|mailto:)/i.test(bare) || !/^[^/?#]*:/.test(bare)
}
// What a link says. An address written as it stands is its own words, and nothing in it is markup.
const linkWords = (parser, { tokens, text, autolink }) => autolink ? escapeHtml(text) : parser.parseInline(tokens)
// A single line break inside a paragraph is a <br>, not a newline the page keeps with pre-wrap: pre-wrap
// also kept the newlines marked puts between block tags, each a blank line of its own.
//
// marked hands each renderer a token: what is inside it is drawn with `this.parser`, and its texts are as
// they were written, so each is escaped here.
const markdown = new Marked({
    breaks: true,
    renderer: {
        html({ text: html, block }) {
            if (!block && INLINE_COLOR.test(html.trim())) return html
            return block ? `<p>${escapeHtml(html)}</p>` : escapeHtml(html)
        },
        link(token) {
            const { href, title } = token
            const text = linkWords(this.parser, token)
            if (!safeUrl(href)) return text
            return `<a href="${escapeHtml(href)}"${title ? ` title="${escapeHtml(title)}"` : ''}>${text}</a>`
        },
        image({ href, title, text }) {
            const titled = `alt="${escapeHtml(text)}"${title ? ` title="${escapeHtml(title)}"` : ''}`
            // A path with no scheme and no leading `/` is an image beside the document, which
            // comes through the same door as the document itself.
            let file = String(href ?? '')
            try { file = decodeURI(file) } catch (_) {}
            if (!/^[^/?#]*:/.test(file) && !file.startsWith('/')) {
                // A sound is referred to as a picture is, and drawn as a player.
                if (audioBeside(file)) {
                    return audioPlayerHtml(file, text, documentAudioAddress(file), { index: soundsDrawn++, alt: text })
                }
                if (!imageBeside(file)) return escapeHtml(text)
                const url = documentImageAddress(file)
                const src = url ? ` src="${escapeHtml(url)}"` : ''
                const missing = url === null ? ' class="image-missing"' : ''
                return `<img data-image-file="${escapeHtml(file)}"${src}${missing} ${titled}>`
            }
            if (!safeUrl(href)) return escapeHtml(text)
            // A sound from elsewhere is a link to it: a player would tell its server which page
            // it was opened from, which a media element has no way to keep back.
            if (AUDIO_EXTENSION.test(String(href ?? '').replace(/[?#].*$/, ''))) {
                return `<a href="${escapeHtml(href)}" rel="noreferrer">${escapeHtml(text || href)}</a>`
            }
            // An image from elsewhere tells its server the page was opened; not where from.
            return `<img src="${escapeHtml(href)}" ${titled} referrerpolicy="no-referrer" loading="lazy">`
        },
        codespan({ text }) {
            return `<code>${writtenInCode(escapeHtml(text))}</code>`
        },
        // A task's box is drawn shut: a text that may be changed opens its boxes once drawn
        // (see `wakeControls`), and a click rewrites the text rather than ticking the box.
        checkbox({ checked }) {
            return `<input type="checkbox" class="ov-task" data-task-index="${tasksDrawn++}" aria-label="Done"${checked ? ' checked' : ''} disabled> `
        },
        listitem({ tokens, task, checked }) {
            const text = this.parser.parse(tokens)
            // A selector's option and a vote's are numbered once the whole text is drawn (see
            // `wakeControls`): this runs on an item after the items nested in it.
            const choice = task ? null : DRAWN_CHOICE.exec(text)
            if (choice) {
                const chosen = choice[2] !== ' '
                const radio = `<input type="radio" class="ov-choice" aria-label="Choose"${chosen ? ' checked' : ''} disabled> `
                return `<li class="ov-choice-item${chosen ? ' chosen' : ''}">${drawnWithControl(text, choice, radio, 'ov-choice-text')}</li>\n`
            }
            const vote = task ? null : DRAWN_VOTE.exec(text)
            if (vote) {
                const count = Number(vote[2]) || 0
                const button = `<button type="button" class="ov-vote" aria-label="Vote" disabled>+<span class="ov-vote-count">${count}</span></button> `
                return `<li class="ov-vote-item">${drawnWithControl(text, vote, button, 'ov-vote-text')}</li>\n`
            }
            if (!task) return `<li>${text}</li>\n`
            const done = checked ? ' done' : ''
            // A tight item's words follow its box directly; a loose one's are its first paragraph.
            const box = /^<input [^>]*class="ov-task"[^>]*> ?/.exec(text)
            if (!box) return `<li class="ov-task-item${done}">${text}</li>\n`
            const rest = text.slice(box[0].length)
            const block = rest.search(TASK_BODY_BLOCK)
            const words = block < 0 ? rest : rest.slice(0, block)
            const after = block < 0 ? '' : rest.slice(block)
            return `<li class="ov-task-item${done}">${box[0]}<span class="ov-task-text">${words}</span>${after}</li>\n`
        },
    },
})

// A fenced block is coloured as the language named after its fence, or as the one it looks most
// like when none is named; ```text keeps it plain. Only these languages can be, to keep what is
// fetched for it small, and a name none of them answers to draws the block plain.
const CODE_LANGUAGES = new Set(('bash sh zsh c h cpp cc c++ h++ hpp hh hxx cxx csharp cs c# css diff ' +
    'patch glsl ini toml javascript js jsx mjs cjs json jsonc json5 markdown md mkdown mkd ' +
    'powershell pwsh ps ps1 python py gyp ipython rust rs sql typescript ts tsx mts cts xml html ' +
    'xhtml rss atom xjb xsd xsl plist wsf svg yaml yml').split(' '))
// Guessing reads the block once per language, so a long one is left plain rather than slow the page.
const GUESSED_CODE_LIMIT = 20000
const takesColours = (text, lang) =>
    lang ? CODE_LANGUAGES.has(lang.toLowerCase()) : text.length <= GUESSED_CODE_LIMIT

const codeColours = partOnDemand(() => import('./code_colours.js'))
/// Fetches what colours code, for whoever has to have it before drawing some.
const loadCodeColours = () => codeColours.load()

markdown.use(markedHighlight({
    langPrefix: 'hljs language-',
    emptyLangClass: 'hljs',
    // Plain while there is nothing to colour it with: see `colourWaitingCode`.
    highlight(code, lang) {
        const text = writtenColours(writtenIcons(code))
        return codeColours.now && takesColours(text, lang)
            ? codeColours.now.colouredCode(text, lang)
            : escapeHtml(text)
    },
}))

/// Colours the blocks of code of a drawn text that were drawn before the page had what colours
/// them, once it has. Colours, weight and slant are all that change, so nothing moves; a page that
/// cannot fetch it leaves them plain.
const colourWaitingCode = (element) => {
    if (codeColours.now || !element || !element.querySelectorAll) return
    const waiting = []
    for (const code of element.querySelectorAll('pre code.hljs')) {
        const named = /(?:^|\s)language-(\S+)/.exec(code.className)
        const lang = named ? named[1] : ''
        if (takesColours(code.textContent, lang)) waiting.push([code, lang])
    }
    if (!waiting.length) return
    loadCodeColours().then(({ colouredCode }) => {
        for (const [code, lang] of waiting) code.innerHTML = colouredCode(code.textContent, lang)
    }).catch((e) => console.warn('Code is left without its colours:', e))
}

/// A vocabulary entry's name, as the HTML its chip holds: inline markdown - bold, italic,
/// strikethrough, code, colours and icons - under the same rule for raw HTML as a text field's. A
/// link is drawn as its text, since a press on a chip is the chip's, and an image as its alt.
const chipMarkdown = new Marked({
    renderer: {
        html({ text: html }) {
            return INLINE_COLOR.test(html.trim()) ? html : escapeHtml(html)
        },
        link(token) {
            return linkWords(this.parser, token)
        },
        image({ text }) {
            return escapeHtml(text)
        },
        codespan({ text }) {
            return `<code>${writtenInCode(escapeHtml(text))}</code>`
        },
    },
})
const nameHtml = (name) =>
    drawColourMarks(drawIconMarks(chipMarkdown.parseInline(markColourTags(markIcons(String(name ?? ''))))))
/// Whether a name holds anything inline markdown reads. One that does not is drawn as plain text
/// with its icons, as a name always was.
const NAME_MARKUP = /[*_~`\\]|<(?:color|motion)=/

/// The field an entry of a keyed list is known by, looked for through the unnamed divs that lay
/// the entry out, as the server looks for it.
const keyFieldOf = (entry, name) => {
    for (const child of (entry && Array.isArray(entry.children) ? entry.children : [])) {
        if (!child) continue
        if (child.name === name) return child
        if (child.is_hierarchy_transparent && !child.name) {
            const inside = keyFieldOf(child, name)
            if (inside) return inside
        }
    }
    return null
}

/// A key field's value as the server writes the key - the worked-out value first - or null when
/// the page cannot be sure it would: a float, whose digits the two may write differently, or
/// nothing there.
const keyTextOf = (field) => {
    if (!field || !field.parameters) return null
    const said = field.parameters._computed_value ?? field.parameters.value
    const kind = kindOf(field)
    if (typeof said === 'string') return said
    if (typeof said === 'boolean') return String(said)
    if (typeof said === 'number') return kind === 'int' && Number.isInteger(said) ? String(said) : null
    if (!said || typeof said !== 'object') return null
    for (const k of ['String', 'Date', 'Timestamp', 'Integer', 'Boolean']) {
        if (said[k] !== undefined && said[k] !== null) return String(said[k])
    }
    return null
}

/// A key written into a step of an address, `[key]`: what would end the step or start another
/// escaped with a backslash, as the specification says.
const escapeKey = (key) => String(key).replace(/[\\/\[\]]/g, (c) => `\\${c}`)

export {
    DEBUG_MODE, refusalIn, failureIn, wentUnanswered, notSaved, floatOf, escapeHtml, COLOR_VALUE, ICON_IN_TEXT, CHIP_IN_TEXT,
    CHIP_IN_HTML, MAY_HOLD_A_CHIP, PICKER_FINDS_FROM, PICKER_SHOWS, raiseToTopLayer, CANVAS_MIN_SIZE,
    gridColumnLetters, gridCellPlace, gridPlaceIn, DAY_MS, calendarDay, calendarWeekday, packLanes,
    WEEKDAY_NAMES, WEEK_DAYS, MONTH_NAMES, CALENDAR_LAYOUTS, BUTTON_HOVERS, BACKDROP_MOTIONS,
    SPARKLE_COUNT, SPARKLE_MOST, MOTIONS_ONCE, MOTIONS_LOOPING, EASED_PROPERTIES, easeDuration,
    easedValues, HOLD_STYLES, HOLD_DOTS, BURST_DOTS, BUTTON_STYLES, THEME_KINDS, KINDS_HOLDING,
    THEME_WORDS, LIBRARY_ICON, iconParts, panesOpen, drawingFor, setDrawingFor, askFor,
    backdropIconText, sparkleSources, sparkleSignature, paintable, themeFonts, documentImageAddress,
    showDocumentImage, documentAudioAddress, audioPlayerHtml, SOUND_REQUESTED, SOUND_STOPS_AT,
    SOUND_BITS_PER_SECOND, megabytes, restartMarkdownCounts, iconAttributes, markIcons,
    drawIconMarks, writtenInTags, markColourTags, drawColourMarks, markdown,
    CODE_LANGUAGES, loadCodeColours, colourWaitingCode, nameHtml, NAME_MARKUP, keyFieldOf, keyTextOf,
    escapeKey
}
