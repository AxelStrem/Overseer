// The formatted view of the text editor: CodeMirror over the text's own markdown, drawing it
// formatted while it stays the text it is. Marks - `**`, `*`, `~~`, `` ` ``, `#`, `>`, a link's
// brackets and address - are hidden on every line the selection does not touch and shown on the
// lines it does, where they are edited. Overseer's own marks - chips, icons, coloured and moving
// spans, images and sounds - are drawn there as the page draws them, and a task's box, a
// selector's option and a vote's as controls, which a click rewrites in the text. Nothing else is
// rewritten: the view edits the string, and what it does not know shows as the text it is.
//
// Loaded by the page the first time a formatted view opens, so the first load does not carry it.

import { EditorState, Facet } from '@codemirror/state'
import { EditorView, Decoration, ViewPlugin, WidgetType, keymap } from '@codemirror/view'
import { history, defaultKeymap, historyKeymap } from '@codemirror/commands'
import { syntaxTree } from '@codemirror/language'
import { markdownLanguage, insertNewlineContinueMarkup, deleteMarkupBackward } from '@codemirror/lang-markdown'

const hidden = Decoration.replace({})
const styled = (cls) => Decoration.mark({ class: cls })
const lined = (cls) => Decoration.line({ class: cls })

// What each kind of node of the markdown tree is drawn as.
const MARKED = {
    StrongEmphasis: styled('cm-ov-strong'),
    Emphasis: styled('cm-ov-em'),
    Strikethrough: styled('cm-ov-strike'),
    InlineCode: styled('cm-ov-code'),
    Link: styled('cm-ov-link'),
}
const HEADINGS = /^ATXHeading([1-6])$/
const number = styled('cm-ov-number')

// What the page gives the view to draw with - see `createTextView`.
const drawing = Facet.define({ combine: (given) => given[0] || null })

// Overseer's marks, as the page reads them in a line of markdown: a coloured or moving span, which
// ends at the first `>` after its `|` as the page's does, and outside one a chip or an icon.
const SPAN_MARK = /<(?:color|motion)=[^|>\r\n]+\|[^\r\n]*?>/g
const CHIP_OR_ICON = /<[#@$:%~^+][^<>\s]+>|<icon=[^<>\r\n]*>/g
// A list item's control at the start of its line, after any quote marks and indentation: the
// bullet, the space after it, the control, and the space after that.
const CONTROL = /^((?:[ \t]*>)*[ \t]*)((?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[([ xX])\]|\(([ xX])\)|\(\+(\d*)\))(?:[ \t]+|$))/
// Where code is, in which every mark is the text it is written as.
const CODE = new Set(['InlineCode', 'FencedCode', 'CodeBlock', 'HTMLBlock'])

/// A mark drawn by the page in place of its source.
class MarkWidget extends WidgetType {
    constructor(source, drawn) { super(); this.source = source; this.drawn = drawn }
    eq(other) { return other.source === this.source }
    toDOM() {
        const dom = document.createElement('span')
        dom.className = 'cm-ov-mark'
        dom.appendChild(this.drawn.cloneNode(true))
        // A chip may be drawn as a link: in the editor a click places the caret, nothing more.
        dom.addEventListener('click', (e) => e.preventDefault())
        return dom
    }
    // A click lands in the editor, and the caret goes to the mark's line, which shows its source.
    ignoreEvent() { return false }
}

/// A task's box, a selector's option or a vote's, drawn as the page draws it. A click rewrites
/// its line in the text, as one change.
class ControlWidget extends WidgetType {
    constructor(kind, marked, count) { super(); this.kind = kind; this.marked = marked; this.count = count }
    eq(other) { return other.kind === this.kind && other.marked === this.marked && other.count === this.count }
    toDOM(view) {
        let dom
        if (this.kind === 'vote') {
            dom = document.createElement('button')
            dom.type = 'button'
            dom.className = 'ov-vote'
            dom.setAttribute('aria-label', 'Vote')
            dom.append('+')
            const count = document.createElement('span')
            count.className = 'ov-vote-count'
            count.textContent = String(this.count)
            dom.appendChild(count)
        } else {
            dom = document.createElement('input')
            dom.type = this.kind === 'task' ? 'checkbox' : 'radio'
            dom.className = this.kind === 'task' ? 'ov-task' : 'ov-choice'
            dom.setAttribute('aria-label', this.kind === 'task' ? 'Done' : 'Choose')
            dom.checked = this.marked
        }
        dom.classList.add('cm-ov-control')
        // The control neither changes itself nor takes the caret: the text says what it shows.
        dom.addEventListener('mousedown', (e) => e.preventDefault())
        dom.addEventListener('click', (e) => {
            e.preventDefault()
            pressControl(view, view.posAtDOM(dom), this.kind)
        })
        return dom
    }
    ignoreEvent() { return true }
}

/// A press of the control of `kind` on the line at `pos`: the page rewrites the text for it, and
/// what changed is written into the view as one change, which one undo takes back. Answers
/// whether anything changed.
export function pressControl(view, pos, kind) {
    const draw = view.state.facet(drawing)
    if (!draw || !draw.pressControl) return false
    const was = view.state.doc.toString()
    const line = view.state.doc.lineAt(pos).number - 1
    const now = draw.pressControl(was, kind, line)
    if (typeof now !== 'string' || now === was) return false
    let from = 0
    while (from < was.length && from < now.length && was[from] === now[from]) from++
    let wasTo = was.length
    let nowTo = now.length
    while (wasTo > from && nowTo > from && was[wasTo - 1] === now[nowTo - 1]) { wasTo--; nowTo-- }
    view.dispatch({ changes: { from, to: wasTo, insert: now.slice(from, nowTo) }, userEvent: 'input.control' })
    return true
}

// A numbered list's number at the start of a line, with the space after it.
const NUMBER_AT_START = /^\d{1,9}[.)] ?$/

