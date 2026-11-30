import { PROFILE, profiled } from './profile.js'
// Debug UI is disabled unless explicitly enabled via ?debug=1 (localStorage flag ignored)
const DEBUG_MODE = (() => {
    try {
        const qs = typeof window !== 'undefined' && window.location && typeof window.location.search === 'string' ? window.location.search : ''
        return !!(qs && qs.includes('debug=1'))
    } catch { return false }
})();

// Import marked for markdown rendering
import { Marked } from 'marked';
import { markedHighlight } from 'marked-highlight'
import hljs from 'highlight.js/lib/core'
import bashLanguage from 'highlight.js/lib/languages/bash'
import cLanguage from 'highlight.js/lib/languages/c'
import cppLanguage from 'highlight.js/lib/languages/cpp'
import csharpLanguage from 'highlight.js/lib/languages/csharp'
import cssLanguage from 'highlight.js/lib/languages/css'
import diffLanguage from 'highlight.js/lib/languages/diff'
import glslLanguage from 'highlight.js/lib/languages/glsl'
import iniLanguage from 'highlight.js/lib/languages/ini'
import javascriptLanguage from 'highlight.js/lib/languages/javascript'
import jsonLanguage from 'highlight.js/lib/languages/json'
import markdownLanguage from 'highlight.js/lib/languages/markdown'
import plaintextLanguage from 'highlight.js/lib/languages/plaintext'
import powershellLanguage from 'highlight.js/lib/languages/powershell'
import pythonLanguage from 'highlight.js/lib/languages/python'
import rustLanguage from 'highlight.js/lib/languages/rust'
import sqlLanguage from 'highlight.js/lib/languages/sql'
import typescriptLanguage from 'highlight.js/lib/languages/typescript'
import xmlLanguage from 'highlight.js/lib/languages/xml'
import yamlLanguage from 'highlight.js/lib/languages/yaml'
import { invoke } from '@tauri-apps/api/core'
import { runCall } from './calls.js'
import { isStubTab, stubsIn, rememberWholeTab } from './tab_stubs.js'
import { TEXT_COMMANDS } from './text_commands.js'

// The sentence a press the document refused gave - see `refuse` - or null for anything else that
// went wrong. The desktop app hands the error over as serde writes it, `{ Refused: "..." }`, and
// the browser's bridge puts the server's `refused` on the Error it throws.
function refusalIn(e) {
    if (!e || typeof e !== 'object') return null
    if (typeof e.Refused === 'string') return e.Refused
    if (typeof e.refused === 'string') return e.refused
    return null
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

/// Whether a node is only layout: a div with no name of its own, or a name that is only its type
/// said twice. No path names it, so what it holds belongs to its parent's level - the engine's
/// `addressing::is_wrapper`.
export const isWrapperNode = (node) => !!(node && node.is_hierarchy_transparent === true
    && (!node.name
        || String(node.name).toLowerCase()
           === String(node.node_type || node.type || '').toLowerCase()))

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
const appDrawing = () => drawingFor || (typeof window !== 'undefined' ? window.app : null)
const askFor = (app, ...command) => (app && typeof app.ask === 'function' ? app.ask(...command) : invoke(...command))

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
// A single line break inside a paragraph is a <br>, not a newline the page keeps with pre-wrap: pre-wrap
// also kept the newlines marked puts between block tags, each a blank line of its own.
const markdown = new Marked({
    breaks: true,
    renderer: {
        html(html, block) {
            if (!block && INLINE_COLOR.test(html.trim())) return html
            return block ? `<p>${escapeHtml(html)}</p>` : escapeHtml(html)
        },
        link(href, title, text) {
            if (!safeUrl(href)) return text
            return `<a href="${escapeHtml(href)}"${title ? ` title="${escapeHtml(title)}"` : ''}>${text}</a>`
        },
        image(href, title, text) {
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
        codespan(text) {
            return `<code>${writtenInCode(text)}</code>`
        },
        // A task's box is drawn shut: a text that may be changed opens its boxes once drawn
        // (see `wakeControls`), and a click rewrites the text rather than ticking the box.
        checkbox(checked) {
            return `<input type="checkbox" class="ov-task" data-task-index="${tasksDrawn++}" aria-label="Done"${checked ? ' checked' : ''} disabled>`
        },
        listitem(text, task, checked) {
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
// like when none is named; ```text keeps it plain. Only the languages below are bundled, to keep
// the page small, and a name none of them answers to draws the block plain.
for (const [name, language] of Object.entries({
    bash: bashLanguage, c: cLanguage, cpp: cppLanguage, csharp: csharpLanguage, css: cssLanguage,
    diff: diffLanguage, glsl: glslLanguage, ini: iniLanguage, javascript: javascriptLanguage,
    json: jsonLanguage, markdown: markdownLanguage, plaintext: plaintextLanguage,
    powershell: powershellLanguage, python: pythonLanguage, rust: rustLanguage, sql: sqlLanguage,
    typescript: typescriptLanguage, xml: xmlLanguage, yaml: yamlLanguage,
})) hljs.registerLanguage(name, language)
// Guessing reads the block once per language, so a long one is left plain rather than slow the page.
const GUESSED_CODE_LIMIT = 20000
markdown.use(markedHighlight({
    langPrefix: 'hljs language-',
    emptyLangClass: 'hljs',
    highlight(code, lang) {
        const text = writtenColours(writtenIcons(code))
        if (lang) {
            return hljs.getLanguage(lang)
                ? hljs.highlight(text, { language: lang, ignoreIllegals: true }).value
                : escapeHtml(text)
        }
        return text.length > GUESSED_CODE_LIMIT ? escapeHtml(text) : hljs.highlightAuto(text).value
    },
}))

/// A vocabulary entry's name, as the HTML its chip holds: inline markdown - bold, italic,
/// strikethrough, code, colours and icons - under the same rule for raw HTML as a text field's. A
/// link is drawn as its text, since a press on a chip is the chip's, and an image as its alt.
const chipMarkdown = new Marked({
    renderer: {
        html(html) {
            return INLINE_COLOR.test(html.trim()) ? html : escapeHtml(html)
        },
        link(href, title, text) {
            return text
        },
        image(href, title, text) {
            return escapeHtml(text)
        },
        codespan(text) {
            return `<code>${writtenInCode(text)}</code>`
        },
    },
})
const nameHtml = (name) =>
    drawColourMarks(drawIconMarks(chipMarkdown.parseInline(markColourTags(markIcons(String(name ?? ''))))))
/// Whether a name holds anything inline markdown reads. One that does not is drawn as plain text
/// with its icons, as a name always was.
const NAME_MARKUP = /[*_~`\\]|<(?:color|motion)=/

/// A chip's name as plain text, for places that can only hold text: what it shows, its marks gone.
export const nameAsText = (name) => {
    const s = String(name ?? '')
    if (!NAME_MARKUP.test(s)) return textWithoutIcons(s)
    const holder = document.createElement('span')
    holder.innerHTML = nameHtml(s.replace(CHIP_IN_TEXT, '$2'))
    return holder.textContent.replace(/\s+/g, ' ').trim()
}

/// The chip mark being typed where the caret is, as `{ mark, query, start, end }`: a mark at the
/// start of the text or after whitespace or `(`, with at least one character after it that is
/// no whitespace, `<` or `>`. `start` is where the mark is and `end` where the word it begins
/// ends, so a word the caret is in the middle of is taken whole. Null when none is: a heading's
/// `# `, a lone `@`, and a `<#key>` already written all have none.
export const chipMarkAtCaret = (text, caret) => {
    const s = String(text ?? '')
    const before = /(^|[\s(])([#@$:%~^+])([^\s<>]+)$/.exec(s.slice(0, caret))
    if (!before) return null
    const after = /^[^\s<>]*/.exec(s.slice(caret))[0]
    const start = caret - before[2].length - before[3].length
    return { mark: before[2], query: before[3], start, end: caret + after.length }
}

/// The keys of a vocabulary that answer what was typed after a mark, best first: keys that begin
/// with it, then keys, names and hover texts that hold it anywhere - each group in the
/// vocabulary's own order, and only entries it offers - or, with `every`, the entries of all its
/// lists, as a mention in text may name anything the document knows.
export const vocabularyMatches = (vocabulary, query, limit = 20, every = false) => {
    const q = String(query ?? '').toLowerCase()
    const first = []
    const then = []
    for (const [key, known] of vocabulary || []) {
        if (!every && known && known.offered === false) continue
        const k = String(key).toLowerCase()
        if (k.startsWith(q)) first.push(key)
        else if (k.includes(q)
            || nameAsText(known?.name).toLowerCase().includes(q)
            || String(known?.hover ?? '').toLowerCase().includes(q)) then.push(key)
        if (first.length >= limit) break
    }
    return [...first, ...then].slice(0, limit)
}

/// Replaces `from` to `to` of what `textarea` holds with `insert`, and selects `selFrom` to
/// `selTo` of the text it leaves: an edit as the commands of `text_commands.js` answer it.
/// Through the browser's own typing where it has it, so that one undo takes the edit back; that
/// says `input` itself, as the fallback has to, so a draft is kept either way.
export const replaceInTextarea = (textarea, { from, to, insert, selFrom, selTo }) => {
    const was = textarea.value
    const wanted = was.slice(0, from) + insert + was.slice(to)
    textarea.focus()
    textarea.setSelectionRange(from, to)
    let done = false
    if (was.slice(from, to) !== insert) {
        try {
            done = typeof document.execCommand === 'function' &&
                document.execCommand(insert ? 'insertText' : 'delete', false, insert)
        } catch (_) { done = false }
        if (!done || textarea.value !== wanted) {
            if (textarea.value === was) textarea.setRangeText(insert, from, to, 'end')
            else textarea.value = wanted
            textarea.dispatchEvent(new Event('input', { bubbles: true }))
        }
    }
    textarea.setSelectionRange(selFrom, selTo)
}

/// Runs one of TEXT_COMMANDS on the selection of `editor`, a textarea or a `TextSurface`.
const runTextCommand = (editor, command) => {
    if (!editor || editor.readOnly || editor.disabled) return
    replaceIn(editor, command.run(editor.value, editor.selectionStart, editor.selectionEnd))
}

/// An edit as `replaceInTextarea` takes it, made in a textarea or in a `TextSurface`.
const replaceIn = (editor, edit) => {
    if (typeof editor.replace === 'function') editor.replace(edit)
    else replaceInTextarea(editor, edit)
}

/// Where the caret of a textarea is, in pixels from the textarea's top left as it is scrolled:
/// a copy of the textarea's text up to the caret, laid out as the textarea lays it out, and a
/// marker at its end.
const caretPlaceIn = (textarea) => {
    const mirror = document.createElement('div')
    const style = window.getComputedStyle(textarea)
    for (const p of ['boxSizing', 'width', 'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft',
        'borderTopWidth', 'borderRightWidth', 'borderBottomWidth', 'borderLeftWidth', 'fontFamily',
        'fontSize', 'fontWeight', 'fontStyle', 'letterSpacing', 'lineHeight', 'tabSize', 'textTransform',
        'wordSpacing', 'textIndent']) mirror.style[p] = style[p]
    Object.assign(mirror.style, {
        position: 'absolute', visibility: 'hidden', top: '0', left: '-9999px',
        whiteSpace: 'pre-wrap', overflowWrap: 'break-word', borderStyle: 'solid',
    })
    mirror.textContent = textarea.value.slice(0, textarea.selectionStart)
    const marker = document.createElement('span')
    marker.textContent = '​'
    mirror.appendChild(marker)
    document.body.appendChild(mirror)
    const place = {
        left: marker.offsetLeft - textarea.scrollLeft,
        top: marker.offsetTop - textarea.scrollTop,
        height: marker.offsetHeight || parseFloat(style.lineHeight) || 16,
    }
    mirror.remove()
    return place
}

/// Where the text editor's view is kept in the browser: `formatted` or `source`.
export const TEXT_VIEW_MEMORY = 'overseer.textEditor.view'

/// Which view the text editor opens in: the one last used, else the formatted one.
export const textViewWanted = () => {
    try { return localStorage.getItem(TEXT_VIEW_MEMORY) === 'source' ? 'source' : 'formatted' } catch (_) { return 'formatted' }
}

let textViewModule = null
/// The formatted view's code, loaded the first time it is wanted.
const loadTextView = () => {
    if (!textViewModule) textViewModule = import('./text_view.js').catch((e) => { textViewModule = null; throw e })
    return textViewModule
}

// Where each kind of event a helper listens for is heard in the formatted view. Keys and what
// lands in it are heard before CodeMirror's own handling, as a textarea's listeners are before
// its default, so a listener that prevents the default keeps it from CodeMirror as well.
const HEARD_BEFORE_THE_VIEW = new Set(['keydown', 'paste', 'drop', 'dragover'])
const HEARD_ON_THE_TEXT = new Set(['keyup', 'mouseup', 'click', 'blur', 'focus'])

/// The text being edited, whichever of the editor's two views shows it: the textarea of the
/// source, or the formatted view over it. It answers what the editor's helpers - the drop-down
/// of marks, the draft, files pasted or recorded, the toolbar - ask of a textarea: its value and
/// selection, edits, focus, where the caret is, and its events. In the source it is the textarea
/// itself; in the formatted view the textarea is hidden and left behind, and the text it had is
/// given back to it when the view closes.
export class TextSurface {
    /// `drawing` is what the formatted view draws Overseer's marks with - see `createTextView`.
    constructor(textarea, given = textarea.value, drawing = {}) {
        this.textarea = textarea
        this.drawing = drawing || {}
        // The text as it was given, which a textarea holds with its line breaks made `\n`: the
        // formatted view starts from it while the textarea still holds the same, so that a text
        // written with `\r\n` is given back so.
        this.given = String(given ?? '')
        this.view = null
        this.listeners = []
        textarea.textSurface = this
    }

    get element() { return this.view ? this.view.dom : this.textarea }
    get formatted() { return !!this.view }
    // What the helpers read and count places in, with its line breaks as `\n`, as a textarea's.
    get value() { return this.view ? this.view.state.doc.toString() : this.textarea.value }
    /// The text to save: in the formatted view, with the line breaks it was given.
    get text() { return this.view ? this.view.state.sliceDoc() : this.textarea.value }
    set value(text) {
        if (!this.view) { this.textarea.value = text; return }
        this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length, insert: String(text) } })
    }
    get selectionStart() { return this.view ? this.view.state.selection.main.from : this.textarea.selectionStart }
    get selectionEnd() { return this.view ? this.view.state.selection.main.to : this.textarea.selectionEnd }
    get dataset() { return this.textarea.dataset }
    get isConnected() { return this.textarea.isConnected }
    get parentNode() { return this.textarea.parentNode }
    get parentElement() { return this.textarea.parentElement }
    get readOnly() { return this.textarea.readOnly }
    get disabled() { return this.textarea.disabled }
    closest(selector) { return this.textarea.closest(selector) }
    insertAdjacentElement(where, element) { return this.element.insertAdjacentElement(where, element) }
    getBoundingClientRect() { return this.element.getBoundingClientRect() }

    focus() { (this.view || this.textarea).focus() }

    setSelectionRange(from, to) {
        if (!this.view) { this.textarea.setSelectionRange(from, to); return }
        const length = this.view.state.doc.length
        const at = (n) => Math.min(Math.max(n, 0), length)
        this.view.dispatch({ selection: { anchor: at(from), head: at(to) } })
    }

    /// An edit as the toolbar's commands answer it, as one undo step of whichever view is open.
    replace({ from, to, insert, selFrom, selTo }) {
        if (!this.view) { replaceInTextarea(this.textarea, { from, to, insert, selFrom, selTo }); return }
        this.view.focus()
        this.view.dispatch({
            changes: { from, to, insert },
            selection: { anchor: selFrom, head: selTo },
            scrollIntoView: true,
            userEvent: 'input',
        })
    }

    /// A textarea's `setRangeText`, as files kept into the text use it.
    setRangeText(text, from, to, mode = 'preserve') {
        if (!this.view) { this.textarea.setRangeText(text, from, to, mode); return }
        const end = from + text.length
        const sel = mode === 'end' ? [end, end] : mode === 'select' ? [from, end] : [this.selectionStart, this.selectionEnd]
        this.view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: sel[0], head: sel[1] } })
    }

    /// Where the caret is, in pixels from the top left of the view that shows it.
    caretRect() {
        if (!this.view) return caretPlaceIn(this.textarea)
        const box = this.view.dom.getBoundingClientRect()
        const at = this.view.coordsAtPos(this.view.state.selection.main.head)
        if (!at) throw new Error('no caret drawn')
        return { left: at.left - box.left, top: at.top - box.top, height: at.bottom - at.top }
    }

    addEventListener(type, listener, options) {
        const entry = { type, listener, options, attached: null }
        this.listeners.push(entry)
        this.textarea.addEventListener(type, listener, options)
        if (this.view) this.hearInView(entry)
    }

    removeEventListener(type, listener, options) {
        this.textarea.removeEventListener(type, listener, options)
        const i = this.listeners.findIndex((e) => e.type === type && e.listener === listener)
        if (i === -1) return
        const [entry] = this.listeners.splice(i, 1)
        if (entry.attached) entry.attached()
    }

    /// An event said to the text: to the textarea in the source, and in the formatted view to
    /// whatever listens for it - an `input` after a change made from outside, as a textarea's
    /// listeners hear one dispatched on it.
    dispatchEvent(event) {
        if (!this.view) return this.textarea.dispatchEvent(event)
        this.say(event.type, event)
        return !event.defaultPrevented
    }

    say(type, event = new Event(type, { bubbles: true })) {
        for (const entry of this.listeners.slice()) {
            if (entry.type === type) entry.listener.call(this, event)
        }
    }

    hearInView(entry) {
        const { type, listener } = entry
        if (type === 'input' || type === 'select') return
        if (type === 'scroll') {
            const target = this.view.scrollDOM
            target.addEventListener('scroll', listener)
            entry.attached = () => target.removeEventListener('scroll', listener)
            return
        }
        if (HEARD_BEFORE_THE_VIEW.has(type)) {
            const target = this.view.dom
            const heard = (e) => {
                listener.call(this, e)
                if (e.defaultPrevented) e.stopPropagation()
            }
            target.addEventListener(type, heard, true)
            entry.attached = () => target.removeEventListener(type, heard, true)
            return
        }
        if (HEARD_ON_THE_TEXT.has(type)) {
            const target = this.view.contentDOM
            target.addEventListener(type, listener)
            entry.attached = () => target.removeEventListener(type, listener)
        }
    }

    /// Opens the formatted view in place of the textarea, with its text and selection. Answers
    /// whether it opened: its code may fail to load, and then the source stays.
    async useFormatted() {
        if (this.view) return true
        const { createTextView } = await loadTextView()
        if (this.view || !this.textarea.isConnected) return !!this.view
        const holder = document.createElement('div')
        holder.className = 'markdown-formatted'
        // As wide as the textarea it takes the place of: the editor sizes itself to what is in
        // it, and the view's long lines would widen it, its short ones narrow it.
        if (this.textarea.offsetWidth) holder.style.width = `${this.textarea.offsetWidth}px`
        this.textarea.insertAdjacentElement('afterend', holder)
        const hadFocus = document.activeElement === this.textarea
        // Hidden as the textarea was, should Preview have opened while the view was loading.
        if (this.textarea.style.display === 'none') holder.style.display = 'none'
        let text = this.textarea.value
        const selFrom = this.textarea.selectionStart
        const selTo = this.textarea.selectionEnd
        // A line break is one place in the view as in the textarea, whichever it is written as,
        // so the selection is the same in either.
        if (text !== this.given && text === this.given.replace(/\r\n?/g, '\n')) text = this.given
        this.view = createTextView({
            parent: holder,
            text,
            selFrom,
            selTo,
            changed: () => this.say('input'),
            selected: () => this.say('select'),
            drawMark: this.drawing.drawMark || null,
            pressControl: this.drawing.pressControl || null,
        })
        this.holder = holder
        this.textarea.style.display = 'none'
        for (const entry of this.listeners) this.hearInView(entry)
        if (hadFocus) this.view.focus()
        return true
    }

    /// Closes the formatted view and gives its text and selection back to the textarea.
    useSource() {
        if (!this.view) return
        const { value, selectionStart, selectionEnd } = this
        const hadFocus = this.view.hasFocus
        for (const entry of this.listeners) {
            if (entry.attached) entry.attached()
            entry.attached = null
        }
        this.view.destroy()
        this.view = null
        this.holder.remove()
        this.holder = null
        this.textarea.style.display = ''
        if (this.textarea.value !== value) this.textarea.value = value
        this.textarea.setSelectionRange(selectionStart, selectionEnd)
        if (hadFocus) this.textarea.focus()
    }

    /// Shows or hides whichever view is open, as Preview does.
    show(shown) {
        if (this.view) this.holder.style.display = shown ? '' : 'none'
        else this.textarea.style.display = shown ? 'block' : 'none'
    }

    close() {
        if (this.view) {
            this.view.destroy()
            this.view = null
        }
    }
}

/// The editor of a text opened in `container`: its `TextSurface`, else its textarea.
export const textEditorIn = (container) => {
    const textarea = container && container.querySelector('textarea')
    return (textarea && textarea.textSurface) || textarea
}

// Import Chart.js for chart visualization
import {
    Chart,
    CategoryScale,
    LinearScale,
    PointElement,
    LineElement,
    LineController,
    ArcElement,
    PieController,
    DoughnutController,
    BarElement,
    BarController,
    Title,
    Tooltip,
    Legend
} from 'chart.js';

// Register Chart.js components
Chart.register(
    CategoryScale,
    LinearScale,
    PointElement,
    LineElement,
    LineController,
    // A chart that says `kind="pie"` draws slices instead of a line. Chart.js only knows the
    // controllers that are registered, and an unregistered one fails at draw time rather than
    // at configuration - so these belong here even though most charts are lines.
    ArcElement,
    PieController,
    DoughnutController,
    // A chart that says `kind="bar"` draws its figures against a limit each - see the branch
    // in `createChartElement`. Same reason these are listed: unregistered fails at draw time.
    BarElement,
    BarController,
    Title,
    Tooltip,
    Legend
);

export class OverseerRenderer {
    /** What a field is given when the document asks for nothing. */
    static FIELD_PADDING = '4px 6px'
    static VALUE_MIN_HEIGHT = '20px'

    /**
     * The page's own document by default: drawn into `#content-display` and `#tab-container`, for
     * `window.app`, with its theme on the page's root. A pane - the drawer's document - gives its
     * own: the app that holds its document, the element it is drawn in, which is also where its
     * theme goes, and the two inside it. See `pane.js`.
     */
    constructor(pane = null) {
        this._app = pane ? pane.app : null
        this.paneRoot = pane ? pane.root : null
        this.contentDisplay = pane ? pane.content : document.getElementById('content-display')
        this.tabContainer = pane ? pane.tabs : document.getElementById('tab-container')
        // Track live intervals so we can clear them on each full re-render
        this._liveIntervals = new Set()
        // Track newly materialized targets so updates apply to the exact node, not a loosely-resolved path
    // Default top-level mutability: disabled by default (can be enabled per-node via mutable=true or inherited)
    this._defaultTopLevelMutable = false
    // Set for a document shared with whoever is looking only to read - see `getEffectiveMutableMode`.
    this.readOnly = false
    // The username of whoever is signed in, which a signed click writes - see `pressTextControl`.
    this.viewer = ''
        // What is typed into textboxes, by path - see `createTextboxElement`.
        this._typed = new Map()
        // Which of those keys are secret boxes, which no press sends - see `typedText`.
        this._secret = new Set()
        // What the textboxes that narrow a list hold, by the box's path - see `createNarrowingBox`.
        this._narrowings = new Map()
    }

    /// The app whose document this draws: its pane's, else the page's.
    get app() {
        return this._app || (typeof window !== 'undefined' ? window.app : null)
    }

    /// A command about this document, through its app's channel - see `OverseerApp.ask`.
    ask(...command) {
        return askFor(this.app, ...command)
    }

    /// The elements this document drew that match a selector: inside its pane, or - for the page's
    /// own document - anywhere on the page but inside a pane. Two documents can have nodes at the
    /// same path, and the same uids; neither may find the other's.
    scopedAll(selector) {
        if (this.paneRoot) return this.paneRoot.querySelectorAll(selector)
        const all = document.querySelectorAll(selector)
        if (panesOpen === 0) return all
        return Array.from(all).filter((el) => !el.closest(`.${PANE_CLASS}`))
    }

    scopedOne(selector) {
        if (this.paneRoot) return this.paneRoot.querySelector(selector)
        if (panesOpen === 0) return document.querySelector(selector)
        return this.scopedAll(selector)[0] || null
    }

    /// Where the document's own top writes its theme: the pane, or the page's root.
    styleTop() {
        if (this.paneRoot) return this.paneRoot
        return typeof document !== 'undefined' ? document.documentElement : null
    }

    /// Something drawn with what it reads of its document's file - icons and images beside it -
    /// read from this one's, and asked for through its channel.
    drawingHere(draw) {
        const was = drawingFor
        drawingFor = this.app
        try { return draw() } finally { drawingFor = was }
    }

    // Compute effective mutability mode at a specific path within a provided document tree.
    // Returns one of: 'true' | 'false' | 'guarded'. Falls back to top-level default when unspecified.
    _computeEffectiveMutableAtPath(doc, pathArr) {
        const parseMode = (v) => {
            if (v === null || v === undefined) return 'inherited'
            if (typeof v === 'boolean') return v ? 'true' : 'false'
            const s = String(v).toLowerCase().trim()
            if (s === 'true') return 'true'
            if (s === 'false') return 'false'
            if (s === 'guarded') return 'guarded'
            if (s === 'inherit' || s === 'inherited') return 'inherited'
            return 'inherited'
        }
        const readMutableParam = (n) => this._readMutableParam(n)
        try {
            if (!doc || !Array.isArray(pathArr) || pathArr.length === 0) {
                return this._defaultTopLevelMutable ? 'true' : 'false'
            }
            // Build ancestor chain from deepest to root
            const ancestors = []
            for (let i = pathArr.length; i >= 1; i--) {
                const sub = pathArr.slice(0, i)
                const n = this.findNodeByPath(doc, sub)
                if (n) ancestors.push(n)
            }
            for (const anc of ancestors) {
                const raw = readMutableParam(anc)
                const mode = parseMode(raw)
                if (mode !== 'inherited') return mode
            }
            return this._defaultTopLevelMutable ? 'true' : 'false'
        } catch(_) {
            return this._defaultTopLevelMutable ? 'true' : 'false'
        }
    }

    // Tag value changes that came from backend actions for nodes that are mutable=guarded so they won’t persist on save.
    // This function walks the new document and compares against the old document by canonical path (name + ordinal).
    _tagGuardedChangesAfterBackendUpdate(oldDoc, newDoc) {
        try {
            if (!oldDoc || !newDoc) return
            const deepClone = (obj) => {
                try { if (typeof structuredClone === 'function') return structuredClone(obj) } catch(_) {}
                try { return JSON.parse(JSON.stringify(obj)) } catch(_) { return obj }
            }
            const valuesEqual = (a, b) => {
                try { return this.app?.valuesEqual ? this.app.valuesEqual(a, b) : JSON.stringify(a) === JSON.stringify(b) } catch(_) { return false }
            }
            const walk = (node, parent, pathArr) => {
                if (!node || typeof node !== 'object') return
                // A wrapper holds no value and is reached by its owner's path, so only what it
                // holds is compared.
                if (this.isWrapperNode(node)) {
                    for (const ch of node.children || []) {
                        if (ch && typeof ch === 'object') walk(ch, node, this.childPathFor(node, ch, pathArr))
                    }
                    return
                }
                const p = node.parameters || {}
                const oldNode = this.findNodeByPath(oldDoc, pathArr)
                const oldVal = oldNode && oldNode.parameters ? oldNode.parameters.value : undefined
                const newVal = p ? p.value : undefined
                // Determine effective mutability at this path using the NEW doc
                const mode = this._computeEffectiveMutableAtPath(newDoc, pathArr)
                if (mode === 'guarded') {
                    const changed = !valuesEqual(oldVal, newVal)
                    if (!oldNode) {
                        // Newly created node (e.g., new override) under guarded scope
                        if (!node.parameters) node.parameters = {}
                        node.parameters._guarded_edit = { Boolean: true }
                        node.parameters._guarded_was_new_override = { Boolean: true }
                    } else if (changed) {
                        if (!node.parameters) node.parameters = {}
                        node.parameters._guarded_edit = { Boolean: true }
                        // The value to restore on save is the one the document was authored
                        // with, not the one from just before the latest change. Capturing
                        // `oldVal` unconditionally makes each change overwrite the last
                        // capture, so a second edit records the first edit's value as the
                        // "original" - navigate two days and the document saves the day in
                        // between. Once captured, it must not be recaptured.
                        const alreadyCaptured = oldNode.parameters
                            ? oldNode.parameters._guarded_original_value
                            : undefined
                        if (alreadyCaptured !== undefined) {
                            try { node.parameters._guarded_original_value = deepClone(alreadyCaptured) } catch(_) { node.parameters._guarded_original_value = alreadyCaptured }
                        } else if (node.parameters._guarded_original_value === undefined) {
                            if (oldVal === undefined) {
                                node.parameters._guarded_was_new_override = { Boolean: true }
                            } else {
                                try { node.parameters._guarded_original_value = deepClone(oldVal) } catch(_) { node.parameters._guarded_original_value = oldVal }
                            }
                        }
                        // Carry a new-override marker forward too, for the same reason.
                        try {
                            const wasNew = oldNode.parameters && oldNode.parameters._guarded_was_new_override
                            if (wasNew !== undefined && node.parameters._guarded_was_new_override === undefined) {
                                node.parameters._guarded_was_new_override = deepClone(wasNew)
                            }
                        } catch(_) { /* non-fatal */ }
                    }
                }
                // Recurse with the paths the page draws and finds by: a wrapper adds no step, and
                // a repeated name is numbered across the level it shares with its namesakes.
                if (Array.isArray(node.children)) {
                    for (const ch of node.children) {
                        if (!ch || typeof ch !== 'object') continue
                        walk(ch, node, this.childPathFor(node, ch, pathArr))
                    }
                }
            }
            // Root(s)
            const rootsNew = Array.isArray(newDoc) ? newDoc : [newDoc]
            for (let i = 0; i < rootsNew.length; i++) {
                const r = rootsNew[i]
                if (!r) continue
                walk(r, null, [r.name || r.node_type || r.type || 'root'])
            }
        } catch(_) { /* best-effort tagging */ }
    }

    // Resolve effective mutability mode for a node: 'true' | 'false' | 'guarded'
    // Parameter forms supported: boolean true/false, string 'true'|'false'|'inherited'|'guarded'
    // Inheritance walks up parent chain using node.__overseer_path or nearest DOM data-path.
    _parseMutableMode(v) {
        if (v === null || v === undefined) return 'inherited'
        if (typeof v === 'boolean') return v ? 'true' : 'false'
        const s = String(v).toLowerCase().trim()
        if (s === 'true') return 'true'
        if (s === 'false') return 'false'
        if (s === 'guarded') return 'guarded'
        if (s === 'inherit' || s === 'inherited') return 'inherited'
        return 'inherited'
    }

    _readMutableParam(n) {
        // An entry the template gives is the template's to change: it reads as `mutable=false`,
        // as the server refuses any write into it.
        if (this.isGivenEntry(n)) return false
        try {
            // Prefer computed if available, else raw
            const comp = this.getParameterValue(n, '_computed_mutable')
            if (comp !== null && comp !== undefined) return comp
        } catch(_) { /* ignore */ }
        try { return this.getParameterValue(n, 'mutable') } catch(_) { return null }
    }

    /**
     * Closest explicit `mutable` declared on a DOM ancestor that carries a data-path.
     *
     * A link proxy renders its target's subtree inside itself, so the field's canonical
     * path bypasses the proxy entirely — a `mutable` on the proxy would otherwise never
     * apply to the fields it displays, even though that container is exactly what the
     * user sees the field inside. Returns null when nothing explicit is found.
     */
    _mutableFromDisplayChain(elementHint, doc) {
        try {
            if (!elementHint || !doc) return null
            let el = elementHint.parentElement
            let hops = 0
            while (el && hops < 64) {
                hops++
                const raw = el.dataset ? el.dataset.path : null
                if (raw) {
                    let p = null
                    try { p = JSON.parse(raw) } catch(_) { p = null }
                    if (Array.isArray(p) && p.length > 0) {
                        const n = this.findNodeByPath(doc, p)
                        if (n) {
                            const mode = this._parseMutableMode(this._readMutableParam(n))
                            if (mode !== 'inherited') return mode
                        }
                    }
                }
                el = el.parentElement
            }
        } catch(_) { /* ignore */ }
        return null
    }

    // What a person may change in a field, as the document says it - unless the document is
    // shared with them only to read, when nothing is, whatever it says. A guarded field still
    // changes, since it is never written.
    getEffectiveMutableMode(node, elementHint = null) {
        const mode = this._declaredMutableMode(node, elementHint)
        return this.readOnly && mode === 'true' ? 'false' : mode
    }

    _declaredMutableMode(node, elementHint = null) {
        const parseMode = (v) => this._parseMutableMode(v)
        const readMutableParam = (n) => this._readMutableParam(n)
        // 1) If the node itself declares an explicit mode, honor it immediately (works for phantom previews as well)
        try {
            const selfRaw = readMutableParam(node)
            const selfMode = parseMode(selfRaw)
            if (selfMode !== 'inherited') return selfMode
        } catch(_) { /* ignore */ }
        // Resolve the path to walk ancestors
        let pathArr = []
        try {
            if (node && Array.isArray(node.__overseer_path)) pathArr = node.__overseer_path.slice()
        } catch(_) {}
        if ((!pathArr || pathArr.length === 0) && elementHint && elementHint.dataset && elementHint.dataset.path) {
            try { pathArr = JSON.parse(elementHint.dataset.path) } catch(_) { pathArr = [] }
        }
        // Walk from node up to root looking for explicit mode
        try {
            const doc = this.app?.currentDocument
            if (!Array.isArray(pathArr) || pathArr.length === 0 || !doc) {
                // Without a resolvable path the displayed chain is the only signal available.
                const displayMode = this._mutableFromDisplayChain(elementHint, doc)
                if (displayMode) return displayMode
                // Fallback to default
                return this._defaultTopLevelMutable ? 'true' : 'false'
            }
            // Build ancestor chain of nodes (from deepest to root)
            const ancestors = []
            for (let i = pathArr.length; i >= 1; i--) {
                const sub = pathArr.slice(0, i)
                const n = this.findNodeByPath(doc, sub)
                if (n) ancestors.push(n)
            }
            // First explicit non-inherited wins (closest ancestor first)
            for (const anc of ancestors) {
                const raw = readMutableParam(anc)
                const mode = parseMode(raw)
                if (mode !== 'inherited') return mode
            }
            // Nothing explicit along the canonical chain. Fall back to the chain the field
            // is actually displayed in, which for a link proxy includes the container the
            // canonical path bypasses.
            const displayMode = this._mutableFromDisplayChain(elementHint, doc)
            if (displayMode) return displayMode
            // No explicit setting found: default at top-level
            return this._defaultTopLevelMutable ? 'true' : 'false'
        } catch(_) {
            return this._defaultTopLevelMutable ? 'true' : 'false'
        }
    }

    // Build a non-persistent preview item based on list's entry template, with key preset.
    _buildPhantomItemPreview(documentArray, listNode, templateName, keyField, keyValue) {
        try {
            // Find template definition by name at document root
            const roots = Array.isArray(documentArray) ? documentArray : []
            let tmpl = null
            if (templateName) {
                // Deep-search for a node with matching name anywhere in the document (DFS)
                const findByName = (nodes, name) => {
                    if (!Array.isArray(nodes)) return null
                    for (const n of nodes) {
                        if (!n) continue
                        if (n.name === name) return n
                        const found = findByName(n.children || [], name)
                        if (found) return found
                    }
                    return null
                }
                tmpl = findByName(roots, templateName) || null
            }
            // If no template found, create a minimal generic container
            const preview = tmpl ? JSON.parse(JSON.stringify(tmpl)) : { name: templateName || 'Item', node_type: 'div', parameters: {}, children: [] }
            // Ensure key field child exists and has the keyValue
            if (!preview.children) preview.children = []
            // The key field may sit in an unnamed row of the template, beside the day's buttons.
            let keyChild = this.columnField(preview, keyField)
            if (!keyChild) {
                keyChild = { name: keyField, node_type: 'string', parameters: {}, children: [] }
                preview.children.unshift(keyChild)
            }
            if (!keyChild.parameters) keyChild.parameters = {}
            // Coerce key value to match key field type when possible
            const ty = String(keyChild.node_type || keyChild.type || '').toLowerCase()
            const toDate = (s) => {
                const str = String(s || '')
                // Accept YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD or RFC3339
                const m = str.match(/^(\d{4})[./-](\d{2})[./-](\d{2})(?:.*)?$/)
                if (m) return `${m[1]}-${m[2]}-${m[3]}`
                const d = new Date(str); if (!isNaN(d.getTime())) {
                    const pad = (n) => String(n).padStart(2, '0')
                    return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}`
                }
                return String(str)
            }
            const toTs = (s) => {
                const str = String(s || '')
                // If already RFC3339-like keep it, else assume day precision start of day UTC
                if (/^\d{4}-\d{2}-\d{2}T/.test(str)) return str
                const d = toDate(str)
                return `${d}T00:00:00Z`
            }
            const toNum = (s, f=false) => {
                const n = f ? parseFloat(String(s)) : parseInt(String(s), 10)
                return isNaN(n) ? null : n
            }
            let coerced
            switch (ty) {
                case 'date':
                    // Store as String normalized to YYYY-MM-DD so tests and existing data match
                    coerced = { String: toDate(keyValue) }
                    break
                case 'timestamp':
                    // Store as String day-precision (YYYY-MM-DD) for consistency with existing documents
                    coerced = { String: toDate(keyValue) }
                    break
                case 'int':
                case 'integer': {
                    const n = toNum(keyValue, false)
                    coerced = n === null ? { String: String(keyValue) } : { Integer: n }
                    break
                }
                case 'float': {
                    const n = toNum(keyValue, true)
                    coerced = n === null ? { String: String(keyValue) } : { Float: n }
                    break
                }
                case 'bool':
                case 'boolean': {
                    const s = String(keyValue).toLowerCase()
                    if (s === 'true' || s === 'false') coerced = { Boolean: s === 'true' }
                    else coerced = { String: String(keyValue) }
                    break
                }
                default:
                    coerced = (typeof keyValue === 'number') ? { Integer: keyValue } : { String: String(keyValue) }
            }
            // Assign coerced value and also override any stale computed value coming from the template
            // so the preview displays the selected key immediately (even if template had $today()).
            keyChild.parameters.value = coerced
            try { keyChild.parameters._computed_value = coerced } catch(_) {}
            // Reflect that this is a template-derived instance for styling/layout if needed
            preview.parameters = Object.assign({}, preview.parameters || {}, { _from_template: true })

            // Clean any stale computed shadows copied from the template to avoid misleading values in preview
            const scrubComputed = (node) => {
                if (!node || typeof node !== 'object') return
                if (node.parameters && typeof node.parameters === 'object') {
                    try { if ('_computed_value' in node.parameters) delete node.parameters._computed_value } catch(_) {}
                    try { if ('_computed_fallback' in node.parameters) delete node.parameters._computed_fallback } catch(_) {}
                }
                const ch = Array.isArray(node.children) ? node.children : []
                for (const c of ch) scrubComputed(c)
            }
            scrubComputed(preview)

            return preview
        } catch(_) { return { name: templateName || 'Item', node_type: 'div', parameters: {}, children: [] } }
    }

    /// The path that reaches a child, given the path that reaches its parent.
    ///
    /// A wrapper adds nothing. A div with no name of its own is there to arrange what is inside
    /// it, and nothing addresses it - the same rule the resolver and the serializer use, which
    /// is `is_hierarchy_transparent` together with having no name, or a name that is only the
    /// node type said twice.
    ///
    /// Where siblings share a name an ordinal tells them apart. Asked of one place rather than
    /// written out twice, because it was written out twice: a phantom preview built its
    /// children's paths without this, so an unnamed row of buttons contributed a segment called
    /// `div`, and the press that followed named a node the document does not have. Nothing
    /// failed - the backend looks for an `on click` where it is told, finds none, and answers
    /// with the document untouched - so the button simply did nothing.
    ///
    /// The ordinal is counted across the whole level, as `addressing::Level` counts it in the
    /// engine: everything the addressing parent holds, with wrappers looked through. Two cards
    /// each in a row of their own are `card` and `card#1`. Counted inside the row instead, both
    /// were `card`, and a press in the second card ran the first card's handler.
    childPathFor(parent, child, path) {
        const owner = this.isWrapperNode(parent) ? this.levelOwnerOf(parent, path) : parent
        if (child && typeof child === 'object' && owner) this.levelOwners.set(child, owner)
        if (this.isWrapperNode(child)) return path
        const segBase = (child.name || child.node_type || child.type || 'child')
        const sharing = this.sameNamedBefore(owner, child, segBase)
            ?? this.sameNamedBefore(parent, child, segBase)
            ?? 0
        return [...path, sharing > 0 ? `${segBase}#${sharing}` : segBase]
    }

    /// Whether a node is only layout: a div with no name of its own, or a name that is only its
    /// type said twice. No address names it, so what it holds belongs to its parent's level.
    isWrapperNode(node) {
        return isWrapperNode(node)
    }

    /// The nodes whose children a wrapper's children are numbered among, remembered as each walk
    /// passes down - every walk that builds paths goes from the top, so a wrapper has been met as
    /// a child before its own children are. Weak, so a document read again leaves nothing behind.
    get levelOwners() {
        if (!this._levelOwners) this._levelOwners = new WeakMap()
        return this._levelOwners
    }

    /// The node that owns a wrapper's level. A wrapper not met on the way down - one at the top of
    /// the document, or a part drawn by itself - is found from the path, which a wrapper adds no
    /// step to and so still names the owner; at the top that is the document itself.
    levelOwnerOf(wrapper, path) {
        const known = this.levelOwners.get(wrapper)
        if (known) return known
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return null
        if (!Array.isArray(path) || path.length === 0) return { children: doc }
        try { return this.findNodeByPath(doc, path) } catch (_) { return null }
    }

    /// How many nodes called `name` come before `child` in `owner`'s level, wrappers looked
    /// through; null when the level does not hold `child`, so the caller can ask another.
    sameNamedBefore(owner, child, name) {
        const nodes = owner && Array.isArray(owner.children) ? owner.children : null
        if (!nodes) return null
        let count = 0
        const walk = (level) => {
            for (const node of level) {
                if (!node) continue
                if (node === child) return true
                if (this.isWrapperNode(node)) {
                    if (Array.isArray(node.children) && walk(node.children)) return true
                } else if ((node.name || node.node_type || node.type) === name) {
                    count += 1
                }
            }
            return false
        }
        return walk(nodes) ? count : null
    }

    /// What a key reads as, once the list's `keyPrecision` has had its say.
    ///
    /// A day-precision history holds `2026-08-04` and is pointed at by a timestamp that may carry
    /// an hour, so the two are compared as the day they fall on. Lifted out of the link resolver
    /// because making a preview real has to find the entry the resolver failed to find, and two
    /// copies of this would eventually disagree about which entry a key names.
    keyReadsAs(precision, value) {
        try {
            if (value === null || value === undefined) return ''
            const said = String(value)
            if (!precision) return said
            const p = String(precision).toLowerCase()
            if (p === 'day' || p === 'days') {
                // Accept YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD, or RFC3339 strings
                const m = said.match(/^(\d{4})[./-](\d{2})[./-](\d{2})(?:.*)?$/)
                if (m) return `${m[1]}-${m[2]}-${m[3]}`
                const d = new Date(said)
                if (!isNaN(d.getTime())) {
                    const pad = (n) => String(n).padStart(2, '0')
                    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
                }
                return said
            }
            return said
        } catch (_) { return String(value) }
    }

    /// The entry of this list whose key reads as `key`, if it has one.
    entryKeyed(listNode, keyField, key) {
        const precisionRaw = listNode?.parameters?.keyPrecision
            ?? listNode?.parameters?._computed_keyPrecision
        const precision = (precisionRaw && typeof precisionRaw === 'object')
            ? precisionRaw.String : precisionRaw
        const wanted = this.keyReadsAs(precision, key)
        // An empty key names no entry. Read as '', it would otherwise match the first entry
        // that has no key field to read.
        if (wanted === '') return null
        const children = Array.isArray(listNode?.children) ? listNode.children : []
        return children.find((entry) => {
            const field = this.columnField(entry, keyField)
            const held = field?.parameters
                ? (field.parameters._computed_value ?? field.parameters.value)
                : undefined
            const plain = (held && typeof held === 'object')
                ? (held.String ?? held.Timestamp ?? held.Date ?? held.Integer ?? held.Float ?? held.Boolean)
                : held
            return this.keyReadsAs(precision, plain) === wanted
        }) || null
    }

    /// Make the preview real: ask for the entry at this key, and carry the edit that asked.
    ///
    /// A view onto a key the list lacks shows the template as a preview. The moment a field in it
    /// is edited the entry has to exist, at that key, and the edit has to land on it - and from
    /// then on the view is an ordinary view onto an ordinary entry.
    ///
    /// The page used to do all of that in its own copy of the document and leave the whole text
    /// to be saved over the file. Three things were wrong with that beyond the write itself:
    /// asked twice it made two entries at one key, on prepending it wrote values into the entries
    /// that were already there - looking for a child named `weight`, by that name - and the entry
    /// it made carried no mark saying it was new, so `freeze=true` never fired on a day created
    /// this way while a day the bot created froze correctly.
    ///
    /// One instruction says the whole sentence instead, against whatever the file holds at that
    /// moment. Doing nothing when the entry is already there is the same sentence rather than a
    /// special case, which is what lets a view stop caring whether what it shows was a preview.
    ///
    /// `options.value` is the edit, already shaped as a value, and it travels with the making so
    /// the two are one change: one file write, one press of Undo.
    async _materializePhantomAndComputePath(meta, options = {}) {
        // Said out loud, every one of them. A preview that cannot be made real leaves the
        // press naming a node the document has not got, and the only thing said about that is
        // the backend's "owner node not found" - which reports where the press landed and
        // nothing at all about why it was sent there. Three rounds of guessing went into
        // finding that out once.
        const gaveUp = (why, extra) => {
            try { console.warn('[Overseer] the preview could not be made real:', why, extra || '') } catch (_) {}
            return null
        }
        try {
            if (!this.app || !this.app.currentDocument) return gaveUp('no document is open')
            const listPathArr = Array.isArray(meta.listPath) ? meta.listPath : []
            if (listPathArr.length === 0) return gaveUp('the view does not say which list', meta)
            const listNode = this.findNodeByPath(this.app.currentDocument, listPathArr)
            if (!listNode || (listNode.node_type || '').toLowerCase() !== 'list') {
                return gaveUp('nothing at that path is a list', listPathArr.join('/'))
            }

            // What the list is keyed by and what its entries are made from, where the link did
            // not say.
            const said = (v, fallback) => {
                if (typeof v === 'string') return v
                if (v && typeof v === 'object') {
                    if (v.Template !== undefined) return String(v.Template)
                    if (v.String !== undefined) return String(v.String)
                }
                return fallback
            }
            const keyField = meta.keyField
                || said(listNode.parameters?.key ?? listNode.parameters?._computed_key, 'id')
            let template = meta.templateName || said(listNode.parameters?.entry, null)
            if (template && template.startsWith('<') && template.endsWith('>')) {
                template = template.slice(1, -1)
            }
            if (!template) return gaveUp('the list does not say what its entries are made from')

            // A document with no address cannot be written to, and this is a write - the same as
            // every other change the page makes. Making the entry in the page's own copy instead
            // is what this replaced; keeping that as a second path is how two would drift apart.
            if (!this.app.currentFile) {
                return gaveUp('the document has no address to write to')
            }

            // Named relative to the entry, which is how the instruction takes them. The ordinals
            // the preview path carries are about where a field sat in the preview and mean
            // nothing to a list that has never held this entry.
            const tail = (Array.isArray(meta.tailSegments) ? meta.tailSegments : [])
                .map((seg) => String(seg).split('#')[0])
                .filter((seg) => seg.length > 0)
            const fields = {}
            if (options.value !== undefined && options.value !== null && tail.length > 0) {
                fields[tail.join('/')] = options.value
            }

            const asAValue = (plain) => {
                if (plain && typeof plain === 'object') return plain
                if (typeof plain === 'boolean') return { Boolean: plain }
                if (typeof plain === 'number') {
                    return Number.isInteger(plain) ? { Integer: plain } : { Float: plain }
                }
                return { String: String(plain ?? '') }
            }
            // One spelling of each name, and it matters.
            //
            // The older commands take their arguments at the top level, where the backend reads
            // either spelling, and the page sends both for safety. These arrive inside one
            // object that the backend reads as a struct whose fields accept the other spelling
            // as an alias - and to that, both at once is a *duplicate field*. The whole request
            // is refused, the refusal becomes a null, the preview is never made real, and the
            // press that follows names a node the document has not got. Which is silence, and
            // it cost three rounds of looking in the wrong place.
            const wanted = {
                list_path: listPathArr,
                key_field: keyField,
                key_value: asAValue(meta.keyValue),
                template,
                // `append` or `prepend`, as `phantom-materialize` said it.
                position: options.position || 'append',
                fields,
            }
            // A press that asked for the entry runs in the same instruction, named from the entry
            // down: two instructions were two file writes, and two steps to take back for one
            // press. `options.answered` tells the caller it has run, so it is not sent again.
            if (options.press) {
                wanted.then = { within: tail, event: options.press.event, typed: options.press.typed || [] }
            }

            // Said out loud for the same reason the edit and press paths say it: a save left over
            // from an earlier change must not go out on top of this write.
            this.app._writingByInstruction = (this.app._writingByInstruction || 0) + 1
            let update = null
            try {
                update = await this.ask('ensure_overseer_entry', {
                    path: this.app.currentFile,
                    ...this.app.showing?.(),
                    wanted,
                }).catch((e) => {
                    if (DEBUG_MODE) console.warn('[Overseer] the entry was refused', e)
                    return null
                })
            } finally {
                this.app._writingByInstruction -= 1
            }
            if (!update) return gaveUp('the backend refused to make the entry', wanted)
            if (options.press) options.answered = update

            // Written as part of making it, so nothing is waiting to be saved - and the answer
            // says what the file now holds, which the page has to take on or its next save is
            // refused for being built on a document it moved.
            try { this.app.alreadyWritten && this.app.alreadyWritten(update) } catch (_) {}
            // Two shapes of answer, and this needs both.
            //
            // A change is described as a delta when the backend still holds the document it last
            // worked out for this exact text. It does not when the document was worked out for a
            // viewer rather than plainly - and a guarded field makes that so for anybody who has
            // moved the day, which is everybody who reaches a day the history has not got. Then
            // the answer is the whole document, and taking only the delta meant taking nothing:
            // the page never learned the entry existed, the search for it by key found nothing,
            // and the press that followed kept its preview path and named a node the document
            // does not have. Silently, because that is how a press that names nothing fails.
            // Two shapes of answer, and this needs both.
            //
            // A change is described as a delta when the backend still holds the document it last
            // worked out for this exact text. It does not when the document was worked out for a
            // viewer rather than plainly - and a guarded field makes that so for anybody who has
            // moved the day, which is everybody who reaches a day the history has not got. Then
            // the answer is the whole document, and taking only the delta meant taking nothing:
            // the page never learned the entry existed, the search for it by key found nothing,
            // and the press that followed kept its preview path and named a node the document
            // does not have. Silently, because that is how a press that names nothing fails.
            if (Array.isArray(update.changes)) {
                this.app.tookTheText(update)
                try {
                    const touched = this.app.applyDocumentChanges(
                        this.app.currentDocument, update.changes)
                    this.repaintNodes(touched, this.app.currentDocument)
                } catch (e) {
                    if (DEBUG_MODE) console.warn('[Overseer] repaint after making the entry failed', e)
                }
            } else if (Array.isArray(update.nodes)) {
                this.app.tookTheText(update)
                const older = this.app.currentDocument
                try { this._tagGuardedChangesAfterBackendUpdate(older, update.nodes) } catch (_) {}
                try {
                    if (typeof this.app._applyResolvedDocumentWithFormulaPreservation === 'function') {
                        this.app._applyResolvedDocumentWithFormulaPreservation(update.nodes)
                    } else {
                        this.app.currentDocument = update.nodes
                    }
                } catch (_) { this.app.currentDocument = update.nodes }
                // The whole document moved, so the whole of it is drawn again. Making an entry
                // real happens once, when a day is first written to, so this is not a cost
                // anything pays twice.
                try { this.renderDocument(this.app.currentDocument) } catch (e) {
                    if (DEBUG_MODE) console.warn('[Overseer] redraw after making the entry failed', e)
                }
            } else if (DEBUG_MODE) {
                console.warn('[Overseer] the entry was made but the answer described nothing')
            }

            // Found by its key rather than by where it went. A keyed list is written at either
            // end, and which end is the document's business rather than something to assume from
            // here - the same reading of the key that failed to find it a moment ago.
            const listNow = this.findNodeByPath(this.app.currentDocument, listPathArr)
            const entry = this.entryKeyed(listNow, keyField, meta.keyValue)
            if (!entry) {
                return gaveUp('the entry was made but cannot be found by its key', {
                    key: meta.keyValue,
                    keyField,
                    holds: (listNow?.children || []).length,
                    answered: Array.isArray(update.changes) ? 'changes'
                        : (Array.isArray(update.nodes) ? 'the whole document' : 'nothing'),
                })
            }
            const siblings = Array.isArray(listNow.children) ? listNow.children : []
            const at = siblings.indexOf(entry)
            const sharing = siblings.slice(0, at).filter((s) => s && s.name === entry.name).length
            const entrySeg = sharing > 0 ? `${entry.name}#${sharing}` : entry.name
            const realPath = listPathArr.concat([entrySeg], tail).join('/')
            try {
            } catch (_) { /* best-effort */ }
            return realPath
        } catch (e) { return gaveUp('it went wrong', e) }
    }

    // Interval management: avoid per-element MutationObservers by clearing on re-render
    _registerInterval(id) {
        try { this._liveIntervals.add(id) } catch(_) {}
        return id
    }
    _clearAllIntervals() {
        try {
            for (const id of this._liveIntervals) {
                clearInterval(id)
            }
            this._liveIntervals.clear()
        } catch(_) {}
    }

    // Non-visual node helpers
    isEventHandlerName(name) {
        if (!name) return false
        const n = String(name).toLowerCase()
        // The events the page fires, and no others: a name it never fires is an ordinary node.
        const eventNames = ['click', 'hold', 'change', 'dblclick']
        return eventNames.includes(n)
    }

    isActionName(name) {
        if (!name) return false
        const n = String(name).toLowerCase()
        // Action nodes are not visual. The engine's own names, as `execute_action` dispatches
        // on them in actions.rs - a test reads that list and holds this one to it.
        const actionNames = [
            'set','inc','dec','toggle','clear','clear_list','set_now','set_now_ts',
            'ensure_in_list','set_in_list','remove','remove_from_list','append','prepend','move','sort',
            'if','each','press','refuse','start_editing','fold','unfold','toggle_fold','narrow','call',
            'load_mount','unload_mount'
        ]
        return actionNames.includes(n)
    }

    /// An event block or an action statement: what happens, not something to see. Both are known
    /// by their type - `on click` is an `on` named `click`, `set (...)` a `set` - never by a name,
    /// which a field of any type may share.
    isBehaviourNode(node) {
        const type = (node?.node_type || node?.type || '').toLowerCase()
        return type === 'on' || this.isActionName(type)
    }

    /// Say how many of a list's entries were left out of view.
    ///
    /// A windowed list draws three of forty-three, and without a word about it the other forty
    /// look deleted. The count comes from the resolver, which is the only thing that knows: the
    /// entries are in the document but nothing was worked out for them, so counting the rows on
    /// screen would not find them.
    ///
    /// And offer one window more of them, for this reader alone - see `showMoreOf`.
    ///
    /// A list kept in parts reads only its newest parts, and the server counts the entries the
    /// older ones hold from what it keeps of each part, without reading them: the note says how
    /// many entries are left in all, and asking for more reads them one window at a time. Without
    /// that count - a part that could not be read, or a tree, whose window counts branches - it
    /// says how many parts were left.
    drawEntriesLeftOut(element, node, path) {
        try {
            element.querySelector(':scope > .overseer-entries-left-out')?.remove()
            const number = (name) => {
                const raw = node?.parameters?.[name]
                const said = Number((raw && typeof raw === 'object') ? (raw.Integer ?? raw.Float) : raw)
                return Number.isFinite(said) && said > 0 ? said : 0
            }
            let count = number('_left_out_of_view')
            let parts = number('_parts_left_unread')
            const tree = this.treeOf(node)
            if (parts > 0 && !tree && node?.parameters?._parts_entries_unread !== undefined) {
                count += number('_parts_entries_unread')
                parts = 0
            }
            if (count <= 0 && parts <= 0) return
            const note = document.createElement('div')
            note.className = 'overseer-entries-left-out'
            const said = document.createElement('span')
            said.className = 'overseer-entries-left-out-count'
            // A tree's window counts its top-level branches, each with all that is under it.
            const what = tree ? ['branch', 'branches'] : ['entry', 'entries']
            const older = parts === 1 ? '1 older part' : `${parts} older parts`
            if (count <= 0) said.textContent = `${older} not shown`
            else {
                said.textContent = count === 1 ? `1 earlier ${what[0]} not shown` : `${count} earlier ${what[1]} not shown`
                if (parts > 0) said.textContent += `, and ${older}`
            }
            note.appendChild(said)
            const app = typeof window !== 'undefined' ? this.app : null
            if (Array.isArray(path) && app && typeof app.showMoreOf === 'function') {
                const window_ = Number(this.getParameterValue(node, 'window')) || count
                const more = parts > 0 ? window_ : Math.min(window_, count)
                const ask = document.createElement('button')
                ask.type = 'button'
                ask.className = 'overseer-show-more'
                ask.textContent = `show ${more} more`
                ask.addEventListener('click', (event) => {
                    event.preventDefault()
                    event.stopPropagation()
                    ask.disabled = true
                    Promise.resolve(app.showMoreOf(path))
                        .catch((err) => console.warn('Could not show more:', err))
                        .finally(() => { ask.disabled = false })
                })
                note.appendChild(ask)
            }
            element.appendChild(note)
        } catch (_) { /* a missing note is not worth failing a render over */ }
    }

    shouldRenderChild(parentNode, childNode) {
        const parentType = (parentNode?.node_type || parentNode?.type || '').toLowerCase()
        const childName = childNode?.name
        const childType = (childNode?.node_type || childNode?.type || '').toLowerCase()

    // Timer nodes are visual now; don't filter them out
        // An `on` block is what happens, never something to see, whatever event it names. It is
        // known by its type: a field may well be named `change` or `move`, and is drawn.
        if (this.isBehaviourNode(childNode)) return false

        // Hide plot nodes - they are configuration for chart nodes, not visual elements
        if (childType === 'plot') return false

        // A grid draws its cells. What its block wrote for a place outside it is kept in the file
        // and said as a problem on the grid, and has nowhere to be drawn.
        if (parentType === 'grid' || parentType === 'array') {
            const place = gridPlaceIn(parentType, childName)
            const array = parentType === 'array'
            const columns = Number(this.getParameterValue(parentNode, array ? 'length' : 'columns')) || 0
            const rows = array ? 1 : Number(this.getParameterValue(parentNode, 'rows')) || 0
            if (!place || place.column >= columns || place.row >= rows) return false
        }

        // A calendar draws the days in view. The others it holds - written outside the range, or
        // set by an action - are kept, and drawn when the range comes round to them.
        if (parentType === 'calendar') {
            const view = this.calendarViewOf(parentNode)
            const seen = this.getParameterValue(childNode, view ? `_in_view@${view.at}` : '_in_view')
            if (!(seen === true || String(seen).toLowerCase() === 'true')) return false
        }

        // A list entry the resolver left out of view. Not merely hidden: nothing was worked out
        // for it and no template was copied onto it, so there is nothing here to draw - such a
        // row comes out as unformatted text showing raw handles, which is exactly what it is.
        // How many were left out is said once, under the list - see `drawEntriesLeftOut`.
        //
        // Read through `getParameterValue` because a parameter arrives tagged by its type -
        // `{ Boolean: true }`, not `true`. Comparing against the raw value silently never matched.
        try {
            const left = this.getParameterValue(childNode, '_out_of_view')
            if (left === true || String(left).toLowerCase() === 'true') return false
        } catch (_) { /* a node without parameters is not out of view */ }
        
        // Respect hidden=true on child nodes - unless it is open for editing, see
        // `openFieldForEditing`.
        try {
            const hid = this.getParameterValue(childNode, 'hidden')
            if ((hid === true || String(hid).toLowerCase() === 'true') && !this.isOpenForEditing(childNode)) return false
        } catch(_) {}
        // For buttons specifically, do not render any children other than explicit visual content (none today)
        if (parentType === 'button') return false
        return true
    }

    /// Let charts animate again, for when a different document is opened.
    resetChartAnimations() {
        this._animatedCharts = new Set()
    }

    // Link proxies whose target has moved.
    //
    // A proxy declares (link="/History[key=$(../selected_date)]") and resolves that at render
    // time. The server sends the link worked out (`_computed_link`), but a document worked out
    // without it is read here, and then changing the date moves what it shows without changing
    // the proxy node at all - a described change would repaint the date and leave the day's
    // contents showing yesterday. So each proxy is followed again and compared with what it
    // followed when drawn (`__overseer_link`): one pass over a handful of proxies, against a
    // full render otherwise.
    linkProxiesThatMoved(doc) {
        const moved = []
        const rawLink = (p) => {
            if (!p || p.link === undefined) return null
            const v = p.link
            return (v && typeof v === 'object' && v.String !== undefined) ? v.String : v
        }
        const visit = (nodes) => {
            for (const node of nodes || []) {
                if (!node || typeof node !== 'object') continue
                const p = node.parameters || {}
                const link = rawLink(p)
                if (link !== null && link !== undefined && Array.isArray(node.__overseer_path)) {
                    try {
                        const { computedLink } = this.resolveLinkTarget(link, node.__overseer_path, this.workedOutLink(node))
                        if (computedLink !== undefined && String(computedLink) !== String(node.__overseer_link)) {
                            moved.push(node)
                        }
                    } catch (_) { /* an unresolvable link is not a moved one */ }
                }
                if (Array.isArray(node.children)) visit(node.children)
            }
        }
        visit(Array.isArray(doc) ? doc : [doc])
        return moved
    }

    // Repaint just these nodes, rather than rebuilding the document around them.
    //
    // Rendering a large document measured about two seconds for 15,000 elements, and a field
    // edit changes a couple of them. A node remembers where it was rendered, so the subtree
    // can be replaced in place. A node that has never been rendered - or one whose place is
    // unknown - means falling back to a full render, which is correct but is the thing being
    // avoided, so it is worth knowing when it happens.
    repaintNodes(nodes, document_) {
        const doc = document_ || (this.app && this.app.currentDocument)
        // Lists an entry moved in - see `applyDocumentChanges`. An entry's place can be all that
        // changed about it, and then nothing else here is touched.
        const resorted = Array.isArray(nodes?.resorted) ? nodes.resorted : []
        if (!doc || !Array.isArray(nodes) || (nodes.length === 0 && resorted.length === 0)) return false
        // Whatever the document says changed, plus anything the client derives from it that
        // has moved as a result.
        const all = nodes.slice()
        try {
            for (const proxy of this.linkProxiesThatMoved(doc)) {
                if (!all.includes(proxy)) all.push(proxy)
            }
        } catch (_) { /* non-fatal */ }
        // What has been drawn afresh in this pass, so nothing inside it is drawn a second time.
        const drawn = []
        // The elements a changed theme was written on again in this pass - see `restyleContext`.
        const restyled = new Set()
        const hasLinks = !!this.scopedOne('[data-link-proxy]')
        const within = (path) => Array.isArray(path)
            && drawn.some((d) => d.length <= path.length && d.every((s, i) => s === path[i]))
        const redraw = (path) => {
            if (!Array.isArray(path) || path.length === 0 || !this.rerenderSubtree(doc, path)) return false
            drawn.push(path.slice())
            return true
        }
        for (const node of all) {
            const path = node && node.__overseer_path
            const entries = node && node.__entries_changed
            if (node) delete node.__entries_changed
            if (within(path)) continue
            if (entries && this.repaintEntries(node, entries)) continue
            if (redraw(path)) continue
            const chain = this.ancestorsOf(doc, node)
            if (chain && this.restyleContext(doc, node, chain, restyled)) continue
            // Not on screen, and nothing to draw while it still is not: a field of a template, a
            // value that is hidden, anything under a hidden container. Every press on tasks.os
            // used to end in drawing the whole document for this, since marking a task done
            // moves the counts kept on the hidden template of a rule.
            if (chain && this.leftUndrawn(node, chain)) {
                // Left off the screen where it is, and still on it through a link: a day of a
                // hidden history drawn as the selected day carries the history's paths. A card's
                // fold opened there changed nothing that is drawn, so the card it is in is drawn
                // again. Looked for only when the page shows a link at all.
                if (hasLinks) {
                    chain.slice().reverse().some((above) => within(above.__overseer_path)
                        || (!!this.drawnElementAt(above.__overseer_path || []) && redraw(above.__overseer_path)))
                }
                continue
            }
            // To be seen now: the nearest thing above it that is on screen draws it.
            if (chain && chain.slice().reverse().some((above) => within(above.__overseer_path) || redraw(above.__overseer_path))) continue
            // Reported under the profiling flag rather than the debug one: falling back to a
            // full render is the cost this exists to avoid, so it should be visible to whoever
            // is measuring, and the debug flag needs a query string the desktop app has no way
            // to set.
            if (PROFILE) console.warn(`[profile] FULL RENDER: '${node && node.name}' is not on screen at ${JSON.stringify(path)}`)
            this.renderDocument(doc)
            return false
        }
        // Then whatever moved in its list, once everything drawn afresh is in place. A list drawn
        // again whole above is in order already.
        for (const list of resorted) {
            if (!within(list.__overseer_path) && !this.putEntriesInOrder(list)) redraw(list.__overseer_path)
        }
        // An entry repainted in a board stays in the column it was drawn in until asked again.
        try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
        return true
    }

    /// Put a list's entries on screen back in the order it shows them, by moving them.
    ///
    /// An entry whose sort key moves is repainted where it stands, and nothing else here asked
    /// where it should stand now. So an exercise marked done stayed at the top of a list sorted by
    /// when each was last done, until the page was reloaded - and seemed to work before only
    /// because something else in the same answer drew the whole document again. Moved rather
    /// than drawn: the elements are right, only their order is not.
    putEntriesInOrder(list) {
        const path = list && list.__overseer_path
        if (!Array.isArray(path) || path.length === 0 || list.node_type !== 'list') return false
        if (this.entriesAreTabs(list)) return false
        const element = this.drawnElementAt(path, 'overseer-list')
        if (!element) return false
        if (this.treeOf(list)) {
            this.arrangeTree(element, list)
            return true
        }
        const drawnFor = new Map()
        for (const el of element.children) {
            const uid = el.getAttribute('data-uid')
            if (uid) drawnFor.set(uid, el)
        }
        const ordered = this.inDisplayOrder(list)
            .map((node) => (node && node.__uid && drawnFor.get(node.__uid)) || null)
            .filter(Boolean)
        if (ordered.length < 2) return true
        const now = Array.from(element.children).filter((el) => ordered.includes(el))
        if (now.every((el, i) => el === ordered[i])) return true
        // Where the entries end, so anything after them - a line saying how many are left out -
        // stays after them, and anything before - a table's heading - stays before.
        const after = now[now.length - 1].nextSibling
        for (const el of ordered) element.insertBefore(el, after)
        return true
    }

    /// The nodes above this one, outermost first - found by looking, since a node does not know its
    /// parent. Null when it is not in the document.
    ancestorsOf(doc, target) {
        const chain = []
        const look = (nodes) => {
            for (const n of nodes || []) {
                if (n === target) return true
                chain.push(n)
                if (look(n.children)) return true
                chain.pop()
            }
            return false
        }
        return look(doc) ? chain : null
    }

    /// A theme that changed, written again where it is said, with nothing drawn again: what it
    /// changes, the page takes from the variables it writes. A backdrop that follows a count - the
    /// Game of Life's glow follows its population - used to draw the whole document again on every
    /// tick, which started every motion on the page over. Its own `motion` and `fonts` are read as
    /// things are drawn, so a change there is drawn again as before.
    restyleContext(doc, node, chain, restyled) {
        const isContext = (n) => (n?.node_type || n?.type) === 'context'
        const at = isContext(node) ? chain.length : chain.findIndex(isContext)
        if (at < 0) return false
        const context = at < chain.length ? chain[at] : node
        if (!this.isContextCopy(context)) return false
        const key = at < chain.length ? (chain[at + 1] || node) : null
        if (context.name === 'theme' && (!key || key.name === 'motion' || key.name === 'fonts')) return false
        const owner = at > 0 ? chain[at - 1] : null
        // An unnamed container shares its address with its parent's, so only its uid tells its
        // element apart.
        const element = !owner ? this.styleTop()
            : owner.__uid ? this.scopedOne(`[data-uid="${String(owner.__uid).replace(/[\\"]/g, '\\$&')}"]`) : null
        if (!element) return false
        if (restyled.has(element)) return true
        restyled.add(element)
        if (!owner) this.applyDocumentContexts(doc)
        else this.applyContexts(element, owner.children)
        return true
    }

    /// Whether a node is left off the screen as things stand, by itself or by anything above it -
    /// by the same rules drawing it would follow.
    leftUndrawn(node, chain) {
        const links = [...chain, node]
        for (let i = 0; i < links.length; i++) {
            const n = links[i]
            if (typeof n?.name === 'string' && n.name.startsWith('_')) return true
            if (i > 0) {
                if (!this.shouldRenderChild(links[i - 1], n)) return true
                continue
            }
            const hidden = this.getParameterValue(n, 'hidden')
            if ((hidden === true || String(hidden).toLowerCase() === 'true') && !this.isOpenForEditing(n)) return true
        }
        return false
    }

    /// Draw what a list's new entries changed, rather than the list: those sent new put in where
    /// the list sorts them, those gone taken off, those kept left as they are - see the `entries`
    /// change in `applyDocumentChanges`. A history of tasks is most of what that page draws, and
    /// drawing it again for one entry more was most of what marking a task done cost the page.
    ///
    /// False when it cannot be done this way, and the list is drawn again whole: an entry was
    /// renamed, and its elements carry the old name in their paths; the list changed in some other
    /// way as well; it is a table, which lays its rows out across the list; or what is on screen
    /// does not come out in the order the list sorts.
    repaintEntries(list, change) {
        const path = list.__overseer_path
        if (!Array.isArray(path) || path.length === 0 || change.renamed || change.whole) return false
        const view = String(this.getParameterValue(list, 'view') || '')
        if (view === 'table' || view === 'board' || view === 'canvas') return false
        // A tree works out where each entry stands from the others - see `arrangeTree`.
        if (this.treeOf(list)) return false
        // Entries that are tabs are drawn as one system, not as rows of the list.
        if (this.entriesAreTabs(list)) return false
        const element = this.drawnElementAt(path, 'overseer-list')
        if (!element) return false
        // Each entry's element, by the uid it was drawn with - looked up once, since a history
        // holds hundreds and asking each element in turn for each entry costs their square.
        const drawnFor = new Map()
        for (const el of element.children) {
            const uid = el.getAttribute('data-uid')
            if (uid) drawnFor.set(uid, el)
        }
        const entryElement = (node) => (node && node.__uid && drawnFor.get(node.__uid)) || null

        for (const gone of change.dropped || []) {
            entryElement(gone)?.remove()
            if (gone && gone.__uid) drawnFor.delete(gone.__uid)
        }

        const ordered = this.inDisplayOrder(list)
        const inherited = { backgroundColor: this.colourHandedAt(element) }
        for (const node of change.added || []) {
            if (!this.shouldRenderChild(list, node)) continue
            const at = ordered.indexOf(node)
            const next = ordered.slice(at + 1).map(entryElement).find(Boolean) || null
            const last = next ? null : ordered.slice(0, at).map(entryElement).filter(Boolean).pop() || null
            // With nothing drawn either side there is nowhere to say it goes.
            if (!next && !last) return false
            const wrapper = document.createElement('div')
            this.renderNode(node, wrapper, inherited, this.childPathFor(list, node, path))
            const fresh = wrapper.firstElementChild
            if (!fresh) continue
            if (next) element.insertBefore(fresh, next)
            else last.after(fresh)
            if (node.__uid) drawnFor.set(node.__uid, fresh)
        }

        // What is on screen, in the order the list sorts - or it is drawn again.
        const sorted = ordered.map(entryElement).filter(Boolean)
        const entries = new Set(sorted)
        const onScreen = Array.from(element.children).filter((el) => entries.has(el))
        if (onScreen.length !== sorted.length || onScreen.some((el, i) => el !== sorted[i])) return false
        try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
        return true
    }

    /// A list's entries in the order it shows them: by the list's own order (`_ui_sort_key`, from
    /// `sort-by`), then by the columns the reader sorted it by, and where neither says anything,
    /// by where they stand. The list's own order comes first so that what it keeps on top - a
    /// pinned item, say - stays there however a reader sorts the rest.
    inDisplayOrder(list) {
        const sorts = this.columnSortsOf(list)
        const byColumns = sorts.map(({ field, way }) => {
            const vocabulary = this.columnVocabulary(list, field)
            return { field, way, vocabulary }
        })
        return (list.children || [])
            .map((ch, idx) => ({
                ch, idx,
                keys: byColumns.map(({ field, vocabulary }) => this.columnSortValue(ch, field, vocabulary)),
            }))
            .sort((a, b) => {
                const order = this.compareSortKeys(this.sortKeyOf(a.ch), this.sortKeyOf(b.ch))
                if (order !== 0) return order
                for (let i = 0; i < byColumns.length; i++) {
                    const order = this.compareColumnValues(a.keys[i], b.keys[i], byColumns[i].way)
                    if (order !== 0) return order
                }
                return a.idx - b.idx
            })
            .map((x) => x.ch)
    }

    /// An entry's place in its list's own order - what `sort-by` worked out for it - if it has one.
    sortKeyOf(node) {
        return node?.parameters ? node.parameters['_ui_sort_key'] : undefined
    }

    /// How two entries' sort keys order them. An entry without one goes after those with one, and
    /// two without one are left to whatever decides next.
    compareSortKeys(ka, kb) {
        if (ka === undefined && kb === undefined) return 0
        const va = this.coerceSortKey(ka)
        const vb = this.coerceSortKey(kb)
        if (va < vb) return -1
        if (va > vb) return 1
        return 0
    }

    /**
     * The fields a reader may sort a list by: what its `sortable` names, in a table view only.
     *
     * Outside a table there is no heading to click, and so nothing to sort by.
     */
    sortableColumnsOf(list) {
        if (!list || String(this.getParameterValue(list, 'view') || '') !== 'table') return []
        const said = this.getParameterValue(list, 'sortable')
        if (said === null || said === undefined) return []
        return String(said).split(',').map((s) => s.trim()).filter(Boolean)
    }

    /// Where the sorts of the document open in this tab are kept, by list - see `foldsHere`.
    columnSortsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._columnSorts || this._columnSortsFile !== file) {
            this._columnSortsFile = file
            this._columnSorts = new Map()
            try {
                const kept = JSON.parse(sessionStorage.getItem(`overseer.sorts:${file}`) || '[]')
                if (Array.isArray(kept)) for (const [key, sorts] of kept) this._columnSorts.set(key, sorts)
            } catch (_) { /* nothing kept */ }
        }
        return this._columnSorts
    }

    keepColumnSorts() {
        try {
            sessionStorage.setItem(`overseer.sorts:${this._columnSortsFile || ''}`, JSON.stringify([...this.columnSortsHere()]))
        } catch (_) { /* not kept past this page */ }
    }

    /**
     * The columns a list is sorted by now, the one that decides first ahead: `{ field, way }`,
     * `way` being `desc` or `asc`.
     *
     * A sort is how somebody is looking, like a fold, so it is the tab's and never the
     * document's. One kept for a column the list no longer offers is passed over.
     */
    columnSortsOf(list) {
        const offered = this.sortableColumnsOf(list)
        if (offered.length === 0) return []
        const kept = this.columnSortsHere().get(this.foldKeyFor(list.__overseer_path || []))
        if (!Array.isArray(kept)) return []
        return kept.filter((s) => s && offered.includes(s.field) && (s.way === 'asc' || s.way === 'desc'))
    }

    /// Whether a reader has sorted a list by any of its columns.
    isColumnSorted(list) {
        return this.columnSortsOf(list).length > 0
    }

    /**
     * A column's heading was clicked: none, then descending, then ascending, then none again.
     *
     * The column clicked last decides first, and the ones clicked before it break its ties.
     */
    cycleColumnSort(list, field) {
        const key = this.foldKeyFor(list.__overseer_path || [])
        const sorts = this.columnSortsOf(list)
        const now = sorts.find((s) => s.field === field)
        const rest = sorts.filter((s) => s.field !== field)
        const next = !now ? 'desc' : (now.way === 'desc' ? 'asc' : null)
        const after = next ? [{ field, way: next }, ...rest] : rest
        const all = this.columnSortsHere()
        if (after.length) all.set(key, after)
        else all.delete(key)
        this.keepColumnSorts()
    }

    /// The vocabulary a column's values are ordered by, read from the list's entry template.
    columnVocabulary(list, field) {
        const entry = (list.children || []).find((ch) => this.columnField(ch, field))
        const node = entry && this.columnField(entry, field)
        if (!node) return null
        const type = String(node.node_type || node.type || '').toLowerCase()
        if (type !== 'enum' && type !== 'tags') return null
        const vocabulary = this.tagVocabulary(node)
        return { type, order: new Map([...vocabulary.keys()].map((tag, i) => [tag, i])) }
    }

    /// The field of an entry with this name, looking through the containers that do not count.
    columnField(entry, field) {
        for (const child of entry?.children || []) {
            if (!child) continue
            if (child.name === field) return child
            if (child.is_hierarchy_transparent) {
                const inside = this.columnField(child, field)
                if (inside) return inside
            }
        }
        return null
    }

    /// The nodes a path step chooses among at one level: these, with every wrapper replaced by
    /// what it holds. A wrapper is no step of an address, so `../selected_date` reaches a field
    /// that sits in an unnamed row beside the link, as it does in a formula.
    namedLevel(nodes) {
        const out = []
        for (const node of Array.isArray(nodes) ? nodes : []) {
            if (!node) continue
            if (this.isWrapperNode(node)) out.push(...this.namedLevel(node.children))
            else out.push(node)
        }
        return out
    }

    /**
     * What an entry holds in a column, as it sorts: null for nothing, a number, a text, or for
     * tags the places in the vocabulary of the tags it holds, highest first.
     *
     * An enum sorts by its place in the vocabulary, and tags as a number with a bit for each tag,
     * a later tag in the vocabulary a higher bit - so the tags compared highest first is the same
     * order as those numbers, without one to overflow.
     */
    columnSortValue(entry, field, vocabulary) {
        const node = this.columnField(entry, field)
        if (!node) return null
        const p = node.parameters || {}
        let raw = p.value
        if (raw && typeof raw === 'object' && raw.Formula !== undefined) raw = p._computed_value
        if (raw && typeof raw === 'object') {
            if (raw.Null !== undefined) return null
            if (raw.Integer !== undefined) return Number(raw.Integer)
            if (raw.Float !== undefined) return floatOf(raw.Float)
            if (raw.Boolean !== undefined) return raw.Boolean ? 1 : 0
            raw = raw.String ?? raw.Date ?? raw.Timestamp ?? null
        }
        if (raw === null || raw === undefined) return null
        if (typeof raw === 'number') return raw
        if (typeof raw === 'boolean') return raw ? 1 : 0
        const text = String(raw).trim()
        if (text === '' || text.toLowerCase() === 'null') return null
        const type = String(node.node_type || node.type || '').toLowerCase()
        if (vocabulary && vocabulary.type === 'tags') {
            const places = text.split(',').map((t) => t.trim()).filter(Boolean)
                .map((t) => vocabulary.order.has(t) ? vocabulary.order.get(t) : -1)
            return places.length ? { tags: places.sort((a, b) => b - a) } : null
        }
        if (vocabulary && vocabulary.type === 'enum') {
            return vocabulary.order.has(text) ? vocabulary.order.get(text) : { text, unknown: true }
        }
        if (type === 'timestamp') {
            const at = Date.parse(text)
            return isNaN(at) ? text : at
        }
        if (['int', 'integer', 'float', 'number', 'percent', 'money'].includes(type)) {
            const n = Number(text)
            return isNaN(n) ? text : n
        }
        return text
    }

    /// Two column values in the order a sort asks for; nothing goes last whichever way it sorts.
    compareColumnValues(a, b, way) {
        const empty = (v) => v === null || v === undefined
        if (empty(a) || empty(b)) return empty(a) === empty(b) ? 0 : (empty(a) ? 1 : -1)
        // A value the vocabulary does not know goes after the ones it does, as an empty one does.
        const unknown = (v) => typeof v === 'object' && v.unknown
        if (unknown(a) !== unknown(b)) return unknown(a) ? 1 : -1
        let order
        if (a.tags && b.tags) {
            order = 0
            for (let i = 0; i < Math.max(a.tags.length, b.tags.length) && order === 0; i++) {
                if (i >= a.tags.length) order = -1
                else if (i >= b.tags.length) order = 1
                else order = a.tags[i] - b.tags[i]
            }
        } else if (typeof a === 'number' && typeof b === 'number') {
            order = a - b
        } else {
            const ta = typeof a === 'object' ? String(a.text ?? '') : String(a)
            const tb = typeof b === 'object' ? String(b.text ?? '') : String(b)
            order = ta.localeCompare(tb, undefined, { numeric: true, sensitivity: 'base' })
        }
        order = Math.sign(order)
        return way === 'desc' ? -order : order
    }

    /// The element drawn for this path, preferring one of this class and the one nearest the top.
    drawnElementAt(pathArray, expectedClass) {
        // Compared as the text it was written as - see `renderNode` - rather than read back from
        // every element on the page, which on tasks.os is thousands of paths parsed per repaint.
        const wanted = JSON.stringify(pathArray)
        let matches
        try {
            const quoted = wanted.replace(/\\/g, '\\\\').replace(/"/g, '\\"')
            matches = Array.from(this.scopedAll(`[data-path="${quoted}"]`))
        } catch (_) {
            matches = Array.from(this.scopedAll('[data-path]')).filter((el) => el.getAttribute('data-path') === wanted)
        }
        if (matches.length === 0) return null
        let candidates = matches
        if (expectedClass) {
            const typed = matches.filter((el) => el.classList && el.classList.contains(expectedClass))
            if (typed.length > 0) candidates = typed
        }
        let el = null
        let bestDepth = Number.POSITIVE_INFINITY
        for (const cand of candidates) {
            let depth = 0, cur = cand
            while (cur && cur !== document.body) { depth++; cur = cur.parentElement }
            if (depth < bestDepth) { bestDepth = depth; el = cand }
        }
        return el
    }

    /**
     * One of the page's own pages - the one shown while a document loads, or an error - drawn
     * into `container` as a document is into the page's content, its theme the whole page's as a
     * document's is. Nothing of it is anyone's to change, and the document's tabs, which it has
     * none of, are left as they are.
     */
    renderPage(nodes, container) {
        const content = this.contentDisplay
        const tabs = this.tabContainer
        const readOnly = this.readOnly
        this.contentDisplay = container
        this.tabContainer = null
        this.readOnly = true
        try {
            return this._renderDocumentProfiled(nodes)
        } finally {
            this.contentDisplay = content
            this.tabContainer = tabs
            this.readOnly = readOnly
        }
    }

    renderDocument(overseerDocument) {
        const rendered = profiled('  renderDocument', () => this._renderDocumentProfiled(overseerDocument))
        // Straight away, rather than leaving it to a narrowing box's own timeout: a full
        // render would otherwise show every entry for a frame before hiding most of them again.
        try { this.applyFilters() } catch (_) { /* narrowing must never break a render */ }
        try { this.reopenDraftIfDrawn() } catch (_) { /* the edit stays kept */ }
        try { this.placeUnderLayers() } catch (_) { /* never break a render over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a render over a grip */ }
        return rendered
    }
    _renderDocumentProfiled(overseerDocument) {
        if (DEBUG_MODE) {
            try {
                console.log('Rendering document:', overseerDocument)
                console.log('Document type:', typeof overseerDocument)
                console.log('Document is array:', Array.isArray(overseerDocument))
                console.log('Document length:', overseerDocument?.length)
            } catch(_) {}
        }

        // Clear previous content
    // Also clear any active intervals from previous render to prevent leaks
    this._clearAllIntervals()
        // Clean up DOM-attached resources (charts, observers) from previous render
        try {
            const cleanupNode = (el) => {
                if (!el || typeof el !== 'object') return
                // Chart.js instance cleanup
                if (el._chartInstance && typeof el._chartInstance.destroy === 'function') {
                    try { el._chartInstance.destroy() } catch(_) {}
                    el._chartInstance = null
                }
                // ResizeObserver cleanup
                if (el._resizeObserver && typeof el._resizeObserver.disconnect === 'function') {
                    try { el._resizeObserver.disconnect() } catch(_) {}
                    el._resizeObserver = null
                }
                // Recurse into children
                if (el.children && el.children.length) {
                    for (const child of Array.from(el.children)) cleanupNode(child)
                }
            }
            cleanupNode(this.contentDisplay)
        } catch(_) {}
        // Defensive guards: in headless test environments elements can be null
        this.watchForHoverText(this.contentDisplay)
        this.watchForHoverText(this.tabContainer)
        this.watchForChipPresses(this.contentDisplay)
        if (this.contentDisplay) {
            try { this.contentDisplay.innerHTML = '' } catch(_) {}
        }
        if (this.tabContainer) {
            try { this.tabContainer.innerHTML = '' } catch(_) {}
            // And what it was showing, which outlives its buttons: left, the first tab of the
            // next drawing took itself for one not chosen and hid, and the page drew blank.
            delete this.tabContainer.dataset.showing
        }

        // Optional lightweight debug info (avoid dumping full document JSON)
        if (DEBUG_MODE) {
            const debugInfo = document.createElement('div')
            debugInfo.style.cssText = 'background: #f0f0f0; padding: 6px 10px; margin: 8px; border: 1px solid #ccc; font-family: monospace; color: #000;'
            const rootCount = Array.isArray(overseerDocument) ? overseerDocument.length : 1
            debugInfo.textContent = `DEBUG: roots=${rootCount} type=${typeof overseerDocument}`
            if (this.contentDisplay) this.contentDisplay.appendChild(debugInfo)
        }

        if (!overseerDocument) {
            console.error('Document is null or undefined')
            if (this.contentDisplay) this.contentDisplay.innerHTML += '<p>No document provided</p>'
            return
        }

        try { this.applyDocumentContexts(overseerDocument) } catch (_) { /* drawn in the page's own look */ }

        if (Array.isArray(overseerDocument)) {
            if (DEBUG_MODE) console.log('Processing array document with', overseerDocument.length, 'nodes')

            if (overseerDocument.length === 0) {
                if (this.contentDisplay) this.contentDisplay.innerHTML += '<p>Document is empty (no nodes parsed)</p>'
                return
            }

            // Document is an array of root nodes
            for (let i = 0; i < overseerDocument.length; i++) {
                if (DEBUG_MODE) console.log(`Rendering node ${i}:`, overseerDocument[i])
                this.renderNode(overseerDocument[i], this.contentDisplay, {}, [overseerDocument[i].name || overseerDocument[i].node_type || overseerDocument[i].type || `root_${i}`])
            }
        } else if (overseerDocument && typeof overseerDocument === 'object') {
            if (DEBUG_MODE) console.log('Processing single root node:', overseerDocument)
            // Single root node
            this.renderNode(overseerDocument, this.contentDisplay, {}, [overseerDocument.name || overseerDocument.node_type || overseerDocument.type || 'root'])
        } else {
            if (DEBUG_MODE) console.warn('Unexpected document format:', overseerDocument)
            this.contentDisplay.innerHTML += '<p>Unexpected document format</p>'
        }

        try { this.dropUnnamedFonts() } catch (_) { /* the fonts stay until the next */ }

    if (DEBUG_MODE) console.log('Content display after rendering:', this.contentDisplay.innerHTML)
    }

    renderNode(node, container, inheritedStyles = {}, path = []) {
    if (DEBUG_MODE) console.log('renderNode called with:', node, 'container:', container)

        if (!node || typeof node !== 'object') {
            if (DEBUG_MODE) console.warn('Invalid node:', node)
            return
        }

        // A leading underscore marks something the machinery put there - the resolver, the
        // serializer, or this renderer's own bookkeeping. None of it is content, and a field
        // named that way has no label to explain itself, so it shows up as a bare string of
        // characters in the middle of a document nobody wrote it into.
        if (typeof node.name === 'string' && node.name.startsWith('_')) {
            return
        }

        // A context is what the nodes inside its container see - a theme, a mode - and not one of
        // them: it is read, never drawn.
        if ((node.node_type || node.type) === 'context') return

        // A day only a year draws, as a square of its style: the server worked out nothing under
        // it, so nothing under it is drawn - see `_drawn_by_style`. Its hover gives its date, and
        // a field's value.
        if (Array.isArray(node.children) && node.children.length && node.parameters && '_drawn_by_style' in node.parameters) {
            const square = this.getParameterValue(node, '_drawn_by_style')
            if (square === true || String(square).toLowerCase() === 'true') node = { ...node, children: [] }
        }

        // The children of an entry of a tree are drawn as rows of the tree - see `treeOf`.
        try { if (this.isTreeBranch(node, path)) return } catch (_) { /* drawn as a list */ }

        // Record a stable render path on the node for downstream components (charts, events)
        try { node.__overseer_path = Array.isArray(path) ? path.slice() : [] } catch (_) {}

        // Global hidden parameter: skip rendering entire subtree if hidden=true - unless it is
        // open for editing, see `openFieldForEditing`.
        try {
            const hiddenParam = this.getParameterValue(node, 'hidden')
            if ((hiddenParam === true || String(hiddenParam).toLowerCase() === 'true') && !this.isOpenForEditing(node)) {
                return
            }
        } catch (_) { /* no-op */ }

        // A div folded away with no header to bring it back by is not drawn at all - see `isFolded`.
        try {
            if (this.isFoldable(node) && !this.foldHeaderLabel(node) && this.isFolded(node, path)) return
        } catch (_) { /* drawn open */ }

        // Ensure node has a stable uid (for list items and any node we need to target precisely)
        try {
            if (!node.__uid) {
                const existingUid = (() => {
                    try { const u = node.parameters?._uid; if (u && typeof u === 'object' && u.String !== undefined) return String(u.String) } catch(_) {}
                    return null
                })()
                if (existingUid) {
                    node.__uid = existingUid
                } else {
                    const gen = `uid_${Date.now().toString(36)}_${Math.random().toString(36).slice(2)}`
                    if (!node.parameters) node.parameters = {}
                    node.parameters._uid = { String: gen }
                    node.__uid = gen
                }
                if (!this._uidToNode) this._uidToNode = new Map()
                this._uidToNode.set(node.__uid, node)
            } else {
                if (!this._uidToNode) this._uidToNode = new Map()
                if (!this._uidToNode.has(node.__uid)) this._uidToNode.set(node.__uid, node)
            }
        } catch(_) { /* best-effort */ }

        const element = this.createNodeElement(node)
    if (DEBUG_MODE) console.log('Created element:', element)

        if (element) {
            // Attach path metadata for event handling (DOM-only; do not mutate node)
            try {
                if (element.dataset) {
                    element.dataset.path = JSON.stringify(Array.isArray(path) ? path : [])
                    if (node.__uid) element.dataset.uid = node.__uid
                }
            } catch (_) { /* no-op */ }
            try { this.applyMotion(element, node, path) } catch (_) { /* never break a render over a motion */ }
            try { this.applyEase(element, node, path) } catch (_) { /* never break a render over an easing */ }

            // Guard against null/undefined container (can occur during selective patch attempts when DOM node not found)
            if (!container) { if (DEBUG_MODE) console.warn('renderNode: null container for path', path, 'node', node); return }
            // A tab goes in its parent's tab system rather than straight into the parent.
            if (this.isTab(node)) this.placeTab(element, node, container, path)
            else container.appendChild(element)
            if (DEBUG_MODE) console.log('Appended element to container')

            // A div that says `on click` is pressed wherever it is touched - see `makePressable`.
            try { this.makePressable(element, node) } catch (_) { /* it still shows, unpressable */ }

            // What this container changes of the theme, for everything drawn inside it.
            try { this.applyContexts(element, node.children) } catch (_) { /* drawn in the theme above */ }

            // Before the children, so it is the first thing in the div - see `drawFoldHeader`.
            try { this.drawFoldHeader(element, node, path) } catch (_) { /* it still shows, unfoldable */ }
            try { this.markFloating(element, node, path) } catch (_) { /* drawn in the flow */ }
            try { this.applyPlacement(element, node) } catch (_) { /* drawn where its turn puts it */ }

            // After the fold header, so the header stays first - see `drawInheritError`.
            try { this.drawInheritError(element, node, container) } catch (_) { /* drawn as written */ }
            try { this.drawInheritError(element, node, container, '_parse_error') } catch (_) { /* drawn as read */ }
            try { this.drawInheritError(element, node, container, '_spelling_problem') } catch (_) { /* drawn as written */ }

            // Apply background-color with correct precedence:
            // 1) Own computed background-color when present
            // 2) If no computed and raw is a literal color, use it
            // 3) Otherwise inherit from parent (except for control elements)
            try {
                const nodeTypeLower = (node.node_type || node.type || '').toLowerCase()
                const hasComputedBg = !!(node?.parameters && node.parameters['_computed_background-color'] !== undefined)
                const hasRawFormulaBg = this.parameterHasFormula(node, 'background-color')
                const ownBgAny = this.getParameterValue(node, 'background-color')

                // Compute own effective background only if we can trust it (computed or literal)
                const ownEffectiveBg = hasComputedBg
                    ? this.convertColorValue(ownBgAny)
                    : (!hasRawFormulaBg && ownBgAny !== null && ownBgAny !== undefined
                        ? this.convertColorValue(ownBgAny)
                        : null)

                // Controls/fields should not force inherit to keep native look unless explicitly set
                const skipBgInherit = ['button','checkbox','string','textbox','text','int','float','bool','date','timestamp'].includes(nodeTypeLower)
                const effectiveBg = (ownEffectiveBg !== null && ownEffectiveBg !== undefined)
                    ? ownEffectiveBg
                    : (!skipBgInherit ? (inheritedStyles.backgroundColor ?? null) : null)

                if (DEBUG_MODE) {
                    try {
                        const dbgName = node.name || node.node_type || node.type || 'unknown'
                        if (DEBUG_MODE) console.log(`[BG] enter node=${dbgName} type=${node.node_type || node.type} parentBg=${inheritedStyles?.backgroundColor ?? 'null'}`)
                        if (DEBUG_MODE) console.log(`[BG] node=${dbgName} ownAny=${ownBgAny ? JSON.stringify(ownBgAny) : 'null'} computed=${hasComputedBg} rawFormula=${hasRawFormulaBg} ownEffective=${ownEffectiveBg ?? 'null'} effectiveBg=${effectiveBg ?? 'null'}`)
                    } catch (_) { /* no-op */ }
                }

                // Painted only where the colour changes. A node that carries on the colour it was
                // handed shows its parent through instead of painting it again: a translucent
                // tint painted at every level compounds into a darker shade per level, where an
                // opaque one only looked the same. `transparent` rather than nothing, so that a
                // surface the stylesheet gives the element does not cover the parent either.
                // `effectiveBg` still goes to the children and to the button shading below.
                const handedBg = inheritedStyles.backgroundColor ?? null
                const carriesItOn = effectiveBg === null || effectiveBg === undefined
                    || (handedBg !== null && String(effectiveBg).trim() === String(handedBg).trim())
                if (carriesItOn) {
                    // A container whose theme has a background of its own paints it - see
                    // `applyContexts` - unless it is given a colour outright.
                    const themed = element.classList.contains('ov-themed-background')
                    if (!skipBgInherit) element.style.backgroundColor = themed ? 'var(--ov-background)' : 'transparent'
                    // A field keeps its native look, but `applyNodeStyles` has already painted
                    // it with the colour it carries, which is its parent's.
                    else if (handedBg !== null && ownEffectiveBg !== null && ownEffectiveBg !== undefined) {
                        element.style.backgroundColor = ''
                    }
                } else {
                    try { element.style.backgroundColor = effectiveBg } catch (_) {}
                }

                // A button painted the colour it sits on disappears into it. Brightened from that
                // colour instead, with hover brighter again and press darker, so it reads as a
                // raised thing that answers being pressed.
                //
                // Only when the button says no colour of its own. A document that says what
                // colour a button is gets that colour, which is the point of saying it - and all
                // three can be said: `background-color`, `hover-color`, `press-color`.
                if (nodeTypeLower === 'button') {
                    try {
                        const stated = (name) => {
                            const raw = this.getParameterValue(node, name)
                            if (raw === null || raw === undefined) return null
                            const asColour = this.convertColorValue(raw)
                            return typeof asColour === 'string' ? asColour : null
                        }
                        const ownColour = stated('background-color')
                        if (ownColour) element.dataset.ownColour = '1'
                        const sitsOn = ownColour ? null : handedBg
                        const base = ownColour || this.shiftedBy(sitsOn, 0.2)
                        const hover = stated('hover-color') || this.shiftedBy(base, 0.12)
                        const press = stated('press-color') || this.shiftedBy(base, -0.12)
                        if (base) {
                            // Through the stylesheet only: an inline background outranks its
                            // `:hover` and `:active`, and the button would never change colour.
                            element.style.backgroundColor = ''
                            element.style.setProperty('--overseer-button-bg', base)
                            // Readable on whatever it turned out to be, and only when the
                            // document has not said - the same rule the colour itself follows.
                            const saidTheText = !!(node && node.parameters
                                && node.parameters['font-color'] !== undefined)
                            if (!saidTheText) {
                                element.style.color = this.wantsDarkText(base) ? '#1a1a1a' : '#ffffff'
                            } else {
                                element.dataset.ownText = '1'
                            }
                        }
                        // Handed no colour but "show what is behind you" - a row tinted only
                        // sometimes says `inherit` the rest of the time. Nothing to brighten, so it
                        // stays see-through, and hover and press wash it with its own text colour.
                        const seeThrough = !ownColour && !base
                            && /^(inherit|transparent)$/i.test(String(sitsOn || '').trim())
                        if (seeThrough) {
                            element.style.backgroundColor = ''
                            element.style.setProperty('--overseer-button-bg', 'transparent')
                        }
                        const wash = (share) => `color-mix(in srgb, currentColor ${share}%, transparent)`
                        const hoverAs = hover || (seeThrough ? wash(15) : null)
                        const pressAs = press || (seeThrough ? wash(25) : null)
                        if (hoverAs) element.style.setProperty('--overseer-button-hover', hoverAs)
                        if (pressAs) element.style.setProperty('--overseer-button-press', pressAs)
                    } catch (_) { /* a button left the stylesheet's colour is no disaster */ }
                }

                // Prepare styles to pass to children (inherit current effective bg)
                // Kept on the element too, for a redraw of something inside it - see
                // `colourHandedAt`.
                element.ovHandsOn = effectiveBg ?? null
                const nextInherited = {
                    backgroundColor: effectiveBg,
                    // Keep legacy key for potential future use; not used for decisions now
                    rawBgFormula: null
                }

                // Render children (filter out non-visual action/event nodes)
                // Special case: link proxy — render another subtree inside this container
                // A container declaring (link="/path") acts as a view into that target.
                // Edits and events should route to the target via dataset.path of the rendered subtree.
                // The raw link, and the server's reading of its `$(...)` beside it when there is one.
                let linkVal = null
                try {
                    const p = node.parameters || {}
                    if (p.link !== undefined) {
                        const v = p.link
                        linkVal = (typeof v === 'object' && v !== null && v.String !== undefined) ? v.String : v
                    } else {
                        // Fallback: legacy documents may only have computed
                        linkVal = this.getParameterValue(node, 'link')
                    }
                } catch(_) { linkVal = this.getParameterValue(node, 'link') }
                if (linkVal !== null && linkVal !== undefined) {
                    try {
                        // Resolve target path and node
                        const { targetNode, targetPath, phantomPreviewNode, phantomMeta, computedLink } = this.resolveLinkTarget(linkVal, path, this.workedOutLink(node))
                        // What was followed, for `linkProxiesThatMoved` to compare with. Kept off the
                        // parameters, which are the server's: a parameter set here differed from every
                        // change the server described, and drew the div again for nothing.
                        if (computedLink !== undefined) node.__overseer_link = String(computedLink)
                        if (phantomPreviewNode && phantomMeta) {
                            // Flattened phantom rendering: behave like future materialized node root.
                            this._linkDepth = (this._linkDepth || 0) + 1
                            if (this._linkDepth <= 6) {
                                try { this.renderEventControls(node, element) } catch(_) {}
                                try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
                                try { element.setAttribute('data-link-phantom', JSON.stringify(phantomMeta)) } catch(_) {}
                                try { element.removeAttribute('data-link-target-path') } catch(_) {}
                                // Policy: auto materialize on-access if configured
                                try {
                                    const policyRaw = this.getParameterValue(node, 'phantom-materialize')
                                    const policy = (policyRaw ? String(policyRaw) : 'none').toLowerCase()
                                    if (policy.endsWith('on-access')) {
                                        const isPrepend = policy.startsWith('prepend')
                                        this._materializePhantomAndComputePath(Object.assign({}, phantomMeta), { position: isPrepend ? 'prepend' : 'append' })
                                            .then((realPath) => {
                                                if (!realPath) return
                                                try { element.removeAttribute('data-link-phantom') } catch(_) {}
                                                const pathArr = String(realPath).split('/')
                                                const nodeReal = this.findNodeByPath(this.app.currentDocument, pathArr)
                                                if (nodeReal) {
                                                    try { element.innerHTML = '' } catch(_) {}
                                                    this.renderNode(nodeReal, element, nextInherited, pathArr)
                                                }
                                            })
                                            .catch(() => {/* ignore */})
                                    }
                                } catch(_) { /* ignore */ }
                                // Merge phantom root params into proxy without clobbering explicit overrides
                                try {
                                    const tgtParams = phantomPreviewNode.parameters || {}
                                    const proxyParams = node.parameters = node.parameters || {}
                                    const proxyHasBgOverride = proxyParams['background-color'] !== undefined && proxyParams['background-color'] !== null
                                    // Initialize tracking list for injected params if not present
                                    if (!Array.isArray(proxyParams._injected_link_params)) proxyParams._injected_link_params = []
                                    for (const k of Object.keys(tgtParams)) {
                                        // Skip copying target's computed bg and raw bg if proxy explicitly overrides bg
                                        if (proxyHasBgOverride && (k === '_computed_background-color' || k === 'background-color')) continue
                                        if (proxyParams[k] !== undefined) continue
                                        proxyParams[k] = tgtParams[k]
                                        try { if (!proxyParams._injected_link_params.includes(k)) proxyParams._injected_link_params.push(k) } catch(_) {}
                                    }
                                    // Remove any lingering computed bg on proxy if it overrides bg
                                    if (proxyHasBgOverride && proxyParams['_computed_background-color'] !== undefined) {
                                        try { delete proxyParams['_computed_background-color'] } catch(_) {}
                                    }
                                } catch(_) { /* ignore */ }
                                // Determine which background should drive inheritance for the phantom subtree:
                                // 1) Explicit proxy override if present
                                // 2) Otherwise, a literal or computed background on the phantom preview root
                                let phantomEffectiveBg = null
                                try {
                                    // Prefer computed if available on preview (rare), else a literal non-formula value
                                    const p = (phantomPreviewNode && phantomPreviewNode.parameters) ? phantomPreviewNode.parameters : {}
                                    const previewHasComputed = p && p['_computed_background-color'] !== undefined
                                    const previewRaw = p ? p['background-color'] : null
                                    const previewHasFormula = this.parameterHasFormula(phantomPreviewNode, 'background-color')
                                    if (previewHasComputed) {
                                        phantomEffectiveBg = this.convertColorValue(p['_computed_background-color'])
                                    } else if (!previewHasFormula && previewRaw !== null && previewRaw !== undefined) {
                                        phantomEffectiveBg = this.convertColorValue(previewRaw)
                                    }
                                } catch(_) { /* ignore */ }
                                let proxyExplicitBg = null
                                let proxyHasBgOverride = false
                                try {
                                    const p = node.parameters || {}
                                    if (p['background-color'] !== undefined && p['background-color'] !== null) {
                                        proxyHasBgOverride = true
                                        proxyExplicitBg = this.convertColorValue(p['background-color']) || p['background-color']
                                    }
                                } catch(_) { /* ignore */ }
                                // Decide selected background and propagate to current element and children
                                const selectedInheritedBg = (proxyExplicitBg !== null && proxyExplicitBg !== undefined)
                                    ? proxyExplicitBg
                                    : ((phantomEffectiveBg !== null && phantomEffectiveBg !== undefined) ? phantomEffectiveBg : null)
                                // Override element background and update inherited styles for children
                                let inheritedForChildren = nextInherited
                                try {
                                    if (selectedInheritedBg !== null && selectedInheritedBg !== undefined) {
                                        element.style.backgroundColor = selectedInheritedBg
                                        inheritedForChildren = Object.assign({}, nextInherited, { backgroundColor: selectedInheritedBg })
                                    }
                                } catch(_) { /* ignore */ }
                                // Apply overrides recursively to a clone of children
                                let mergedChildren = []
                                try {
                                    const baseChildren = Array.isArray(phantomPreviewNode.children) ? JSON.parse(JSON.stringify(phantomPreviewNode.children)) : []
                                    const overrideSpecs = (node.children || []).filter(ch => ch && !this.isBehaviourNode(ch))
                                    if (overrideSpecs.length > 0) {
                                        const applyOverrideRecursive = (kids, oNode) => {
                                            if (!kids) return
                                            const exact = kids.find(c => c && c.name === oNode.name)
                                            const mergeParams = (target, src) => {
                                                if (!target || !src) return
                                                const sp = src.parameters || {}
                                                if (!target.parameters) target.parameters = {}
                                                for (const k of Object.keys(sp)) target.parameters[k] = sp[k]
                                            }
                                            if (exact) {
                                                mergeParams(exact, oNode)
                                                const oKids = Array.isArray(oNode.children) ? oNode.children : []
                                                for (const ok of oKids) applyOverrideRecursive(exact.children, ok)
                                            }
                                        }
                                        for (const ov of overrideSpecs) applyOverrideRecursive(baseChildren, ov)
                                    }
                                    mergedChildren = baseChildren
                                } catch(_) { mergedChildren = Array.isArray(phantomPreviewNode.children) ? phantomPreviewNode.children : [] }
                                // Sanitize child backgrounds (same as real target flatten path) so inheritance from proxy/phantom works on first paint
                                try {
                                    const proxyBgRaw = (() => { try { const p = node.parameters||{}; return (p['background-color'] !== undefined && p['background-color'] !== null) ? p['background-color'] : null } catch(_) { return null } })()
                                    const useBg = (proxyBgRaw !== null && proxyBgRaw !== undefined) ? proxyBgRaw : selectedInheritedBg
                                    if (useBg !== null && useBg !== undefined) {
                                        const scrubNode = (n) => {
                                            if (!n || !n.parameters) return
                                            // Always remove computed background so proxy override can take effect, even if there is a formula
                                            if (n.parameters['_computed_background-color'] !== undefined) { try { delete n.parameters['_computed_background-color'] } catch(_) {} }
                                            // Remove explicit literal background only when it's not a formula
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula && n.parameters['background-color'] !== undefined) { try { delete n.parameters['background-color'] } catch(_) {} }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) scrubNode(k)
                                        }
                                        mergedChildren = JSON.parse(JSON.stringify(mergedChildren))
                                        for (const c of mergedChildren) scrubNode(c)
                                    }
                                } catch(_) { /* ignore */ }
                                // Leaf target fallback: if link points directly at a field (string/number/etc.) there will be no children to render.
                                // In that case render the target node itself (as if it were a single child) so the field UI appears for editing.
                                try {
                                    if ((!mergedChildren || mergedChildren.length === 0) && phantomPreviewNode && (
                                        !Array.isArray(phantomPreviewNode.children) || phantomPreviewNode.children.length === 0
                                    )) {
                                        // Avoid mutating original preview node; clone shallow.
                                        const leafClone = JSON.parse(JSON.stringify(phantomPreviewNode))
                                        // Ensure it does not accidentally carry a link that would recurse; leaf nodes in tests do not, but guard anyway.
                                        if (leafClone.parameters && leafClone.parameters.link) {
                                            try { delete leafClone.parameters.link } catch(_) {}
                                        }
                                        mergedChildren = [leafClone]
                                    }
                                } catch(_) { /* best-effort leaf fallback */ }
                                const syntheticPath = path.concat(['<phantom>'])
                                const previewParent = { children: mergedChildren }
                                for (const ch of mergedChildren) {
                                    const chPath = this.childPathFor(previewParent, ch, syntheticPath)
                                    this.renderNode(ch, element, inheritedForChildren, chPath)
                                }
                                // Post-pass: enforce inheritance visually for descendants without explicit override using CSS variable
                                try {
                                    if (selectedInheritedBg !== null && selectedInheritedBg !== undefined) {
                                        try {
                                            const conv = selectedInheritedBg
                                            element.style.setProperty('--overseer-link-proxy-bg', conv)
                                            element.setAttribute('data-proxy-bg','1')
                                        } catch(_) {}
                                        const descendants = element.querySelectorAll(':scope *')
                                        for (const d of descendants) {
                                            try {
                                                const styleBg = d.style && d.style.backgroundColor
                                                const hasExplicit = !!styleBg && styleBg !== '' && styleBg !== 'inherit'
                                                if (hasExplicit) {
                                                    if (!d.hasAttribute('data-bg-explicit')) {
                                                        d.style.removeProperty('background-color')
                                                    }
                                                }
                                                if (!d.hasAttribute('data-bg-explicit')) {
                                                    d.style.backgroundColor = 'var(--overseer-link-proxy-bg)'
                                                }
                                            } catch(_) {}
                                        }
                                    }
                                } catch(_) { /* best-effort */ }
                                this._linkDepth -= 1
                                return
                            } else {
                                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested phantom rendering')
                            }
                            this._linkDepth -= 1
                        } else if (targetNode && targetPath && Array.isArray(targetPath)) {
                            // Flattened link rendering: make this proxy element act as the target root visually.
                            this._linkDepth = (this._linkDepth || 0) + 1
                            if (this._linkDepth <= 6) {
                                try { element.removeAttribute('data-link-phantom') } catch(_) {}
                                try { this.renderEventControls(node, element) } catch(_) {}
                                try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
                                try { element.setAttribute('data-link-target-path', JSON.stringify(targetPath)) } catch(_) {}
                                // Merge target root parameters into proxy (without overwriting explicit overrides)
                                try {
                                    const tgtParams = targetNode.parameters || {}
                                    const proxyParams = node.parameters = node.parameters || {}
                                    if (!Array.isArray(proxyParams._injected_link_params)) proxyParams._injected_link_params = []
                                    const proxyHasBgOverride = proxyParams['background-color'] !== undefined && proxyParams['background-color'] !== null
                                    for (const k of Object.keys(tgtParams)) {
                                        // Skip copying target's computed background shadow if proxy overrides bg
                                        if (proxyHasBgOverride && (k === '_computed_background-color' || k === 'background-color')) continue
                                        if (proxyParams[k] !== undefined) continue
                                        proxyParams[k] = tgtParams[k]
                                        try { if (!proxyParams._injected_link_params.includes(k)) proxyParams._injected_link_params.push(k) } catch(_) {}
                                    }
                                    // If proxy overrides background-color, remove any lingering computed bg so style block uses override
                                    if (proxyHasBgOverride && proxyParams['_computed_background-color'] !== undefined) {
                                        try { delete proxyParams['_computed_background-color'] } catch(_) {}
                                    }
                                } catch(_) { /* ignore */ }
                                // Prepare cloned children with overrides applied
                                let mergedChildren = []
                                try {
                                    const baseChildren = Array.isArray(targetNode.children) ? JSON.parse(JSON.stringify(targetNode.children)) : []
                                    const overrideSpecs = (node.children || []).filter(ch => ch && !this.isBehaviourNode(ch))
                                    if (overrideSpecs.length > 0) {
                                        const applyOverrideRecursive = (kids, oNode) => {
                                            if (!kids) return
                                            const exact = kids.find(c => c && c.name === oNode.name)
                                            const mergeParams = (target, src) => {
                                                if (!target || !src) return
                                                const sp = src.parameters || {}
                                                if (!target.parameters) target.parameters = {}
                                                for (const k of Object.keys(sp)) target.parameters[k] = sp[k]
                                            }
                                            if (exact) {
                                                mergeParams(exact, oNode)
                                                const oKids = Array.isArray(oNode.children) ? oNode.children : []
                                                for (const ok of oKids) applyOverrideRecursive(exact.children, ok)
                                            }
                                        }
                                        for (const ov of overrideSpecs) applyOverrideRecursive(baseChildren, ov)
                                    }
                                    mergedChildren = baseChildren
                                } catch(_) { mergedChildren = Array.isArray(targetNode.children) ? targetNode.children : [] }
                                // If proxy sets explicit background-color, strip descendant computed background colors so they inherit.
                                try {
                                    const parentHasBgOverride = (() => { try { const raw = this.getParameterValue(node, 'background-color'); return raw !== null && raw !== undefined } catch(_) { return false } })()
                                    if (parentHasBgOverride) {
                                        // Capture original target root bg (computed or literal) to identify inherited duplicates.
                                        let originalRootBg = null
                                        try {
                                            const tp = targetNode.parameters || {}
                                            if (tp['_computed_background-color'] !== undefined) originalRootBg = tp['_computed_background-color']
                                            else if (tp['background-color'] !== undefined) originalRootBg = tp['background-color']
                                        } catch(_) { /* ignore */ }
                                        const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                        const normalize = (v) => {
                                            if (v == null) return null
                                            let s = String(v).trim().toLowerCase()
                                            // Collapse 8-digit hex with full alpha to 6-digit for comparison (#rrggbbff -> #rrggbb)
                                            if (/^#([0-9a-f]{8})$/.test(s)) {
                                                const core = s.slice(1)
                                                const rgb = core.slice(0,6)
                                                const alpha = core.slice(6)
                                                if (alpha === 'ff') s = '#'+rgb
                                            }
                                            return s
                                        }
                                        const normOriginal = normalize(originalRootBg)
                                        const normProxy = normalize(proxyBg)
                                        const stripInheritedBg = (n) => {
                                            if (!n || !n.parameters) return
                                            const p = n.parameters
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula) {
                                                const explicit = p['background-color']
                                                const comp = p['_computed_background-color']
                                                const normExplicit = normalize(explicit)
                                                const normComp = normalize(comp)
                                                // Remove computed shadow always so it can inherit proxy override
                                                if (comp !== undefined) { try { delete p['_computed_background-color'] } catch(_) {} }
                                                // Remove explicit literal if:
                                                //  a) it matches original root bg we're overriding OR
                                                //  b) it matches proxy bg (duplicate not needed) OR
                                                //  c) we cannot determine origin but want inheritance (treat as inherited) AND it is not an explicitly overridden child.
                                                // Heuristic (c): if explicit exists but this node name not present in overrideSpecs list (captured earlier) and normProxy is non-null.
                                                const isExplicitlyOverridden = false // we don't track per-child override mark; future improvement could tag
                                                if (explicit !== undefined) {
                                                    if ((normExplicit === normOriginal && normOriginal !== normProxy) ||
                                                        (normExplicit === normProxy) ||
                                                        (!isExplicitlyOverridden && normProxy)) {
                                                        try { delete p['background-color'] } catch(_) {}
                                                    }
                                                }
                                            }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) stripInheritedBg(k)
                                        }
                                        for (const ch of mergedChildren) stripInheritedBg(ch)
                                    }
                                } catch(_) { /* ignore */ }
                                const basePath = targetPath.slice()
                                // Build sanitized clones so descendants without explicit override inherit proxy bg deterministically.
                                let childrenToRender = mergedChildren
                                try {
                                    const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                    if (proxyBg !== null && proxyBg !== undefined) {
                                        const scrubNode = (n) => {
                                            if (!n || !n.parameters) return
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula) {
                                                if (n.parameters['_computed_background-color'] !== undefined) { try { delete n.parameters['_computed_background-color'] } catch(_) {} }
                                                if (n.parameters['background-color'] !== undefined) { try { delete n.parameters['background-color'] } catch(_) {} }
                                            }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) scrubNode(k)
                                        }
                                        childrenToRender = JSON.parse(JSON.stringify(mergedChildren))
                                        for (const c of childrenToRender) scrubNode(c)
                                    }
                                } catch(_) { /* best-effort */ }
                                for (const ch of childrenToRender) {
                                    const segBase = (ch.name || ch.node_type || ch.type || 'child')
                                    const chPath = basePath.concat([segBase])
                                    this.renderNode(ch, element, nextInherited, chPath)
                                }
                                // Post-pass: enforce inheritance visually for descendants without explicit override.
                                try {
                                    const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                    if (proxyBg !== null && proxyBg !== undefined) {
                                        // Establish a stable CSS variable for proxy background so descendants consistently inherit it
                                        try {
                                            const conv = this.convertColorValue(proxyBg) || proxyBg
                                            element.style.setProperty('--overseer-link-proxy-bg', conv)
                                            element.setAttribute('data-proxy-bg','1')
                                        } catch(_) {}
                                        const descendants = element.querySelectorAll(':scope *')
                                        for (const d of descendants) {
                                            try {
                                                // If descendant has a hard-coded inline background (not a gradient or transparent), but its dataset path derives from the link target subtree, normalize it.
                                                const styleBg = d.style && d.style.backgroundColor
                                                const hasExplicit = !!styleBg && styleBg !== '' && styleBg !== 'inherit'
                                                if (hasExplicit) {
                                                    // Whitelist: if element carries data-bg-explicit we respect it
                                                    if (!d.hasAttribute('data-bg-explicit')) {
                                                        d.style.removeProperty('background-color')
                                                    }
                                                }
                                                // Always set variable-based background if no explicit override marker.
                                                if (!d.hasAttribute('data-bg-explicit')) {
                                                    d.style.backgroundColor = 'var(--overseer-link-proxy-bg)'
                                                }
                                            } catch(_) {}
                                        }
                                    }
                                } catch(_) { /* best-effort */ }
                                this._linkDepth -= 1
                                return
                            } else {
                                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested link rendering')
                            }
                            this._linkDepth -= 1
                        } else {
                            // Show minimal placeholder to indicate broken link
                            const placeholder = document.createElement('div')
                            placeholder.className = 'overseer-link-placeholder'
                            placeholder.textContent = '⚠ broken link: ' + String(linkVal)
                            placeholder.style.opacity = '0.7'
                            placeholder.style.fontStyle = 'italic'
                            element.appendChild(placeholder)
                            // Ensure phantom flag is cleared on broken link as well
                            try { element.removeAttribute('data-link-phantom') } catch(_) {}
                            // Also render any event controls present on this container
                            try { this.renderEventControls(node, element) } catch(_) {}
                            // Skip own children to avoid confusion
                            return
                        }
                    } catch (e) {
                        if (DEBUG_MODE) console.warn('Failed to render link target:', e)
                        const placeholder = document.createElement('div')
                        placeholder.className = 'overseer-link-placeholder'
                        placeholder.textContent = '⚠ link error'
                        placeholder.style.opacity = '0.7'
                        placeholder.style.fontStyle = 'italic'
                        element.appendChild(placeholder)
                        // Render any event controls even if link resolution failed
                        try { this.renderEventControls(node, element) } catch(_) {}
                        return
                    }
                }

                // A view holds no days of its own, and draws those of the calendar it shows.
                if ((node.children && Array.isArray(node.children)) || (nodeTypeLower === 'calendar' && this.calendarViewOf(node))) {
                    // For list nodes, render in UI-sorted order using _ui_sort_key
                    const renderChildren = () => {
                        // A tab sent as a stub holds nothing to draw yet: it is read whole when
                        // it is shown - see `readTabWhenShown`.
                        if (isStubTab(node)) {
                            const waiting = document.createElement('div')
                            waiting.className = 'tab-reading'
                            waiting.textContent = 'Loading…'
                            element.appendChild(waiting)
                            return
                        }
                        // A tree draws every row of itself, at every depth - see `treeOf`.
                        if (nodeTypeLower === 'list' && this.treeOf(node) && !this.entriesAreTabs(node)) {
                            this.drawTreeRows(element, node, path, nextInherited)
                            return
                        }
                        let children = node.children
                        if (nodeTypeLower === 'list') children = this.inDisplayOrder(node)
                        // A view draws the days of the calendar it shows, at their own paths, so
                        // that what is done in one is done to that day - see `calendarViewOf`.
                        const view = nodeTypeLower === 'calendar' ? this.calendarViewOf(node) : null
                        if (view) {
                            children = view.days
                            element.dataset.calendarView = view.at
                            element.dataset.calendarViewOf = view.path.join('/')
                        }
                        // A folded div draws its header and nothing under it.
                        const foldedAway = this.isFoldable(node) && this.isFolded(node, path)
                        const filteredChildren = foldedAway ? [] : children.filter(ch => this.shouldRenderChild(node, ch))
                        if (DEBUG_MODE) console.log('Rendering', filteredChildren.length, 'children for node:', node)
                        for (const child of filteredChildren) {
                            const seg = (child.name || child.node_type || child.type || 'child')
                            const childPath = view ? [...view.path, child.name] : this.childPathFor(node, child, path)
                            if (DEBUG_MODE) {
                                try {
                                    const dbgParent = node.name || node.node_type || node.type || 'unknown'
                                    const dbgChild = seg
                                    if (DEBUG_MODE) console.log(`[BG] pass to child parent=${dbgParent} child=${dbgChild} inheritedBg=${nextInherited.backgroundColor ?? 'null'}`)
                                } catch (_) { /* no-op */ }
                            }
                            this.renderNode(view ? this.dayAsViewed(node, child) : child, element, nextInherited, childPath)
                        }
                    }
                    renderChildren()
                    if (nodeTypeLower === 'grid') this.setUpGrid(element, node)
                    if (nodeTypeLower === 'array') this.setUpArray(element, node)
                    if (nodeTypeLower === 'calendar') this.setUpCalendar(element, node)
                    if (nodeTypeLower === 'list') {
                        this.setUpTree(element, node)
                        this.setUpTable(element, node)
                        this.drawEntriesLeftOut(element, node, path)
                        this.setUpBoard(element, node)
                        this.setUpCanvas(element, node)
                        this.makeEntriesMovable(element, node)
                    }
                } else {
                    if (DEBUG_MODE) console.log('No children for node:', node)
                    // An empty list still draws its heading, which is when a heading says most.
                    if (nodeTypeLower === 'list') {
                        this.setUpTable(element, node)
                        this.setUpBoard(element, node)
                        this.setUpCanvas(element, node)
                        this.makeEntriesMovable(element, node)
                    }
                }
            } catch (e) { if (DEBUG_MODE) console.warn('Style inheritance error:', e) }
        } else {
            if (DEBUG_MODE) console.warn('Failed to create element for node:', node)
        }
    }

    createNodeElement(node) {
        if (this.isTab(node)) return this.createTabElement(node)
        // Handle both possible node structures
        let nodeType = node.node_type || node.type || node.name || 'div'

        if (DEBUG_MODE) {
            if (DEBUG_MODE) console.log('[DEBUG] createNodeElement:', { nodeType, node });
            if (node.children && Array.isArray(node.children)) {
                if (DEBUG_MODE) console.log(`[DEBUG] Node ${nodeType} has ${node.children.length} children:`, node.children.map(c => ({ name: c.name, type: c.node_type, parameters: c.parameters })));
            }
        }

        switch (nodeType.toLowerCase()) {
            case '-':
                // Simple list entry (dash) parsed form
                return this.createListItemElement(node)
            case 'tab':
                return this.createTabElement(node)
            case 'div':
                return this.createDivElement(node)
            case 'list':
                return this.createListElement(node)
            case 'grid':
            case 'array':
            case 'calendar':
                return this.createGridElement(node)
            case 'string':
                return this.createStringElement(node)
            case 'textbox':
                return this.createTextboxElement(node)
            case 'text':
                return this.createTextElement(node)
            case 'tags':
                return this.createTagsElement(node)
            case 'enum':
                return this.createEnumElement(node)
            case 'int':
            case 'float':
                return this.createNumberElement(node)
            case 'date':
                return this.createDateElement(node)
            case 'timestamp':
                return this.createTimestampElement(node)
            case 'bool':
                return this.createBooleanElement(node)
            case 'button':
                return this.createButtonElement(node)
            case 'checkbox':
                return this.createCheckboxElement(node)
            case 'chart':
                return this.createChartElement(node)
            case 'image':
                return this.createImageElement(node)
            case 'audio':
                return this.createAudioElement(node)
            case 'mark':
                return this.createMarkElement(node)
            case 'mount':
                return this.createMountElement(node)
            default:
                // Treat unknown node types as divs (custom templates/components)
                return this.createDivElement(node)
        }
    }

    // The link the server sent worked out - each `$(...)` in it evaluated as a formula - if it did.
    workedOutLink(node) {
        const v = node && node.parameters ? node.parameters._computed_link : undefined
        if (v && typeof v === 'object' && typeof v.String === 'string') return v.String
        return typeof v === 'string' ? v : undefined
    }

    // Resolve a link value (string or object-wrapped String) to a target node and its disambiguated path array.
    // `workedOut` is the server's reading of the link, followed as it is when given.
    resolveLinkTarget(linkParam, currentPathArray, workedOut) {
        try {
            let linkStr = (typeof linkParam === 'string') ? linkParam
                : (linkParam && typeof linkParam === 'object' && linkParam.String !== undefined) ? linkParam.String
                : String(linkParam)
            const doc = (this.app && this.app.currentDocument) ? this.app.currentDocument : null
            if (!doc || !linkStr) return { targetNode: null, targetPath: null }
            // Without the server's reading, each $(...) inside the link - e.g.
            // "/Root/List[key=$(../selected_date)]" - is read here, as a path only: the page has
            // no formula evaluator. Brackets inside are counted, as the server counts them, so a
            // call is one $(...) that reads as nothing rather than a path cut at its own `)`.
            const eachFormula = (s, read) => {
                let out = ''
                let rest = String(s)
                for (let open = rest.indexOf('$('); open >= 0; open = rest.indexOf('$(')) {
                    out += rest.slice(0, open)
                    let depth = 1
                    let close = open + 2
                    for (; close < rest.length && depth > 0; close++) {
                        if (rest[close] === '(') depth++
                        else if (rest[close] === ')') depth--
                    }
                    if (depth > 0) return out + rest.slice(open)
                    out += read(rest.slice(open + 2, close - 1))
                    rest = rest.slice(close)
                }
                return out + rest
            }
            const interpolate = (s) => {
                try {
                    return eachFormula(s, (expr) => {
                        const e = String(expr || '').trim()
                        // Only support absolute/relative path reads for now
                        // e.g., ../selected_date or /Root/A/B
                        // Evaluate relative to the CURRENT node, not its parent (the resolver bases on parent)
                        const baseForExpr = Array.isArray(currentPathArray) ? currentPathArray.concat(['<self>']) : ['<self>']
                        const target = this.resolvePathStringToNode(doc, baseForExpr, e)
                        if (target && target.node) {
                            // Prefer raw underlying value (unformatted) for link keys to avoid timezone drift
                            try {
                                const params = target.node.parameters || {}
                                const raw = (params._computed_value !== undefined) ? params._computed_value : params.value
                                if (raw !== undefined && raw !== null) {
                                    if (typeof raw === 'object') {
                                        if (raw.Timestamp !== undefined) return String(raw.Timestamp)
                                        if (raw.Date !== undefined) return String(raw.Date)
                                        if (raw.String !== undefined) return String(raw.String)
                                        if (raw.Integer !== undefined) return String(raw.Integer)
                                        if (raw.Float !== undefined) return String(raw.Float)
                                        if (raw.Boolean !== undefined) return String(raw.Boolean)
                                    } else {
                                        return String(raw)
                                    }
                                }
                            } catch(_) { /* fall back to display value */ }
                            const v = this.getNodeValue(target.node)
                            return (v === null || v === undefined) ? '' : String(v)
                        }
                        return ''
                    })
                } catch(_) { return s }
            }
            linkStr = (typeof workedOut === 'string') ? workedOut : interpolate(linkStr)
            const resolved = this.resolvePathStringToNode(doc, currentPathArray, String(linkStr))
            if (resolved && resolved.phantomMeta) {
                return { targetNode: null, targetPath: null, phantomPreviewNode: resolved.phantomPreviewNode, phantomMeta: resolved.phantomMeta, computedLink: linkStr }
            }
            const { node, path } = resolved
            return { targetNode: node, targetPath: path, phantomPreviewNode: null, phantomMeta: null, computedLink: linkStr }
        } catch (_) {
            return { targetNode: null, targetPath: null, computedLink: undefined }
        }
    }

    // Resolve a path string to a node and canonical path array with name#k disambiguation
    // Supports:
    // - absolute paths starting with '/'
    // - relative paths from the parent of currentPathArray
    // - ordinal suffixes using name#k (existing)
    // - list indexing via bracket syntax: List[2] -> selects the 3rd list item (0-based)
    // - list key selection via bracket syntax: List[id=foo] -> selects item whose field 'id' equals 'foo'
    resolvePathStringToNode(documentArray, currentPathArray, pathStr) {
        const segsRaw = String(pathStr).split('/').filter(s => s.length > 0)
        let startNodes = documentArray
        let basePath = []
        if (String(pathStr).startsWith('/')) {
            // Absolute from root; first segment must match a root node name
            if (segsRaw.length === 0) return { node: null, path: null }
        } else {
            // Relative: start from parent of current node path
            const parentPath = Array.isArray(currentPathArray) ? currentPathArray.slice(0, -1) : []
            // Resolve parentPath into a concrete node to get its children
            const parentNode = this.findNodeByPath(documentArray, parentPath)
            // A node written `{}` comes from the server with no `children` at all; it is still
            // where the path starts, or `..` would climb from the top of the document.
            if (parentNode) {
                startNodes = Array.isArray(parentNode.children) ? parentNode.children : []
                basePath = parentPath.slice()
            }
        }

        // Helper: parse an ordinal suffix (e.g., "Title#1") into base name + ordinal integer
        const parseSeg = (seg) => {
            if (typeof seg !== 'string') return { base: String(seg), ord: 0 }
            const idx = seg.lastIndexOf('#')
            if (idx > 0) {
                const base = seg.slice(0, idx)
                const ordStr = seg.slice(idx + 1)
                const ord = Math.max(0, parseInt(ordStr, 10) || 0)
                return { base, ord }
            }
            return { base: seg, ord: 0 }
        }
        // Helper: stringify an OverseerValue into a JS primitive for comparison/rendering
        const toPrimitive = (val) => {
            if (val === null || val === undefined) return null
            if (typeof val !== 'object') return val
            if ('String' in val) return String(val.String)
            if ('Integer' in val) return Number(val.Integer)
            if ('Float' in val) return floatOf(val.Float)
            if ('Boolean' in val) return !!val.Boolean
            if ('Date' in val) return String(val.Date)
            if ('Timestamp' in val) return String(val.Timestamp)
            return String(val)
        }
        // Helper: get a child field value by name from a complex node
        const getFieldValue = (node, fieldName) => {
            try {
                if (!node || !Array.isArray(node.children)) return null
                const ch = this.columnField(node, fieldName)
                if (!ch) return null
                const v = ch.parameters ? (ch.parameters._computed_value ?? ch.parameters.value) : undefined
                return toPrimitive(v)
            } catch { return null }
        }

        let currentNodes = startNodes
        let outPath = basePath
        let currentNode = null
        for (let i = 0; i < segsRaw.length; i++) {
            let raw = segsRaw[i]
            if (!Array.isArray(currentNodes)) return { node: null, path: null }

            // Support explicit current and parent directory semantics in relative paths
            if (raw === '.' || raw === '') {
                // no-op, stay at current level
                currentNode = this.findNodeByPath(documentArray, outPath) || currentNode
                continue
            }
            if (raw === '..') {
                // Move up one level in base path and reset currentNodes accordingly
                outPath = outPath.slice(0, -1)
                const parentNode = this.findNodeByPath(documentArray, outPath)
                currentNodes = outPath.length === 0 || !parentNode ? documentArray
                    : (Array.isArray(parentNode.children) ? parentNode.children : [])
                currentNode = parentNode || null
                continue
            }
            currentNodes = this.namedLevel(currentNodes)

            // Support bracket syntax on this segment: Name[expr]
            // expr can be a numeric index (0-based) or key selection key=value
            const bracket = (typeof raw === 'string') ? raw.match(/^(.*)\[(.+)\]$/) : null
            if (bracket) {
                // baseName may itself have an ordinal suffix (#k).
                const baseNameRaw = bracket[1]
                const selectorRaw = bracket[2]
                const { base: baseName, ord: baseOrd } = parseSeg(baseNameRaw)
                // First pick the base node among currentNodes
                const baseMatches = currentNodes.filter(n => (n && n.name === baseName))
                if (baseMatches.length === 0) return { node: null, path: null }
                const basePicked = baseMatches[baseOrd] || baseMatches[0]
                // Canonicalize base segment with its actual ordinal
                const idxBase = currentNodes.findIndex(n => n === basePicked)
                const actualBaseOrd = currentNodes.slice(0, idxBase).filter(n => n && n.name === baseName).length
                const baseSegWithOrd = actualBaseOrd > 0 ? `${baseName}#${actualBaseOrd}` : baseName
                outPath = outPath.concat([baseSegWithOrd])

                // Now select child under the picked base
                const children = Array.isArray(basePicked.children) ? basePicked.children : []
                if (!Array.isArray(children)) return { node: null, path: null }

                // Determine selection type: numeric index or key=value
                let pickedChild = null
                const numIdx = selectorRaw.match(/^\s*(\d+)\s*$/)
                if (numIdx) {
                    const k = parseInt(numIdx[1], 10)
                    pickedChild = (k >= 0 && k < children.length) ? children[k] : null
                } else {
                    // key selection: fieldName=value (value may be quoted; allow empty)
                    const kv = selectorRaw.match(/^\s*([A-Za-z0-9_]+)\s*=\s*(.*)\s*$/)
                    if (!kv) return { node: null, path: null }
                    let keyField = kv[1]
                    let rhs = kv[2]
                    // Strip quotes if present
                    if ((rhs.startsWith('"') && rhs.endsWith('"')) || (rhs.startsWith("'") && rhs.endsWith("'"))) {
                        rhs = rhs.slice(1, -1)
                    }
                    // Try number if purely numeric
                    const rhsPrim = /^-?\d+(?:\.\d+)?$/.test(rhs) && rhs !== '' ? Number(rhs) : rhs
                    // Normalize by keyPrecision when present (e.g., day precision for dates)
                    const keyPrecisionRaw = basePicked?.parameters?.keyPrecision || basePicked?.parameters?._computed_keyPrecision
                    const keyPrecision = (typeof keyPrecisionRaw === 'object' && keyPrecisionRaw.String !== undefined) ? String(keyPrecisionRaw.String) : (typeof keyPrecisionRaw === 'string' ? keyPrecisionRaw : '')
                    const normalizeByPrecision = (prec, val) => this.keyReadsAs(prec, val)
                    // If selector used 'key=value', use the list's configured key field name
                    if (keyField.toLowerCase() === 'key') {
                        try {
                            const listKey = basePicked?.parameters?.key || basePicked?.parameters?._computed_key
                            if (typeof listKey === 'string') keyField = listKey
                            else if (listKey && typeof listKey === 'object' && listKey.String !== undefined) keyField = String(listKey.String)
                        } catch(_) {}
                    }
                    const rhsNorm = normalizeByPrecision(keyPrecision, rhsPrim)
                    // An empty key names no entry: read as '', it would match the first entry
                    // whose key field this walk could not read.
                    pickedChild = rhsNorm === '' ? null : children.find(ch => {
                        const v = getFieldValue(ch, keyField)
                        const vNorm = normalizeByPrecision(keyPrecision, v)
                        // Loose equality on normalized values
                        return (vNorm == rhsNorm)
                    }) || null

                    // If no such item exists (or key empty), construct a phantom preview and return with meta
                    if (!pickedChild) {
                        // Determine template name
                        let tmplName = null
                        try {
                            const entry = basePicked?.parameters?.entry
                            if (entry) {
                                if (typeof entry === 'string') tmplName = entry
                                else if (typeof entry === 'object' && entry.Template !== undefined) tmplName = String(entry.Template)
                                else if (typeof entry === 'object' && entry.String !== undefined) tmplName = String(entry.String)
                            }
                        } catch(_) {}
                        if (tmplName && tmplName.startsWith('<') && tmplName.endsWith('>') && tmplName.length >= 2) {
                            tmplName = tmplName.slice(1, -1)
                        }
                        const previewItem = this._buildPhantomItemPreview(documentArray, basePicked, tmplName, keyField, rhsNorm)
                        // Follow remaining segments (if any) into preview tree
                        let previewNode = previewItem
                        let relNodes = Array.isArray(previewItem.children) ? previewItem.children : []
                        const tail = segsRaw.slice(i + 1)
                        let tailPath = []
                        for (const t of tail) {
                            const { base: tb, ord: to } = parseSeg(t)
                            relNodes = this.namedLevel(relNodes)
                            const matches = relNodes.filter(n => n && n.name === tb)
                            if (matches.length === 0) { previewNode = null; break }
                            const picked = matches[to] || matches[0]
                            const idxp = relNodes.findIndex(n => n === picked)
                            const aord = relNodes.slice(0, idxp).filter(n => n && n.name === tb).length
                            const segWithOrd = aord > 0 ? `${tb}#${aord}` : tb
                            tailPath.push(segWithOrd)
                            previewNode = picked
                            relNodes = Array.isArray(picked.children) ? picked.children : []
                        }
                        // Pack meta
                        const phantomMeta = {
                            listPath: outPath.slice(),
                            keyField,
                            keyValue: rhsNorm,
                            templateName: tmplName,
                            tailSegments: segsRaw.slice(i + 1)
                        }
                        return { node: null, path: null, phantomMeta, phantomPreviewNode: previewNode || previewItem }
                    }
                }

                if (!pickedChild) return { node: null, path: null }
                // Append canonical child segment using its display name + ordinal among siblings
                const childBase = (pickedChild.name || pickedChild.node_type || pickedChild.type || 'child')
                const idxChild = children.findIndex(n => n === pickedChild)
                const childOrd = children.slice(0, idxChild).filter(n => (n && (n.name || n.node_type || n.type) === childBase)).length
                const childSeg = childOrd > 0 ? `${childBase}#${childOrd}` : childBase
                outPath = outPath.concat([childSeg])
                currentNode = pickedChild
                currentNodes = Array.isArray(pickedChild.children) ? pickedChild.children : []
                continue
            }

            // Default: support name and optional #ordinal suffix
            const { base, ord } = parseSeg(raw)
            // Choose among children by exact base name match and ordinal
            const matches = currentNodes.filter(n => (n && (n.name === base)))
            if (matches.length === 0) return { node: null, path: null }
            const picked = matches[ord] || matches[0]
            // Determine actual ordinal of picked among siblings with same base name
            const idxOfPicked = currentNodes.findIndex(n => n === picked)
            const actualOrd = currentNodes.slice(0, idxOfPicked).filter(n => n && n.name === base).length
            const segWithOrd = actualOrd > 0 ? `${base}#${actualOrd}` : base
            outPath = outPath.concat([segWithOrd])
            currentNode = picked
            currentNodes = Array.isArray(picked.children) ? picked.children : []
        }
    return { node: currentNode, path: outPath }
    }

    // Mount placeholder renderer (Phase 1): shows summary/placeholder, defers loading
    createMountElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-div overseer-mount'

        // A mount brought in on open and there now has nothing to load and nothing to report:
        // it draws what it holds and no more, as a project's definition does in its tracker.
        const lazy = this.getParameterValue(node, 'lazy')
        const notLazy = lazy === false || String(lazy).trim().toLowerCase() === 'false'
        if (notLazy && this.getParameterValue(node, '_mount_status') === 'loaded'
            && !this.getParameterValue(node, '_mount_error')) {
            container.classList.add('mount-in-place')
            this.applyLayoutStyles(container, node)
            this.applyNodeStyles(container, node)
            return container
        }

        // Header/title from placeholder or source
        const placeholder = this.getParameterValue(node, 'placeholder') || ''
        const source = this.getParameterValue(node, 'source') || ''
        const title = document.createElement('div')
        title.className = 'mount-title'
        title.textContent = placeholder ? String(placeholder) : (source ? String(source) : 'Mount')
        container.appendChild(title)

        // Status line (reflects _mount_status if present)
        const status = document.createElement('div')
        status.className = 'mount-status'
        const st = this.getParameterValue(node, '_mount_status') || 'unloaded'
        status.textContent = `Status: ${st}`
        container.appendChild(status)

        // Error details (if any)
        const err = this.getParameterValue(node, '_mount_error')
        if (err) {
            const errDiv = document.createElement('div')
            errDiv.className = 'mount-error'
            errDiv.textContent = String(err)
            // basic inline style to highlight error without relying on external CSS
            errDiv.style.color = '#b00020'
            errDiv.style.marginTop = '4px'
            container.appendChild(errDiv)
        }

        // Load button (emits 'load' event; backend handling will come later)
        const btn = document.createElement('button')
        btn.className = 'overseer-button'
        const icon = (this.getParameterValue(node, 'icon') || '').toString().trim()
        if (icon) {
            btn.classList.add('icon-button')
            btn.appendChild(this.createIconElement(icon))
            const title = textWithoutIcons(this.getParameterValue(node, 'label') || '') || icon
            if (title) btn.setAttribute('aria-label', String(title))
            if (!this.sayOnHover(btn, node, String(title)) && title) btn.title = String(title)
        } else {
            const label = this.getParameterValue(node, 'label') || 'Load'
            const labelSpan = document.createElement('span')
            labelSpan.className = 'overseer-button-label'
            this.setTextWithIcons(labelSpan, label)
            btn.appendChild(labelSpan)
        }
        btn.addEventListener('click', async () => {
            if (btn.disabled) return
            // The children, not the text: a label's icons would not come back from its text.
            const prev = Array.from(btn.childNodes)
            btn.disabled = true
            btn.textContent = 'Loading…'
            try {
                await this.emitEvent(node, container, 'load')
            } catch (e) {
                // backend surfaces errors via _mount_error
            } finally {
                btn.disabled = false
                btn.replaceChildren(...prev)
            }
        })
        container.appendChild(btn)

    // Apply general styles
    this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * A tab: one page of whatever holds it.
     *
     * The tabs that share a parent are one tab system - a bar of their labels and a page each, one
     * showing at a time - standing where the first of them stands among the parent's children; see
     * `placeTab`. At the top of a document the parent is the document, and the bar is the page-wide
     * one above it. Anywhere else the system is drawn in place: in a div, in a list whose entries
     * are tabs, in another tab.
     *
     * Grouped by parent rather than by standing next to each other. Siblings are siblings, and two
     * of them being adjacent says nothing about belonging together; two tab systems at one level
     * are two divs, each holding its own.
     *
     * Only the page is made here. What the tab holds is drawn into it as into a div, and it is put
     * in its system when it is put in its parent.
     */
    createTabElement(node) {
        const page = document.createElement('div')
        page.className = 'tab-page'
        // A tab that says how to arrange what it holds is arranged so. One that says nothing is
        // drawn as a tab always was, so no document that already has tabs moves.
        const stated = this.getParameterValue(node, 'layout')
        if (stated) page.classList.add(`layout-${String(stated)}`)
        this.applyNodeStyles(page, node)
        return page
    }

    /// Put a tab's page in its parent's tab system, making the system if this is its first tab.
    placeTab(page, node, container, path) {
        // Drawn again on its own - see `repaintTab` - and put back by whoever asked for that.
        if (this._drawingOneTab === node) {
            container.appendChild(page)
            return
        }
        if (container === this.contentDisplay) {
            this.placeTopLevelTab(page, node, container)
            return
        }
        let system = Array.from(container.children).find((c) => c.classList && c.classList.contains('overseer-tabs'))
        if (!system) {
            system = document.createElement('div')
            system.className = 'overseer-tabs'
            // The parent's layout places the bar - beside the pages when the parent lays its
            // children out in a row, above them otherwise. That is all `layout` means anywhere,
            // applied to the system as one of the parent's children.
            if (container.classList.contains('layout-horizontal')) system.classList.add('tabs-beside')
            const bar = document.createElement('div')
            bar.className = 'tab-bar'
            bar.setAttribute('role', 'tablist')
            this.drawInKindLook(bar)
            const pages = document.createElement('div')
            pages.className = 'tab-pages'
            system.append(bar, pages)
            system.dataset.tabsOf = container.dataset.path || JSON.stringify((path || []).slice(0, -1))
            container.appendChild(system)
        }
        const bar = system.firstElementChild
        const pages = system.lastElementChild
        const key = system.dataset.tabsOf
        const id = this.tabIdAmong(pages.children, node)
        page.dataset.tabId = id
        pages.appendChild(page)
        bar.appendChild(this.tabHeader(node, id, () => this.showTab(bar, pages, key, id)))
        this.showTabOnArrival(bar, pages, key, id)
    }

    /// The top of a document: the page goes in the document, its header in the bar above it.
    placeTopLevelTab(page, node, container) {
        page.classList.add('tab-content')
        const bar = this.tabContainer
        // No bar - headless, or a test that leaves it out - and nothing to choose with: shown.
        if (!bar) {
            container.appendChild(page)
            return
        }
        const id = this.tabIdAmong(Array.from(container.children).filter((c) => c.classList.contains('tab-content')), node)
        page.dataset.tabId = id
        container.appendChild(page)
        const header = this.tabHeader(node, id, () => this.showTab(bar, container, 'document', id))
        const existing = Array.from(bar.children).find((b) => b.dataset && b.dataset.tabId === id)
        if (existing) bar.replaceChild(header, existing)
        else bar.appendChild(header)
        this.showTabOnArrival(bar, container, 'document', id)
    }

    /// What a tab is known by in its system: its name, numbered when another tab there has it -
    /// two unnamed tabs are both called `tab`.
    tabIdAmong(pages, node) {
        const name = node.name || 'tab'
        const taken = Array.from(pages).filter((p) => p.dataset && p.dataset.tabId !== undefined
            && (p.dataset.tabId === name || p.dataset.tabId.startsWith(`${name}#`))).length
        return taken ? `${name}#${taken}` : name
    }

    /// A tab's header: its label, and what it says on hover - its own, never what it hands down.
    tabHeader(node, id, choose) {
        const header = document.createElement('button')
        header.className = 'tab-button'
        header.setAttribute('role', 'tab')
        header.dataset.tab = node.name || ''
        header.dataset.tabId = id
        this.labelTabHeader(header, node)
        header.addEventListener('click', choose)
        return header
    }

    labelTabHeader(header, node) {
        this.setTextWithIcons(header, this.getParameterValue(node, 'label') || node.name || 'Tab')
        // A sentence. `true` would say the label, which the header already shows.
        const said = this.getParameterValue(node, 'hover-text')
        const text = (typeof said === 'string' && said !== 'true' && said !== 'false') ? said.trim() : ''
        if (text) header.dataset.hoverText = text
        else delete header.dataset.hoverText
    }

    /// Show one tab of a system and hide the rest, remembering the choice unless told not to.
    showTab(bar, pages, key, id, remember = true) {
        for (const page of pages.children) {
            if (page.dataset && page.dataset.tabId !== undefined) {
                page.style.display = page.dataset.tabId === id ? '' : 'none'
            }
        }
        for (const header of bar.children) {
            const on = !!(header.dataset && header.dataset.tabId === id)
            header.classList.toggle('active', on)
            header.setAttribute('aria-selected', on ? 'true' : 'false')
        }
        bar.dataset.showing = id
        if (remember) this.rememberTab(key, id)
        this.readTabWhenShown(pages, id)
    }

    /// Once the drawing that showed it is done - a tab shown for a moment while the drawing
    /// reaches the one chosen is not read - remember which tab of its system is shown, for the
    /// next open to ask for it whole, and read it whole if it came as a stub.
    readTabWhenShown(pages, id) {
        const page = Array.from(pages.children).find((p) => p.dataset && p.dataset.tabId === id)
        const node = page && page.dataset.uid && this._uidToNode ? this._uidToNode.get(page.dataset.uid) : null
        if (!node) return
        setTimeout(() => {
            if (!page.isConnected || page.style.display === 'none') return
            const doc = this.app && this.app.currentDocument
            const at = doc ? this.indexPathOf(doc, node) : null
            if (!at) return
            rememberWholeTab(this.app.currentFile, at)
            if (isStubTab(node) && typeof this.app.readTab === 'function') this.app.readTab(node)
        }, 0)
    }

    /// Draw the whole tab read for a stub in the stub's place, shown or hidden as it was.
    redrawStubbedTab(stub, tab) {
        const page = this.drawnElementOf(stub)
        if (!page || !page.classList.contains('tab-page') || !page.parentElement) {
            this.renderDocument(this.app.currentDocument)
            return
        }
        const path = Array.isArray(stub.__overseer_path) ? stub.__overseer_path : []
        this.repaintTab(tab, page, path, { backgroundColor: this.colourHandedAt(page.parentElement) })
        try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
        try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
    }

    /// The stub a node stands in, or null: the node itself when it is one.
    stubAround(node) {
        for (let at = node; at; at = this.parentOf(at)) {
            if (isStubTab(at)) return at
        }
        return null
    }

    stubsInDocument() {
        return stubsIn(this.app && this.app.currentDocument)
    }

    /// The node at an index path, or null.
    nodeAtIndexPath(doc, path) {
        let level = doc
        let node = null
        for (const index of path || []) {
            node = level && level[index]
            if (!node) return null
            level = node.children || []
        }
        return node
    }

    /// As each tab is put in its system: the one chosen this session, as soon as it arrives; until
    /// then - or if it is gone - the first.
    showTabOnArrival(bar, pages, key, id) {
        if (!bar.dataset.showing || id === this.rememberedTab(key)) {
            this.showTab(bar, pages, key, id, false)
            return
        }
        const page = Array.from(pages.children).find((p) => p.dataset && p.dataset.tabId === id)
        if (page) page.style.display = 'none'
    }

    /// Which tab was chosen, for this document and this system, for as long as the browser tab is
    /// open - as a value marked `guarded` is the viewer's: never written to the file, never
    /// anyone else's, and still there after a reload.
    tabMemoryKey(key) {
        const file = (this.app && this.app.currentFile) || ''
        return `overseer.tab|${file}|${key}`
    }

    rememberTab(key, id) {
        if (!this._tabsChosen) this._tabsChosen = new Map()
        const at = this.tabMemoryKey(key)
        this._tabsChosen.set(at, id)
        try { sessionStorage.setItem(at, id) } catch (_) { /* this page's memory still has it */ }
    }

    rememberedTab(key) {
        const at = this.tabMemoryKey(key)
        if (this._tabsChosen && this._tabsChosen.has(at)) return this._tabsChosen.get(at)
        try { return sessionStorage.getItem(at) } catch (_) { return null }
    }

    /// Draw one tab again where it stands: its page swapped for a new one, showing or not as the old
    /// one was, and its header brought up to date - rather than drawn as the first tab of a new
    /// system in whatever it was drawn into.
    ///
    /// A tab is drawn again on its own whenever its own parameters change, which an event does
    /// every time it touches a list inside the tab: the resolver records the overrides on it.
    repaintTab(node, oldPage, path, inherited) {
        const parent = oldPage.parentElement
        if (!parent) return false
        const header = this.headerOfTabPage(oldPage)
        const wrapper = document.createElement('div')
        this._drawingOneTab = node
        try {
            this.renderNode(node, wrapper, inherited || {}, path)
        } finally {
            this._drawingOneTab = null
        }
        const fresh = wrapper.firstElementChild
        if (!fresh) {
            // Hidden since: the page and its header go.
            if (header) header.remove()
            oldPage.remove()
            return true
        }
        fresh.dataset.tabId = oldPage.dataset.tabId
        if (oldPage.classList.contains('tab-content')) fresh.classList.add('tab-content')
        fresh.style.display = oldPage.style.display
        parent.replaceChild(fresh, oldPage)
        if (header) this.labelTabHeader(header, node)
        return true
    }

    /// The header that shows and hides this page.
    headerOfTabPage(page) {
        const id = page.dataset && page.dataset.tabId
        if (id === undefined) return null
        const bar = page.classList.contains('tab-content')
            ? this.tabContainer
            : page.parentElement && page.parentElement.parentElement && page.parentElement.parentElement.firstElementChild
        if (!bar) return null
        return Array.from(bar.children).find((b) => b.dataset && b.dataset.tabId === id) || null
    }

    /// Whether a list's entries are tabs, which draw as one system rather than as rows - so the
    /// ways of repainting a list entry by entry do not apply to it.
    entriesAreTabs(list) {
        return (list.children || []).some((c) => this.isTab(c))
    }

    /// Whether a node is a tab: written as one, or made from a template that is one - an entry of a
    /// list takes its template's name for a type, and keeps what it was made from beside it.
    isTab(node) {
        if (!node) return false
        if ((node.node_type || node.type || '').toLowerCase() === 'tab') return true
        return String(this.getParameterValue(node, '_original_type') || '').toLowerCase() === 'tab'
    }

    /// How narrow a column may get before the row holds one fewer.
    ///
    /// `flow` fits as many equal columns as it can, and what "as many as it can" means depends
    /// entirely on how much room a card needs to stay readable - which the document knows and
    /// the stylesheet cannot. Given none, the sheet's own minimum applies.
    applyFlowColumns(element, node, layout) {
        if (layout !== 'flow') return
        const raw = this.getParameterValue(node, 'min-width')
        if (raw === null || raw === undefined) return
        const min = this.convertCssSizeValue(raw)
        if (!min) return
        element.style.gridTemplateColumns = `repeat(auto-fit, minmax(${min}, 1fr))`
    }

    createDivElement(node) {
        const div = document.createElement('div')
        div.className = 'overseer-div'

        // A div written without a name groups its children for layout and stands for nothing
        // itself - the same rule the addresses, the formulas and the actions follow. Drawing it
        // a box of its own is the visual version of giving it an address: every group added for
        // arrangement becomes another frame, and the borders stop meaning anything.
        const isWrapper = node.is_hierarchy_transparent &&
            (!node.name || node.name === node.node_type)
        if (isWrapper) {
            div.classList.add('layout-wrapper')
        }

        if (node.name) {
            div.setAttribute('data-name', node.name)
        }
    // legacy div hidden handling removed in favor of global hidden check
        
        // Apply layout (use effective layout calculated by resolver, or fall back to explicit parameter)
        const layout = this.getEffectiveLayout(node)
        div.classList.add(`layout-${layout}`)
        this.applyFlowColumns(div, node, layout)
        
        this.sayOnHover(div, node, textWithoutIcons(this.getParameterValue(node, 'label') || ''),
            { fromContext: false })

        // Apply spacing and margins
        this.applyLayoutStyles(div, node)
        this.applyNodeStyles(div, node)
        return div
    }

    /// A grid: its cells in rows and columns, each drawn as its template is. The resolver gives
    /// them in order, row by row, so the cells are placed by the order they are drawn in rather
    /// than each by a place of its own, which a cell drawn again after an edit would lose.
    createGridElement(node) {
        const grid = document.createElement('div')
        grid.className = 'overseer-grid'
        if (node.name) grid.setAttribute('data-name', node.name)
        this.applyLayoutStyles(grid, node)
        this.applyNodeStyles(grid, node)
        return grid
    }

    /// The grid's size, and its headings - column letters above, row numbers to the left -
    /// unless it says `header=false`.
    setUpGrid(element, node) {
        const columns = Number(this.getParameterValue(node, 'columns')) || 0
        if (columns <= 0) return
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        element.style.gridTemplateColumns = (headed ? 'auto ' : '') + `repeat(${columns}, minmax(0, 1fr))`
        if (!headed) return
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const cells = Array.from(element.children).filter(el => el.dataset && el.dataset.path)
        const first = cells[0] || null
        element.insertBefore(heading('', 'corner'), first)
        for (let c = 0; c < columns; c++) element.insertBefore(heading(gridColumnLetters(c), 'column'), first)
        let row = null
        for (const cell of cells) {
            let name = ''
            try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no place */ }
            const place = gridCellPlace(name)
            if (!place || place.row === row) continue
            row = place.row
            element.insertBefore(heading(String(row + 1), 'row'), cell)
        }
    }

    /// An array: one row of a grid, headed by its letters, or with `layout="vertical"` one
    /// column with the letters to the left. `header=false` leaves them out.
    setUpArray(element, node) {
        const length = Number(this.getParameterValue(node, 'length')) || 0
        if (length <= 0) return
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        const vertical = String(this.getParameterValue(node, 'layout') || '').toLowerCase() === 'vertical'
        element.style.gridTemplateColumns = vertical
            ? (headed ? 'auto ' : '') + 'minmax(0, 1fr)'
            : `repeat(${length}, minmax(0, 1fr))`
        if (!headed) return
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const cells = Array.from(element.children).filter(el => el.dataset && el.dataset.path)
        if (vertical) {
            for (const cell of cells) {
                let name = ''
                try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no place */ }
                element.insertBefore(heading(name, 'row'), cell)
            }
        } else {
            const first = cells[0] || null
            for (let c = 0; c < length; c++) element.insertBefore(heading(gridColumnLetters(c), 'column'), first)
        }
    }

    /// A calendar: its days in view, drawn as `view=` says - `agenda` (one to a row, the date to
    /// the left; the default), `day`, `week`, `month` or `year` (the heatmap). `header=false`
    /// leaves the headings out.
    ///
    /// As in a grid, every day is placed by the order it is drawn in, never by a place of its
    /// own: a day drawn again after an edit replaces its element, and would lose one. So the
    /// days are put in order here, with blanks for the days of a week that are not in view.
    /// A calendar with `of=` is a view of another: the server marks it with that calendar's
    /// address and its own, and each day of that calendar with whether it is in the view's range.
    /// The view draws those days where they are, `Days/2026-11-04`, so an edit or a press in one
    /// writes the day itself. Null for any other calendar, and for a view of nothing.
    calendarViewOf(node) {
        const of = this.getParameterValue(node, '_view_of')
        const at = this.getParameterValue(node, '_view_at')
        if (typeof of !== 'string' || !of || typeof at !== 'string') return null
        const path = of.split('/')
        const target = this.findNodeByPath(this.app.currentDocument, path)
        return { at, path, days: Array.isArray(target?.children) ? target.children : [] }
    }

    /// A day as a view draws it: with what the view's own `entry=` gives it over its own
    /// parameters - `_view@<view>@background-color`, worked out at the day on the server. The day
    /// itself when the view gives nothing.
    dayAsViewed(view, day) {
        const at = this.getParameterValue(view, '_view_at')
        const prefix = `_view@${at}@`
        const own = day?.parameters || {}
        const given = Object.keys(own).filter(key => key.startsWith(prefix))
        if (!at || !given.length) return day
        const parameters = { ...own }
        for (const key of given) {
            const name = key.slice(prefix.length)
            parameters[name] = own[key]
            if (own[`_computed_${key}`] !== undefined) parameters[`_computed_${name}`] = own[`_computed_${key}`]
            else delete parameters[`_computed_${name}`]
        }
        return { ...day, parameters }
    }

    /// Draws again the days a view shows of what was just drawn at `pathArray` elsewhere: every
    /// view of the calendar there, or the same day in every view showing it. A day is in the page
    /// once for each calendar showing it, and a repaint finds only one of them by its path.
    repaintCalendarViews(documentArray, pathArray, except) {
        const key = pathArray.join('/')
        const wanted = JSON.stringify(pathArray)
        for (const viewEl of Array.from(this.scopedAll('[data-calendar-view]'))) {
            if (except && (viewEl === except || except.contains(viewEl))) continue
            let viewPath = null
            try { viewPath = JSON.parse(viewEl.dataset.path || 'null') } catch (_) { viewPath = null }
            if (!Array.isArray(viewPath)) continue
            if (viewEl.dataset.calendarViewOf === key) {
                this._rerenderSubtree(documentArray, viewPath)
                continue
            }
            const view = this.findNodeByPath(documentArray, viewPath)
            const day = view && this.findNodeByPath(documentArray, pathArray)
            if (!day) continue
            for (const cell of Array.from(viewEl.children)) {
                if (cell.getAttribute('data-path') !== wanted) continue
                const wrapper = document.createElement('div')
                this.renderNode(this.dayAsViewed(view, day), wrapper, { backgroundColor: this.colourHandedAt(viewEl) }, pathArray)
                if (wrapper.firstElementChild) viewEl.replaceChild(wrapper.firstElementChild, cell)
            }
        }
    }

    /// Lays each view's own styles over the days it shows again, from the document as it is now:
    /// a value edited elsewhere moves a heatmap's colour without the day being drawn again.
    restyleCalendarViews(documentArray) {
        for (const viewEl of Array.from(this.scopedAll('[data-calendar-view]'))) {
            let view = null
            try { view = this.findNodeByPath(documentArray, JSON.parse(viewEl.dataset.path || '[]')) } catch (_) { view = null }
            if (!view) continue
            for (const cell of Array.from(viewEl.children)) {
                if (!cell.dataset || !cell.dataset.path) continue
                let day = null
                try { day = this.findNodeByPath(documentArray, JSON.parse(cell.dataset.path)) } catch (_) { day = null }
                const viewed = day && this.dayAsViewed(view, day)
                if (!viewed || viewed === day) continue
                cell.style.backgroundColor = ''
                this.applyNodeStyles(cell, viewed)
            }
        }
    }

    setUpCalendar(element, node) {
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        const asked = String(this.getParameterValue(node, 'view') || this.getParameterValue(node, 'layout') || '').toLowerCase()
        const layout = CALENDAR_LAYOUTS.includes(asked) ? asked : 'agenda'
        element.classList.add('overseer-calendar', `calendar-${layout}`)

        // The day its weeks start on, Monday 0: the nearest `week_start`, which the server settled
        // from the locale where the settings say "system", and Monday where nothing says one, as
        // the server counts a week's span.
        const said = WEEK_DAYS.indexOf(String(this.contextAt(node, 'week_start') ?? '').trim().toLowerCase())
        const start = said >= 0 ? said : 0
        const weekday = (ms) => WEEKDAY_NAMES[calendarWeekday(ms)]

        const days = []
        for (const cell of Array.from(element.children).filter(el => el.dataset && el.dataset.path)) {
            let name = ''
            try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no day */ }
            const ms = calendarDay(name)
            if (ms !== null) days.push({ cell, name, ms })
        }
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const blank = () => {
            const b = document.createElement('div')
            b.className = 'overseer-calendar-blank'
            return b
        }
        // The days by their weeks, each from its first day, each a day in view or null.
        const weeks = () => {
            const byDay = new Map(days.map(d => [d.ms, d]))
            const out = []
            if (!days.length) return out
            const first = days[0].ms - ((calendarWeekday(days[0].ms) - start + 7) % 7) * DAY_MS
            const last = days[days.length - 1].ms
            for (let begins = first; begins <= last; begins += 7 * DAY_MS) {
                out.push(Array.from({ length: 7 }, (_, i) => ({ ms: begins + i * DAY_MS, day: byDay.get(begins + i * DAY_MS) || null })))
            }
            return out
        }
        const put = (items) => { for (const item of items) element.appendChild(item) }
        // Nothing is drawn after the last day: blanks there would only make the grid longer.
        const lastDay = days.length ? days[days.length - 1].ms : 0

        if (layout === 'agenda') {
            element.style.gridTemplateColumns = (headed ? 'auto ' : '') + 'minmax(0, 1fr)'
            if (headed) for (const d of days) element.insertBefore(heading(d.name, 'row'), d.cell)
            return
        }

        if (layout === 'day') {
            // The first day in view; the others stay in the page, hidden by the stylesheet, so
            // that one drawn again after an edit is hidden too.
            element.style.gridTemplateColumns = 'minmax(0, 1fr)'
            if (headed && days.length) {
                const d = new Date(days[0].ms)
                element.insertBefore(heading(`${weekday(days[0].ms)}, ${d.getUTCDate()} ${MONTH_NAMES[d.getUTCMonth()]} ${d.getUTCFullYear()}`, 'column day'), days[0].cell)
            }
            return
        }

        if (layout === 'week' || layout === 'month') {
            element.style.gridTemplateColumns = 'repeat(7, minmax(0, 1fr))'
            const items = []
            if (headed && layout === 'month') {
                for (let i = 0; i < 7; i++) items.push(heading(WEEKDAY_NAMES[(start + i) % 7].slice(0, 3), 'column'))
            }
            for (const week of weeks()) {
                if (headed) {
                    // A week names its days by weekday and date, a month by the date alone, its
                    // weekdays being named once above.
                    for (const { ms, day } of week) {
                        const date = new Date(ms).getUTCDate()
                        const h = heading(layout === 'week' ? `${weekday(ms).slice(0, 3)} ${date}` : String(date), 'column date')
                        if (!day) h.classList.add('outside')
                        items.push(h)
                    }
                }
                for (const { ms, day } of week) if (ms <= lastDay) items.push(day ? day.cell : blank())
            }
            put(items)
            return
        }

        // The year: weeks as columns, weekdays as rows, each day a small square coloured by its
        // own style; the month names above the week each begins in, the weekdays to the left.
        element.style.gridTemplateRows = (headed ? 'auto ' : '') + 'repeat(7, var(--ov-calendar-square))'
        element.style.gridTemplateColumns = headed ? 'max-content' : ''
        const items = []
        if (headed) {
            items.push(heading('', 'corner'))
            for (let i = 0; i < 7; i++) items.push(heading([0, 2, 4].includes(i) ? WEEKDAY_NAMES[(start + i) % 7].slice(0, 3) : '', 'row'))
        }
        const all = weeks()
        // A month that begins in a week names it; the first week names its own month only when the
        // next month's name is not about to start over it.
        const begins = all.map(week => {
            const first = week.find(({ ms, day }) => day && new Date(ms).getUTCDate() === 1)
            return first ? new Date(first.ms).getUTCMonth() : null
        })
        if (all.length && begins[0] === null && !begins.slice(1, 3).some(m => m !== null)) {
            begins[0] = new Date(days[0].ms).getUTCMonth()
        }
        all.forEach((week, w) => {
            if (headed) items.push(heading(begins[w] === null ? '' : MONTH_NAMES[begins[w]].slice(0, 3), 'column month'))
            for (const { ms, day } of week) if (ms <= lastDay) items.push(day ? day.cell : blank())
        })
        put(items)
        this.keepYearAtItsEnd(element)
        // A square shows its day's value on hover. Set when the pointer comes, rather than once
        // here, so that a day drawn again after an edit shows its new value.
        if (!element._calendarHover) {
            element._calendarHover = true
            element.addEventListener('mouseover', (event) => {
                let cell = event.target
                while (cell && cell.parentElement !== element) cell = cell.parentElement
                if (!cell || !cell.dataset || !cell.dataset.path) return
                let name = ''
                try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no day */ }
                const values = Array.from(cell.querySelectorAll('.field-value')).map(v => v.textContent.trim()).filter(Boolean)
                const shown = values.length ? values.join(', ') : cell.textContent.trim()
                cell.title = shown ? `${name}: ${shown}` : name
            })
        }
    }

    /// Wider than a phone, a year scrolls sideways, and is shown at its end, the latest days, the
    /// way a contribution graph is. It is placed when it first has a size rather than when drawn:
    /// on a tab or in a fold not yet open it has none, and a scroll then sets nothing. Where the
    /// reader scrolled it, it keeps their place, through redraws too, which draw a new element;
    /// scrolled back to the end, it follows the end again.
    keepYearAtItsEnd(element) {
        if (!this._yearScrolledTo) this._yearScrolledTo = new Map()
        const kept = this._yearScrolledTo
        const key = element.dataset.path || ''
        const place = () => {
            if (!element.clientWidth) return
            element.scrollLeft = kept.has(key) ? kept.get(key) : element.scrollWidth
            // A scroll event follows a scroll set here as well as the reader's; this tells them apart.
            element._yearPlacedAt = element.scrollLeft
        }
        element.addEventListener('scroll', () => {
            if (element.scrollLeft === element._yearPlacedAt) return
            element._yearPlacedAt = null
            if (element.scrollLeft + element.clientWidth >= element.scrollWidth - 1) kept.delete(key)
            else kept.set(key, element.scrollLeft)
        })
        if (typeof ResizeObserver === 'undefined') {
            requestAnimationFrame(place)
            return
        }
        const observer = new ResizeObserver(() => {
            if (!element.isConnected) { observer.disconnect(); return }
            place()
        })
        observer.observe(element)
        element._resizeObserver = observer
    }

    createListElement(node) {
        const list = document.createElement('div')
        list.className = 'overseer-list'
        
        // Don't show list name as header - we just want the list contents
        // Lists should be transparent containers for their items
        
        // Apply layout (use effective layout calculated by resolver, or fall back to explicit parameter)
        const layout = this.getEffectiveLayout(node)
        list.classList.add(`layout-${layout}`)
        this.applyFlowColumns(list, node, layout)
        
    // Apply spacing and margins
    this.applyLayoutStyles(list, node)
    this.applyNodeStyles(list, node)
        return list
    }

    /**
     * A list drawn as a table: columns that line up all the way down.
     *
     * Rows line up today only by coincidence - every row carries the same percentage widths - and
     * the coincidence breaks wherever a field is hidden, because a hidden field is not rendered
     * at all and everything after it slides left to fill the gap. A task with children shows a
     * percentage and a leaf does not, so the two kinds of row disagree about where every later
     * column starts, and a list of both reads ragged.
     *
     * So the columns are declared once on the list and each cell is placed in the one that is
     * its own. A cell that is missing leaves its column empty instead of moving its neighbours.
     *
     * The column set comes from the resolver, which reads it off the entry template - see
     * `table_columns` there - and it has to come from the template rather than from the rows: no
     * single row knows the whole set, and a list with nothing in it has no rows to ask.
     *
     * `view` rather than `layout`, because a table is not a direction: a table of rows and a
     * table of columns are both tables, and `layout` means something already on every other kind
     * of node.
     */
    setUpTable(list, node) {
        if (!list || String(this.getParameterValue(node, 'view') || '') !== 'table') return
        const columns = this.getParameterValue(node, '_columns')
        if (!columns) return
        // Kept on the element so a later repaint can put back what it undid without the node.
        list.dataset.columns = String(columns)
        list.dataset.header = this.getParameterValue(node, 'header') ? '1' : ''
        list.dataset.stickyHeader = this.getParameterValue(node, 'sticky') ? '1' : ''
        // A tree in a table draws its outline down one column: its key's, since the key is what
        // a parent names - see `arrangeTable`.
        if (this.treeOf(node) && !this.entriesAreTabs(node)) list.dataset.treeKey = String(this.getParameterValue(node, 'key') || '')
        else delete list.dataset.treeKey
        // The columns a reader may sort by, and how they are sorted now - for the heading, which
        // is drawn again with every arrangement and has only the element to go by.
        const sortable = this.sortableColumnsOf(node)
        if (sortable.length) {
            list.dataset.sortable = JSON.stringify(sortable)
            list.dataset.columnSorts = JSON.stringify(this.columnSortsOf(node))
            list.dataset.listPath = JSON.stringify(node.__overseer_path || [])
        } else {
            delete list.dataset.sortable
            delete list.dataset.columnSorts
        }
        this.arrangeTable(list)
        // A table can say how the kinds inside it look.
        this.drawInKindLook(list)
    }

    /**
     * Put every cell in its column.
     *
     * Written to be run again at any time. Anything repainted underneath a table - one field
     * re-rendered after an edit - comes back as fresh elements that know nothing about the grid
     * over them, which is the same hazard the filter has and is handled the same way.
     */
    arrangeTable(list) {
        let columns
        try { columns = JSON.parse(list.dataset.columns || '[]') } catch (_) { return }
        if (!Array.isArray(columns) || columns.length === 0) return

        const across = columns.filter((c) => !c.span)
        const ownLine = new Set(columns.filter((c) => c.span).map((c) => c.name))
        if (across.length === 0) return

        // The list stops arranging its children itself and becomes the grid they sit in. Its
        // layout classes carry `display: flex !important`, so they have to go rather than be
        // overridden - which also keeps every rule here free of `!important`, and so below the
        // one that hides a filtered row.
        list.classList.add('view-table')
        list.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        // `auto` is what is left: a share of it like `1fr`, but never narrower than what the
        // column holds - the same as in a horizontal row (see `.takes-rest`).
        //
        // A percentage is a share of the room the table has to give, not of its whole width: a
        // grid reads a `%` track against the container as if nothing else were in it, so widths
        // that add up to 100% - which is how they are written - plus a column with no width, or
        // a fixed one, made the rows overflow the list on the right. As a fraction of one `fr` it
        // is the same share of what is left, and widths adding up to less than 100% still leave
        // the rest empty, since flex factors that sum to under one take only that part of it. A
        // column with no width is then as wide as what it holds, rather than the rest.
        const shared = across.some((c) => /^\d+(\.\d+)?%$/.test(c.width || ''))
        list.style.gridTemplateColumns = across
            .map((c) => {
                const width = c.width || ''
                if (width === 'auto') return 'minmax(auto, 1fr)'
                if (/^\d+(\.\d+)?%$/.test(width)) return `minmax(0, ${Number((parseFloat(width) / 100).toFixed(6))}fr)`
                return width || (shared ? 'auto' : '1fr')
            })
            .join(' ')

        const column = new Map(across.map((c, i) => [c.name, i + 1]))
        const aligned = new Map(columns.map((c) => [c.name, c.align || '']))
        // The column a tree's lines are drawn in, and its rows stand in by their depth: the key's,
        // or the first where the key is not a column. Kept on the element for `drawTreeLines`,
        // which draws the lines again without the table.
        const treeAt = list.dataset.treeKey === undefined ? 0 : (column.get(list.dataset.treeKey) || 1)
        if (treeAt) list.dataset.treeAt = String(treeAt)
        else delete list.dataset.treeAt

        for (const row of Array.from(list.children)) {
            if (row.classList.contains('table-header')) continue
            // The note under a windowed list is no entry: made a row, its words and its button
            // would each be squeezed into one of the table's columns.
            if (row.classList.contains('overseer-entries-left-out')) continue
            row.classList.add('table-row')
            row.classList.remove('layout-horizontal', 'layout-vertical', 'layout-flow')
            // A horizontal row centres its children on the line and lets them be as tall as they
            // are. A table row wants the opposite: cells that fill its height, so that a
            // separator drawn between two of them runs the whole way down instead of stopping
            // where the shorter one's text does. The content is centred inside the cell instead.
            row.style.alignItems = ''

            // A mark has no name to find its column by, so it goes by its place among the row's
            // marks, as the resolver numbered the template's: `mark#0`, `mark#1`.
            let marks = 0
            for (let cell of Array.from(row.children)) {
                // A tree's lines are no cell: they lie over the start of the tree's column.
                if (cell.classList.contains('tree-gutter')) continue
                if (cell.classList.contains('tree-lines')) {
                    cell.style.gridColumn = treeAt ? String(treeAt) : ''
                    continue
                }
                // A node lifted with `on-top` is no cell: it lies over the row, which is its box.
                // A lifted mark still counts among the row's marks, as the resolver counts it.
                if (cell.classList.contains('overseer-on-top')) {
                    if (cell.classList.contains('overseer-mark')) marks++
                    cell.style.gridColumn = ''
                    continue
                }
                cell = this.tableCellFor(cell)
                if (!cell) continue
                const held = cell.classList.contains('table-cell') ? cell.firstElementChild : cell
                const name = held.classList.contains('overseer-mark') ? `mark#${marks++}` : this.fieldNameOf(held)
                cell.classList.toggle('tree-cell', treeAt > 0 && column.get(name) === treeAt)
                // The cells before the tree's column, which move with a row that stands in whole
                // (see `.tree-stands`), the first of them on the row's edge.
                cell.classList.toggle('tree-before', treeAt > 1 && column.get(name) < treeAt)
                cell.classList.toggle('tree-edge', treeAt > 1 && column.get(name) === 1)
                // The column owns the width now. Left on the cell, a percentage would be read
                // against its own column rather than the row, and every cell would be a sliver
                // of the space it asked for.
                cell.style.width = ''
                held.style.width = ''
                if (column.has(name)) {
                    cell.style.gridColumn = String(column.get(name))
                    this.alignInColumn(cell, aligned.get(name))
                } else if (ownLine.has(name)) {
                    // Its own line under the rest, inside the row - so it keeps the row's box
                    // and whatever colour the row is tinted, rather than becoming a row of its
                    // own that happens to sit next to it.
                    cell.style.gridColumn = '1 / -1'
                    cell.classList.add('table-own-line')
                    // A line of its own has no column to line up with, but its field can still
                    // place its value along the row: a stamp in the row's far corner.
                    this.alignInColumn(cell, aligned.get(name))
                }
                // In a table a row is a row whatever its template says, so a separator is turned
                // by where the table put it: down its column, or across the row on a line of its own.
                if (held.classList.contains('mark-separator')) {
                    held.classList.toggle('separator-vertical', column.has(name))
                    held.classList.toggle('separator-horizontal', !column.has(name))
                }
                // The heading says what the column holds, so the cell need not repeat it.
                const label = cell.querySelector(':scope > label')
                if (label) label.remove()
                cell.classList.remove('label-beside', 'label-above')

                // Room a table does not have.
                //
                // A field is padded to sit in a form, one of half a dozen down a page. In a
                // table it is one of a hundred rows, and that padding was about two thirds of
                // the height of one.
                //
                // Only a padding the renderer chose is dropped; one the document asked for is
                // its own business. Which is which is read from the flag set where the default
                // is applied, rather than by recognising the value - there are three of those
                // and they would drift.
                if (cell.dataset.paddingIsDefault) cell.style.padding = ''
                const value = cell.querySelector(':scope > .field-value, :scope > .text-content')
                if (value && value.dataset.minHeightIsDefault) value.style.minHeight = ''
            }
        }

        this.drawTableHeading(list, across)
    }

    /**
     * The heading row.
     *
     * Rebuilt rather than patched: this runs again after every repaint, and appending would
     * leave a table wearing three headings - the same bug the tab bar had.
     */
    drawTableHeading(list, across) {
        const existing = list.querySelector(':scope > .table-header')
        if (existing) existing.remove()
        if (list.dataset.header !== '1') return

        const header = document.createElement('div')
        header.className = 'table-header'
        // Sticky holds it at the top of the scrolling area while the table is on screen, and
        // lets it leave with the table - which is what sticky does by itself, being confined to
        // its parent's box. Nothing on the way up to the scroller sets an `overflow`, which is
        // the usual reason this silently does nothing.
        if (list.dataset.stickyHeader === '1') header.classList.add('sticky')

        let sortable = []
        let sorts = []
        try {
            sortable = JSON.parse(list.dataset.sortable || '[]')
            sorts = JSON.parse(list.dataset.columnSorts || '[]')
        } catch (_) { /* not sortable */ }
        across.forEach((c, i) => {
            // A separator runs on through the heading, so its line is one from top to bottom.
            if (c.separator) {
                const line = document.createElement('span')
                line.className = 'overseer-mark mark-separator separator-vertical'
                line.style.gridColumn = String(i + 1)
                header.appendChild(line)
                return
            }
            const cell = document.createElement('span')
            cell.className = 'table-heading'
            this.setTextWithIcons(cell, c.label || '')
            cell.style.gridColumn = String(i + 1)
            this.alignInColumn(cell, c.align)
            if (sortable.includes(c.name)) this.makeHeadingSort(list, cell, c.name, sorts)
            header.appendChild(cell)
        })
        list.insertBefore(header, list.firstChild)
    }

    /**
     * A cell or a heading placed across its column as the field's `alignment` says - `near`, the
     * start, where it says nothing; `center`; or `far`, the end. The heading takes the field's
     * word, so a centred chip has its name centred over it.
     */
    alignInColumn(cell, align) {
        cell.classList.toggle('column-center', align === 'center')
        cell.classList.toggle('column-far', align === 'far')
    }

    /**
     * A heading a reader sorts its column by: an icon beside its label, and a click that turns
     * the column's sort to the next one and draws the list again in that order.
     */
    makeHeadingSort(list, cell, field, sorts) {
        const way = sorts.find((s) => s.field === field)?.way || null
        cell.classList.add('sortable')
        if (way) cell.classList.add('sorted')
        cell.dataset.sort = way || 'none'
        // The label gives way in a narrow column, and the icon stays whole.
        const label = document.createElement('span')
        label.className = 'sort-label'
        label.append(...Array.from(cell.childNodes))
        cell.appendChild(label)
        const icon = this.createIconElement(
            way === 'desc' ? 'arrow-down-wide-narrow' : (way === 'asc' ? 'arrow-up-narrow-wide' : 'arrow-up-down'))
        icon.classList.add('sort-icon')
        cell.appendChild(icon)
        cell.title = way === 'desc' ? 'Sorted descending' : (way === 'asc' ? 'Sorted ascending' : 'Sort')
        cell.addEventListener('click', (event) => {
            event.preventDefault()
            event.stopPropagation()
            const doc = this.app && this.app.currentDocument
            let path = []
            try { path = JSON.parse(list.dataset.listPath || '[]') } catch (_) { return }
            const node = doc && this.findNodeByPath(doc, path)
            if (!node) return
            this.cycleColumnSort(node, field)
            if (!this.rerenderSubtree(doc, path)) this.renderDocument(doc)
            try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
        })
    }

    /**
     * The element that is a button's place in a table: a cell of its own around it.
     *
     * A field fills its column, so the rule down the column's edge can be its own left border. A
     * button is only as wide as itself: made the cell, it sits at the start of the column, and
     * the rule takes the place of its left border, which then stays put when the rest of its
     * border lights up on hover. So the rule goes on the cell, and the button sits in the middle
     * of it with all four of its sides.
     *
     * Run again on every arrangement, like the rest of it: a button repainted in place lands
     * back in its cell, and a cell whose button has gone since is taken out with it.
     */
    tableCellFor(element) {
        if (element.classList.contains('table-cell')) {
            if (element.firstElementChild) return element
            element.remove()
            return null
        }
        if (!element.classList.contains('overseer-button')) return element
        const cell = document.createElement('div')
        cell.className = 'table-cell'
        element.replaceWith(cell)
        cell.appendChild(element)
        return cell
    }

    /** Which field a cell holds, by the last segment of the path it carries. */
    fieldNameOf(element) {
        try {
            const path = JSON.parse(element.dataset.path || '[]')
            return Array.isArray(path) && path.length ? String(path[path.length - 1]) : ''
        } catch (_) {
            return ''
        }
    }

    /** Re-place every table on the page, after something underneath one was repainted. */
    arrangeTables() {
        for (const list of this.scopedAll('.view-table')) this.arrangeTable(list)
    }

    /**
     * A list drawn as a board: one column for each value an `enum` field of its entries can hold,
     * in the order its vocabulary lists them, and each entry in the column of the value it holds.
     *
     * `view="board", by="stage"`. Only the drawing changes: the entries are drawn as they always
     * are and then put in their columns, in the order the list shows them, so a filter, a sort
     * and a window work on a board as on any list. Moving an entry to another column writes the
     * field - see `writeEnumValue` - and does not move it in the list.
     *
     * The columns come from the field's vocabulary, which the field says on the template, so a
     * board with nothing in it still has its columns. A value the vocabulary does not list has a
     * column of its own at the end, to show what the file holds; nothing is dropped there.
     *
     * Written to be run again at any time: a value written, an entry repainted, and the entry is
     * put back in the column it now belongs in - see `arrangeBoards`.
     */
    setUpBoard(element, node) {
        if (!element || !node) return
        if (String(this.getParameterValue(node, 'view') || '') !== 'board') return
        const by = String(this.getParameterValue(node, 'by') ?? '').trim()
        if (!by || this.entriesAreTabs(node)) return
        const field = this.boardFieldOf(node, by)
        // An empty vocabulary still makes a board: every entry stands among the values not listed.
        if (!field) return
        element.dataset.board = by
        // `layout` says which way the lanes run, as said in the file: stacked as rows when it
        // says `vertical`, side by side as columns otherwise - unsaid included, which is what a
        // board is first thought of as.
        const layout = String(this.getParameterValue(node, 'layout') ?? '').trim().toLowerCase()
        element.dataset.boardLanes = layout === 'vertical' ? 'rows' : 'columns'
        // The lanes lay the board out; the list's own direction would only fight them.
        element.classList.add('view-board')
        element.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        this.arrangeBoard(element, node)
        // A drop is a write of the field, so it is offered wherever the field could be picked.
        if (this.getEffectiveMutableMode(node, element) === 'false') return
        element.dataset.boardDrag = '1'
        this.listenForEntryDrags(element)
    }

    /// The field a board is drawn by: on its first entry, or on the template it makes them from.
    boardFieldOf(list, by) {
        for (const entry of list.children || []) {
            const found = this.entryField(entry, by)
            if (found) return this.isEnum(found) ? found : null
        }
        const template = this.templateNamed(this.entryTemplateOf(list))
        const found = template ? this.entryField(template, by) : null
        return found && this.isEnum(found) ? found : null
    }

    isEnum(node) {
        return String(node?.node_type || node?.type || '').toLowerCase() === 'enum'
    }

    /// The node a list's `entry=<...>` names, looked for in the open document.
    templateNamed(name) {
        const doc = this.app && this.app.currentDocument
        if (!name || !doc) return null
        const stack = (Array.isArray(doc) ? doc : [doc]).slice().reverse()
        while (stack.length) {
            const at = stack.pop()
            if (!at || typeof at !== 'object') continue
            const type = String(at.node_type || at.type || '').toLowerCase()
            if (at.name === name && type !== 'list') return at
            const kids = Array.isArray(at.children) ? at.children : []
            for (let i = kids.length - 1; i >= 0; i--) stack.push(kids[i])
        }
        return null
    }

    /// The value an entry holds in the field its board is drawn by.
    boardValueOf(entry, by) {
        const field = this.entryField(entry, by)
        return field ? String(this.getNodeValue(field) ?? '').trim() : ''
    }

    /// Where a field of an entry is drawn - the path a write to it names.
    fieldPathIn(entry, entryPath, field) {
        const seek = (node, path) => {
            for (const child of (node && node.children) || []) {
                if (!child) continue
                const at = this.childPathFor(node, child, path)
                if (child === field) return at
                const found = seek(child, at)
                if (found) return found
            }
            return null
        }
        return seek(entry, entryPath)
    }

    /// Put each entry of a board in its column, the columns drawn afresh.
    arrangeBoard(element, node) {
        const by = element.dataset.board
        if (!by) return
        const field = this.boardFieldOf(node, by)
        if (!field) return
        const vocabulary = this.tagVocabulary(field)

        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid], :scope > .overseer-board > .board-column > .board-column-body > [data-uid]')) {
            drawn.set(el.getAttribute('data-uid'), el)
        }
        element.querySelector(':scope > .overseer-board')?.remove()

        const board = document.createElement('div')
        const rows = element.dataset.boardLanes === 'rows'
        board.className = `overseer-board ${rows ? 'board-rows' : 'board-columns'}`
        const columns = new Map()
        const column = (value, known, unlisted) => {
            const el = document.createElement('div')
            el.className = 'board-column'
            el.dataset.value = value
            if (unlisted) el.dataset.unlisted = '1'
            const head = document.createElement('div')
            head.className = 'board-column-head'
            let chip
            if (unlisted) {
                chip = document.createElement('span')
                chip.className = 'tag-chip tag-placeholder'
                chip.textContent = '—'
                chip.title = 'not one of the values this field lists'
            } else {
                chip = this.tagChip(value, known, null)
                // A row's head is a band of the value's colour, as a tier list draws it.
                if (rows && known && known.colour) {
                    head.style.backgroundColor = known.colour
                    head.style.color = this.readableOn(known.colour)
                }
            }
            const chips = document.createElement('span')
            chips.className = `tag-chips chip-${this.chipShape(field)}`
            chips.appendChild(chip)
            const count = document.createElement('span')
            count.className = 'board-column-count'
            head.append(chips, count)
            const body = document.createElement('div')
            body.className = 'board-column-body'
            el.append(head, body)
            board.appendChild(el)
            return body
        }
        for (const [value, known] of vocabulary) columns.set(value, column(value, known, false))
        let elsewhere = null

        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? drawn.get(entry.__uid) : null
            if (!el) continue
            const body = columns.get(this.boardValueOf(entry, by))
                || (elsewhere = elsewhere || column('', null, true))
            body.appendChild(el)
        }
        element.insertBefore(board, element.firstChild)
        this.countBoardColumns(board)
    }

    /// How many entries each column of a board shows, the filter's narrowing taken into account.
    countBoardColumns(board) {
        for (const column of board.querySelectorAll(':scope > .board-column')) {
            const body = column.querySelector(':scope > .board-column-body')
            const shown = Array.from(body ? body.children : [])
                .filter((el) => !el.hidden && !el.classList.contains('filtered-out')).length
            const count = column.querySelector(':scope > .board-column-head > .board-column-count')
            if (count) count.textContent = String(shown)
        }
    }

    /**
     * A list drawn as a canvas: each entry a card on an open area, at the position two number
     * fields of it hold - `view="canvas", x="x", y="y"`, in pixels from the area's top left.
     *
     * Only the drawing changes, as on a board: the entries are drawn as they always are and then
     * placed, so a filter, a sort and a window work on a canvas as on any list. Dragging a card
     * writes both fields as one change - see `dropOnCanvas` - and moves nothing in the list.
     *
     * An entry stands where its fields say, the template's values included: a new one is at the
     * template's place, and several may be piled there until they are dragged apart. The area
     * grows to hold its farthest card, and scrolls both ways.
     *
     * Written to be run again at any time - see `arrangeCanvases`.
     */
    setUpCanvas(element, node) {
        if (!element || !node) return
        if (String(this.getParameterValue(node, 'view') || '') !== 'canvas') return
        const x = String(this.getParameterValue(node, 'x') ?? '').trim()
        const y = String(this.getParameterValue(node, 'y') ?? '').trim()
        if (!x || !y || this.entriesAreTabs(node)) return
        element.dataset.canvasX = x
        element.dataset.canvasY = y
        const said = (name) => String(this.getParameterValue(node, name) ?? '').trim()
        for (const [name, key] of [['lines', 'canvasLines'], ['w', 'canvasW'], ['h', 'canvasH'], ['under', 'canvasUnder']]) {
            if (said(name)) element.dataset[key] = said(name)
            else delete element.dataset[key]
        }
        // The cards lay the canvas out; the list's own direction would only fight them.
        element.classList.add('view-canvas')
        element.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        // A drop is a write of both fields, so it is offered wherever they could be written, and
        // so is a card's resize grip.
        const movable = this.getEffectiveMutableMode(node, element) !== 'false'
        if (movable) element.dataset.canvasDrag = '1'
        else delete element.dataset.canvasDrag
        this.arrangeCanvas(element, node)
        if (movable) this.listenForEntryDrags(element)
    }

    /// The area a canvas's own cards stand on - for a list drawn under another, its own layer,
    /// which lies exactly over the other's area.
    ownCanvasArea(list) {
        return list ? list.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area') : null
    }

    /// The cards standing on a canvas's area - its own entries, not those of a layer under it.
    canvasCardsOn(area) {
        return Array.from(area.children).filter((el) => el.hasAttribute('data-uid'))
    }

    /// The canvas a card on the page is one of.
    canvasListOf(el) {
        return el && el.parentElement ? el.parentElement.closest('.overseer-list') : null
    }

    /// What an entry drawn under another canvas is taken hold of by: its first node drawn - a
    /// title, a row of them. The rest of it is the bare surface of the canvas it lies under.
    canvasTitleBarOf(entry) {
        for (const child of entry.children) {
            if (child.hidden || child.classList.contains('canvas-resize')) continue
            return child
        }
        return null
    }

    /**
     * The lists a canvas says to draw under its cards, `under="/project/Areas"`: each one's own
     * element, drawn wherever the document has it, is laid on this canvas's area behind the
     * cards, so it is drawn there and nowhere else, and its entries are dragged and resized by
     * its own fields, as on any canvas. A list drawn again whole is put back here, and when the
     * canvas is drawn again whole, the layer it held is carried over to it.
     */
    placeUnderLayers() {
        if (!this._canvasUnderLayers) this._canvasUnderLayers = new Map()
        for (const host of this.scopedAll('.overseer-list.view-canvas[data-canvas-under]')) {
            const area = this.ownCanvasArea(host)
            if (!area) continue
            let layer = area.querySelector(':scope > .canvas-under')
            if (!layer) {
                layer = document.createElement('div')
                layer.className = 'canvas-under'
                area.insertBefore(layer, area.firstChild)
            }
            const wanted = []
            for (const said of String(host.dataset.canvasUnder || '').split(',')) {
                const segments = said.split('/').map((s) => s.trim()).filter(Boolean)
                if (segments.length === 0) continue
                const path = JSON.stringify(segments)
                if (path === host.dataset.path) continue
                const drawn = Array.from(this.scopedAll('.overseer-list.view-canvas'))
                    .filter((el) => el.dataset.path === path && el !== host && !el.contains(host))
                const kept = this._canvasUnderLayers.get(path)
                // One drawn afresh at its own place is the newest; else the one already here;
                // else the one the canvas held before it was drawn again.
                const el = drawn.find((d) => d.parentElement !== layer)
                    || drawn.find((d) => d.parentElement === layer)
                    || (kept && !kept.isConnected && !kept.contains(host) ? kept : null)
                if (!el) continue
                el.classList.add('canvas-beneath')
                el.dataset.canvasBeneath = host.dataset.path || ''
                if (el.parentElement !== layer) layer.appendChild(el)
                this._canvasUnderLayers.set(path, el)
                wanted.push(el)
            }
            for (const child of Array.from(layer.children)) if (!wanted.includes(child)) child.remove()
            this.sizeCanvas(area)
        }
    }

    /// Where an entry stands on its canvas, or null when its fields hold no numbers. An entry
    /// that holds the template's values stands at them like any other.
    canvasPlaceOf(entry, element) {
        const read = (name) => {
            const field = this.entryField(entry, name)
            return field ? Number(this.getNodeValue(field)) : NaN
        }
        const x = read(element.dataset.canvasX)
        const y = read(element.dataset.canvasY)
        if (!Number.isFinite(x) || !Number.isFinite(y)) return null
        const at = { x: Math.max(0, x), y: Math.max(0, y) }
        if (element.dataset.canvasW && element.dataset.canvasH) {
            const w = read(element.dataset.canvasW)
            const h = read(element.dataset.canvasH)
            if (Number.isFinite(w) && Number.isFinite(h)) {
                at.w = Math.max(CANVAS_MIN_SIZE, w)
                at.h = Math.max(CANVAS_MIN_SIZE, h)
            }
        }
        return at
    }

    /// Put each card of a canvas where its entry says; one whose fields are no numbers is left
    /// where it was drawn, below the area, rather than lost.
    arrangeCanvas(element, node) {
        if (!element.dataset.canvasX) return
        let frame = element.querySelector(':scope > .overseer-canvas')
        if (!frame) {
            frame = document.createElement('div')
            frame.className = 'overseer-canvas'
            const scroll = document.createElement('div')
            scroll.className = 'canvas-scroll'
            const area = document.createElement('div')
            area.className = 'canvas-area'
            scroll.appendChild(area)
            frame.append(scroll)
            element.insertBefore(frame, element.firstChild)
            // Where the viewer had scrolled to, kept across the list being drawn again whole.
            const key = element.dataset.path || ''
            const kept = this._canvasScroll && this._canvasScroll.get(key)
            if (kept) requestAnimationFrame(() => { scroll.scrollLeft = kept.left; scroll.scrollTop = kept.top })
            scroll.addEventListener('scroll', () => {
                if (!this._canvasScroll) this._canvasScroll = new Map()
                this._canvasScroll.set(key, { left: scroll.scrollLeft, top: scroll.scrollTop })
            }, { passive: true })
            // The card last pressed in - a fold opened, a button, an edit begun - is drawn above
            // the others, so what it grows to show is not covered by the cards placed after it.
            // Kept by the entry's address, as the scroll is, across the card or the whole document
            // being drawn again - an entry's uid is made anew when the document is read again.
            area.addEventListener('pointerdown', (event) => {
                let el = event.target instanceof Element ? event.target : null
                while (el && el.parentElement !== area) el = el.parentElement
                if (!el || !el.hasAttribute('data-uid')) return
                if (!this._canvasFront) this._canvasFront = new Map()
                this._canvasFront.set(key, el.dataset.path || '')
                for (const other of area.querySelectorAll(':scope > .canvas-front')) other.classList.remove('canvas-front')
                el.classList.add('canvas-front')
            }, { capture: true })
            // Cards are picked to be moved together - see `pickCanvasCard` and `armCanvasBand`.
            area.addEventListener('click', (event) => this.pickCanvasCard(event, element, area), { capture: true })
            scroll.addEventListener('pointerdown', (event) => this.armCanvasBand(event, element, area))
        }
        const area = frame.querySelector(':scope > .canvas-scroll > .canvas-area')

        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid], :scope > .overseer-canvas > .canvas-scroll > .canvas-area > [data-uid]')) {
            drawn.set(el.getAttribute('data-uid'), el)
        }
        const front = this._canvasFront && this._canvasFront.get(element.dataset.path || '')
        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? drawn.get(entry.__uid) : null
            if (!el) continue
            const at = this.canvasPlaceOf(entry, element)
            el.classList.toggle('canvas-front', !!at && !!front && el.dataset.path === front)
            if (!at) continue
            el.style.left = `${at.x}px`
            el.style.top = `${at.y}px`
            this.sizeCanvasCard(element, el, at)
            area.appendChild(el)
        }
        this.markPickedCards(element)
        this.sizeCanvas(area)
        this.drawCanvasLines(element, node)
        // A layer drawn under another canvas grows that one's area as its own cards do.
        const hostArea = this.hostAreaOf(element)
        if (hostArea) this.sizeCanvas(hostArea)
        // Drawn before it is on the page, a card has no size yet to grow the area by, nor an
        // edge for a line to meet.
        if (!element.isConnected) requestAnimationFrame(() => {
            this.sizeCanvas(area)
            this.drawCanvasLines(element, node)
        })
    }

    /// The area of the canvas a list is drawn under, or null when it is drawn at its own place.
    hostAreaOf(element) {
        const layer = element && element.parentElement
        return layer && layer.classList.contains('canvas-under') ? layer.parentElement : null
    }

    /// A card of a canvas that says `w=` and `h=` is drawn at the size its entry holds, whatever
    /// its template's width says, and has a grip at its bottom right corner to resize it by.
    sizeCanvasCard(list, el, at) {
        if (at.w === undefined) {
            el.querySelector(':scope > .canvas-resize')?.remove()
            el.classList.remove('canvas-sized')
            return
        }
        el.classList.add('canvas-sized')
        el.style.width = `${at.w}px`
        el.style.height = `${at.h}px`
        el.style.minWidth = '0'
        el.style.maxWidth = 'none'
        el.style.minHeight = '0'
        el.style.maxHeight = 'none'
        let grip = el.querySelector(':scope > .canvas-resize')
        if (list.dataset.canvasDrag !== '1') { grip?.remove(); return }
        if (!grip) {
            grip = document.createElement('div')
            grip.className = 'canvas-resize'
            grip.title = 'Drag to resize'
            grip.addEventListener('pointerdown', (event) => this.armCanvasResize(event, el))
            el.appendChild(grip)
        }
    }

    /**
     * A card's resize grip pressed: dragged, the card follows the pointer, no smaller than
     * `CANVAS_MIN_SIZE` either way; let go, both its fields are written as one change, as a drop
     * writes its place.
     */
    armCanvasResize(event, el) {
        if (event.pointerType === 'mouse' && event.button !== 0) return
        if (this._entryDrag) return
        const list = this.canvasListOf(el)
        if (!list || list.dataset.canvasDrag !== '1') return
        event.preventDefault()
        event.stopPropagation()
        const start = { x: event.clientX, y: event.clientY }
        const from = {
            w: parseFloat(el.style.width) || el.offsetWidth || CANVAS_MIN_SIZE,
            h: parseFloat(el.style.height) || el.offsetHeight || CANVAS_MIN_SIZE,
        }
        let size = null
        const measure = (e) => ({
            w: Math.max(CANVAS_MIN_SIZE, Math.round(from.w + e.clientX - start.x)),
            h: Math.max(CANVAS_MIN_SIZE, Math.round(from.h + e.clientY - start.y)),
        })
        const onMove = (e) => {
            if (e.pointerId !== event.pointerId) return
            e.preventDefault()
            size = measure(e)
            el.style.width = `${size.w}px`
            el.style.height = `${size.h}px`
            document.body.classList.add('canvas-banding')
        }
        const off = () => {
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            document.body.classList.remove('canvas-banding')
            // The click the resize ends in is not a press of the card under it.
            this._dragJustEnded = true
            setTimeout(() => { this._dragJustEnded = false }, 0)
        }
        const onUp = (e) => {
            if (e.pointerId !== event.pointerId) return
            off()
            if (!size || (size.w === from.w && size.h === from.h)) return
            const written = this.canvasWriting(list, el, [[list.dataset.canvasW, size.w], [list.dataset.canvasH, size.h]])
            if (!written) {
                el.style.width = `${from.w}px`
                el.style.height = `${from.h}px`
                return
            }
            const area = this.hostAreaOf(list) || this.ownCanvasArea(list)
            if (area) this.sizeCanvas(area)
            this.writeByInstruction(el, 'set_overseer_entry_fields', {
                entry_path: written.entry_path, entryPath: written.entry_path, settings: written.settings,
            }).catch((err) => console.warn('The resize failed:', err))
        }
        const onCancel = (e) => {
            if (e.pointerId !== event.pointerId) return
            el.style.width = `${from.w}px`
            el.style.height = `${from.h}px`
            off()
        }
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
    }

    /**
     * The lines of a canvas: `lines=` names fields of its entries, each holding the key of
     * another entry of the same list, or several, and a line joins the two cards. A field that is
     * a formula joins whatever its rule names, so the canvas needs no rule of its own.
     *
     * The field, as its template writes it, says how its lines look: `line-color`, `line-style`
     * (`solid`, `dashed`, `dotted`) and `line-arrow=true` for a relation one way, drawn with a
     * head at the card named. One that is not one way is mutual: a pair is drawn once, whichever
     * side names it. A card with no place, filtered out or hidden draws none.
     *
     * Read from where the cards stand on the page, so a card just let go is joined where it
     * shows, and written to be run again at any time.
     */
    drawCanvasLines(element, node) {
        const area = element.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        if (!area) return
        const SVG = 'http://www.w3.org/2000/svg'
        let svg = area.querySelector(':scope > svg.canvas-lines')
        const names = String(element.dataset.canvasLines || '').split(',').map((s) => s.trim()).filter(Boolean)
        if (names.length === 0 || !node) {
            if (svg) svg.remove()
            return
        }
        if (!svg) {
            svg = document.createElementNS(SVG, 'svg')
            svg.setAttribute('class', 'canvas-lines')
            svg.setAttribute('aria-hidden', 'true')
            area.insertBefore(svg, area.firstChild)
        }
        while (svg.firstChild) svg.removeChild(svg.firstChild)

        const keyName = String(this.getParameterValue(node, 'key') ?? '').trim()
        const template = this.templateNamed(this.entryTemplateOf(node))
        const byUid = new Map()
        for (const el of this.canvasCardsOn(area)) byUid.set(el.getAttribute('data-uid'), el)
        const cards = []
        const byKey = new Map()
        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? byUid.get(entry.__uid) : null
            if (!el || el.hidden || el.classList.contains('filtered-out')) continue
            const left = parseFloat(el.style.left)
            const top = parseFloat(el.style.top)
            if (!Number.isFinite(left) || !Number.isFinite(top)) continue
            const w = el.offsetWidth || 220
            const h = el.offsetHeight || 80
            const keyField = keyName ? this.entryField(entry, keyName) : null
            const key = keyField ? String(this.getNodeValue(keyField) ?? '').trim() : ''
            const card = { entry, key, box: { cx: left + w / 2, cy: top + h / 2, hw: w / 2, hh: h / 2 } }
            cards.push(card)
            if (key && !byKey.has(key)) byKey.set(key, card)
        }

        // Each relation is drawn once: a mutual one for the pair, a one-way one for its direction,
        // with a second head when both cards name each other.
        const drawn = new Map()
        for (const name of names) {
            const style = (template && this.entryField(template, name)) || null
            const read = (param) => {
                const own = style ? this.getParameterValue(style, param) : null
                return own === null || own === undefined ? null : own
            }
            const arrow = String(read('line-arrow') ?? '').toLowerCase() === 'true'
            const colour = read('line-color')
            const look = {
                colour: colour !== null ? String(this.convertColorValue(colour) || colour) : '',
                dash: String(read('line-style') ?? 'solid').toLowerCase(),
                label: String(read('label') ?? name),
                arrow,
            }
            for (const from of cards) {
                const field = this.entryField(from.entry, name)
                if (!field) continue
                const named = String(this.getNodeValue(field) ?? '').split(',').map((s) => s.trim()).filter(Boolean)
                for (const key of named) {
                    const to = byKey.get(key)
                    if (!to || to === from) continue
                    const pair = [from.key, to.key].sort().join('\u0000')
                    const id = `${name}\u0000${pair}`
                    const had = drawn.get(id)
                    if (had) {
                        if (arrow && had.from !== from) had.both = true
                        continue
                    }
                    drawn.set(id, { from, to, look, both: false })
                }
            }
        }

        const defs = document.createElementNS(SVG, 'defs')
        svg.appendChild(defs)
        const heads = new Map()
        const headFor = (colour) => {
            if (heads.has(colour)) return heads.get(colour)
            if (!this._canvasHeadCount) this._canvasHeadCount = 0
            const id = `canvas-head-${++this._canvasHeadCount}`
            const marker = document.createElementNS(SVG, 'marker')
            marker.setAttribute('id', id)
            marker.setAttribute('viewBox', '0 0 10 10')
            marker.setAttribute('refX', '10')
            marker.setAttribute('refY', '5')
            marker.setAttribute('markerWidth', '7')
            marker.setAttribute('markerHeight', '7')
            marker.setAttribute('orient', 'auto-start-reverse')
            const tip = document.createElementNS(SVG, 'path')
            tip.setAttribute('d', 'M 0 0 L 10 5 L 0 10 z')
            if (colour) { tip.setAttribute('fill', colour); tip.setAttribute('fill-opacity', '0.55') }
            else tip.setAttribute('class', 'canvas-line-head')
            marker.appendChild(tip)
            defs.appendChild(marker)
            heads.set(colour, id)
            return id
        }
        // Where the line from one card's centre towards another's leaves its border.
        const edge = (box, dx, dy) => {
            const t = Math.min(dx ? box.hw / Math.abs(dx) : Infinity, dy ? box.hh / Math.abs(dy) : Infinity)
            return { x: box.cx + dx * t, y: box.cy + dy * t }
        }
        const dashes = { dashed: '8 5', dotted: '2 4' }
        // Two cards joined by several relations get a line for each, side by side.
        const sharing = new Map()
        for (const one of drawn.values()) {
            const pair = [one.from.key, one.to.key].sort().join('\u0000')
            if (!sharing.has(pair)) sharing.set(pair, [])
            sharing.get(pair).push(one)
        }
        for (const { from, to, look, both } of drawn.values()) {
            const dx = to.box.cx - from.box.cx
            const dy = to.box.cy - from.box.cy
            if (!dx && !dy) continue
            const a = edge(from.box, dx, dy)
            const b = edge(to.box, -dx, -dy)
            const pair = sharing.get([from.key, to.key].sort().join('\u0000'))
            if (pair.length > 1) {
                // Measured across the pair the same way whichever card the line starts from.
                const flip = from.key < to.key ? 1 : -1
                const length = Math.hypot(dx, dy)
                const shift = 7 * (pair.findIndex((one) => one.from === from && one.to === to && one.look === look) - (pair.length - 1) / 2)
                const nx = (-dy / length) * shift * flip
                const ny = (dx / length) * shift * flip
                a.x += nx; a.y += ny; b.x += nx; b.y += ny
            }
            const line = document.createElementNS(SVG, 'line')
            line.setAttribute('x1', String(Math.round(a.x)))
            line.setAttribute('y1', String(Math.round(a.y)))
            line.setAttribute('x2', String(Math.round(b.x)))
            line.setAttribute('y2', String(Math.round(b.y)))
            line.setAttribute('class', 'canvas-line')
            line.dataset.from = from.key
            line.dataset.to = to.key
            // Inline, as the stylesheet's own stroke would win over an attribute.
            if (look.colour) line.style.stroke = look.colour
            if (dashes[look.dash]) line.setAttribute('stroke-dasharray', dashes[look.dash])
            if (look.arrow) {
                const head = `url(#${headFor(look.colour)})`
                line.setAttribute('marker-end', head)
                if (both) line.setAttribute('marker-start', head)
            }
            const title = document.createElementNS(SVG, 'title')
            title.textContent = `${from.key} ${look.label} ${to.key}`
            line.appendChild(title)
            svg.appendChild(line)
        }
        svg.setAttribute('width', area.style.width ? String(parseFloat(area.style.width)) : '0')
        svg.setAttribute('height', area.style.height ? String(parseFloat(area.style.height)) : '0')

        // A card that folds open moves its edge; the lines follow it.
        if (typeof ResizeObserver !== 'undefined') {
            if (!area._linesObserver) {
                area._linesObserver = new ResizeObserver(() => {
                    if (area._linesPending) return
                    area._linesPending = true
                    requestAnimationFrame(() => {
                        area._linesPending = false
                        if (area.isConnected) this.drawCanvasLines(element, this.canvasNodeOf(element))
                    })
                })
            }
            for (const el of byUid.values()) area._linesObserver.observe(el)
        }
    }

    /// The list a canvas on the page draws, as the document now holds it.
    canvasNodeOf(element) {
        const doc = this.app && this.app.currentDocument
        if (!doc) return null
        try { return this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { return null }
    }

    /// Grow a canvas's area to hold its farthest card, and the farthest of the layers drawn
    /// under it, with room beyond it to drag one further.
    sizeCanvas(area) {
        let right = 0
        let bottom = 0
        const layers = Array.from(area.querySelectorAll(':scope > .canvas-under > .overseer-list'))
            .map((list) => this.ownCanvasArea(list)).filter(Boolean)
        for (const el of [area, ...layers].flatMap((a) => this.canvasCardsOn(a))) {
            const x = parseFloat(el.style.left)
            const y = parseFloat(el.style.top)
            if (!Number.isFinite(x) || !Number.isFinite(y)) continue
            right = Math.max(right, x + (el.offsetWidth || parseFloat(el.style.width) || 220))
            bottom = Math.max(bottom, y + (el.offsetHeight || parseFloat(el.style.height) || 80))
        }
        area.style.width = `${Math.ceil(right) + 160}px`
        area.style.height = `${Math.ceil(bottom) + 160}px`
    }

    /** Put every canvas's cards back where their entries now say. */
    arrangeCanvases() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        this.placeUnderLayers()
        for (const element of this.scopedAll('.overseer-list.view-canvas')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeCanvas(element, node)
        }
    }

    /// The cards picked on a canvas to be moved together, by their entries' addresses - kept by
    /// the list's address, as its scroll is, so a card drawn again is still picked.
    pickedCards(element) {
        return (this._canvasPicked && this._canvasPicked.get(element.dataset.path || '')) || new Set()
    }

    setPickedCards(element, paths) {
        if (!this._canvasPicked) this._canvasPicked = new Map()
        const key = element.dataset.path || ''
        if (paths.size) this._canvasPicked.set(key, paths)
        else this._canvasPicked.delete(key)
        this.markPickedCards(element)
        if (!this._canvasPickEscape && typeof window !== 'undefined') {
            this._canvasPickEscape = true
            window.addEventListener('keydown', (event) => {
                if (event.key !== 'Escape' || this._entryDrag || !this._canvasPicked?.size) return
                this._canvasPicked.clear()
                for (const canvas of this.scopedAll('.overseer-list.view-canvas')) this.markPickedCards(canvas)
            })
        }
    }

    markPickedCards(element) {
        const area = element.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        if (!area) return
        const picked = this.pickedCards(element)
        for (const el of this.canvasCardsOn(area)) {
            el.classList.toggle('canvas-picked', picked.has(el.dataset.path || ''))
        }
    }

    /// The cards of a canvas that are picked and drawn, a filter having hidden none of them.
    pickedCardElements(element, area) {
        const picked = this.pickedCards(element)
        return this.canvasCardsOn(area).filter((el) => picked.has(el.dataset.path || '')
            && !el.hidden && !el.classList.contains('filtered-out'))
    }

    /// Ctrl or Cmd, or Shift, held as a card is clicked: the card is picked, or let go of, to be
    /// moved with the others, and the click does nothing else - not a press, not an edit.
    pickCanvasCard(event, element, area) {
        if (element.dataset.canvasDrag !== '1' || this._dragJustEnded) return
        if (!(event.ctrlKey || event.metaKey || event.shiftKey)) return
        let el = event.target instanceof Element ? event.target : null
        if (el && el.closest('textarea, input, select, [contenteditable="true"]')) return
        while (el && el.parentElement !== area) el = el.parentElement
        if (!el || !el.hasAttribute('data-uid') || !el.dataset.path) return
        event.preventDefault()
        event.stopPropagation()
        const picked = new Set(this.pickedCards(element))
        if (picked.has(el.dataset.path)) picked.delete(el.dataset.path)
        else picked.add(el.dataset.path)
        this.setPickedCards(element, picked)
    }

    /**
     * A mouse pressed on a canvas where no card stands: dragged, it draws a band that picks every
     * card it touches, added to those picked already when Ctrl, Cmd or Shift is held; let go
     * without moving, it lets go of them all. A finger there scrolls the canvas, as it always has.
     */
    armCanvasBand(event, element, area) {
        if (element.dataset.canvasDrag !== '1' || this._entryDrag) return
        if (event.pointerType !== 'mouse' || event.button !== 0) return
        const scroll = area.parentElement
        const target = event.target
        const bare = target === scroll || target === area
            || (target instanceof Element && target.closest('svg.canvas-lines') && !target.closest('.canvas-line'))
            || this.isBareUnder(target, area)
        if (!bare) return
        event.preventDefault()
        const adding = event.ctrlKey || event.metaKey || event.shiftKey
        const before = adding ? new Set(this.pickedCards(element)) : new Set()
        const start = { x: event.clientX, y: event.clientY }
        let band = null
        const box = (e) => ({
            left: Math.min(start.x, e.clientX), top: Math.min(start.y, e.clientY),
            right: Math.max(start.x, e.clientX), bottom: Math.max(start.y, e.clientY),
        })
        const touched = (b) => {
            const picked = new Set(before)
            for (const el of this.canvasCardsOn(area)) {
                if (el.hidden || el.classList.contains('filtered-out') || !el.dataset.path) continue
                const r = el.getBoundingClientRect()
                if (r.left <= b.right && r.right >= b.left && r.top <= b.bottom && r.bottom >= b.top) picked.add(el.dataset.path)
            }
            return picked
        }
        const onMove = (e) => {
            if (e.pointerId !== event.pointerId) return
            if (!band) {
                if (Math.hypot(e.clientX - start.x, e.clientY - start.y) <= 4) return
                band = document.createElement('div')
                band.className = 'canvas-band'
                area.appendChild(band)
                document.body.classList.add('canvas-banding')
            }
            const b = box(e)
            const r = area.getBoundingClientRect()
            band.style.left = `${b.left - r.left}px`
            band.style.top = `${b.top - r.top}px`
            band.style.width = `${b.right - b.left}px`
            band.style.height = `${b.bottom - b.top}px`
            this.setPickedCards(element, touched(b))
        }
        const off = () => {
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            band?.remove()
            document.body.classList.remove('canvas-banding')
        }
        const onUp = (e) => {
            if (e.pointerId !== event.pointerId) return
            if (band) this.setPickedCards(element, touched(box(e)))
            else if (!adding) this.setPickedCards(element, new Set())
            off()
        }
        const onCancel = (e) => {
            if (e.pointerId !== event.pointerId) return
            this.setPickedCards(element, before)
            off()
        }
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
    }

    /// Whether a press on a canvas fell on the body of an entry drawn under it, which is bare
    /// surface: not its title, by which it is dragged, nor a value, a control or a resize grip.
    isBareUnder(target, area) {
        if (!(target instanceof Element)) return false
        const layer = target.closest('.canvas-under')
        if (!layer || layer.parentElement !== area) return false
        if (target.closest('textarea, select, input, button, a[href], [contenteditable="true"], .canvas-resize, .mark-grip, .overseer-pressable')) return false
        const list = target.closest('.overseer-list')
        if (!list || list.parentElement !== layer) return true
        let entry = target
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry) return true
        const bar = this.canvasTitleBarOf(entry)
        if (bar && bar.contains(target)) return false
        const field = target.closest('.overseer-field')
        return !(field && entry.contains(field) && target !== field && !target.closest('label'))
    }

    /// A card lifted on its canvas: when it is one of several picked, the others go with it;
    /// when it is not picked, it goes alone and the others are let go of.
    liftPickedCards(drag) {
        const list = drag.list
        const area = list.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        const at = (el) => ({ el, left: parseFloat(el.style.left), top: parseFloat(el.style.top) })
        drag.from = area && drag.entry.parentElement === area ? at(drag.entry) : null
        drag.along = []
        if (!area || !drag.from || !Number.isFinite(drag.from.left) || !Number.isFinite(drag.from.top)) return
        const picked = this.pickedCards(list)
        if (!picked.has(drag.entry.dataset.path || '')) {
            if (picked.size) this.setPickedCards(list, new Set())
            this.liftCardsInside(drag, at)
            return
        }
        drag.along = this.pickedCardElements(list, area)
            .filter((el) => el !== drag.entry)
            .map(at)
            .filter((c) => Number.isFinite(c.left) && Number.isFinite(c.top))
        this.liftCardsInside(drag, at)
    }

    /// An entry drawn under a canvas, taken with Alt or Shift held: the cards of that canvas whose
    /// top left corner lies inside it - or inside any of the picked ones going with it - are
    /// carried along, all of them written in the one change the drop makes.
    liftCardsInside(drag, at) {
        if (!drag.carry || drag.list.dataset.canvasBeneath === undefined) return
        const hostArea = this.hostAreaOf(drag.list)
        if (!hostArea) return
        const boxes = [drag.from, ...drag.along].map((c) => ({
            left: c.left, top: c.top,
            right: c.left + (parseFloat(c.el.style.width) || c.el.offsetWidth || 0),
            bottom: c.top + (parseFloat(c.el.style.height) || c.el.offsetHeight || 0),
        }))
        for (const el of this.canvasCardsOn(hostArea)) {
            if (el.hidden || el.classList.contains('filtered-out')) continue
            const card = at(el)
            if (!Number.isFinite(card.left) || !Number.isFinite(card.top)) continue
            const inside = boxes.some((b) => card.left >= b.left && card.left <= b.right && card.top >= b.top && card.top <= b.bottom)
            if (inside) drag.along.push(card)
        }
    }

    /// How far the cards carried on a canvas have come, in the area's pixels: no card of them is
    /// taken past the area's top or left edge, so the group keeps its shape.
    canvasDragOffset(drag, area) {
        const r = area.getBoundingClientRect()
        let dx = Math.round(drag.x - drag.offsetX - r.left) - drag.from.left
        let dy = Math.round(drag.y - drag.offsetY - r.top) - drag.from.top
        for (const c of [drag.from, ...drag.along]) {
            dx = Math.max(dx, -c.left)
            dy = Math.max(dy, -c.top)
        }
        return { dx, dy }
    }

    /// The cards that went with a lifted one put back where they stood: the drag came to nothing.
    putBackPickedCards(drag) {
        for (const c of drag.along || []) {
            c.el.style.left = `${c.left}px`
            c.el.style.top = `${c.top}px`
        }
    }

    /// A card carried over its canvas: near an edge of what is shown, the area scrolls on.
    followCanvasDrag(drag) {
        drag.line.hidden = true
        if (drag.along?.length) {
            const area = this.ownCanvasArea(drag.list)
            if (area) {
                const { dx, dy } = this.canvasDragOffset(drag, area)
                for (const c of drag.along) {
                    c.el.style.left = `${c.left + dx}px`
                    c.el.style.top = `${c.top + dy}px`
                }
            }
        }
        const scroll = drag.target
        const r = scroll.getBoundingClientRect()
        const edge = 32
        const step = (near, far, at) => (at < near + edge ? -16 : at > far - edge ? 16 : 0)
        const dx = step(r.left, r.right, drag.x)
        const dy = step(r.top, r.bottom, drag.y)
        if (dx || dy) scroll.scrollBy(dx, dy)
    }

    /**
     * A card let go over its canvas: its entry takes the place it was let go at, both fields in
     * one change, with each field's `on change` run in it - see `app_api::set_in_entries_at`.
     * The picked cards carried with it move by as much, all of them in that one change.
     */
    dropOnCanvas(drag) {
        const list = drag.list
        const area = this.ownCanvasArea(list)
        if (!area) return
        const r = area.getBoundingClientRect()
        const moved = []
        if (drag.from && Number.isFinite(drag.from.left) && Number.isFinite(drag.from.top)) {
            const { dx, dy } = this.canvasDragOffset(drag, area)
            for (const c of [drag.from, ...drag.along]) moved.push({ el: c.el, x: c.left + dx, y: c.top + dy })
        } else {
            moved.push({
                el: drag.entry,
                x: Math.max(0, Math.round(drag.x - drag.offsetX - r.left)),
                y: Math.max(0, Math.round(drag.y - drag.offsetY - r.top)),
            })
        }
        // Each card is written by its own canvas's fields: those carried along by an entry drawn
        // under them are another list's.
        const entries = []
        for (const m of moved) {
            m.list = m.el === drag.entry ? list : this.canvasListOf(m.el)
            const written = this.canvasPlacing(m.list, m.el, m.x, m.y)
            if (!written) { this.putBackPickedCards(drag); return }
            entries.push(written)
        }
        // Shown where they were let go at once; the answer draws them where the file then says.
        for (const m of moved) {
            m.el.style.left = `${m.x}px`
            m.el.style.top = `${m.y}px`
            if (m.el === drag.entry && m.el.parentElement !== area) area.appendChild(m.el)
        }
        for (const canvas of new Set(moved.map((m) => m.list))) {
            if (canvas.dataset.canvasLines) this.drawCanvasLines(canvas, this.canvasNodeOf(canvas))
        }
        const args = entries.length === 1
            ? { entry_path: entries[0].entry_path, entryPath: entries[0].entry_path, settings: entries[0].settings }
            : { entries }
        this.writeByInstruction(drag.entry, 'set_overseer_entry_fields', args)
            .catch((err) => console.warn('The placing failed:', err))
    }

    /// What placing a card at `x`, `y` writes: its entry's address, and its two fields named from
    /// it, as a board's drop names its field. Null when the entry has not both fields.
    canvasPlacing(list, el, x, y) {
        return this.canvasWriting(list, el, [[list.dataset.canvasX, x], [list.dataset.canvasY, y]])
    }

    /// What writing number fields of a card's entry takes - its place, or its size: the entry's
    /// address, and each field named from it. Null when the entry lacks any of them.
    canvasWriting(list, el, pairs) {
        const entryNode = this.nodeDrawnBy(el)
        if (!entryNode || !el.dataset.path) return null
        const entryPath = JSON.parse(el.dataset.path)
        const settings = []
        for (const [name, value] of pairs) {
            const field = this.entryField(entryNode, name)
            if (!field) return null
            const fieldPath = this.fieldPathIn(entryNode, entryPath, field)
            const named = fieldPath && fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
                ? fieldPath.slice(entryPath.length)
                : [name]
            const type = String(field.node_type || field.type || '').toLowerCase()
            settings.push({ node_path: named, value: type === 'int' ? { Integer: value } : { Float: value } })
        }
        return { entry_path: entryPath, settings }
    }

    /**
     * A list drawn as a tree: `tree=` names what makes its hierarchy.
     *
     * Either a list inside each entry that holds its children - `tree="Kids"`, the entries
     * nested in the file - or a field naming the key of each entry's parent - `tree="parent"`,
     * the entries side by side in the file, as the trackers' items are. Both are drawn the same
     * way: one row for each entry, in a run directly inside the list's element, each indented by
     * its depth with lines joining it to its parent. A run rather than boxes inside boxes, so that
     * a row is as wide as the list whatever its depth, and so that a table's columns can line up
     * down the whole tree.
     *
     * The order is worked out here, never kept in the file: each entry stands under its parent,
     * and siblings stand in the order the list shows them, so `sort-by` and a reader's sort order
     * the siblings under each parent and a child never leaves its parent. An entry whose parent
     * is not in the list stands at the top, and so does the first of a cycle of entries naming
     * each other, so that nothing in the file goes unseen.
     */
    treeOf(list) {
        if (String(list?.node_type || list?.type || '').toLowerCase() !== 'list') return ''
        const said = this.getParameterValue(list, 'tree')
        return said === null || said === undefined ? '' : String(said).trim()
    }

    /// Whether a list is the children of an entry of a tree that holds them nested, and so is
    /// drawn as rows of that tree rather than as a list of its own.
    isTreeBranch(node, path) {
        if (String(node?.node_type || node?.type || '').toLowerCase() !== 'list') return false
        if (!Array.isArray(path) || path.length < 2) return false
        const doc = this.app && this.app.currentDocument
        if (!doc) return false
        if (this._treeNamesFor !== doc) {
            this._treeNamesFor = doc
            this._treeNames = new Set()
            const visit = (nodes) => {
                for (const n of nodes || []) {
                    const tree = this.treeOf(n)
                    if (tree) this._treeNames.add(tree)
                    if (Array.isArray(n?.children)) visit(n.children)
                }
            }
            visit(Array.isArray(doc) ? doc : [doc])
        }
        if (!this._treeNames.has(node.name)) return false
        return this.treeRootAbove(path, node.name) !== null
    }

    /// Whether a tree list holds its children nested in its entries, rather than naming parents.
    isNestedTree(list) {
        const tree = this.treeOf(list)
        if (!tree) return false
        const first = (list.children || []).find((e) => e && this.entryField(e, tree))
        const held = first ? this.entryField(first, tree) : this.entryField(this.templateNamed(this.entryTemplateOf(list)), tree)
        return String(held?.node_type || held?.type || '').toLowerCase() === 'list'
    }

    /// The path of the outermost tree list above a path that goes down through the lists its
    /// entries hold their children in - the list that draws everything inside it.
    treeRootAbove(path, name = null) {
        const doc = this.app && this.app.currentDocument
        if (!doc || !Array.isArray(path)) return null
        for (let i = 1; i < path.length; i++) {
            const tree = this.treeOf(this.findNodeByPath(doc, path.slice(0, i)))
            if (tree && (name === null || tree === name) && path.slice(i).includes(tree)) return path.slice(0, i)
        }
        return null
    }

    /**
     * A tree list's rows, in the order they are drawn: each with its entry, the path it is drawn
     * at, its depth from 0, how many children it has, and the place of its parent's row (-1 at
     * the top).
     */
    treeRows(list, path) {
        const tree = this.treeOf(list)
        if (!tree || !Array.isArray(path)) return []
        const shown = (holder) => this.inDisplayOrder(holder).filter((e) => e && typeof e === 'object'
            && String(e.node_type || e.type || '').toLowerCase() !== 'context'
            && !(typeof e.name === 'string' && e.name.startsWith('_'))
            && this.shouldRenderChild(holder, e))
        let top = shown(list).map((entry) => ({ entry, path: this.childPathFor(list, entry, path) }))

        let kidsOf
        const isList = (n) => String(n?.node_type || n?.type || '').toLowerCase() === 'list'
        const branch = top.length ? this.entryField(top[0].entry, tree, tree) : null
        if (isList(branch)) {
            // Nested: each entry's own list holds its children.
            kidsOf = (item) => {
                const kids = this.entryField(item.entry, tree, tree)
                if (!isList(kids)) return []
                const at = this.fieldPathIn(item.entry, item.path, kids)
                if (!at) return []
                // Where it would have been drawn, so that a change inside it is drawn again from
                // there - see `_rerenderSubtree`, which draws the whole tree for it.
                try { kids.__overseer_path = at.slice() } catch (_) { /* found by looking */ }
                return shown(kids).map((entry) => ({ entry, path: this.childPathFor(kids, entry, at) }))
            }
        } else {
            // Side by side: each entry names its parent's key.
            const keyField = this.getParameterValue(list, 'key')
            const valueOf = (entry, name) => {
                const field = name ? this.entryField(entry, name) : null
                const held = field ? this.getNodeValue(field) : null
                return held === null || held === undefined ? '' : String(held).trim()
            }
            const byKey = new Map()
            for (const item of top) {
                const key = valueOf(item.entry, keyField)
                if (key !== '' && !byKey.has(key)) byKey.set(key, item)
            }
            const children = new Map(top.map((item) => [item, []]))
            const hasParent = new Set()
            for (const item of top) {
                const said = keyField ? valueOf(item.entry, tree) : ''
                const parent = said !== '' ? byKey.get(said) : null
                if (parent && parent !== item) {
                    children.get(parent).push(item)
                    hasParent.add(item)
                }
            }
            kidsOf = (item) => children.get(item) || []
            const roots = top.filter((item) => !hasParent.has(item))
            // A cycle has no top to be reached from: its first entry stands at the top.
            const reached = new Set()
            const reach = (item) => {
                if (reached.has(item)) return
                reached.add(item)
                for (const kid of kidsOf(item)) reach(kid)
            }
            roots.forEach(reach)
            for (const item of top) {
                if (reached.has(item)) continue
                roots.push(item)
                reach(item)
            }
            top = top.filter((item) => roots.includes(item))
        }

        const rows = []
        const seen = new Set()
        const walk = (items, depth, parent) => {
            for (const item of items) {
                if (seen.has(item.entry)) continue
                seen.add(item.entry)
                const at = rows.length
                rows.push({ entry: item.entry, path: item.path, depth, parent, kids: 0 })
                if (parent >= 0) rows[parent].kids += 1
                walk(kidsOf(item), depth + 1, at)
            }
        }
        walk(top, 0, -1)
        return rows
    }

    /// Draw a tree list's entries, every row of it, into the list's element - see `treeOf`.
    drawTreeRows(element, list, path, inherited) {
        for (const row of this.treeRows(list, path)) this.renderNode(row.entry, element, inherited, row.path)
    }

    /// Lay a tree list out, if it is one: its rows in order, their folds, and the lines.
    setUpTree(element, list) {
        if (!element || !this.treeOf(list) || this.entriesAreTabs(list)) return
        element.classList.add('view-tree')
        if (String(this.getParameterValue(list, 'view') || '') !== 'table') {
            element.classList.remove('layout-horizontal', 'layout-flow')
            element.classList.add('layout-vertical')
        }
        const indent = this.getParameterValue(list, 'indent')
        if (indent !== null && indent !== undefined && String(indent).trim() !== '') {
            // `indent=12px` comes as a size, `{ Pixels: 12 }`, not as text, and `indent=12` as a
            // number: both are read the way any other size is.
            let size = this.convertCssSizeValue(indent)
            if (typeof size === 'string') size = size.trim()
            if (/^\d+(\.\d+)?$/.test(size)) size = `${size}px`
            if (typeof size === 'string' && size) element.style.setProperty('--tree-indent', size)
        }
        this.arrangeTree(element, list)
    }

    /// Put a tree list's rows in order, hide what is folded away, and draw the lines.
    ///
    /// Written to be run again at any time, as `arrangeBoard` is: a row drawn again after a
    /// change comes back without its place in the tree, and a parent written anew moves its row.
    arrangeTree(element, list) {
        const path = list.__overseer_path || []
        const rows = this.treeRows(list, path)
        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid]')) drawn.set(el.getAttribute('data-uid'), el)
        const placed = rows.map((row) => (row.entry.__uid && drawn.get(row.entry.__uid)) || null)
        // A child added or taken away inside an entry of a nested tree is a change to that entry's
        // own list, which has no element of its own to be drawn again in: its rows are drawn or
        // taken off here instead.
        if (placed.some((el) => !el)) {
            const inherited = { backgroundColor: this.colourHandedAt(element) }
            rows.forEach((row, i) => {
                if (placed[i]) return
                const wrapper = document.createElement('div')
                this.renderNode(row.entry, wrapper, inherited, row.path)
                const fresh = wrapper.firstElementChild
                if (!fresh) return
                const before = placed.slice(0, i).filter(Boolean).pop()
                if (before) before.after(fresh)
                else element.insertBefore(fresh, placed.find(Boolean) || element.querySelector(':scope > .overseer-entries-left-out'))
                placed[i] = fresh
            })
        }
        const kept = new Set(placed.filter(Boolean))
        for (const el of drawn.values()) {
            if (el.classList.contains('tree-row') && !kept.has(el)) el.remove()
        }
        const present = placed.filter(Boolean)
        if (present.length) {
            const set = new Set(present)
            const now = Array.from(element.children).filter((el) => set.has(el))
            if (now.length !== present.length || !now.every((el, i) => el === present[i])) {
                const after = now[now.length - 1].nextSibling
                for (const el of present) element.insertBefore(el, after)
            }
        }
        // A row folded away under any of its ancestors.
        const folded = rows.map((row) => row.kids > 0 && this.isTreeFolded(row.path))
        const away = rows.map(() => false)
        rows.forEach((row, i) => {
            if (row.parent >= 0) away[i] = away[row.parent] || folded[row.parent]
        })
        element.__treeRows = rows.map((row, i) => ({
            element: placed[i], entry: row.entry, depth: row.depth, parent: row.parent, kids: row.kids,
            folded: folded[i], path: row.path,
        }))
        rows.forEach((row, i) => {
            const el = placed[i]
            if (!el) return
            el.classList.add('tree-row')
            el.classList.toggle('tree-folded-away', away[i])
            el.dataset.treeDepth = String(row.depth)
            el.style.setProperty('--tree-depth', String(row.depth))
        })
        // The lines reach up across the space between rows, to meet the row above.
        try {
            const gap = getComputedStyle(element).rowGap
            element.style.setProperty('--tree-gap', /^\d+(\.\d+)?px$/.test(gap) ? gap : '0px')
        } catch (_) { /* rows that touch */ }
        this.drawTreeLines(element)
    }

    /// Every tree list on screen laid out again - after anything is drawn again inside one.
    arrangeTrees() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        for (const element of this.scopedAll('.overseer-list.view-tree')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeTree(element, node)
        }
    }

    /// The lines of a tree, drawn for the rows that show: a guide down from each ancestor that
    /// has a sibling still to come, an elbow into the row, and the chevron of a row with children.
    /// Drawn again whenever what shows changes - a fold, the filter - since a line runs on only
    /// to a sibling that shows.
    drawTreeLines(element) {
        const rows = element.__treeRows
        if (!Array.isArray(rows)) return
        const shows = rows.map((row) => !!row.element
            && !row.element.classList.contains('tree-folded-away')
            && !row.element.classList.contains('filtered-out'))
        // Whether a row is the last of its siblings that shows, and whether any child of it shows.
        const last = rows.map(() => true)
        const anyKidShows = rows.map(() => false)
        const lastSeen = new Map()
        rows.forEach((row, i) => {
            if (!shows[i]) return
            if (lastSeen.has(row.parent)) last[lastSeen.get(row.parent)] = false
            lastSeen.set(row.parent, i)
            if (row.parent >= 0) anyKidShows[row.parent] = true
        })
        const treeAt = element.classList.contains('view-table') ? element.dataset.treeAt : ''
        // A theme whose `tree/style` is `none` draws no lines: only the chevrons, and the rows
        // standing in by their depth say where each one is - in a table, the whole row.
        // `tree/stand = "row"` stands the whole row in with its lines as well, and they are drawn
        // in the gutter that leaves on its left, where no row lies (see `.tree-gutter`).
        let unlined = false
        let standSaid = ''
        try {
            const style = getComputedStyle(element)
            unlined = style.getPropertyValue('--ov-tree-style').trim() === 'none'
            standSaid = style.getPropertyValue('--ov-tree-stand').trim()
        } catch (_) { /* not drawn */ }
        const stands = !!treeAt && (standSaid === 'row' || (unlined && standSaid !== 'column'))
        const guttered = stands && !unlined
        element.classList.toggle('tree-unlined', unlined)
        element.classList.toggle('tree-stands', stands)
        // In a table the lines are measured, as only the drawn page knows the two things they
        // need: how far it is up to the row above, across its margins and borders, and where the
        // middle of the row's first line is - a row's lines of its own (a fold opened, a bar)
        // would otherwise pull the elbow down into them. Where the theme says the elbow, it is
        // the theme's.
        let measured = null
        if (treeAt) {
            let elbowSaid = ''
            try { elbowSaid = getComputedStyle(element).getPropertyValue('--ov-tree-elbow').trim() } catch (_) { /* not drawn */ }
            measured = new Map()
            let above = null
            rows.forEach((row, i) => {
                const el = row.element
                if (!shows[i] || !el.isConnected || el.offsetHeight === 0) return
                const style = getComputedStyle(el)
                const box = el.getBoundingClientRect()
                const border = (side) => parseFloat(style[`border${side}Width`] || '0')
                const top = box.top + border('Top')
                const bottom = box.bottom - border('Bottom')
                const cell = el.querySelector(':scope > .tree-cell')
                measured.set(i, {
                    gap: above === null ? 0 : Math.max(0, top - above.inner),
                    elbow: elbowSaid || !cell ? '' : `${cell.getBoundingClientRect().top - top + cell.offsetHeight / 2}px`,
                    // A gutter's lines are measured from the row's outside, across its borders,
                    // so that none of them is drawn over the row or the one above.
                    outerGap: above === null ? 0 : Math.max(0, box.top - above.outer),
                    borders: { top: border('Top'), bottom: border('Bottom'), left: border('Left') },
                })
                above = { inner: bottom, outer: box.bottom }
            })
            // Drawn before the page laid the table out: measured again once it has.
            if (measured.size === 0 && shows.some(Boolean) && !element.__treeMeasureAsked) {
                element.__treeMeasureAsked = true
                requestAnimationFrame(() => {
                    element.__treeMeasureAsked = false
                    if (element.isConnected) this.drawTreeLines(element)
                })
            }
        }
        rows.forEach((row, i) => {
            const el = row.element
            if (!el) return
            for (const old of el.querySelectorAll(':scope > .tree-lines, :scope > .tree-gutter')) old.remove()
            if (!shows[i]) return
            const lines = document.createElement('div')
            lines.className = 'tree-lines'
            const at = measured && measured.get(i)
            if (treeAt) {
                lines.style.gridColumn = treeAt
                if (at) {
                    lines.style.setProperty('--tree-gap', `${at.gap}px`)
                    if (at.elbow) lines.style.setProperty('--tree-elbow-y', at.elbow)
                }
            }
            let gutter = null
            if (guttered && row.depth > 0) {
                gutter = document.createElement('div')
                gutter.className = 'tree-gutter'
                if (at) {
                    gutter.style.setProperty('--tree-gap', `${at.outerGap}px`)
                    gutter.style.setProperty('--tree-border-top', `${at.borders.top}px`)
                    gutter.style.setProperty('--tree-border-bottom', `${at.borders.bottom}px`)
                    gutter.style.setProperty('--tree-border-left', `${at.borders.left}px`)
                    if (at.elbow) gutter.style.setProperty('--tree-elbow-y', `calc(${at.elbow} + ${at.borders.top}px)`)
                }
            }
            const line = (kind, column) => {
                if (unlined) return
                // In the gutter, a line under the row's own start would lie under the row.
                if (guttered && (!gutter || kind === 'tree-stem')) return
                const piece = document.createElement('span')
                piece.className = kind
                piece.style.setProperty('--tree-column', String(column))
                ;(gutter || lines).appendChild(piece)
            }
            // Up the chain: a guide in the column of each ancestor below the top that has a
            // sibling still to come under the same parent.
            for (let at = row.parent; at >= 0; at = rows[at].parent) {
                if (rows[at].depth >= 1 && !last[at]) line('tree-guide', rows[at].depth - 1)
            }
            if (row.depth > 0) {
                line(last[i] ? 'tree-elbow tree-elbow-last' : 'tree-elbow', row.depth - 1)
                line(row.kids > 0 ? 'tree-branch' : 'tree-branch tree-branch-leaf', row.depth - 1)
            }
            if (row.kids > 0) {
                // Down from under the chevron to the first child, when one shows.
                if (anyKidShows[i]) line('tree-stem', row.depth)
                const chevron = document.createElement('button')
                chevron.type = 'button'
                chevron.className = 'tree-chevron'
                chevron.style.setProperty('--tree-column', String(row.depth))
                chevron.setAttribute('aria-expanded', row.folded ? 'false' : 'true')
                chevron.setAttribute('aria-label', row.folded ? 'Unfold' : 'Fold')
                // Not the start of a drag, nor a press of the row it is on.
                chevron.addEventListener('pointerdown', (event) => event.stopPropagation())
                chevron.addEventListener('click', (event) => {
                    event.preventDefault()
                    event.stopPropagation()
                    this.setTreeFolded(row.path, !row.folded)
                    const doc = this.app && this.app.currentDocument
                    let list = null
                    try { list = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { list = null }
                    if (list) this.arrangeTree(element, list)
                })
                lines.appendChild(chevron)
            }
            el.appendChild(lines)
            if (gutter) el.appendChild(gutter)
        })
    }

    /// Whether a tree's row has its children folded away. Kept as a div's fold is - by the entry's
    /// key, in this tab - and never written: it is only how somebody is looking.
    isTreeFolded(path) {
        // Apart from a div's fold, since an entry can be a foldable div as well.
        const state = this.foldsHere().get(`tree:${this.foldKeyFor(path)}`)
        return !!(state && state.folded)
    }

    setTreeFolded(path, folded) {
        const folds = this.foldsHere()
        const key = `tree:${this.foldKeyFor(path)}`
        if (folded) folds.set(key, { folded: true })
        else folds.delete(key)
        this.keepFolds()
    }

    /** Put every board's entries back in the columns they now belong in. */
    arrangeBoards() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        for (const element of this.scopedAll('.overseer-list.view-board')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeBoard(element, node)
        }
        this.arrangeCanvases()
    }

    /**
     * The lanes of a board a dragged entry can be dropped in: the values its field would offer.
     *
     * Its own lane only where a drop there means something - a board that says `movable=true`
     * and is not sorted, where it puts the entry in another place among its neighbours.
     */
    lanesTaking(board, entry, own) {
        const entryNode = this.nodeDrawnBy(entry)
        const field = entryNode ? this.entryField(entryNode, board.dataset.board) : null
        if (!field || !this.isEnum(field) || this.getEffectiveMutableMode(field, entry) === 'false') return []
        const vocabulary = this.tagVocabulary(field)
        const held = String(this.getNodeValue(field) ?? '').trim()
        const reorders = board.dataset.movable === '1' && board.dataset.sorted !== '1'
        // The same values the field's own picker leaves out - see `createEnumElement`.
        const withheld = new Set(String(this.getParameterValue(field, 'withhold') ?? '')
            .split(',').map(s => s.trim()).filter(Boolean))
        return Array.from(board.querySelectorAll(':scope > .overseer-board > .board-column'))
            .filter((c) => c.dataset.unlisted !== '1'
                && (!own || reorders || c.dataset.value !== held)
                && !withheld.has(c.dataset.value)
                && vocabulary.get(c.dataset.value)?.offered !== false)
    }

    /**
     * Everywhere a dragged entry can be dropped: lists, and lanes of boards.
     *
     * A board's own lanes always, since a drop there is a value picked. Anything else only from
     * a movable list or board, into a movable one made from the same template - the backend
     * moves nothing else.
     */
    dropTargetsFor(drag) {
        const out = []
        // A tree's row goes to a place in its own tree, its branch with it.
        if (drag.list.dataset.treeMove) return [drag.list]
        // A canvas's card goes to a place on its own canvas, and nowhere else.
        // One drawn under another canvas goes to a place on that one, which its layer lies over.
        if (drag.list.dataset.canvasDrag) {
            const area = drag.list.dataset.canvasBeneath !== undefined && this.hostAreaOf(drag.list)
                ? this.hostAreaOf(drag.list).parentElement
                : drag.list.querySelector(':scope > .overseer-canvas > .canvas-scroll')
            return area ? [area] : []
        }
        if (drag.copy) return this.copyTargetsFor(drag)
        // Not moved where it says it stays - dragged at all only because its list copies too.
        if (drag.list.dataset.copyable === '1' && this.entryStays(this.nodeDrawnBy(drag.entry))) return []
        const template = drag.list.dataset.movable === '1' ? (drag.list.dataset.entryTemplate || '') : null
        for (const list of template === null ? [] : this.scopedAll('.overseer-list[data-movable="1"]')) {
            if (list.dataset.board || list.dataset.treeMove || list.dataset.canvasX) continue
            const accepts = list === drag.list
                ? list.dataset.sorted !== '1' || this.entriesTiedWith(list, drag.entry).length > 1
                :(template !== '' && list.dataset.entryTemplate === template && !drag.entry.contains(list))
            if (accepts) out.push(list)
        }
        for (const board of this.scopedAll('.overseer-list.view-board')) {
            const own = board === drag.list
            if (!own && (!template || board.dataset.movable !== '1'
                || board.dataset.entryTemplate !== template || drag.entry.contains(board))) continue
            out.push(...this.lanesTaking(board, drag.entry, own))
        }
        return out
    }

    /**
     * Everywhere a copy of a dragged entry can be dropped: its own list, and any list or board's
     * lane made from the same template that says `movable=true` or `copyable=true` - but never a
     * keyed list holding its key already, its own among them. The backend checks it all again.
     */
    copyTargetsFor(drag) {
        const out = []
        const template = drag.list.dataset.entryTemplate || ''
        const shares = (list) => list === drag.list
            || (template !== '' && list.dataset.entryTemplate === template && !drag.entry.contains(list))
        for (const list of this.scopedAll('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"]')) {
            if (list.dataset.board || list.dataset.treeMove || list.dataset.canvasX) continue
            if (shares(list) && !this.holdsKeyOf(list, drag.entry)) out.push(list)
        }
        for (const board of this.scopedAll('.overseer-list.view-board')) {
            if (board.dataset.movable !== '1' && board.dataset.copyable !== '1') continue
            if (shares(board) && !this.holdsKeyOf(board, drag.entry)) out.push(...this.lanesTaking(board, drag.entry, false))
        }
        return out
    }

    coerceSortKey(key) {
        // Support numbers and string keys; fall back to string comparison
        if (key === null || key === undefined) return Number.MAX_SAFE_INTEGER
        if (typeof key === 'number') return key
        // If OverseerValue serialized object, try common shapes
        if (typeof key === 'object') {
            if (key.Integer !== undefined) return Number(key.Integer)
            if (key.Float !== undefined) return floatOf(key.Float)
            if (key.String !== undefined) return String(key.String)
            // try toString last
            try { return String(key) } catch (_) { return Number.MAX_SAFE_INTEGER }
        }
        const n = Number(key)
        return isNaN(n) ? String(key) : n
    }

    createListItemElement(node) {
        const listItem = document.createElement('div')
        listItem.className = 'overseer-list-item'

    if (DEBUG_MODE) console.log('[DEBUG] createListItemElement:', { nodeType: node.node_type, node });

        // Check if this is a simple value list item (has a value parameter but no children)
        const hasValue = node.parameters && node.parameters["value"] !== undefined
        const hasChildren = node.children && Array.isArray(node.children) && node.children.length > 0
        
        if (hasValue && !hasChildren) {
            // This is a simple value list item like - "some string"
            if (DEBUG_MODE) console.log('[DEBUG] List item is simple value node:', node);
            const value = this.getNodeValue(node)
            if (value !== null && value !== undefined) {
                const valueElement = document.createElement('span')
                valueElement.className = 'overseer-list-value'
                this.setTextWithIcons(valueElement, value, node)
                listItem.appendChild(valueElement)
            }
        } else {
            // Check if it's a typed value node (string, int, float, bool, date, text)
            const valueTypes = ['string', 'int', 'float', 'bool', 'date', 'text']
            const nodeType = (node.node_type || node.type || '').toLowerCase()
            
            if (valueTypes.includes(nodeType)) {
                let valueElement
                if (DEBUG_MODE) console.log('[DEBUG] List item is typed value node, extracting value:', node);
                switch (nodeType) {
                    case 'string':
                        valueElement = this.createStringElement(node)
                        break
                    case 'int':
                    case 'float':
                        valueElement = this.createNumberElement(node)
                        break
                    case 'bool':
                        valueElement = this.createBooleanElement(node)
                        break
                    case 'date':
                        valueElement = this.createDateElement(node)
                        break
                    case 'text':
                        valueElement = this.createTextElement(node)
                        break
                    default:
                        valueElement = this.setTextWithIcons(document.createElement('span'), this.getNodeValue(node) || '', node)
                }
                listItem.appendChild(valueElement)
            } else {
                // Complex list item with children: do NOT render children here.
                // Let the generic renderNode() flow render node.children exactly once
                // so inherited background-color is computed consistently per parent.
                if (hasChildren) {
                    if (DEBUG_MODE) console.log(`[DEBUG] List item is complex node with ${node.children.length} children (deferred to renderNode):`, node.children.map(c => ({ name: c.name, type: c.node_type, parameters: c.parameters })));
                } else {
                    if (DEBUG_MODE) console.log('[DEBUG] List item has no value or children:', node);
                }
            }
        }

    // Apply layout and node styles so spacing/appearance are consistent
    try { this.applyLayoutStyles(listItem, node) } catch(_) {}
    this.applyNodeStyles(listItem, node)
        return listItem
    }

    /**
     * A whole entry as the thing you press.
     *
     * A button is its own node, so pressing one means hitting it - and on a phone, ticking a
     * shopping item off meant hitting a small button at the end of a row that is mostly not the
     * button. A div that declares `on click` is pressed wherever it is touched instead.
     *
     * Wherever nothing inside it answers for itself, that is - see `whatTakesTheTap`. The press
     * itself goes the way a button's does, by the div's path, and the backend never knew the
     * difference: the owner of an `on click` was always any node.
     *
     * Not a link proxy: that draws a button of its own for an `on click`, in `renderEventControls`,
     * and pressing the proxy as well would be the same action twice.
     */
    makePressable(element, node) {
        const type = (node.node_type || node.type || '').toLowerCase()
        const drawnAsAField = ['tab', 'list', 'string', 'textbox', 'text', 'tags', 'enum', 'int', 'float',
            'date', 'timestamp', 'bool', 'button', 'checkbox', 'chart', 'mount'].includes(type)
        if (drawnAsAField) return
        const taps = this.declaresEvent(node, 'click')
        const doubles = this.declaresEvent(node, 'dblclick')
        if (!taps && !doubles && !this.declaresEvent(node, 'hold')) return
        if (node.parameters && node.parameters.link !== undefined) return

        if (doubles) this.listenForDoubleTap(element, node)
        if (!taps && !this.declaresEvent(node, 'hold')) return

        element.classList.add('overseer-pressable')
        element.setAttribute('role', 'button')
        element.tabIndex = 0

        const reachesThis = (event) => this.whatTakesTheTap(event.target, element) === element
        const press = () => {
            if (!taps) return
            this.emitEvent(node, element, 'click')
                .catch((err) => console.warn('Action execution failed:', err))
        }
        // Before the click listener below, so that the click ending a hold never reaches it.
        this.listenForHold(element, node, { reaches: reachesThis, onTap: press })

        element.addEventListener('click', (event) => {
            if (!reachesThis(event)) return
            // A drag to select some text ends in a click, and copying a name is not buying it.
            try {
                const selected = window.getSelection()
                if (selected && !selected.isCollapsed && element.contains(selected.anchorNode)) return
            } catch (_) { /* no selection to speak of */ }
            // Whatever let the tap through must not act on it as well: a checkbox that only
            // shows something would flip under the finger and then flip back.
            event.preventDefault()
            press()
        })
        element.addEventListener('keydown', (event) => {
            if (event.target !== element) return
            if (event.key !== 'Enter' && event.key !== ' ') return
            event.preventDefault()
            press()
        })

        // Looking pressable where a tap would press it, and not over a field that keeps its own.
        element.addEventListener('pointerover', (event) => {
            element.classList.toggle('would-press', reachesThis(event))
        })
        element.addEventListener('pointerdown', (event) => {
            if (reachesThis(event)) element.classList.add('is-pressed')
        })
        const letGo = () => element.classList.remove('is-pressed')
        element.addEventListener('pointerup', letGo)
        element.addEventListener('pointercancel', letGo)
        element.addEventListener('pointerleave', () => {
            letGo()
            element.classList.remove('would-press')
        })
    }

    /**
     * A double click - a double tap on a phone - on a node that declares `on dblclick`, wherever
     * nothing inside it answers for itself: a field that can be edited there keeps its own double
     * tap, which edits it. The clicks that make it up are clicks as ever, so a node with both
     * `on click` and `on dblclick` runs its click on each of them first.
     *
     * A node that only answers a double tap is not drawn as pressable: a single click on it does
     * nothing, and a row that lit up under the pointer would say otherwise. It is marked all the
     * same, so that the worked-out values in it pass their double taps on to it, and so that one
     * inside another such node takes the double tap itself.
     */
    listenForDoubleTap(element, node) {
        element.dataset.doubleTaps = '1'
        element.addEventListener('dblclick', (event) => {
            if (this.whatTakesTheTap(event.target, element, 'dblclick') !== element) return
            // The browser selects the word under a double click; here it was a gesture, not that.
            try { window.getSelection()?.removeAllRanges() } catch (_) { /* nothing selected */ }
            this.emitEvent(node, element, 'dblclick')
                .catch((err) => console.warn('Action execution failed:', err))
        })
    }

    /// How long a press on the node has to be held to be a hold, in milliseconds: `hold=2` and
    /// `hold="2s"` are two seconds, `hold="600ms"` is what it says, and a node that says nothing
    /// waits a little over half a second, about as long as a phone's own long press.
    holdTimeOf(node) {
        return millisecondsSaid(this.getParameterValue(node, 'hold')) ?? 600
    }

    /**
     * Tell a tap from a hold, for a node that declares `on hold`.
     *
     * A press held still for the node's hold time runs `on hold`, and the click the browser sends
     * when it is let go is swallowed; one let go sooner is a click as ever, left to the listener
     * registered after this one, which is why this one has to be registered first. A press that
     * moves away or is taken over by a scroll is neither. A right-click is a hold at once, since a
     * mouse has a button for it; a phone's long press brings up the same event, and there the
     * timer decides instead. From the keyboard, Enter or Space held is a hold, and let go sooner
     * is `onTap`.
     *
     * A drag that has begun on a movable list's entry is a drag, and not a hold as well.
     */
    listenForHold(element, node, { reaches = () => true, onTap = () => {} } = {}) {
        if (!this.declaresEvent(node, 'hold')) return
        element.dataset.holds = '1'
        const hold = () => this.emitEvent(node, element, 'hold')
            .catch((err) => console.warn('Action execution failed:', err))
        let timer = null
        let start = null
        let swallow = false
        const stop = () => {
            if (timer) clearTimeout(timer)
            timer = null
            this.hideHoldFill(element)
        }
        const abandon = () => {
            if (!timer) return
            stop()
            swallow = true
        }
        const arm = (onTime) => {
            stop()
            const ms = this.holdTimeOf(node)
            timer = setTimeout(() => {
                timer = null
                this.hideHoldFill(element)
                if (this._entryDrag && this._entryDrag.started) return
                onTime()
            }, ms)
            this.showHoldFill(element, ms)
        }

        element.addEventListener('click', (event) => {
            if (!swallow) return
            swallow = false
            event.preventDefault()
            event.stopImmediatePropagation()
        })
        element.addEventListener('pointerdown', (event) => {
            swallow = false
            if (event.pointerType === 'mouse' && event.button !== 0) return
            if (!reaches(event)) return
            start = { x: event.clientX, y: event.clientY, id: event.pointerId, touch: event.pointerType !== 'mouse' }
            arm(() => { swallow = true; hold() })
        })
        element.addEventListener('pointermove', (event) => {
            if (!timer || !start || event.pointerId !== start.id) return
            if (Math.hypot(event.clientX - start.x, event.clientY - start.y) > 10) abandon()
        })
        element.addEventListener('pointerup', () => { stop(); start = null })
        element.addEventListener('pointercancel', () => { abandon(); start = null })
        element.addEventListener('pointerleave', () => { abandon(); start = null })
        element.addEventListener('contextmenu', (event) => {
            if (!reaches(event)) return
            event.preventDefault()
            // A finger held down is the timer's to decide; the menu a phone offers is not wanted.
            if (timer && start && start.touch) return
            stop()
            start = null
            hold()
        })

        let keyDown = false
        const isPressKey = (event) => event.target === element && (event.key === 'Enter' || event.key === ' ')
        // In the capture phase, so that a pressable div's own keydown, which taps at once, never
        // sees a key that may turn out to be a hold.
        element.addEventListener('keydown', (event) => {
            if (!isPressKey(event)) return
            event.preventDefault()
            event.stopImmediatePropagation()
            if (event.repeat || keyDown) return
            keyDown = true
            arm(() => { keyDown = false; hold() })
        }, true)
        element.addEventListener('keyup', (event) => {
            if (!isPressKey(event)) return
            // A button clicks itself when Space is let go.
            event.preventDefault()
            if (!keyDown) return
            keyDown = false
            stop()
            onTap()
        }, true)
        element.addEventListener('blur', () => { keyDown = false; stop() })
    }

    /**
     * Let the entries of a list be dragged - to another place in it, or into another list.
     *
     * Only where the document says so: the list says `movable=true`, and writes are allowed
     * where it is, since a drag is a write. Two lists trade entries only when both are movable
     * and make their entries from the same template; the backend checks all of it again, so this
     * decides only what the page offers.
     *
     * One listener on the list rather than one per entry, so entries drawn again after a change
     * are draggable without anybody remembering to say so.
     */
    makeEntriesMovable(element, node) {
        if (!element || !node) return
        const said = String(this.getParameterValue(node, 'movable') ?? '').trim().toLowerCase()
        const moves = said === 'true' || said === 'anywhere'
        // `copyable=true`: a drag with the copy key held - or any drag, where the list does not
        // move its entries - leaves the entry where it is and puts a copy where it is dropped.
        const copies = String(this.getParameterValue(node, 'copyable') ?? '').trim().toLowerCase() === 'true'
        if (!moves && !copies) return
        if (this.getEffectiveMutableMode(node, element) !== 'true') return
        if (this.entriesAreTabs(node)) return
        // Nor is there anywhere to drag to while a reader has it sorted: the order on screen is
        // not the list's, and a drag in it would write an order nobody can see.
        if (this.isColumnSorted(node)) {
            delete element.dataset.movable
            delete element.dataset.copyable
            return
        }
        // A list drawn in an order worked out from its entries has an order to drag into only
        // among the entries it ties, which it draws in the file's order: an entry dropped in it
        // from elsewhere lands where the order puts it.
        const sorted = this.getParameterValue(node, 'sort-by') != null
            || this.getParameterValue(node, 'sort_by') != null
            || this.getParameterValue(node, 'sort') != null
            || (node.children || []).some((c) => c?.parameters?._ui_sort_key !== undefined)
        // A tree's row is dragged with its branch, to a place among the rows - see
        // `followTreeDrag`; in a tree kept sorted, only to where its order puts it. Not one that
        // holds its children nested and is kept sorted, whose rows are entries of other lists.
        const tree = this.treeOf(node) !== '' && element.classList.contains('view-tree')
            && !(sorted && this.isNestedTree(node))
        if (!tree && this.isNestedTree(node)) return
        // A tree's rows, and a canvas's cards, are not copied: they go where their own drags put
        // them.
        const copiesHere = copies && !tree && element.dataset.canvasDrag !== '1'
        if (!moves && !copiesHere) return
        if (moves) element.dataset.movable = '1'
        else delete element.dataset.movable
        if (copiesHere) element.dataset.copyable = '1'
        else delete element.dataset.copyable
        const key = String(this.getParameterValue(node, 'key') ?? '').trim()
        if (key) element.dataset.listKey = key
        else delete element.dataset.listKey
        element.dataset.entryTemplate = this.entryTemplateOf(node)
        if (tree) element.dataset.treeMove = said === 'anywhere' ? 'anywhere' : 'siblings'
        else delete element.dataset.treeMove
        if (sorted) element.dataset.sorted = '1'
        else delete element.dataset.sorted
        this.listenForEntryDrags(element)
    }

    /// The listeners a list's entries are dragged by - once for each list element.
    listenForEntryDrags(element) {
        if (element.__movable) return
        element.__movable = true
        element.addEventListener('pointerdown', (event) => this.armEntryDrag(event, element))
        // A drag ends in a click on whatever it ended over, and that is not a press.
        element.addEventListener('click', (event) => {
            if (!this._dragJustEnded) return
            event.preventDefault()
            event.stopPropagation()
        }, true)
    }

    /// The template a list makes its entries from, by name - what `entry=<...>` says.
    entryTemplateOf(node) {
        const raw = node?.parameters?.entry
        const said = raw && typeof raw === 'object' ? (raw.Template ?? raw.String) : raw
        const last = String(said ?? '').split('/').pop().trim()
        return last.replace(/^<(.*)>$/, '$1').trim()
    }

    /**
     * A pointer went down in a movable list: it becomes a drag once it means one.
     *
     * With a mouse that is a few pixels of movement with the button held, so a click is still a
     * click and a double click still edits. A finger has to hold still a moment first, because a
     * finger that moves straight away is scrolling the page - and the page is used on a phone.
     * Never from inside something that keeps its own pointer: an editor, a box, a link. Nor from a
     * field's value, where a press and a move select its text: an entry is grabbed by what lies
     * around its values - a field's padding and label, the gaps between fields, its own space.
     * A grip (`mark (type="grip")`) the entry holds always drags it, and a finger on one drags at
     * once.
     */
    armEntryDrag(event, list) {
        if (this._entryDrag) return
        if (event.pointerType === 'mouse' && event.button !== 0) return
        const target = event.target
        if (!target || !target.closest) return
        // The innermost movable list a pointer is in is the one it drags in.
        if (target.closest('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"], .overseer-list[data-board-drag="1"], .overseer-list[data-canvas-drag="1"]') !== list) return
        // A grip is there to be dragged by, whatever lies around it.
        const grip = target.closest('.mark-grip')
        const byGrip = !!grip && list.contains(grip)
        if (!byGrip) {
            if (target.closest('textarea, select, input, a[href], [contenteditable="true"]')) return
            // The title an entry drawn under a canvas is held by is grabbed by its words too.
            const field = target.closest('.overseer-field')
            if (field && list.contains(field) && target !== field && !target.closest('label')
                && list.dataset.canvasBeneath === undefined) return
        }
        let entry = target
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry || !entry.dataset || !entry.dataset.uid || !entry.dataset.path) return
        // An entry drawn under another canvas is held by its title; the rest of it is that
        // canvas's bare surface, where a band starts - see `armCanvasBand`.
        if (list.dataset.canvasBeneath !== undefined && !byGrip) {
            const bar = this.canvasTitleBarOf(entry)
            if (!bar || !bar.contains(target)) return
        }
        if (!this.entryCanBeDragged(entry, list)) return

        const touch =event.pointerType === 'touch' || event.pointerType === 'pen'
        // A finger has no key to hold, so a list that only copies is not dragged by one.
        const copyable = list.dataset.copyable === '1' && !touch
        if (touch && list.dataset.movable !== '1' && list.dataset.boardDrag !== '1' && list.dataset.canvasDrag !== '1') return
        const drag = {
            list, entry, touch, copyable,
            copy: this.dragCopies(list, copyable, this.copyKeyHeld(event)),
            pointerId: event.pointerId,
            startX: event.clientX, startY: event.clientY,
            x: event.clientX, y: event.clientY,
            started: false, timer: null, target: null, before: null,
            // Alt or Shift held as an entry drawn under a canvas is taken: the cards on it go too.
            carry: !!(event.altKey || event.shiftKey),
        }
        const end = (dropped) => this.endEntryDrag(dropped)
        const onMove = (e) => {
            if (e.pointerId !== drag.pointerId) return
            drag.x = e.clientX
            drag.y = e.clientY
            this.switchEntryDrag(this.copyKeyHeld(e))
            const far = Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY)
            if (!drag.started) {
                if (drag.touch) { if (far > 8) end(false) }
                else if (far > 5) this.beginEntryDrag()
                return
            }
            e.preventDefault()
            this.followEntryDrag()
        }
        const onUp = (e) => {
            if (e.pointerId !== drag.pointerId) return
            // The key as it is when the entry is let go decides between a move and a copy.
            this.switchEntryDrag(this.copyKeyHeld(e))
            end(drag.started)
        }
        const onCancel = (e) => { if (e.pointerId === drag.pointerId) end(false) }
        // Once a finger is dragging, moving it must not scroll the page as well.
        const onTouchMove = (e) => { if (drag.started && e.cancelable) e.preventDefault() }
        const onKey = (e) => {
            if (e.key === 'Escape') end(false)
            else this.switchEntryDrag(this.copyKeyHeld(e))
        }
        const onKeyUp = (e) => this.switchEntryDrag(this.copyKeyHeld(e))
        // A long press asks for the browser's menu, which would end the drag under it.
        const onMenu = (e) => { if (drag.touch) e.preventDefault() }
        drag.off = () => {
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            window.removeEventListener('touchmove', onTouchMove)
            window.removeEventListener('keydown', onKey)
            window.removeEventListener('keyup', onKeyUp)
            window.removeEventListener('contextmenu', onMenu)
        }
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
        window.addEventListener('touchmove', onTouchMove, { passive: false })
        window.addEventListener('keydown', onKey)
        window.addEventListener('keyup', onKeyUp)
        window.addEventListener('contextmenu', onMenu)
        this._entryDrag = drag
        // A finger on a grip means the drag: the hold only stands in for knowing that.
        if (touch && byGrip) this.beginEntryDrag()
        else if (touch) drag.timer = setTimeout(() => this.beginEntryDrag(), 350)
    }

    /// Whether the key that turns a drag into a copy is held: Option on a Mac, where Ctrl and a
    /// click is the right button's, and Ctrl elsewhere, as file managers have it.
    copyKeyHeld(event) {
        if (!event) return false
        const platform = (typeof navigator !== 'undefined' && (navigator.userAgentData?.platform || navigator.platform || navigator.userAgent)) || ''
        return /mac|iphone|ipad/i.test(platform) ? !!event.altKey : !!event.ctrlKey
    }

    /// Whether a drag in `list` copies: with the key held, where its list says `copyable=true`, and
    /// always where the list copies and does not move - but a board's drag picks a lane, and
    /// copies only with the key held.
    dragCopies(list, copyable, held) {
        if (!copyable) return false
        return held || (list.dataset.movable !== '1' && !list.dataset.board)
    }

    /// The copy key pressed or let go during a drag: it becomes a copy or a move, and the places it
    /// can go are marked again.
    switchEntryDrag(held) {
        const drag = this._entryDrag
        if (!drag) return
        const copy = this.dragCopies(drag.list, drag.copyable, held)
        if (copy === drag.copy) return
        drag.copy = copy
        if (!drag.started) return
        drag.shell?.classList.toggle('is-copy', copy)
        document.body.classList.toggle('overseer-copying', copy)
        for (const shown of this.scopedAll('.accepts-drop, .drop-here')) shown.classList.remove('accepts-drop', 'drop-here')
        for (const target of this.dropTargetsFor(drag)) target.classList.add('accepts-drop')
        this.followEntryDrag()
    }

    /// Whether a keyed list already holds an entry with the dragged entry's key, so that a copy of
    /// it would share an address there.
    holdsKeyOf(list, entry) {
        const key = list.dataset.listKey
        if (!key) return false
        const value = (node) => {
            const field = node ? this.entryField(node, key) : null
            const held = field ? this.getNodeValue(field) : null
            return held === null || held === undefined ? '' : String(held).trim()
        }
        const wanted = value(this.nodeDrawnBy(entry))
        const node = this.nodeDrawnBy(list)
        return (node?.children || []).some((other) => other && value(other) === wanted)
    }

    /**
     * Whether an entry of a list that can be dragged in can be dragged now.
     *
     * Not when it says it stays where it is (`movable=false`, a pinned item's formula, say). Nor
     * in a list the document keeps sorted, when its order ties it with no other entry there and
     * there is no other list on the page that takes its entries.
     */
    entryCanBeDragged(entry, list) {
        // A copy leaves the entry where it is, so one that stays can be copied all the same.
        if (list.dataset.copyable === '1') return !this.isGivenEntry(this.nodeDrawnBy(entry))
        if (this.entryStays(this.nodeDrawnBy(entry))) return false
        // A board's entry is a value to pick, sorted or not, and a canvas's card a place to put.
        if (list.dataset.board || list.dataset.canvasDrag) return true
        if (list.dataset.sorted !== '1') return true
        if (this.entriesTiedWith(list, entry).length > 1) return true
        const template = list.dataset.entryTemplate || ''
        if (template === '') return false
        return Array.from(this.scopedAll('.overseer-list[data-movable="1"]'))
            .some((other) => other !== list && other.dataset.entryTemplate === template && !entry.contains(other))
    }

    /// Whether an entry says `movable=false` - usually from its template, often as a formula. An
    /// entry the template gives always stays: it is the template's, and stands first.
    entryStays(node) {
        if (!node) return false
        if (this.isGivenEntry(node)) return true
        const said = this.getParameterValue(node, 'movable')
        return said === false || String(said ?? '').trim().toLowerCase() === 'false'
    }

    /// Mark each grip on the page as one that drags its entry now or not, which is how it is drawn:
    /// faint where its list cannot be dragged, where its entry stays, or where it has nowhere to go.
    /// After every drawing, since a value can change any of them.
    arrangeGrips() {
        for (const grip of this.scopedAll('.mark-grip')) {
            grip.dataset.live = this.gripCanDrag(grip) ? '1' : '0'
        }
    }

    /// Whether a list entry is one its list's template gives, rather than one the document wrote.
    isGivenEntry(node) {
        const said = node && node.parameters ? node.parameters._entry_from_template : undefined
        return said === true || (said !== null && typeof said === 'object' && said.Boolean === true)
    }

    gripCanDrag(grip) {
        // The same list a press on it would drag in - see `armEntryDrag`.
        const list = grip.closest('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"], .overseer-list[data-board-drag="1"], .overseer-list[data-canvas-drag="1"]')
        if (!list) return false
        let entry = grip
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry || !entry.dataset || !entry.dataset.uid || !entry.dataset.path) return false
        return this.entryCanBeDragged(entry, list)
    }

    /// Whether an element is one of a list's entries: drawn in it, or in a column of it as a board.
    isEntryElementOf(el, list) {
        const parent = el.parentElement
        if (!parent) return false
        if (parent === list) return true
        const holds = parent.classList.contains('board-column-body')
            || parent.classList.contains('canvas-area')
        return holds && parent.closest('.overseer-list') === list
    }

    /// The pointer means a drag: lift the entry and mark where it can go.
    beginEntryDrag() {
        const drag = this._entryDrag
        if (!drag || drag.started) return
        // Nothing to lift when there is nowhere to put it: a board's entry whose value cannot be
        // picked, say.
        const targets = this.dropTargetsFor(drag)
        if (targets.length === 0) { this.endEntryDrag(false); return }
        drag.started = true
        clearTimeout(drag.timer)
        const rect = drag.entry.getBoundingClientRect()
        drag.offsetX = drag.startX - rect.left
        drag.offsetY = drag.startY - rect.top
        const ghost = drag.entry.cloneNode(true)
        ghost.removeAttribute('data-path')
        ghost.removeAttribute('data-uid')
        for (const inner of ghost.querySelectorAll('[data-path], [data-uid]')) {
            inner.removeAttribute('data-path')
            inner.removeAttribute('data-uid')
        }
        ghost.classList.add('overseer-drag-ghost')
        if (drag.list.dataset.treeMove) {
            // Lifted out of the tree: it stands where the pointer holds it, without its lines.
            ghost.classList.remove('tree-row')
            for (const lines of ghost.querySelectorAll('.tree-lines, .tree-gutter')) lines.remove()
            drag.tree = this.treeDragFrom(drag)
            for (const row of drag.tree?.branch || []) row.element?.classList.add('is-dragged')
        }
        ghost.style.width = `${rect.width}px`
        ghost.style.margin = '0'
        // A canvas card carries its place on the area inline; the shell already stands at the
        // pointer, so the copy kept there would stand that place further from it.
        ghost.style.left = ''
        ghost.style.top = ''
        const shell = this.dragShellFor(drag.entry, rect)
        shell.classList.toggle('is-copy', !!drag.copy)
        document.body.classList.toggle('overseer-copying', !!drag.copy)
        shell.appendChild(ghost)
        document.body.appendChild(shell)
        drag.ghost = ghost
        drag.shell = shell
        const line = document.createElement('div')
        line.className = 'overseer-drop-line'
        line.hidden = true
        document.body.appendChild(line)
        drag.line = line
        drag.entry.classList.add('is-dragged')
        document.body.classList.add('overseer-dragging')
        try { window.getSelection()?.removeAllRanges() } catch (_) { /* nothing selected */ }
        for (const target of targets) target.classList.add('accepts-drop')
        if (drag.list.dataset.canvasDrag) this.liftPickedCards(drag)
        this.followEntryDrag()
    }

    /// What a lifted entry is carried in: an empty copy of what it is drawn in, so that the rules
    /// keyed on its parent - a table row's columns, a board's cards - still shape it under the
    /// pointer. Its columns are frozen at the widths they have now, since one row alone would size
    /// them differently, and it is stripped of everything that would make it a list to drop into.
    dragShellFor(entry, rect) {
        const parent = entry.parentElement
        const shell = parent.cloneNode(false)
        for (const name of ['id', 'data-path', 'data-uid', 'data-movable', 'data-copyable', 'data-board-drag', 'data-canvas-drag', 'data-sorted']) {
            shell.removeAttribute(name)
        }
        shell.classList.remove('accepts-drop', 'drop-here', 'is-dragged', 'filtered-out')
        shell.classList.add('overseer-drag-shell')
        shell.hidden = false
        const computed = getComputedStyle(parent)
        if (computed.display === 'grid' || computed.display === 'inline-grid' || parent.style.gridTemplateColumns) {
            const columns = computed.gridTemplateColumns
            shell.style.gridTemplateColumns = columns && columns !== 'none' ? columns : parent.style.gridTemplateColumns
        }
        for (const property of ['margin', 'padding', 'border', 'outline', 'box-shadow', 'background', 'height', 'min-height', 'max-height', 'max-width']) {
            shell.style.removeProperty(property)
        }
        shell.style.setProperty('margin', '0', 'important')
        shell.style.setProperty('padding', '0', 'important')
        shell.style.setProperty('border', 'none', 'important')
        shell.style.setProperty('outline', 'none', 'important')
        shell.style.setProperty('box-shadow', 'none', 'important')
        shell.style.setProperty('background', 'transparent', 'important')
        shell.style.setProperty('width', `${rect.width}px`, 'important')
        return shell
    }

    /// The entries of a list a drop can go before, in the order they are drawn.
    droppableEntries(list, dragged) {
        return Array.from(list.children).filter((el) => el !== dragged
            && el.dataset && el.dataset.uid && el.dataset.path
            && !el.hidden && !el.classList.contains('filtered-out'))
    }

    /// The entries drawn in a sorted list that its order ties with `entry`, the entry among them,
    /// in the order they are drawn. Ties are drawn in the order the file has them, so these are
    /// the entries it can be dragged among: the drag writes that order, and nothing else.
    entriesTiedWith(list, entry) {
        const key = this.sortKeyOf(this.nodeDrawnBy(entry))
        return this.droppableEntries(list, null).filter((el) => el === entry
            || this.compareSortKeys(this.sortKeyOf(this.nodeDrawnBy(el)), key) === 0)
    }

    /// Where in the file an entry dropped among its ties goes: before the tie it was dropped
    /// before, or - dropped after the last of them - before whatever the file has after that one,
    /// so it ends up after every tie.
    beforeAmongTies(drag) {
        const read = (el) => JSON.parse(el.dataset.path)
        if (drag.before) return read(drag.before)
        const ties = this.entriesTiedWith(drag.list, drag.entry).filter((el) => el !== drag.entry)
        const last = ties[ties.length - 1]
        const entries = this.nodeDrawnBy(drag.list)?.children || []
        const at = last ? entries.indexOf(this.nodeDrawnBy(last)) : -1
        if (at < 0) return null
        const drawn = new Map()
        for (const el of drag.list.children) {
            if (el !== drag.entry && el.dataset && el.dataset.uid && el.dataset.path) drawn.set(this.nodeDrawnBy(el), el)
        }
        for (const node of entries.slice(at + 1)) {
            const el = drawn.get(node)
            if (el) return read(el)
        }
        return null
    }

    /**
     * Where a tree's row stands as it is lifted: the rows of the tree, those of its branch, which
     * go with it, and the rest, which it can be dropped among - with its depth, its parent's row
     * and the sibling it stands before, to tell a drop where it already was.
     */
    treeDragFrom(drag) {
        const rows = drag.list.__treeRows || []
        const at = rows.findIndex((row) => row.element === drag.entry)
        if (at < 0) return null
        const depth = rows[at].depth
        let end = at + 1
        while (end < rows.length && rows[end].depth > depth) end += 1
        const next = rows[end] && rows[end].depth === depth ? rows[end] : null
        return {
            rows, depth, next,
            branch: rows.slice(at, end),
            rest: rows.slice(0, at).concat(rows.slice(end)),
            parent: rows[at].parent >= 0 ? rows[rows[at].parent] : null,
        }
    }

    /// How far each depth of a tree stands in, in pixels - its `indent=`, or the theme's.
    treeIndentOf(element) {
        let said = NaN
        try { said = parseFloat(getComputedStyle(element).getPropertyValue('--tree-indent')) } catch (_) { /* unlaid */ }
        return said > 0 ? said : 18
    }

    /**
     * A tree's row dragged over its tree: the gap between the rows drawn there that the pointer
     * is nearest is where it goes, and how far right it has been carried, a depth for each
     * `indent`, how deep - as in an outliner. In a gap, the depths open run from the row below's,
     * which it would otherwise cut from its parent, to one under the row above, unless that row
     * is folded. With `movable=true` only the depth and parent it has are open, so it stays among
     * its siblings.
     */
    followTreeDrag(drag) {
        const tree = drag.tree
        const line = drag.line
        const shown = tree.rest.filter((row) => row.element && !row.element.hidden
            && !row.element.classList.contains('tree-folded-away')
            && !row.element.classList.contains('filtered-out'))
        let gap = shown.length
        for (let i = 0; i < shown.length; i++) {
            const r = shown[i].element.getBoundingClientRect()
            if (drag.y < r.top + r.height / 2) { gap = i; break }
        }
        const above = gap > 0 ? shown[gap - 1] : null
        const below = gap < shown.length ? shown[gap] : null
        const most = above ? above.depth + (above.folded && above.kids > 0 ? 0 : 1) : 0
        const least = Math.min(below ? below.depth : 0, most)
        const indent = this.treeIndentOf(drag.list)
        const depth = drag.list.dataset.treeMove === 'anywhere'
            ? Math.max(least, Math.min(most, tree.depth + Math.round((drag.x - drag.startX) / indent)))
            : tree.depth
        // Read in all the rows but the branch, folded and filtered ones too: the parent is the
        // nearest row before the gap standing less deep, and the siblings either side are the
        // nearest at the same depth before anything less deep.
        const at = below ? tree.rest.indexOf(below) : tree.rest.length
        let parent = null
        let prev = null
        for (let i = at - 1; i >= 0; i--) {
            const row = tree.rest[i]
            if (row.depth < depth) { parent = row; break }
            if (row.depth === depth && !prev) prev = row
        }
        let next = null
        for (let i = at; i < tree.rest.length; i++) {
            const row = tree.rest[i]
            if (row.depth < depth) break
            if (row.depth === depth) { next = row; break }
        }
        // A tree kept sorted draws siblings in its order, and the file's only among ties: a row
        // goes only where that order puts it among its new siblings.
        const key = drag.list.dataset.sorted === '1' ? this.sortKeyOf(tree.branch[0].entry) : undefined
        const outOfOrder = drag.list.dataset.sorted === '1'
            && ((prev && this.compareSortKeys(this.sortKeyOf(prev.entry), key) > 0)
                || (next && this.compareSortKeys(this.sortKeyOf(next.entry), key) < 0))
        if (depth < least || depth > most || (parent ? parent.depth !== depth - 1 : depth !== 0)
            || (drag.list.dataset.treeMove !== 'anywhere' && parent !== tree.parent) || outOfOrder) {
            line.hidden = true
            return
        }
        drag.treeDrop = { depth, parent, prev, next }
        const table = drag.list.classList.contains('view-table')
        // A tree cell on the row's edge stands in with a row that stands in whole.
        const inWithRow = table && drag.list.classList.contains('tree-stands') && drag.list.dataset.treeAt === '1'
        const startOf = (row) => {
            const cell = table ? row.element.querySelector('.tree-cell') : null
            const r = (cell || row.element).getBoundingClientRect()
            return cell ? r.left - (inWithRow ? row.depth * indent : 0) : r.left - (row.depth + 1) * indent
        }
        const ref = below || above
        const list = drag.list.getBoundingClientRect()
        const left = ref ? startOf(ref) + (depth + 1) * indent : list.left
        const top = below
            ? below.element.getBoundingClientRect().top - 2
            : above ? above.element.getBoundingClientRect().bottom - 1 : list.top
        line.hidden = false
        line.style.left = `${left}px`
        line.style.top = `${top}px`
        line.style.width = `${Math.max(24, list.right - left - 4)}px`
        line.style.height = '3px'
    }

    /**
     * A tree's row let go in a gap of its tree: its entry moves there, its branch with it.
     *
     * In a tree that holds its children nested, that is a move into the list of the parent's row
     * - or the tree's own, at the top - before the sibling that follows. In one by a parent field
     * it is a move within the list that writes the parent too, as one change with the field's
     * `on change` run in it: before the sibling that follows, or, after the last of them, before
     * whatever the file has after the sibling before it - or after the parent, for an only child -
     * since siblings are drawn in the file's order. Its children stay where they are in the file:
     * they name it, wherever it is.
     */
    dropInTree(drag) {
        const { tree, treeDrop: to } = drag
        if (to.parent === tree.parent && to.next === tree.next) return
        const listNode = this.nodeDrawnBy(drag.list)
        const name = this.treeOf(listNode)
        if (!listNode || !name) return
        const read = (el) => JSON.parse(el.dataset.path)
        const pathOf = (row) => (row.element && row.element.dataset.path ? read(row.element) : row.path)
        const entryPath = read(drag.entry)
        const listPath = read(drag.list)
        const failed = (err) => console.warn('The move failed:', err)
        if (this.isNestedTree(listNode)) {
            let into = listPath
            if (to.parent) {
                const kids = this.entryField(to.parent.entry, name, name)
                into = kids ? this.fieldPathIn(to.parent.entry, pathOf(to.parent), kids) : null
                if (!into) return
            }
            this.moveEntry(drag.entry, entryPath, into, to.next ? pathOf(to.next) : null).catch(failed)
            return
        }
        let before = to.next ? pathOf(to.next) : null
        const after = to.next ? null : (to.prev || to.parent)
        if (after) {
            const entries = listNode.children || []
            const byEntry = new Map(tree.rows.map((row) => [row.entry, row]))
            const from = entries.indexOf(after.entry)
            for (const entry of from < 0 ? [] : entries.slice(from + 1)) {
                const row = byEntry.get(entry)
                if (row && row !== tree.branch[0]) { before = pathOf(row); break }
            }
        }
        const keyField = this.getParameterValue(listNode, 'key')
        const keyOf = (entry) => {
            const field = keyField ? this.entryField(entry, keyField) : null
            const held = field ? this.getNodeValue(field) : null
            return held === null || held === undefined ? '' : String(held).trim()
        }
        const entryNode = tree.branch[0].entry || this.nodeDrawnBy(drag.entry)
        const field = this.entryField(entryNode, name)
        const fieldPath = field ? this.fieldPathIn(entryNode, entryPath, field) : null
        // Named from the entry: where it lands, and so what it is called, is the move's to say.
        const named = fieldPath && fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
            ? fieldPath.slice(entryPath.length)
            : [name]
        const parent = to.parent ? keyOf(to.parent.entry) : ''
        this.moveEntry(drag.entry, entryPath, listPath, before, { node_path: named, value: { String: parent } })
            .catch(failed)
    }

    /// Move the lifted entry with the pointer, and say where it would land.
    followEntryDrag() {
        const drag = this._entryDrag
        if (!drag || !drag.started) return
        drag.shell.style.left = `${drag.x - drag.offsetX}px`
        drag.shell.style.top = `${drag.y - drag.offsetY}px`
        const under = typeof document.elementFromPoint === 'function'
            ? document.elementFromPoint(drag.x, drag.y)
            : null
        const wanted = '.board-column.accepts-drop, .canvas-scroll.accepts-drop, .overseer-list.accepts-drop'
        let target = under && under.closest ? under.closest(wanted) : null
        // A tree's row is carried left to stand less deep, which takes the pointer past the
        // tree's edge when the rows start there, as a table's do: level with the tree, it is
        // still over it.
        if (drag.tree && target !== drag.list) {
            const r = drag.list.getBoundingClientRect()
            if (drag.y >= r.top && drag.y <= r.bottom) target = drag.list
        }
        for (const shown of this.scopedAll('.drop-here')) {
            if (shown !== target) shown.classList.remove('drop-here')
        }
        drag.target = target
        drag.before = null
        drag.treeDrop = null
        const line = drag.line
        if (!target) { line.hidden = true; return }
        target.classList.add('drop-here')
        if (target === drag.list && drag.tree) { this.followTreeDrag(drag); return }
        if (target.classList.contains('canvas-scroll')) { this.followCanvasDrag(drag); return }
        let list = target
        let across
        if (target.classList.contains('board-column')) {
            // A lane has a place to drop into only on a board that keeps an order of its own: on
            // any other, the entry stands in its lane where the list has it.
            const board = target.closest('.overseer-list')
            if (board.dataset.movable !== '1' || board.dataset.sorted === '1') { line.hidden = true; return }
            list = target.querySelector(':scope > .board-column-body')
            across = board.dataset.boardLanes === 'rows'
        } else {
            // A list kept sorted orders what comes from elsewhere itself, and what is moved
            // within it only among the entries its order ties with it.
            if (list.dataset.sorted === '1' && list !== drag.list) { line.hidden = true; return }
            across = list.classList.contains('layout-horizontal') || list.classList.contains('layout-flow')
        }
        const entries = list.dataset.sorted === '1' && list === drag.list
            ? this.entriesTiedWith(list, drag.entry).filter((el) => el !== drag.entry)
            : this.droppableEntries(list, drag.entry)
        for (const el of entries) {
            const r = el.getBoundingClientRect()
            const goesBefore = across
                ? (drag.y < r.top || (drag.y <= r.bottom && drag.x < r.left + r.width / 2))
                : drag.y < r.top + r.height / 2
            if (goesBefore) { drag.before = el; break }
        }
        const place = (left, top, width, height) => {
            line.hidden = false
            line.style.left = `${left}px`
            line.style.top = `${top}px`
            line.style.width = `${width}px`
            line.style.height = `${height}px`
        }
        const last = entries[entries.length - 1]
        if (drag.before) {
            const r = drag.before.getBoundingClientRect()
            if (across) place(r.left - 2, r.top, 3, r.height)
            else place(r.left, r.top - 2, r.width, 3)
        } else if (last) {
            const r = last.getBoundingClientRect()
            if (across) place(r.right - 1, r.top, 3, r.height)
            else place(r.left, r.bottom - 1, r.width, 3)
        } else {
            const r = list.getBoundingClientRect()
            place(r.left, r.top, r.width, 3)
        }
    }

    /// Let go: put everything back, and write the move when it was dropped somewhere new.
    endEntryDrag(dropped) {
        const drag = this._entryDrag
        if (!drag) return
        this._entryDrag = null
        clearTimeout(drag.timer)
        drag.off()
        if (!drag.started) return
        drag.shell?.remove()
        drag.line?.remove()
        drag.entry.classList.remove('is-dragged')
        for (const row of drag.tree?.branch || []) row.element?.classList.remove('is-dragged')
        document.body.classList.remove('overseer-dragging', 'overseer-copying')
        for (const list of this.scopedAll('.accepts-drop, .drop-here')) {
            list.classList.remove('accepts-drop', 'drop-here')
        }
        this._dragJustEnded = true
        setTimeout(() => { this._dragJustEnded = false }, 0)
        if (!dropped || !drag.target || !drag.target.classList.contains('canvas-scroll')) this.putBackPickedCards(drag)
        if (!dropped || !drag.target) return
        if (drag.tree) {
            if (drag.target === drag.list && drag.treeDrop) this.dropInTree(drag)
            return
        }
        if (drag.target.classList.contains('board-column')) {
            this.dropInLane(drag)
            return
        }
        if (drag.target.classList.contains('canvas-scroll')) {
            this.dropOnCanvas(drag)
            return
        }
        const sorted = drag.target.dataset.sorted === '1'
        const read = (el) => JSON.parse(el.dataset.path)
        if (drag.copy) {
            // A list kept sorted puts the copy where its order says.
            const before = drag.before && !sorted ? read(drag.before) : null
            this.copyEntry(drag.entry, read(drag.entry), read(drag.target), before)
                .catch((err) => console.warn('The copy failed:', err))
            return
        }
        if (drag.target === drag.list) {
            // Dropped where it was drawn already: nothing to write.
            const entries = sorted
                ? this.entriesTiedWith(drag.list, drag.entry)
                : this.droppableEntries(drag.list, null)
            const next = entries[entries.indexOf(drag.entry) + 1] || null
            if (drag.before === next) return
        }
        let before = drag.before && !sorted ? read(drag.before) : null
        if (sorted && drag.target === drag.list) before = this.beforeAmongTies(drag)
        this.moveEntry(drag.entry, read(drag.entry), read(drag.target), before)
            .catch((err) => console.warn('The move failed:', err))
    }

    /**
     * An entry let go over a lane of a board: it takes the lane's value.
     *
     * On a board that does not say `movable=true` that is all - the value written as its picker
     * would write it, the entry staying where it is in the list. On one that does, the entry is
     * also moved: into the board from another list, or to its place among the lane's entries,
     * and the move and the value are one change, with the field's `on change` run in it.
     */
    dropInLane(drag) {
        const lane = drag.target
        const board = lane.closest('.overseer-list')
        const value = lane.dataset.value
        const entryNode = this.nodeDrawnBy(drag.entry)
        const field = entryNode ? this.entryField(entryNode, board.dataset.board) : null
        if (!field) return
        const held = String(this.getNodeValue(field) ?? '').trim()
        const read = (el) => JSON.parse(el.dataset.path)
        const entryPath = read(drag.entry)
        const fieldPath = this.fieldPathIn(entryNode, entryPath, field)
        if (!fieldPath) return
        if (board.dataset.movable !== '1' && !drag.copy) {
            this.writeEnumValue(field, fieldPath, held, value)
                .catch((err) => console.warn('The write failed:', err))
            return
        }
        const body = lane.querySelector(':scope > .board-column-body')
        if (board === drag.list && value === held && !drag.copy) {
            // Dropped where it was drawn already: nothing to write.
            const entries = this.droppableEntries(body, null)
            const next = entries[entries.indexOf(drag.entry) + 1] || null
            if (drag.before === next) return
        }
        let before = null
        if (board.dataset.sorted !== '1') {
            before = drag.before ? read(drag.before) : this.entryAfterLane(board, body, drag.entry)
        }
        // Named from the entry: where it lands, and so what it is called, is the move's to say.
        const named = fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
            ? fieldPath.slice(entryPath.length)
            : [field.name]
        const setting = { node_path: named, value: { String: value } }
        if (drag.copy) {
            this.copyEntry(drag.entry, entryPath, read(board), before, setting)
                .catch((err) => console.warn('The copy failed:', err))
            return
        }
        this.moveEntry(drag.entry, entryPath, read(board), before, setting)
            .catch((err) => console.warn('The move failed:', err))
    }

    /// Where an entry dropped after the last one of a lane goes in its list: before whichever
    /// entry the list has next, in any lane - or last, when nothing follows.
    entryAfterLane(board, body, dragged) {
        const inLane = Array.from(body.children).filter((el) => el !== dragged && el.dataset && el.dataset.uid)
        const last = inLane[inLane.length - 1]
        if (!last) return null
        const doc = this.app && this.app.currentDocument
        let node = null
        try { node = this.findNodeByPath(doc, JSON.parse(board.dataset.path || '[]')) } catch (_) { node = null }
        if (!node) return null
        const order = this.inDisplayOrder(node)
        const at = order.findIndex((entry) => entry && entry.__uid === last.dataset.uid)
        for (const entry of at < 0 ? [] : order.slice(at + 1)) {
            const el = entry && entry.__uid
                ? Array.from(board.querySelectorAll('.board-column-body > [data-uid]'))
                    .find((e) => e.dataset.uid === entry.__uid)
                : null
            if (el && el !== dragged && el.dataset.path) return JSON.parse(el.dataset.path)
        }
        return null
    }

    /**
     * Ask for an entry to be moved, and show what the file then says.
     *
     * Nothing is moved on the page first: the backend decides, and the answer is the document as
     * it is after the move - the same answer a press gets, taken on the same way. `setting` is a
     * field of the entry, named from it, to write where it lands - see `dropInLane`.
     */
    async moveEntry(element, entryPath, toListPath, beforePath, setting) {
        return this.writeByInstruction(element, 'move_overseer_entry', {
            entry_path: entryPath,
            entryPath,
            to_list_path: toListPath,
            toListPath,
            before: beforePath,
            ...(setting ? { setting } : {}),
        })
    }

    /// Ask for a copy of an entry to be put in a list, as `moveEntry` asks for a move.
    async copyEntry(element, entryPath, toListPath, beforePath, setting) {
        return this.writeByInstruction(element, 'copy_overseer_entry', {
            entry_path: entryPath,
            entryPath,
            to_list_path: toListPath,
            toListPath,
            before: beforePath,
            ...(setting ? { setting } : {}),
        })
    }

    /**
     * Send an instruction that changes the document's shape or several of its values, and show
     * what the file then says - a move, or a card placed on a canvas.
     */
    async writeByInstruction(element, instruction, args) {
        const app = this.app
        if (!app || !app.currentFile) return
        let update = null
        app._writingByInstruction = (app._writingByInstruction || 0) + 1
        try {
            update = await this.ask(instruction, {
                path: app.currentFile,
                ...app.showing?.(),
                ...args,
            })
        } catch (e) {
            const said = refusalIn(e)
            if (said !== null) this.sayRefused(element, said)
            else console.warn(`[Overseer] ${instruction} was refused`, e)
            return
        } finally {
            app._writingByInstruction -= 1
        }
        if (!update) return
        app.alreadyWritten && app.alreadyWritten(update)
        if (Array.isArray(update.changes)) {
            app.tookTheText(update)
            const touched = app.applyDocumentChanges(app.currentDocument, update.changes)
            try {
                this.repaintNodes(touched, app.currentDocument)
            } catch (e) {
                console.error('Render error (move repaint):', e)
                this.renderDocument(app.currentDocument)
            }
        } else if (Array.isArray(update.nodes)) {
            app._currentText = typeof update.text === 'string' ? update.text : null
            app._textVersion = null
            if (typeof app._applyResolvedDocumentWithFormulaPreservation === 'function') {
                app._applyResolvedDocumentWithFormulaPreservation(update.nodes)
            } else {
                app.currentDocument = update.nodes
            }
            this.renderDocument(app.currentDocument)
        }
    }

    /// Whether a node has an `on <event>` block - the backend's own test for having something to run.
    declaresEvent(node, eventName) {
        const kids = node && Array.isArray(node.children) ? node.children : []
        return kids.some(c => c && (c.node_type || c.type) === 'on' && c.name === eventName)
    }

    /**
     * Which of the things under a tap it belongs to.
     *
     * Walked outwards from what was touched to the pressable entry, and the first thing on the
     * way that answers for itself keeps it. A control that can be changed does: a double tap on
     * an amount has to edit it, and the first tap of the two must not have bought the thing on
     * the way. Anything that cannot be changed from here lets it through - a worked-out name, a
     * checkbox that only shows something, a date, a group or a list with no action of its own -
     * so the whole of an entry is its button except the parts that are something else's. An
     * entry inside another pressable entry is the first thing reached, so the innermost wins.
     * For a double tap, `gesture` is `dblclick`, and a node inside that answers double taps is
     * such an entry too.
     */
    whatTakesTheTap(target, pressable, gesture = 'click') {
        let el = target
        while (el && el !== pressable) {
            if (el.classList && el.classList.contains('overseer-pressable')) return el
            if (gesture === 'dblclick' && el.dataset && el.dataset.doubleTaps === '1') return el
            if (this.answersForItself(el)) return el
            el = el.parentElement
        }
        return pressable
    }

    answersForItself(el) {
        if (!el || !el.tagName) return false
        const tag = el.tagName
        // What the page puts there itself: an editor open on a field, a link in some markdown.
        if (tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable) return true
        if (tag === 'A') return el.hasAttribute('href')
        if (tag === 'INPUT') {
            // A task's box or a selector's option in a text keeps its press when it can be clicked.
            if (el.classList && (el.classList.contains('ov-task') || el.classList.contains('ov-choice'))) return !el.disabled
            // A field's checkbox is decided by its field, which knows whether it can change.
            if (el.type === 'checkbox' && el.parentElement && el.parentElement.closest('.overseer-field')) return false
            return !el.disabled
        }
        if (tag === 'BUTTON') {
            if (el.disabled) return false
            // A vote's option in a text is drawn by no node of its own.
            if (el.classList.contains('ov-vote')) return true
            // A document's button with nothing to do is as inert as a label.
            const declared = this.nodeDrawnBy(el)
            return declared ? (this.declaresEvent(declared, 'click') || this.declaresEvent(declared, 'hold')) : true
        }
        if (el.classList.contains('overseer-field')) {
            const declared = this.nodeDrawnBy(el)
            return declared ? this.canBeChangedHere(declared, el) : false
        }
        return false
    }

    /// The document node an element was drawn for, when it was drawn for one.
    nodeDrawnBy(el) {
        try {
            const uid = el.dataset && el.dataset.uid
            if (uid && this._uidToNode && this._uidToNode.has(uid)) return this._uidToNode.get(uid)
            if (el.dataset && el.dataset.path) {
                return this.findNodeByPath(this.app.currentDocument, JSON.parse(el.dataset.path))
            }
        } catch (_) { /* not one of ours */ }
        return null
    }

    /**
     * Whether a field can be changed where it is drawn.
     *
     * A date or a timestamp has no editor at all. A worked-out value has one, but it opens on the
     * formula, which is not something anyone means to edit from a list row - so inside something
     * pressable it counts as fixed, and passes its taps on rather than keeping them.
     */
    canBeChangedHere(node, el) {
        const type = (node.node_type || node.type || '').toLowerCase()
        if (!['string', 'textbox', 'text', 'int', 'float', 'bool', 'checkbox', 'tags', 'enum'].includes(type)) return false
        // A textbox's worked-out value is only where it starts; what is typed goes over it.
        if (type !== 'textbox' && this.parameterHasFormula(node, 'value')) return false
        return this.getEffectiveMutableMode(node, el) !== 'false'
    }

    /// A field that passes its taps to the entry it sits in cannot also answer a double tap.
    passesItsTapsOn(el, node) {
        return !!(el && el.closest && el.closest('.overseer-pressable, [data-double-taps="1"]')) && !this.canBeChangedHere(node, el)
    }

    // Render simple controls for event handler blocks (e.g., an on click button)
    renderEventControls(node, container) {
        try {
            if (!node || !Array.isArray(node.children)) return
            const handlers = node.children.filter(ch => (ch?.node_type || ch?.type || '').toLowerCase() === 'on' && this.isEventHandlerName(ch.name))
            for (const h of handlers) {
                const ev = String(h.name).toLowerCase()
                // Look for a button under the handler to derive label/icon
                let label = 'Action'
                let icon = null
                try {
                    const btn = (h.children || []).find(c => (c.node_type || c.type || '').toLowerCase() === 'button')
                    if (btn) {
                        const maybe = this.getParameterValue(btn, 'label')
                        if (maybe) label = String(maybe)
                        const ic = this.getParameterValue(btn, 'icon')
                        if (ic) icon = String(ic)
                    }
                } catch(_) {}

                const btnEl = document.createElement('button')
                btnEl.className = 'overseer-button'
                if (icon) {
                    btnEl.classList.add('icon-button')
                    btnEl.appendChild(this.createIconElement(icon))
                } else {
                    const labelSpan = document.createElement('span')
                    labelSpan.className = 'overseer-button-label'
                    this.setTextWithIcons(labelSpan, label)
                    btnEl.appendChild(labelSpan)
                }
                btnEl.addEventListener('click', async () => {
                    try { await this.emitEvent(node, container, ev) } catch(_) {}
                })
                container.appendChild(btnEl)
            }
        } catch(_) { /* ignore */ }
    }

    /** A field the entries of a list hold, from the first entry that has it. */
    fieldIn(list, name) {
        for (const entry of (list && list.children) || []) {
            const field = this.entryField(entry, name)
            if (field) return field
        }
        return null
    }

    /**
     * The field of an entry with this name, searched all the way down but never into a handler
     * or a button. An `on change` that copies the entry elsewhere holds lines named after its
     * fields - `- labels = $(../labels)` - and a field placed before `labels` would otherwise
     * answer with that formula instead of the field.
     *
     * `within`, when given, names a list not to look into: the list an entry of a tree holds its
     * children in, whose fields are theirs and not the entry's.
     */
    entryField(entry, name, within = null) {
        const seek = (node) => {
            for (const child of (node && node.children) || []) {
                if (!child) continue
                const type = String(child.node_type || child.type || '').toLowerCase()
                if (type === 'on' || type === 'button') continue
                if (child.name === name) return child
                if (within && child.name === within && type === 'list') continue
                const found = seek(child)
                if (found) return found
            }
            return null
        }
        return seek(entry)
    }

    /** What a field holds, or what every field under a list or a group holds - handlers and buttons left out, as `entryField` leaves them. */
    valuesWithin(node) {
        const value = this.getParameterValue(node, 'value')
        if (value !== null && value !== undefined) return [String(value)]
        const found = []
        for (const child of node.children || []) {
            if (!child) continue
            const type = String(child.node_type || child.type || '').toLowerCase()
            if (type === 'on' || type === 'button') continue
            found.push(...this.valuesWithin(child))
        }
        return found
    }

    /**
     * Hide the entries of every narrowed list that the boxes narrowing it do not let through.
     *
     * Called after any render as well as on every keystroke, because a repaint replaces the
     * entries with fresh elements that know nothing about the boxes. Reading the fields from
     * the document rather than from the page: what is on screen is abbreviated, formatted and
     * sometimes hidden, and none of that is what you meant to search.
     */
    applyFilters() {
        const narrowings = this._narrowings ? [...this._narrowings.values()] : []
        if (narrowings.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!doc) return

        // The boxes that narrow each list. An entry shows when all of them let it through.
        const narrowed = new Map()
        for (const narrowing of narrowings) {
            if (narrowing.target.length === 0) continue
            const key = narrowing.target.join('/')
            if (!narrowed.has(key)) narrowed.set(key, { target: narrowing.target, boxes: [] })
            narrowed.get(key).boxes.push(narrowing)
        }

        // Every element that carries a path, gathered once. Asking the document for each entry
        // in turn instead - `querySelectorAll` per row - cost 338ms for one keystroke over 120
        // rows, which is what the document-side filter would have cost and the reason this one
        // is here at all. Several elements can share a path, because a transparent layout div
        // contributes no segment of its own.
        const byPath = new Map()
        for (const element of this.scopedAll('[data-path]')) {
            const held = byPath.get(element.dataset.path)
            if (held) held.push(element)
            else byPath.set(element.dataset.path, [element])
        }

        for (const { target, boxes } of narrowed.values()) {
            const list = this.findNodeByPath(doc, target)
            if (!list || !Array.isArray(list.children)) continue
            // Only the boxes holding something: an empty one lets everything through.
            const asking = boxes.filter((box) => String(box.text || '').trim() !== '')
            // Every field but a tags field holds one value, so an entry can only hold one of the
            // values picked: two handles picked ask for either, not for an entry that is both.
            const kinds = asking.map((box) => {
                const field = box.picks ? this.fieldIn(list, box.by[0]) : null
                return !!field && String(field.node_type || field.type || '').toLowerCase() !== 'tags'
            })
            const matchOf = (entry, within = null) =>
                asking.every((box, i) => this.entryMatchesNarrowing(entry, box, kinds[i], within))

            // A tree is filtered at every depth, and a match keeps its ancestors in sight - dimmed
            // where they do not match themselves - while the rest of the tree goes.
            const tree = this.treeOf(list)
            if (tree) {
                const rows = this.treeRows(list, target)
                const matches = rows.map((row) => matchOf(row.entry, tree))
                // A box that says `branch` brings everything under a match along with it. Rows
                // come parents first, so one pass down reaches every depth.
                const branching = asking.filter((box) => box.branch)
                if (branching.length > 0) {
                    const others = asking.map((box, i) => [box, i]).filter(([box]) => !box.branch)
                    const ownMatch = (entry) =>
                        others.every(([box, i]) => this.entryMatchesNarrowing(entry, box, kinds[i], tree))
                    const inBranch = rows.map(() => false)
                    rows.forEach((row, i) => {
                        const below = row.parent >= 0 && inBranch[row.parent]
                        inBranch[i] = below || branching.every((box) =>
                            this.entryMatchesNarrowing(row.entry, box, kinds[asking.indexOf(box)], tree))
                    })
                    rows.forEach((row, i) => { matches[i] = inBranch[i] && ownMatch(row.entry) })
                }
                const leadsToOne = rows.map(() => false)
                for (let i = rows.length - 1; i >= 0; i--) {
                    const parent = rows[i].parent
                    if (parent >= 0 && (matches[i] || leadsToOne[i])) leadsToOne[parent] = true
                }
                rows.forEach((row, i) => {
                    for (const element of byPath.get(JSON.stringify(row.path)) || []) {
                        element.classList.toggle('filtered-out', !matches[i] && !leadsToOne[i])
                        element.classList.toggle('tree-ancestor', !matches[i] && leadsToOne[i])
                    }
                })
            }

            for (const entry of tree ? [] : list.children) {
                const matches = matchOf(entry)
                const path = JSON.stringify([...target, entry.name])
                for (const element of byPath.get(path) || []) {
                    element.classList.toggle('filtered-out', !matches)
                }
            }
        }
        // A board's columns say how many they show, and the boxes have just changed that.
        for (const board of this.scopedAll('.overseer-board')) this.countBoardColumns(board)
        // A tree's lines run on only to what shows.
        for (const tree of this.scopedAll('.overseer-list.view-tree')) this.drawTreeLines(tree)
        // And a canvas's to the cards that show.
        for (const canvas of this.scopedAll('.overseer-list.view-canvas[data-canvas-lines]')) {
            this.drawCanvasLines(canvas, this.canvasNodeOf(canvas))
        }
    }

    /**
     * Whether one entry gets past a box that narrows its list: the text found in any of the
     * fields `by` names, or for a box that picks, every picked value held by them - or any, when
     * the field is an enum, which holds only one.
     */
    entryMatchesNarrowing(entry, box, anyOf, within = null) {
        if (box.picks) {
            const picked = String(box.text || '').split(',').map(s => s.trim()).filter(Boolean)
            const held = new Set()
            for (const name of box.by) {
                const field = this.entryField(entry, name, within)
                const value = field ? this.getParameterValue(field, 'value') : null
                for (const one of String(value ?? '').split(',')) held.add(one.trim())
            }
            return anyOf ? picked.some((value) => held.has(value)) : picked.every((value) => held.has(value))
        }
        const wanted = String(box.text || '').trim().toLowerCase()
        const haystack = box.by.map((name) => {
            const child = this.entryField(entry, name, within)
            return child ? textWithoutIcons(this.valuesWithin(child).join(' ')) : ''
        }).join(' ').toLowerCase()
        return haystack.includes(wanted)
    }

    /**
     * A set of tags, drawn as what it is rather than as the line it is stored on.
     *
     * The value is a comma-separated set - already a real collection to the evaluator, which
     * can `filter` and `count` it - but it was rendered as a plain string, so a field holding
     * six labels read as forty characters of prose. Here each one gets a chip.
     *
     * `vocabulary` names a keyed list of the tags that exist: its entries supply the label to
     * show and the colour to show it in, so the palette is document data rather than something
     * the renderer decides. Without one the chips take a default colour, which is what an
     * existing document with a bare `tags` field gets.
     *
     * Editing goes through the same path as every other field: the set is written back as the
     * line it came from and `reevaluateDocumentSelective` works out the rest. There is nothing
     * here the server needs to know about.
     */
    /// `own`, when given, is where the value lives instead of the document: `read()` answers the
    /// set as its text and `write(text)` keeps a new one. A textbox with a vocabulary passes the
    /// page's own store, so it picks tags exactly as a tags field does while what is picked stays
    /// in the page - see `createTextboxElement`.
    createTagsElement(node, own = null) {
        const container = document.createElement('div')
        container.className = own ? 'overseer-field textbox-field tags-field' : 'overseer-field tags-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const chips = document.createElement('span')
        chips.className = `tag-chips chip-${this.chipShape(node)}`
        container.appendChild(chips)

        const held = () => String((own ? own.read() : this.getNodeValue(node)) || '')
            .split(',').map(s => s.trim()).filter(Boolean)

        const write = (tags) => {
            if (own) {
                own.write(tags.join(', '))
                return
            }
            // Read before writing: the backend is told what this changed *from* and *to*, and
            // the first of those is gone the moment the node is updated.
            const before = String(this.getNodeValue(node) || '')
            const after = tags.join(', ')
            this.updateNodeValue(node, after)
            try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
            try {
                // The value has to travel, not just the path. What gets written to the file is
                // the text the backend produced, and it can only put this edit into that text
                // if it is told what the edit was - without it the tag shows on screen, the
                // save writes text resolved from content that never had it, and the tag is gone
                // on the next load.
                const path = this.buildNodePath(container).join('/')
                this.app.reevaluateDocumentSelective(
                    [path], [{ path, oldValue: before, newValue: after }]
                )
            } catch (_) {
                try { this.app.reevaluateDocumentSelective([]) } catch (_) {}
            }
        }

        // A box that narrows a list is a view, picked from wherever the document may not be changed.
        const editable = () => (own && own.view) || this.getEffectiveMutableMode(node, container) !== 'false'

        // A box can say how many keys it holds: `limit=1` picks one, the food a record names.
        const stated = own ? Number(this.getParameterValue(node, 'limit')) : NaN
        const limit = Number.isInteger(stated) && stated > 0 ? stated : Infinity
        // And which fields of the vocabulary's entries its picker finds in - unless it narrows a
        // list, where `by` names that list's fields instead.
        const searchBy = own && !own.view
            ? String(this.getParameterValue(node, 'by') || '').split(',').map(s => s.trim()).filter(Boolean)
            : []

        const paint = () => {
            chips.textContent = ''
            const vocabulary = this.tagVocabulary(node)
            const placeholder = own ? this.getParameterValue(node, 'placeholder') : null
            if (placeholder && held().length === 0) {
                const hint = document.createElement('span')
                hint.className = 'tag-placeholder'
                hint.textContent = String(placeholder)
                chips.appendChild(hint)
            }
            // Not yet held, and offered - nor the entry this field is part of: a task does not
            // wait on itself.
            const spare = () => {
                const itself = this.entryHolding(container, vocabulary)
                return [...vocabulary.keys()]
                    .filter(tag => !held().includes(tag) && vocabulary.get(tag).offered !== false && !itself(tag))
            }
            for (const tag of held()) {
                const removing = editable()
                    ? () => { write(held().filter(t => t !== tag)); paint() }
                    : null
                const chip = this.fieldChip(node, tag, vocabulary.get(tag), removing)
                if (limit === 1 && editable() && spare().length > 0) {
                    // A box holding one key is changed the way an enum is: its chip is pressed,
                    // and the one picked takes its place.
                    chip.classList.add('enum-choice')
                    chip.addEventListener('click', (event) => {
                        event.stopPropagation()
                        this.offerTags(chip, spare(), vocabulary, (picked) => { write([picked]); paint() }, searchBy)
                    })
                } else {
                    this.letChipReveal(chip, vocabulary.get(tag))
                }
                chips.appendChild(chip)
            }
            if (!editable() || held().length >= limit) return
            // Offered rather than always shown: a hundred tasks each with a picker open is
            // unreadable, and the tags themselves are what you came to look at.
            const add = document.createElement('button')
            add.className = 'tag-add'
            add.textContent = '+'
            add.title = 'add a tag'
            add.addEventListener('click', (event) => {
                event.stopPropagation()
                this.offerTags(add, spare(), vocabulary, (tag) => { write([...held(), tag]); paint() }, searchBy)
            })
            chips.appendChild(add)
        }
        paint()

        // The same baseline a string, a number, a date and a timestamp all get, and the one
        // value field that was not asking for it. Without it the chips sat flush against the
        // edge of whatever held them while every value beside them was inset - plain as soon as
        // a tags field was the leftmost thing in a row.
        //
        // Not the `margin`/`padding` fault recorded separately: that one is a stated padding
        // failing to reach a wrapped value. This was a missing call.
        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * One value out of a list of them: a task's stage, say.
     *
     * A tags field holding exactly one tag, in all but name - the same vocabulary list, the same
     * chip in the same colour - and drawn by the same means, so a stage and a tag look like the
     * family they are. What differs is the choosing: pressing the chip offers every other value,
     * in the order the list gives them, and the one picked replaces it. Held as the plain text of
     * the value, so a formula compares it with `==` like any string.
     *
     * A field can say what happens when it changes, as any field can, with `on change`. With a
     * file to write to, the value travels with the handler and the two are written as one change.
     * Without one, the value is worked in first and the handler asked for after, against the entry
     * it was picked on: the write can move the entry - a list kept in order of stage puts it
     * somewhere else - so the entry is found again by its key.
     */
    createEnumElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field tags-field enum-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const chips = document.createElement('span')
        chips.className = `tag-chips chip-${this.chipShape(node)}`
        container.appendChild(chips)

        const held = () => String(this.getNodeValue(node) ?? '').trim()
        const editable = () => this.getEffectiveMutableMode(node, container) !== 'false'
        // `view="select"` draws the value as a drop-down's box rather than a chip: the same
        // value, picker and write, only drawn as a form's control.
        // `view="segments"` draws every value as a button of one row, the held one pressed.
        const view = String(this.getParameterValue(node, 'view') || '').toLowerCase()
        const asSelect = view === 'select'
        const asSegments = view === 'segments'
        if (asSelect) container.classList.add('enum-select-field')
        if (asSegments) container.classList.add('enum-segments-field')

        const choose = async (after) => {
            const before = held()
            if (after === before) return
            const writing = this.writeEnumValue(node, this.buildNodePath(container), before, after)
            paint()
            await writing
        }

        const paint = () => {
            chips.textContent = ''
            const vocabulary = this.tagVocabulary(node)
            const value = held()
            if (asSegments) {
                chips.appendChild(this.enumSegments(node, container, vocabulary, value, editable(), choose))
                return
            }
            let chip
            const shown = this.shownText(node)
            if (shown !== null) {
                // Its text in place of the chip, pressed as the chip would be.
                chip = document.createElement('span')
                chip.className = 'tag-chip enum-shown'
                this.setTextWithIcons(chip, shown, node)
            } else if (value) {
                // A box says the name in full, whatever `chip="icon"` asks of a chip.
                chip = asSelect
                    ? this.tagChip(value, vocabulary.get(value), null)
                    : this.fieldChip(node, value, vocabulary.get(value), null)
                if (!vocabulary.has(value)) chip.title = 'not one of the values this field lists'
            } else {
                // A placeholder stated empty is a place to press with nothing in it: a column
                // most of whose rows hold nothing - an item with no parent - is not a column of
                // dashes.
                const said = this.getParameterValue(node, 'placeholder')
                chip = document.createElement('span')
                chip.className = 'tag-chip tag-placeholder'
                this.setTextWithIcons(chip, said === null || said === undefined ? '—' : String(said))
            }
            if (asSelect) chip = this.selectBox(chip)
            chips.appendChild(chip)
            // Values not to offer just now, usually worked out: a task cannot be finished while
            // anything under it is still open, and the picker is where that is said.
            const withheld = new Set(String(this.getParameterValue(node, 'withhold') ?? '')
                .split(',').map(s => s.trim()).filter(Boolean))
            const others = [...vocabulary.keys()]
                .filter(v => v !== value && !withheld.has(v) && vocabulary.get(v).offered !== false)
            const empty = value ? this.enumEmptyChoice(node) : null
            if (!editable() || (others.length === 0 && empty === null)) {
                // Nothing to pick, so a press shows what the value stands for instead.
                if (value) this.letChipReveal(chip, vocabulary.get(value))
                return
            }
            chip.classList.add('enum-choice')
            if (!chip.dataset.fullChip) chip.title = chip.title ? `${chip.title} - press to change` : 'press to change'
            chip.addEventListener('click', (event) => {
                event.stopPropagation()
                // Nor the entry this field is part of: an item is not its own parent.
                const itself = this.entryHolding(container, vocabulary)
                this.offerTags(chip, others.filter(v => !itself(v)), vocabulary, (picked) => { choose(picked) }, [], empty)
            })
        }
        paint()

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * What the empty choice of a `clearable` enum reads - its placeholder, or a dash where that
     * says nothing, since a choice in a picker must show something to be pressed - or null for an
     * enum that offers none. Only a field that asks for it can be emptied: most enums - a stage -
     * always hold one of their values.
     */
    enumEmptyChoice(node) {
        const clearable = this.getParameterValue(node, 'clearable')
        if (!(clearable === true || String(clearable).toLowerCase() === 'true')) return null
        const said = this.getParameterValue(node, 'placeholder')
        return said === null || said === undefined || String(said) === '' ? '—' : String(said)
    }

    /**
     * The row an enum drawn as `view="segments"` shows in place of its chip: a button for each
     * value the picker would offer, in the list's order, the held one pressed and filled with its
     * own colour or the accent. What `withhold` names is drawn but cannot be pressed, and nothing
     * can when the field may not be changed; a held value the list does not have presses none.
     */
    enumSegments(node, container, vocabulary, value, editable, choose) {
        const row = document.createElement('span')
        row.className = 'enum-segments'
        row.setAttribute('role', 'group')
        const withheld = new Set(String(this.getParameterValue(node, 'withhold') ?? '')
            .split(',').map(s => s.trim()).filter(Boolean))
        const itself = this.entryHolding(container, vocabulary)
        const empty = this.enumEmptyChoice(node)
        if (empty !== null) {
            const segment = document.createElement('button')
            segment.type = 'button'
            segment.className = 'enum-segment enum-segment-empty'
            segment.dataset.tag = ''
            const name = document.createElement('span')
            name.className = 'chip-name'
            this.setTextWithIcons(name, empty)
            segment.appendChild(name)
            const chosen = value === ''
            segment.setAttribute('aria-pressed', chosen ? 'true' : 'false')
            if (chosen) segment.classList.add('chosen')
            if (!editable) segment.disabled = true
            segment.addEventListener('click', (event) => {
                event.stopPropagation()
                if (segment.disabled || chosen) return
                choose('')
            })
            row.appendChild(segment)
        }
        for (const [tag, known] of vocabulary) {
            if (tag !== value && (known.offered === false || itself(tag))) continue
            const segment = document.createElement('button')
            segment.type = 'button'
            segment.className = 'enum-segment'
            segment.dataset.tag = tag
            if (typeof known.icon === 'string' && LIBRARY_ICON.test(known.icon.trim())) {
                const icon = this.createIconElement(known.icon.trim())
                icon.classList.add('chip-icon')
                segment.appendChild(icon)
            }
            const name = document.createElement('span')
            name.className = 'chip-name'
            this.setTextWithIcons(name, known.name || tag)
            segment.appendChild(name)
            if (known.hover) segment.title = String(known.hover)
            const chosen = tag === value
            segment.setAttribute('aria-pressed', chosen ? 'true' : 'false')
            if (chosen) {
                segment.classList.add('chosen')
                if (known.colour) {
                    segment.style.backgroundColor = known.colour
                    segment.style.color = this.readableOn(known.colour)
                }
            }
            if (!chosen && withheld.has(tag)) segment.classList.add('enum-segment-held')
            if (!editable || (!chosen && withheld.has(tag))) segment.disabled = true
            segment.addEventListener('click', (event) => {
                event.stopPropagation()
                if (segment.disabled || chosen) return
                choose(tag)
            })
            row.appendChild(segment)
        }
        return row
    }

    /**
     * The box an enum drawn as `view="select"` shows in place of its chip: what the chip says -
     * the entry's icon and name, a placeholder, an unlisted value - in the field's own colours,
     * so the choice reads as a form's control rather than a label. The caret is the stylesheet's,
     * drawn only while there is something to pick.
     */
    selectBox(chip) {
        const box = document.createElement('span')
        box.className = 'enum-select'
        if (chip.dataset.tag !== undefined) box.dataset.tag = chip.dataset.tag
        if (chip.classList.contains('tag-placeholder')) box.classList.add('enum-select-empty')
        if (chip.classList.contains('tag-unknown')) box.classList.add('tag-unknown')
        if (chip.title) box.title = chip.title
        while (chip.firstChild) box.appendChild(chip.firstChild)
        return box
    }

    /**
     * Send a ticked box's value with the handlers it has for the tick, as one instruction, when
     * there is a file - as a typed value and a picked enum go. Says whether it did; otherwise the
     * box writes its value the way it always has - straight away, since whether to send is
     * decided before anything is waited for.
     *
     * The value goes with the first handler only, and those after it run on what that wrote.
     * Written first and the handlers asked for after, a box's value and its handler's write were
     * two changes that raced, and a `checkbox` came back holding the text `"true"`.
     */
    sendTickWithHandlers(node, container, checked, events) {
        const declared = events.filter((ev) => this.declaresEvent(node, ev))
        if (declared.length === 0 || !this.app || !this.app.currentFile) return false
        const holder = { dataset: { path: JSON.stringify(this.buildNodePath(container)) } }
        ;(async () => {
            for (const [i, ev] of declared.entries()) {
                try {
                    await this.emitEvent(node, holder, ev, i === 0 ? { Boolean: checked } : undefined)
                } catch (_) {}
            }
        })()
        return true
    }

    /**
     * Write one value into an enum field, as picking it does - from its chip, or by dropping its
     * entry in another column of a board.
     *
     * The value is put in the document here first, so whatever shows it can be drawn straight
     * away. Then, when the field has an `on change` and there is a file, the value and what its
     * handler does go as one instruction: as two, taking back the second left the first, and a
     * task picked as finished came back on the list still saying finished. Otherwise the value is
     * written, and the handler asked for afterwards, of the entry the value was picked on -
     * wherever the write has put it since.
     */
    async writeEnumValue(node, path, before, after) {
        const anchor = this._anchorForPath(path)
        this.updateNodeValue(node, after)
        try { this.arrangeBoards() } catch (_) { /* never break a write over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a write over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a write over a view */ }
        if (this.declaresEvent(node, 'change') && this.app.currentFile) {
            try {
                await this.emitEvent(node, { dataset: { path: JSON.stringify(path) } }, 'change', { String: after })
            } catch (_) {}
            return
        }
        try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
        try {
            // With the value - see the note in `createTagsElement`. Waited for, unlike the
            // other fields, because a handler below may be about to read it from the file.
            const joined = path.join('/')
            await this.app.reevaluateDocumentSelective(
                [joined], [{ path: joined, oldValue: before, newValue: after }]
            )
        } catch (_) {
            try { await this.app.reevaluateDocumentSelective([]) } catch (_) {}
        }
        const now = anchor ? this._pathFromAnchor(anchor) : path
        if (!now) return
        try { await this.emitEvent(node, { dataset: { path: JSON.stringify(now) } }, 'change') } catch (_) {}
    }

    /**
     * The tags a field may hold: display name and colour, by tag.
     *
     * Read from the list named by `vocabulary`, whose entries are ordinary document data. Empty
     * when the field names no list, or names one that is not there - a field without a
     * vocabulary is still perfectly usable, it simply has no colours to draw with.
     *
     * An entry is known by its list's `key`, `tag` when the list names none: a tag list is keyed
     * by tag, and a list of tasks by handle - which is how a task can say which others it waits
     * on, drawn in each one's colour. Its `title`, where it has one, is what its chip says on
     * hover. Several lists can be named, separated by commas: the first is what the picker
     * offers, and the rest only name and colour what is already held - the finished tasks, say,
     * which a task may still list but nobody would pick.
     *
     * The field's own `vocabulary`, or the nearest ancestor's - see `vocabularyFor`. Worked out
     * once for each vocabulary while the page draws: a project's hundreds of comments all reach
     * the same one, and its lists do not change in the middle of a drawing.
     */
    tagVocabulary(node, mark = '#') {
        const where = this.vocabularyFor(node, mark)
        if (!where) return new Map()
        if (!this._vocabularies) {
            this._vocabularies = new Map()
            setTimeout(() => { this._vocabularies = null }, 0)
        }
        if (!this._vocabularies.has(where)) this._vocabularies.set(where, this.readVocabulary(where))
        return this._vocabularies.get(where)
    }

    /**
     * Which lists a field's chips are named from: its own `vocabulary`, or else the nearest
     * `context vocabulary`. Said once on a container, it is meant for everything inside it - a
     * project names its items once, and every comment within can mention one while a field
     * naming a list of its own keeps that one.
     *
     * Each mark is looked for on its own (see `CHIP_MARKS`): `<@ap31>` reads the lists named with
     * `@`, from the nearest vocabulary that names any, so a container saying only where its people
     * are leaves the items above it as they were. A field's picks are `#`'s.
     */
    vocabularyFor(node, mark = '#') {
        const own = this.getParameterValue(node, 'vocabulary')
        const lists = own ? listsMarked(own, mark) : ''
        if (lists) return lists
        return this.vocabularyInContexts(node, mark) || null
    }

    /**
     * The lists the `context vocabulary` a node sees names for a mark. Its value, the nearest that
     * names any for the mark; and the elements of its block, merged by name as the contexts were -
     * a template's `- items`, an instance's `+ people`, a container's `- people` put in place of
     * the one above. A copy holds only the elements its container changed, so they are gathered
     * from every copy up to the top, the nearer one's element in place of the one above.
     */
    vocabularyInContexts(node, mark) {
        const copies = this.contextsAt(node, 'vocabulary')
        let value = ''
        for (const copy of copies) {
            const said = this.contextSays(copy)
            value = said ? listsMarked(said, mark) : ''
            if (value) break
        }
        const elements = new Map()
        for (const copy of copies.slice().reverse()) {
            for (const element of copy.children || []) {
                if (!element || !element.name) continue
                elements.set(element.name, this.getParameterValue(element, 'value'))
            }
        }
        const lists = [value, ...[...elements.values()].map(text => listsMarked(text, mark))]
        return lists.filter(Boolean).join(', ')
    }

    /**
     * What the nearest context of this name says for a node, or undefined: the copy the resolver
     * put in front of the children of the nearest container that sees one.
     *
     * Only a container's leading children are looked at, since copies go first - all of them, as
     * they are worked out in each container that declares any - and the document's top holds the
     * environment's last. Looking through all of a list's entries for each of its cells would make
     * drawing a table cost the square of its size.
     */
    contextAt(node, name) {
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) {
            const found = this.leadingContext(at.children, name)
            if (found) return this.contextSays(found)
        }
        const doc = this.app && this.app.currentDocument
        const top = Array.isArray(doc) ? doc : []
        const found = this.leadingContext(top, name)
            || this.leadingContext(top.slice().reverse(), name)
        return found ? this.contextSays(found) : undefined
    }

    /// Every copy of a context of this name a node is inside, nearest first - see `contextAt`.
    contextsAt(node, name) {
        const copies = []
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) {
            const found = this.leadingContext(at.children, name)
            if (found) copies.push(found)
        }
        const doc = this.app && this.app.currentDocument
        const top = Array.isArray(doc) ? doc : []
        for (const found of [this.leadingContext(top, name), this.leadingContext(top.slice().reverse(), name)]) {
            if (found && !copies.includes(found)) copies.push(found)
        }
        return copies
    }

    leadingContext(children, name) {
        for (const child of children || []) {
            if ((child?.node_type || child?.type) !== 'context') return null
            if (child.name === name && this.isContextCopy(child)) return child
        }
        return null
    }

    /** A context's value as the document gave it, worked out where it has a formula. */
    contextSays(node) {
        const params = node.parameters || {}
        const raw = params._computed_value !== undefined ? params._computed_value : params.value
        if (raw && typeof raw === 'object') {
            for (const kind of ['String', 'Integer', 'Float', 'Boolean']) {
                if (raw[kind] !== undefined) return raw[kind]
            }
            return undefined
        }
        return raw === null ? undefined : raw
    }

    /**
     * The node holding this one in the document, or null.
     *
     * The document's nodes do not know their parents, so they are found all at once and kept
     * until the document is another one. A node they were found before is looked for again, once
     * at most while the page draws - a change puts new nodes in the document, and a node that is
     * in none, made up on the spot, must not have the whole document walked for each question.
     */
    parentOf(node) {
        const doc = this.app && this.app.currentDocument
        if (!doc || !node || typeof node !== 'object') return null
        const stale = !this._parents || this._parentsOf !== doc
        if (stale || (!this._parents.has(node) && !this._parentsFresh)) {
            const parents = new WeakMap()
            const stack = []
            for (const root of Array.isArray(doc) ? doc : [doc]) {
                if (root && typeof root === 'object') { parents.set(root, null); stack.push(root) }
            }
            while (stack.length) {
                const at = stack.pop()
                for (const child of at.children || []) {
                    if (child && typeof child === 'object') { parents.set(child, at); stack.push(child) }
                }
            }
            this._parents = parents
            this._parentsOf = doc
            this._parentsFresh = true
            setTimeout(() => { this._parentsFresh = false }, 0)
        }
        return this._parents.get(node) || null
    }

    /// The value of an entry's field: one of its own, or of a layout div within it that names nothing.
    entryValue(entry, name) {
        const seek = (holder) => {
            for (const child of (holder && holder.children) || []) {
                if (child && child.name === name) return child
            }
            for (const child of (holder && holder.children) || []) {
                if (child && child.is_hierarchy_transparent && (child.node_type || child.type) === 'div') {
                    const inside = seek(child)
                    if (inside) return inside
                }
            }
            return null
        }
        const child = seek(entry)
        return child ? this.getParameterValue(child, 'value') : null
    }

    /// The path `revealEntry` takes for an address as the API writes it - `project/Items/[scan]` -
    /// or null when the document holds nothing there. A `[key]` step is the entry of that list
    /// whose key field holds the key; `\` escapes a `/`, `[` or `]` within a step.
    pathOfAddress(address) {
        const doc = this.app && this.app.currentDocument
        if (!doc || typeof address !== 'string' || !address) return null
        const unescaped = (s) => s.replace(/\\(.)/g, '$1')
        const path = []
        for (const step of address.split(/(?<!\\)\//)) {
            if (step.startsWith('[') && step.endsWith(']')) {
                const list = this.findNodeByPath(doc, path)
                if (!list || list.node_type !== 'list') return null
                const field = String(this.getParameterValue(list, 'key') || '')
                const key = unescaped(step.slice(1, -1))
                const entry = field && (list.children || []).find((e) => String(this.entryValue(e, field) ?? '') === key)
                if (!entry) return null
                path.push(entry.name)
            } else {
                path.push(unescaped(step))
            }
        }
        return this.findNodeByPath(doc, path) ? path : null
    }

    /// The entries of the lists a vocabulary names, by key - see `tagVocabulary`.
    readVocabulary(where) {
        const found = new Map()
        const lists = String(where).split(',').map(s => s.trim()).filter(Boolean)
        lists.forEach((path, at) => {
            try {
                const segments = path.split('/').filter(Boolean)
                const list = this.findNodeByPath(this.app.currentDocument, segments)
                const key = String((list && this.getParameterValue(list, 'key')) || 'tag')
                const records = this.unreadVocabularyOf(list)
                const recorded = new Map(records.map((r) => [String(r.key), r]))
                for (const entry of (list && list.children) || []) {
                    // An entry the window leaves out holds only what it writes: what its template
                    // gives its chip, the server says beside the parts not read.
                    const record = recorded.get(String(this.entryValue(entry, key) ?? ''))
                    const field = (name) => this.entryValue(entry, name) ?? record?.[name] ?? null
                    const tag = field(key)
                    if (tag === null || tag === undefined || tag === '' || found.has(String(tag))) continue
                    const name = field('name')
                    found.set(String(tag), {
                        name: name || String(tag),
                        // A name the entry gives is markdown; its key, standing in, is not -
                        // `__init__` names a thing, it does not ask for bold.
                        named: Boolean(name),
                        colour: field('color') || field('colour') || null,
                        icon: field('icon') || null,
                        shape: field('shape') || null,
                        hover: field('title') || null,
                        offered: at === 0,
                        at: [...segments, entry.name],
                        reach: { list: segments, key: String(tag) },
                        // Kept for a picker's find box, which can be told to look in any of its fields.
                        entry,
                    })
                }
                // A list with parts not read holds only its newest entries; the server says what
                // the rest give a chip. They are not in the page: a press on their chip reads the
                // list back as far as the entry first - see `readBackTo`.
                for (const record of records) {
                    const tag = record.key
                    if (!tag || found.has(String(tag))) continue
                    const name = record.name
                    found.set(String(tag), {
                        name: name || String(tag),
                        named: Boolean(name),
                        colour: record.color || record.colour || null,
                        icon: record.icon || null,
                        shape: record.shape || null,
                        hover: record.title || null,
                        offered: at === 0,
                        at: null,
                        reach: { list: segments, key: String(tag) },
                    })
                }
            } catch (_) { /* a field with no readable vocabulary just has no colours */ }
        })
        return found
    }

    /// What the server read for a vocabulary from the parts a list has not read: one record for
    /// each entry, its `key` and the fields its chip is drawn from. Empty when it said nothing.
    unreadVocabularyOf(list) {
        const raw = list?.parameters?._parts_vocabulary
        const text = (raw && typeof raw === 'object') ? raw.String : raw
        if (typeof text !== 'string' || !text) return []
        try {
            const records = JSON.parse(text)
            return Array.isArray(records) ? records.filter(r => r && typeof r === 'object') : []
        } catch (_) {
            return []
        }
    }

    /**
     * How a field's chips are drawn: one of `CHIP_SHAPES` - `pill`, rounded at the ends, `box`, a
     * rectangle with its corners only softened, `slant`, a box leaning right, for a third kind of
     * label that sits beside both, and the rest. Asked for with `shape`; without it an enum is a
     * box and tags are pills, so a field holding one of a list and a field holding a set of labels
     * can be told apart at a glance wherever they sit side by side. An entry of the vocabulary
     * with a `shape` of its own is drawn in that one instead - see `tagChip`.
     */
    chipShape(node) {
        const asked = String((node && this.getParameterValue(node, 'shape')) || '').trim().toLowerCase()
        if (CHIP_SHAPES.includes(asked)) return asked
        const type = String((node && (node.node_type || node.type)) || '').toLowerCase()
        return type === 'enum' ? 'box' : 'pill'
    }

    /** One chip. `remove` absent means the field cannot be edited, so it is not offered. */
    tagChip(tag, known, remove) {
        const chip = document.createElement('span')
        chip.className = 'tag-chip'
        chip.dataset.tag = tag
        chip.style.setProperty('--chip-phase', `${chipPhase(tag)}px`)
        const name = (known && known.name) || tag
        // The name is held in one span, as `setChipName` holds a marked-up one, so that a chip
        // wider than its column can cut the name short with an ellipsis: the text of a flex
        // box is never given one.
        if (known && known.named && NAME_MARKUP.test(name)) this.setChipName(chip, name)
        else if (name !== '') {
            const held = document.createElement('span')
            held.className = 'chip-name'
            this.setTextWithIcons(held, name)
            if (held.dataset.text !== undefined) {
                chip.dataset.text = held.dataset.text
                delete held.dataset.text
            }
            chip.appendChild(held)
        }
        // An entry's own icon, from the library, comes before whatever its name says.
        if (known && typeof known.icon === 'string' && LIBRARY_ICON.test(known.icon.trim())) {
            const icon = this.createIconElement(known.icon.trim())
            icon.classList.add('chip-icon')
            chip.prepend(icon)
        }
        // An entry's own shape wins over its field's, so a person's chip looks the same wherever
        // it is drawn.
        const shape = known && typeof known.shape === 'string' ? known.shape.trim().toLowerCase() : ''
        if (CHIP_SHAPES.includes(shape)) chip.classList.add(`chip-shape-${shape}`)
        if (known && known.colour) {
            chip.style.backgroundColor = known.colour
            chip.style.color = this.readableOn(known.colour)
            // The theme's `chip/label`, where it says one, is the text on every coloured chip; the
            // stylesheet falls back to this one.
            chip.style.setProperty('--chip-readable', chip.style.color)
            chip.classList.add('chip-coloured')
        }
        if (known && known.hover) {
            chip.title = String(known.hover)
            // Kept apart from the title, which other things add to and an icon chip gives up:
            // it is what marks a chip as having something of its own to say on hover, over
            // whatever its field says (see `watchForHoverText`).
            chip.dataset.ownHover = String(known.hover)
        }
        // A chip that is only an icon still says what it is, when asked.
        else if (nameAsText(name) === '') chip.title = tag
        // A name cut short is still there to read, on the pointer.
        chip.addEventListener('mouseenter', () => {
            const held = chip.querySelector('.chip-name')
            const said = nameAsText(name)
            if (!held || !said || held.scrollWidth <= held.clientWidth || chip.title.startsWith(said)) return
            chip.title = chip.title ? `${said} - ${chip.title}` : said
        })
        if (!known) {
            // A tag the vocabulary does not list. Shown rather than hidden: it is in the
            // document, and dropping it from the display would misreport what the field holds.
            chip.classList.add('tag-unknown')
            chip.title = 'not in the list this field picks from'
        }
        if (remove) {
            const cross = document.createElement('button')
            cross.className = 'tag-remove'
            cross.textContent = '\u00d7'
            cross.title = `remove ${tag}`
            cross.addEventListener('click', (event) => { event.stopPropagation(); remove() })
            chip.appendChild(cross)
        }
        return chip
    }

    /**
     * One of a field's own chips, drawn as the field's `chip` asks. `chip="icon"` keeps the
     * chip's shape and colour but draws only its entry's icon - or, for an entry with none, the
     * first letter of its name - so a column of people or kinds can be narrow, and the full chip
     * is shown in the hover popup instead (see `watchForHoverText`). A value the vocabulary does
     * not hold keeps its full chip: it is a warning, and an icon alone could not say it.
     */
    fieldChip(node, tag, known, remove) {
        const chip = this.tagChip(tag, known, remove)
        const asked = String((node && this.getParameterValue(node, 'chip')) || '').trim().toLowerCase()
        if (asked !== 'icon' || !known) return chip
        return this.iconOnlyChip(chip, tag, known)
    }

    /// `chip`, drawn for `tag` and the entry `known` of its vocabulary, made its icon alone - or
    /// its initial - with the full chip in the hover popup. See `fieldChip`.
    iconOnlyChip(chip, tag, known) {
        const name = chip.querySelector(':scope > .chip-name')
        if (name) name.remove()
        if (!chip.querySelector(':scope > .chip-icon')) {
            const initial = document.createElement('span')
            initial.className = 'chip-initial'
            initial.textContent = ([...nameAsText(known.name || tag)][0] || [...tag][0] || '').toUpperCase()
            chip.prepend(initial)
        }
        chip.classList.add('chip-icon-only')
        // The popup says it, with the chip itself; a native title would say it a second time.
        chip.removeAttribute('title')
        delete chip.dataset.text
        chip.dataset.fullChip = tag
        chip._fullChip = () => this.tagChip(tag, known, null)
        return chip
    }

    /// Whether a key of this vocabulary names the entry `element` is drawn inside - asked of a
    /// picker, which does not offer a task as something it waits on, or as its own parent.
    entryHolding(element, vocabulary) {
        const here = JSON.stringify(this.buildNodePath(element))
        return (key) => {
            const at = vocabulary.get(key) && vocabulary.get(key).at
            return Array.isArray(at) && here.startsWith(JSON.stringify(at).slice(0, -1) + ',')
        }
    }

    /**
     * A `<#key>` in text - or `<@key>`, or another of `CHIP_MARKS`, which `mark` says: the chip
     * the vocabulary `node` reaches for that mark draws for that key - its name,
     * its colour, its title on hover - exactly as a tags field would draw it. A key the
     * vocabulary does not hold is a plain chip of the word, not marked as a stray the way a tags
     * field marks one: text never claimed to pick from the list.
     */
    inlineChip(key, node, mark = '#') {
        const known = node ? this.tagVocabulary(node, mark).get(key) : undefined
        const chip = this.tagChip(key, known, null)
        chip.classList.add('inline-chip')
        chip.dataset.mark = mark
        if (!known) {
            chip.classList.remove('tag-unknown')
            chip.removeAttribute('title')
        }
        this.letChipReveal(chip, known)
        return chip
    }

    /// Lets a chip show the entry it stands for when pressed - see `revealEntry`. Only chips with
    /// nothing else to do on a press are given it: a narrowing box's chip or a picker's has.
    letChipReveal(chip, known) {
        if (!known || (!Array.isArray(known.at) && !known.reach)) return
        if (Array.isArray(known.at)) chip.dataset.at = JSON.stringify(known.at)
        if (known.reach) chip.dataset.reach = JSON.stringify(known.reach)
        chip.classList.add('chip-reveals')
    }

    /**
     * Show the entry at this path: open the folds and the tabs it is in, scroll it into view and
     * mark it for a moment. Nothing is shown, and what stood in the way is answered, when the
     * entry is not in the document, is in a list the page does not draw, or the filter hides it
     * - the filter is somebody's choice, and is not undone behind their back.
     */
    revealEntry(at) {
        const why = this.whyNotRevealed(at)
        if (why) return why
        const entry = this.findNodeByPath(this.app.currentDocument, at)
        // Outermost first, and asked again after each: an inner fold is not drawn, and has no
        // place to open, until the outer one is open.
        for (let folds = this.foldsAround(entry), left = 32; folds.length > 0 && left > 0; folds = this.foldsAround(entry), left--) {
            this.setFolded(folds[0], folds[0].__overseer_path, false)
        }
        const drawn = this.drawnElementOf(entry)
        if (!drawn) return 'not shown on this page'
        const pages = []
        for (let el = drawn; el; el = el.parentElement) {
            if (el.dataset && el.dataset.tabId !== undefined && el.style.display === 'none') pages.unshift(el)
        }
        for (const page of pages) {
            const bar = page.classList.contains('tab-content') ? this.tabContainer : page.parentElement?.previousElementSibling
            const header = bar && Array.from(bar.children).find((h) => h.dataset && h.dataset.tabId === page.dataset.tabId)
            if (header) header.click()
        }
        if (typeof drawn.scrollIntoView === 'function') drawn.scrollIntoView({ block: 'center', behavior: 'smooth' })
        drawn.classList.remove('revealed')
        // Read once, so the mark starts again on an entry pressed twice in a row.
        void drawn.offsetWidth
        drawn.classList.add('revealed')
        setTimeout(() => drawn.classList.remove('revealed'), 1600)
        return null
    }

    /// What keeps the entry at this path from being shown, or null when it can be.
    whyNotRevealed(at) {
        const doc = this.app && this.app.currentDocument
        const entry = doc ? this.findNodeByPath(doc, at) : null
        if (!entry) return 'not in this document'
        const drawn = this.drawnElementOf(entry)
        if (drawn) return drawn.closest('.filtered-out') ? 'hidden by the filter' : null
        return this.foldsAround(entry).length > 0 ? null : 'not shown on this page'
    }

    drawnElementOf(node) {
        if (!node || !node.__uid || !this.contentDisplay) return null
        return this.contentDisplay.querySelector(`[data-uid="${String(node.__uid).replace(/["\\]/g, '\\$&')}"]`)
    }

    /// The folded divs around a node, outermost first, when they are all that hide it: each
    /// drawn, or inside one that is, and nothing around it hidden.
    foldsAround(node) {
        const holders = []
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) holders.unshift(at)
        const folds = []
        for (const holder of holders) {
            const hidden = this.getParameterValue(holder, 'hidden')
            if (hidden === true || String(hidden).toLowerCase() === 'true') return []
            if (this.isFoldable(holder) && Array.isArray(holder.__overseer_path)
                && this.isFolded(holder, holder.__overseer_path)) folds.push(holder)
        }
        return folds
    }

    /// Watch the document for a press on a chip that stands for an entry - see `letChipReveal`.
    /// Delegated, like the hover text, so chips drawn as markdown's HTML answer too.
    watchForChipPresses(within) {
        if (!within || within.dataset.chipPressesWatched === '1') return
        within.dataset.chipPressesWatched = '1'
        const read = (said) => { try { return said ? JSON.parse(said) : null } catch (_) { return null } }
        within.addEventListener('click', (event) => {
            const chip = event.target?.closest?.('.chip-reveals')
            if (!chip || event.target.closest('.tag-remove')) return
            const path = read(chip.dataset.at)
            const reach = read(chip.dataset.reach)
            if (!path && !reach) return
            event.stopPropagation()
            // An entry in a tab not read yet: the tab is read, and the entry looked for in it.
            const list = reach && Array.isArray(reach.list) ? this.findNodeByPath(this.app?.currentDocument, reach.list) : null
            const stub = list ? this.stubAround(list) : null
            if (stub && typeof this.app?.readTab === 'function') {
                if (chip.classList.contains('chip-reading-back')) return
                chip.classList.add('chip-reading-back')
                this.app.readTab(stub).then((read) => {
                    chip.classList.remove('chip-reading-back')
                    if (!read) {
                        this.sayWhyNotRevealed(chip, 'could not read its tab')
                        return
                    }
                    const now = this.findNodeByPath(this.app.currentDocument, reach.list)
                    const field = String((now && this.getParameterValue(now, 'key')) || 'tag')
                    const entry = (now?.children || []).find((e) => String(this.entryValue(e, field) ?? '') === reach.key)
                    if (entry) {
                        const still = this.revealEntry([...reach.list, entry.name])
                        if (still) this.sayWhyNotRevealed(chip, still)
                    } else if (this.canReadBackTo(reach)) {
                        this.readBackTo(reach).then((left) => { if (left) this.sayWhyNotRevealed(chip, left) })
                    } else {
                        this.sayWhyNotRevealed(chip, 'not found in the list')
                    }
                })
                return
            }
            const why = path ? this.whyNotRevealed(path) : 'not read'
            if (this.wantsReadingBack(why) && this.canReadBackTo(reach)) {
                // Once: a second press while the first is out would only ask the server again.
                if (chip.classList.contains('chip-reading-back')) return
                chip.classList.add('chip-reading-back')
                this.sayWhyNotRevealed(chip, 'reading back to it')
                this.app?.setStatus?.(`${reach.key}: reading back to it`, '', 'info')
                this.readBackTo(reach).then((left) => {
                    // The page was drawn again, and this chip with it, unless it was not: what
                    // stood in the way is said where the press was answered, on the status line.
                    chip.classList.remove('chip-reading-back')
                    if (left) this.app?.setStatus?.(`${reach.key}: ${left}`, '', 'warning')
                    else this.app?.setStatus?.(`${reach.key}: shown`, '', 'info')
                })
                return
            }
            const still = path ? this.revealEntry(path) : 'not in this document'
            if (still) this.sayWhyNotRevealed(chip, still)
        })
        // Said before it is pressed, where the mouse rests: the chip's own title with the reason
        // after it, worked out as it is asked for, since the filter changes under it.
        within.addEventListener('mouseover', (event) => {
            const chip = event.target?.closest?.('.chip-reveals')
            if (!chip) return
            const path = read(chip.dataset.at)
            const why = path ? this.whyNotRevealed(path) : 'not read'
            this.sayWhyNotRevealed(chip, this.wantsReadingBack(why) && this.canReadBackTo(read(chip.dataset.reach)) ? null : why)
        })
    }

    /// Whether what keeps an entry from being shown is only that the page has not drawn it: one a
    /// list leaves out of view, or has not read. The filter is somebody's choice, and stays.
    wantsReadingBack(why) {
        return why === 'not read' || why === 'not shown on this page'
    }

    /// Whether the entry a chip names can be had by reading its list further back: the list
    /// leaves entries past its window, or parts it has not read - see `drawEntriesLeftOut`.
    canReadBackTo(reach) {
        if (!reach || !Array.isArray(reach.list) || !this.app || typeof this.app.showMoreOf !== 'function') return false
        const list = this.findNodeByPath(this.app.currentDocument, reach.list)
        if (!list) return false
        const number = (name) => {
            const raw = list.parameters?.[name]
            const said = Number((raw && typeof raw === 'object') ? (raw.Integer ?? raw.Float) : raw)
            return Number.isFinite(said) ? said : 0
        }
        return number('_left_out_of_view') > 0 || number('_parts_left_unread') > 0
    }

    /// Read a list back as far as the entry with this key - one answer, however many windows
    /// that is - and show it. Answers what still kept it from being shown, or null.
    async readBackTo(reach) {
        const doc = () => this.app.currentDocument
        const list = this.findNodeByPath(doc(), reach.list)
        const listPath = Array.isArray(list?.__overseer_path) && list.__overseer_path.length ? list.__overseer_path : reach.list
        try {
            if (!await this.app.showMoreOf(listPath, reach.key)) {
                // Asked for all the same, and kept against this page: the next catch-up draws it.
                if (this.app.busyForCatchingUp?.()) return 'drawn once the edit is done'
                return 'could not read further back'
            }
        } catch (_) {
            return 'could not read further back'
        }
        const now = this.findNodeByPath(doc(), reach.list)
        const field = String((now && this.getParameterValue(now, 'key')) || 'tag')
        const entry = (now?.children || []).find((e) => String(this.entryValue(e, field) ?? '') === reach.key)
        if (!entry) return 'not found in the list'
        return this.revealEntry([...reach.list, entry.name])
    }

    sayWhyNotRevealed(chip, why) {
        if (chip.dataset.said === undefined) chip.dataset.said = chip.getAttribute('title') || ''
        const said = chip.dataset.said
        const title = why ? (said ? `${said} - ${why}` : why) : said
        if (title) chip.title = title
        else chip.removeAttribute('title')
    }

    /**
     * The tags not yet on this field, to pick from. Closes on the next click anywhere.
     *
     * More of them than can be looked over at a glance - a catalogue of foods - and the picker
     * opens with a box to find one in: what is typed narrows the chips, every word of it found in
     * the entry's key, name or title, or in the fields `by` names when it names any. The arrows
     * move between what is left, Enter picks, Escape closes. The box takes focus, so a phone's
     * keyboard comes up with it, and the chips are still pressed as ever.
     *
     * `empty`, when given, is what a first choice reads that picks nothing - `""` - for a field
     * that may be emptied again.
     */
    offerTags(beside, available, vocabulary, chosen, by = [], empty = null) {
        document.querySelectorAll('.tag-picker').forEach(picker => picker.remove())
        if (available.length === 0 && empty === null) return
        const picker = document.createElement('span')
        picker.className = 'tag-picker'
        let unfollow = null
        const dismiss = () => {
            picker.remove()
            document.removeEventListener('click', dismiss)
            if (unfollow) unfollow()
        }
        const pick = (tag) => { dismiss(); chosen(tag) }
        if (empty !== null) {
            const none = document.createElement('span')
            none.className = 'tag-chip tag-placeholder tag-option tag-option-empty'
            this.setTextWithIcons(none, empty)
            none.title = 'leave it empty'
            none.addEventListener('click', (event) => {
                event.stopPropagation()
                pick('')
            })
            picker.appendChild(none)
        }
        const option = (tag) => {
            const chip = this.tagChip(tag, vocabulary.get(tag), null)
            chip.classList.add('tag-option')
            chip.addEventListener('click', (event) => {
                event.stopPropagation()
                pick(tag)
            })
            return chip
        }
        beside.parentElement.appendChild(picker)
        if (available.length > PICKER_FINDS_FROM) {
            this.letPickerFind(picker, available, option, (tag) => this.pickerHaystack(tag, vocabulary.get(tag), by), pick, () => {
                dismiss()
                if (beside.focus) beside.focus()
            })
        } else {
            available.forEach((tag) => picker.appendChild(option(tag)))
        }
        unfollow = this.raisePicker(picker, beside.parentElement)
        setTimeout(() => document.addEventListener('click', dismiss), 0)
    }

    /**
     * Raises a picker just opened in `holder` to the top layer (see `raiseToTopLayer`), at the
     * place it opened in, and keeps it there beside `holder` as the page scrolls or the window
     * is resized - within the window, while the field is in it. Answers what stops it following,
     * or null where it stays in the row as it was drawn.
     */
    raisePicker(picker, holder) {
        const opened = picker.getBoundingClientRect()
        const from = holder.getBoundingClientRect()
        const dx = opened.left - from.left
        const dy = opened.top - from.top
        if (!raiseToTopLayer(picker)) return null
        const place = () => {
            if (!picker.isConnected) return stop()
            const field = holder.getBoundingClientRect()
            const width = picker.offsetWidth
            const height = picker.offsetHeight
            let top = field.top + dy
            // Lifted to end at the window's bottom rather than run past it - but only while the
            // field is still in sight, so that a field scrolled away takes its picker with it.
            if (top + height > window.innerHeight && field.bottom <= window.innerHeight) {
                top = Math.max(0, window.innerHeight - height - 4)
            }
            const left = Math.max(0, Math.min(field.left + dx, window.innerWidth - width - 4))
            picker.style.left = `${left}px`
            picker.style.top = `${top}px`
        }
        const stop = () => {
            window.removeEventListener('scroll', place, true)
            window.removeEventListener('resize', place)
        }
        place()
        window.addEventListener('scroll', place, true)
        window.addEventListener('resize', place)
        return stop
    }

    /// The find box at the top of a long picker, and the chips that fit what is typed in it -
    /// `PICKER_SHOWS` of them at most, each made by `option(tag)` the first time it is shown.
    /// `haystack(tag)` is the text a tag is found by.
    letPickerFind(picker, available, option, haystack, pick, close) {
        picker.classList.add('tag-picker-finds')
        const find = document.createElement('input')
        find.type = 'search'
        find.className = 'tag-picker-find'
        find.placeholder = 'find'
        find.setAttribute('aria-label', 'find')
        find.addEventListener('click', (event) => event.stopPropagation())
        picker.appendChild(find)
        const more = document.createElement('span')
        more.className = 'tag-picker-more'

        const haystacks = available.map((tag) => haystack(tag))
        const made = new Map()
        const madeFor = (tag) => {
            if (!made.has(tag)) made.set(tag, option(tag))
            return made.get(tag)
        }
        let shown = []
        let lit = -1
        const light = (at) => {
            if (shown[lit]) shown[lit].option.classList.remove('tag-option-lit')
            lit = at
            const now = shown[lit]
            if (!now) return
            now.option.classList.add('tag-option-lit')
            if (now.option.scrollIntoView) now.option.scrollIntoView({ block: 'nearest' })
        }
        const draw = (words) => {
            const fits = available.filter((_, i) => words.every((word) => haystacks[i].includes(word)))
            shown = fits.slice(0, PICKER_SHOWS).map((tag) => ({ tag, option: madeFor(tag) }))
            while (picker.lastChild !== find) picker.lastChild.remove()
            shown.forEach(({ option }) => picker.appendChild(option))
            if (fits.length > shown.length) {
                more.textContent = `${fits.length - shown.length} more - type to narrow`
                picker.appendChild(more)
            }
        }
        draw([])
        find.addEventListener('input', () => {
            const words = find.value.toLowerCase().split(/\s+/).filter(Boolean)
            light(-1)
            draw(words)
            // Something typed lights the first that fits, so Enter takes it.
            if (words.length > 0 && shown.length > 0) light(0)
        })
        find.addEventListener('keydown', (event) => {
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault()
                if (shown.length === 0) return
                const step = event.key === 'ArrowDown' ? 1 : -1
                light(lit < 0 ? (step > 0 ? 0 : shown.length - 1) : (lit + step + shown.length) % shown.length)
            } else if (event.key === 'Enter') {
                event.preventDefault()
                if (shown[lit]) pick(shown[lit].tag)
            } else if (event.key === 'Escape') {
                event.preventDefault()
                event.stopPropagation()
                close()
            }
        })
        find.focus()
    }

    /// The text a picker finds an entry of a vocabulary by, in lower case: the fields `by` names,
    /// or else its key, name and title. An entry of a part not read has only the latter.
    pickerHaystack(tag, known, by) {
        const entry = known && known.entry
        if (by.length > 0 && entry) {
            return by.map((name) => {
                const field = this.entryField(entry, name)
                return field ? textWithoutIcons(this.valuesWithin(field).join(' ')) : ''
            }).join(' ').toLowerCase()
        }
        return [tag, known ? nameAsText(known.name || '') : '', (known && known.hover) || ''].join(' ').toLowerCase()
    }

    /**
     * Black or white, whichever can be read on this background.
     *
     * The document picks the colours and has no way to say what to write on them, so this is
     * worked out rather than asked for. Perceived brightness rather than a plain average: a
     * saturated blue and a saturated yellow average the same and want opposite ink.
     */
    readableOn(colour) {
        // Kept by colour: a page of comments draws hundreds of chips in a handful of colours, and
        // each answer costs a style recalculation.
        if (!this._readable) this._readable = new Map()
        if (!this._readable.has(colour)) this._readable.set(colour, this._readableOn(colour))
        return this._readable.get(colour)
    }

    _readableOn(colour) {
        try {
            const probe = document.createElement('span')
            probe.style.color = colour
            document.body.appendChild(probe)
            const computed = getComputedStyle(probe).color
            probe.remove()
            const [r, g, b] = (computed.match(/\d+/g) || ['0', '0', '0']).map(Number)
            return (0.299 * r + 0.587 * g + 0.114 * b) > 140 ? '#101010' : '#f5f5f5'
        } catch (_) {
            return '#f5f5f5'
        }
    }

    createStringElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field string-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        this.setTextWithIcons(value, this.shownText(node) ?? (this.getNodeValue(node) || ''), node)
        
        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', () => {
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            this.makeFieldEditable(value, node)
        })

        if (this.holdsAColour(node)) {
            // One row, the square before the code: a field stacks what it holds.
            const row = document.createElement('span')
            row.className = 'colour-value'
            row.appendChild(this.colourSwatch(node, value))
            row.appendChild(value)
            container.appendChild(row)
        } else {
            container.appendChild(value)
        }

    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// How a string or a textbox is shown: its `view=`, else the old `kind=`, read on while it is
    /// reported.
    shownAs(node) {
        return this.getParameterValue(node, 'view') ?? this.getParameterValue(node, 'kind')
    }

    /// A string or a textbox saying `view="color"`: what it holds is a colour, written `#rrggbb`.
    holdsAColour(node) {
        return String(this.shownAs(node) ?? '').trim().toLowerCase() === 'color'
    }

    /// The colour a code names, as the browser's picker spells it, or null for anything else.
    /// The picker reads and writes only `#rrggbb`; a short `#rgb` is the same colour spelled out.
    colourCode(text) {
        const s = String(text ?? '').trim().toLowerCase()
        if (/^#[0-9a-f]{6}$/.test(s)) return s
        if (/^#[0-9a-f]{3}$/.test(s)) return '#' + [...s.slice(1)].map(c => c + c).join('')
        return null
    }

    /**
     * The colour a string holds, shown as one beside its code, and picked rather than typed.
     *
     * The swatch is the browser's own colour input, made invisible and laid over a filled square,
     * so a tap opens the native picker on the desktop and on a phone alike. What is picked is
     * written exactly as a typed code is - the field's editor is opened, given the value and
     * finished - so mutability, a guarded edit and `on change` all hold without a second path.
     * The code beside it is still there to read, and still edited with a double tap.
     */
    colourSwatch(node, value) {
        const swatch = document.createElement('span')
        swatch.className = 'colour-swatch'
        const paint = (text) => {
            const code = this.colourCode(text)
            swatch.style.backgroundColor = code || ''
            // A value that is not a colour is drawn as an empty square, not guessed at.
            swatch.classList.toggle('colour-unset', !code)
            swatch.title = code ? code : 'not a colour code'
        }
        paint(value.textContent)

        const picker = document.createElement('input')
        picker.type = 'color'
        picker.className = 'colour-picker'
        picker.value = this.colourCode(value.textContent) || '#000000'
        const unchangeable = () => this.getEffectiveMutableMode(node, value) === 'false'
            || this.passesItsTapsOn(value, node)
        picker.addEventListener('click', (event) => {
            // Mutability is read on the tap, not when drawn: until it is in the page the swatch
            // has no surroundings to inherit it from.
            event.stopPropagation()
            if (unchangeable()) event.preventDefault()
        })
        picker.addEventListener('change', () => {
            if (unchangeable()) return
            const picked = picker.value
            if (picked === this.colourCode(value.textContent)) return
            if (this.getEffectiveMutableMode(node, value) === 'guarded') {
                try { value.setAttribute('data-guarded-edit', '1') } catch (_) {}
            }
            paint(picked)
            const editor = this.makeFieldEditable(value, node)
            editor.input.value = picked
            editor.finish()
        })
        swatch.appendChild(picker)
        return swatch
    }

    /**
     * A box to type into.
     *
     * A string is edited with a double tap on a value that is mostly for reading, which is right
     * for a string and wrong for something whose whole purpose is to be filled in - a form, above
     * all, where every field is empty and an empty string is a few pixels wide. This is drawn as
     * the box it is and takes the cursor with one tap.
     *
     * What is typed belongs to the page and is never written to the file. The file says what the
     * box starts with, through the usual means - a value, or a formula - and that is all it ever
     * says. The text is held here by path, so a repaint does not lose it, and sent along with a
     * press, which is the only time the backend sees it: `append (from=...)` copying a form into a
     * new entry is what it is for. A press that copied a box says so, and the box is emptied - see
     * `emptyTextboxes`.
     */
    createTextboxElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field textbox-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const input = document.createElement('input')
        const key = JSON.stringify(Array.isArray(node.__overseer_path) ? node.__overseer_path : [])
        // A secret box - a password - is masked, and what is typed into it goes to no press: only
        // to the operation a `call` names it for - see `runCalls`.
        const secret = this.isSecretBox(node)
        if (secret) {
            this._secret.add(key)
            input.type = 'password'
            input.autocomplete = 'off'
        } else {
            this._secret.delete(key)
            // A colour is picked with the browser's own picker, and held like anything typed.
            input.type = this.holdsAColour(node) ? 'color' : 'text'
        }
        input.className = 'textbox-input'
        const placeholder = this.getParameterValue(node, 'placeholder')
        if (placeholder) input.placeholder = String(placeholder)
        if (!secret && this.getParameterValue(node, 'narrows')) return this.createNarrowingBox(node, key)
        const typed = this._typed.get(key)
        const starting = this.getNodeValue(node)
        input.value = typed !== undefined ? typed : (starting === null || starting === undefined ? '' : String(starting))

        // Given a vocabulary, the box picks from it instead of being typed into - the tag field's
        // own chips and picker, with what is picked held here like anything typed. A form can
        // then offer tags the way every other place does, and they reach the new entry as the
        // text a set of tags is.
        // A pick is what commits such a box, as Enter does a typed one, so a box that says
        // `on change` is pressed by each pick and its actions read what was picked.
        if (!secret && this.getParameterValue(node, 'vocabulary')) {
            const pressed = this.declaresEvent(node, 'change')
            const picker = this.createTagsElement(node, {
                read: () => {
                    const now = this._typed.get(key)
                    return now !== undefined ? now : (starting === null || starting === undefined ? '' : String(starting))
                },
                write: (text) => {
                    this._typed.set(key, text)
                    this.sayRefused(null, null)
                    if (pressed) {
                        this.emitEvent(node, picker, 'change')
                            .catch((err) => console.warn('Action execution failed:', err))
                    }
                },
            })
            return picker
        }

        if (this.getEffectiveMutableMode(node, container) === 'false') {
            // A colour input ignores readOnly and opens its picker regardless.
            input.readOnly = true
            if (input.type === 'color') input.disabled = true
        } else {
            input.addEventListener('input', () => { this._typed.set(key, input.value); this.sayRefused(null, null) })
            // What is typed is sent with a press, so a box that says `on change` is its own press
            // once the text is committed - Enter, or leaving the box - and its actions read it.
            if (!secret && this.declaresEvent(node, 'change')) {
                input.addEventListener('change', () => {
                    this._typed.set(key, input.value)
                    this.emitEvent(node, container, 'change')
                        .catch((err) => console.warn('Action execution failed:', err))
                })
            }
        }
        container.appendChild(input)

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * A textbox that says `narrows=` hides the entries of that list its text does not match, as
     * it is typed into. Matched against the fields `by` names: typed text is found in any of
     * them, and tags picked from a `vocabulary` must all be held by a tags field - any of them
     * by an enum field, which holds one.
     *
     * What it holds is a view, like a fold: it is never written, never sent with a press and
     * never emptied by one, and it can be typed into where nothing else can be changed. It is
     * kept here by the box's path, so a repaint of the list it narrows does not clear it.
     */
    createNarrowingBox(node, key) {
        const target = String(this.getParameterValue(node, 'narrows') || '').split('/').filter(Boolean)
        const by = String(this.getParameterValue(node, 'by') || '')
            .split(',').map(s => s.trim()).filter(Boolean)
        let narrowing = this._narrowings.get(key)
        if (!narrowing) {
            const starting = this.getNodeValue(node)
            narrowing = { text: starting === null || starting === undefined ? '' : String(starting) }
            this._narrowings.set(key, narrowing)
        }
        // The document may have been reloaded with the box saying something else.
        Object.assign(narrowing, {
            target,
            by,
            picks: !!this.getParameterValue(node, 'vocabulary'),
            branch: [true, 'true'].includes(this.getParameterValue(node, 'branch')),
        })
        // Applied after this returns, when the list it narrows is on the page too.
        setTimeout(() => this.applyFilters(), 0)

        if (narrowing.picks) {
            return this.createTagsElement(node, {
                read: () => narrowing.text,
                write: (text) => { narrowing.text = text; this.applyFilters() },
                view: true,
            })
        }

        const container = document.createElement('div')
        container.className = 'overseer-field textbox-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const input = document.createElement('input')
        input.type = 'text'
        input.className = 'textbox-input'
        const placeholder = this.getParameterValue(node, 'placeholder')
        if (placeholder) input.placeholder = String(placeholder)
        input.value = narrowing.text
        // On input, not on blur: the point of typing into it is watching the list shrink.
        input.addEventListener('input', () => { narrowing.text = input.value; this.applyFilters() })
        container.appendChild(input)

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// A textbox saying `view="secret"`.
    isSecretBox(node) {
        return !!node && String(node.node_type || node.type || '').toLowerCase() === 'textbox'
            && this.shownAs(node) === 'secret'
    }

    /// Everything typed, as a press sends it: each path once, in the one spelling the door takes.
    /// Never what a secret box holds.
    typedText() {
        const out = []
        for (const [key, text] of this._typed) {
            if (this._secret.has(key)) continue
            try { out.push({ node_path: JSON.parse(key), value: { String: text } }) } catch (_) { /* not a path */ }
        }
        return out
    }

    /// Forget what was typed, for a document that is not this one.
    forgetTypedText() {
        this._typed = new Map()
        this._secret = new Set()
        this._narrowings = new Map()
    }

    /// Put the boxes a press copied from back to what they start with.
    emptyTextboxes(paths) {
        for (const path of paths || []) {
            if (!Array.isArray(path)) continue
            this._typed.delete(JSON.stringify(path))
            try { this.rerenderSubtree(this.app.currentDocument, path) } catch (_) { /* repainted with the rest */ }
        }
    }

    /// Show the sentence a refused press gave beside what was pressed, or with no sentence take
    /// away the one shown. Only one at a time: another press, or anything typed, means the person
    /// has moved on from it.
    sayRefused(element, sentence) {
        for (const shown of this.scopedAll('.overseer-refusal')) shown.remove()
        if (typeof sentence !== 'string' || !element || !element.isConnected) return
        const note = document.createElement('div')
        note.className = 'overseer-refusal'
        note.setAttribute('role', 'alert')
        note.textContent = sentence
        element.insertAdjacentElement('afterend', note)
    }

    createTextElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field text-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
        const value = document.createElement('div')
        value.className = 'field-value text-content'
        
    // Check if markdown is enabled for this text field. Default to true when not specified.
    const markdownParam = this.getParameterValue(node, 'markdown')
    const isMarkdownEnabled = (markdownParam === undefined || markdownParam === null) ? true : markdownParam === true
        const textContent = this.shownText(node) ?? (this.getNodeValue(node) || '')
        
        if (isMarkdownEnabled) {
            // Use markdown rendering
            value.innerHTML = this.renderMarkdown(textContent, node)
            value.classList.add('markdown-enabled')
            this.wakeControls(value, node)
        } else {
            // Plain text with line breaks preserved
            this.setTextWithIcons(value, textContent, node)
            value.style.whiteSpace = 'pre-wrap'
        }
        
        value.addEventListener('ov-audio-request', (e) => {
            const player = e.target && e.target.closest ? e.target.closest('.ov-audio[data-audio-index]') : null
            if (player) this.askForTranscription(value, node, player, Boolean(e.detail && e.detail.wanted))
        })

        // A task's box, or a selector's or a vote's option, is the control's alone: the press does
        // not reach the entry the text is in.
        value.addEventListener('click', (e) => {
            const control = e.target && e.target.closest ? e.target.closest('.ov-task, .ov-choice, .ov-vote') : null
            if (!control || !value.contains(control)) return
            e.preventDefault()
            e.stopPropagation()
            if (!control.disabled) this.pressTextControl(value, node, control)
        })

        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', (e) => {
            // Two quick clicks on a vote are two votes, not a wish to edit the text.
            if (e && e.target && e.target.closest && e.target.closest('.ov-task, .ov-choice, .ov-vote')) return
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            const hasFormula = node?.parameters && typeof node.parameters.value === 'object' && node.parameters.value?.Formula !== undefined
            if (hasFormula) {
                // Always use formula editor when a formula exists
                this.makeFieldEditable(value, node, true)
                return
            }
            if (isMarkdownEnabled) {
                this.makeMarkdownFieldEditable(value, node)
            } else {
                this.makeFieldEditable(value, node, true)
            }
        })
        
        container.appendChild(value)
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// `mark (type="grip")`: something drawn for the eye and the hand, with no value of its own.
    /// A grip is what an entry of a movable list, or a board card, is always dragged by. A type
    /// this page does not know draws an empty element, so a document written for a later page
    /// shows nothing here rather than something wrong.
    ///
    /// `mark (type="separator")` is a line. It runs across the way its parent lays things out -
    /// down a row, along a column - unless its own `layout` says which way; the resolver works
    /// that out as it does for a field's label. How it is drawn is the theme's `separator` key.
    createMarkElement(node) {
        const element = document.createElement('span')
        const type = String(this.getParameterValue(node, 'type') ?? '').trim().toLowerCase()
        element.className = 'overseer-mark'
        if (type) element.dataset.mark = type
        if (type === 'grip') {
            element.classList.add('mark-grip')
            element.appendChild(this.createIconElement('grip-vertical'))
        } else if (type === 'separator') {
            const said = String(this.getParameterValue(node, 'layout') ?? '').toLowerCase()
            const along = said === 'horizontal' || said === 'vertical'
                ? said
                : (this.getParameterValue(node, '_label_layout') === 'horizontal' ? 'horizontal' : 'vertical')
            element.classList.add('mark-separator', `separator-${along}`)
        }
        this.applyLayoutStyles(element, node)
        this.applyNodeStyles(element, node)
        return element
    }

    /// `audio memo (label="Voice memo") = "sounds/memo.webm"`: a sound beside the document, drawn
    /// as a small player. Its label heads it; one refused or missing is a player that cannot play.
    createAudioElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field audio-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const file = String(this.getNodeValue(node) ?? '').trim()
        const beside = audioBeside(file)
        const url = beside ? this.drawingHere(() => documentAudioAddress(file)) : null
        const name = labelText ? textWithoutIcons(labelText) : (node.name || '')
        container.insertAdjacentHTML('beforeend', audioPlayerHtml(beside ? file : '', name, url))
        this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// `image photo (width=50%) = "images/plate.jpg"`: a raster image beside the document, drawn
    /// as large as the node is given room for. Its label, if it has one, is its alt text and
    /// heads it; otherwise its name is the alt text. One that is refused or missing is an empty space.
    createImageElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field image-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const img = document.createElement('img')
        img.className = 'image-content'
        img.alt = labelText ? textWithoutIcons(labelText) : (node.name || '')
        const file = String(this.getNodeValue(node) ?? '').trim()
        if (imageBeside(file)) {
            img.dataset.imageFile = file
            const url = this.drawingHere(() => documentImageAddress(file))
            if (url !== undefined) showDocumentImage(img, url)
        } else {
            img.classList.add('image-missing')
        }
        const params = node.parameters || {}
        if (params.width) img.style.width = '100%'
        if (params.height) img.style.height = '100%'
        container.appendChild(img)
        this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    createNumberElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field number-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        // Support precision, prefix, suffix formatting for numeric nodes
        const rawVal = this.getNodeValue(node)
        const pref = this.getParameterValue(node, 'prefix') || ''
        const suf = this.getParameterValue(node, 'suffix') || ''
        const precRaw = this.getParameterValue(node, 'precision')
        // `format="trim"` makes `precision` a limit rather than a width: two portions of
        // something reads as "2", one and a half as "1.5". A count is not a measurement, and
        // writing it "2.00" says a precision nobody claimed.
        const numberFormat = (this.getParameterValue(node, 'format') || '').toString().toLowerCase()
        const fmtNumber = (v) => {
            if (v === null || v === undefined) return ''
            if (typeof v === 'string') {
                const t = v.trim()
                if (t === '') return ''
                // treat literal "Null" as empty
                if (t.toLowerCase() === 'null') return ''
            }
            // Try to coerce to number when possible
            let n = (typeof v === 'number') ? v : Number(v)
            if (!isNaN(n)) {
                const p = (precRaw === null || precRaw === undefined) ? undefined : parseInt(precRaw, 10)
                if (!isNaN(p) && p >= 0) {
                    const fixed = n.toFixed(p)
                    if (numberFormat === 'trim' && fixed.includes('.')) {
                        // The zeros, and the point if nothing is left after it.
                        return fixed.replace(/0+$/, '').replace(/\.$/, '')
                    }
                    return fixed
                }
                // No precision specified; render integers without decimals
                if (Number.isInteger(n)) return String(n)
                return String(n)
            }
            // Fallback to string
            return String(v)
        }
        const shown = this.shownText(node)
        value.textContent = shown !== null ? shown : `${pref}${fmtNumber(rawVal)}${suf}`
        
        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', () => {
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            this.makeFieldEditable(value, node)
        })
        
        container.appendChild(value)

        // `view="progress"` draws the number as a bar. The figure stays in the page, hidden: it
        // is what editing opens on and what every repaint after a change writes to, so the bar
        // only has to be redrawn beside it rather than taught to every one of those paths.
        if (this.isProgressBar(node)) {
            container.classList.add('progress-field')
            value.classList.add('progress-figure')
            const track = document.createElement('div')
            track.className = 'progress-track'
            track.setAttribute('role', 'progressbar')
            const fill = document.createElement('div')
            fill.className = 'progress-fill'
            track.appendChild(fill)
            track.addEventListener('dblclick', () => value.dispatchEvent(new MouseEvent('dblclick')))
            container.appendChild(track)
        }
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
        
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        if (this.isProgressBar(node)) this.paintProgress(container, node)
        return container
    }

    isProgressBar(node) {
        return String(this.getParameterValue(node, 'view') || '').toLowerCase() === 'progress'
    }

    /// Draw a progress field's bar for the node's value: full at `limit=`, which is 1 for a
    /// float, a share, and 100 for an int, a percentage.
    ///
    /// Only a `layout` the field states itself turns the bar upright. The one the resolver works
    /// out from the nesting says where a label goes, and following it would stand every bar in
    /// a horizontal row on its end.
    paintProgress(container, node) {
        const track = container.querySelector(':scope > .progress-track')
        const fill = track && track.querySelector('.progress-fill')
        if (!fill) return
        const type = String(node.node_type || node.type || '').toLowerCase()
        const stated = Number(this.getParameterValue(node, 'limit'))
        const limit = Number.isFinite(stated) && stated > 0 ? stated : (type === 'float' ? 1 : 100)
        const amount = Number(this.getNodeValue(node))
        const share = Number.isFinite(amount) ? Math.min(1, Math.max(0, amount / limit)) : 0
        const upright = String(this.getParameterValue(node, 'layout') || '').toLowerCase() === 'vertical'
        container.classList.toggle('progress-vertical', upright)
        // A bar lying across a field that states its height is that thick, edge to edge - a thin
        // line along the bottom of a card - rather than the usual bar in the middle of a taller box.
        const thick = !upright && this.getParameterValue(node, 'height') != null
        track.style.height = thick ? '100%' : ''
        track.style.margin = thick ? '0' : ''
        fill.style.width = upright ? '' : `${share * 100}%`
        fill.style.height = upright ? `${share * 100}%` : ''
        const colour = this.getParameterValue(node, 'color')
        fill.style.background = colour ? this.convertColorValue(colour) : ''
        track.setAttribute('aria-valuemin', '0')
        track.setAttribute('aria-valuemax', String(limit))
        track.setAttribute('aria-valuenow', Number.isFinite(amount) ? String(amount) : '0')
        // A hover text that reads the value - "40% done" - is worked out again with it.
        const saying = this.hoverTextFor(node, container.querySelector(':scope > label'))
        if (saying) container.dataset.hoverText = saying
        else delete container.dataset.hoverText
        container._hoverNode = node
    }

    createDateElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field date-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        this.setTextWithIcons(value, this.shownText(node) ?? (this.getNodeValue(node) || ''), node)
        
        container.appendChild(value)
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
        
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    createTimestampElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field date-field'

        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

    const value = document.createElement('span')
    value.className = 'field-value'
        container.appendChild(value)

        // `format="elapsed"` or `"remaining"` draws the time as a running duration, in the clock
        // style `clock=` names. The old `mode=` said the same, with the style in `format=`; it is
        // read on while it is reported, so a document written with it draws as it did.
        const said = (name) => (this.getParameterValue(node, name) || '').toString().toLowerCase()
        const format = said('format')
        const relative = format === 'elapsed' || format === 'remaining'
        const mode = relative ? format : said('mode')
        const fmt = said('clock') || (relative ? '' : format)

        // Helper to extract a raw RFC3339 timestamp string from node
        const extractTs = () => {
            const params = node.parameters || {}
            const pick = (x) => {
                if (!x) return null
                if (typeof x === 'string') return x
                if (typeof x === 'object') {
                    if (x.Timestamp !== undefined) return x.Timestamp
                    if (x.String !== undefined) return x.String
                    if (x.Date !== undefined) return `${x.Date}T00:00:00Z`
                }
                return null
            }
            // Prefer computed value when available
            if (params._computed_value !== undefined) {
                const v = params._computed_value
                const picked = pick(v)
                if (picked) return picked
            }
            if (params.value !== undefined) {
                const picked = pick(params.value)
                if (picked) return picked
            }
            return null
        }

        // Relative formatter borrowed from timer
        const formatRelative = (ms) => {
            const timerFormat = fmt
            const sign = ms >= 0 ? 1 : -1
            const absMs = Math.abs(ms)
            if (absMs <= 0) return timerFormat === 'seconds' ? '0' : '00:00'
            const totalSec = Math.ceil(absMs / 1000)
            const days = Math.floor(totalSec / 86400)
            const hrsTotal = Math.floor(totalSec / 3600)
            const hrs = Math.floor((totalSec % 86400) / 3600)
            const mins = Math.floor((totalSec % 3600) / 60)
            const secs = totalSec % 60
            const prefix = sign < 0 ? '-' : ''
            switch (timerFormat) {
                case 'seconds':
                    return prefix + String(totalSec)
                case 'hh:mm:ss':
                    return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                case 'mm:ss':
                case '':
                    if (days > 0) return prefix + `${days}d ${hrs}h ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    if (hrsTotal > 0) return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    return prefix + `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                case 'long':
                    return prefix + (days > 0
                        ? `${days} day${days>1?'s':''} ${hrs} hour${hrs!==1?'s':''} ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                        : (hrsTotal > 0
                            ? `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                            : `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`))
                default:
                    if (days > 0) return prefix + `${days}d ${hrs}h ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    if (hrsTotal > 0) return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    return prefix + `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
            }
        }

        let intervalId = null
        const shown = this.shownText(node)
        const update = () => {
            if (shown !== null) { value.textContent = shown; return }
            const ts = extractTs()
            if (!ts) { value.textContent = '\u2014'; return }
            if (!mode) {
                // Absolute formatting
                value.textContent = this.formatTimestampValue(node, ts) || ''
                return
            }
            const due = Date.parse(ts)
            if (isNaN(due)) { value.textContent = '\u2014'; return }
            if (mode === 'elapsed') {
                value.textContent = formatRelative(Date.now() - due)
            } else if (mode === 'remaining') {
                value.textContent = formatRelative(due - Date.now())
            } else {
                value.textContent = this.formatTimestampValue(node, ts) || ''
            }
        }
        update()
        if (shown === null && (mode === 'elapsed' || mode === 'remaining')) {
            intervalId = this._registerInterval(setInterval(update, 1000))
        }

    this.applyLayoutStyles(container, node)
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }


    createBooleanElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field boolean-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        // Through the accessor, like everywhere else: the parameter arrives as
        // { String: "Irregular" }, and setting that as text gives "[object Object]".
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
        const checkbox = document.createElement('input')
        checkbox.type = 'checkbox'
        checkbox.checked = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
        this.drawInKindLook(checkbox)

        container.appendChild(checkbox)

        // Handle changes (respect mutability)
        checkbox.addEventListener('change', () => {
            const mode = this.getEffectiveMutableMode(node, checkbox)
            if (mode === 'false') {
                // Revert UI toggle to the current node value
                const current = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
                if (checkbox.checked !== current) checkbox.checked = current
                return
            }
            if (mode === 'guarded') { try { checkbox.setAttribute('data-guarded-edit','1') } catch(_) {} }
            const was = this.getNodeValue(node)
            this.updateNodeValue(node, checkbox.checked)
            if (mode !== 'guarded' && this.sendTickWithHandlers(node, container, checkbox.checked, ['change'])) return
            if (this.app && this.app.markDocumentModified) {
                this.app.markDocumentModified()
            }
            if (this.app && this.app.reevaluateDocumentSelective) {
                // Try to determine field path for selective update
                try {
                    const fieldPath = this.buildNodePath(container).join('/')
                    // With the value, or the save writes text that never saw this - see the
                    // note in `createTagsElement`, which had the same fault.
                    this.app.reevaluateDocumentSelective(
                        [fieldPath],
                        [{ path: fieldPath, oldValue: was, newValue: checkbox.checked }]
                    )
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                    this.app.reevaluateDocumentSelective([])
                }
            }
            // Mark guarded flag on target if applicable so serializer may skip it
            try {
                if (mode === 'guarded') {
                    const fieldPath = this.buildNodePath(container).join('/')
                    const target = this.findNodeByPath(this.app.currentDocument, fieldPath.split('/'))
                    if (target) {
                        if (!target.parameters) target.parameters = {}
                        target.parameters._guarded_edit = { Boolean: true }
                    }
                    try { checkbox.removeAttribute('data-guarded-edit') } catch(_) {}
                }
            } catch(_) { /* best-effort */ }
        })
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * An icon as `<icon=...>` names it: from the library the build ships in `/icons`, drawn in
     * the colour of the text around it (see `.icon` in styles.css), or an SVG beside the document,
     * drawn in its own colours - either in the colour a `color=` after it gives instead. A name
     * the library cannot have, a path the document may not reach, or a quote that would end the
     * address draws an empty slot, as a name the library does not have does.
     */
    createIconElement(name) {
        const span = document.createElement('span')
        span.className = 'icon'
        span.setAttribute('aria-hidden', 'true')
        for (const [attr, value] of Object.entries(this.drawingHere(() => iconAttributes(name)))) span.setAttribute(attr, value)
        return span
    }

    /**
     * Draws a document's text into `el`, with an icon for each `<icon=name>` in it. Everything
     * else stays text - nodes are appended, never parsed as HTML - and text with no icon is set
     * as `textContent`, as it always was. The text as written is kept in `data-text`, because
     * what the element then holds as `textContent` has lost the icons' names.
     *
     * A `<#key>` in it is a chip, named and coloured by the vocabulary `node` reaches - see
     * `inlineChip`. Without a node it is still a chip, of the key alone.
     */
    setTextWithIcons(el, text, node = null) {
        const s = text == null ? '' : String(text)
        if (s.indexOf('<icon=') === -1 && !MAY_HOLD_A_CHIP.test(s)) {
            el.textContent = s
            if (el.dataset && el.dataset.text !== undefined) delete el.dataset.text
            return el
        }
        el.textContent = ''
        let last = 0
        const marks = [...s.matchAll(ICON_IN_TEXT), ...s.matchAll(CHIP_IN_TEXT)].sort((a, b) => a.index - b.index)
        for (const m of marks) {
            if (m.index < last) continue
            if (m.index > last) el.appendChild(document.createTextNode(s.slice(last, m.index)))
            el.appendChild(m[0].startsWith('<icon=') ? this.createIconElement(m[1]) : this.inlineChip(m[2], node, m[1]))
            last = m.index + m[0].length
        }
        if (last < s.length) el.appendChild(document.createTextNode(s.slice(last)))
        el.dataset.text = s
        return el
    }

    /**
     * Draws a vocabulary entry's name into a chip, as inline markdown - see `nameHtml`. It is
     * held in one span: the chip lays its parts out with a gap between, and a name coloured
     * letter by letter is one word. A name with no markup is drawn as `setTextWithIcons` draws
     * it, and either way `data-text` keeps the name as written.
     */
    setChipName(el, text) {
        const s = text == null ? '' : String(text)
        if (!NAME_MARKUP.test(s)) return this.setTextWithIcons(el, s)
        const held = document.createElement('span')
        held.className = 'chip-name'
        held.innerHTML = this.drawChipsInHtml(this.drawingHere(() => nameHtml(s)), null)
        el.textContent = ''
        el.appendChild(held)
        el.dataset.text = s
        return el
    }

    /// What an element drawn by `setTextWithIcons` says, as written.
    textOf(el) {
        if (!el) return ''
        return el.dataset && el.dataset.text !== undefined ? el.dataset.text : String(el.textContent ?? '')
    }

    createButtonElement(node) {
        const button = document.createElement('button')
        button.className = 'overseer-button'
        // Support icon-only or icon+label buttons
        const icon = (this.getParameterValue(node, 'icon') || '').toString().trim()
        const labelText = this.getParameterValue(node, 'label')
        const labelSays = textWithoutIcons(labelText ?? '').trim()
        // What an icon-only button goes by, having no words of its own to show.
        let named = ''
        if (!icon && labelSays === '' && labelText && String(labelText).indexOf('<icon=') !== -1) {
            // A label of icons alone is the long way of saying `icon=`, and is drawn the same.
            button.classList.add('icon-button')
            this.setTextWithIcons(button, labelText)
            if (node.name) named = String(node.name)
        } else if (icon && (!labelText || String(labelText).trim() === '')) {
            // Icon-only button
            button.classList.add('icon-button')
            button.appendChild(this.createIconElement(icon))
            named = String(node.name || icon)
        } else {
            // Label (and optional leading icon)
            if (icon) {
                const span = this.createIconElement(icon)
                // small spacing between icon and text
                span.style.marginRight = '6px'
                button.appendChild(span)
            }
            const labelSpan = document.createElement('span')
            labelSpan.className = 'overseer-button-label'
            // Button label comes from explicit 'label' parameter; do not use node name
            this.setTextWithIcons(labelSpan, labelText ? String(labelText) : '')
            button.appendChild(labelSpan)
        }
        this.labelButtonForHover(button, node, named || labelSays, named)
        // Guard: ensure no internal children (like event handlers/actions) are appended
        // If any children exist, they are non-visual and handled by emitEvent only
        // We intentionally do not render node.children for buttons
        // Wire to backend actions on click (path is read from dataset set by renderNode)
        const tap = async () => {
            try {
                await this.emitEvent(node, button, 'click')
            } catch (err) {
                console.warn('Action execution failed:', err)
            }
        }
        // Before the click listener, so that the click ending a hold never reaches it.
        this.listenForHold(button, node, { onTap: tap })
        button.addEventListener('click', tap)
    // Honor explicit margin/padding on buttons (do not apply container defaults)
    this.applyLayoutStyles(button, node)
    this.applyNodeStyles(button, node)
        this.markFoldButton(button, node)
        this.drawInKindLook(button)
        return button
    }

    /// What a button says on hover: its `hover-text`, or the nearest `context hover-text`, with
    /// `true` saying its label - or, on an icon-only button, the name it goes by. The browser's
    /// own title says that name only where nothing else does, so the two never show together; a
    /// screen reader is given the name either way.
    labelButtonForHover(button, node, label, named) {
        if (named) button.setAttribute('aria-label', named)
        if (this.sayOnHover(button, node, label)) button.removeAttribute('title')
        else if (named) button.title = named
    }

    /// The path of the div a button opens - by `toggle_fold` or `unfold` in its `on click` - found
    /// from the button's own drawn path the way the server finds an action's: `..` up a level,
    /// wrappers taking no step of their own. Null for a button that opens no div.
    foldTargetOf(node) {
        const own = node && node.__overseer_path
        if (!Array.isArray(own) || !Array.isArray(node.children)) return null
        const click = node.children.find((c) => String(c?.name || '').toLowerCase() === 'click')
        // Looked for inside an `if` or an `each` too: a button that opens its div only when
        // something holds is still the button that opens it.
        const find = (actions) => {
            for (const c of actions || []) {
                const kind = String(c?.node_type || c?.type || c?.name || '').toLowerCase()
                if (kind === 'toggle_fold' || kind === 'unfold') return c
                if (kind === 'if' || kind === 'each') {
                    const inside = find(c.children)
                    if (inside) return inside
                }
            }
            return null
        }
        const action = find(click?.children)
        const said = action ? this.getParameterValue(action, 'path') : null
        return this.foldPathFrom(own, said)
    }

    /// Where a fold's `path` leads from the drawn path of the node it is said in.
    foldPathFrom(own, said) {
        if (!Array.isArray(own) || typeof said !== 'string' || said.trim() === '') return null
        const at = said.trim().startsWith('/') ? [] : own.slice()
        for (const segment of said.trim().split('/')) {
            const step = segment.trim()
            if (step === '' || step === '.') continue
            if (step === '..') {
                if (at.length === 0) return null
                at.pop()
            } else {
                at.push(step)
            }
        }
        return at.length > 0 ? at : null
    }

    /// The folds and narrowings a press makes when they are all it does: every action of its
    /// `on <event>` a `fold`, `unfold` or `toggle_fold` with a written-out `path` to a foldable
    /// div that is drawn, or a `narrow` of a box that is drawn to a value the page can read - see
    /// `localNarrowingOf`. Null for any other press - one that sets something too, decides with an
    /// `if`, or names its div by a formula - which the server has to work out.
    localFoldsOf(node, eventName, own) {
        const kids = node && Array.isArray(node.children) ? node.children : []
        const handler = kids.find((c) => c && (c.node_type || c.type) === 'on' && c.name === eventName)
        const actions = handler && Array.isArray(handler.children) ? handler.children : []
        if (actions.length === 0) return null
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return null
        const folds = []
        for (const action of actions) {
            const how = String(action?.node_type || action?.type || '').toLowerCase()
            if (how === 'narrow') {
                const narrowing = this.localNarrowingOf(node, action, own)
                if (!narrowing) return null
                folds.push(narrowing)
                continue
            }
            if (how !== 'fold' && how !== 'unfold' && how !== 'toggle_fold') return null
            const said = action.parameters && action.parameters.path
            const literal = typeof said === 'string' ? said
                : said && typeof said === 'object' && typeof said.String === 'string' ? said.String
                : null
            const path = this.foldPathFrom(own, literal)
            const div = path ? this.findNodeByPath(doc, path) : null
            if (!div || !this.isFoldable(div)) return null
            folds.push({ div, path, how })
        }
        return folds
    }

    /// A `narrow` the page can do without asking: its `path` written out to a box that narrows a
    /// list, and its value written out too, or a field of the node pressed - `$(./handle)` on an
    /// entry, which is how a row picks itself. Null for anything else, which the server works out.
    localNarrowingOf(node, action, own) {
        const literal = (said) => typeof said === 'string' ? said
            : said && typeof said === 'object' && typeof said.String === 'string' ? said.String
            : null
        const at = this.foldPathFrom(own, literal(action.parameters && action.parameters.path))
        const doc = this.app && this.app.currentDocument
        const box = at && doc ? this.findNodeByPath(doc, at) : null
        if (!box || String(box.node_type || box.type || '').toLowerCase() !== 'textbox') return null
        if (!this.getParameterValue(box, 'narrows')) return null
        const said = action.parameters && action.parameters.value
        let value = literal(said)
        if (value === null && said && typeof said === 'object' && typeof said.Formula === 'string') {
            const name = /^\s*(?:\$\(\s*)?(?:\.\/)?([A-Za-z_][\w]*)\s*\)?\s*$/.exec(said.Formula)
            const field = name ? this.entryField(node, name[1]) : null
            const held = field ? this.getNodeValue(field) : undefined
            if (held === undefined) return null
            value = held === null ? '' : String(held)
        }
        if (value === null) return null
        return { narrow: JSON.stringify(Array.isArray(box.__overseer_path) ? box.__overseer_path : at), value }
    }

    /// Put a value in a box that narrows a list, by the key it is kept under, and narrow the list
    /// by it. A box given what it holds already lets go of it instead, so a second tap on the row
    /// that picked it shows the whole list again.
    narrowTo(key, value) {
        const wanted = String(value ?? '').trim()
        let narrowing = this._narrowings.get(key)
        if (!narrowing) {
            narrowing = { text: '', target: [], by: [] }
            this._narrowings.set(key, narrowing)
        }
        narrowing.text = String(narrowing.text || '').trim() === wanted ? '' : wanted
        try {
            const path = JSON.parse(key)
            if (Array.isArray(path) && path.length > 0) this.rerenderSubtree(this.app.currentDocument, path)
        } catch (_) { /* drawn again with the rest */ }
        this.applyFilters()
    }

    /**
     * The operations a press asked the host for - `call` - in order, once its answer is on screen.
     *
     * Not waited for: an operation may take a round trip of its own, or go to another page, and
     * the press it came from is over. Each one's answer, or its failure, goes into its `into`
     * field as though typed there - a guarded field, so the viewer's and never written - and a
     * failure with no field is said on the status line.
     */
    runCalls(calls) {
        if (!Array.isArray(calls) || calls.length === 0 || !this.app) return Promise.resolve()
        // A pane's calls are the page's to run: `undo` and `keep` mean the document open beside it.
        const app = this.app.host || this.app
        return (async () => {
            for (const call of calls) {
                const secrets = []
                const { answer, failed } = await runCall(this.withSecrets(call, secrets), app)
                if (secrets.length > 0) this.emptyTextboxes(secrets)
                if (call.into && answer !== null && this.writeCallAnswer(call.into, answer)) continue
                if (failed) {
                    try { app.setStatus && app.setStatus(answer, '', 'error') } catch (_) { /* said in the console */ }
                } else if (call.name === 'copy' && answer) {
                    // A clipboard shows nothing of what went onto it, so the page says it did.
                    try { app.setStatus && app.setStatus(answer, '', 'info') } catch (_) { /* copied all the same */ }
                }
            }
        })()
    }

    /// The call with each secret box it names, `{secret: {address, path}}`, given what is typed
    /// into it - read here, so that it goes from the box to the operation and nowhere else. The
    /// boxes' paths go into `used`, to be emptied once the operation has run, whatever it said.
    withSecrets(call, used) {
        const args = call && call.args
        if (!args || typeof args !== 'object') return call
        const doc = this.app && this.app.currentDocument
        const out = {}
        for (const [name, value] of Object.entries(args)) {
            const secret = value && typeof value === 'object' ? value.secret : undefined
            if (!secret || typeof secret !== 'object') {
                out[name] = value
                continue
            }
            let node = null
            let level = doc
            for (const index of Array.isArray(secret.path) ? secret.path : []) {
                node = Array.isArray(level) ? level[index] : null
                if (!node) break
                level = node.children
            }
            const at = node && this.isSecretBox(node) && Array.isArray(node.__overseer_path) ? node.__overseer_path : null
            const typed = at ? this._typed.get(JSON.stringify(at)) : undefined
            out[name] = typed === undefined ? '' : typed
            if (at) used.push(at)
        }
        return { ...call, args: out }
    }

    /// What an operation answered, into the field its call named, found by the child indices
    /// the answer to the press gave. False when the document no longer has that field.
    writeCallAnswer(into, value) {
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc) || !Array.isArray(into.path) || into.path.length === 0) return false
        let node = null
        let parent = null
        let worked = []
        let level = doc
        for (const index of into.path) {
            node = level && level[index]
            if (!node) return false
            // Worked out as it goes, as a draft's is: a field in a part hidden while it is empty
            // - where an answer usually goes - has not been drawn, and carries no drawn path.
            worked = parent ? this.childPathFor(parent, node, worked) : [node.name || node.node_type || node.type || `root_${index}`]
            parent = node
            level = Array.isArray(node.children) ? node.children : []
        }
        const at = Array.isArray(node.__overseer_path) && node.__overseer_path.length ? node.__overseer_path : worked
        if (!Array.isArray(at) || at.length === 0) return false
        const before = this.getNodeValue(node)
        this.updateNodeValue(node, value)
        // Drawn now, as typing draws what was typed: the answer to the write says what the page
        // already holds, so nothing in it would draw the field again.
        try { this.rerenderSubtree(doc, at) } catch (_) { /* drawn with the next change */ }
        const joined = at.join('/')
        try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
        Promise.resolve(this.app.reevaluateDocumentSelective(
            [joined], [{ path: joined, oldValue: before, newValue: value }]
        )).catch(() => {})
        return true
    }

    /// The narrowings a press asked for - `narrow` - found by the child indices the answer names,
    /// as its folds are.
    applyNarrowings(narrowings) {
        if (!Array.isArray(narrowings) || narrowings.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return
        for (const one of narrowings) {
            if (!one || !Array.isArray(one.path) || one.path.length === 0) continue
            let level = doc
            let node = null
            for (const index of one.path) {
                node = level && level[index]
                if (!node) break
                level = Array.isArray(node.children) ? node.children : []
            }
            const path = node && Array.isArray(node.__overseer_path)
                ? node.__overseer_path
                : String(one.address || '').split('/').filter(Boolean)
            if (path.length > 0) this.narrowTo(JSON.stringify(path), one.value)
        }
    }

    /// A button that opens a div is drawn pressed while the div is open, so the row says which
    /// of its sections are showing. Kept on the button, and brought up to date by `setFolded`,
    /// which redraws only the div - not the row the button sits in.
    markFoldButton(button, node) {
        const target = this.foldTargetOf(node)
        if (!target) return
        button.__overseerFoldTarget = target
        button.classList.add('overseer-fold-button')
        this.showFoldPressed(button)
    }

    showFoldPressed(button) {
        try {
            const target = button.__overseerFoldTarget
            const doc = this.app && this.app.currentDocument
            const div = Array.isArray(doc) && target ? this.findNodeByPath(doc, target) : null
            if (!div || !this.isFoldable(div)) {
                button.classList.remove('toggled')
                button.removeAttribute('aria-pressed')
                return
            }
            const open = !this.isFolded(div, target)
            button.classList.toggle('toggled', open)
            button.setAttribute('aria-pressed', open ? 'true' : 'false')
        } catch (_) { /* drawn unpressed */ }
    }

    createCheckboxElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field checkbox-field'

        const checkbox = document.createElement('input')
        checkbox.type = 'checkbox'
        checkbox.checked = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
        this.drawInKindLook(checkbox)

        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            label.appendChild(checkbox)
            const words = document.createElement('span')
            label.appendChild(this.setTextWithIcons(words, labelText))
            container.appendChild(label)
        } else {
            // Just the checkbox without any label for unnamed or internal checkboxes
            container.appendChild(checkbox)
        }

        // Handle checkbox changes (respect mutability). `toggle`, `check` and `uncheck` are old
        // spellings of `change`, sent only by this old type, still run while a document using
        // them is told so - see `spellings.rs`; they go when its rows for them do.
        checkbox.addEventListener('change', async () => {
            const mode = this.getEffectiveMutableMode(node, checkbox)
            if (mode === 'false') {
                // Revert UI toggle to the current node value
                const current = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
                if (checkbox.checked !== current) checkbox.checked = current
                return
            }
            if (mode === 'guarded') { try { checkbox.setAttribute('data-guarded-edit','1') } catch(_) {} }
            if (DEBUG_MODE) console.log('Checkbox changed:', node.name, checkbox.checked)
            const was = this.getNodeValue(node)
            this.updateNodeValue(node, checkbox.checked)
            const ticked = ['toggle', checkbox.checked ? 'check' : 'uncheck', 'change']
            if (mode !== 'guarded' && this.sendTickWithHandlers(node, container, checkbox.checked, ticked)) return

            // Mark document as modified
            if (this.app && this.app.markDocumentModified) {
                this.app.markDocumentModified()
            }
            // Trigger reevaluation so formulas/computed params refresh
            if (this.app && this.app.reevaluateDocumentSelective) {
                // Try to determine field path for selective update
                try {
                    const fieldPath = this.buildNodePath(container).join('/')
                    // With the value - see the note in `createTagsElement`.
                    this.app.reevaluateDocumentSelective(
                        [fieldPath],
                        [{ path: fieldPath, oldValue: was, newValue: checkbox.checked }]
                    )
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                    this.app.reevaluateDocumentSelective([])
                }
            }
            // Determine which events are defined to avoid unnecessary backend calls
            const hasHandler = (evt) => Array.isArray(node.children) && node.children.some(c => (c.name||'').toLowerCase() === evt)
            const eventsToEmit = ['toggle']
            if (checkbox.checked) eventsToEmit.push('check')
            else eventsToEmit.push('uncheck')
            for (const evt of eventsToEmit) {
                if (hasHandler(evt)) {
                    try { await this.emitEvent(node, checkbox, evt) } catch(_) {}
                }
            }
            // Also keep legacy 'change' if present
            if (hasHandler('change')) {
                try { await this.emitEvent(node, checkbox, 'change') } catch(_) {}
            }
            // Mark guarded flag on target if applicable so serializer may skip it
            try {
                if (mode === 'guarded') {
                    const fieldPath = this.buildNodePath(container).join('/')
                    const target = this.findNodeByPath(this.app.currentDocument, fieldPath.split('/'))
                    if (target) {
                        if (!target.parameters) target.parameters = {}
                        target.parameters._guarded_edit = { Boolean: true }
                    }
                    try { checkbox.removeAttribute('data-guarded-edit') } catch(_) {}
                }
            } catch(_) { /* best-effort */ }
        })

    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    // The figures a bar or pie chart draws, in its plots' order: one for a plot of its own, and
    // one per entry for a plot reading a list, whose figures the resolver worked out into
    // `_computed_bars`. A figure the entry does not give falls back to the plot's own, so a
    // plot can give every bar one colour or one limit.
    chartFigures(plots) {
        const number = (plot, key) => {
            const raw = this.getParameterValue(plot, '_computed_' + key)
            return Number(raw !== undefined && raw !== null ? raw : this.getParameterValue(plot, key))
        }
        const figures = []
        // A chart is drawn on a canvas, which holds only text: a label's icons, such as a tag's
        // `<icon=bug> wrong`, are left out rather than printed as markup.
        const words = (v) => (v === undefined || v === null ? v : textWithoutIcons(v) || undefined)
        for (const plot of plots) {
            const suffix = (this.getParameterValue(plot, 'suffix') || '').toString()
            const own = words(this.getParameterValue(plot, 'label'))
            const plain = (v) => (typeof v === 'string' && v.trim().startsWith('|') ? undefined : v)
            const barsJson = this.getParameterValue(plot, '_computed_bars')
            if (barsJson) {
                let bars = []
                try { bars = JSON.parse(barsJson) } catch (_) { bars = [] }
                if (!Array.isArray(bars)) bars = []
                for (const bar of bars) {
                    figures.push({
                        amount: Number(bar.amount),
                        limit: Number(bar.limit),
                        label: words(bar.label) || plain(own) || plot.name,
                        color: bar.color || plain(this.getParameterValue(plot, 'color')),
                        suffix,
                    })
                }
                continue
            }
            figures.push({
                amount: number(plot, 'amount'),
                limit: number(plot, 'limit'),
                label: own || plot.name,
                color: this.getParameterValue(plot, 'color'),
                suffix,
            })
        }
        return figures
    }

    createChartElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-chart'
        // Placed above the chart, as any popup is where there is room, so it stays clear of the
        // chart's own tooltips for its points.
        this.sayOnHover(container, node, textWithoutIcons(this.getParameterValue(node, 'label') || ''),
            { fromContext: false })
        
        // Create canvas for Chart.js
        const canvas = document.createElement('canvas')
        container.appendChild(canvas)
        
        // Size handling - support width/height parameters.
        //
        // Through the css converter: `260px` reaches here as { Pixels: 260 }, which the size
        // parser below turns into "[object Object]" and quietly discards in favour of the
        // container's width. Percentages happen to arrive as strings, which is why charts sized
        // that way have always worked and ones sized in pixels never did.
        const asCss = (v) => (v === null || v === undefined ? v : this.convertCssSizeValue(v))
        const rawW = asCss(this.getParameterValue(node, 'width'))
        const rawH = asCss(this.getParameterValue(node, 'height'))
        const rawAR = this.getParameterValue(node, 'aspect-ratio')
        
        const parseAspectRatio = (v) => {
            if (v === null || v === undefined) return null
            if (typeof v === 'number') return v > 0 ? Number(v) : null
            const s = String(v).trim()
            if (!s) return null
            // Formats: "16:9", "4/3", "1.777", "1:1"
            if (s.includes(':') || s.includes('/')) {
                const sep = s.includes(':') ? ':' : '/'
                const [a, b] = s.split(sep)
                const na = parseFloat(a), nb = parseFloat(b)
                if (!isNaN(na) && !isNaN(nb) && nb > 0) return na / nb
                return null
            }
            const n = parseFloat(s)
            return isNaN(n) || n <= 0 ? null : n
        }
        
        const aspect = parseAspectRatio(rawAR) // width/height
        
        const parseDim = (raw, parentPx, fallback) => {
            if (raw === null || raw === undefined) return fallback
            if (typeof raw === 'number') return Math.max(10, Math.floor(raw))
            const s = String(raw).trim()
            if (s.endsWith('%')) {
                const p = parseFloat(s.slice(0, -1))
                if (!isNaN(p)) return Math.max(10, Math.floor((parentPx * p) / 100))
            }
            const n = parseInt(s, 10)
            return isNaN(n) ? fallback : Math.max(10, n)
        }
        
        let width = 400, height = 200
        
        const computeSize = () => {
            // Use the container's content box as the reference for percentage sizes
            const rect = container.getBoundingClientRect()
            const parentW = container.parentElement ? container.parentElement.clientWidth : 0
            const viewportW = Math.max(document.documentElement.clientWidth || 0, window.innerWidth || 0)
            const pw = Math.max(10, Math.floor(container.clientWidth || parentW || rect.width || viewportW || 0))
            const phMeasured = Math.max(0, Math.floor(container.clientHeight || rect.height || 0))
            
            width = parseDim(rawW, pw, pw || 400)
            const defaultH = aspect ? Math.max(10, Math.round(width / aspect)) : Math.max(200, Math.round(width * 0.5))
            
            // If height is %, but parent height is 0/unknown, fall back to aspect/default
            const isPercentH = typeof rawH === 'string' && rawH.trim().endsWith('%')
            if (rawH === null || rawH === undefined) {
                height = defaultH
            } else if (isPercentH && phMeasured <= 1) {
                height = defaultH
            } else {
                height = parseDim(rawH, phMeasured, defaultH)
            }
            
            // Cap width to container (avoid overflow on 100%) and enforce a sensible floor
            width = Math.max(50, Math.min(width, pw))
            // Only cap height if we have a measurable container height (non-zero)
            if (phMeasured > 1) height = Math.max(50, Math.min(height, phMeasured))
            else height = Math.max(50, height)
            
            // Set CSS size
            canvas.style.width = width + 'px'
            canvas.style.height = height + 'px'
        }
        
        computeSize()

        // A chart given a size in pixels keeps it. The stylesheet stretches a canvas to its
        // container, which is right for a chart that owns a row and wrong for one placed beside
        // other things: in a horizontal group the container has no width of its own, so it
        // collapses and takes the chart with it - a bordered box with nothing in it.
        const isPixelSize = (v) => v !== null && v !== undefined && !String(v).trim().endsWith('%')

        // A height in percent is a share of what the chart stands in - beside a list, the list's
        // height. The box takes the height and the canvas follows the box, lying over it, so the
        // drawing never holds the box open: a canvas in the flow would keep the row as tall as it
        // once was after the list beside it got shorter. In a row, whose height comes only from
        // its tallest member, a percentage never resolves, so there the stylesheet stretches the
        // chart to the row instead.
        const isPercent = (v) => v !== null && v !== undefined && String(v).trim().endsWith('%')
        if (isPercent(rawH)) container.classList.add('fills')

        if (isPixelSize(rawW) || isPixelSize(rawH)) {
            container.classList.add('sized')
            container.style.flex = '0 0 auto'
            if (isPixelSize(rawW)) container.style.width = width + 'px'
            if (isPixelSize(rawH)) container.style.height = height + 'px'
        }

        // Get plot children
        const plotsAll = (node.children || []).filter(c => (c.node_type||'').toLowerCase() === 'plot')

        // A pie is a different shape of question: not a series over an axis, but a handful of
        // parts of one whole. Each plot contributes a single `amount` and its own colour, and
        // the axes and domains below have nothing to say about it.
        const kind = (this.getParameterValue(node, 'kind') || 'line').toString().toLowerCase()
        if (kind === 'pie' || kind === 'doughnut') {
            const labels = []
            const values = []
            const colors = []
            for (const { amount, label, color } of this.chartFigures(plotsAll)) {
                if (!isFinite(amount) || amount <= 0) continue
                labels.push(label || 'Slice')
                values.push(amount)
                colors.push(this.convertColorValue(color || '#4A90E2'))
            }
            if (values.length === 0) return container

            const pie = new Chart(canvas, {
                type: kind,
                data: {
                    labels,
                    datasets: [{ data: values, backgroundColor: colors, borderWidth: 0 }],
                },
                options: {
                    responsive: true,
                    maintainAspectRatio: false,
                    plugins: {
                        legend: { display: true, position: 'right', labels: { usePointStyle: true, boxWidth: 8 } },
                        tooltip: {
                            callbacks: {
                                // The number itself is rarely the point; the share is.
                                label: (item) => {
                                    const total = values.reduce((a, b) => a + b, 0)
                                    const share = total > 0 ? Math.round((item.parsed / total) * 100) : 0
                                    return `${item.label}: ${Math.round(item.parsed)} (${share}%)`
                                },
                            },
                        },
                    },
                },
            })
            canvas._chartInstance = pie
            container._chartInstance = pie
            return container
        }

        // A bar chart against a limit. Not a series and not parts of a whole: a handful of
        // figures that are each supposed to stay under a number of their own.
        //
        // The bars are normalised, so what is drawn is the *share of the limit used* rather than
        // the figure itself. That is the whole point of it: salt in grams and caffeine in
        // milligrams differ by a factor of a thousand, and on a shared axis the salt bar is
        // invisible and the chart says nothing. Against their own limits they are comparable,
        // and the limit line is the one thing worth reading - a bar over it is over it, whatever
        // the units were.
        //
        // The real figures are kept for the tooltip, because "84% of the salt you are allowed"
        // is the reading and "4.2 g of 5 g" is the fact behind it.
        if (kind === 'bar') {
            const figures = this.chartFigures(plotsAll)
            const limited = ({ limit }) => isFinite(limit) && limit > 0
            const round = (n) => (Math.abs(n) >= 100 ? Math.round(n) : Math.round(n * 10) / 10)
            const quiet = { grid: { display: false }, ticks: { font: { size: 10 } } }

            // A chart where no plot gives a limit is a distribution - days in each weight
            // bracket - and its figures share one unit, so they are drawn as they are, on an axis
            // in that unit, with no line and nothing over. A chart where any plot gives a limit
            // stays the chart of shares below.
            if (!figures.some(limited)) {
                const shown = figures.filter(({ amount }) => isFinite(amount))
                if (shown.length === 0) return container
                // A plot's figures share its suffix; the axis takes the first, as a chart that
                // mixes units on one axis has no single right one.
                const suffix = shown[0].suffix
                const counts = new Chart(canvas, {
                    type: 'bar',
                    data: {
                        labels: shown.map(({ label }) => label || 'Bar'),
                        datasets: [{
                            data: shown.map(({ amount }) => amount),
                            backgroundColor: shown.map(({ color }) => this.convertColorValue(color || '#4A90E2')),
                            borderWidth: 0,
                        }],
                    },
                    options: {
                        responsive: true,
                        maintainAspectRatio: false,
                        scales: {
                            x: quiet,
                            y: {
                                beginAtZero: true,
                                grid: { display: false },
                                ticks: {
                                    font: { size: 10 },
                                    // Whole figures - counts - get whole steps, not "0.5 d".
                                    ...(shown.every(({ amount }) => Number.isInteger(amount)) ? { precision: 0 } : {}),
                                    callback: (value) => `${value}${suffix}`,
                                },
                            },
                        },
                        plugins: {
                            legend: { display: false },
                            tooltip: {
                                callbacks: {
                                    label: (item) => {
                                        const fact = shown[item.dataIndex]
                                        return fact ? `${item.label}: ${round(fact.amount)}${fact.suffix}` : item.label
                                    },
                                },
                            },
                        },
                    },
                })
                canvas._chartInstance = counts
                container._chartInstance = counts
                return container
            }

            const labels = []
            const shares = []
            const colors = []
            const facts = []
            for (const { amount, limit, label, color, suffix } of figures) {
                // A plot with no limit has nothing to be a share of. Skipped rather than drawn
                // against the others, which would put it on an axis it does not belong to.
                if (!isFinite(amount) || !limited({ limit })) continue
                const share = amount / limit
                labels.push(label || 'Bar')
                shares.push(share)
                // Over the limit is the thing the chart exists to show, so it is not left to the
                // reader to compare a bar against a line: it changes colour.
                colors.push(share > 1
                    ? this.convertColorValue('#e63e11')
                    : this.convertColorValue(color || '#4A90E2'))
                facts.push({ amount, limit, suffix })
            }
            if (shares.length === 0) return container

            // How tall to make the axis, which is the one real design decision here.
            //
            // Not simply the tallest bar: on real days the sugar figure reaches four times its
            // limit, and an axis that fits it leaves the other four bars a few pixels high and
            // the limit line down in the noise. Not a fixed ceiling either, or a day when
            // everything came in under would draw five stubs against a line near the top.
            //
            // So: always leave room above the line, always keep the line in the upper half, and
            // stop growing at three times over. A bar past that is clipped, stays red, and says
            // the real figure when pointed at - by then "a lot" is the whole reading anyway.
            const tallest = Math.max(1.5, Math.min(3, Math.max(...shares) * 1.1))

            const bars = new Chart(canvas, {
                type: 'bar',
                data: {
                    labels,
                    datasets: [
                        {
                            data: shares,
                            backgroundColor: colors,
                            borderWidth: 0,
                            order: 2,
                        },
                        {
                            // The limit, as a line across every bar. A dataset rather than an
                            // annotation because the annotation plugin is not loaded, and one
                            // flat dataset says the same thing with nothing new to register.
                            type: 'line',
                            data: labels.map(() => 1),
                            borderColor: 'rgba(230, 62, 17, 0.75)',
                            borderWidth: 1,
                            borderDash: [4, 3],
                            pointRadius: 0,
                            fill: false,
                            order: 1,
                        },
                    ],
                },
                options: {
                    responsive: true,
                    maintainAspectRatio: false,
                    scales: {
                        x: quiet,
                        y: {
                            beginAtZero: true,
                            max: tallest,
                            grid: { display: false },
                            ticks: {
                                font: { size: 10 },
                                // As shares of the limit, since that is what the heights are.
                                callback: (value) => Math.round(value * 100) + '%',
                            },
                        },
                    },
                    plugins: {
                        legend: { display: false },
                        tooltip: {
                            filter: (item) => item.datasetIndex === 0,
                            callbacks: {
                                label: (item) => {
                                    const fact = facts[item.dataIndex]
                                    if (!fact) return item.label
                                    const share = Math.round(item.parsed.y * 100)
                                    return `${item.label}: ${round(fact.amount)}${fact.suffix} of `
                                        + `${round(fact.limit)}${fact.suffix} (${share}%)`
                                },
                            },
                        },
                    },
                },
            })
            canvas._chartInstance = bars
            container._chartInstance = bars
            return container
        }


        
        // Check if we have computed series data
        const hasData = plotsAll.some(plot => {
            const seriesJson = this.getParameterValue(plot, '_computed_series')
            if (!seriesJson) return false
            try {
                const series = JSON.parse(seriesJson)
                return Array.isArray(series) && series.length > 0
            } catch (_) {
                return false
            }
        })
        
        if (!hasData) {
            // Show placeholder when no data is available
            const ctx = canvas.getContext('2d')
            ctx.fillStyle = '#666'
            ctx.font = '14px system-ui, Arial'
            ctx.fillText('Chart: ' + (node.name || 'Unnamed'), 10, 30)
            ctx.fillText('(no series yet — add plot nodes with source/x/y)', 10, 50)
            this.applyNodeStyles(container, node)
            return container
        }
        
        // Prepare datasets for Chart.js
        const datasets = []
        const allDataPoints = []

        // How a line goes from one point to the next: `straight`, `smooth` or `step`, said by
        // the chart for all its plots or by a plot for itself. Smooth is monotone, so a curve
        // never bulges past the points it joins - a week of the same figure stays flat.
        // `trend` is the one that joins nothing: the points are dots, and a line is fitted to them.
        const chartCurve = this.getParameterValue(node, 'curve')
        const chartSmoothing = this.getParameterValue(node, 'smoothing')

        // What each plot has to draw, read once: the x axis below is laid out from all of them.
        const plotted = []
        for (const plot of plotsAll) {
            const seriesJson = this.getParameterValue(plot, '_computed_series')
            if (!seriesJson) continue
            let series
            try {
                series = JSON.parse(seriesJson)
            } catch (_) {
                continue
            }
            if (!Array.isArray(series) || series.length === 0) continue
            plotted.push({ plot, points: series.map(([x, y]) => ({ x: Number(x), y: Number(y) })) })
        }

        // `x-scale="even"` gives every x the chart has, across its plots, one equal step, so
        // months without a point take no more room than a day between two. The axis Chart.js
        // draws is then one of ranks, and everything that reads it - ticks, tooltips, the
        // domain - goes through these two to get from a real x to its place and back.
        const evenX = (this.getParameterValue(node, 'x-scale') || '').toString().toLowerCase() === 'even'
        const xsInOrder = evenX
            ? [...new Set(plotted.flatMap(p => p.points.map(q => q.x)).filter(Number.isFinite))].sort((a, b) => a - b)
            : []
        const between = (from, to, value) => {
            // Where `value` stands in `from`, which is in order, said in the terms of `to`:
            // in proportion between two neighbours, and past either end at the end's own pace.
            const n = from.length
            if (n === 0) return value
            if (n === 1) return to[0]
            let i = 1
            while (i < n - 1 && from[i] < value) i++
            const span = from[i] - from[i - 1]
            if (span === 0) return to[i - 1]
            return to[i - 1] + (value - from[i - 1]) / span * (to[i] - to[i - 1])
        }
        const ranks = xsInOrder.map((_, i) => i)
        const toAxis = (x) => evenX ? between(xsInOrder, ranks, x) : x
        const fromAxis = (at) => evenX ? between(ranks, xsInOrder, at) : at

        // A line fitted to the points rather than drawn through them: at each place along the
        // plot, a straight line fitted to the nearest `share` of its points, the nearer weighing
        // more (LOESS). One odd day moves it a little; a run of them moves it all the way.
        const trendOf = (points, share) => {
            const sorted = points.filter(p => Number.isFinite(p.x) && Number.isFinite(p.y))
                .sort((a, b) => a.x - b.x)
            const n = sorted.length
            if (n < 3) return []
            const first = sorted[0].x
            const last = sorted[n - 1].x
            if (last === first) return []
            const near = Math.min(n, Math.max(3, Math.ceil(share * n)))
            const places = 80
            const line = []
            for (let i = 0; i <= places; i++) {
                const x0 = first + (last - first) * i / places
                const reach = sorted.map(p => Math.abs(p.x - x0)).sort((a, b) => a - b)[near - 1] * 1.001
                let sw = 0, swx = 0, swy = 0, swxx = 0, swxy = 0
                for (const p of sorted) {
                    const d = reach > 0 ? Math.abs(p.x - x0) / reach : 0
                    if (d >= 1) continue
                    const w = (1 - d ** 3) ** 3
                    const dx = p.x - x0
                    sw += w; swx += w * dx; swy += w * p.y; swxx += w * dx * dx; swxy += w * dx * p.y
                }
                if (sw === 0) continue
                const spread = sw * swxx - swx * swx
                // Points all at one x have no slope to fit: their weighted mean is the answer.
                const y = spread > 1e-9 * sw * swxx
                    ? (swy * swxx - swx * swxy) / spread
                    : swy / sw
                line.push({ x: x0, y })
            }
            return line
        }
        const curveOptions = (curve) => {
            switch ((curve || 'straight').toString().toLowerCase()) {
                case 'smooth': return { tension: 0.4, cubicInterpolationMode: 'monotone', stepped: false }
                case 'step': return { tension: 0, stepped: true }
                default: return { tension: 0, stepped: false }
            }
        }

        for (const { plot, points } of plotted) {
            // Convert series data to Chart.js format. On an even axis a point stands at its
            // rank and keeps its real x in `at`, for the tooltip.
            const data = evenX
                ? points.map(p => ({ x: toAxis(p.x), y: p.y, at: p.x }))
                : points
            allDataPoints.push(...points)

            // Get plot styling
            const color = this.convertColorValue(this.getParameterValue(plot, 'color') || '#4A90E2')
            // A canvas holds only text, so a label's icons are left out of the legend.
            const label = textWithoutIcons(this.getParameterValue(plot, 'label') || '') || plot.name || 'Series'
            const curve = (this.getParameterValue(plot, 'curve') ?? chartCurve ?? '').toString().toLowerCase()

            // A trend is fitted where the points are drawn, so on an even axis to their ranks.
            // Under three points there is nothing to be the trend of, and the plot is straight.
            let trend = []
            if (curve === 'trend') {
                const said = parseFloat(this.getParameterValue(plot, 'smoothing') ?? chartSmoothing)
                trend = trendOf(data, isNaN(said) ? 0.5 : Math.min(1, Math.max(0, said)))
            }

            datasets.push({
                label: label,
                data: data,
                borderColor: color,
                backgroundColor: color + '20', // Add transparency for fill
                borderWidth: 2,
                fill: false,
                ...curveOptions(curve),
                ...(trend.length ? { showLine: false } : {}),
                pointRadius: 3,
                pointHoverRadius: 5
            })
            if (trend.length) {
                // The fitted line is a dataset of its own, since Chart.js draws one line per
                // dataset; `trendOf` names the dots it belongs to, so that the legend and the
                // tooltips below take the two as the one plot they are.
                datasets.push({
                    label: label,
                    data: trend,
                    trendOf: datasets.length - 1,
                    borderColor: color,
                    borderWidth: 2,
                    fill: false,
                    tension: 0.4,
                    cubicInterpolationMode: 'monotone',
                    stepped: false,
                    pointRadius: 0,
                    pointHoverRadius: 0,
                    pointHitRadius: 0
                })
            }
        }
        
        // Determine if X axis looks like time data
        const xValues = allDataPoints.map(p => p.x)
        const xLooksLikeTime = xValues.length > 0 && xValues.every(x => Math.abs(x) > 1e10)
        
        // Get explicit domain bounds if provided
        let xmin = parseFloat(this.getParameterValue(node, 'domain-x-min'))
        let xmax = parseFloat(this.getParameterValue(node, 'domain-x-max'))
        let ymin = parseFloat(this.getParameterValue(node, 'domain-y-min'))
        let ymax = parseFloat(this.getParameterValue(node, 'domain-y-max'))
        
        // If not explicit, try computed bounds
        if (isNaN(xmin)) xmin = parseFloat(this.getParameterValue(node, '_computed_x_min'))
        if (isNaN(xmax)) xmax = parseFloat(this.getParameterValue(node, '_computed_x_max'))
        if (isNaN(ymin)) ymin = parseFloat(this.getParameterValue(node, '_computed_y_min'))
        if (isNaN(ymax)) ymax = parseFloat(this.getParameterValue(node, '_computed_y_max'))
        if (evenX) {
            if (!isNaN(xmin)) xmin = toAxis(xmin)
            if (!isNaN(xmax)) xmax = toAxis(xmax)
        }
        
        // Chart.js configuration
        const config = {
            type: 'line',
            data: {
                datasets: datasets
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                interaction: {
                    intersect: false,
                    mode: 'index'
                },
                plugins: {
                    legend: {
                        display: true,
                        position: 'top',
                        labels: {
                            usePointStyle: true,
                            padding: 20,
                            color: '#cccccc',
                            // A plot drawn as a trend is listed once, by its dots.
                            filter: (item, data) => data.datasets[item.datasetIndex].trendOf === undefined
                        },
                        // And a click on it hides or shows its fitted line with it.
                        onClick: (_event, item, legend) => {
                            const chart = legend.chart
                            const shown = chart.isDatasetVisible(item.datasetIndex)
                            chart.data.datasets.forEach((dataset, i) => {
                                if (i === item.datasetIndex || dataset.trendOf === item.datasetIndex) {
                                    chart.setDatasetVisibility(i, !shown)
                                }
                            })
                            chart.update()
                        }
                    },
                    tooltip: {
                        backgroundColor: 'rgba(0, 0, 0, 0.8)',
                        titleColor: '#ffffff',
                        bodyColor: '#ffffff',
                        borderColor: '#333333',
                        borderWidth: 1,
                        // A fitted line has no points of its own to say anything about.
                        filter: (item) => item.dataset.trendOf === undefined,
                        callbacks: {
                            title: function(tooltipItems) {
                                const item = tooltipItems[0]
                                if (!item) return ''
                                const x = item.raw && item.raw.at !== undefined ? item.raw.at : item.parsed.x
                                if (xLooksLikeTime) {
                                    // Format timestamp as readable date
                                    return new Date(x).toLocaleString()
                                }
                                return evenX ? x : (item.label || x)
                            }
                        }
                    }
                },
                scales: {
                    x: {
                        type: 'linear',
                        display: true,
                        title: {
                            display: false
                        },
                        grid: {
                            color: '#333333'
                        },
                        ticks: {
                            color: '#cccccc',
                            // On an even axis a tick stands on a point, and says that point's x.
                            ...(evenX ? { precision: 0 } : {}),
                            callback: function(value) {
                                const x = fromAxis(value)
                                if (xLooksLikeTime) {
                                    // Format timestamp ticks as dates
                                    return new Date(x).toLocaleDateString()
                                }
                                return x
                            }
                        }
                    },
                    y: {
                        type: 'linear',
                        display: true,
                        title: {
                            display: false
                        },
                        grid: {
                            color: '#333333'
                        },
                        ticks: {
                            color: '#cccccc'
                        }
                    }
                }
            }
        }
        
        // Apply explicit bounds if provided
        if (!isNaN(xmin) && !isNaN(xmax)) {
            config.options.scales.x.min = xmin
            config.options.scales.x.max = xmax
        }
        if (!isNaN(ymin) && !isNaN(ymax)) {
            config.options.scales.y.min = ymin
            config.options.scales.y.max = ymax
        }
        
        // Apply chart background color if specified
        const bgColor = this.getParameterValue(node, 'background-color')
        if (bgColor) {
            container.style.backgroundColor = this.convertColorValue(bgColor)
        }
        
        // Animate a chart the first time it appears, and not afterwards.
        //
        // A re-render destroys the Chart.js instance and builds a new one, which replays the
        // entry animation from scratch. That reads as a flourish on load and as a distraction
        // on every subsequent edit - including edits that change nothing the chart plots.
        try {
            const chartKey = Array.isArray(node.__overseer_path)
                ? node.__overseer_path.join('/')
                : (node.name || node.node_type || 'chart')
            if (!this._animatedCharts) this._animatedCharts = new Set()
            if (this._animatedCharts.has(chartKey)) {
                if (!config.options) config.options = {}
                config.options.animation = false
            } else {
                this._animatedCharts.add(chartKey)
            }
        } catch (e) {
            if (DEBUG_MODE) console.warn('Chart animation gating failed:', e)
        }

        // Create Chart.js instance
        let chartInstance = null
        try {
            chartInstance = new Chart(canvas, config)
        } catch (error) {
            console.error('Failed to create Chart.js instance:', error)
            // Fallback to canvas text
            const ctx = canvas.getContext('2d')
            ctx.fillStyle = '#cc6666'
            ctx.font = '14px system-ui, Arial'
            ctx.fillText('Chart Error: ' + error.message, 10, 30)
            this.applyNodeStyles(container, node)
            return container
        }
        
        // Handle resize
        // The axes, grid and legend in the theme's colours rather than ones that only read on a
        // dark page. The theme reaches the chart as CSS variables, which a canvas cannot read and
        // which are only there once the chart is in the page - so on its first measuring.
        let themed = false
        const takeTheTheme = () => {
            if (themed || !chartInstance || !container.isConnected) return
            themed = true
            const style = getComputedStyle(container)
            const text = style.getPropertyValue('--ov-muted').trim() || style.color
            const line = style.getPropertyValue('--ov-line').trim()
            const options = chartInstance.options
            if (text) {
                options.plugins.legend.labels.color = text
                options.scales.x.ticks.color = text
                options.scales.y.ticks.color = text
            }
            if (line) {
                options.scales.x.grid.color = line
                options.scales.y.grid.color = line
            }
            chartInstance.update('none')
        }

        const resizeObserver = new ResizeObserver(() => {
            takeTheTheme()
            computeSize()
            if (chartInstance) {
                chartInstance.resize()
            }
        })
        resizeObserver.observe(container)
        
        // Store chart instance for cleanup
        container._chartInstance = chartInstance
        container._resizeObserver = resizeObserver
        
        this.applyNodeStyles(container, node)
        return container
    }

    getEffectiveLayout(node) {
        // First check if resolver calculated an effective layout
        if (node.parameters && node.parameters._effective_layout) {
            return this.getParameterValue(node, '_effective_layout') || 'vertical'
        }
        
        // Fall back to explicit layout parameter or default
        return this.getParameterValue(node, 'layout') || 'vertical'
    }

    applyLayoutStyles(element, node) {
        if (!node.parameters) return
        
          // Check if user wants zero spacing/margin layout (tight grid)
        const spacing = this.getParameterValue(node, 'spacing')
        const margin = this.getParameterValue(node, 'margin')
        const isTightLayout = (spacing === 0 || margin === 0)
        // Mark tight layout so CSS rules can respect it (e.g., suppress top breathing room)
        try {
            if (isTightLayout) {
                element.setAttribute('data-tight', '1')
            } else {
                element.removeAttribute('data-tight')
            }
        } catch (_) { /* no-op */ }
        // Apply cross-axis alignment if provided (near|center|far)
        const layout = this.getEffectiveLayout(node)
        const align = (this.getParameterValue(node, '_effective_alignment') || this.getParameterValue(node, 'alignment') || '').toString().toLowerCase()
        const mapAlign = (a) => (a === 'center' ? 'center' : (a === 'far' ? 'flex-end' : (a === 'near' ? 'flex-start' : '')))
        const crossAlign = mapAlign(align)
        if (crossAlign) {
            if (layout === 'horizontal') {
                // horizontal layout => align vertically
                element.style.alignItems = crossAlign
            } else if (layout === 'vertical') {
                // vertical layout => align horizontally
                element.style.alignItems = crossAlign
            }
            // add class for CSS-based child align-self helpers
            if (['near','center','far'].includes(align)) {
                element.classList.remove('align-near','align-center','align-far')
                element.classList.add(`align-${align}`)
            }
        }

        // A margin or padding as CSS says it.
        //
        // A parameter arrives as the value it was parsed into - `{ CssSize: { Pixels: 4 } }` for
        // `4px`, `{ Integer: 0 }` for `0` - and this used to take it for a number or a string, so
        // `padding=4px` became the style `[object Object]`, which the browser throws away. What
        // was stated still counted as stated, and so suppressed the default: a field asked for 4px
        // or 12px and got none at all, and `padding=0` and `margin=0` looked right by accident.
        // Worked-out values first, for a formula; anything that cannot be said in CSS is skipped
        // rather than written in.
        const cssSize = (raw) => {
            if (raw === null || raw === undefined) return undefined
            let v = raw
            if (typeof v === 'object') {
                if (v.Integer !== undefined) v = v.Integer
                else if (v.Float !== undefined) v = v.Float
                else if (v.String !== undefined) v = v.String
                else v = this.convertCssSizeValue(v)
            }
            if (typeof v === 'number') return Number.isFinite(v) ? `${v}px` : undefined
            if (typeof v !== 'string') return undefined
            const s = v.trim()
            return s ? s : undefined
        }
        const stated = (name) => {
            const worked = node.parameters[`_computed_${name}`]
            return worked !== undefined ? worked : node.parameters[name]
        }

        // `spacing`, the gap between a container's children: a number is pixels, a size is as
        // written. A word the specification does not define sets nothing, rather than a gap
        // the browser would throw away anyway.
        if (node.parameters.spacing !== undefined) {
            const v = cssSize(stated('spacing'))
            if (v !== undefined && /^\d*\.?\d+(px|em|rem|%|vh|vw|ch)?$/.test(v)) {
                element.style.gap = /^\d*\.?\d+$/.test(v) ? `${v}px` : v
            }
        }

        // Apply explicit margin/padding if provided
        const hasExplicitMargin = node.parameters.margin !== undefined ||
                                  node.parameters['margin-top'] !== undefined ||
                                  node.parameters['margin-bottom'] !== undefined ||
                                  node.parameters['margin-left'] !== undefined ||
                                  node.parameters['margin-right'] !== undefined
        const hasExplicitPadding = node.parameters.padding !== undefined ||
                                   node.parameters['padding-top'] !== undefined ||
                                   node.parameters['padding-bottom'] !== undefined ||
                                   node.parameters['padding-left'] !== undefined ||
                                   node.parameters['padding-right'] !== undefined

        if (node.parameters.margin !== undefined) {
            const v = cssSize(stated('margin'))
            if (v !== undefined) element.style.margin = v
        }
        if (node.parameters['margin-top'] !== undefined) {
            const v = cssSize(stated('margin-top')); if (v !== undefined) element.style.marginTop = v
        }
        if (node.parameters['margin-bottom'] !== undefined) {
            const v = cssSize(stated('margin-bottom')); if (v !== undefined) element.style.marginBottom = v
        }
        if (node.parameters['margin-left'] !== undefined) {
            const v = cssSize(stated('margin-left')); if (v !== undefined) element.style.marginLeft = v
        }
        if (node.parameters['margin-right'] !== undefined) {
            const v = cssSize(stated('margin-right')); if (v !== undefined) element.style.marginRight = v
        }

        if (node.parameters.padding !== undefined) {
            const v = cssSize(stated('padding'))
            if (v !== undefined) element.style.padding = v
        }
        if (node.parameters['padding-top'] !== undefined) {
            const v = cssSize(stated('padding-top')); if (v !== undefined) element.style.paddingTop = v
        }
        if (node.parameters['padding-bottom'] !== undefined) {
            const v = cssSize(stated('padding-bottom')); if (v !== undefined) element.style.paddingBottom = v
        }
        if (node.parameters['padding-left'] !== undefined) {
            const v = cssSize(stated('padding-left')); if (v !== undefined) element.style.paddingLeft = v
        }
        if (node.parameters['padding-right'] !== undefined) {
            const v = cssSize(stated('padding-right')); if (v !== undefined) element.style.paddingRight = v
        }

        // Apply defaults only if not explicitly set
        if (!hasExplicitMargin) {
            if (isTightLayout) {
                element.style.margin = '0px'
            } else {
                element.style.marginTop = '8px'
                element.style.marginBottom = '8px'
                // Ours, so the theme's `field/spacing` and a table's rows may change it.
                element.dataset.marginIsDefault = '1'
            }
        }
        if (!hasExplicitPadding) {
            const nodeTypeLower = ((node.node_type || node.type || '') + '').toLowerCase()
            // Keep button internal padding from CSS; only override if explicitly set
            if (nodeTypeLower !== 'button') {
                if (isTightLayout) {
                    element.style.padding = '0px'
                } else {
                    element.style.padding = '8px'
                }
                // Ours, not the document's. A table undoes this to get a row down to one line,
                // and must not undo a padding that was asked for - see `arrangeTable`.
                element.dataset.paddingIsDefault = '1'
            }
        }
    }

    /**
     * The colour what is drawn inside `element` sits on, as a whole draw hands it down - for a
     * redraw of part of the page, which starts below the top. Not the computed style, which says
     * `rgba(0, 0, 0, 0)` both where nothing is painted and on a row that says
     * `background-color="inherit"`, where a whole draw hands nothing and `inherit`: a button shades
     * itself from what it is handed, and would be drawn differently after the redraw.
     */
    colourHandedAt(element) {
        for (let at = element; at; at = at.parentElement) {
            if ('ovHandsOn' in at) return at.ovHandsOn
        }
        return null
    }

    /** Whether an element inside `element` belongs to a node drawn inside it, rather than to it. */
    liesInAnotherNode(inner, element) {
        for (let at = inner.parentElement; at && at !== element; at = at.parentElement) {
            if (at.dataset && at.dataset.path !== undefined) return true
        }
        return false
    }

    applyNodeStyles(element, node) {
        if (!node.parameters) return
        
        // Apply basic styling parameters
        const params = node.parameters
        
        // Legacy background support (keep for compatibility) and computed background
        // Do not override background already set by renderNode's effectiveBg logic.
        if (!element.style.backgroundColor) {
            if (params.background) {
                element.style.backgroundColor = params.background
            } else {
                // New styling parameters (prefer computed values)
                const bgColor = this.getParameterValue(node, 'background-color')
                const hasComputedBg = !!(node?.parameters && node.parameters['_computed_background-color'] !== undefined)
                const hasRawFormulaBg = this.parameterHasFormula(node, 'background-color')
                if (bgColor !== null) {
                    // Avoid setting raw Formula as a CSS color; wait for computed value or inherit
                    if (!(hasRawFormulaBg && !hasComputedBg)) {
                        element.style.backgroundColor = this.convertColorValue(bgColor)
                    }
                }
            }
        }
        
        // A style given to a node is that node's alone: it goes on the node and on the parts it
        // draws itself - a field's value - and never on a node drawn inside it, which keeps the
        // theme (see `.ov-own-font` in styles.css, which stops the stylesheet handing a colour,
        // a size or a weight down). Set inline without `!important`: an inline style already
        // beats every class rule, the theme's kind keys among them, and the stylesheet sets
        // none of these with `!important` of its own.
        const own = (selector) => Array.from(element.querySelectorAll(selector))
            .filter((inner) => !this.liesInAnotherNode(inner, element))
        const ownValues = () => own('.field-value')
        const fontColor = this.getParameterValue(node, 'font-color')
        if (fontColor !== null) {
            element.style.color = this.convertColorValue(fontColor)
            element.classList.add('ov-own-font')
            ownValues().forEach(fieldValue => {
                fieldValue.style.color = this.convertColorValue(fontColor)
            })
        }
        
        const fontSize = this.getParameterValue(node, 'font-size')
        if (fontSize !== null) {
            element.style.fontSize = this.convertCssSizeValue(fontSize)
            element.classList.add('ov-own-font')
            ownValues().forEach(fieldValue => {
                fieldValue.style.fontSize = this.convertCssSizeValue(fontSize)
            })
        }

        // Bold or not, from a formula as readily as a size: a task with things under it reads
        // in bold in the project documents, `$(../kids > 0 ? "bold" : "normal")`. Only a weight
        // CSS knows is applied, so a formula not yet worked out is never written into the style.
        const fontWeight = this.getParameterValue(node, 'font-weight')
        if (fontWeight !== null && fontWeight !== undefined) {
            const weight = String(fontWeight).trim().toLowerCase()
            if (/^(normal|bold|bolder|lighter|[1-9]00)$/.test(weight)) {
                element.style.fontWeight = weight
                element.classList.add('ov-own-font')
                ownValues().forEach(fieldValue => {
                    fieldValue.style.fontWeight = weight
                })
            }
        }

        // Width parameter. A width in parts (`2fr`) or `auto` is a share of what a horizontal row
        // has left once its other widths and gaps are taken; it is no CSS width, so it goes on as
        // a class the row's flex rules read (see `.takes-parts`). Outside a row, parts mean nothing.
        const width = params.width ? this.convertCssSizeValue(params.width) : ''
        const parts = /^(\d+(?:\.\d+)?)fr$/.exec(String(width))
        element.classList.toggle('takes-parts', !!parts)
        element.classList.toggle('takes-rest', width === 'auto')
        if (parts) element.style.setProperty('--ov-parts', parts[1])
        else element.style.removeProperty('--ov-parts')
        if (params.width && !parts) {
            element.style.width = width
        }
        // A width in pixels is a size the document asked for, not a share of the row: in a row too
        // narrow for it, the row wraps or scrolls rather than squeezing it (see `.keeps-width`).
        const widthCss = params.width ? String(element.style.width) : ''
        element.classList.toggle('keeps-width', widthCss.endsWith('px'))
        // One as wide as its content is placed where an aligning parent says, not stretched (see
        // `.fits-content` in styles.css).
        element.classList.toggle('fits-content', widthCss === 'fit-content')

        // Limits on the width: with `width=fit-content` a card grows with what it holds between
        // the two. On a `flow` container `min-width` is how narrow its columns may get, not a
        // size of its own (see `applyFlowColumns`), so it is left off the container there.
        const maxWidth = params['max-width'] !== undefined && params['max-width'] !== null
            ? this.convertCssSizeValue(this.getParameterValue(node, 'max-width')) : ''
        element.style.maxWidth = maxWidth || ''
        const minWidth = params['min-width'] !== undefined && params['min-width'] !== null &&
            this.getEffectiveLayout(node) !== 'flow'
            ? this.convertCssSizeValue(this.getParameterValue(node, 'min-width')) : ''
        element.style.minWidth = minWidth || ''

        // Height parameter. A height in parts is a share of what a column has left once its other
        // children are drawn, as a width in parts is of a row's; at the top of a document the
        // column is the window (see `.takes-height-parts`).
        const height = params.height ? this.convertCssSizeValue(params.height) : ''
        const heightParts = /^(\d+(?:\.\d+)?)fr$/.exec(String(height))
        element.classList.toggle('takes-height-parts', !!heightParts)
        if (heightParts) {
            element.style.setProperty('--ov-height-parts', heightParts[1])
            element.style.height = ''
        } else element.style.removeProperty('--ov-height-parts')
        if (params.height && !heightParts) {
            element.style.height = height
        }
        
        // Explicit overflow control parameters. They arrive wrapped - `auto` as {"CssSize":"Auto"},
        // `hidden` as {"String":"hidden"} - and were once assigned as they came, which the browser
        // ignores, so no container could ever scroll.
        const overflow = this.overflowValue(node, 'overflow')
        const overflowX = this.overflowValue(node, 'overflow-x')
        const overflowY = this.overflowValue(node, 'overflow-y')
        if (overflow) element.style.overflow = overflow
        if (overflowX) element.style.overflowX = overflowX
        if (overflowY) element.style.overflowY = overflowY
        // A container that keeps its contents within its own height takes the height its parent
        // gives it rather than making that space bigger: in a row, the row's stated height or
        // else its neighbours' (see `.scrolls` in styles.css).
        const clipsDown = (overflowY || overflow || 'visible') !== 'visible'
        element.classList.toggle('scrolls', clipsDown)
        element.classList.toggle('scrolls-free-width', clipsDown && !params.width)
        element.classList.toggle('states-height', !!params.height)

        // Border style parameter (prefer computed value)
        {
            const borderParam = this.getParameterValue(node, 'border-style') ?? params['border-style']
            if (borderParam !== undefined) {
                // No border is no frame at all: the shadow that draws a card goes with it, from
                // the node and from the value a field draws in it.
                if (this.isBorderNone(borderParam)) {
                    for (const el of [element, ...own('.field-value, .overseer-list-value')]) {
                        el.style.border = 'none'
                        el.style.boxShadow = 'none'
                    }
                } else {
                    const borderStyle = this.convertBorderStyleValue(borderParam)
                    if (borderStyle) {
                        element.style.border = borderStyle
                    }
                }
            }
        }
        
        // Selective border controls, read as `border-style` is: a formula's worked-out value
        // when there is one. A formula not yet worked out is left alone rather than written into
        // the style as its own text.
        for (const [name, property] of [['border-top', 'borderTop'], ['border-bottom', 'borderBottom'],
                                        ['border-left', 'borderLeft'], ['border-right', 'borderRight']]) {
            const raw = params[name]
            if (!raw) continue
            const computed = params[`_computed_${name}`] !== undefined
            if (!computed && raw.Formula !== undefined) continue
            const borderStyle = this.convertBorderStyleValue(this.getParameterValue(node, name) ?? raw)
            if (borderStyle) {
                element.style[property] = borderStyle
            }
        }
        
        // Shadow, either by name or as a css value of its own. Named, because a document is
        // describing what a thing is rather than dictating pixels - and because four sizes
        // that agree with each other look better than four that were each guessed at.
        if (params.shadow !== undefined) {
            const asked = String(this.getParameterValue(node, 'shadow') ?? '').trim()
            const named = {
                none: 'none',
                soft: '0 1px 2px rgba(0, 0, 0, 0.20)',
                lifted: '0 2px 6px rgba(0, 0, 0, 0.28)',
                floating: '0 6px 16px rgba(0, 0, 0, 0.35)',
            }
            const shadow = named[asked.toLowerCase()] ?? asked
            if (shadow) {
                element.style.boxShadow = shadow
            }
        }

        // Border radius parameter for controlling corner rounding
        const statedRadius = params['border-radius']
        if (statedRadius !== undefined && statedRadius !== null) {
            const radius = this.convertCssSizeValue(statedRadius)
            for (const el of [element, ...ownValues()]) {
                el.style.borderRadius = radius
            }
        }
        
        // Legacy border support (keep for compatibility) - but do not override explicit none
        if (params.border) {
            const currentBorder = element.style.getPropertyValue('border')
            const hasBorderNone = currentBorder && currentBorder.trim().toLowerCase() === 'none'
            if (!hasBorderNone) {
                element.style.border = params.border
            }
        }
        
        // Legacy horizontal-size support (keep for compatibility)
        if (params['horizontal-size']) {
            element.style.width = params['horizontal-size']
        }
        
        // Apply margins to all elements
        this.applyMarginStyles(element, node)
        
        // Add more style mappings as needed
    }

    /// Whether this field is somewhere that has asked for labels not to be shown.
    ///
    /// `context hide-labels = true` is said on a container and meant for everything inside it - a
    /// list drawn as a table whose heading already names the columns, or a group of fields whose
    /// names are obvious from where they sit. A field's own `hide-labels` is that field's alone,
    /// and a container within that says `context hide-labels = false` gets its labels back.
    ///
    /// Two shapes arrive here depending on how the value was written - `true` and `"true"` - and
    /// both mean the same thing.
    labelsAreHidden(node) {
        let said = this.getParameterValue(node, 'hide-labels')
        if (said === undefined || said === null) said = this.contextAt(node, 'hide-labels')
        return said === true || said === 'true'
    }

    /// What this field should say when the mouse rests on it, or nothing.
    ///
    /// `hover-text="..."` says it outright. `hover-text=true` says the label instead, which is
    /// the useful half: a label can be hidden, and a field in a column too narrow to name can
    /// then carry its name here and show nothing but its value. The two are the same sentence -
    /// something this field says about itself that is only read when somebody asks.
    ///
    /// The field's own, or else the nearest `context hover-text`, so a list's entry template says
    /// it once and every cell answers with the name of its own column. A div or a chart reads
    /// only its own: the context says how the fields and buttons inside are drawn, and a div
    /// answering an inherited `true` would cover everything in it with its own name.
    ///
    /// `label` is the label element, or the name as text where there is no element to read it
    /// from - a button's label, or the name an icon-only button goes by.
    hoverTextFor(node, label, { fromContext = true } = {}) {
        let said = this.getParameterValue(node, 'hover-text')
        if ((said === undefined || said === null) && fromContext) said = this.contextAt(node, 'hover-text')
        if (said === undefined || said === null || said === false || said === 'false') return null
        if (said === true || said === 'true') {
            const named = typeof label === 'string' ? label : (label ? this.textOf(label) : '')
            return named && named.trim() !== '' ? named : null
        }
        const given = String(said)
        return given.trim() === '' ? null : given
    }

    /// Settle what a button, a div or a chart says on hover, on the element the popup finds it on.
    sayOnHover(element, node, named, { fromContext = true } = {}) {
        const saying = this.hoverTextFor(node, named, { fromContext })
        if (saying) {
            element.dataset.hoverText = saying
            element._hoverNode = node
        } else {
            delete element.dataset.hoverText
        }
        return saying
    }

    /// The one popup the page draws, made when something first asks for it.
    ///
    /// One element rather than one per field, and one listener rather than thousands: a table of
    /// five hundred rows has a few thousand cells, and giving each its own listener and its own
    /// node is a cost paid on every render for something at most one of them shows at a time.
    theHoverPopup() {
        if (this._hoverPopup && this._hoverPopup.isConnected) return this._hoverPopup
        const popup = document.createElement('div')
        popup.className = 'overseer-hover-text'
        popup.setAttribute('role', 'tooltip')
        popup.style.display = 'none'
        document.body.appendChild(popup)
        this._hoverPopup = popup
        return popup
    }

    /// Watch the document for a field that has something to say.
    ///
    /// Delegated, and installed once for the life of the page: `mouseover` and `mouseout` both
    /// bubble, unlike `mouseenter`, so one listener at the top can serve every field - including
    /// the ones a later render replaces, which is why nothing is re-wired on re-render.
    ///
    /// A title attribute would have been three lines and no listener. It cannot be styled, it
    /// waits about a second before appearing, and on a touch screen it never appears at all -
    /// and the thing most worth showing this way is a label that has been hidden, which would
    /// then be unreadable rather than merely tucked away.
    ///
    /// A finger cannot rest on something without pressing it, so on a touch screen a long press
    /// shows the popup, the click that ends it is swallowed - an icon button held to read what it
    /// is does not also run - and the next touch anywhere puts it away. A node that declares
    /// `on hold` has asked for that gesture itself, and keeps it.
    watchForHoverText(within) {
        if (!within || within.dataset.hoverTextWatched === '1') return
        within.dataset.hoverTextWatched = '1'

        const show = (target) => {
            const chip = target.classList.contains('tag-chip') ? target : null
            const field = target.closest('[data-hover-text]')
            const text = field?.dataset.hoverText
            const node = field?._hoverNode || null
            // A chip drawn as its icon alone shows the whole chip, and under it what is said of it.
            const full = chip && typeof chip._fullChip === 'function' ? chip._fullChip : null
            // A chip whose entry has a title says that, in place of its field's text - all of its
            // title, with whatever has been added to it. Unless the field's text names this very
            // chip: then that text is about it, and the chip's own comes under it.
            const own = chip && chip.dataset.ownHover !== undefined
                ? (chip.getAttribute('title') || chip.dataset.ownHover) : ''
            const named = Boolean(chip && text && [...CHIP_MARKS].some(mark => text.includes(`<${mark}${chip.dataset.tag}>`)))
            const lines = own && !named ? [own] : [text, own].filter(Boolean)
            if (lines.length === 0 && !full) return
            const popup = this.theHoverPopup()
            popup.textContent = ''
            if (full && !named) popup.appendChild(full())
            if (!popup.firstChild && lines.length === 1) {
                this.setTextWithIcons(popup, lines[0], node)
            } else {
                for (const line of lines) {
                    const said = document.createElement('div')
                    if (popup.firstChild) said.className = 'hover-text-under-chip'
                    this.setTextWithIcons(said, line, node)
                    popup.appendChild(said)
                }
            }
            if (own) {
                // The popup says it now, so the browser's own tooltip is put away until the mouse
                // leaves, rather than saying it a second time on top.
                this._hoverTitled = { chip, title: chip.getAttribute('title') }
                chip.removeAttribute('title')
            }
            popup.style.display = 'block'
            // Placed against the field rather than the pointer, so it does not follow the mouse
            // around inside a wide cell. Above where there is room and below where there is not.
            const box = target.getBoundingClientRect()
            const mine = popup.getBoundingClientRect()
            const gap = 6
            const room = box.top > mine.height + gap
            const top = room ? box.top - mine.height - gap : box.bottom + gap
            let left = box.left + (box.width - mine.width) / 2
            left = Math.max(gap, Math.min(left, window.innerWidth - mine.width - gap))
            popup.style.top = `${Math.round(top + window.scrollY)}px`
            popup.style.left = `${Math.round(left + window.scrollX)}px`
        }
        const hide = () => {
            if (this._hoverPopup) this._hoverPopup.style.display = 'none'
            if (this._hoverTimer) {
                clearTimeout(this._hoverTimer)
                this._hoverTimer = null
            }
            if (this._hoverTitled) {
                const { chip, title } = this._hoverTitled
                if (title && !chip.hasAttribute('title')) chip.title = title
                this._hoverTitled = null
            }
        }

        const saying = '[data-full-chip], [data-own-hover], [data-hover-text]'
        within.addEventListener('mouseover', (event) => {
            // A tap sends the mouse events of old after it, and a popup shown by those would stay
            // up after every tap on a field; on a touch screen the long press below shows it.
            if (this._lastPointer && this._lastPointer !== 'mouse') return
            const target = event.target?.closest?.(saying)
            if (!target) return
            if (this._hoverTimer) clearTimeout(this._hoverTimer)
            // A moment's pause, so running the mouse across a table does not flash a popup for
            // every column it passes over.
            this._hoverTimer = setTimeout(() => show(target), 300)
        })
        within.addEventListener('mouseout', (event) => {
            const target = event.target?.closest?.(saying)
            if (!target) return
            hide()
        })

        let longPress = null
        let swallow = false
        const letGo = () => {
            if (longPress) clearTimeout(longPress.timer)
            longPress = null
        }
        within.addEventListener('pointerdown', (event) => {
            swallow = false
            letGo()
            if (event.pointerType === 'mouse') return
            const target = event.target?.closest?.(saying)
            if (!target) return
            // A node with `on hold` keeps the long press where the press would reach it; a field
            // inside one that answers for itself is not the hold's, and says what it says.
            const holder = event.target.closest('[data-holds]')
            if (holder && this.whatTakesTheTap(event.target, holder) === holder) return
            longPress = {
                x: event.clientX,
                y: event.clientY,
                id: event.pointerId,
                // A little shorter than a hold's own default, so the two are not one gesture apart.
                timer: setTimeout(() => {
                    longPress = { ...longPress, timer: null, shown: true }
                    swallow = true
                    show(target)
                }, 500),
            }
        })
        within.addEventListener('pointermove', (event) => {
            if (!longPress || longPress.shown || event.pointerId !== longPress.id) return
            if (Math.hypot(event.clientX - longPress.x, event.clientY - longPress.y) > 10) letGo()
        })
        within.addEventListener('pointerup', () => { if (longPress && !longPress.shown) letGo() })
        within.addEventListener('pointercancel', () => { if (longPress && !longPress.shown) letGo() })
        // In the capture phase, so the button or the pressable div under the finger never sees it.
        within.addEventListener('click', (event) => {
            if (!swallow) return
            swallow = false
            event.preventDefault()
            event.stopImmediatePropagation()
        }, true)
        within.addEventListener('contextmenu', (event) => {
            if (!longPress) return
            // Where the text can be edited, the phone's own menu to select and copy it is wanted.
            const el = event.target
            if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable)) return
            event.preventDefault()
        }, true)
        // Anything that moves what is on screen leaves the popup pointing at nothing.
        window.addEventListener('scroll', hide, { passive: true })
        if (this._touchHidesHoverText) return
        this._touchHidesHoverText = true
        // The next touch anywhere puts a long press's popup away, and does what it would anyway.
        // Ahead of everything, which is also where it is told what kind of pointer comes next.
        document.addEventListener('pointerdown', (event) => {
            this._lastPointer = event.pointerType || 'mouse'
            if (event.pointerType !== 'mouse') hide()
        }, true)
    }

    // Apply conservative default styles for fields (string/number/text/date/timestamp/bool/checkbox)
    // without overriding explicit parameters. This mainly ensures labels/values are readable
    // and laid out consistently even when no styling parameters are provided.
    applyFieldDefaultStyles(container, node) {
        try {
            const params = node?.parameters || {}
            const hasExplicitFont = params['font-color'] !== undefined || params['font-size'] !== undefined

            // Where the label sits relative to the value.
            //
            // Alternating with the nesting, the way a div's layout does: above the value inside
            // a horizontal row, beside it inside a vertical column. The resolver works it out -
            // same calculation as a container's, same `layout` parameter to override it - and
            // leaves the answer under `_label_layout`.
            //
            // Only when there is a label to place. A field written `label=""` renders the value
            // alone, and making its container a flex row would change how that value sizes for
            // no reason at all.
            const label = container.querySelector('label')

            // What this field says when the mouse rests on it, settled now, while the label is
            // still there to read it from. A table takes the label out of every cell once the
            // fields are built - the heading names the column - so asking later would find
            // nothing, and that is the very case this is for.
            const saying = this.hoverTextFor(node, label)
            if (saying) container.dataset.hoverText = saying
            // The field the text belongs to, whose vocabulary draws a `<#key>` in it.
            container._hoverNode = node

            if (label && this.labelsAreHidden(node)) {
                // Hidden, not left out. The text is still the only place this field says what
                // it is, and something will want to read it - a heading above the column, or
                // the popup that appears when the mouse rests here. Taking it out of the page
                // would mean putting it back from somewhere else.
                //
                // A checkbox sits inside its own label, so that clicking the words toggles it.
                // Hiding the label around it would hide the box as well; it moves out first
                // and loses that affordance, which is the price of not showing the words.
                const inside = label.querySelector('input')
                if (inside) container.insertBefore(inside, label)
                label.classList.add('label-hidden')
                label.style.display = 'none'
            } else if (label) {
                const beside = this.getParameterValue(node, '_label_layout') === 'horizontal'
                container.classList.add(beside ? 'label-beside' : 'label-above')
                // Inline, because these are inline already and an inline style wins: leaving
                // the stylesheet to say it would be overruled by the line below.
                if (!label.style.marginBottom) label.style.marginBottom = beside ? '0' : '4px'
                if (!label.style.display) label.style.display = beside ? 'inline-block' : 'block'
            }

            // Value element defaults
            const valueEl = container.querySelector('.field-value') || container.querySelector('.text-content')
            if (valueEl) {
                // Avoid collapsing to 0 height when empty
                if (!valueEl.style.minHeight) {
                    valueEl.style.minHeight = OverseerRenderer.VALUE_MIN_HEIGHT
                    valueEl.dataset.minHeightIsDefault = '1'
                }

                // What the value's own box is padded by, where the document says so.
                //
                // `padding` on a field styles the container around the value, not the box the
                // text sits in - and that box carries `padding: 6px 8px` from the stylesheet.
                // Two fields stacked in a column therefore keep twelve pixels between their
                // lines, six under one and six over the next, with nothing able to say
                // otherwise. A name with a smaller sub-name beneath it wants those two sides
                // closed and the sides kept, which is a sentence only the document can say.
                //
                // Any CSS padding will do - `0`, `0 8px`, `2px 8px 0`.
                const padding = this.getParameterValue(node, 'value-padding')
                if (padding !== undefined && padding !== null && String(padding) !== '') {
                    valueEl.style.padding = String(padding)
                }
                // Keep inline-block so borders/padding wrap text nicely - except where the
                // value is meant to line up under its heading. An inline-block is only as wide
                // as its digits and sits at the left of the field, so `text-align` has nothing
                // to move: the heading went to the right edge and the figure stayed at the
                // left, which reads as every heading belonging to the column after it.
                //
                // Set here rather than in the stylesheet because this is an inline style, and
                // an inline style wins.
                if (!valueEl.style.display) {
                    const linesUpUnderItsHeading = container.classList.contains('number-field')
                    valueEl.style.display = linesUpUnderItsHeading ? 'block' : 'inline-block'
                }
                // Inherit typography unless explicitly overridden later
                if (!hasExplicitFont) {
                    valueEl.style.color = 'inherit'
                    valueEl.style.fontSize = 'inherit'
                }
            }

            // Container baseline padding only if nothing else is set; layout/margin handled elsewhere
            const hasExplicitPadding = params.padding !== undefined ||
                params['padding-top'] !== undefined || params['padding-bottom'] !== undefined ||
                params['padding-left'] !== undefined || params['padding-right'] !== undefined
            if (!hasExplicitPadding) {
                if (!container.style.padding) {
                    container.style.padding = OverseerRenderer.FIELD_PADDING
                    container.dataset.paddingIsDefault = '1'
                }
            }
        } catch (_) { /* no-op */ }
    }

    applyMarginStyles(element, node) {
        if (!node || !node.parameters) return
        const get = (k) => this.getParameterValue(node, k)
        const setSize = (prop, val) => {
            if (val === null || val === undefined) return
            if (typeof val === 'object' || typeof val === 'number') {
                element.style[prop] = this.convertCssSizeValue(val)
            } else {
                element.style[prop] = String(val)
            }
        }
        // Shorthand margin (can be a CSS string like "8px 4px")
        const m = get('margin')
        if (m !== null && m !== undefined) {
            if (typeof m === 'string') {
                element.style.margin = m
            } else {
                element.style.margin = this.convertCssSizeValue(m)
            }
        }
        // Side-specific margins override shorthand
        setSize('marginTop', get('margin-top'))
        setSize('marginBottom', get('margin-bottom'))
        setSize('marginLeft', get('margin-left'))
        setSize('marginRight', get('margin-right'))
    }

    /// A colour read as numbers, or nothing when it cannot be.
    ///
    /// Hex in three, six or eight digits, and `rgb()`/`rgba()`. A named colour, `inherit`, or a
    /// `var(...)` is left alone: arithmetic on something whose value is not known here would
    /// invent a shade rather than derive one, and the stylesheet's own answer beats a guess.
    asChannels(colour) {
        if (typeof colour !== 'string') return null
        const said = colour.trim()
        const hex = /^#([0-9a-fA-F]{3,8})$/.exec(said)
        if (hex) {
            const h = hex[1]
            const wide = h.length === 3 ? h.split('').map((c) => c + c).join('') : h
            if (wide.length !== 6 && wide.length !== 8) return null
            return {
                r: parseInt(wide.slice(0, 2), 16),
                g: parseInt(wide.slice(2, 4), 16),
                b: parseInt(wide.slice(4, 6), 16),
                a: wide.length === 8 ? parseInt(wide.slice(6, 8), 16) / 255 : 1,
            }
        }
        const fn = /^rgba?\(\s*([0-9.]+)[,\s]+([0-9.]+)[,\s]+([0-9.]+)(?:[,/\s]+([0-9.%]+))?\s*\)$/.exec(said)
        if (fn) {
            const alpha = fn[4] === undefined
                ? 1
                : (String(fn[4]).endsWith('%') ? parseFloat(fn[4]) / 100 : parseFloat(fn[4]))
            return {
                r: parseFloat(fn[1]),
                g: parseFloat(fn[2]),
                b: parseFloat(fn[3]),
                a: isNaN(alpha) ? 1 : alpha,
            }
        }
        return null
    }

    /// A colour moved towards white or black, by a proportion of the distance it has left to go.
    ///
    /// Proportional rather than a fixed step, so it behaves at both ends: twenty per cent
    /// brighter than a near-black is still dark, and twenty per cent brighter than a near-white
    /// does not clip to white and lose the difference it was asked for.
    shiftedBy(colour, proportion) {
        const c = this.asChannels(colour)
        if (!c) return null
        const move = (v) => proportion >= 0
            ? Math.round(v + (255 - v) * proportion)
            : Math.round(v * (1 + proportion))
        const clamp = (v) => Math.max(0, Math.min(255, v))
        const r = clamp(move(c.r))
        const g = clamp(move(c.g))
        const b = clamp(move(c.b))
        return c.a >= 1 ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${c.a})`
    }

    /// Whether text on this colour should be dark.
    ///
    /// Perceived brightness rather than the plain average: the eye weights green far above blue,
    /// so a mid blue takes white text while a mid yellow of the same average takes black.
    wantsDarkText(colour) {
        const c = this.asChannels(colour)
        if (!c) return false
        return (0.299 * c.r + 0.587 * c.g + 0.114 * c.b) > 150
    }

    /**
     * What a container sees of the theme, written where the browser hands it down: each key of the
     * `theme` copy among its children as an `--ov-<key>` variable on its element, and the `mode`
     * copy as `data-ov-mode`. The resolver puts a copy in a container only where something there
     * changes a context - see the backend's `contexts` - so a container that changes nothing is
     * left to inherit from the one above. The document's own top writes to the page's root, which
     * is also the drawer's: the user's theme is the whole page's.
     */
    applyContexts(element, children) {
        if (!element || !element.style || !Array.isArray(children)) return
        for (const child of children) {
            if ((child?.node_type || child?.type) !== 'context') continue
            if (!this.isContextCopy(child)) continue
            if (child.name === 'theme') {
                if (element === this.styleTop()) {
                    this.writeTheme(element, child)
                    continue
                }
                // What it was above, to tell whether this container's background is its own.
                const above = this.themeAbove(element, 'background')
                const backdropAbove = this.themeAbove(element, 'backdrop') || 'none'
                const sparkleAbove = this.themeAbove(element, 'backdrop-sparkle') || 'none'
                this.writeTheme(element, child)
                // The text's colour is worked out where it is said - the page's body - and handed
                // down as a colour, not as the variable: so a container with a theme of its own
                // says it again. Its background is painted only where it is not the one it sits
                // on, so a container that changes something else keeps what is behind it showing.
                element.classList.add('ov-themed')
                const background = this.contextValue((child.children || []).find((k) => k?.name === 'background'))
                // A backdrop of its own is painted on its background colour, so that what it
                // leaves out - all of it, for one started over with `base=none` - does not show
                // the one around it through.
                const backdrop = element.style.getPropertyValue('--ov-backdrop').trim() || backdropAbove
                const ownBackdrop = backdrop !== backdropAbove || this.ownSparkle(element, sparkleAbove)
                element.classList.toggle('ov-themed-backdrop', ownBackdrop)
                element.classList.toggle('ov-themed-background', ownBackdrop || (background !== null && background !== above))
                this.drawBackdropMotion(element)
            } else if (child.name === 'mode') {
                const mode = this.contextValue(child)
                if (mode === 'dark' || mode === 'light') element.dataset.ovMode = mode
            }
        }
    }

    /**
     * A key of the theme as `--ov-<key>`; and a key that holds keys of its own - how one kind of
     * element looks, `- checkbox { - style = switch }` - as `--ov-<kind>-<key>`. A general key is
     * also written as `--ov-theme-<key>`: the stylesheet gives each kind of element the general
     * keys again from its own, `--ov-button-accent` or else `--ov-theme-accent`, and a variable
     * cannot fall back to itself. A key said in words is written again as the CSS values it means,
     * `--ov-<key>--<part>` (see `THEME_WORDS`). A kind's key that holds another kind's keys -
     * `- table { - button { ... } }` - is written as `--ov-table-button-*`, and handed on to the
     * buttons by each table they are in (`handOnKindsWithin`).
     */
    writeTheme(element, theme, prefix = '--ov-') {
        for (const key of theme.children || []) {
            if (!key?.name || key.name.startsWith('_')) continue
            // Each mode's colours, which the theme's own keys pick from by `mode`: read through
            // them, not by the stylesheet, and no kind of element.
            if (prefix === '--ov-' && (key.name === 'light' || key.name === 'dark')) continue
            // Files to load, not values the stylesheet reads - see `nameThemeFonts`.
            if (key.name === 'fonts' && prefix === '--ov-') {
                this.nameThemeFonts(key)
                continue
            }
            // Layers painted over the background colour, as one CSS background - see `backdropCss`.
            if (key.name === 'backdrop') {
                this.writeBackdrop(element, key, prefix, theme)
                continue
            }
            const value = this.contextValue(key)
            if (value !== null) {
                element.style.setProperty(`${prefix}${key.name}`, value)
                if (prefix === '--ov-') element.style.setProperty(`--ov-theme-${key.name}`, value)
                const words = THEME_WORDS[key.name]
                if (words) {
                    for (const [part, css] of Object.entries(words(String(value).trim()))) {
                        element.style.setProperty(`${prefix}${key.name}--${part}`, css)
                    }
                }
            } else if (Array.isArray(key.children) && key.children.length) {
                const holder = Object.keys(KINDS_HOLDING).find((kind) => prefix === `--ov-${kind}-`)
                if (holder && THEME_KINDS.includes(key.name)) {
                    if (!this._kindsHeld) this._kindsHeld = new Set()
                    this._kindsHeld.add(holder)
                }
                this.writeTheme(element, key, `${prefix}${key.name}-`)
            }
        }
    }

    /**
     * A theme's `backdrop` as a CSS `background-image` list: each layer in the order written, the
     * first drawn on top, as CSS draws a list of backgrounds. A layer of a kind the page does not
     * draw - `none`, to hide one handed down, or one yet to come - is left out, and a backdrop
     * with nothing left is `none`. See `backdropLayers` for the sizes and places that go with it.
     */
    backdropCss(backdrop, textColour = null) {
        return this.backdropLayers(backdrop, textColour).image
    }

    /**
     * A theme's `backdrop` as the CSS background lists it is painted with - `image`, and `size`,
     * `position` and `repeat` beside it, one item for each layer drawn - and `waiting`, the icons
     * still on their way, which are left out until they come.
     *
     * A `gradient` goes from `from` to `to` along `angle` (degrees, 180 top to bottom). The blend
     * is centred on `center`, a place along that direction, and is as wide as `sharpness` leaves
     * it: 0% across the whole length, 100% a hard edge. It covers the box as a background does.
     *
     * An `icon` draws `source` - what `<icon=...>` takes: a library icon, or an SVG beside the
     * document - once, in `colour` (the text's where it says none; an SVG of the document's keeps
     * its own colours unless given one), at `opacity`, `size` high (of the box's height; larger is
     * cropped by the box) and at `position`, a CSS background position.
     *
     * A `text` draws the words `text` says on one line, as an icon is drawn: in `colour`, at
     * `opacity`, the line `size` high (`1em`, the box's own letters' size) and at `position`;
     * `weight` makes it bold.
     *
     * `layers` is the same, one entry for each layer drawn, with its `name`, its `motion` - one of
     * `BACKDROP_MOTIONS`, or null for a still one - and `period`, in seconds, and for a gradient
     * what it is made of, so that `drawBackdropMotion` can draw it again in a box of its own.
     */
    backdropLayers(backdrop, textColour = null) {
        const lists = { image: [], size: [], position: [], repeat: [] }
        const layers = []
        const waiting = []
        const number = (node, otherwise) => {
            const said = parseFloat(this.contextValue(node))
            return Number.isFinite(said) ? said : otherwise
        }
        for (const layer of backdrop.children || []) {
            if (!layer?.name || layer.name.startsWith('_')) continue
            const key = (name) => (layer.children || []).find((k) => k?.name === name)
            const kind = this.contextValue(key('kind'))
            const motionSaid = String(this.contextValue(key('motion')) ?? '').trim()
            const motion = Object.hasOwn(BACKDROP_MOTIONS, motionSaid) ? motionSaid : null
            const periodSaid = /^(\d+(?:\.\d+)?)(ms|s)?$/.exec(String(this.contextValue(key('period')) ?? '').trim())
            const seconds = periodSaid ? parseFloat(periodSaid[1]) / (periodSaid[2] === 'ms' ? 1000 : 1) : 0
            const period = seconds > 0 ? seconds : (BACKDROP_MOTIONS[motion] || 0)
            const drawn = () => layers.push({
                name: layer.name, motion, period, gradient: null,
                image: lists.image.at(-1), size: lists.size.at(-1),
                position: lists.position.at(-1), repeat: lists.repeat.at(-1),
            })
            if (kind !== 'gradient' && kind !== 'icon' && kind !== 'text') continue
            const opacitySaid = String(this.contextValue(key('opacity')) ?? '').trim()
            let opacity = parseFloat(opacitySaid)
            if (opacitySaid.endsWith('%')) opacity /= 100
            opacity = Number.isFinite(opacity) ? Math.max(0, Math.min(1, opacity)) : 1
            // A bare number is a share of the box's height; anything else must be one CSS
            // length, and a place only words and lengths, so nothing can reach the other layers.
            const sizeOf = (otherwise) => {
                const said = String(this.contextValue(key('size')) ?? otherwise).trim()
                return /^\d+(\.\d+)?$/.test(said) ? `${said}%`
                    : /^\d+(\.\d+)?(%|px|em|rem|vh|vw|vmin|vmax)$/.test(said) ? said : otherwise
            }
            // Words, lengths and `calc()` of them: no comma, quote or `url`, which could reach
            // the other layers.
            const placeOf = () => {
                const said = String(this.contextValue(key('position')) ?? '').trim()
                return /^[a-z0-9.%\s()+*/-]+$/i.test(said) && !/url/i.test(said) ? said : 'center'
            }
            // How wide an icon is stretched, as `size` is read but a share of the box's width; null
            // where it says none, or nothing the page reads, and the icon keeps its shape.
            const widthOf = () => {
                const said = String(this.contextValue(key('width')) ?? '').trim()
                return /^\d+(\.\d+)?$/.test(said) ? `${said}%`
                    : /^\d+(\.\d+)?(%|px|em|rem|vh|vw|vmin|vmax)$/.test(said) ? said : null
            }
            if (kind === 'gradient') {
                const from = this.contextValue(key('from'))
                const to = this.contextValue(key('to'))
                if (from === null || to === null) continue
                const gradient = {
                    from, to,
                    angle: number(key('angle'), 180),
                    center: number(key('center'), 50),
                    width: 100 - Math.max(0, Math.min(100, number(key('sharpness'), 0))),
                }
                lists.image.push(this.gradientImage(gradient))
                // Given a `size`, the gradient fills a box that high (and `width` wide, or as
                // wide as high) at `position`, and keeps that size whatever the box it is
                // painted on grows to; without one it fills the whole box.
                const size = key('size') ? sizeOf(null) : null
                if (size) {
                    lists.size.push(`${widthOf() ?? size} ${size}`)
                    lists.position.push(placeOf())
                    lists.repeat.push('no-repeat')
                } else {
                    lists.size.push('auto')
                    lists.position.push('0% 0%')
                    lists.repeat.push('repeat')
                }
                drawn()
                layers.at(-1).gradient = gradient
                layers.at(-1).sized = Boolean(size)
                continue
            }
            const paint = (svg, size, width = null) => {
                const position = placeOf()
                lists.image.push(`url("data:image/svg+xml,${encodeURIComponent(svg)}")`)
                lists.size.push(`${width ?? 'auto'} ${size}`)
                lists.position.push(position)
                lists.repeat.push('no-repeat')
                drawn()
                if (motion === 'turn') layers.at(-1).origin = iconTurnOrigin(position, size, width)
            }
            if (kind === 'text') {
                // Words have no copies to scatter, so a sparkle draws nothing, as it does still.
                if (motion === 'sparkle') continue
                const colour = paintable(this.contextValue(key('color') || key('colour'))) ?? paintable(textColour)
                const svg = this.backdropTextSvg(this.contextValue(key('text')), colour, opacity,
                    this.contextValue(key('weight')))
                if (svg) paint(svg, sizeOf('1em'))
            } else {
                const colourOf = (parts) => {
                    const said = paintable(this.contextValue(key('color') || key('colour')) ?? parts.color)
                    return said ?? (parts.key ? paintable(textColour) : null)
                }
                if (motion === 'sparkle') {
                    // Drawn only as it moves, by `drawBackdropMotion`: still, there is nothing of
                    // it to paint, as its copies are where and while they show.
                    const sources = sparkleSources(this.contextValue(key('source')))
                    if (sources instanceof Promise) {
                        waiting.push(sources)
                        continue
                    }
                    const images = []
                    for (const source of sources) {
                        const parts = iconParts(source)
                        if (!parts.key && !parts.file) continue
                        const text = this.drawingHere(() => backdropIconText(parts))
                        if (text instanceof Promise) {
                            waiting.push(text)
                            continue
                        }
                        const svg = text && this.backdropIconSvg(text, colourOf(parts), opacity)
                        if (svg) images.push(`url("data:image/svg+xml,${encodeURIComponent(svg)}")`)
                    }
                    if (!images.length) continue
                    const count = Math.round(number(key('count'), SPARKLE_COUNT))
                    layers.push({
                        name: layer.name, motion, period, gradient: null,
                        sparkle: { images, count: Math.max(0, Math.min(SPARKLE_MOST, count)), size: sizeOf('5%') },
                    })
                    continue
                }
                const parts = iconParts(this.contextValue(key('source')))
                if (!parts.key && !parts.file) continue
                const text = this.drawingHere(() => backdropIconText(parts))
                if (text instanceof Promise) {
                    waiting.push(text)
                    continue
                }
                if (!text) continue
                const width = widthOf()
                const svg = this.backdropIconSvg(text, colourOf(parts), opacity, width !== null)
                if (!svg) continue
                paint(svg, sizeOf('100%'), width)
            }
        }
        if (!lists.image.length) return { image: 'none', size: 'auto', position: '0% 0%', repeat: 'repeat', layers, waiting }
        return {
            image: lists.image.join(', '),
            size: lists.size.join(', '),
            position: lists.position.join(', '),
            repeat: lists.repeat.join(', '),
            layers,
            waiting,
        }
    }

    /**
     * A backdrop's gradient as CSS. `scale` is how many times larger than the gradient the box it
     * is painted in is: the blend is drawn that much shorter, about the middle, so that it looks
     * the same and the box has room to move.
     */
    gradientImage(gradient, scale = 1) {
        const round = (n) => Math.round(n * 100) / 100
        const at = (place) => round(50 + (place - 50) / scale)
        const { from, to, angle, center, width } = gradient
        return `linear-gradient(${round(angle)}deg, ${from} ${at(center - width / 2)}%, ${to} ${at(center + width / 2)}%)`
    }

    /**
     * Where a layer of a theme's backdrop moves on its own (`motion`), the whole backdrop is drawn
     * in boxes of its own, one for each layer, inside a holder behind what the element shows: an
     * animation of a variable inside `--ov-backdrop` would restyle everything under the theme on
     * every frame, since a variable's `var()`s are filled in where it is said and then inherited.
     * The boxes only turn, move and fade (`rotate`, `translate`, `opacity`), which the browser
     * does without restyling or repainting. A gradient that turns or drifts is drawn in a square
     * as wide as the box's diagonal - larger for a drift - so that no edge of it ever shows.
     *
     * `element` is the one the theme was written on: the page's root, painted by the body, or a
     * container that paints a backdrop of its own. Drawn again, the boxes are kept, so a redraw
     * does not start them over; where nothing moves - or motion is not wanted there - the holder
     * goes and the backdrop is painted as a background again.
     */
    drawBackdropMotion(element) {
        if (!element || typeof document === 'undefined') return
        const root = element === document.documentElement
        const painter = root ? document.body : element
        if (!painter) return
        const layers = (root || element.classList.contains('ov-themed-backdrop')) ? (element._ovBackdropLayers || []) : []
        const moving = layers.some((layer) => layer.motion) && this.motionWanted(element)
        let holder = Array.from(painter.children).find((child) => child.classList.contains('ov-backdrop-motion'))
        painter.classList.toggle('ov-backdrop-moving', moving)
        if (!moving) {
            if (holder) holder.remove()
            if (painter.dataset.ovBackdropPlaced) {
                painter.style.position = ''
                delete painter.dataset.ovBackdropPlaced
            }
            return
        }
        if (!holder) {
            holder = document.createElement('div')
            holder.className = 'ov-backdrop-motion'
            holder.setAttribute('aria-hidden', 'true')
            painter.appendChild(holder)
        }
        // A container is given its holder before its children are drawn into it; it goes after
        // them once they are, so that the rules for a container's first child still find theirs.
        queueMicrotask(() => {
            if (holder.parentElement === painter && painter.lastElementChild !== holder) painter.appendChild(holder)
        })
        // The holder is placed over the element's box, which needs it to be placed itself.
        if (!root && !painter.dataset.ovBackdropPlaced) {
            const position = typeof getComputedStyle === 'function' ? getComputedStyle(painter).position : ''
            if (!position || position === 'static') {
                painter.style.position = 'relative'
                painter.dataset.ovBackdropPlaced = '1'
            }
        }
        const kept = new Map(Array.from(holder.children).map((box) => [box.dataset.layer, box]))
        // Last in the holder is drawn on top, as the first of a background list is.
        layers.slice().reverse().forEach((layer, index) => {
            let box = kept.get(layer.name)
            kept.delete(layer.name)
            if (!box) {
                box = document.createElement('div')
                box.dataset.layer = layer.name
            }
            if (layer.sparkle) {
                this.drawSparkles(box, layer)
                if (holder.children[index] !== box) holder.insertBefore(box, holder.children[index] || null)
                return
            }
            const square = layer.gradient && !layer.sized && (layer.motion === 'turn' || layer.motion === 'drift')
            const scale = layer.motion === 'drift' ? 1.5 : 1
            const className = ['ov-backdrop-layer', square ? 'ov-backdrop-square' : '',
                layer.motion ? `ov-backdrop-${layer.motion}` : ''].filter(Boolean).join(' ')
            if (box.className !== className) box.className = className
            const style = box.style
            style.backgroundImage = square ? this.gradientImage(layer.gradient, scale) : layer.image
            style.backgroundSize = square ? 'auto' : layer.size
            style.backgroundPosition = square ? 'center' : layer.position
            style.backgroundRepeat = square ? 'no-repeat' : layer.repeat
            style.setProperty('--ov-backdrop-scale', String(scale))
            style.setProperty('--ov-backdrop-period', `${layer.period || 1}s`)
            // An icon turns on its own middle; a gradient, drawn in a square, on the box's.
            style.transformOrigin = layer.origin || ''
            if (layer.motion === 'drift') {
                // Back and forth along the gradient, a quarter of the box's diagonal each way -
                // a share of the square's side, which is what `translate` takes a share of; an
                // icon from side to side.
                const reach = layer.gradient ? 25 / scale : 8
                const radians = (layer.gradient ? layer.gradient.angle : 90) * Math.PI / 180
                const round = (n) => Math.round(n * 100) / 100
                style.setProperty('--ov-backdrop-drift-x', `${round(Math.sin(radians) * reach)}%`)
                style.setProperty('--ov-backdrop-drift-y', `${round(-Math.cos(radians) * reach)}%`)
            }
            if (holder.children[index] !== box) holder.insertBefore(box, holder.children[index] || null)
        })
        for (const box of kept.values()) box.remove()
    }

    /**
     * A `sparkle` layer's box: `count` copies of its icons, each at a place and of an icon picked
     * at random, fading in and out over the layer's period, each at its own time. A copy is placed
     * anew each time it has faded out, so the sparkles wander over the box. Drawn again with the
     * same icons, count and size, the copies are kept as they are, so a redraw does not start them
     * over.
     */
    drawSparkles(box, layer) {
        const { images, count, size } = layer.sparkle
        const signature = sparkleSignature([layer])
        box.className = 'ov-backdrop-layer ov-backdrop-sparkles'
        box.style.setProperty('--ov-backdrop-period', `${layer.period || 1}s`)
        if (box.dataset.sparkle === signature) return
        box.dataset.sparkle = signature
        box.textContent = ''
        // A share of the box is a share of its height, as an icon layer's `size` is.
        box.style.setProperty('--ov-sparkle-side', size.endsWith('%') ? `${parseFloat(size)}cqh` : size)
        const place = (copy) => {
            copy.style.backgroundImage = images[Math.floor(Math.random() * images.length)]
            copy.style.left = `${(Math.random() * 100).toFixed(2)}%`
            copy.style.top = `${(Math.random() * 100).toFixed(2)}%`
        }
        for (let i = 0; i < count; i++) {
            const copy = document.createElement('i')
            // Started part way through, each at its own place in the round, so that they do not
            // all come in together the moment the page is drawn.
            copy.style.animationDelay = `${(-Math.random() * (layer.period || 1)).toFixed(2)}s`
            place(copy)
            copy.addEventListener('animationiteration', () => place(copy))
            box.appendChild(copy)
        }
    }

    /**
     * An icon's SVG as a backdrop draws it: what it paints in `currentColor` in `colour` - an
     * image has no text colour of its own - and the whole at `opacity`; `stretched`, made to fill
     * whatever box it is drawn in rather than keep its shape. Null for text that is no SVG, or a
     * colour the page does not accept.
     */
    backdropIconSvg(text, colour, opacity, stretched = false) {
        const paint = colour === null || colour === undefined ? null : String(colour).trim()
        if (paint !== null && !new RegExp(`^${COLOR_VALUE}$`).test(paint)) return null
        if (typeof DOMParser === 'undefined' || typeof XMLSerializer === 'undefined') return null
        const parsed = new DOMParser().parseFromString(text, 'image/svg+xml')
        const svg = parsed.documentElement
        if (!svg || svg.localName !== 'svg' || parsed.getElementsByTagName('parsererror').length) return null
        if (paint) {
            for (const el of [svg, ...svg.querySelectorAll('*')]) {
                for (const attr of ['fill', 'stroke', 'color']) {
                    if (el.getAttribute(attr) === 'currentColor') el.setAttribute(attr, paint)
                }
            }
        }
        if (opacity < 1) svg.setAttribute('opacity', String(opacity))
        if (stretched) {
            svg.setAttribute('preserveAspectRatio', 'none')
            // Drawn out one way only, a line icon's strokes would thicken along that way; they
            // keep one width instead, so a stretched icon still looks drawn with one pen.
            for (const el of svg.querySelectorAll('path, line, polyline, polygon, rect, circle, ellipse')) {
                el.setAttribute('vector-effect', 'non-scaling-stroke')
            }
        }
        return new XMLSerializer().serializeToString(svg)
    }

    /**
     * Words as a backdrop draws them: one line of `text` in `colour` at `opacity`, `weight` bold or
     * a number, in an SVG as wide as the line, so that sized by its height it keeps its letters'
     * proportions. Null for no words, or a colour the page does not accept.
     */
    backdropTextSvg(text, colour, opacity, weight) {
        const words = String(text ?? '').replace(/\s+/g, ' ').trim()
        if (!words) return null
        const paint = colour === null || colour === undefined ? 'currentColor' : String(colour).trim()
        if (paint !== 'currentColor' && !new RegExp(`^${COLOR_VALUE}$`).test(paint)) return null
        const weightSaid = String(weight ?? '').trim()
        const bold = /^(bold|bolder|[1-9]00)$/.test(weightSaid) ? weightSaid : 'normal'
        // Measured where the page can, at the font the SVG names; else about how wide such
        // letters are, which only leaves a little room at the end.
        const font = 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif'
        const SIZE = 100
        let width = words.length * SIZE * 0.6
        if (typeof OffscreenCanvas !== 'undefined') {
            const measure = new OffscreenCanvas(1, 1).getContext('2d')
            if (measure) {
                measure.font = `${bold} ${SIZE}px ${font}`
                width = measure.measureText(words).width
            }
        }
        width = Math.ceil(width) + 4
        const escape = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;').replace(/'/g, '&apos;')
        const fade = opacity < 1 ? ` opacity="${opacity}"` : ''
        return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${SIZE * 1.25}"${fade}>` +
            `<text x="2" y="${SIZE}" font-size="${SIZE}" font-weight="${bold}" font-family="${escape(font)}" ` +
            `fill="${escape(paint)}">${escape(words)}</text></svg>`
    }

    /**
     * Writes a theme's `backdrop` as `<prefix>backdrop` and the lists painted with it, `-size`,
     * `-position` and `-repeat`. An icon still on its way is drawn once it comes, and a container
     * it gives a backdrop of its own is then painted with it.
     */
    writeBackdrop(element, backdrop, prefix, theme) {
        // A text colour that only hands on another, as `inherit` does, is no colour inside an
        // image, so the one it hands on is looked for further up.
        const said = this.contextValue((theme?.children || []).find((k) => k?.name === 'text'))
        let textColour = paintable(said) || paintable(element.style.getPropertyValue('--ov-text'))
        for (let at = element.parentElement; !textColour && at; at = at.parentElement) {
            textColour = paintable(at.style && at.style.getPropertyValue('--ov-text'))
        }
        textColour = textColour ||
            (document.body && typeof getComputedStyle === 'function' ? getComputedStyle(document.body).color : null) || null
        const layers = this.backdropLayers(backdrop, textColour)
        element.style.setProperty(`${prefix}backdrop`, layers.image)
        element.style.setProperty(`${prefix}backdrop-size`, layers.size)
        element.style.setProperty(`${prefix}backdrop-position`, layers.position)
        element.style.setProperty(`${prefix}backdrop-repeat`, layers.repeat)
        // A sparkle paints nothing into the lists above, so what it is is said beside them: a
        // container whose backdrop differs from the one around it only by a sparkle still has
        // a backdrop of its own.
        element.style.setProperty(`${prefix}backdrop-sparkle`, sparkleSignature(layers.layers))
        if (prefix === '--ov-') element._ovBackdropLayers = layers.layers
        if (!layers.waiting.length) return
        Promise.all(layers.waiting).then(() => {
            if (!element.isConnected) return
            this.writeBackdrop(element, backdrop, prefix, theme)
            if (prefix !== '--ov-') return
            if (element === this.styleTop()) return this.drawBackdropMotion(element)
            const own = this.ownBackdrop(element)
            element.classList.toggle('ov-themed-backdrop', own)
            if (own) element.classList.add('ov-themed-background')
            this.drawBackdropMotion(element)
        })
    }

    /**
     * What a theme says of the kinds inside a table or a tab bar, handed to what is
     * inside this one: `--ov-table-button-height` from the nearest theme above that says it,
     * written on the table as `--ov-button-height`, which the buttons in it read as they read any.
     * A container inside the table that says how buttons look is nearer still, and wins.
     */
    handOnKindsWithin(element, kind) {
        if (!this._kindsHeld || !this._kindsHeld.has(kind)) return
        const prefix = `--ov-${kind}-`
        const seen = new Set()
        for (let at = element.parentElement; at; at = at.parentElement) {
            if (!at.style) continue
            for (const name of Array.from(at.style)) {
                if (!name.startsWith(prefix)) continue
                const rest = name.slice(prefix.length)
                if (seen.has(rest) || !THEME_KINDS.some((inner) => rest.startsWith(`${inner}-`))) continue
                seen.add(rest)
                element.style.setProperty(`--ov-${rest}`, at.style.getPropertyValue(name))
            }
        }
    }

    /**
     * Draw a field's checkbox in the look the theme around it gives checkboxes - a box, or a switch
     * where `checkbox/style` is `switch` - and a button in the way it answers hover, `button/hover`.
     * A CSS variable cannot choose a selector, so the page reads the nearest `--ov-checkbox-style`
     * or `--ov-button-hover` and marks the element - but only once it is in the page:
     * most of what is drawn is drawn into a wrapper first, and which theme it is under is known
     * only from where it lands. Every caller puts what it drew in place before it returns, so the
     * boxes drawn in one go are all decided together a microtask later, a walk up each.
     */
    drawInKindLook(box) {
        if (!this._lookPending) {
            this._lookPending = []
            queueMicrotask(() => this.applyKindLooks())
        }
        this._lookPending.push(box)
    }

    applyKindLooks() {
        const pending = this._lookPending || []
        this._lookPending = null
        // What holds other kinds first, so that a table's buttons are marked from what the table
        // says of buttons.
        for (const box of pending) {
            if (!box.isConnected) continue
            const holder = Object.keys(KINDS_HOLDING).find((kind) => box.matches(KINDS_HOLDING[kind]))
            if (holder) this.handOnKindsWithin(box, holder)
        }
        for (const box of pending) {
            if (!box.isConnected) continue
            if (box.classList.contains('overseer-button')) {
                const hover = this.themeAbove(box, 'button-hover')
                for (const way of BUTTON_HOVERS) box.classList.toggle(`ov-hover-${way}`, way === hover)
                // A button the document coloured itself keeps its colours whatever the theme's style.
                const style = box.dataset.ownColour ? null : this.themeAbove(box, 'button-style')
                for (const way of BUTTON_STYLES) box.classList.toggle(`ov-style-${way}`, way === style)
                const label = this.themeAbove(box, 'button-label')
                if (label && !BUTTON_STYLES.includes(style) && !box.dataset.ownText) box.style.color = label
                // The theme's `button/backdrop`, over whatever colour the button's state gives
                // it. Inline, because every state the stylesheet gives a button sets its whole
                // `background`; a variable, so that it follows the theme it is drawn in.
                if (this.themeAbove(box, 'button-backdrop')) {
                    box.style.backgroundImage = 'var(--ov-button-backdrop)'
                    box.style.backgroundSize = 'var(--ov-button-backdrop-size, auto)'
                    box.style.backgroundPosition = 'var(--ov-button-backdrop-position, 0% 0%)'
                    box.style.backgroundRepeat = 'var(--ov-button-backdrop-repeat, repeat)'
                }
            } else if (box.matches('input[type="checkbox"]')) {
                box.classList.toggle('ov-switch', this.themeAbove(box, 'checkbox-style') === 'switch')
            }
        }
    }

    /** A theme key as the nearest element above that says it has it, or the page's root. */
    themeAbove(element, key) {
        const name = `--ov-${key}`
        for (let at = element.parentElement; at; at = at.parentElement) {
            const said = at.style && at.style.getPropertyValue(name)
            if (said) return said.trim()
        }
        return null
    }

    /** Whether a container's backdrop sparkles otherwise than the one around it. */
    ownSparkle(element, above = this.themeAbove(element, 'backdrop-sparkle') || 'none') {
        const own = element.style.getPropertyValue('--ov-backdrop-sparkle').trim() || above
        return own !== above
    }

    /** Whether a container's backdrop is other than the one around it, and so is painted by it. */
    ownBackdrop(element) {
        return element.style.getPropertyValue('--ov-backdrop').trim() !== (this.themeAbove(element, 'backdrop') || 'none') ||
            this.ownSparkle(element)
    }

    /** A theme key as the element itself says it, or else the nearest element above. */
    themeAt(element, key) {
        const own = element.style && element.style.getPropertyValue(`--ov-${key}`)
        return own ? own.trim() : this.themeAbove(element, key)
    }

    /** Whether motion is wanted where this element is: the theme's `motion`, and the system's. */
    motionWanted(element) {
        if (this.themeAt(element, 'motion') === 'none') return false
        try {
            if (typeof window !== 'undefined' && window.matchMedia &&
                window.matchMedia('(prefers-reduced-motion: reduce)').matches) return false
        } catch (_) { /* a page without media queries moves */ }
        return true
    }

    /**
     * A node's `motion=`, a named motion. A looping one (`pulse`) is drawn for as long as the value
     * names it. One played once (`pop`, `shake`, `fade`, `burst`) plays when the worked-out value
     * changes to it - never because the node was drawn again, which an unrelated press does to
     * whole containers: the value last seen is remembered by the document and the node's address,
     * across every redraw. An address seen for the first time plays nothing, so opening a document
     * does not play every motion in it. `name:<anything>` is the motion `name`, the rest only there
     * to give a new value, so that the same motion can be played again.
     */
    applyMotion(element, node, path) {
        if (!element || !element.classList || !node?.parameters || node.parameters.motion === undefined) return
        // A formula not worked out yet says nothing - not even that the motion has changed.
        if (this.parameterHasFormula(node, 'motion') && node.parameters._computed_motion === undefined) return
        const said = String(this.getParameterValue(node, 'motion') ?? '').trim()
        const name = said.split(':')[0].trim().toLowerCase()
        if (!this._motionsSeen) this._motionsSeen = new Map()
        const file = (typeof window !== 'undefined' && this.app && this.app.currentFile) || ''
        const key = `${file}\n${JSON.stringify(Array.isArray(path) ? path : [])}`
        const seen = this._motionsSeen.has(key)
        const before = this._motionsSeen.get(key)
        this._motionsSeen.set(key, said)

        for (const way of MOTIONS_LOOPING) element.classList.toggle(`ov-motion-${way}`, way === name)
        if (!MOTIONS_ONCE.includes(name) || !seen || before === said) return
        // Whether motion is wanted is known only once the element is in the page, under its theme.
        queueMicrotask(() => {
            if (!element.isConnected || !this.motionWanted(element)) return
            this.playMotionOnce(element, name)
        })
    }

    /**
     * A node's `ease=`, a duration: whenever its colours, shadow or opacity change, they ease from
     * what was drawn before to what is drawn now. A redraw puts a new element in place of the old
     * one, so a CSS transition has nothing to start from; the values last drawn are remembered by
     * the document and the node's address instead, as `motion` remembers its own. Where the old
     * element is still easing, it is still in the page while its replacement is drawn, and the new
     * element starts from where the old one had got to. An address seen for the first time eases
     * nothing, so opening a document does not animate.
     */
    applyEase(element, node, path) {
        if (!element || !node?.parameters || node.parameters.ease === undefined) return
        if (this.parameterHasFormula(node, 'ease') && node.parameters._computed_ease === undefined) return
        const duration = easeDuration(this.getParameterValue(node, 'ease'))
        if (!this._easesSeen) this._easesSeen = new Map()
        const file = (typeof window !== 'undefined' && this.app && this.app.currentFile) || ''
        const key = `${file}\n${JSON.stringify(Array.isArray(path) ? path : [])}`
        const seen = this._easesSeen.get(key)
        let from = seen ? seen.values : null
        // Read now, while an old element still easing is in the page: once it is replaced, where
        // its easing had got to is lost. One not easing is where it was last drawn, and is not read,
        // which on a board of hundreds of cells would work out the style of each.
        if (seen && seen.animation && seen.animation.playState === 'running' && seen.element.isConnected) {
            try { from = easedValues(seen.element) } catch (_) { /* the values last drawn will do */ }
        }
        const entry = { element, values: from, animation: null }
        this._easesSeen.set(key, entry)
        queueMicrotask(() => {
            if (this._easesSeen.get(key) !== entry || !element.isConnected) return
            // An element patched in place may still be easing towards its old value; what it is
            // drawn as now is read without that easing.
            if (seen && seen.animation && seen.element === element) seen.animation.cancel()
            let to
            try { to = easedValues(element) } catch (_) { return }
            entry.values = to
            if (!from || !duration || typeof element.animate !== 'function' || !this.motionWanted(element)) return
            const start = {}
            const end = {}
            for (const property of EASED_PROPERTIES) {
                if (from[property] === to[property]) continue
                start[property] = from[property]
                end[property] = to[property]
            }
            if (!Object.keys(end).length) return
            entry.animation = element.animate([start, end], { duration, easing: 'ease-out' })
        })
    }

    /** One motion played on an element, its class taken off again once it has run. */
    playMotionOnce(element, name) {
        const cls = `ov-motion-${name}`
        for (const way of MOTIONS_ONCE) element.classList.remove(`ov-motion-${way}`)
        // Read the layout between taking the class off and putting it back, or the browser sees
        // no change and plays nothing.
        void element.offsetWidth
        element.classList.add(cls)
        const placed = name === 'burst' ? this.anchorOverlays(element) : () => {}
        let dots = null
        if (name === 'burst') {
            dots = document.createElement('span')
            dots.className = 'ov-burst'
            dots.setAttribute('aria-hidden', 'true')
            for (let i = 0; i < BURST_DOTS; i++) {
                const dot = document.createElement('i')
                dot.style.setProperty('--ov-burst-angle', `${Math.round(i * 360 / BURST_DOTS)}deg`)
                dots.appendChild(dot)
            }
            element.appendChild(dots)
        }
        // A timer as well as `animationend`: an element that never draws - hidden, or under a
        // stylesheet that turned the motion off - sends no event.
        let done = false
        const end = () => {
            if (done) return
            done = true
            element.classList.remove(cls)
            if (dots) dots.remove()
            placed()
        }
        element.addEventListener('animationend', (event) => { if (event.target === element || event.target === dots?.lastChild) end() })
        setTimeout(end, 1000)
    }

    /**
     * Makes an element the place what is drawn over it - a burst, a hold's fill - is positioned
     * from, if it is not one already, and gives back what undoes that.
     */
    anchorOverlays(element) {
        if (element.classList.contains('ov-overlay-anchor')) return () => {}
        let position = ''
        try { position = getComputedStyle(element).position } catch (_) { /* no layout */ }
        if (position && position !== 'static') return () => {}
        element.classList.add('ov-overlay-anchor')
        return () => element.classList.remove('ov-overlay-anchor')
    }

    /**
     * What a hold under way looks like, the theme's `hold/style`: a fill or a ring that grows over
     * the hold time, drawn over the element and taken off when the press ends one way or another.
     * Where motion is not wanted it is a still tint for as long as the press lasts. `hold/particles
     * = dots` adds dots flying out from the middle for as long as it lasts, where motion is wanted.
     */
    showHoldFill(element, ms) {
        this.hideHoldFill(element)
        const moving = this.motionWanted(element)
        const overlay = (className) => {
            const span = document.createElement('span')
            span.className = `ov-hold ${className}`
            span.setAttribute('aria-hidden', 'true')
            span.style.setProperty('--ov-hold-time', `${ms}ms`)
            span._unanchor = this.anchorOverlays(element)
            element.appendChild(span)
            return span
        }
        const style = this.themeAt(element, 'hold-style')
        if (HOLD_STYLES.includes(style)) {
            const fill = overlay(`ov-hold-${style}`)
            if (!moving) fill.classList.add('ov-hold-still')
        }
        if (this.themeAt(element, 'hold-particles') === 'dots' && moving) {
            const dots = overlay('ov-hold-dots')
            for (let i = 0; i < HOLD_DOTS; i++) {
                const dot = document.createElement('i')
                // Each a little after the one before, and about a quarter of the way round from it,
                // so the stream comes out all round rather than in a ring at a time.
                dot.style.setProperty('--ov-burst-angle', `${(i * 97) % 360}deg`)
                dot.style.setProperty('--ov-hold-dot-delay', `${i * 50}ms`)
                dots.appendChild(dot)
            }
        }
    }

    hideHoldFill(element) {
        for (const fill of element.querySelectorAll(':scope > .ov-hold')) {
            if (fill._unanchor) fill._unanchor()
            fill.remove()
        }
    }

    /** The document's own top: what it wrote there last time is taken off first. */
    applyDocumentContexts(nodes) {
        const root = this.styleTop()
        if (!root || !root.style) return
        for (const name of Array.from(root.style)) {
            if (name.startsWith('--ov-')) root.style.removeProperty(name)
        }
        delete root.dataset.ovMode
        root._ovBackdropLayers = null
        this._fontsNamed = new Set()
        this.applyContexts(root, Array.isArray(nodes) ? nodes : [])
        this.drawBackdropMotion(root)
    }

    /**
     * The fonts a theme names, each key a family and its value a file in the folders themes are
     * kept in: each is fetched once and added to the page under the family's name, which the
     * theme's `font` and `mono` then name like any installed one. One refused or missing is left
     * out, and the next family in the list is drawn in its place.
     */
    nameThemeFonts(fonts) {
        if (typeof FontFace === 'undefined' || typeof document === 'undefined' || !document.fonts) return
        if (!this._fontsNamed) this._fontsNamed = new Set()
        for (const key of fonts.children || []) {
            const family = key?.name
            const file = this.contextValue(key)
            if (!family || family.startsWith('_') || typeof file !== 'string' || !file) continue
            const at = `${family}\n${file}`
            this._fontsNamed.add(at)
            const known = themeFonts.get(at)
            if (known instanceof FontFace) {
                document.fonts.add(known)
                continue
            }
            if (known !== undefined) continue
            themeFonts.set(at, invoke('load_overseer_font', { font: file })
                .then((got) => {
                    if (!got || typeof got.data !== 'string' || !/^font\//.test(got.mime || '')) return null
                    const bytes = Uint8Array.from(atob(got.data), (c) => c.charCodeAt(0))
                    return new FontFace(family, bytes.buffer).load()
                })
                .catch(() => null)
                .then((face) => {
                    themeFonts.set(at, face)
                    // A theme that stopped naming it while it was on its way does not get it.
                    if (face && this._fontsNamed?.has(at)) document.fonts.add(face)
                }))
        }
    }

    /** Takes off the page the fonts no theme drawn there names any more. */
    dropUnnamedFonts() {
        if (typeof FontFace === 'undefined' || typeof document === 'undefined' || !document.fonts) return
        for (const [at, face] of themeFonts) {
            if (face instanceof FontFace && !this._fontsNamed?.has(at)) document.fonts.delete(face)
        }
    }

    isContextCopy(node) {
        const marked = node?.parameters?._context_copy
        return marked === true || (marked && typeof marked === 'object' && marked.Boolean === true)
    }

    /** A context's value as CSS can take it, worked out where it has a formula; null for none. */
    contextValue(node) {
        if (!node) return null
        const params = node.parameters || {}
        const raw = params._computed_value !== undefined ? params._computed_value : params.value
        if (raw === undefined || raw === null) return null
        if (typeof raw === 'object') {
            if (raw.Color !== undefined) return this.convertColorValue(raw)
            for (const kind of ['String', 'Integer', 'Float', 'Boolean']) {
                if (raw[kind] !== undefined) return this.convertColorValue(String(raw[kind]))
            }
            return null
        }
        return this.convertColorValue(String(raw))
    }

    convertColorValue(colorParam) {
        // Handle different color value types from the Rust backend
        if (typeof colorParam === 'string') {
            // Support 8-digit hex (#RRGGBBAA) by converting to rgba() for wider compatibility
            const hex = colorParam.trim()
            const m = /^#([0-9a-fA-F]{8})$/.exec(hex)
            if (m) {
                const h = m[1]
                const r = parseInt(h.slice(0, 2), 16)
                const g = parseInt(h.slice(2, 4), 16)
                const b = parseInt(h.slice(4, 6), 16)
                const a = parseInt(h.slice(6, 8), 16) / 255
                return `rgba(${r}, ${g}, ${b}, ${a})`
            }
            return colorParam // Legacy string colors
        }
        
        if (typeof colorParam === 'object' && colorParam !== null) {
            // Wrapped enum variant: { Color: { ... } }
            if (colorParam.Color) {
                const color = colorParam.Color
                if (color.Hex) return color.Hex
                if (color.Named) return color.Named
                if (color.Rgb) {
                    const [r, g, b] = color.Rgb
                    const r255 = Math.round(r * 255)
                    const g255 = Math.round(g * 255)
                    const b255 = Math.round(b * 255)
                    return `rgb(${r255}, ${g255}, ${b255})`
                }
            }
            // Unwrapped inner variant: { Hex: "#..." } | { Named: "blue" } | { Rgb: [r,g,b] }
            if (colorParam.Hex) return colorParam.Hex
            if (colorParam.Named) return colorParam.Named
            if (colorParam.Rgb) {
                const [r, g, b] = colorParam.Rgb
                const r255 = Math.round(r * 255)
                const g255 = Math.round(g * 255)
                const b255 = Math.round(b * 255)
                return `rgb(${r255}, ${g255}, ${b255})`
            }
        }
        
        return colorParam // Fallback
    }

    convertCssSizeValue(sizeParam) {
        // Handle different CSS size value types from the Rust backend
        // A unit variant comes as its bare name, "Auto" or "FitContent", wrapped or not.
        const unitVariants = { Auto: 'auto', FitContent: 'fit-content' }
        // A size without a unit is in pixels: `width=150` comes as { Integer: 150 }, or as 150
        // once read through `getParameterValue`, and a bare number is no CSS length.
        const bare = (typeof sizeParam === 'object' && sizeParam !== null)
            ? (sizeParam.Integer ?? sizeParam.Float) : sizeParam
        if (typeof bare === 'number' && Number.isFinite(bare)) return `${bare}px`
        if (typeof sizeParam === 'string') {
            return unitVariants[sizeParam] || sizeParam // Legacy string sizes
        }

        if (typeof sizeParam === 'object' && sizeParam !== null) {
            if (typeof sizeParam.CssSize === 'string') return unitVariants[sizeParam.CssSize] || sizeParam.CssSize
            // Wrapped enum variant: { CssSize: { ... } }
            if (sizeParam.CssSize) {
                const size = sizeParam.CssSize
                if (size.Pixels !== undefined) return `${size.Pixels}px`
                if (size.Percentage !== undefined) return `${size.Percentage}%`
                if (size.Em !== undefined) return `${size.Em}em`
                if (size.Rem !== undefined) return `${size.Rem}rem`
                if (size.ViewportWidth !== undefined) return `${size.ViewportWidth}vw`
                if (size.ViewportHeight !== undefined) return `${size.ViewportHeight}vh`
                if (size.Auto !== undefined) return 'auto'
                if (size.FitContent !== undefined) return 'fit-content'
                if (size.Fraction !== undefined) return `${size.Fraction}fr`
            }
            // Unwrapped inner variant: { Pixels: n } | { Percentage: n } | ...
            if (sizeParam.Pixels !== undefined) return `${sizeParam.Pixels}px`
            if (sizeParam.Percentage !== undefined) return `${sizeParam.Percentage}%`
            if (sizeParam.Em !== undefined) return `${sizeParam.Em}em`
            if (sizeParam.Rem !== undefined) return `${sizeParam.Rem}rem`
            if (sizeParam.ViewportWidth !== undefined) return `${sizeParam.ViewportWidth}vw`
            if (sizeParam.ViewportHeight !== undefined) return `${sizeParam.ViewportHeight}vh`
            if (sizeParam.Auto !== undefined) return 'auto'
            if (sizeParam.FitContent !== undefined) return 'fit-content'
            if (sizeParam.Fraction !== undefined) return `${sizeParam.Fraction}fr`
        }
        
        return sizeParam // Fallback
    }

    /** A stated overflow as the CSS keyword it names, or nothing for anything else. */
    overflowValue(node, name) {
        let v = this.getParameterValue(node, name)
        if (v && typeof v === 'object') v = v.CssSize !== undefined ? v.CssSize : v.String
        if (typeof v !== 'string') return null
        v = v.trim().toLowerCase()
        return /^(visible|hidden|clip|scroll|auto)$/.test(v) ? v : null
    }

    convertBorderStyleValue(borderParam) {
        // Handle different border style value types from the Rust backend
        if (typeof borderParam === 'string') {
            // Accept common keywords; normalize 'none' to CSS none
            if (borderParam.toLowerCase() === 'none') return 'none'
            if (borderParam.toLowerCase() === 'default') return ''
            return borderParam // Legacy string borders
        }
        
        if (typeof borderParam === 'object' && borderParam !== null) {
            if (borderParam.BorderStyle) {
                const style = borderParam.BorderStyle
                if (style === 'None') return 'none'
                if (style === 'Default') return '' // Use default browser styling
                if (style.Solid) {
                    const [thickness, color] = style.Solid
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} solid ${colorStr}`
                }
                if (style.Dashed) {
                    const [thickness, color] = style.Dashed
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} dashed ${colorStr}`
                }
                if (style.Dotted) {
                    const [thickness, color] = style.Dotted
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} dotted ${colorStr}`
                }
            }
        }
        
        return borderParam // Fallback
    }

    isBorderNone(borderParam) {
        if (borderParam === undefined || borderParam === null) return false
        if (typeof borderParam === 'string') return borderParam.toLowerCase() === 'none'
        if (typeof borderParam === 'object') {
            // Wrapped enum
            if (borderParam.BorderStyle) {
                const style = borderParam.BorderStyle
                if (style === 'None') return true
                // Unwrapped spellings sometimes serialize as { None: null }
                if (style.None !== undefined) return true
            }
            // Alternative shape: { BorderStyle: { None: null } }
            if (borderParam.None !== undefined) return true
        }
        return false
    }

    getNodeValue(node) {
        // If the node itself is a string, return it
        if (typeof node === 'string') {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: node is a string:', node);
            return node
        }

        // Prefer raw value when it is not a Formula; otherwise defer to computed
        if (node.parameters && node.parameters["value"] !== undefined) {
        const raw = node.parameters["value"]
            const isFormula = typeof raw === 'object' && raw !== null && raw.Formula !== undefined
            if (!isFormula) {
                if (typeof raw === 'string') {
                    // Treat literal "Null" as explicit null and use fallback
                    if (raw.trim().toLowerCase() === 'null') {
                        try {
                            const fb = node.parameters?._computed_fallback
                            if (fb && typeof fb === 'object') {
                                if (fb.String !== undefined) return fb.String
                                if (fb.Integer !== undefined) return String(fb.Integer)
                                if (fb.Float !== undefined) return String(fb.Float)
                                if (fb.Boolean !== undefined) return String(fb.Boolean)
                                if (fb.Date !== undefined) return fb.Date
                                if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                            } else if (typeof fb === 'string') {
                                return fb
                            }
                            const rawFb = node.parameters?.fallback
                            if (rawFb && typeof rawFb === 'object') {
                                if (rawFb.String !== undefined) return rawFb.String
                                if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                                if (rawFb.Float !== undefined) return String(rawFb.Float)
                                if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                                if (rawFb.Date !== undefined) return rawFb.Date
                                if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                            } else if (typeof rawFb === 'string') {
                                return rawFb
                            }
                        } catch(_) { /* fall through */ }
                        return ''
                    }
                    const nt = (node.node_type || node.type || '').toLowerCase()
                    if (nt === 'timestamp') return this.formatTimestampValue(node, raw)
                    return raw
                }
                if (typeof raw === 'object' && raw !== null) {
            if (raw.Null !== undefined) {
                        // If value is explicitly Null, try to surface fallback (computed first, then raw)
                        try {
                            const fb = node.parameters?._computed_fallback
                            if (fb && typeof fb === 'object') {
                                if (fb.String !== undefined) return fb.String
                                if (fb.Integer !== undefined) return String(fb.Integer)
                                if (fb.Float !== undefined) return String(fb.Float)
                                if (fb.Boolean !== undefined) return String(fb.Boolean)
                                if (fb.Date !== undefined) return fb.Date
                                if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                            } else if (typeof fb === 'string') {
                                return fb
                            }
                            const rawFb = node.parameters?.fallback
                            if (rawFb && typeof rawFb === 'object') {
                                if (rawFb.String !== undefined) return rawFb.String
                                if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                                if (rawFb.Float !== undefined) return String(rawFb.Float)
                                if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                                if (rawFb.Date !== undefined) return rawFb.Date
                                if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                            } else if (typeof rawFb === 'string') {
                                return rawFb
                            }
                        } catch (_) { /* ignore and fall through to blank */ }
                        return ''
                    }
                    if (raw.String !== undefined) return raw.String
                    if (raw.Integer !== undefined) return raw.Integer.toString()
                    if (raw.Float !== undefined) return raw.Float.toString()
                    if (raw.Boolean !== undefined) return raw.Boolean.toString()
                    if (raw.Date !== undefined) return raw.Date
                    if (raw.Timestamp !== undefined) return this.formatTimestampValue(node, raw.Timestamp)
                }
                return String(raw)
            }
            // It's a Formula: do not surface raw formula text; fall through to computed or blank
        }

        // Use computed value if present
        if (node.parameters && node.parameters["_computed_value"] !== undefined) {
            const value = node.parameters["_computed_value"]
            if (typeof value === 'string') {
                // Some backends may serialize explicit Null as the literal string "Null"
                // Treat this as an explicit null and surface fallback instead of showing "Null" to users.
                if (value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through to blank */ }
                    return ''
                }
                return value
            }
            if (typeof value === 'object') {
                if (value && value.Null !== undefined) return ''
                if (value.String !== undefined) return value.String
                if (value.Integer !== undefined) return value.Integer.toString()
                if (value.Float !== undefined) return value.Float.toString()
                if (value.Boolean !== undefined) return value.Boolean.toString()
                if (value.Date !== undefined) return value.Date
                if (value.Timestamp !== undefined) return this.formatTimestampValue(node, value.Timestamp)
                // Computed value should not be a Formula at display time; if it is, do not show literal
                if (value.Formula !== undefined) return ''
            }
            return value.toString()
        }

        // Try parameters["value"] next
        if (node.parameters && node.parameters["value"] !== undefined) {
            const value = node.parameters["value"]
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found parameters["value"]:', value, 'in node:', node);
            if (typeof value === 'string') {
                // Guard against literal "Null" strings produced upstream
                if (value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through */ }
                    return ''
                }
                // If this node is a timestamp-typed field, format string value as timestamp
                const nt = (node.node_type || node.type || '').toLowerCase()
                if (nt === 'timestamp') return this.formatTimestampValue(node, value)
                return value
            }
            if (typeof value === 'object') {
                if (value && value.Null !== undefined) return ''
                if (value.String !== undefined) return value.String
                if (value.Integer !== undefined) return value.Integer.toString()
                if (value.Float !== undefined) return value.Float.toString()
                if (value.Boolean !== undefined) return value.Boolean.toString()
                if (value.Date !== undefined) return value.Date
                if (value.Timestamp !== undefined) return this.formatTimestampValue(node, value.Timestamp)
                if (value.Formula !== undefined) return ''
            }
            return value.toString()
        }

        // Fallback: check node.value directly
    if (node.value !== undefined && node.value !== null) {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found node.value:', node.value, 'in node:', node);
            if (typeof node.value === 'string') {
                // Guard against literal "Null" strings produced upstream
                if (node.value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through */ }
                    return ''
                }
                return node.value
            }
            if (typeof node.value === 'object') {
                if (node.value && node.value.Null !== undefined) return ''
                if (node.value.String !== undefined) return node.value.String
                if (node.value.Integer !== undefined) return node.value.Integer.toString()
                if (node.value.Float !== undefined) return node.value.Float.toString()
                if (node.value.Boolean !== undefined) return node.value.Boolean.toString()
                if (node.value.Date !== undefined) return node.value.Date
                if (node.value.Timestamp !== undefined) return this.formatTimestampValue(node, node.value.Timestamp)
        if (node.value.Formula !== undefined) return ''
            }
            return node.value.toString()
        }

        // Fallback: check node.String (for string nodes)
        if (node.String !== undefined && node.String !== null) {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found node.String:', node.String, 'in node:', node);
            return node.String
        }

        // As a last resort, return the first string property that isn't a metadata field.
        // What the page and the server keep on a node for themselves is not a value: a field
        // with no value drew its `__uid` here, the id the page gives every node.
        if (typeof node === 'object' && node !== null) {
            const skip = new Set(['name', 'type', 'node_type', 'parameters', 'children', 'label', 'template', 'source_id'])
            for (const key in node) {
                if (!skip.has(key) && !key.startsWith('_') && typeof node[key] === 'string') {
                    if (DEBUG_MODE) console.log(`[DEBUG] getNodeValue: found string property '${key}' in node:`, node);
                    return node[key]
                }
            }
        }

        if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: no value found for node:', node);
        return null
    }

    // Format a RFC3339 timestamp string according to node parameters 'format' or 'precision'
    // Render in the user's local timezone (serialization remains UTC).
    // format overrides precision when provided.
    // Supported precision: 'seconds' (default), 'minutes', 'hours', 'days'
    // Supported format: 'datetime' (YYYY-MM-DD HH:MM:SS), 'date', 'time', 'iso'
    formatTimestampValue(node, rfc3339) {
        if (!rfc3339 || typeof rfc3339 !== 'string') return rfc3339
        // Parse to a Date to get local components
        const d = new Date(rfc3339)
        if (isNaN(d.getTime())) return rfc3339
        const pad = (n) => String(n).padStart(2, '0')
        const Y = d.getFullYear()
        const M = pad(d.getMonth() + 1)
        const D = pad(d.getDate())
        const h = pad(d.getHours())
        const m = pad(d.getMinutes())
        const s = pad(d.getSeconds())

        const datePart = `${Y}-${M}-${D}`
        const timePart = `${h}:${m}:${s}`

        // Extract format and precision preferences (computed or raw)
        const formatPref = (this.getParameterValue(node, 'format') || '').toString().toLowerCase()
        const precision = (this.getParameterValue(node, 'precision') || 'seconds').toString().toLowerCase()

        // Apply explicit format if provided
        switch (formatPref) {
            case 'date':
                return datePart
            case 'time':
                // Honours precision, like the default path does. A meal wants the clock to the
                // minute; seconds on it are noise, and a `format` that silently ignored the
                // `precision` beside it would be one more parameter that means nothing where
                // you happened to put it.
                if (precision === 'minutes' || precision === 'minute') return `${h}:${m}`
                if (precision === 'hours' || precision === 'hour') return `${h}:00`
                return timePart
            case 'iso': {
                // ISO-like local (no Z to avoid implying UTC)
                return `${datePart}T${timePart}`
            }
            case 'datetime':
                // fall through to precision default below
                break
            default:
                // no explicit format -> use precision rules
                break
        }

        // Apply precision (local time)
        switch (precision) {
            case 'days':
            case 'day':
                return datePart
            case 'hours':
            case 'hour':
                return `${datePart} ${h}:00:00`
            case 'minutes':
            case 'minute':
                return `${datePart} ${h}:${m}:00`
            case 'seconds':
            case 'second':
            default:
                return `${datePart} ${timePart}`
        }
    }

    // Helper function to extract parameter values from OverseerValue objects
    /// The text `shown` says a field is drawn as, in place of its value, or null where it says
    /// nothing. It is the whole of what is drawn - no precision, format, prefix or suffix is added
    /// to it - and only drawn: the value, and the editor, stay what they are.
    shownText(node) {
        const params = node?.parameters
        if (!params || params.shown === undefined) return null
        // A formula that gives nothing comes back as the bare `Null`, which draws as nothing.
        if (params._computed_shown === 'Null') return ''
        const said = this.getParameterValue(node, 'shown')
        if (said === null || said === undefined) return ''
        // Nothing the formula could give that has no text of its own - a list, a null - is drawn.
        if (typeof said === 'object') return ''
        return String(said)
    }

    getParameterValue(node, parameterName) {
        // Special-case: internal computed fields already include the prefix
        // e.g. '_computed_series', '_computed_x_min', etc. Read them directly.
        try {
            if (parameterName && parameterName.startsWith('_computed_')) {
                if (node.parameters && node.parameters[parameterName] !== undefined) {
                    const v = node.parameters[parameterName]
                    if (typeof v === 'string') return v
                    if (typeof v === 'object' && v !== null) {
                        if (v.String !== undefined) return v.String
                        if (v.Integer !== undefined) return v.Integer
                        if (v.Float !== undefined) return v.Float
                        if (v.Boolean !== undefined) return v.Boolean
                        if (v.Date !== undefined) return v.Date
                        if (v.Timestamp !== undefined) return v.Timestamp
                        if (v.Formula !== undefined) return v.Formula
                        if (v.Color !== undefined) return v.Color
                        if (v.CssSize !== undefined) return v.CssSize
                        if (v.BorderStyle !== undefined) return v
                    }
                    return v
                }
                return null
            }
        } catch(_) { /* fall through */ }
        // Prefer computed parameter if present
    if (node.parameters && node.parameters[`_computed_${parameterName}`] !== undefined) {
            const paramValue = node.parameters[`_computed_${parameterName}`]
            if (typeof paramValue === 'string') return paramValue
            if (typeof paramValue === 'object' && paramValue !== null) {
                if (paramValue.String !== undefined) return paramValue.String
                if (paramValue.Integer !== undefined) return paramValue.Integer
                if (paramValue.Float !== undefined) return paramValue.Float
                if (paramValue.Boolean !== undefined) return paramValue.Boolean
                if (paramValue.Date !== undefined) return paramValue.Date
        if (paramValue.Timestamp !== undefined) return paramValue.Timestamp
                if (paramValue.Formula !== undefined) return paramValue.Formula
                if (paramValue.Color !== undefined) return paramValue.Color
                if (paramValue.CssSize !== undefined) return paramValue.CssSize
                if (paramValue.BorderStyle !== undefined) return paramValue // keep full shape for converter
            }
            return paramValue
        }

        if (!node.parameters || node.parameters[parameterName] === undefined) {
            return null
        }
        
        const paramValue = node.parameters[parameterName]
        
        // If it's already a simple string, return it
        if (typeof paramValue === 'string') {
            return paramValue
        }
        
        // If it's an OverseerValue object, extract the actual value
        if (typeof paramValue === 'object' && paramValue !== null) {
            if (paramValue.String !== undefined) return paramValue.String
            if (paramValue.Integer !== undefined) return paramValue.Integer
            if (paramValue.Float !== undefined) return paramValue.Float
            if (paramValue.Boolean !== undefined) return paramValue.Boolean
            if (paramValue.Date !== undefined) return paramValue.Date
            if (paramValue.Timestamp !== undefined) return paramValue.Timestamp
            if (paramValue.Formula !== undefined) return paramValue.Formula
            if (paramValue.Color !== undefined) return paramValue.Color
            if (paramValue.CssSize !== undefined) return paramValue.CssSize
            if (paramValue.BorderStyle !== undefined) return paramValue // keep full shape for converter
        }
        
        // Fallback: return as-is (let callers handle unknown shapes)
        return paramValue
    }

    // Helper to compute a stable name-based path from the current DOM render context
    buildNodePath(node) {
        // Prefer dataset.path created during render
        try {
            if (node && node.dataset && node.dataset.path) {
                return JSON.parse(node.dataset.path)
            }
        } catch (_) { /* ignore */ }
        // Fallback: attempt to find nearest ancestor with data-path
        try {
            let el = node
            while (el && !el.dataset?.path) el = el.parentElement
            if (el && el.dataset && el.dataset.path) return JSON.parse(el.dataset.path)
        } catch (_) { /* ignore */ }
        return ['root']
    }

    // Detects whether the raw parameter (not computed) is a Formula
    parameterHasFormula(node, parameterName) {
        try {
            if (!node?.parameters) return false
            const raw = node.parameters[parameterName]
            if (!raw || typeof raw !== 'object') return false
            return raw.Formula !== undefined
        } catch (_) { return false }
    }

    // Returns the raw formula string for a parameter, if any
    getRawFormulaText(node, parameterName) {
        try {
            if (!node?.parameters) return null
            const raw = node.parameters[parameterName]
            if (raw && typeof raw === 'object' && raw.Formula !== undefined) {
                return String(raw.Formula)
            }
        } catch (_) { /* no-op */ }
        return null
    }

    /**
     * Open a field for editing because a press asked for it - the `start_editing` action.
     *
     * As though it had been double-tapped, and through the same door: each kind of field opens
     * its own editor on a double tap and knows whether it may be edited at all, so a double tap
     * is what it is sent. What a tap cannot reach is a field that is not drawn - a comment hidden
     * while it is empty, which is what this is for - so the field is drawn for as long as it is
     * open, and hidden again if it is closed as empty as it was.
     *
     * Found by the child indices the answer names, in the document the answer has just been
     * applied to - the way a change is applied, so no addressing is worked out here.
     */
    openFieldForEditing(field) {
        if (!field || !Array.isArray(field.path) || field.path.length === 0) return false
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return false
        const chain = []
        let level = doc
        for (const index of field.path) {
            const node = level && level[index]
            if (!node) return false
            chain.push(node)
            level = Array.isArray(node.children) ? node.children : []
        }
        const node = chain[chain.length - 1]
        // Drawn again from the nearest ancestor that is on screen, since the field may not be.
        const drawAgain = () => {
            for (let i = chain.length - 2; i >= 0; i--) {
                const at = chain[i].__overseer_path
                if (Array.isArray(at) && at.length > 0 && this.rerenderSubtree(doc, at)) return
            }
            this.renderDocument(doc)
        }
        if (!this._openForEditing) this._openForEditing = new WeakSet()
        this._openForEditing.add(node)
        drawAgain()

        const drawn = node.__uid ? this.scopedOne(`[data-uid="${node.__uid}"]`) : null
        const value = drawn && (drawn.classList.contains('field-value') ? drawn : drawn.querySelector('.field-value'))
        if (!value) {
            this._openForEditing.delete(node)
            drawAgain()
            return false
        }
        value.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
        // A field's own editor, or the markdown editor with its Save and Cancel around the text.
        const opened = value.parentNode
            ? Array.from(value.parentNode.children).find((c) => c.classList
                && (c.classList.contains('field-editor') || c.classList.contains('markdown-editor-container')))
            : null
        const markdown = !!(opened && opened.classList.contains('markdown-editor-container'))
        const editor = markdown ? textEditorIn(opened) : opened
        // Hidden by its declaration rather than by a formula: nothing written into it will show
        // it, and nothing that comes back will put it away either.
        const hidden = this.getParameterValue(node, 'hidden')
        const hiddenForGood = this.getRawFormulaText(node, 'hidden') === null
            && (hidden === true || String(hidden).toLowerCase() === 'true')
        let closed = false
        const close = (left) => {
            if (closed) return
            closed = true
            this._openForEditing.delete(node)
            // Something typed is shown by the write it makes, which says the field is no longer
            // empty; drawing it again before that arrives would hide it for a moment. Unless it
            // is hidden for good, and then it goes as it is closed.
            if (hiddenForGood || !String(left ?? '').trim()) drawAgain()
        }
        if (!editor) {
            // Refused - a field that may not be edited here opens nothing.
            close('')
            return false
        }
        if (markdown) {
            // Its text is left for its own buttons, so it is closed by them and not by a blur.
            opened.querySelector('.save-btn')?.addEventListener('click', () => close(editor.value))
            opened.querySelector('.cancel-btn')?.addEventListener('click', () => close(this.getNodeValue(node)))
        } else {
            editor.addEventListener('blur', () => { if (!this.blurLeftTheWindow(editor)) close(editor.value) })
        }
        editor.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') close(this.getNodeValue(node))
        })
        return editor
    }

    /// Whether a blur is the window being left rather than the field: another app or window
    /// chosen, or the browser tab put away. The field keeps its focus then - the page gives it
    /// back on the way in - while a press elsewhere on the page has already moved it.
    blurLeftTheWindow(editor) {
        try {
            if (document.activeElement !== editor) return false
            return document.visibilityState === 'hidden'
                || (typeof document.hasFocus === 'function' && !document.hasFocus())
        } catch (_) { return false }
    }

    /// Where an edit not yet written is kept: per tab and per document, like folds and tabs.
    draftMemoryKey() {
        return `overseer.draft:${(this.app && this.app.currentFile) || ''}`
    }

    /// Keep what is typed into a field's editor, for as long as it is open, so that a reload - or
    /// a browser tab put away and thrown out - opens it again as it was: see `putBackDraft`.
    ///
    /// Kept in sessionStorage as the field's place among its siblings, all the way down - what
    /// `openFieldForEditing` opens a field by - and its fold key, which names an entry of a keyed
    /// list by its key, to tell whether that place still holds the same field. Nothing is kept
    /// while the text is what the editor opened with, nor for a field under a preview of a link,
    /// whose entry does not exist until something is written into it.
    keepDraftOf(element, node, editor, was) {
        const none = { drop() {} }
        try {
            if (element.closest && element.closest('[data-link-phantom]')) return none
            const at = this.indexPathOf(this.app && this.app.currentDocument, node)
            if (!at) return none
            const key = this.foldKeyFor(node.__overseer_path)
            const memory = this.draftMemoryKey()
            const opened = String(was ?? '')
            let dropped = false
            const keep = () => {
                if (dropped) return
                try {
                    if (editor.value === opened) { sessionStorage.removeItem(memory); return }
                    sessionStorage.setItem(memory, JSON.stringify({
                        path: at, key, text: editor.value, was: opened,
                        start: editor.selectionStart, end: editor.selectionEnd,
                    }))
                } catch (_) { /* kept for this page only, in the editor itself */ }
            }
            for (const kind of ['input', 'keyup', 'mouseup', 'select']) editor.addEventListener(kind, keep)
            // Which field it edits, so that what arrives for an editor taken off the page - a
            // recording kept meanwhile - finds the one opened again in its place.
            editor.dataset.draftOf = JSON.stringify({ path: at, key })
            // Watched while it is open: a drawing that takes it off the page - its div folded,
            // its tab drawn again - is followed by `reopenDraftIfDrawn`.
            this._draftEditor = editor
            this._draftWatched = true
            const self = this
            return {
                drop() {
                    dropped = true
                    if (self._draftEditor === editor) {
                        self._draftEditor = null
                        self._draftWatched = false
                    }
                    try { sessionStorage.removeItem(memory) } catch (_) { /* nothing kept */ }
                },
            }
        } catch (_) { return none }
    }

    /// Where a node is in a document, as the index of each node on the way among its siblings.
    indexPathOf(doc, node) {
        if (!Array.isArray(doc) || !node) return null
        const walk = (level, trail) => {
            for (let i = 0; i < level.length; i++) {
                const here = level[i]
                if (here === node) return [...trail, i]
                if (here && Array.isArray(here.children) && here.children.length > 0) {
                    const found = walk(here.children, [...trail, i])
                    if (found) return found
                }
            }
            return null
        }
        return walk(doc, [])
    }

    /// Open again the editor a reload took away, with what had been typed into it and the caret
    /// where it was - see `keepDraftOf`. After a document is first drawn in this page, and,
    /// `quiet`, after any drawing that took an open editor off the page - see `reopenDraftIfDrawn`.
    ///
    /// Only into the same field: when the file has moved things since, the place may hold
    /// another, and the edit is let go with a word in the status bar. A field written to
    /// elsewhere meanwhile still gets its edit back, since nothing is written until it is
    /// finished, but the status bar says so. A field that is still there but not drawn - its div
    /// folded - keeps its edit until it is drawn again.
    putBackDraft({ quiet = false } = {}) {
        const memory = this.draftMemoryKey()
        let draft = null
        try { draft = JSON.parse(sessionStorage.getItem(memory) || 'null') } catch (_) { draft = null }
        if (!draft || !Array.isArray(draft.path) || typeof draft.text !== 'string') return false
        const say = (message, kind) => {
            try { this.app && this.app.setStatus && this.app.setStatus(message, '', kind) } catch (_) { /* no status bar */ }
        }
        const letGo = () => {
            try { sessionStorage.removeItem(memory) } catch (_) { /* nothing kept */ }
            say('An unsaved edit could not be put back into its field', 'warning')
            return false
        }
        const doc = this.app && this.app.currentDocument
        let node = null
        let parent = null
        let path = []
        let level = Array.isArray(doc) ? doc : []
        for (const index of draft.path) {
            node = level[index]
            if (!node) return letGo()
            // Worked out here, the way `applyFolds` does, rather than read off the node: a field
            // in a folded div has not been drawn, so it carries no drawn path yet.
            path = parent ? this.childPathFor(parent, node, path) : [node.name || node.node_type || node.type || `root_${index}`]
            parent = node
            level = Array.isArray(node.children) ? node.children : []
        }
        if (!node || this.foldKeyFor(path) !== draft.key) return letGo()
        // Opening a field takes the focus; a quiet putting back gives it back to whatever held it.
        const held = quiet ? document.activeElement : null
        const editor = this.openFieldForEditing({ path: draft.path })
        if (!editor) {
            this._draftWatched = true
            return false
        }
        const changed = editor.value !== draft.was
        editor.value = draft.text
        try {
            const end = draft.text.length
            const at = (n) => Math.min(Math.max(Number.isInteger(n) ? n : end, 0), end)
            editor.setSelectionRange(at(draft.start), at(draft.end))
        } catch (_) { /* the caret at the end */ }
        try {
            if (held && held !== document.body && held.isConnected && held !== editor) held.focus()
            else editor.focus()
        } catch (_) { /* not focusable here */ }
        // Kept again as it now stands, under this editor.
        editor.dispatchEvent(new Event('input', { bubbles: true }))
        if (quiet) return true
        say(changed
            ? 'An unsaved edit was put back; the field has changed since it began'
            : 'An unsaved edit was put back', changed ? 'warning' : 'info')
        return true
    }

    /// After a drawing: open again an editor it took off the page, with what was typed into it -
    /// its div folded and unfolded, its tab drawn again - once its field is drawn.
    ///
    /// Only an edit this page has had open, or put back from a reload while it could not be
    /// drawn: the first drawing after a reload is left to `putBackDraft` and its word in the
    /// status bar. A field hidden while it is empty is not drawn at all, so for one of those the
    /// div it is in being drawn, and not folded, is enough.
    reopenDraftIfDrawn() {
        if (!this._draftWatched || this._reopeningDraft) return false
        if (this._draftEditor && this._draftEditor.isConnected) return false
        try {
            const draft = JSON.parse(sessionStorage.getItem(this.draftMemoryKey()) || 'null')
            if (!draft || !Array.isArray(draft.path)) {
                this._draftWatched = false
                return false
            }
            const doc = this.app && this.app.currentDocument
            let parent = null
            let node = null
            let level = Array.isArray(doc) ? doc : []
            for (const index of draft.path) {
                parent = node
                node = level[index]
                if (!node) break
                level = Array.isArray(node.children) ? node.children : []
            }
            const isDrawn = (n) => !!(n && n.__uid && this.scopedOne(`[data-uid="${n.__uid}"]`))
            if (node && !isDrawn(node)) {
                const hidden = this.getParameterValue(node, 'hidden')
                const hiddenWhileEmpty = hidden === true || String(hidden).toLowerCase() === 'true'
                const parentOpen = isDrawn(parent)
                    && !(this.isFoldable(parent) && this.isFolded(parent, parent.__overseer_path || []))
                if (!hiddenWhileEmpty || !parentOpen) return false
            }
            this._reopeningDraft = true
            try { return this.putBackDraft({ quiet: true }) } finally { this._reopeningDraft = false }
        } catch (_) { return false }
    }

    /// Whether a div says it can be folded away - `foldable=true`.
    isFoldable(node) {
        if (!node || String(node.node_type || node.type || '').toLowerCase() !== 'div') return false
        const said = this.getParameterValue(node, 'foldable')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// The header a foldable div is pressed by: its label, or nothing when it has none.
    foldHeaderLabel(node) {
        const label = this.getParameterValue(node, 'label')
        return (label === null || label === undefined) ? '' : String(label)
    }

    /// What a fold is kept under: where the div is, with an entry of a keyed list named by its key.
    ///
    /// Not the rendered path alone, which names an entry by its place - sort the list, or filter
    /// it, and a fold would stay where it was and land on another item. A list without a key has
    /// nothing better than the place, so there a fold stays with the place.
    foldKeyFor(path) {
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(path) || !Array.isArray(doc)) return JSON.stringify(path || [])
        const segments = []
        let parent = null
        for (let i = 0; i < path.length; i++) {
            const node = this.findNodeByPath(doc, path.slice(0, i + 1))
            let segment = path[i]
            const keyField = parent && String(parent.node_type || parent.type || '').toLowerCase() === 'list'
                ? this.getParameterValue(parent, 'key') : null
            if (node && keyField) {
                const field = (node.children || []).find((c) => c?.name === keyField)
                const held = field ? this.getNodeValue(field) : null
                if (held !== null && held !== undefined && String(held) !== '') segment = `[${held}]`
            }
            segments.push(segment)
            parent = node
        }
        return segments.join('/')
    }

    /// The folds of the document open in this tab, from where they were kept across a reload.
    ///
    /// Per tab, in sessionStorage: a fold is how somebody is looking, so another tab, another
    /// person and the file itself never see it. Each is kept with what the document said when it
    /// was made - see `isFolded`.
    foldsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._folds || this._foldsFile !== file) {
            this._foldsFile = file
            this._folds = new Map()
            try {
                const kept = JSON.parse(sessionStorage.getItem(`overseer.folds:${file}`) || '[]')
                if (Array.isArray(kept)) for (const [key, state] of kept) this._folds.set(key, state)
            } catch (_) { /* nothing kept */ }
        }
        return this._folds
    }

    keepFolds() {
        try {
            sessionStorage.setItem(`overseer.folds:${this._foldsFile || ''}`, JSON.stringify([...this.foldsHere()]))
        } catch (_) { /* not kept past this page */ }
    }

    /// What the document says about a div's fold - `folded`, a value or a formula.
    foldedAsSaid(node) {
        const said = this.getParameterValue(node, 'folded')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// Whether a foldable div is folded now.
    ///
    /// The document says where it starts, and a press or a fold action moves it from there. What
    /// was moved holds only while the document goes on saying what it said when it was moved:
    /// once `folded` reads otherwise - a formula over a guarded flag, say, which a "fold all"
    /// button turns over - the page lets go and the div follows the document. That is how one
    /// press folds every div that reads the flag, and each can still be opened by hand after.
    isFolded(node, path) {
        const said = this.foldedAsSaid(node)
        const folds = this.isFloating(node) ? this.floatsHere() : this.foldsHere()
        const key = this.foldKeyFor(path)
        const state = folds.get(key)
        if (!state) return said
        if (state.said === said) return !!state.folded
        folds.delete(key)
        this.keepFolds()
        return said
    }

    /// Fold a div, or bring it back, and draw what that changes.
    setFolded(node, path, folded) {
        const said = this.foldedAsSaid(node)
        const floating = this.isFloating(node)
        const folds = floating ? this.floatsHere() : this.foldsHere()
        const key = this.foldKeyFor(path)
        // Back to what the document says is the document's again.
        if (folded === said) folds.delete(key)
        else folds.set(key, { folded, said })
        if (floating) this.noteFloatOpener(path, folded)
        else this.keepFolds()
        const doc = this.app && this.app.currentDocument
        // Drawn again from the div, or from the nearest drawn ancestor when it was folded away.
        let drawn = false
        for (let i = path.length; i > 0 && !drawn; i--) {
            drawn = !!this.rerenderSubtree(doc, path.slice(0, i))
        }
        if (!drawn) this.renderDocument(doc)
        // A button that opens this div may be outside what was drawn again.
        this.scopedAll('.overseer-fold-button').forEach((button) => this.showFoldPressed(button))
        if (floating) this.placeFloats()
    }

    /// Whether a foldable div is drawn over the page while it is open - `float=true`.
    isFloating(node) {
        if (!this.isFoldable(node)) return false
        const said = this.getParameterValue(node, 'float')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// The folds of floating divs: held while the page is looking at this document, and never kept
    /// past a reload. A floating div is short-lived - a menu, a picker - and one that came back
    /// open after a reload would sit over whatever is under it.
    floatsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._floats || this._floatsFile !== file) {
            this._floatsFile = file
            this._floats = new Map()
            this._floatOpeners = new Map()
        }
        return this._floats
    }

    /// Remember what opened a floating div - the element pressed last, by its drawn path, so that
    /// it is found again after a redraw - and in what order the open ones were opened, for Escape.
    noteFloatOpener(path, folded) {
        this.floatsHere()
        const key = JSON.stringify(path)
        this._floatOpeners.delete(key)
        if (folded) return
        const pressed = this._lastPressed
        const drawn = pressed && typeof pressed.closest === 'function' ? pressed.closest('[data-path]') : null
        this._floatOpeners.set(key, pressed ? { element: pressed, path: drawn ? drawn.dataset.path : null } : null)
    }

    /// A node's `offset-x`/`offset-y` and `on-top`. An offset is drawn with the `translate`
    /// property, which takes no room and moves nothing around the node, and which is apart from
    /// the `transform` a `motion` plays, so a pop does not snap it back; a per cent of it is of the
    /// node's own size. `on-top=true` lifts the node out of the flow and lays it over its parent at
    /// its `anchor`: the parent is the box it is placed in, through a class whose rule yields to
    /// any position the parent has already (a canvas card, a sticky heading). A centred axis is
    /// placed at the middle and pulled back by half the node's size, which the offset adds to.
    applyPlacement(element, node) {
        if (!element || !element.style || !node?.parameters) return
        const p = node.parameters
        // `on_top` is the old spelling of `on-top`, read for a while.
        const onTop = p['on-top'] !== undefined ? 'on-top' : 'on_top'
        const lifted = p[onTop] !== undefined && this.getParameterValue(node, onTop) === true
        const hasOffset = p['offset-x'] !== undefined || p['offset-y'] !== undefined
        if (!lifted && !hasOffset && !element.classList.contains('overseer-on-top') && !element.style.translate) return
        const size = (name) => {
            if (p[name] === undefined) return null
            const v = this.getParameterValue(node, name)
            if (v === null || v === undefined || v === '') return null
            const css = this.convertCssSizeValue(v)
            return typeof css === 'string' && css.trim() ? css.trim() : null
        }
        const shift = { x: [size('offset-x')], y: [size('offset-y')] }
        element.classList.toggle('overseer-on-top', lifted)
        for (const side of ['top', 'right', 'bottom', 'left']) element.style[side] = ''
        if (lifted) {
            const at = anchorSides(this.getParameterValue(node, 'anchor'))
            if (at.x === 'center') { element.style.left = '50%'; shift.x.push('-50%') } else element.style[at.x] = '0'
            if (at.y === 'center') { element.style.top = '50%'; shift.y.push('-50%') } else element.style[at.y] = '0'
            const parent = element.parentElement
            if (parent && parent.classList) parent.classList.add('overseer-holds-on-top')
            // The margins a node is given by default space it from its neighbours in the flow;
            // lifted out of it, they would only push it off its anchor. Margins it states stay.
            const statesMargin = ['margin', 'margin-top', 'margin-bottom', 'margin-left', 'margin-right']
                .some((name) => p[name] !== undefined)
            if (!statesMargin && element.dataset.marginBeforeLift === undefined) {
                element.dataset.marginBeforeLift = element.style.margin
                element.style.margin = '0'
            }
        } else if (element.dataset.marginBeforeLift !== undefined) {
            element.style.margin = element.dataset.marginBeforeLift
            delete element.dataset.marginBeforeLift
        }
        const along = (parts) => {
            const said = parts.filter(Boolean)
            if (said.length === 0) return '0'
            return said.length === 1 ? said[0] : `calc(${said.join(' + ')})`
        }
        const x = along(shift.x)
        const y = along(shift.y)
        element.style.translate = x === '0' && y === '0' ? '' : `${x} ${y}`
    }

    /// An open floating div is drawn where it is in the document, and lifted out of the flow by
    /// its class - see `placeFloats`.
    markFloating(element, node, path) {
        if (!this.isFloating(node) || this.isFolded(node, path)) return
        element.classList.add('overseer-floating')
        this.listenForFloats()
        this.placeFloatsSoon()
    }

    /// Placed once the frame is laid out, however many floating divs were drawn in it.
    placeFloatsSoon() {
        if (this._floatsPlacing) return
        this._floatsPlacing = true
        const place = () => { this._floatsPlacing = false; this.placeFloats() }
        if (typeof requestAnimationFrame === 'function') requestAnimationFrame(place)
        else setTimeout(place, 0)
    }

    /// What a floating div is anchored to: the element that opened it, else a button that opens
    /// it, else - opened by a formula, or its opener drawn away - the place it would have taken.
    floatAnchor(element) {
        const key = element.dataset && element.dataset.path
        if (!key) return null
        const by = this._floatOpeners && this._floatOpeners.get(key)
        if (by && by.element && by.element.isConnected) return by.element
        if (by && by.path) {
            const found = Array.from(this.scopedAll('[data-path]')).find((el) => el.dataset.path === by.path)
            if (found) return found.querySelector('button') || found
        }
        const button = Array.from(this.scopedAll('.overseer-fold-button')).find((b) =>
            JSON.stringify(b.__overseerFoldTarget) === key)
        if (button) return button
        return null
    }

    /// Put every open floating div by what it is anchored to: below it and from its left edge,
    /// from its right edge when that would run off the window, above it when there is no room
    /// below, and always inside the window.
    placeFloats() {
        if (typeof window === 'undefined') return
        const width = window.innerWidth || document.documentElement.clientWidth || 0
        const height = window.innerHeight || document.documentElement.clientHeight || 0
        const margin = 4
        for (const element of this.scopedAll('.overseer-floating')) {
            try {
                // A div that carries on its parent's colour paints nothing, and over the page it
                // would let what is beneath show through; the class gives it the surface instead.
                if (element.style.backgroundColor === 'transparent') element.style.backgroundColor = ''
                // Fixed is measured from the window unless an ancestor is transformed, which makes
                // that ancestor the origin instead: measured at 0,0, it says where the origin is.
                element.style.left = '0px'
                element.style.top = '0px'
                const origin = element.getBoundingClientRect()
                const anchor = this.floatAnchor(element)
                // With nothing that opened it, it stays where it would have been drawn.
                const at = anchor ? anchor.getBoundingClientRect() : this.floatSpot(element)
                if (!at) continue
                const w = origin.width
                const h = origin.height
                let left = at.left
                if (left + w > width - margin) left = at.right - w
                left = Math.max(margin, Math.min(left, width - margin - w))
                let top = at.bottom + 2
                if (top + h > height - margin && at.top - 2 - h >= margin) top = at.top - 2 - h
                top = Math.max(margin, Math.min(top, height - margin - h))
                element.style.left = `${left - origin.left}px`
                element.style.top = `${top - origin.top}px`
            } catch (_) { /* left where it was */ }
        }
    }

    /// Where a floating div with no opener would have been drawn: just under what comes before it,
    /// or at the top of what holds it.
    floatSpot(element) {
        const before = element.previousElementSibling
        if (before) {
            const r = before.getBoundingClientRect()
            return { left: r.left, right: r.left, top: r.bottom, bottom: r.bottom }
        }
        const holder = element.parentElement
        if (!holder) return null
        const r = holder.getBoundingClientRect()
        return { left: r.left, right: r.left, top: r.top, bottom: r.top }
    }

    /// Fold the open floating divs a press landed outside of - outside the div, and outside what
    /// opened it, whose own press folds it - and the one opened last on Escape. Listened for once
    /// a floating div is drawn, by each document for its own.
    listenForFloats() {
        if (this._floatsListening || typeof document === 'undefined') return
        this._floatsListening = true
        const close = (element) => {
            const path = JSON.parse(element.dataset.path)
            const doc = this.app && this.app.currentDocument
            const node = Array.isArray(doc) ? this.findNodeByPath(doc, path) : null
            if (node && this.isFloating(node) && !this.isFolded(node, path)) this.setFolded(node, path, true)
        }
        document.addEventListener('pointerdown', (e) => {
            for (const element of Array.from(this.scopedAll('.overseer-floating'))) {
                if (!element.isConnected || element.contains(e.target)) continue
                const anchor = this.floatAnchor(element)
                if (anchor && anchor.contains(e.target)) continue
                try { close(element) } catch (_) { /* stays open */ }
            }
        }, true)
        document.addEventListener('keydown', (e) => {
            if (e.key !== 'Escape' || !this._floatOpeners || this._floatOpeners.size === 0) return
            const open = Array.from(this.scopedAll('.overseer-floating'))
            const keys = [...this._floatOpeners.keys()]
            for (let i = keys.length - 1; i >= 0; i--) {
                const element = open.find((el) => el.dataset.path === keys[i])
                if (!element) continue
                try { close(element) } catch (_) { /* stays open */ }
                return
            }
        })
        if (typeof window !== 'undefined') {
            const again = () => {
                if (this.scopedAll('.overseer-floating').length > 0) this.placeFloatsSoon()
            }
            window.addEventListener('scroll', again, true)
            window.addEventListener('resize', again)
        }
    }

    /// The header of a foldable div with a label: pressed anywhere, it folds the div or unfolds it.
    drawFoldHeader(element, node, path) {
        if (!this.isFoldable(node)) return
        const label = this.foldHeaderLabel(node)
        if (!label) return
        const folded = this.isFolded(node, path)
        element.classList.add('foldable')
        element.classList.toggle('folded', folded)
        const header = document.createElement('div')
        header.className = 'overseer-fold-header'
        header.setAttribute('role', 'button')
        header.setAttribute('tabindex', '0')
        header.setAttribute('aria-expanded', folded ? 'false' : 'true')
        const chevron = document.createElement('span')
        chevron.className = 'fold-chevron'
        chevron.setAttribute('aria-hidden', 'true')
        chevron.textContent = folded ? '▸' : '▾'
        const text = document.createElement('span')
        text.className = 'fold-label'
        this.setTextWithIcons(text, label)
        header.appendChild(chevron)
        header.appendChild(text)
        const press = (e) => {
            // The header's alone: a pressable div around it does not see it.
            e.stopPropagation()
            e.preventDefault()
            this.setFolded(node, path, !this.isFolded(node, path))
        }
        header.addEventListener('click', press)
        header.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' || e.key === ' ') press(e)
        })
        element.appendChild(header)
    }

    /// Why the template an instance or a list names could not be had, said where it is drawn.
    ///
    /// The resolver leaves the reason in `_inherit_error` - a file missing or unparsable, a node
    /// the file lacks, an instance that holds itself - and draws the node as it was written.
    /// Without a word on the page, a broken reference just looks like a thinner instance.
    /// Inside a container, at its top: its children are drawn after this, and a list's entries
    /// may already be in it. A field has no room inside it, so the line goes just before it.
    ///
    /// The parser's `_parse_error` is drawn the same way: text it could not read and passed over,
    /// said on the node nearest to it, a line each.
    ///
    /// So is `_spelling_problem`: a spelling the engine still reads, and the one to write instead.
    drawInheritError(element, node, container, key = '_inherit_error') {
        const why = this.getParameterValue(node, key)
        if (why === null || why === undefined || why === '') return
        const line = document.createElement('div')
        line.className = 'inherit-error'
        line.textContent = String(why)
        // An instance whose template is missing keeps the template's name as its kind, so it is
        // told for a container by what it holds.
        const kind = String(node.node_type || node.type || '').toLowerCase()
        // An event's block draws nothing, so a button holding only its `on click` has no room
        // inside it either.
        const holds = Array.isArray(node.children) && node.children.some(c => (c.node_type || c.type) !== 'on')
        if (holds || ['div', 'list', 'grid', 'array', 'calendar', 'tab', 'table'].includes(kind)) {
            const header = element.querySelector(':scope > .overseer-fold-header')
            element.insertBefore(line, header ? header.nextSibling : element.firstChild)
        } else if (element.parentNode === container) {
            container.insertBefore(line, element)
        }
    }

    /// The folds a press asked for - `fold`, `unfold`, `toggle_fold` - in the order it asked.
    ///
    /// Found by the child indices the answer names, in the document the answer has just been
    /// applied to, the way `openFieldForEditing` finds its field.
    applyFolds(folds) {
        if (!Array.isArray(folds) || folds.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return
        for (const fold of folds) {
            if (!fold || !Array.isArray(fold.path) || fold.path.length === 0) continue
            let level = doc
            let parent = null
            let node = null
            let path = []
            let above = null
            for (const index of fold.path) {
                above = node
                node = level && level[index]
                if (!node) break
                path = parent ? this.childPathFor(parent, node, path) : [node.name || node.node_type || node.type || `root_${index}`]
                parent = node
                level = Array.isArray(node.children) ? node.children : []
            }
            // Found by index, as a change is, and checked by its address the same way - see
            // `applyDocumentChanges`. Two places along from a project item's Talk is a count,
            // which no fold can turn, and the press did nothing at all.
            if (node && !nodeFitsAddress(node, above, fold.address)) {
                this.app?.readWholeAfterAMisfit?.(fold.address)
                continue
            }
            if (!node || !this.isFoldable(node)) continue
            const now = this.isFolded(node, path)
            const wanted = fold.how === 'fold' ? true : fold.how === 'unfold' ? false : !now
            if (wanted !== now) this.setFolded(node, path, wanted)
        }
    }

    /// Whether a field has been opened for editing and is drawn although it is hidden.
    isOpenForEditing(node) {
        return !!(node && this._openForEditing && this._openForEditing.has(node))
    }

    makeFieldEditable(element, node, isMultiline = false) {
        // Capture the old displayed value before editing starts (for selective update diff only)
        const oldValue = this.textOf(element)

        // Initialize editor with the raw user-provided value, not the displayed fallback/computed value
        const originalParam = node?.parameters?.value
        const hasFormula = originalParam && typeof originalParam === 'object' && originalParam.Formula !== undefined
        const initialEditorText = (() => {
            // 1) If raw value is a formula, show it
            if (hasFormula) return `$(${originalParam.Formula})`
            // 2) Prefer parameters.value, else node.value
            const raw = (originalParam !== undefined) ? originalParam : (node && node.value !== undefined ? node.value : undefined)
            if (raw === undefined || raw === null) return ''
            if (typeof raw === 'string') {
                // Treat literal "Null" as empty when editing
                return raw.trim().toLowerCase() === 'null' ? '' : raw
            }
            if (typeof raw === 'object') {
                if (raw.Null !== undefined) return ''
                if (raw.String !== undefined) return String(raw.String)
                if (raw.Integer !== undefined) return String(raw.Integer)
                if (raw.Float !== undefined) return String(raw.Float)
                if (raw.Boolean !== undefined) return String(raw.Boolean)
                if (raw.Date !== undefined) return String(raw.Date)
                if (raw.Timestamp !== undefined) return String(raw.Timestamp)
                if (raw.Formula !== undefined) return `$(${raw.Formula})`
                // Unknown shape -> best-effort
                try { return JSON.stringify(raw) } catch(_) { return '' }
            }
            try { return String(raw) } catch(_) { return '' }
        })()

        const input = document.createElement(isMultiline ? 'textarea' : 'input')
        input.value = initialEditorText
        input.className = 'field-editor'
        
        if (isMultiline) {
            input.rows = 3
        }
        
        // Replace the element with the input. The display it was drawn with is put back after,
        // not a fixed one: a value is a block or an inline-block, and shown again as inline its
        // padding stopped counting towards the field's height, so the field sat off its
        // neighbours in a row until it was next drawn.
        const displayBefore = element.style.display
        element.style.display = 'none'
        element.parentNode.insertBefore(input, element.nextSibling)
        input.focus()
        input.select()
        const draft = this.keepDraftOf(element, node, input, initialEditorText)

        let editingFinished = false
        const finishEditing = async () => {
            if (editingFinished) return
            editingFinished = true
            draft.drop()

            // Capture field path before any DOM manipulation (may be synthetic for phantom)
            let fieldPath = null
            try {
                fieldPath = this.buildNodePath(element).join('/')
            } catch (e) {
                if (DEBUG_MODE) console.warn('Failed to build field path before editing:', e)
            }
            // Detect if this edit is occurring under a phantom link preview (before we touch DOM text)
            let isUnderPhantom = false
            try {
                let scan = element
                while (scan && scan !== document.body && !scan.hasAttribute?.('data-link-phantom')) { scan = scan.parentElement }
                if (scan && scan.hasAttribute && scan.hasAttribute('data-link-phantom')) {
                    isUnderPhantom = true
                }
            } catch(_) {}

            const newValue = input.value
            const prevDisplay = this.textOf(element)
            const isFormulaInput = typeof newValue === 'string' && /\$\([\s\S]*\)/.test(newValue.trim())
            element.style.display = displayBefore

            // Safely remove input element
            try {
                input.remove()
            } catch (e) {
                if (DEBUG_MODE) console.warn('Input element already removed:', e)
            }

            // Show what was just typed, without waiting for the round trip. Re-resolving a
            // document takes hundreds of milliseconds, and the display used to keep its old
            // value for that whole window - so the edit looked like it had been ignored, and
            // on a slow document there was time to retype it. The authoritative value still
            // arrives with the response and overwrites this.
            //
            // A formula is the exception: what a field displays is the computed result, which
            // only the backend can produce, so showing the typed source would be a lie that
            // then flickers.
            if (!isFormulaInput) {
                try {
                    const asText = (newValue == null) ? '' : String(newValue)
                    if (element.classList && element.classList.contains('markdown-enabled')) {
                        element.innerHTML = this.renderMarkdown(asText, node)
                        this.wakeControls(element, node)
                    } else {
                        this.setTextWithIcons(element, asText, node)
                    }
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Optimistic repaint failed:', e)
                }
            }
            
            // If this edit is under a phantom link preview, materialize the item first and recompute a real path
            let materializedRealPath = null
            // Will hold the link container path (the proxy that hosted the phantom) for targeted refresh after materialization.
            let linkContainerPathArr = null
            try {
                let p = element
                while (p && p !== document.body && !p.hasAttribute?.('data-link-phantom')) { p = p.parentElement }
                if (p && p.hasAttribute && p.hasAttribute('data-link-phantom')) {
                    const meta = JSON.parse(p.getAttribute('data-link-phantom') || '{}')
                    try { linkContainerPathArr = JSON.parse(p.dataset.path || '[]') } catch(_) {}
                    // Derive tail segments from the edited element's synthetic path relative to the link container
                    let metaWithTail = meta
                    try {
                        const containerPathArr = JSON.parse(p.dataset.path || '[]')
                        const elementPathArr = this.buildNodePath(element)
                        // Expect element path: [...containerPathArr, '<phantom>', ...tail]
                        const idxAfterPhantom = containerPathArr.length + 1
                        const hasPhantomMarker = elementPathArr[containerPathArr.length] === '<phantom>'
                        if (hasPhantomMarker && elementPathArr.length > idxAfterPhantom) {
                            const derivedTail = elementPathArr.slice(idxAfterPhantom)
                            const existingTail = Array.isArray(meta.tailSegments) ? meta.tailSegments : []
                            // Remove common prefix to avoid duplication when link already included trailing segments
                            let i = 0
                            while (i < derivedTail.length && i < existingTail.length && derivedTail[i] === existingTail[i]) i++
                            const toAdd = derivedTail.slice(i)
                            metaWithTail = Object.assign({}, meta, { tailSegments: existingTail.concat(toAdd) })
                        }
                    } catch (_) { /* fallback to original meta */ }
                    // Respect phantom-materialize policy on the link container element
                    let position = 'append'
                    try {
                        const containerNodePath = JSON.parse(p.dataset.path || '[]')
                        const containerNode = this.findNodeByPath(this.app.currentDocument, containerNodePath)
                        const policyRaw = this.getParameterValue(containerNode, 'phantom-materialize')
                        const policy = (policyRaw ? String(policyRaw) : 'none').toLowerCase()
                        if (policy.endsWith('on-edit')) {
                            position = policy.startsWith('prepend') ? 'prepend' : 'append'
                        }
                    } catch(_) { /* default to append */ }
                    // The edit travels with the making. Both are one change - a person typed
                    // into one field once - so making the entry and writing what was typed is
                    // one file write and one press of Undo. The ordinary commit below still
                    // writes the value; finding the file already says it, that write records no
                    // step of its own.
                    let asAValue
                    try {
                        asAValue = this.app.coerceToOverseerValue(node, newValue)
                    } catch (_) { asAValue = undefined }
                    const realPath = await this._materializePhantomAndComputePath(
                        metaWithTail, { position, value: asAValue })
                    
                    if (DEBUG_MODE) console.debug('[Overseer] Phantom materialized on edit. Computed realPath:', realPath)
                    if (realPath) { fieldPath = realPath; materializedRealPath = realPath }
                    // After materialization, switch the proxy container from phantom preview to the real target
                    try {
                        p.removeAttribute('data-link-phantom')
                        const containerPathArr = JSON.parse(p.dataset.path || '[]')
                        if (Array.isArray(containerPathArr) && containerPathArr.length > 0) {
                            if (DEBUG_MODE) console.debug('[Overseer] Re-rendering link proxy container after materialization at path:', containerPathArr.join('/'))
                            this.rerenderSubtree(this.app.currentDocument, containerPathArr)
                        }
                    } catch(_) { /* best-effort */ }
                    // Additionally, re-render the owning list subtree to ensure DOM paths align with the new instance
                    try {
                        const listPathArr = Array.isArray(metaWithTail.listPath) ? metaWithTail.listPath : []
                        if (listPathArr.length > 0) {
                            
                            this.rerenderSubtree(this.app.currentDocument, listPathArr)
                        }
                    } catch(_) { /* best-effort */ }
                }
            } catch(_) {}

            // Update the node value in the document structure (using real path if computed)
            // Instead of using the local node reference, find and update the node in the main document
            let skipElementEvent = false
            // Track if we performed a direct update on a newly materialized target to suppress duplicate events later
            let usedDirectMaterializedUpdate = false
            // Snapshot the existing explicit value (if any) before applying updates to support guarded revert
            let preExistingValueSnapshot = undefined
            try {
                const probePath = materializedRealPath ? materializedRealPath : fieldPath
                if (probePath && this.app && this.app.currentDocument) {
                    const arr = String(probePath).split('/')
                    const target = this.findNodeByPath(this.app.currentDocument, arr)
                    if (target && target.parameters && target.parameters.value !== undefined) {
                        try { preExistingValueSnapshot = JSON.parse(JSON.stringify(target.parameters.value)) } catch(_) { preExistingValueSnapshot = target.parameters.value }
                    }
                }
            } catch(_) { /* best-effort */ }
            // Optimization/guard: if we just materialized and the target field already equals the edited value,
            // skip issuing an update to avoid redundant UI churn.
            try {
                if (materializedRealPath) {
                    // Strong guarantee: Prefer a direct update of the newly materialized node immediately
                    try {
                        // Nothing here any more. The page used to keep a direct reference to the
                        // node it had just made, and write the value straight into it rather than
                        // through its path - with a stretch of pointer-correction beside it that
                        // looked for a child named `weight`, by that name. The entry comes from
                        // the backend now, with the edit already applied, so the value arrives
                        // the way every other value does.
                    } catch(_) { /* fall through to gates below if direct route not available */ }
                    
                    // First, compare against what the user actually saw (prevDisplay). If equal, skip.
                    const prevStr = String(prevDisplay ?? '')
                    const newStrDirect = String(newValue ?? '')
                    const eqNum = (() => {
                        // Use parseFloat to tolerate suffixes like ` kg` in display
                        const a = parseFloat(prevStr)
                        const b = parseFloat(newStrDirect)
                        return !isNaN(a) && !isNaN(b) && Math.abs(a - b) < 1e-9
                    })()
                    
                    if (prevStr === newStrDirect || eqNum) {
                        
                        // Nothing to mark. These are the branches taken when the entry has just been made and
                        // the value shown is already the value typed - which used to mean the change existed
                        // only in the page, so the save had to be told there was something to carry. The entry
                        // and the edit are written as part of being made now, so marking the document would
                        // leave it looking unsaved and send the whole of it up to repeat what the file says.
                        return
                    }
                    const arr = materializedRealPath.split('/')
                    const nodeAtTarget = this.findNodeByPath(this.app.currentDocument, arr)
                    if (nodeAtTarget) {
                        const currentStr = String(this.getNodeValue(nodeAtTarget) ?? '')
                        const newStr = String(newValue ?? '')
                        const eqNum2 = (() => { const a=parseFloat(currentStr), b=parseFloat(newStr); return !isNaN(a)&&!isNaN(b)&&Math.abs(a-b)<1e-9 })()
                        
                        if (currentStr === newStr || eqNum2) {
                            
                            // Paint the DOM immediately so the user sees the updated value on the new instance
                            try {
                                const targetPathArr = materializedRealPath.split('/')
                                const selector = `[data-path='${JSON.stringify(targetPathArr)}']`
                                let targetEl = null
                                // Scope to owning list to avoid touching stale duplicates
                                try {
                                    const listPathArr = targetPathArr.slice(0, -2)
                                    const listSelector = `[data-path='${JSON.stringify(listPathArr)}']`
                                    const listEl = this.scopedOne(listSelector)
                                    if (listEl) targetEl = listEl.querySelector(selector)
                                } catch(_) {}
                                if (!targetEl) targetEl = this.scopedOne(selector)
                                if (targetEl) {
                                    const holder = targetEl.querySelector('.field-value, .text-content, .overseer-list-value') || targetEl
                                    // Try to respect numeric formatting (precision, prefix, suffix)
                                    let display = String(newStr)
                                    try {
                                        const nodeAt = this.findNodeByPath(this.app.currentDocument, targetPathArr)
                                        const pref = String(this.getParameterValue(nodeAt, 'prefix') ?? '')
                                        const suf = String(this.getParameterValue(nodeAt, 'suffix') ?? '')
                                        const precRaw = this.getParameterValue(nodeAt, 'precision')
                                        let body = newStr
                                        const asNum = parseFloat(newStr)
                                        if (!isNaN(asNum)) {
                                            const p = (precRaw === null || precRaw === undefined) ? undefined : parseInt(precRaw, 10)
                                            if (!isNaN(p) && p >= 0) body = asNum.toFixed(p)
                                            else body = String(asNum)
                                        }
                                        display = `${pref}${body}${suf}`
                                    } catch(_) { /* fallback to raw newStr */ }
                                    this.setTextWithIcons(holder, display)
                                } else {
                                    // As a fallback, re-render the owning list subtree
                                    try {
                                        const listPathArr = materializedRealPath.split('/').slice(0, -2)
                                        this.rerenderSubtree(this.app.currentDocument, listPathArr)
                                    } catch(_) {}
                                }
                            } catch(_) { /* best-effort paint */ }
                            // We still want to mark the document modified minimally so save picks up the new instance.
                            // Nothing to mark. These are the branches taken when the entry has just been made and
                            // the value shown is already the value typed - which used to mean the change existed
                            // only in the page, so the save had to be told there was something to carry. The entry
                            // and the edit are written as part of being made now, so marking the document would
                            // leave it looking unsaved and send the whole of it up to repeat what the file says.
                            return
                        }
                    }
                }
            } catch(_) {}
            if (fieldPath && this.app && this.app.currentDocument) {
                if (DEBUG_MODE) console.log('🔧 Updating node in main document at path:', fieldPath, 'with value:', newValue)
                // If we have a materialized path, check the rendered element first; if it already shows the same value, skip
                try {
                    if (materializedRealPath && typeof newValue === 'string') {
                        const targetPathArr = materializedRealPath.split('/')
                        const sel = `[data-path='${JSON.stringify(targetPathArr)}']`
                        const el = this.scopedOne(sel)
                        if (el) {
                            const holder = el.querySelector('.field-value, .text-content, .overseer-list-value') || el
                            const shownRaw = holder ? this.textOf(holder) : ''
                            // Try to account for numeric fields that render with prefix/suffix (e.g., kg)
                            let prefix = '', suffix = ''
                            try {
                                const n = this.findNodeByPath(this.app.currentDocument, targetPathArr)
                                prefix = String(this.getParameterValue(n, 'prefix') ?? '')
                                suffix = String(this.getParameterValue(n, 'suffix') ?? '')
                            } catch(_) {}
                            const stripAffixes = (s) => {
                                let out = String(s || '')
                                if (prefix && out.startsWith(prefix)) out = out.slice(prefix.length)
                                if (suffix && out.endsWith(suffix)) out = out.slice(0, -suffix.length)
                                return out.trim()
                            }
                            const shown = stripAffixes(shownRaw)
                            const want = String(newValue ?? '')
                            const a = parseFloat(shown)
                            const b = parseFloat(want)
                            const eqNum3 = (!isNaN(a) && !isNaN(b) && Math.abs(a - b) < 1e-9)
                            // A field drawn as its `shown` text does not show its value, so what
                            // it shows says nothing about whether the value is already there.
                            let drawnAsShown = false
                            try { drawnAsShown = this.shownText(this.findNodeByPath(this.app.currentDocument, targetPathArr)) !== null } catch(_) {}
                            
                            if (!drawnAsShown && (shown === want || eqNum3)) {
                                
                                // Nothing to mark. These are the branches taken when the entry has just been made and
                                // the value shown is already the value typed - which used to mean the change existed
                                // only in the page, so the save had to be told there was something to carry. The entry
                                // and the edit are written as part of being made now, so marking the document would
                                // leave it looking unsaved and send the whole of it up to repeat what the file says.
                                return
                            }
                        }
                    }
                } catch(_) {}
                // Prefer a direct update of the newly materialized target (exact node reference) to avoid any mis-targeting
                let success = false
                try {
                } catch(_) { /* fall back to path-based below */ }
                if (!success) {
                    
                    success = this.updateNodeValueByPath(this.app.currentDocument, fieldPath, newValue)
                }
                if (!success) {
                    if (DEBUG_MODE) console.warn('⚠️ Failed to update node by path, attempting loose path resolution')
                    try {
                        const targetNode = this.resolveNodeByPathLoose(this.app.currentDocument, fieldPath)
                        if (targetNode) {
                            this.updateNodeValue(targetNode, newValue)
                        } else {
                            // Final fallback: use app-level robust resolver to locate the node
                            try {
                                const alt = (this.app && typeof this.app.getNodeByPath === 'function')
                                    ? this.app.getNodeByPath(this.app.currentDocument, fieldPath)
                                    : null
                                if (alt) {
                                    this.updateNodeValue(alt, newValue)
                                } else {
                                    if (DEBUG_MODE) console.warn('⚠️ Could not resolve target node via any resolver; falling back to local node update')
                                    this.updateNodeValue(node, newValue)
                                }
                            } catch (_) {
                                this.updateNodeValue(node, newValue)
                            }
                        }
                    } catch (_) {
                        this.updateNodeValue(node, newValue)
                    }
                }

                // If this was a guarded edit, mark the node so serializer can drop or revert the change
                try {
                    const mode = this.getEffectiveMutableMode(node, element)
                    const wasGuarded = (element && element.getAttribute && element.getAttribute('data-guarded-edit') === '1') || mode === 'guarded'
                    if (wasGuarded) {
                        const arr = String(fieldPath).split('/')
                        const target = this.findNodeByPath(this.app.currentDocument, arr)
                        if (target) {
                            if (!target.parameters) target.parameters = {}
                            target.parameters._guarded_edit = { Boolean: true }
                            if (preExistingValueSnapshot === undefined) {
                                // No explicit value existed prior; this override is new in-session -> allow serializer to drop it
                                target.parameters._guarded_was_new_override = { Boolean: true }
                            } else {
                                // Preserve the original explicit value to restore during serialization
                                try { target.parameters._guarded_original_value = JSON.parse(JSON.stringify(preExistingValueSnapshot)) } catch(_) { target.parameters._guarded_original_value = preExistingValueSnapshot }
                            }
                        }
                        try { element.removeAttribute('data-guarded-edit') } catch(_) {}
                    }
                } catch(_) { /* best-effort */ }
                // Immediately record this user edit for save-time merge to guard against
                // any interim resolve that might overwrite the value before persisting.
                try {
                    if (this.app && this.app._pendingUserEdits && typeof this.app._pendingUserEdits.set === 'function') {
                        this.app._pendingUserEdits.set(fieldPath, { value: newValue, ts: Date.now() })
                    }
                } catch(_) { /* best-effort only */ }
            } else {
                this.updateNodeValue(node, newValue)
            }
            // If user entered a formula, also set a client-side computed value to avoid showing raw formula on re-render
            if (isFormulaInput) {
                try {
                    if (!node.parameters) node.parameters = {}
                    node.parameters["_computed_value"] = { String: prevDisplay }
                } catch (e) {
                    // no-op
                }
            }
            if (DEBUG_MODE) console.log('Field updated:', node.name, newValue)

            // With an `on change` and a file, the value travels with the handler and the two are
            // written as one change, as an enum's pick is: written apart, they were two steps to
            // take back, and the handler's write could land before the value's and lose it. A
            // formula typed in, and an entry just made from a phantom, keep the way below.
            const handled = this.declaresEvent(node, 'change')
            if (handled && this.app && this.app.currentFile && fieldPath
                && !isFormulaInput && !isUnderPhantom && !materializedRealPath) {
                let target = null
                try { target = this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/')) } catch(_) {}
                const value = this.app.coerceToOverseerValue(target || node, newValue)
                try { await this.emitEvent(node, element, 'change', value) } catch(_) {}
                return
            }

            // Mark document as modified
            if (this.app && this.app.markDocumentModified) {
                this.app.markDocumentModified()
            }
            // Trigger reevaluation so formulas and computed values refresh
            if (this.app && this.app.reevaluateDocumentSelective) {
                // Use pre-captured field path for selective update
                if (fieldPath) {
                    if (DEBUG_MODE) console.log('🔄 Triggering selective update for field:', fieldPath)
                    // Pass the old and new values to help selective update system
                    const updateResult = await this.app.reevaluateDocumentSelective([fieldPath], [{
                        path: fieldPath,
                        oldValue: oldValue,
                        newValue: newValue
                    }])
                    
                    // Skip event emission for any successful selective update (DOM-only or backend
                    // selective), which keeps a chart from redrawing - unless the field has a
                    // handler of its own, which is then asked for after the value is in.
                    if (updateResult && updateResult.success && !handled) {
                        if (updateResult.domOnly) {
                            if (DEBUG_MODE) console.log('🎯 Skipping element event for DOM-only update (prevents chart refresh)')
                        } else {
                            if (DEBUG_MODE) console.log('🎯 Skipping element event for successful selective backend update (prevents chart refresh)')
                        }
                        skipElementEvent = true
                    }
                    // If we just materialized a phantom, ensure the correct instance element reflects the new value immediately
                    try {
                        if (materializedRealPath) {
                            const targetPathArr = materializedRealPath.split('/')
                            const selector = `[data-path='${JSON.stringify(targetPathArr)}']`
                            // Try to scope the search within the owning list container to avoid stale duplicates
                            let targetEl = null
                            try {
                                const listPathArr = targetPathArr.slice(0, -2)
                                const listSelector = `[data-path='${JSON.stringify(listPathArr)}']`
                                const listEl = this.scopedOne(listSelector)
                                if (listEl) {
                                    // Remove any stray duplicates for the same path outside this list container
                                    const allMatches = Array.from(this.scopedAll(selector))
                                    for (const m of allMatches) {
                                        if (!listEl.contains(m)) {
                                            try { m.remove() } catch(_) {}
                                        }
                                    }
                                    targetEl = listEl.querySelector(selector)
                                }
                            } catch(_) { /* ignore; fall back to global */ }
                            if (!targetEl) targetEl = this.scopedOne(selector)
                            if (targetEl) {
                                const holder = targetEl.querySelector('.field-value, .text-content, .overseer-list-value') || targetEl
                                const nv = (newValue == null) ? '' : String(newValue)
                                if (holder.classList && holder.classList.contains('text-content') && holder.classList.contains('markdown-enabled')) {
                                    this.setTextWithIcons(holder, nv)
                                } else {
                                    this.setTextWithIcons(holder, nv)
                                }
                                if (DEBUG_MODE) console.debug('[Overseer] Painted materialized field at', materializedRealPath)
                            } else {
                                if (DEBUG_MODE) console.debug('[Overseer] No DOM element yet for', materializedRealPath, '— refreshing list subtree again')
                                // Last resort: refresh owning list subtree again
                                try {
                                    const listPathArr = materializedRealPath.split('/').slice(0, -2) // .../WeightRecord__N/field -> take list path
                                    this.rerenderSubtree(this.app.currentDocument, listPathArr)
                                } catch(_) {}
                            }
                        }
                    } catch(_) {}
                    // If we used a direct update for a materialized target, suppress subsequent event emission to avoid unintended side-effects
                    if (usedDirectMaterializedUpdate) {
                        skipElementEvent = true
                    }
                } else {
                    if (DEBUG_MODE) console.warn('No field path available, falling back to full update')
                    await this.app.reevaluateDocumentSelective([])
                }
            }
            // Emit change event for actions (only if not DOM-only/ selective backend update)
            if (!skipElementEvent) {
                try { await this.emitEvent(node, element, 'change') } catch(_) {}
                // Also bubble a change event to the nearest link-proxy container (if any)
                try {
                    let p = element
                    while (p && p !== document.body && !p.hasAttribute?.('data-link-proxy')) { p = p.parentElement }
                    if (p && p.dataset && p.dataset.path) { await this.emitEvent(node, p, 'change') }
                } catch(_) {}
            }
        }
        
        // Leaving the window is not leaving the field: the editor stays open, what was typed in
        // it kept, and the field is finished when it is left on the page.
        input.addEventListener('blur', () => { if (!this.blurLeftTheWindow(input)) finishEditing() })
        input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && !isMultiline) {
                finishEditing()
            }
            if (e.key === 'Escape') {
                editingFinished = true
                draft.drop()
                element.style.display = displayBefore
                try {
                    input.remove()
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Input element already removed:', e)
                }
            }
        })
        // For a value set by other means than typing - a colour picked - which then travels the
        // same way a typed one does: the editor is given the value and finished at once.
        return { input, finish: finishEditing }
    }

    // Resolve a node by a canonical field path, tolerating instance suffixes ("__N") and ordinal segments ("#k"),
    // and traversing through transparent wrappers when necessary.
    resolveNodeByPathLoose(document, fieldPath) {
        try {
            const pathParts = String(fieldPath).split('/')
            let currentNodes = document
            let targetNode = null

            const exactName = (n) => (n ?? '').toString()
            const normalizeName = (n) => exactName(n)
                .replace(/__\d+$/, '')   // drop instance suffix like __6
                .replace(/#\d+$/, '')    // drop ordinal path suffix like #1
            const segInfo = (part) => {
                const idx = part.indexOf('#')
                return idx >= 0 ? { base: part.slice(0, idx), ord: parseInt(part.slice(idx+1), 10) || 0 } : { base: part, ord: 0 }
            }
            const isTransparent = (node) => {
                try {
                    const nn = exactName(node.name)
                    const nt = exactName(node.node_type || node.type)
                    return node.is_hierarchy_transparent === true || !nn || nn.toLowerCase() === nt.toLowerCase()
                } catch (_) { return false }
            }
            const findMatches = (nodes, wantBase, wantOrd) => {
                const baseNorm = normalizeName(wantBase)
                const hasInstanceSuffix = /__\d+$/.test(String(wantBase))
                // 1) Exact name match first
                const exactMatches = nodes.filter(n => exactName(n.name) === wantBase)
                if (wantOrd === 0 && exactMatches.length > 0) return exactMatches[0]
                if (exactMatches.length > wantOrd) return exactMatches[wantOrd]
                // If the caller specified an explicit instance suffix (e.g., WeightRecord__5) but we didn't
                // find an exact match, do NOT fall back to normalized or type-based matching — that could
                // resolve to the wrong sibling. Force a miss so upstream logic can re-materialize or error.
                if (hasInstanceSuffix) return null
                // 2) Name normalized match (handles '#k' and '__N')
                const normMatches = nodes.filter(n => normalizeName(n.name) === baseNorm)
                if (normMatches.length > 0) return normMatches[wantOrd] || normMatches[0] || null
                // 3) Fallback: match by node_type when names differ (e.g., '-' vs 'WeightRecord')
                const typeMatches = nodes.filter(n => normalizeName(n.node_type || n.type) === baseNorm)
                if (typeMatches.length > 0) return typeMatches[wantOrd] || typeMatches[0] || null
                // 4) Fallback: match by _original_type parameter (templated list items)
                const origMatches = nodes.filter(n => {
                    try {
                        const ot = n.parameters && (n.parameters._original_type || n.parameters._template_type)
                        return ot && normalizeName(ot) === baseNorm
                    } catch(_) { return false }
                })
                if (origMatches.length > 0) return origMatches[wantOrd] || origMatches[0] || null
                return null
            }

            for (let i = 0; i < pathParts.length; i++) {
                const part = pathParts[i]
                const { base, ord } = segInfo(part)
                // Try direct among current level
                let nextNode = findMatches(currentNodes, base, ord)
                // If not found, walk across transparent wrappers (BFS up to a small depth)
                if (!nextNode) {
                    let frontier = currentNodes.slice()
                    let depth = 0
                    const maxDepth = 4
                    while (!nextNode && depth < maxDepth) {
                        const childrenOfTransparents = []
                        for (const n of frontier) {
                            if (isTransparent(n) && Array.isArray(n.children)) {
                                const candidate = findMatches(n.children, base, ord)
                                if (candidate) { nextNode = candidate; break }
                                childrenOfTransparents.push(...n.children)
                            }
                        }
                        frontier = childrenOfTransparents
                        depth++
                    }
                }

                if (!nextNode) return null
                targetNode = nextNode
                if (i < pathParts.length - 1) {
                    currentNodes = Array.isArray(targetNode.children) ? targetNode.children : []
                }
            }
            return targetNode
        } catch (_) { return null }
    }

    /// An image or a sound pasted or dropped into a markdown editor is kept beside the document -
    /// the server or the app picks its name, under `images/<document name>/` or
    /// `sounds/<document name>/` - and the editor gets `![](that path)` where the caret is when
    /// the answer comes. Only a markdown text takes them, since only there is the reference drawn
    /// as the picture or the player. Anything else is left to the browser, so pasting text is as
    /// it always was.
    takeFilesInto(textarea) {
        const kept = (files) => Array.from(files || []).filter((f) => f && /^(image|audio)\//.test(f.type || ''))
        const take = (files) => { for (const file of files) this.keepFileInto(textarea, file) }
        textarea.addEventListener('paste', (e) => {
            const files = kept(e.clipboardData && e.clipboardData.files)
            if (files.length === 0) return
            e.preventDefault()
            take(files)
        })
        textarea.addEventListener('dragover', (e) => {
            if (e.dataTransfer && Array.from(e.dataTransfer.items || []).some((i) => i.kind === 'file')) e.preventDefault()
        })
        textarea.addEventListener('drop', (e) => {
            const files = kept(e.dataTransfer && e.dataTransfer.files)
            if (files.length === 0) return
            e.preventDefault()
            take(files)
        })
    }

    /// Keeps one image or sound beside the document and puts its reference at the caret. Files
    /// are kept one after another, in the order given, so their references land in that order.
    /// A sound `recorded` on the page, where the theme shows the box asking for a transcription,
    /// is referred to with it ticked: what is recorded here is usually said for someone to read.
    ///
    /// A recording exists nowhere else, so it is never let go without a word: kept but with its
    /// editor gone, it lands in the editor opened again on the same field, or its reference is
    /// shown to be put in by hand; refused, the reason is shown with a way to try again and a way
    /// to download it. `doc` is the document it was recorded in, which the page may have left.
    keepFileInto(textarea, file, { recorded = false, doc = null } = {}) {
        const previous = this._keeping || Promise.resolve()
        this._keepsUnderWay = (this._keepsUnderWay || 0) + 1
        const keeping = previous.then(async () => {
            const into = doc || (this.app && this.app.currentFile) || ''
            const sound = /^audio\//.test(file.type || '')
            const what = sound ? 'sound' : 'image'
            const refused = (reason) => {
                const sentence = `The ${what} was not kept (${megabytes(file.size || 0)}): ${reason}`
                if (recorded) {
                    this.sayAboutRecording(sentence, {
                        file,
                        retry: () => this.keepFileInto(textarea, file, { recorded, doc: into }),
                    })
                } else {
                    this.sayRefused(textarea, sentence)
                }
            }
            if (!into) {
                refused('no document is open to keep it beside')
                return
            }
            let path
            try {
                const data = await new Promise((resolve, reject) => {
                    const reader = new FileReader()
                    reader.onload = () => resolve(String(reader.result || '').replace(/^data:[^,]*,/, ''))
                    reader.onerror = () => reject(reader.error)
                    reader.readAsDataURL(file)
                })
                path = await this.ask(sound ? 'save_overseer_audio' : 'save_overseer_image', { path: into, mime: file.type, data })
            } catch (e) {
                refused(e && e.message ? e.message : String(e))
                return
            }
            if (typeof path !== 'string') return
            const alt = sound && recorded && this.themeAbove(textarea, 'audio-request') === 'transcription' ? SOUND_REQUESTED : ''
            const reference = `![${alt}](${path})`
            const editor = this.editorFor(textarea, into)
            if (!editor) {
                this.sayAboutRecording(`The ${what} was kept, but its editor had closed: put ${reference} into the text where it belongs`)
                return
            }
            this.sayRefused(null, null)
            this.dropRecordingNote()
            editor.setRangeText(reference, editor.selectionStart, editor.selectionEnd, 'end')
            editor.dispatchEvent(new Event('input', { bubbles: true }))
        }).finally(() => { this._keepsUnderWay-- })
        this._keeping = keeping.catch(() => {})
        return keeping
    }

    /// The editor a reference kept for `textarea` goes into: that one while it is on the page,
    /// else the one opened again on the same field of the same document after a drawing took it
    /// away - see `keepDraftOf` - else none.
    editorFor(textarea, doc) {
        if (textarea && textarea.isConnected) return textarea
        const reopened = this._draftEditor
        if (!reopened || !reopened.isConnected || !textarea || !textarea.dataset.draftOf) return null
        if (doc && this.app && this.app.currentFile !== doc) return null
        return reopened.dataset.draftOf === textarea.dataset.draftOf ? reopened : null
    }

    /// A word about a recording that did not reach its text, kept on the page until it is
    /// dismissed: a drawing of the document, another refusal, the editor closing - none of them
    /// takes it away, so what was recorded is never lost with it. With `file`, it offers to
    /// download the recording, and with `retry`, to send it again. One at a time.
    sayAboutRecording(sentence, { file = null, retry = null } = {}) {
        this.dropRecordingNote()
        if (typeof document === 'undefined') return
        const note = document.createElement('div')
        note.className = 'overseer-recording-note'
        note.setAttribute('role', 'alert')
        const text = document.createElement('span')
        text.textContent = sentence
        note.appendChild(text)
        let url = null
        const add = (control) => { note.appendChild(document.createTextNode(' ')); note.appendChild(control) }
        if (retry) {
            const again = document.createElement('button')
            again.type = 'button'
            again.textContent = 'Try again'
            again.addEventListener('click', (e) => { e.preventDefault(); this.dropRecordingNote(); retry() })
            add(again)
        }
        if (file && typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function') {
            url = URL.createObjectURL(file)
            const download = document.createElement('a')
            download.href = url
            const extension = (/^audio\/([a-z0-9]+)/i.exec(file.type || '') || [])[1] || 'webm'
            download.download = `recording-${new Date().toISOString().replace(/[:.]/g, '-')}.${extension === 'mpeg' ? 'mp3' : extension}`
            download.textContent = 'Download'
            add(download)
        }
        const dismiss = document.createElement('button')
        dismiss.type = 'button'
        dismiss.textContent = 'Dismiss'
        dismiss.addEventListener('click', (e) => { e.preventDefault(); this.dropRecordingNote() })
        add(dismiss)
        note.letGo = () => { if (url) URL.revokeObjectURL(url) }
        // At the foot of the page rather than beside the editor, where a drawing of the
        // document would take it away.
        document.body.appendChild(note)
        this._recordingNote = note
    }

    dropRecordingNote() {
        const note = this._recordingNote
        if (!note) return
        this._recordingNote = null
        if (note.letGo) note.letGo()
        note.remove()
    }

    /// The `Record` button of a markdown editor: it records from the microphone until pressed
    /// again, then keeps the recording beside the document as a dropped sound is kept. It is not
    /// drawn where the page cannot record - a browser allows the microphone only over HTTPS or on
    /// the machine itself. The microphone is let go whenever the recording ends.
    ///
    /// It records at a voice's rate, and stops and keeps the recording by itself as it nears the
    /// most a sound may weigh. A drawing that takes the button off the page stops and keeps it as
    /// well. Answers what the editor calls as it closes: `{ keep: true }`, on Save, stops and keeps
    /// what is being recorded and answers a promise of its keeping, or null when nothing was being
    /// recorded; without, on Cancel, drops it and says so.
    addRecordButton(toolbar, textarea) {
        const canRecord = typeof window !== 'undefined' && typeof window.MediaRecorder === 'function' &&
            typeof navigator !== 'undefined' && navigator.mediaDevices && typeof navigator.mediaDevices.getUserMedia === 'function'
        if (!canRecord) return () => null
        const button = document.createElement('button')
        button.type = 'button'
        button.className = 'record-btn'
        button.textContent = 'Record'
        toolbar.appendChild(button)
        let recording = null
        const letGo = (r) => {
            if (r.timer) clearInterval(r.timer)
            for (const track of r.stream.getTracks()) track.stop()
            button.classList.remove('recording')
            button.textContent = 'Record'
        }
        const stop = (r) => {
            if (r.recorder.state !== 'inactive') r.recorder.stop()
            else { letGo(r); r.finish() }
        }
        const start = async () => {
            let stream
            try {
                stream = await navigator.mediaDevices.getUserMedia({ audio: true })
            } catch (e) {
                this.sayRefused(textarea, `The microphone could not be used: ${e && e.name ? e.name : e}`)
                return
            }
            if (!textarea.isConnected) {
                for (const track of stream.getTracks()) track.stop()
                return
            }
            const types = ['audio/webm;codecs=opus', 'audio/ogg;codecs=opus', 'audio/mp4', 'audio/webm']
            const type = types.find((t) => typeof MediaRecorder.isTypeSupported !== 'function' || MediaRecorder.isTypeSupported(t))
            let recorder
            try {
                const options = { audioBitsPerSecond: SOUND_BITS_PER_SECOND }
                if (type) options.mimeType = type
                recorder = new MediaRecorder(stream, options)
            } catch (e) {
                for (const track of stream.getTracks()) track.stop()
                this.sayRefused(textarea, `The sound could not be recorded: ${e && e.name ? e.name : e}`)
                return
            }
            const r = {
                stream, recorder, chunks: [], size: 0, dropped: false, full: false, began: Date.now(), timer: null,
                doc: (this.app && this.app.currentFile) || '',
            }
            r.done = new Promise((resolve) => { r.finish = resolve })
            recording = r
            recorder.addEventListener('dataavailable', (e) => {
                if (!e.data || !e.data.size) return
                r.chunks.push(e.data)
                r.size += e.data.size
                if (r.size >= SOUND_STOPS_AT && !r.full) {
                    r.full = true
                    stop(r)
                }
            })
            recorder.addEventListener('stop', () => {
                letGo(r)
                if (recording === r) recording = null
                if (r.dropped || !r.chunks.length) { r.finish(); return }
                const mime = (recorder.mimeType || type || r.chunks[0].type || 'audio/webm')
                const kept = this.keepFileInto(textarea, new Blob(r.chunks, { type: mime }), { recorded: true, doc: r.doc })
                if (r.full) {
                    kept.then(() => {
                        if (!this._recordingNote) {
                            this.sayRefused(this.editorFor(textarea, r.doc), 'The recording reached the longest a sound may be, and was stopped and kept')
                        }
                    })
                }
                r.finish(kept)
            })
            this.sayRefused(null, null)
            // In slices, so that its size is known as it goes.
            recorder.start(1000)
            button.classList.add('recording')
            button.textContent = 'Stop 0:00'
            r.timer = setInterval(() => {
                // Taken off the page by a drawing: nothing is left to stop it with.
                if (!button.isConnected) { stop(r); return }
                button.textContent = `Stop ${audioTime((Date.now() - r.began) / 1000)}`
            }, 250)
        }
        button.addEventListener('click', (e) => {
            e.preventDefault()
            if (recording) {
                stop(recording)
                return
            }
            start()
        })
        return ({ keep = false } = {}) => {
            const r = recording
            if (!r) return null
            recording = null
            if (!keep) {
                r.dropped = true
                try { this.app && this.app.setStatus && this.app.setStatus('The recording was dropped with the edit', '', 'warning') } catch (_) { /* no status bar */ }
            }
            stop(r)
            return keep ? r.done : null
        }
    }

    /**
     * A drop-down of the vocabulary a chip mark reads, while one is typed in `textarea`: `#ma`
     * offers the entries of the `#` lists `node` sees that answer `ma`, and picking one writes
     * `<#markdown-editor>` in place of what was typed. Arrows move, Enter or Tab or a click
     * picks, and Escape closes the drop-down alone - the editor's own keys but Ctrl+Enter wait while it
     * is open.
     * A mark no vocabulary names lists for offers nothing. Answers what closes it for good.
     */
    offerMarksTypedIn(textarea, node) {
        let menu = null
        let typed = null
        let keys = []
        let lit = 0

        const close = () => {
            if (menu) menu.remove()
            menu = null
            typed = null
        }
        const light = (at) => {
            lit = (at + keys.length) % keys.length
            menu.querySelectorAll('.mark-option').forEach((row, i) => row.classList.toggle('mark-option-lit', i === lit))
            menu.children[lit]?.scrollIntoView?.({ block: 'nearest' })
        }
        const pick = (key) => {
            if (!typed) return
            const written = `<${typed.mark}${key}>`
            const { start, end } = typed
            close()
            const at = start + written.length
            replaceIn(textarea, { from: start, to: end, insert: written, selFrom: at, selTo: at })
        }
        const place = () => {
            const box = textarea.getBoundingClientRect()
            let left = box.left
            let top = box.bottom
            try {
                const caret = textarea.caretRect ? textarea.caretRect() : caretPlaceIn(textarea)
                left = box.left + caret.left
                top = box.top + Math.min(caret.top + caret.height, box.height)
            } catch (_) { /* below the textarea */ }
            menu.style.left = `${Math.max(0, Math.min(left, window.innerWidth - menu.offsetWidth - 4))}px`
            menu.style.top = `${top + 2}px`
        }
        const offer = () => {
            const found = chipMarkAtCaret(textarea.value, textarea.selectionStart)
            if (!found || textarea.selectionStart !== textarea.selectionEnd || !this.vocabularyFor(node, found.mark)) return close()
            const vocabulary = this.tagVocabulary(node, found.mark)
            // Every list the vocabulary names, not only the first a field's picker offers: a
            // mention can name a closed item as well as an open one. The first list's come first.
            const matching = vocabularyMatches(vocabulary, found.query, 20, true)
            if (matching.length === 0) return close()
            typed = found
            keys = matching
            if (!menu) {
                menu = document.createElement('div')
                menu.className = 'mark-complete'
                menu.setAttribute('role', 'listbox')
                // Beside the editor rather than on the body, so that it is drawn in the theme the
                // text is.
                const beside = textarea.parentNode?.parentNode || document.body
                beside.appendChild(menu)
                raiseToTopLayer(menu)
            }
            menu.textContent = ''
            for (const key of keys) {
                const known = vocabulary.get(key)
                const row = document.createElement('div')
                row.className = 'mark-option'
                row.setAttribute('role', 'option')
                row.dataset.key = key
                const chip = this.tagChip(key, known, null)
                chip.classList.add('inline-chip')
                chip.dataset.mark = found.mark
                row.appendChild(chip)
                // Beside the chip, what tells one entry from another when the chip alone may not:
                // its title, else its key under a name.
                const says = known?.hover || (known?.named ? key : '')
                if (says) {
                    const aside = document.createElement('span')
                    aside.className = 'mark-option-says'
                    this.setTextWithIcons(aside, String(says))
                    row.appendChild(aside)
                }
                // Pressed without taking the focus from the text, which would close the drop-down first.
                row.addEventListener('mousedown', (e) => { e.preventDefault(); pick(key) })
                menu.appendChild(row)
            }
            light(0)
            place()
        }

        textarea.addEventListener('input', offer)
        textarea.addEventListener('click', offer)
        textarea.addEventListener('blur', close)
        textarea.addEventListener('scroll', () => { if (menu) place() })
        textarea.addEventListener('keydown', (e) => {
            if (!menu) return
            const held = () => { e.preventDefault(); e.stopImmediatePropagation() }
            // Ctrl+Enter still saves: the drop-down only closes.
            if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) close()
            else if (e.key === 'ArrowDown') { held(); light(lit + 1) }
            else if (e.key === 'ArrowUp') { held(); light(lit - 1) }
            else if (e.key === 'Enter' || e.key === 'Tab') { held(); pick(keys[lit]) }
            else if (e.key === 'Escape') { held(); close() }
            else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') {
                setTimeout(offer, 0)
            }
        })
        return close
    }

    makeMarkdownFieldEditable(element, node) {
        // Get the raw markdown text from the node, not the rendered HTML
        const rawMarkdown = this.getNodeValue(node) || ''
        
        // Create a container for the markdown editor
        const editorContainer = document.createElement('div')
        editorContainer.className = 'markdown-editor-container'
        
        // Create toolbar
        const toolbar = document.createElement('div')
        toolbar.className = 'markdown-toolbar'
        
        // Mode toggle button
        const modeToggle = document.createElement('button')
        modeToggle.textContent = 'Preview'
        modeToggle.className = 'mode-toggle-btn'
        toolbar.appendChild(modeToggle)

        // The source or the formatted view, whichever is not open; the one used last is kept.
        const viewToggle = document.createElement('button')
        viewToggle.type = 'button'
        viewToggle.className = 'view-toggle-btn'
        toolbar.appendChild(viewToggle)
        
        // Save button
        const saveBtn = document.createElement('button')
        saveBtn.textContent = 'Save'
        saveBtn.className = 'save-btn'
        toolbar.appendChild(saveBtn)
        
        // Cancel button
        const cancelBtn = document.createElement('button')
        cancelBtn.textContent = 'Cancel'
        cancelBtn.className = 'cancel-btn'
        toolbar.appendChild(cancelBtn)
        
        editorContainer.appendChild(toolbar)
        const formatBar = this.createFormatBar(() => editor)
        editorContainer.appendChild(formatBar)
        
        // Create textarea for editing
        const textarea = document.createElement('textarea')
        textarea.value = rawMarkdown
        textarea.className = 'markdown-editor'
        textarea.rows = 10
        textarea.placeholder = 'Enter markdown text...'
        editorContainer.appendChild(textarea)
        // The text, in whichever view shows it: everything below works on it, not on the textarea.
        const editor = new TextSurface(textarea, rawMarkdown, {
            drawMark: (source) => this.drawnMark(source, node),
            // Signed as a click on the drawn text is - see `pressTextControl`.
            pressControl: (text, kind, line) => {
                const viewer = this.viewer || (typeof window !== 'undefined' && window.app && window.app.renderer && window.app.renderer.viewer) || ''
                const signer = viewer && this.themeAt(element, 'markdown-sign') === 'me' ? viewer : null
                return withTextControlPressed(text, kind, line, signer)
            },
        })
        // Before the editor's own keys, so that Enter and Escape reach the drop-down first.
        const dropMarks = this.offerMarksTypedIn(editor, node)
        const dropRecording = this.addRecordButton(toolbar, editor)
        
        // Create preview div (initially hidden)
        const preview = document.createElement('div')
        preview.className = 'markdown-preview'
        preview.style.display = 'none'
        editorContainer.appendChild(preview)
        
        // Insert editor container. The value is shown again as it was drawn, for the reason
        // makeFieldEditable gives.
        const displayBefore = element.style.display
        element.style.display = 'none'
    element.parentNode.insertBefore(editorContainer, element.nextSibling)
        textarea.focus()
        const draft = this.keepDraftOf(element, node, editor, rawMarkdown)
        this.takeFilesInto(editor)

        const nameView = () => {
            viewToggle.textContent = editor.formatted ? 'Source' : 'Formatted'
            viewToggle.title = editor.formatted ? 'Edit the markdown source' : 'Edit the text as it is drawn'
        }
        const useView = async (wanted) => {
            if (wanted === 'source') editor.useSource()
            else {
                try {
                    await editor.useFormatted()
                } catch (_) {
                    try { this.app && this.app.setStatus && this.app.setStatus('The formatted view could not be loaded; the source is shown', '', 'warning') } catch (_) { /* no status bar */ }
                }
            }
            nameView()
        }
        nameView()
        // Pressed without taking the focus from the text, which the view opened then takes.
        viewToggle.addEventListener('mousedown', (e) => e.preventDefault())
        viewToggle.addEventListener('click', () => {
            const wanted = editor.formatted ? 'source' : 'formatted'
            try { localStorage.setItem(TEXT_VIEW_MEMORY, wanted) } catch (_) { /* this time only */ }
            useView(wanted)
        })
        // Opened in the view used last; settled once it is open, for whatever waits on it.
        editor.ready = textViewWanted() === 'formatted' ? useView('formatted') : Promise.resolve()

        let isPreviewMode = false
        
        // Mode toggle functionality
        modeToggle.addEventListener('click', () => {
            if (isPreviewMode) {
                // Switch to edit mode
                editor.show(true)
                formatBar.style.display = ''
                viewToggle.style.display = ''
                preview.style.display = 'none'
                modeToggle.textContent = 'Preview'
                isPreviewMode = false
                editor.focus()
            } else {
                // Switch to preview mode
                preview.innerHTML = this.renderMarkdown(editor.text, node)
                editor.show(false)
                formatBar.style.display = 'none'
                viewToggle.style.display = 'none'
                preview.style.display = 'block'
                modeToggle.textContent = 'Edit'
                isPreviewMode = true
            }
        })
        
    let finishing = false
    const finishEditing = async (save = true) => {
            if (finishing) return
            finishing = true
            // A recording under way is part of the edit being saved: it is stopped and kept, and
            // the text waits for its reference - as for any sound or image still on its way.
            if (save) {
                const recorded = dropRecording({ keep: true })
                if (recorded || this._keepsUnderWay > 0) {
                    saveBtn.disabled = true
                    await recorded
                    await this._keeping
                }
            }
            dropMarks()
            dropRecording()
            draft.drop()
            // A textarea gives its text with every line break made `\n`: a text that came with
            // `\r\n` and was not touched is saved as it came, not as a change of its breaks.
            const edited = editor.text
            const newValue = edited === rawMarkdown.replace(/\r\n/g, '\n') ? rawMarkdown : edited
            editor.close()
            if (save) {
                // Update the element with rendered markdown
                element.innerHTML = this.renderMarkdown(newValue, node)
                this.wakeControls(element, node)
                
                await this.writeMarkdownText(element, node, newValue, () => {
                    element.style.display = displayBefore
                    editorContainer.remove()
                })
            }
            
            // Clean up
            element.style.display = displayBefore
            editorContainer.remove()
        }
        
        // Event handlers
        saveBtn.addEventListener('click', () => finishEditing(true))
        cancelBtn.addEventListener('click', () => finishEditing(false))
        
        // Keyboard shortcuts. Each prevents the default, which keeps it from the formatted view's
        // own keys as well: Ctrl+Enter there would add a line to the text being saved.
        editor.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') {
                e.preventDefault()
                finishEditing(false)
            }
            if (e.ctrlKey && e.key === 'Enter') {
                e.preventDefault()
                finishEditing(true)
            }
            if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
                const command = TEXT_COMMANDS.find((c) => c.key && c.key === e.key.toLowerCase())
                if (command) {
                    e.preventDefault()
                    runTextCommand(editor, command)
                }
            }
        })
    }

    /// The row of formatting buttons above the text editor: one for each of TEXT_COMMANDS, drawn
    /// with its library icon, each applied to the selection of the editor `editorOf` answers. A
    /// press keeps the focus and the selection where they are.
    createFormatBar(editorOf) {
        const bar = document.createElement('div')
        bar.className = 'markdown-format-bar'
        bar.setAttribute('role', 'toolbar')
        let group = null
        for (const command of TEXT_COMMANDS) {
            if (!group || command.group) {
                group = document.createElement('div')
                group.className = 'markdown-format-group'
                bar.appendChild(group)
            }
            const button = document.createElement('button')
            button.type = 'button'
            button.className = `format-btn format-${command.name}`
            button.dataset.command = command.name
            const title = command.key ? `${command.title} (Ctrl+${command.key.toUpperCase()})` : command.title
            button.title = title
            button.setAttribute('aria-label', command.title)
            const icon = document.createElement('span')
            icon.className = 'icon'
            for (const [attr, value] of Object.entries(iconAttributes(command.icon))) icon.setAttribute(attr, value)
            button.appendChild(icon)
            button.addEventListener('mousedown', (e) => e.preventDefault())
            button.addEventListener('click', () => runTextCommand(editorOf(), command))
            group.appendChild(button)
        }
        return bar
    }

    /// A tick or an untick of the box on a sound in a text, `element`: that one reference's alt
    /// text is rewritten, to `transcribe` or to nothing, and the text is written as an edit of it
    /// would be. Only where the theme shows the box, and only into a text that may be changed and
    /// holds what is drawn - not a formula's result, nor a `shown` text; anywhere else the box
    /// stays as it was drawn.
    askForTranscription(element, node, player, wanted) {
        if (this.themeAt(player, 'audio-request') !== 'transcription') return null
        return this.rewriteDrawnText(element, node, (was) =>
            withSoundAlt(was, Number(player.dataset.audioIndex), wanted ? SOUND_REQUESTED : '', player.dataset.audioFile))
    }

    /// The text drawn in `element` - the node it holds, found again in the document - if a
    /// control drawn in it may rewrite it: one that may be changed and holds what is drawn, not a
    /// formula's result nor a `shown` text. Null anywhere else.
    rewritableText(element, node) {
        const doc = this.app && this.app.currentDocument
        let target = null
        try { target = (doc && this.findNodeByPath(doc, this.buildNodePath(element))) || node } catch (_) { target = node }
        if (!target || this.getEffectiveMutableMode(target, element) !== 'true') return null
        if (this.shownText(target) !== null) return null
        const raw = target.parameters && target.parameters.value
        if (raw && typeof raw === 'object' && raw.Formula !== undefined) return null
        return target
    }

    /// Rewrites the text drawn in `element` from a control drawn in it - a sound's transcription
    /// box, a task's box: `rewrite` is given what the text says and gives what it is to say, or
    /// null for nothing. It is drawn again from that and written as an edit of it would be. Only
    /// into a `rewritableText`; anywhere else nothing changes.
    rewriteDrawnText(element, node, rewrite) {
        const target = this.rewritableText(element, node)
        if (!target) return null
        const was = String(this.getNodeValue(target) ?? '')
        const now = rewrite(was)
        if (now === null || now === undefined || now === was) return null
        element.innerHTML = this.renderMarkdown(now, target)
        this.wakeControls(element, target)
        return this.writeMarkdownText(element, target, now)
    }

    /// Opens the controls of the markdown drawn in `element` - task boxes, selectors' and votes'
    /// options - where a click may rewrite the text: see `rewritableText`. They are drawn shut, so
    /// a text that cannot be changed keeps them so. Options are numbered here, in the order they
    /// stand, which is the order `withChoiceMade` and `withVoteAdded` count them in.
    wakeControls(element, node) {
        if (!element || !element.querySelector) return
        const controls = element.querySelectorAll('.ov-task, .ov-choice, .ov-vote')
        if (!controls.length) return
        element.querySelectorAll('.ov-choice').forEach((option, i) => { option.dataset.choiceIndex = String(i) })
        element.querySelectorAll('.ov-vote').forEach((option, i) => { option.dataset.voteIndex = String(i) })
        const open = !!this.rewritableText(element, node)
        for (const control of controls) control.disabled = !open
        this.drawSignatures(element, node)
    }

    /// The person chips a task, a selector's option or a vote's ends with - who ticked, chose or
    /// voted, as a signed click writes them (see `pressTextControl`) - drawn as their icons alone,
    /// as on a bench, the full chip on hover. Drawn wherever the text holds them, whether or not
    /// the theme signs: the text says who.
    drawSignatures(element, node) {
        const holders = element.querySelectorAll(
            'li.ov-task-item > .ov-task-text, li.ov-choice-item > .ov-choice-text, li.ov-vote-item > .ov-vote-text, ' +
            'li.ov-choice-item > p:first-child, li.ov-vote-item > p:first-child')
        let people = null
        for (const holder of holders) {
            for (let at = holder.lastChild; at; at = at.previousSibling) {
                if (at.nodeType === 3 && !at.textContent.trim()) continue
                const chip = at.nodeType === 1 && at.classList.contains('inline-chip') && at.dataset.mark === '@' ? at : null
                if (!chip || chip.classList.contains('chip-icon-only')) break
                if (!people) people = this.tagVocabulary(node, '@')
                const known = people.get(chip.dataset.tag)
                if (known) this.iconOnlyChip(chip, chip.dataset.tag, known)
            }
        }
    }

    /// A click on a control drawn in the markdown of `element` - a task's box, a selector's or a
    /// vote's option: the control does not change itself - the text's line for it is rewritten,
    /// and the text drawn again from what it then says.
    /// Where the theme's `markdown/sign` is `me` and someone is signed in, the click is signed
    /// with their chip at the line's end.
    pressTextControl(element, node, control) {
        const list = control.classList
        // A pane beside the page has a renderer of its own, and the page's knows who is looking.
        const viewer = this.viewer || (typeof window !== 'undefined' && window.app && window.app.renderer && window.app.renderer.viewer) || ''
        const signer = viewer && this.themeAt(element, 'markdown-sign') === 'me' ? viewer : null
        return this.rewriteDrawnText(element, node, (was) => {
            if (list.contains('ov-task')) return withTaskTicked(was, Number(control.dataset.taskIndex), !control.hasAttribute('checked'), signer)
            if (list.contains('ov-choice')) return withChoiceMade(was, Number(control.dataset.choiceIndex), signer)
            if (list.contains('ov-vote')) return withVoteToggled(was, Number(control.dataset.voteIndex), signer)
            return null
        })
    }

    /// Writes a markdown text's new value: into the document, and then through its `on change`
    /// when it has one, which carries the text with it as one change, else as an edit of the
    /// field. The markdown editor's Save and a sound's transcription box both write through it.
    /// `beforeHandler` runs just before the handler is asked, for what has to leave the page first.
    async writeMarkdownText(element, node, newValue, beforeHandler = () => {}) {
        // Compute field path for selective updates and guarded marking
        let fieldPath = null
        try { fieldPath = this.buildNodePath(element).join('/') } catch(_) {}
        // Snapshot any pre-existing explicit value to support guarded restore on save
        let preExistingValueSnapshot = undefined
        let targetNode = null
        try {
            if (fieldPath && this.app && this.app.currentDocument) {
                targetNode = this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/'))
                if (targetNode && targetNode.parameters && targetNode.parameters.value !== undefined) {
                    try { preExistingValueSnapshot = JSON.parse(JSON.stringify(targetNode.parameters.value)) } catch(_) { preExistingValueSnapshot = targetNode.parameters.value }
                }
            }
        } catch(_) { /* best-effort */ }
        
        // What it said before, read before it is overwritten - see the call below.
        let was = null
        try { was = this.getNodeValue(targetNode || node) } catch(_) {}

        // Update the node value in the document structure (prefer resolved target by path)
        try {
            if (targetNode) this.updateNodeValue(targetNode, newValue)
            else this.updateNodeValue(node, newValue)
        } catch(_) { this.updateNodeValue(node, newValue) }
        if (DEBUG_MODE) console.log('Markdown field updated:', node.name, newValue)

        // If this was a guarded edit, mark flags so serializer can drop/revert
        try {
            const wasGuarded = element && element.getAttribute && element.getAttribute('data-guarded-edit') === '1'
            if (wasGuarded && (targetNode || fieldPath)) {
                const tgt = targetNode || (this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/')))
                if (tgt) {
                    if (!tgt.parameters) tgt.parameters = {}
                    tgt.parameters._guarded_edit = { Boolean: true }
                    if (preExistingValueSnapshot === undefined) {
                        tgt.parameters._guarded_was_new_override = { Boolean: true }
                    } else {
                        try { tgt.parameters._guarded_original_value = JSON.parse(JSON.stringify(preExistingValueSnapshot)) } catch(_) { tgt.parameters._guarded_original_value = preExistingValueSnapshot }
                    }
                }
                try { element.removeAttribute('data-guarded-edit') } catch(_) {}
            }
        } catch(_) { /* best-effort */ }

        // With an `on change` and a file, the text travels with the handler and the two
        // are written as one change, as an enum's pick is. Written first and the handler
        // asked for after, the handler's write landed before the text's did, and the
        // text was lost: a comment edited in a project tracker came back empty.
        if (this.declaresEvent(node, 'change') && this.app && this.app.currentFile) {
            beforeHandler()
            try { await this.emitEvent(node, element, 'change', { String: newValue }) } catch(_) {}
            return
        }

        // Mark document as modified
        if (this.app && this.app.markDocumentModified) {
            this.app.markDocumentModified()
        }
        // Trigger reevaluation so formulas/computed params refresh
        if (this.app && this.app.reevaluateDocumentSelective) {
            // Try to determine field path for selective update
            try {
                const fp = fieldPath || this.buildNodePath(element).join('/')
                // With the value - see the note in `createTagsElement`, which had the
                // same fault. Naming only the path says "this changed, work out what
                // follows from it" and leaves the change itself to the save, so the
                // document went up as text and was written over the file. Every other
                // field already passes the value; this one did not, so editing a
                // markdown field was the one edit that still sent the document.
                this.app.reevaluateDocumentSelective(
                    [fp], [{ path: fp, oldValue: was, newValue }]
                )
            } catch (e) {
                if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                this.app.reevaluateDocumentSelective([])
            }
        }
// Emit change event for actions
try { await this.emitEvent(node, element, 'change') } catch(_) {}
// Also bubble a change event to the nearest link-proxy container (if any),
// so containers can react (e.g., ensure_in_list for phantom links)
try {
    let p = element
    while (p && p !== document.body && !p.hasAttribute?.('data-link-proxy')) { p = p.parentElement }
    if (p && p.dataset && p.dataset.path) {
        await this.emitEvent(node, p, 'change')
    }
} catch(_) {}
    }

    // Emit an event to the backend action executor for a given node
    /**
     * If `element` sits inside a link proxy showing a phantom preview, turn that preview into
     * a real list entry and return the element's path within it.
     *
     * A phantom is a preview of what a list entry *would* look like for a key that has no
     * entry yet - a day with nothing logged, say. Its rendered paths carry a literal
     * `<phantom>` segment, which exists only in the DOM: the backend cannot resolve it, so an
     * action addressed that way fails. Editing a field already materializes first; an event
     * fired from a button inside the preview has to do the same, or the button does nothing
     * on exactly the days a user most wants to use it.
     *
     * Returns the real path as an array, or null when the element is not in a phantom.
     */
    /// Make the entry a press on a preview needs, and run the press with it when `press` is given.
    ///
    /// Answers `{ path, ran, answer }`: where the pressed node now is, and whether the press has
    /// already happened as part of making the entry - in which case `answer` is what it said.
    async _materializePhantomForEvent(element, press = null) {
        try {
            if (!element) return null
            let container = element
            while (container && container !== document.body && !container.hasAttribute?.('data-link-phantom')) {
                container = container.parentElement
            }
            if (!container || !container.hasAttribute?.('data-link-phantom')) return null

            const meta = JSON.parse(container.getAttribute('data-link-phantom') || '{}')
            const containerPathArr = JSON.parse(container.dataset.path || '[]')
            const elementPathArr = (element.dataset && element.dataset.path)
                ? JSON.parse(element.dataset.path)
                : this.buildNodePath(element)

            // Element path is [...containerPath, '<phantom>', ...tail]; keep the tail so the
            // event lands on the same node inside the newly materialized entry.
            let metaWithTail = meta
            const idxAfterPhantom = containerPathArr.length + 1
            if (elementPathArr[containerPathArr.length] === '<phantom>' && elementPathArr.length > idxAfterPhantom) {
                const derivedTail = elementPathArr.slice(idxAfterPhantom)
                const existingTail = Array.isArray(meta.tailSegments) ? meta.tailSegments : []
                let i = 0
                while (i < derivedTail.length && i < existingTail.length && derivedTail[i] === existingTail[i]) i++
                metaWithTail = Object.assign({}, meta, { tailSegments: existingTail.concat(derivedTail.slice(i)) })
            }

            // Honour the container's phantom-materialize policy, as the edit path does.
            let position = 'append'
            try {
                const containerNode = this.findNodeByPath(this.app.currentDocument, containerPathArr)
                const policyRaw = this.getParameterValue(containerNode, 'phantom-materialize')
                const policy = (policyRaw ? String(policyRaw) : 'none').toLowerCase()
                if (policy.endsWith('on-edit')) {
                    position = policy.startsWith('prepend') ? 'prepend' : 'append'
                }
            } catch(_) { /* default to append */ }

            const options = { position, press }
            const realPath = await this._materializePhantomAndComputePath(metaWithTail, options)
            if (!realPath) return null

            // The preview is now backed by a real entry, so stop advertising it as a phantom.
            try {
                container.removeAttribute('data-link-phantom')
                if (containerPathArr.length > 0) {
                    this.rerenderSubtree(this.app.currentDocument, containerPathArr)
                }
            } catch(_) { /* best-effort */ }

            return {
                path: Array.isArray(realPath) ? realPath : String(realPath).split('/'),
                ran: !!options.answered,
                answer: options.answered || null,
            }
        } catch (err) {
            try { console.warn('[Overseer] making the preview real for a press went wrong', err) } catch(_) {}
            return null
        }
    }

    /**
     * Where a queued event's target can be found again after the document has moved under it.
     *
     * List entries are named by position - Task__1, Task__2 - so removing one renames every
     * entry after it. A press that was waiting its turn while that happened is holding a name
     * that now means a different entry. Keyed lists have something better to go on: the key is
     * a value on the entry, and it does not move.
     *
     * Returns null when there is nothing stable to hold on to, which is the honest answer for
     * an unkeyed list and means the caller should drop the event rather than guess.
     */
    _anchorForPath(path) {
        const doc = this.app && this.app.currentDocument
        if (!doc || !Array.isArray(path) || path.length < 2) return null
        for (let i = path.length - 1; i > 0; i--) {
            const parent = this.findNodeByPath(doc, path.slice(0, i))
            if (!parent) continue
            if (String(parent.node_type || parent.type || '').toLowerCase() !== 'list') continue
            const keyField = this.getParameterValue(parent, 'key')
            if (!keyField) return null
            const entry = this.findNodeByPath(doc, path.slice(0, i + 1))
            if (!entry) return null
            const field = (entry.children || []).find(c => c && c.name === String(keyField))
            if (!field) return null
            const value = this.getParameterValue(field, 'value')
            if (value === undefined || value === null) return null
            return {
                listPath: path.slice(0, i),
                keyField: String(keyField),
                keyValue: String(value),
                tail: path.slice(i + 1),
            }
        }
        return null
    }

    /** The path that anchor points at now, or null if the entry has gone. */
    _pathFromAnchor(anchor) {
        const doc = this.app && this.app.currentDocument
        const list = doc && this.findNodeByPath(doc, anchor.listPath)
        if (!list || !Array.isArray(list.children)) return null
        const entry = list.children.find((c) => {
            const field = (c.children || []).find(f => f && f.name === anchor.keyField)
            if (!field) return false
            const value = this.getParameterValue(field, 'value')
            return value !== undefined && value !== null && String(value) === anchor.keyValue
        })
        if (!entry) return null
        return [...anchor.listPath, entry.name, ...anchor.tail]
    }

    /**
     * Run one event at a time, against the document as it is when its turn comes.
     *
     * Every event is sent with the document's text, and that text is only replaced when the
     * answer arrives. Two presses made in quick succession were therefore both computed
     * against the document as it stood before either of them - and the second answer, applied
     * over the first, put back what the first had removed. Marking two tasks done in a row
     * left one of them open and the other closed, and which one depended on the timing.
     *
     * Waiting is not enough on its own: by the time a queued press runs, the entries it was
     * addressed against may have been renumbered. So the target is re-found by its key, and
     * an event whose target has genuinely gone is dropped rather than sent to whatever now
     * occupies that name.
     *
     * `withValue`, when given, is a value for the node the event is on, written as part of the
     * same change - a field's new value sent with its `on change`, so the two are one step to
     * take back. Only where there is a file to write to: the caller checks.
     */
    async emitEvent(node, element, eventName, withValue) {
        if (!this.app || !this.app.currentDocument) return
        // What a floating div this press opens is anchored to - see `noteFloatOpener`.
        if (element && (eventName === 'click' || eventName === 'hold' || eventName === 'dblclick')) this._lastPressed = element
        const path = (element && element.dataset && element.dataset.path)
            ? JSON.parse(element.dataset.path)
            : (node.__overseer_path || [node.name || node.node_type || node.type || 'root'])

        // A press that only folds changes nothing in the file, so the page folds and the server
        // is not asked: the round trip took most of a second on a large document, for an answer
        // that only said which div to fold. Not held behind a press in flight either, since a
        // fold is the viewer's own and touches nothing that press writes.
        const folds = withValue === undefined && !path.includes('<phantom>')
            ? this.localFoldsOf(node, eventName, path)
            : null
        if (folds) {
            for (const { div, path: at, how, narrow, value } of folds) {
                if (narrow) {
                    this.narrowTo(narrow, value)
                    continue
                }
                const now = this.isFolded(div, at)
                const wanted = how === 'fold' ? true : how === 'unfold' ? false : !now
                if (wanted !== now) this.setFolded(div, at, wanted)
            }
            return
        }

        const busy = this._eventInFlight
        if (!busy) {
            return this._runEventExclusively(node, element, eventName, path, null, null, withValue)
        }
        // Held behind something already in flight, so the document is about to change under
        // this path. Remember what it points at now, while that is still true.
        const anchor = this._anchorForPath(path)
        return this._runEventExclusively(node, element, eventName, path, anchor, busy, withValue)
    }

    async _runEventExclusively(node, element, eventName, path, anchor, busy, withValue) {
        let release
        this._eventInFlight = new Promise((resolve) => { release = resolve })
        try {
            if (busy) {
                try { await busy } catch (_) { /* its failure is not this event's business */ }
                if (anchor) {
                    const fresh = this._pathFromAnchor(anchor)
                    if (!fresh) {
                        console.warn('[Overseer] dropping an event whose target is gone', anchor)
                        return
                    }
                    path = fresh
                }
            }
            return await this._emitEventNow(node, element, eventName, path, withValue)
        } finally {
            this._eventInFlight = null
            release()
        }
    }

    async _emitEventNow(node, element, eventName, pathOverride, withValue) {
        if (!this.app || !this.app.currentDocument) return
        let path = Array.isArray(pathOverride) ? pathOverride
            : (element && element.dataset && element.dataset.path)
            ? JSON.parse(element.dataset.path)
            : (node.__overseer_path || [node.name || node.node_type || node.type || 'root'])

        // Materialize before reading the document below, so the event runs against a tree
        // that actually contains the target.
        let nextText = null
        if (Array.isArray(path) && path.includes('<phantom>')) {
            // With the press, when there is a handler for it and a file to write to, so the
            // entry and what the press does are one change and one step to take back.
            const declared = Array.isArray(node?.children)
                && node.children.some(c => c && (c.node_type || c.type) === 'on' && c.name === eventName)
            const press = (declared && this.app.currentFile)
                ? { event: eventName, typed: this.typedText() }
                : null
            const made = await this._materializePhantomForEvent(element, press)
            if (made && made.path) path = made.path
            if (made && made.ran) {
                this.emptyTextboxes(Array.isArray(made.answer?.emptied) ? made.answer.emptied : [])
                this.openFieldForEditing(made.answer?.start_editing)
                this.applyFolds(made.answer?.folds)
                this.applyNarrowings(made.answer?.narrowings)
                this.runCalls(made.answer?.calls)
                return
            }
        }
    try { if (DEBUG_MODE) console.debug('[Overseer] emitEvent', eventName, 'path=', path) } catch(_) {}

        // Don't make the trip when nothing will run.
        //
        // The backend answers an event by looking for a child `on <event>` block on the owner
        // node; finding none, it returns the document untouched. Asking anyway means uploading
        // the entire document - measured at ~5.5 s for 10.5 MB, since the IPC moves a couple
        // of MB per second - to be told that nothing happened. Every field edit emits a
        // 'change' event, so a document that handles none pays this on every edit.
        //
        // The check mirrors the backend's own rule, including its one implicit case: a mount
        // acts on 'load'/'unload' without declaring a handler.
        const handlesEvent = (n) => {
            const kids = n && Array.isArray(n.children) ? n.children : []
            return kids.some(c => c && (c.node_type || c.type) === 'on' && c.name === eventName)
        }
        const isImplicitMountEvent = node && (node.node_type || node.type) === 'mount'
            && (eventName === 'load' || eventName === 'unload')
        if (!isImplicitMountEvent && !handlesEvent(node)) {
            if (DEBUG_MODE) console.debug('[Overseer] no handler for', eventName, '- skipping round trip')
            return
        }
        // Whatever an earlier press was told no with is old news once something is pressed.
        this.sayRefused(null, null)
        // Whether this press was sent as an instruction and is therefore already written. Both
        // endings of the press need to know, and they are in different scopes.
        let writtenAsAnInstruction = false
        // The textboxes the press copied from, which the page empties once it has repainted.
        let emptied = []
        // The field the press asked to have opened, once the answer is on screen.
        let toOpen = null
        // What it asked to fold, when the answer is the whole document: by index into that, which
        // is what the page holds once it is drawn.
        let toFold = []
        // And the boxes it asked to narrow their lists, found the same way.
        let toNarrow = []
        // And the operations it asked the host for, run once the answer is on screen.
        let toCall = []
        let updated = null
        try {
            // Send the document's text rather than the document, which is never sent.
            //
            // Uploading it measured ~5.5 s for 10.5 MB, since the IPC moves a couple of MB
            // per second - the same cost that was removed from the edit path. Rust owns the
            // document and rebuilds it from the text, which is two orders of magnitude
            // smaller. Making a preview real, above, is a write the backend made and answered
            // with the text, so the text describes the document here too.
            const knownText = typeof this.app._currentText === 'string'
                ? this.app._currentText
                : null
            // Say which button was pressed, rather than sending the document it sits in.
            //
            // The backend runs the handler against what the file says at that moment and writes
            // the result, so a meal the bot logged while this page was open is still there
            // afterwards. It is also the only way the press can be one step to take back: a
            // press followed by a save of the whole document was two writes saying one thing.
            //
            // With whatever is typed into the textboxes: the backend has no other way to know, and
            // a form copied into a new entry is exactly a press that has to.
            const asAnInstruction = this.app.currentFile
                ? {
                    path: this.app.currentFile,
                    ...this.app.showing?.(),
                    node_path: path,
                    nodePath: path,
                    event_name: eventName,
                    eventName,
                    typed: this.typedText(),
                    // By the path as it is now, which a queued event has just found again.
                    ...(withValue !== undefined ? { writing: [{ node_path: path, value: withValue }] } : {})
                }
                : null
            if (asAnInstruction || knownText !== null) {
                // Ask for what changed. An event that moves one field - a day-navigation
                // button, say - costs a couple of nodes instead of the whole document, both
                // to send and to repaint.
                let update = null
                if (asAnInstruction) {
                    // Said out loud for the same reason the edit path says it: a save left over
                    // from an earlier change must not go out on top of this write.
                    this.app._writingByInstruction = (this.app._writingByInstruction || 0) + 1
                    try {
                        update = await this.ask('run_overseer_event', asAnInstruction).catch((e) => {
                            // Said no to by the document: nothing was written, and taking the
                            // long way would only ask it again.
                            if (refusalIn(e) !== null) throw e
                            if (DEBUG_MODE) console.warn('[Overseer] the press was refused', e)
                            return null
                        })
                    } finally {
                        this.app._writingByInstruction -= 1
                    }
                } else {
                    update = await this.ask('execute_overseer_event_update', {
                        content: knownText,
                        node_path: path,
                        nodePath: path,
                        event_name: eventName,
                        eventName
                    }).catch(() => null)
                }
                if (asAnInstruction && update) {
                    // Written as part of running it, so nothing is waiting to be saved - and
                    // the answer says what the file now holds, which the page has to take on
                    // or its next save is refused for being built on a document it moved.
                    writtenAsAnInstruction = true
                    this.app.alreadyWritten && this.app.alreadyWritten(update)
                    // Forgotten now, so whatever is drawn next draws them empty.
                    emptied = Array.isArray(update.emptied) ? update.emptied : []
                    for (const p of emptied) this._typed.delete(JSON.stringify(p))
                    toOpen = update.start_editing || null
                }
                if (update && Array.isArray(update.changes)) {
                    toFold = Array.isArray(update.folds) ? update.folds : []
                    toNarrow = Array.isArray(update.narrowings) ? update.narrowings : []
                    toCall = Array.isArray(update.calls) ? update.calls : []
                    this.app.tookTheText(update)
                    const touched = this.app.applyDocumentChanges(this.app.currentDocument, update.changes)
                    try {
                        this.repaintNodes(touched, this.app.currentDocument)
                    } catch (e) {
                        console.error('Render error (event repaint):', e)
                        try { this.renderDocument(this.app.currentDocument) } catch(_) {}
                    }
                    // A press is one act, so it is written at once rather than waiting out the
                    // typing debounce: waiting risks it being swept into the same step as
                    // whatever is typed next, which is what made undo look as though it took
                    // back two changes at a time. When it went as an instruction it is written
                    // already, and asking again would send the whole document to say so.
                    if (!asAnInstruction) {
                        this.app.markDocumentModified && this.app.markDocumentModified(true)
                    }
                    // Nothing about them changed in the document, so the repaint above left them.
                    this.emptyTextboxes(emptied)
                    this.openFieldForEditing(toOpen)
                    this.applyFolds(toFold)
                    this.applyNarrowings(toNarrow)
                    this.runCalls(toCall)
                    return
                }
                if (update && Array.isArray(update.nodes)) {
                    updated = update.nodes
                    nextText = typeof update.text === 'string' ? update.text : null
                    toFold = Array.isArray(update.folds) ? update.folds : []
                    toNarrow = Array.isArray(update.narrowings) ? update.narrowings : []
                    toCall = Array.isArray(update.calls) ? update.calls : []
                }
            }
            // The long way, from the text: fetched now if the last answer only named it, since a
            // press that goes as an instruction never needs it and fetching it first would cost
            // every press what only a refused one needs.
            // Not with a value to write: the text was made before the value was, and the handler
            // would read what it replaced. Only the instruction carries it.
            const theLongWay = (updated === undefined || updated === null) && withValue === undefined
                ? (knownText ?? await this.app.textToWorkFrom())
                : null
            if (theLongWay !== null && (updated === undefined || updated === null)) {
                const answer = await this.ask('execute_overseer_event_with_text', {
                    content: theLongWay,
                    node_path: path,
                    nodePath: path,
                    event_name: eventName,
                    eventName
                }).catch((e) => {
                    if (refusalIn(e) !== null) throw e
                    if (DEBUG_MODE) console.warn('[Overseer] text-driven event failed', e)
                    return null
                })
                if (answer && Array.isArray(answer.nodes)) {
                    updated = answer.nodes
                    nextText = typeof answer.text === 'string' ? answer.text : null
                    toCall = Array.isArray(answer.calls) ? answer.calls : []
                }
            }
            // The document itself is never sent to have the press worked out on it: it no longer
            // carries what writing it back needs, and the file would lose its comments and layout.
            if (updated === undefined || updated === null) {
                throw new Error('the press could not be worked out')
            }
        } catch(err) {
            // A press the document refused is its answer, not a failure: the person is told why,
            // beside what they pressed, and the boxes keep what was typed to be put right.
            const said = refusalIn(err)
            if (said !== null) {
                this.sayRefused(element, said)
                return
            }
            try { console.warn('[Overseer] the press failed', err, { eventName, path }) } catch(_) {}
            throw err
        }
        // Only replace the document when the backend actually returned a document structure.
        const looksLikeDocArray = Array.isArray(updated) && updated.every(n => n && typeof n === 'object')
        const looksLikeDocObject = updated && typeof updated === 'object' && Array.isArray(updated.children)
        if (looksLikeDocArray || looksLikeDocObject) {
            const newDoc = looksLikeDocArray ? updated : updated.children
            // An event can restructure the document. When the backend returned the new text
            // with it, that text describes the result and the next interaction can use it;
            // otherwise the app has no accurate text and must rebuild it once.
            try { this.app._currentText = nextText; this.app._textVersion = null } catch(_) {}
            const oldDoc = this.app.currentDocument
            // Tag any backend-driven changes under mutable=guarded so they remain UI-only until save
            try { this._tagGuardedChangesAfterBackendUpdate(oldDoc, newDoc) } catch(_) {}
            // Adopt using app’s preservation logic (formulas, flags), then render
            try { if (typeof this.app._applyResolvedDocumentWithFormulaPreservation === 'function') { this.app._applyResolvedDocumentWithFormulaPreservation(newDoc) } else { this.app.currentDocument = newDoc } } catch(_) { this.app.currentDocument = newDoc }
            this.app.renderer.renderDocument(this.app.currentDocument)
            // A press is one act, so it is written at once rather than waiting out the
            // typing debounce: waiting risks it being swept into the same step as
            // whatever is typed next, which is what made undo look as though it took
            // back two changes at a time.
            //
            // The other ending of a press that went as an instruction: the backend answered
            // with the whole document rather than with described changes. It is written either
            // way, and asking for a save here sent the document back up to repeat a write that
            // had already happened - which was then refused for contradicting a baseline this
            // very press had moved. That is the second half of the message about the document
            // having changed since the page opened it.
            if (!writtenAsAnInstruction) {
                this.app.markDocumentModified && this.app.markDocumentModified(true)
            }
            this.openFieldForEditing(toOpen)
            // Dropped here before, so Talk did nothing whenever its answer came whole.
            this.applyFolds(toFold)
            this.applyNarrowings(toNarrow)
            this.runCalls(toCall)
        } else {
            // Backend returned a status/boolean or unexpected shape; keep current document
            if (DEBUG_MODE) console.warn('[Overseer] emitEvent returned non-document value; preserving current document:', updated)
            // As a safety net, re-render the existing document if needed
            try { this.app.renderer.renderDocument(this.app.currentDocument) } catch (_) {}
        }
    // Reschedule timers based on the new document state
    }

    // Helper function to update a node's value in the document structure by path
    updateNodeValueByPath(document, fieldPath, newValue) {
        try {
            const pathParts = fieldPath.split('/')
            let currentNodes = document
            let targetNode = null
            
            const exactName = (n) => (n ?? '').toString()
            const normalizeName = (n) => exactName(n)
                .replace(/__\d+$/, '')   // drop instance suffix like __6
                .replace(/#\d+$/, '')    // drop ordinal path suffix like #1
            const segInfo = (part) => {
                const idx = part.indexOf('#')
                return idx >= 0 ? { base: part.slice(0, idx), ord: parseInt(part.slice(idx+1), 10) || 0 } : { base: part, ord: 0 }
            }
            const isTransparent = (node) => {
                try {
                    const nn = exactName(node.name)
                    const nt = exactName(node.node_type || node.type)
                    return node.is_hierarchy_transparent === true || !nn || nn.toLowerCase() === nt.toLowerCase()
                } catch (_) { return false }
            }
            const findMatches = (nodes, wantBase, wantOrd) => {
                const baseNorm = normalizeName(wantBase)
                const hasInstanceSuffix = /__\d+$/.test(String(wantBase))
                // 1) Exact name match first
                const exactMatches = nodes.filter(n => exactName(n.name) === wantBase)
                if (wantOrd === 0 && exactMatches.length > 0) return exactMatches[0]
                if (exactMatches.length > wantOrd) return exactMatches[wantOrd]
                // If an explicit instance suffix was provided but no exact match, do not degrade to
                // normalized or type-based matching. This avoids accidentally targeting another item.
                if (hasInstanceSuffix) return null
                // 2) Name normalized match (handles '#k' and '__N')
                const normMatches = nodes.filter(n => normalizeName(n.name) === baseNorm)
                if (normMatches.length > 0) return normMatches[wantOrd] || normMatches[0] || null
                // 3) Fallback: match by node_type when names differ (e.g., '-' vs 'WeightRecord')
                const typeMatches = nodes.filter(n => normalizeName(n.node_type || n.type) === baseNorm)
                if (typeMatches.length > 0) return typeMatches[wantOrd] || typeMatches[0] || null
                // 4) Fallback: match by _original_type parameter (templated list items)
                const origMatches = nodes.filter(n => {
                    try {
                        const ot = n.parameters && (n.parameters._original_type || n.parameters._template_type)
                        return ot && normalizeName(ot) === baseNorm
                    } catch(_) { return false }
                })
                if (origMatches.length > 0) return origMatches[wantOrd] || origMatches[0] || null
                return null
            }
            
            // Navigate to the target node
            for (let i = 0; i < pathParts.length; i++) {
                const part = pathParts[i]
                const { base, ord } = segInfo(part)

                // 1) Try direct match among current level
                let nextNode = findMatches(currentNodes, base, ord)

                // 2) If not found, try searching through any transparent wrappers without consuming extra path segments
                if (!nextNode) {
                    // BFS across transparent wrapper layers (depth-limited)
                    let frontier = currentNodes.slice()
                    let depth = 0
                    const maxDepth = 4
                    while (!nextNode && depth < maxDepth) {
                        const childrenOfTransparents = []
                        for (const n of frontier) {
                            if (isTransparent(n) && Array.isArray(n.children)) {
                                // Check among these children for a match first (at this depth)
                                const candidate = findMatches(n.children, base, ord)
                                if (candidate) { nextNode = candidate; break }
                                // Otherwise, continue to expand
                                childrenOfTransparents.push(...n.children)
                            }
                        }
                        frontier = childrenOfTransparents
                        depth++
                    }
                }

                if (!nextNode) {
                    if (DEBUG_MODE) console.warn('❌ Could not find node at path:', fieldPath, 'missing:', part)
                    return false
                }

                targetNode = nextNode

                // If not the last part, move to children for next iteration
                if (i < pathParts.length - 1) {
                    currentNodes = Array.isArray(targetNode.children) ? targetNode.children : []
                }
            }
            
            if (targetNode) {
                if (DEBUG_MODE) console.log('✅ Found target node:', targetNode.name, 'updating value to:', newValue)
                this.updateNodeValue(targetNode, newValue)
                return true
            } else {
                if (DEBUG_MODE) console.warn('❌ Target node not found at path:', fieldPath)
                return false
            }
        } catch (e) {
                console.warn('❌ Error updating node by path:', e)
            return false
        }
    }

    // Helper function to update a node's value in the document structure
    updateNodeValue(node, newValue) {
        // Update the node's parameters.value with the appropriate OverseerValue type
        if (!node.parameters) {
            node.parameters = {}
        }
        // Handle boolean values (from checkboxes)
        if (typeof newValue === 'boolean') {
            node.parameters.value = { Boolean: newValue }
            return
        }
        // Normalize input
        const text = (newValue ?? '').toString()

        // Emptied, a field of text holds empty text, as its template's default does; anything else
        // holds nothing. Null for a tags field was written to the file as `- flags = null`, which
        // whatever read it next took for a flag named null.
        if (text.trim() === '') {
            const kind = (node.node_type || node.type || '').toLowerCase()
            node.parameters.value = ['string', 'text', 'textbox', 'tags', 'enum'].includes(kind) ? { String: '' } : { Null: null }
            return
        }

        // If user entered a formula like $(...), store as Formula preserving the inner expression
        const formulaMatch = text.match(/^\s*\$\(([\s\S]*)\)\s*$/)
        if (formulaMatch) {
            const inner = formulaMatch[1]
            node.parameters.value = { Formula: inner }
            return
        }

        // Prefer node type when coercing values
        const nodeType = (node.node_type || node.type || '').toLowerCase()
    if (nodeType === 'int') {
            const intVal = parseInt(text, 10)
            if (!isNaN(intVal)) { node.parameters.value = { Integer: intVal }; return }
        }
        if (nodeType === 'float') {
            const floatVal = parseFloat(text)
            if (!isNaN(floatVal)) { node.parameters.value = { Float: floatVal }; return }
        }
        if (nodeType === 'bool' || nodeType === 'boolean') {
            if (text === 'true' || text === 'false') { node.parameters.value = { Boolean: text === 'true' }; return }
        }

        // Try to preserve the original type if possible
        const currentValue = node.parameters.value
        if (currentValue && typeof currentValue === 'object') {
            if (currentValue.Null !== undefined) { node.parameters.value = { String: text }; return }
            if (currentValue.Integer !== undefined) {
                const numValue = parseInt(text, 10)
                if (!isNaN(numValue)) { node.parameters.value = { Integer: numValue }; return }
            }
            if (currentValue.Float !== undefined) {
                const floatValue = parseFloat(text)
                if (!isNaN(floatValue)) { node.parameters.value = { Float: floatValue }; return }
            }
            if (currentValue.Boolean !== undefined) {
                if (text === 'true' || text === 'false') { node.parameters.value = { Boolean: text === 'true' }; return }
            }
        }

        // Default to String type
        node.parameters.value = { String: text }
    }

    renderMarkdown(text, node = null) {
        const html = this.drawingHere(() => this._renderMarkdownAlone(text))
        return typeof text === 'string' && MAY_HOLD_A_CHIP.test(text) ? this.drawChipsInHtml(html, node) : html
    }

    /// One of Overseer's marks - a chip, an icon, a coloured or moving span, an image or a sound -
    /// drawn from its source alone as the markdown of `node` draws it, for the text editor's
    /// formatted view to show in its place. Null when what is drawn holds nothing but text: a
    /// mark that does not parse stays the text it is.
    drawnMark(source, node) {
        const holder = document.createElement('div')
        holder.innerHTML = this.renderMarkdown(source, node)
        const drawn = holder.children.length === 1 && holder.firstElementChild.tagName === 'P' ? holder.firstElementChild : null
        if (!drawn || !drawn.querySelector('*')) return null
        const mark = document.createElement('span')
        mark.className = 'markdown-enabled'
        mark.append(...drawn.childNodes)
        return mark
    }

    /// The `<#key>`s of drawn markdown, as chips - outside code, where `<#key>` is how the
    /// marker itself is written about. See `inlineChip`.
    drawChipsInHtml(html, node) {
        return html.split(/(<code[\s\S]*?<\/code>)/).map((part, i) => i % 2 === 1 ? part
            : part.replace(CHIP_IN_HTML, (_, mark, key) => this.inlineChip(key, node, mark).outerHTML)).join('')
    }

    _renderMarkdownAlone(text) {
        soundsDrawn = 0
        tasksDrawn = 0
        try {
            const withIcons = typeof text === 'string' && text.indexOf('<icon=') !== -1 ? markIcons(text) : text
            return drawColourMarks(drawIconMarks(markdown.parse(markColourTags(withIcons))));
        } catch (error) {
            console.warn('Markdown parsing error:', error);
            // Fallback to basic markdown rendering, of the text escaped first for the same reason.
            return drawIconMarks(escapeHtml(markIcons(String(text ?? '')))
                .replace(/\*\*(.*?)\*\*/g, '<strong>$1</strong>')
                .replace(/\*(.*?)\*/g, '<em>$1</em>')
                .replace(/\n/g, '<br>'));
        }
    }

    /**
     * Attempt to update only specific fields in the DOM without full re-render
     * Returns true if successful, false if full re-render is needed
     */
    updateSelectiveFields(oldDocument, newDocument, changedFieldPaths, fieldChanges = []) {
        return profiled('  updateSelectiveFields', () => this._updateSelectiveFields(oldDocument, newDocument, changedFieldPaths, fieldChanges))
    }
    _updateSelectiveFields(oldDocument, newDocument, changedFieldPaths, fieldChanges = []) {
        try {
            if (DEBUG_MODE) console.log('🎯 Selective DOM update for paths:', changedFieldPaths)
            if (fieldChanges.length > 0) {
                if (DEBUG_MODE) console.log('💡 Using field change info for selective updates')
            }
            
            // Create a map of field changes for quick lookup
            const changeMap = new Map()
            for (const change of fieldChanges) {
                changeMap.set(change.path, change)
            }
            
            let updateCount = 0
            
            for (const fieldPath of changedFieldPaths) {
                if (DEBUG_MODE) console.log('🔍 Looking for DOM elements with path:', fieldPath)
                
                const changeInfo = changeMap.get(fieldPath)
                if (changeInfo) {
                    if (DEBUG_MODE) console.log('📝 Field change detected:', changeInfo)
                    
                    // Find all candidate elements with the same data-path and pick the deepest one
                    const all = Array.from(this.scopedAll('[data-path]'))
                    const candidates = []
                    for (const el of all) {
                        try {
                            const p = JSON.parse(el.dataset.path || '[]').join('/')
                            if (p === fieldPath) {
                                // compute DOM depth
                                let depth = 0, cur = el
                                while (cur && cur !== document.body) { depth++; cur = cur.parentElement }
                                candidates.push({ el, depth })
                            }
                        } catch (_) {}
                    }
                    if (candidates.length > 0) {
                        candidates.sort((a,b) => b.depth - a.depth)
                        const targetEl = candidates[0].el
                        const elementPath = JSON.parse(targetEl.dataset.path || '[]')
                        const newNode = this.findNodeByPath(newDocument, elementPath)
                        // The same field drawn again in a view of its calendar - see
                        // `calendarViewOf` - is updated too.
                        if (newNode) {
                            for (const { el: copy } of candidates.slice(1)) {
                                if (copy.contains(targetEl) || targetEl.contains(copy) || !copy.closest('[data-calendar-view]')) continue
                                if (candidates.some(({ el }) => el !== copy && copy.contains(el))) continue
                                this.updateSingleElement(copy, newNode, elementPath)
                            }
                        }
                        if (newNode) {
                            if (DEBUG_MODE) console.log('📝 Updating deepest element for changed field:', newNode.name)
                            if (this.updateSingleElement(targetEl, newNode, elementPath)) {
                                updateCount++
                                // Safety net: if this field lives under a list, consider re-rendering that list subtree.
                                // However, skip when the newDocument's list items appear as generic '-' nodes, which
                                // indicates a partially resolved structure from selective backend processing.
                                try {
                                    const listAncestorPath = this.findNearestAncestorOfTypePath(newDocument, elementPath, 'list')
                                    if (listAncestorPath) {
                                        const listNode = this.findNodeByPath(newDocument, listAncestorPath)
                                        const children = Array.isArray(listNode?.children) ? listNode.children : []
                                        const hasGenericDash = children.some(ch => (ch?.node_type||'').toLowerCase() === '-')
                                        const hasTemplatedInstances = children.some(ch => ch?.parameters && (ch.parameters._original_type || ch.parameters._from_template))
                                        // Only re-render when we have templated instances; avoid clobbering UI with generic '-' placeholders
                                        if (hasTemplatedInstances && !hasGenericDash) {
                                            if (DEBUG_MODE) console.log('🔁 Re-rendering ancestor list subtree at path:', listAncestorPath.join('/'))
                                            this.rerenderSubtree(newDocument, listAncestorPath)
                                        } else {
                                            if (DEBUG_MODE) console.log('⏭️ Skipping list subtree re-render due to generic/partial children')
                                        }
                                    }
                                } catch (e) { if (DEBUG_MODE) console.warn('List subtree re-render skipped:', e) }
                            }
                        } else {
                            if (DEBUG_MODE) console.log('❌ Node not found for path:', elementPath, '— applying DOM-only fallback using changeInfo')
                            // DOM-only fallback: update visible text using changeInfo when backend provided partial structure
                            try {
                                const holder = targetEl.querySelector('.field-value, .text-content, .overseer-list-value') || targetEl
                                const nv = (changeInfo.newValue == null) ? '' : String(changeInfo.newValue)
                                if (holder) {
                                    // If markdown-enabled, avoid innerHTML changes here; treat as plain text
                                    if (holder.classList && holder.classList.contains('text-content') && holder.classList.contains('markdown-enabled')) {
                                        this.setTextWithIcons(holder, nv)
                                    } else {
                                        this.setTextWithIcons(holder, nv)
                                    }
                                    updateCount++
                                }
                            } catch (_) { /* ignore */ }
                        }
                    }
                } else {
                    // Fallback to old comparison-based approach if no change info
                    if (DEBUG_MODE) console.log('⚠️ No change info available, using comparison approach for:', fieldPath)
                    this.updateFieldByComparison(oldDocument, newDocument, fieldPath)
                    updateCount++ // Assume it worked for now
                }
            }
            
            // Additionally, refresh all link-proxy containers because their computed targets
            // may depend on interpolated fields (e.g., $(../selected_date)). This ensures
            // dynamic link bindings update without requiring a full document render.
            try {
                const linkEls = Array.from(this.scopedAll('[data-link-proxy]'))
                if (linkEls.length > 0 && changedFieldPaths && changedFieldPaths.length > 0) {
                    if (DEBUG_MODE) console.log(`🔗 Considering refresh for ${linkEls.length} link proxy container(s) due to changes:`, changedFieldPaths)
                    for (const el of linkEls) {
                        try {
                            const p = JSON.parse(el.dataset.path || '[]')
                            if (!Array.isArray(p) || p.length === 0) continue
                            const linkPath = p.join('/')
                            let targetPathArr = null
                            try { targetPathArr = JSON.parse(el.getAttribute('data-link-target-path') || 'null') } catch(_) { targetPathArr = null }
                            const targetPathStr = Array.isArray(targetPathArr) ? targetPathArr.join('/') : null
                            // If selected_date (or any interpolated field) changed and affects this link (heuristic: link has $( ) pattern in its raw param), force refresh.
                            let forceDueToInterpolation = false
                            try {
                                const node = this.findNodeByPath(newDocument, p)
                                const rawLink = node && node.parameters && (node.parameters.link?.String || node.parameters.link)
                                if (rawLink && /\$\([^)]*\)/.test(String(rawLink))) {
                                    // If any changed field path shares the same ancestor (parent of proxy) assume interpolation may differ
                                    const parentPath = p.slice(0, -1).join('/')
                                    forceDueToInterpolation = changedFieldPaths.some(cf => cf.startsWith(parentPath + '/'))
                                }
                            } catch(_) {}
                            // Skip only if the change occurred inside the proxy's own subtree (avoid overwriting live edit) AND not forced
                            const changedInsideProxy = changedFieldPaths.some(cf => cf.startsWith(linkPath + '/'))
                            if (changedInsideProxy && !forceDueToInterpolation) {
                                if (DEBUG_MODE) console.log('⏭️ Skipping link proxy refresh (internal change) for', linkPath)
                                continue
                            }
                            if (forceDueToInterpolation || !changedInsideProxy) {
                                if (DEBUG_MODE) console.log('🔁 Refreshing link proxy', linkPath, 'forceDueToInterpolation=', forceDueToInterpolation)
                                this.rerenderSubtree(newDocument, p)
                            }
                        } catch (_) { /* ignore individual failures */ }
                    }
                }
            } catch (_) { /* best-effort only */ }

            // A value that decides which column of a board its entry stands in moves the entry.
            try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
            try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
            try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
            try { this.restyleCalendarViews(newDocument) } catch (_) { /* never break a repaint over a view */ }
            if (DEBUG_MODE) console.log(`✅ Selective update completed: ${updateCount} elements updated`)
            return updateCount > 0
            
        } catch (error) {
            console.error('Error in selective DOM update:', error)
            return false
        }
    }

    // Find the nearest ancestor path (including self if matches) whose node_type equals typeName
    findNearestAncestorOfTypePath(documentArray, pathArray, typeName) {
        try {
            // Walk up from deepest to root
            for (let i = pathArray.length; i >= 1; i--) {
                const ancestorPath = pathArray.slice(0, i)
                const node = this.findNodeByPath(documentArray, ancestorPath)
                if (!node) continue
                const ty = (node.node_type || node.type || '').toLowerCase()
                if (ty === String(typeName).toLowerCase()) return ancestorPath
            }
        } catch (_) {}
        return null
    }

    // Replace a rendered subtree at a given path with a freshly rendered one from the provided document
    rerenderSubtree(documentArray, pathArray) {
        const done = this._rerenderSubtree(documentArray, pathArray)
        if (done) {
            try { this.reopenDraftIfDrawn() } catch (_) { /* the edit stays kept */ }
        }
        return done
    }
    _rerenderSubtree(documentArray, pathArray) {
        try {
            // Determine the node at this path to infer expected container class
            let node = this.findNodeByPath(documentArray, pathArray)
            if (!node) return false
            // The children of an entry of a tree are rows of the tree, drawn with the whole of it.
            if (this.isTreeBranch(node, pathArray)) {
                const top = this.treeRootAbove(pathArray, node.name)
                node = this.findNodeByPath(documentArray, top)
                pathArray = top
                if (!node) return false
            }
            const nodeType = (node.node_type || node.type || '').toLowerCase()
            const expectedClass = (() => {
                switch (nodeType) {
                    case 'list': return 'overseer-list'
                    case 'grid':
                    case 'array':
                    case 'calendar': return 'overseer-grid'
                    case '-': return 'overseer-list-item'
                    case 'div': return 'overseer-div'
                    default: return null // fall back to any element with matching data-path
                }
            })()

            // The element with exactly this path - preferring one that looks like the expected
            // container, which avoids transparent descendants, and the shallowest of those.
            const el = this.drawnElementAt(pathArray, expectedClass)
            if (!el || !el.parentElement) return false
            const parent = el.parentElement
            if (this.isTab(node) && el.classList.contains('tab-page')) {
                const bg = this.colourHandedAt(parent)
                const done = this.repaintTab(node, el, pathArray, { backgroundColor: bg })
                try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
                try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
                return done
            }
            const idx = Array.prototype.indexOf.call(parent.children, el)

            // Create a temporary wrapper and render into it so dataset.path is correct
            const wrapper = document.createElement('div')
            // Inherit background from current parent to keep look stable during render
            const bg = parent ? this.colourHandedAt(parent) : null
            const inherited = { backgroundColor: bg }
            this.renderNode(node, wrapper, inherited, pathArray)
            const fresh = wrapper.firstElementChild
            if (fresh) {
                parent.replaceChild(fresh, parent.children[idx])
                try { this.repaintCalendarViews(documentArray, pathArray, fresh) } catch (_) { /* never break a repaint over a view */ }
                // What was just put on the page is new elements, which know nothing about any
                // filter over them, or about the table they landed in. Without this a filtered
                // list quietly refills the moment anything else nearby changes - the same shape
                // as the tab that lost its content on a repaint - and a repainted cell drops out
                // of its column.
                try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
                try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
                return true
            }
            // It draws as nothing now - hidden since, say - so what was drawn for it goes. This
            // used to fall back to drawing the whole document, which draws it as nothing too.
            el.remove()
            return true
        } catch (e) {
            if (DEBUG_MODE) console.warn('Failed to re-render subtree:', e)
        }
        return false
    }
    
    /**
     * Update DOM for cascade fields that were changed by backend processing
     */
    updateDocumentForCascadeFields(oldDocument, newDocument, userChangedFields, cascadeFields) {
        return profiled('  updateDocumentForCascadeFields', () => this._updateDocumentForCascadeFields(oldDocument, newDocument, userChangedFields, cascadeFields))
    }
    _updateDocumentForCascadeFields(oldDocument, newDocument, userChangedFields, cascadeFields) {
        if (DEBUG_MODE) console.log('🔄 Updating DOM for cascade fields after backend processing')
        const fieldsToUpdate = cascadeFields
    if (DEBUG_MODE) console.log('🎯 Cascade fields to update:', fieldsToUpdate)
        // Update DOM for each cascade field
        for (let fieldPath of fieldsToUpdate) {
            // If the change points to a nested property like '/value', repaint the node element itself
            if (fieldPath.endsWith('/value')) {
                fieldPath = fieldPath.slice(0, -('/value'.length))
            }
            try {
                this.updateSingleFieldInDOM(oldDocument, newDocument, fieldPath)
            } catch (e) {
                if (DEBUG_MODE) console.warn(`Failed to update cascade field ${fieldPath}:`, e)
            }
        }
    }

    /**
     * Update a single field in the DOM based on document comparison
     */
    updateSingleFieldInDOM(oldDocument, newDocument, fieldPath) {
    if (DEBUG_MODE) console.log(`🔄 Updating single field in DOM: ${fieldPath}`)
        
        // Find the DOM element for this field using the same logic as selective updates
        const elements = this.scopedAll(`[data-path]`)
        
        for (const element of elements) {
            try {
                const elementPathArr = JSON.parse(element.dataset.path || '[]')
                const elementPath = elementPathArr.join('/')
                // Match exact path or parent-of-field (e.g., element 'g' for field 'g/value')
                if (elementPath === fieldPath || fieldPath.startsWith(elementPath + '/')) {
                    const newNode = this.findNodeByPath(newDocument, elementPathArr)
                    if (newNode) {
                        if (DEBUG_MODE) console.log(`📝 Updating cascade field via node re-render: ${fieldPath} -> element ${elementPath}`)
                        this.updateSingleElement(element, newNode, elementPathArr)
                    }
                }
            } catch (e) {
                if (DEBUG_MODE) console.warn(`Failed to update element for ${fieldPath}:`, e)
            }
        }
    }

    /**
     * Fallback method for updating fields by comparing old vs new documents
     */
    updateFieldByComparison(oldDocument, newDocument, fieldPath) {
        // Find all elements that might match this field path
        const elements = this.scopedAll(`[data-path]`)
        
        for (const element of elements) {
            try {
                const elementPath = JSON.parse(element.dataset.path || '[]')
                const elementPathStr = elementPath.join('/')
                
                // Check if this element's path matches or is a parent of the changed field
                if (elementPathStr === fieldPath || fieldPath.startsWith(elementPathStr + '/')) {
                    if (DEBUG_MODE) console.log('🎯 Found matching element for path:', elementPathStr)
                    
                    // Find the corresponding node in the new document
                    const newNode = this.findNodeByPath(newDocument, elementPath)
                    const oldNode = this.findNodeByPath(oldDocument, elementPath)
                    
                    if (newNode && oldNode) {
                        // Check if the node actually changed
                        if (DEBUG_MODE) console.log('🔍 Comparing nodes:', {
                            oldValue: this.getNodeValue(oldNode),
                            newValue: this.getNodeValue(newNode),
                            oldComputed: oldNode.parameters?._computed_value,
                            newComputed: newNode.parameters?._computed_value
                        })
                        
                        if (this.nodeHasChanged(oldNode, newNode)) {
                            if (DEBUG_MODE) console.log('📝 Updating element for changed node:', newNode.name)
                            this.updateSingleElement(element, newNode, elementPath)
                        } else {
                            if (DEBUG_MODE) console.log('⏭️ Node unchanged, skipping:', newNode.name)
                        }
                    } else {
                        if (DEBUG_MODE) console.log('❌ Node not found:', { newNode: !!newNode, oldNode: !!oldNode, path: elementPath })
                    }
                }
            } catch (e) {
                if (DEBUG_MODE) console.warn('Error processing element for selective update:', e)
            }
        }
    }

    /**
     * Find a node in the document by its path array
     */
    findNodeByPath(document, pathArray) {
        const matchAt = (nodes, baseName, index) => {
            const matches = nodes.filter(child => child.name === baseName)
            return index < matches.length ? matches[index] : null
        }

        // Unnamed wrapper divs are hierarchy-transparent: they contribute no segment to a
        // rendered path, so resolution has to look through them too. Without this, fields
        // grouped inside such a wrapper (a common layout idiom) resolve to null, which in
        // turn makes the mutability walk fall back to the default and blocks editing.
        const isTransparent = (node) => {
            if (!node) return false
            if (node.is_hierarchy_transparent === true) return true
            const name = String(node.name || '').trim()
            const type = String(node.node_type || node.type || '').trim()
            return !name || name.toLowerCase() === type.toLowerCase()
        }

        // A step names the index-th node of its name across the level, wrappers looked through,
        // as `childPathFor` numbers it and the engine reads it: the second of two cards each in
        // a row of its own is `card#1`.
        const matchInLevel = (nodes, baseName, index) => {
            let seen = 0
            let found = null
            const walk = (level) => {
                for (const node of level) {
                    if (!node) continue
                    if (this.isWrapperNode(node)) {
                        if (Array.isArray(node.children) && walk(node.children)) return true
                    } else if (node.name === baseName) {
                        if (seen === index) { found = node; return true }
                        seen += 1
                    }
                }
                return false
            }
            walk(nodes)
            return found
        }

        const matchThroughTransparent = (nodes, baseName, index) => {
            const inLevel = matchInLevel(nodes, baseName, index)
            if (inLevel) return inLevel
            const direct = matchAt(nodes, baseName, index)
            if (direct) return direct
            // Breadth-first across transparent wrappers only, bounded like the other resolvers.
            let frontier = nodes.slice()
            for (let depth = 0; depth < 4 && frontier.length; depth++) {
                const next = []
                for (const n of frontier) {
                    if (!isTransparent(n) || !Array.isArray(n.children)) continue
                    const candidate = matchAt(n.children, baseName, index)
                    if (candidate) return candidate
                    next.push(...n.children)
                }
                frontier = next
            }
            return null
        }

        let current = { children: document }

        for (const pathSegment of pathArray) {
            if (!current.children) return null

            // Handle array-style names with ordinals (e.g., "item#1")
            const [baseName, ordinal] = pathSegment.includes('#') ?
                pathSegment.split('#') : [pathSegment, '0']

            const next = matchThroughTransparent(current.children, baseName, parseInt(ordinal, 10))
            if (!next) return null
            current = next
        }

        return current
    }

    /**
     * Check if a node has actually changed between old and new versions
     */
    nodeHasChanged(oldNode, newNode) {
        // Compare key properties that would affect rendering
        if (oldNode.node_type !== newNode.node_type) {
            if (DEBUG_MODE) console.log('🔄 Node type changed:', oldNode.node_type, '->', newNode.node_type)
            return true
        }
        
        // Compare the actual values using getNodeValue
        const oldValue = this.getNodeValue(oldNode)
        const newValue = this.getNodeValue(newNode)
        
        if (JSON.stringify(oldValue) !== JSON.stringify(newValue)) {
            if (DEBUG_MODE) console.log('🔄 Node value changed:', oldValue, '->', newValue)
            return true
        }
        
        // Compare computed values if they exist
        const oldComputed = oldNode.parameters?._computed_value
        const newComputed = newNode.parameters?._computed_value
        
        if (JSON.stringify(oldComputed) !== JSON.stringify(newComputed)) {
            if (DEBUG_MODE) console.log('🔄 Computed value changed:', oldComputed, '->', newComputed)
            return true
        }
        
    if (DEBUG_MODE) console.log('🔄 No relevant changes detected in node:', oldNode.name)
        return false
    }

    /**
     * Update a single DOM element with new node data
     */
    updateSingleElement(element, newNode, pathArray) {
        try {
            // Handle different node types
            const nodeType = (newNode.node_type || newNode.type || '').toLowerCase()
            
            switch (nodeType) {
                case '-': {
                    // Simple list entries render a span.overseer-list-value inside the container
                    let holder = element.querySelector('.overseer-list-value')
                    const val = this.getNodeValue(newNode)
                    if (!holder) {
                        // For typed list items rendered via field components, try common holders
                        holder = element.querySelector('.field-value') || element.querySelector('.text-content')
                    }
                    if (holder) {
                        const txt = (val === null || val === undefined) ? '' : String(val)
                        if (this.textOf(holder) !== txt) this.setTextWithIcons(holder, txt, newNode)
                        if (DEBUG_MODE) console.log('📝 Updated list item value:', txt)
                        break
                    }
                    // As a last resort, don't clobber the whole container; create the span
                    try {
                        const span = document.createElement('span')
                        span.className = 'overseer-list-value'
                        this.setTextWithIcons(span, (val === null || val === undefined) ? '' : String(val), newNode)
                        element.appendChild(span)
                        if (DEBUG_MODE) console.log('📝 Inserted new list value holder for selective update')
                    } catch (_) { /* no-op */ }
                    break
                }
                case 'string':
                case 'text':
                    this.updateTextElement(element, newNode)
                    break
                    
                case 'int':
                case 'float':
                    this.updateNumericElement(element, newNode)
                    break
                case 'date':
                case 'timestamp':
                    this.updateTextElement(element, newNode)
                    break
                case 'bool':
                    this.updateCheckboxElement(element, newNode)
                    break
                case 'button': {
                    // Nothing drawn changes, but a hover text that is a formula is worked out again.
                    const button = element.tagName === 'BUTTON' ? element : element.querySelector('button')
                    if (button) {
                        const named = button.getAttribute('aria-label') || ''
                        const words = button.querySelector('.overseer-button-label')
                        const label = named || (words ? textWithoutIcons(this.textOf(words)).trim() : '')
                        this.labelButtonForHover(button, newNode, label, named)
                    }
                    return true
                }
                case 'checkbox':
                    this.updateCheckboxElement(element, newNode)
                    break
                case 'div':
                    // Treat generic div as a structural container. We can't trivially patch inner values
                    // because children may have changed (new computed values). Re-render just this subtree.
                    try {
                        if (DEBUG_MODE) console.log('🔁 Re-rendering div container subtree for selective update:', pathArray.join('/'))
                        this.rerenderSubtree([...(Array.isArray(newNode)?newNode:[newNode])], pathArray)
                        return true
                    } catch(e) {
                        if (DEBUG_MODE) console.warn('Div selective subtree re-render failed, falling back:', e)
                        return false
                    }
                    break
                case 'list':
                case 'grid':
                case 'array':
                case 'calendar':
                case 'tab':
                    // Re-render container subtree for lists and tabs
                    try {
                        if (DEBUG_MODE) console.log(`🔁 Re-rendering ${nodeType} container subtree for selective update:`, pathArray.join('/'))
                        // Render directly with provided node to avoid path resolution mismatches
                        const parent = element.parentElement
                        if (!parent) return false
                        if (this.isTab(newNode) && element.classList.contains('tab-page')) {
                            const bg = this.colourHandedAt(parent)
                            return this.repaintTab(newNode, element, pathArray, { backgroundColor: bg })
                        }
                        const idx = Array.prototype.indexOf.call(parent.children, element)
                        const wrapper = document.createElement('div')
                        const bg = parent ? this.colourHandedAt(parent) : null
                        this.renderNode(newNode, wrapper, { backgroundColor: bg }, pathArray)
                        const fresh = wrapper.firstElementChild
                        if (fresh) {
                            parent.replaceChild(fresh, parent.children[idx])
                            return true
                        }
                    } catch (e) {
                        if (DEBUG_MODE) console.warn(`${nodeType} selective subtree re-render failed, falling back:`, e)
                    }
                    return false
                default:
                    // Unknown/custom component (e.g., WeightRecord). Re-render subtree like a container.
                    try {
                        if (DEBUG_MODE) console.log('🔁 Re-rendering custom container subtree for selective update:', pathArray.join('/'), 'type=', nodeType)
                        const parent = element.parentElement
                        if (!parent) return false
                        const idx = Array.prototype.indexOf.call(parent.children, element)
                        const wrapper = document.createElement('div')
                        const bg = parent ? this.colourHandedAt(parent) : null
                        this.renderNode(newNode, wrapper, { backgroundColor: bg }, pathArray)
                        const fresh = wrapper.firstElementChild
                        if (fresh) {
                            parent.replaceChild(fresh, parent.children[idx])
                            return true
                        }
                    } catch (e) {
                        if (DEBUG_MODE) console.warn('Custom container selective subtree re-render failed, falling back:', e)
                    }
                    return false
            }
            // A field patched in place rather than drawn again: its motion may have changed with it.
            try { this.applyMotion(element, newNode, pathArray) } catch (_) { /* never break a patch over a motion */ }
            try { this.applyEase(element, newNode, pathArray) } catch (_) { /* never break a patch over an easing */ }
            try { this.applyPlacement(element, newNode) } catch (_) { /* drawn where it was */ }

            return true
        } catch (error) {
            if (DEBUG_MODE) console.warn('Failed to update single element:', error)
            return false
        }
    }

    /**
     * Update a text/string element
     */
    updateTextElement(element, newNode) {
        // Only update dedicated content holders to avoid corrupting container markup
        // Prefer markdown container when present
        const textElement = element.querySelector('.text-content') || element.querySelector('.field-content, .field-value')
        if (!textElement) {
            if (DEBUG_MODE) console.log('⏭️ No inner text holder found; skipping container text update')
            return
        }
        const computedValue = this.shownText(newNode) ?? this.getNodeValue(newNode)
        // If this is a markdown-enabled block, update innerHTML; otherwise textContent
        if (textElement.classList.contains('text-content') && textElement.classList.contains('markdown-enabled')) {
            const html = this.renderMarkdown(String(computedValue ?? ''), newNode)
            if (textElement.innerHTML !== html) {
                textElement.innerHTML = html
                this.wakeControls(textElement, newNode)
                if (DEBUG_MODE) console.log('📝 Updated markdown element')
            }
        } else {
            if (this.textOf(textElement) !== computedValue) {
                this.setTextWithIcons(textElement, computedValue, newNode)
                if (DEBUG_MODE) console.log('📝 Updated text element:', computedValue)
            }
        }
    }

    /**
     * Update a numeric input element
     */
    updateNumericElement(element, newNode) {
        const input = element.querySelector('input[type="number"], input[type="text"]')
        if (input) {
            const computedValue = this.getNodeValue(newNode)
            if (input.value !== computedValue) {
                input.value = computedValue
                if (DEBUG_MODE) console.log('📝 Updated numeric element:', computedValue)
            }
        } else {
            // Only update if there's a known text holder; otherwise skip
            this.updateTextElement(element, newNode)
        }
        const bar = element.classList?.contains('progress-field') ? element : element.querySelector?.('.progress-field')
        if (bar) this.paintProgress(bar, newNode)
    }

    /**
     * Update a checkbox element
     */
    updateCheckboxElement(element, newNode) {
        const checkbox = element.querySelector('input[type="checkbox"]')
        if (checkbox) {
            const value = this.getNodeValue(newNode)
            const isChecked = value === true || value === 'true'
            if (checkbox.checked !== isChecked) {
                checkbox.checked = isChecked
                if (DEBUG_MODE) console.log('📝 Updated checkbox element:', isChecked)
            }
        }
    }
}
