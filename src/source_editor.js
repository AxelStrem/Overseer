// The document's source, edited as the text it is: the lower half of the page, under the document
// it is the text of. Read and written whole, through `read_overseer_source` and
// `write_overseer_source`, which the text accesses guard - not editing in the page - so a person
// may read a text they may not write, and is shown it read-only.
//
// A save lands only on the version the text was read at, and the document above is drawn again
// from what was written. Whatever writes the file meanwhile - an edit in the document above, the
// bot, another page - is taken in quietly while nothing here is unsaved, and only said while
// something is, so a save never writes over what it did not see.
//
// Loaded by the page the first time the editor opens, so the first load does not carry it.

import { EditorState, Compartment } from '@codemirror/state'
import { EditorView, keymap, lineNumbers, highlightActiveLine, drawSelection } from '@codemirror/view'
import { history, defaultKeymap, historyKeymap, indentWithTab } from '@codemirror/commands'
import { search, searchKeymap, openSearchPanel } from '@codemirror/search'
import { overseerLanguage, overseerHighlight } from './source_language.js'
import { overseerFolding } from './source_folding.js'

const MIN_HEIGHT = 80

/// Whether a refusal says the file moved on from the version written onto: the server's and the
/// desktop's sentences both say it so.
export function isStale(message) {
    return /has changed since/.test(String(message || ''))
}

const said = (e) => String((e && e.message) || e || 'failed')

export class SourceEditor {
    /// `app` is the page: its `ask`, `currentFile`, `loadFile` and `setStatus`. `access` is what
    /// may be done with the text, `"edit"` or `"read"`.
    constructor(app, access) {
        this.app = app
        this.access = access
        this.path = null
        this.version = null
        this.saved = ''
        this.stale = false
        this.readOnly = new Compartment()
        this.build()
    }

    build() {
        const panel = document.createElement('section')
        panel.id = 'source-editor'
        panel.className = 'source-editor'
        panel.setAttribute('aria-label', 'Source')

        const divider = document.createElement('div')
        divider.className = 'source-divider'
        divider.setAttribute('role', 'separator')
        divider.setAttribute('aria-orientation', 'horizontal')
        divider.title = 'Drag to resize'
        this.dragging(divider)

        const head = document.createElement('div')
        head.className = 'source-head'
        this.title = document.createElement('span')
        this.title.className = 'source-title'
        this.note = document.createElement('span')
        this.note.className = 'source-note'
        this.note.setAttribute('role', 'status')
        const button = (label, title, run) => {
            const b = document.createElement('button')
            b.type = 'button'
            b.textContent = label
            b.title = title
            b.addEventListener('click', run)
            return b
        }
        this.findButton = button('Find', 'Search the text (Ctrl+F)', () => openSearchPanel(this.view))
        this.saveButton = button('Save', 'Write the text to the document (Ctrl+S)', () => this.save())
        this.reloadButton = button('Reload', 'Read the text again, as the document says it now', () => this.reload({ asked: true }))
        this.closeButton = button('Close', 'Close the source (Esc)', () => this.close())
        head.append(this.title, this.note, this.findButton, this.saveButton, this.reloadButton, this.closeButton)

        const body = document.createElement('div')
        body.className = 'source-body'
        // The search reads its fields as a key is let go, and so misses what was pasted with the
        // mouse or put in by an input method: it is told of any input as a change.
        body.addEventListener('input', (e) => {
            if (e.target.closest('.cm-search')) e.target.dispatchEvent(new Event('change'))
        })

        panel.append(divider, head, body)
        this.panel = panel
        this.view = new EditorView({
            parent: body,
            state: EditorState.create({
                doc: '',
                extensions: [
                    lineNumbers(),
                    highlightActiveLine(),
                    drawSelection(),
                    history(),
                    EditorState.tabSize.of(4),
                    overseerLanguage,
                    overseerHighlight,
                    overseerFolding(),
                    // A search of the editor's own: only the lines in view are in the page, so the
                    // browser's finds nothing in the rest of the text.
                    search({
                        top: true,
                        scrollToMatch: (range) => EditorView.scrollIntoView(range, { y: 'center' }),
                    }),
                    keymap.of([
                        { key: 'Mod-s', scope: 'editor search-panel', run: () => { this.save(); return true }, preventDefault: true },
                        // Before the Escape below: it closes an open search first.
                        ...searchKeymap,
                        { key: 'Escape', run: () => { this.close(); return true } },
                        ...defaultKeymap,
                        ...historyKeymap,
                        indentWithTab,
                    ]),
                    this.readOnly.of(this.lock()),
                    EditorView.updateListener.of((update) => { if (update.docChanged) this.paint() }),
                ],
            }),
        })
    }

