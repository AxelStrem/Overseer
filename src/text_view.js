// The formatted view of the text editor: CodeMirror over the text's own markdown, drawing it
// formatted while it stays the text it is. Marks - `**`, `*`, `~~`, `` ` ``, `#`, `>`, a link's
// brackets and address - are hidden on every line the selection does not touch and shown on the
// lines it does, where they are edited. Nothing is rewritten: the view edits the string, and what
// it does not know shows as the text it is.
//
// Loaded by the page the first time a formatted view opens, so the first load does not carry it.

import { EditorState } from '@codemirror/state'
import { EditorView, Decoration, ViewPlugin, keymap } from '@codemirror/view'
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

/// The decorations of what the view shows of `view`'s text.
export function formattedDecorations(view) {
    const { state } = view
    const shown = linesSelected(state)
    const open = (pos) => shown.has(state.doc.lineAt(pos).number)
    const out = []
    const hide = (from, to) => { if (to > from && !open(from)) out.push(hidden.range(from, to)) }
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

/// A formatted view of `text` in `parent`, the selection at `selFrom` to `selTo`. `changed` is
/// called after every change of the text, `selected` after a selection moved without one.
export function createTextView({ parent, text, selFrom = 0, selTo = selFrom, changed = () => {}, selected = () => {} }) {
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
                    { key: 'Backspace', run: deleteMarkupBackward },
                    ...defaultKeymap,
                    ...historyKeymap,
                ]),
                markdownLanguage,
                EditorView.lineWrapping,
                EditorView.contentAttributes.of({ 'aria-label': 'Text', spellcheck: 'true' }),
                formatting,
                EditorView.updateListener.of((u) => {
                    if (u.docChanged) changed()
                    else if (u.selectionSet) selected()
                }),
            ],
        }),
    })
}
