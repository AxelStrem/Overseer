import { CHIP_IN_TEXT, textWithoutIcons, nameHtml, NAME_MARKUP } from './shared.js'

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
    if (!textViewModule) textViewModule = import('../text_view.js').catch((e) => { textViewModule = null; throw e })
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

export { runTextCommand, replaceIn, caretPlaceIn }