/// Backspace right after the number of a list item at the start of its line takes the number off,
/// and the line is plain text again. Markdown's own Backspace would leave spaces in its place, to
/// go on with the item above, which reads as a list still.
export function deleteListNumber(view) {
    const { state } = view
    const range = state.selection.main
    if (state.selection.ranges.length !== 1 || !range.empty) return false
    const line = state.doc.lineAt(range.head)
    const before = state.sliceDoc(line.from, range.head)
    if (!NUMBER_AT_START.test(before)) return false
    const mark = syntaxTree(state).resolveInner(line.from, 1)
    if (mark.name !== 'ListMark' || mark.parent?.parent?.name !== 'OrderedList') return false
    view.dispatch({ changes: { from: line.from, to: range.head }, selection: { anchor: line.from }, userEvent: 'delete.backward' })
    return true
}

/// The numbers of the lines any range of the selection touches.
const linesSelected = (state) => {
    const lines = new Set()
    for (const range of state.selection.ranges) {
        const first = state.doc.lineAt(range.from).number
        const last = state.doc.lineAt(range.to).number
        for (let n = first; n <= last; n++) lines.add(n)
    }
    return lines
}

/// The widgets of the marks the page draws, on the lines of `view` that `open` does not say are
/// shown as text.
function drawnMarks(view, open) {
    const { state } = view
    const draw = state.facet(drawing)
    if (!draw) return []
    const out = []
    const code = []
    const items = new Set()
    const images = []
    for (const { from, to } of view.visibleRanges) {
        syntaxTree(state).iterate({
            from, to,
            enter: (n) => {
                if (CODE.has(n.name)) { code.push([n.from, n.to]); return false }
                if (n.name === 'ListItem') items.add(state.doc.lineAt(n.from).number)
                else if (n.name === 'Image') { images.push([n.from, n.to]); return false }
                return undefined
            },
        })
    }
    const inCode = (from, to) => code.some(([a, b]) => from < b && to > a)
    const taken = (from, to) => out.some((d) => from < d.to && to > d.from)
    const widget = (from, to, source) => {
        const drawn = draw.drawMark ? draw.drawMark(source) : null
        if (drawn) out.push(Decoration.replace({ widget: new MarkWidget(source, drawn) }).range(from, to))
    }
    // A widget from a view's plugin may not cross a line break, so a mark that does stays text.
    for (const [from, to] of images) {
        if (open(from) || state.doc.lineAt(from).number !== state.doc.lineAt(to).number) continue
        widget(from, to, state.sliceDoc(from, to))
    }
    for (const { from, to } of view.visibleRanges) {
        for (let pos = from; pos <= to;) {
            const line = state.doc.lineAt(pos)
            pos = line.to + 1
            if (open(line.from)) continue
            const text = line.text
            const c = draw.pressControl && items.has(line.number) ? CONTROL.exec(text) : null
            if (c) {
                const at = line.from + c[1].length
                const kind = c[3] !== undefined ? 'task' : c[4] !== undefined ? 'choice' : 'vote'
                const marked = (c[3] ?? c[4] ?? ' ') !== ' '
                out.push(Decoration.replace({ widget: new ControlWidget(kind, marked, Number(c[5]) || 0) }).range(at, at + c[2].length))
            }
            const spans = []
            for (const m of text.matchAll(SPAN_MARK)) {
                const a = line.from + m.index
                const b = a + m[0].length
                if (inCode(a, b) || taken(a, b)) continue
                spans.push([a, b])
                widget(a, b, m[0])
            }
            for (const m of text.matchAll(CHIP_OR_ICON)) {
                const a = line.from + m.index
                const b = a + m[0].length
                if (inCode(a, b) || taken(a, b) || spans.some(([x, y]) => a < y && b > x)) continue
                widget(a, b, m[0])
            }
        }
    }
    return out
}