    lock() {
        const reading = this.access !== 'edit'
        return [
            EditorState.readOnly.of(reading),
            EditorView.editable.of(!reading),
            // Content that is not editable takes the focus, and so the keys, only with a tabindex.
            reading ? EditorView.contentAttributes.of({ tabindex: '0' }) : [],
        ]
    }

    /// What may be done with the text, told again - another document, or the access changed.
    allow(access) {
        if (access === this.access) return
        this.access = access
        this.view.dispatch({ effects: this.readOnly.reconfigure(this.lock()) })
        this.paint()
    }

    text() {
        return this.view.state.doc.toString()
    }

    unsaved() {
        return this.access === 'edit' && this.text() !== this.saved
    }

    isOpen() {
        return !!this.panel.isConnected
    }

    /// Put the panel under the document and read its text.
    async open() {
        if (!this.isOpen()) {
            const main = document.getElementById('main') || document.body
            main.appendChild(this.panel)
            document.body.classList.add('source-open')
        }
        await this.reload({ asked: true })
        this.view.focus()
    }

    /// Take the panel away - asking first when what it holds is not saved, unless `force`.
    close({ force = false } = {}) {
        if (!this.isOpen()) return true
        if (!force && this.unsaved() && !window.confirm('The source has changes that are not saved. Close it and lose them?')) return false
        this.panel.remove()
        document.body.classList.remove('source-open')
        return true
    }

    /// Read the text as the document says it now. Unless `asked`, only while nothing here is
    /// unsaved: what was typed is never thrown away for what someone else wrote.
    async reload({ asked = false } = {}) {
        const path = this.app.currentFile
        if (!path) return
        if (!asked && this.unsaved()) {
            this.stale = true
            this.paint()
            return
        }
        if (asked && this.unsaved() && path === this.path
            && !window.confirm('The source has changes that are not saved. Read it again and lose them?')) return
        let answer
        try {
            answer = await this.app.ask('read_overseer_source', { path })
        } catch (e) {
            this.say(`Could not read the source: ${said(e)}`, 'error')
            return
        }
        if (path !== this.app.currentFile) return
        this.take(path, answer)
    }

    take(path, answer) {
        const text = typeof answer?.text === 'string' ? answer.text : ''
        this.path = path
        this.version = answer?.version || null
        this.saved = text
        this.stale = false
        if (text !== this.text()) {
            this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length, insert: text } })
        }
        this.say('')
    }

    /// Write the text onto the version it was read at, and draw the document again from it.
    async save() {
        if (this.access !== 'edit' || !this.path || this._saving) return
        if (!this.unsaved()) {
            this.say('Nothing to save.')
            return
        }
        const text = this.text()
        this._saving = true
        this.say('Saving...')
        try {
            const answer = await this.app.ask('write_overseer_source', { path: this.path, text, version: this.version })
            this.saved = text
            this.version = answer?.version || this.version
            this.stale = false
            this.say('Saved.')
            await this.app.loadFile(this.path)
        } catch (e) {
            const message = said(e)
            if (isStale(message)) {
                this.stale = true
                this.say('The document changed since this text was read - nothing was written. Reload to see it.', 'error')
            } else {
                this.say(message, 'error')
            }
        } finally {
            this._saving = false
        }
    }

    /// The file is now `version` - an edit above, a watch event, a load.
    fileIs(version) {
        if (!this.isOpen() || !version || version === this.version || this._saving) return
        if (this.app.currentFile !== this.path) {
            this.reload({ asked: true })
            return
        }
        this.reload()
    }

    say(message, kind = 'info') {
        this.note.textContent = message || ''
        this.note.dataset.kind = kind
        this.paint()
    }

    paint() {
        const name = String(this.path || '').split(/[\\/]/).pop()
        const unsaved = this.unsaved()
        this.title.textContent = `${unsaved ? '● ' : ''}${name}${this.access === 'edit' ? '' : ' (read only)'}`
        this.saveButton.hidden = this.access !== 'edit'
        this.saveButton.disabled = !unsaved
        this.panel.classList.toggle('source-stale', this.stale)
        if (this.stale && !this.note.textContent) this.note.textContent = 'Changed on disk - reload to see it.'
    }

    /// The divider moves the line between the document and the source.
    dragging(divider) {
        divider.addEventListener('pointerdown', (down) => {
            down.preventDefault()
            const startY = down.clientY
            const startHeight = this.panel.getBoundingClientRect().height
            const move = (e) => {
                const most = window.innerHeight - MIN_HEIGHT
                const height = Math.max(MIN_HEIGHT, Math.min(most, startHeight + (startY - e.clientY)))
                document.body.style.setProperty('--source-height', `${height}px`)
            }
            const up = () => {
                window.removeEventListener('pointermove', move)
                window.removeEventListener('pointerup', up)
            }
            window.addEventListener('pointermove', move)
            window.addEventListener('pointerup', up)
        })
    }
}