/// The decorations of what the view shows of `view`'s text.
export function formattedDecorations(view) {
    const { state } = view
    const shown = linesSelected(state)
    const open = (pos) => shown.has(state.doc.lineAt(pos).number)
    const widgets = drawnMarks(view, open)
    // A mark drawn whole has nothing of it left to hide.
    const covered = (from, to) => widgets.some((w) => from >= w.from && to <= w.to)
    const out = [...widgets]
    const hide = (from, to) => { if (to > from && !open(from) && !covered(from, to)) out.push(hidden.range(from, to)) }
    const eachLine = (from, to, deco) => {
        for (let pos = from; pos <= to;) {
            const line = state.doc.lineAt(pos)
            out.push(deco.range(line.from))
            pos = line.to + 1
        }
    }
    for (const { from, to } of view.visibleRanges) {
        syntaxTree(state).iterate({
            from, to,
            enter: (n) => {
                const name = n.name
                if (MARKED[name] && n.to > n.from) out.push(MARKED[name].range(n.from, n.to))
                const heading = HEADINGS.exec(name)
                if (heading) eachLine(n.from, n.to, lined(`cm-ov-h${heading[1]}`))
                else if (name === 'Blockquote') eachLine(n.from, n.to, lined('cm-ov-quote'))
                else if (name === 'FencedCode') eachLine(n.from, n.to, lined('cm-ov-codeblock'))
                else if (name === 'Image') return false
                else if (name === 'EmphasisMark' || name === 'StrikethroughMark') hide(n.from, n.to)
                else if (name === 'CodeMark' && n.node.parent?.name === 'InlineCode') hide(n.from, n.to)
                else if (name === 'HeaderMark' && HEADINGS.test(n.node.parent?.name || '')) {
                    // With the space after it, so the heading's words start where the line does.
                    const after = state.doc.sliceString(n.to, n.to + 1)
                    hide(n.from, after === ' ' ? n.to + 1 : n.to)
                } else if (name === 'QuoteMark') {
                    const after = state.doc.sliceString(n.to, n.to + 1)
                    hide(n.from, after === ' ' ? n.to + 1 : n.to)
                } else if (name === 'ListMark' && n.node.parent?.parent?.name === 'OrderedList') {
                    // A numbered list's number, never hidden: the theme's `markdown/numbers` colours it.
                    out.push(number.range(n.from, n.to))
                } else if (n.node.parent?.name === 'Link' && (name === 'LinkMark' || name === 'URL' || name === 'LinkTitle')) {
                    hide(n.from, n.to)
                }
                return undefined
            },
        })
    }
    return Decoration.set(out, true)
}

const formatting = ViewPlugin.fromClass(class {
    constructor(view) { this.decorations = formattedDecorations(view) }
    update(u) {
        if (u.docChanged || u.selectionSet || u.viewportChanged || syntaxTree(u.state) !== syntaxTree(u.startState)) {
            this.decorations = formattedDecorations(u.view)
        }
    }
}, { decorations: (p) => p.decorations })

/// `drawMark` with its drawing of each source kept, so that a mark is drawn once however often
/// the view decorates.
const keptDrawings = (drawMark) => {
    if (!drawMark) return null
    const kept = new Map()
    return (source) => {
        if (!kept.has(source)) {
            let drawn = null
            try { drawn = drawMark(source) || null } catch (_) { drawn = null }
            kept.set(source, drawn)
        }
        return kept.get(source)
    }
}

/// A formatted view of `text` in `parent`, the selection at `selFrom` to `selTo`. `changed` is
/// called after every change of the text, `selected` after a selection moved without one.
/// The page draws Overseer's marks: `drawMark(source)` gives an element for a mark's source, or
/// null for one that is to stay text, and `pressControl(text, kind, line)` gives the text with the
/// control - a `task`, `choice` or `vote` - on that line (counted from 0) pressed, or null.
export function createTextView({ parent, text, selFrom = 0, selTo = selFrom, changed = () => {}, selected = () => {}, drawMark = null, pressControl = null }) {
    const separator = text.includes('\r\n') ? '\r\n' : '\n'
    // Places are counted with each line break as one, as the view counts them.
    const length = text.split(separator).join('\n').length
    const at = (n) => Math.min(Math.max(Number.isInteger(n) ? n : length, 0), length)
    return new EditorView({
        parent,
        state: EditorState.create({
            doc: text,
            selection: { anchor: at(selFrom), head: at(selTo) },
            extensions: [
                // The text's own line breaks, so that one written with `\r\n` is given back so.
                // Any other break is then a character of its line, and is given back as it was too.
                EditorState.lineSeparator.of(separator),
                history(),
                // A list or a quote goes on to the next line with Enter, before the default keys.
                keymap.of([
                    { key: 'Enter', run: insertNewlineContinueMarkup },
                    { key: 'Backspace', run: (view) => deleteListNumber(view) || deleteMarkupBackward(view) },
                    ...defaultKeymap,
                    ...historyKeymap,
                ]),
                markdownLanguage,
                EditorView.lineWrapping,
                EditorView.contentAttributes.of({ 'aria-label': 'Text', spellcheck: 'true' }),
                drawing.of({ drawMark: keptDrawings(drawMark), pressControl }),
                formatting,
                EditorView.updateListener.of((u) => {
                    if (u.docChanged) changed()
                    else if (u.selectionSet) selected()
                }),
            ],
        }),
    })
}
