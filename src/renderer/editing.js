import {
    notSaved, DEBUG_MODE, audioTime, SOUND_REQUESTED, SOUND_STOPS_AT, SOUND_BITS_PER_SECOND, megabytes,
    markdown
} from './shared.js'
import { textEditorIn } from './text_surface.js'

// Editing a field: opening it, drafts, files and recordings.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class EditingMethods {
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
        // One in an entry a list keeps among its earlier ones is shown with the rest of them.
        chain.forEach((list, i) => {
            if (chain[i + 1] && this.isStashed(list, chain[i + 1])) this.keepEarlierShown(list.__overseer_path, true)
        })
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
                /// How to keep what is kept now once it has been dropped.
                kept() {
                    let said = null
                    try { said = sessionStorage.getItem(memory) } catch (_) { /* nothing kept */ }
                    return said === null ? null : () => {
                        try { sessionStorage.setItem(memory, said) } catch (_) { /* let go */ }
                    }
                },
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
            path = parent ? this.childPathFor(parent, node, path) : this.topPathFor(doc, node)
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

    /// Whether a field has been opened for editing and is drawn although it is hidden.
    isOpenForEditing(node) {
        return !!(node && this._openForEditing && this._openForEditing.has(node))
    }

    /// Open a field's editor in place of its value. What `finish` is called with is committed in
    /// steps: the typed value shown, a phantom link entry made real, the value written, the page
    /// refreshed and the change told - `commitEdit` says the order and why.
    makeFieldEditable(element, node, isMultiline = false) {
        // Capture the old displayed value before editing starts (for selective update diff only)
        const oldValue = this.textOf(element)
        // A formula the page was sent without its text opens empty and read-only until the text
        // comes: left before then, it closes as Escape closes it, since committing the empty
        // editor would write the formula over with nothing.
        const said = node?.parameters?.value
        const waiting = !!said && typeof said === 'object' && said.Formula !== undefined && this.formulaTextOf(said) === null
        const initialEditorText = this.editorTextFor(node)
        const edit = { element, node, oldValue, ...this.openEditor(element, initialEditorText, isMultiline) }
        const { input } = edit
        let draft = waiting ? { drop() {} } : this.keepDraftOf(element, node, input, initialEditorText)

        let editingFinished = false
        const finishEditing = async () => {
            if (editingFinished) return
            editingFinished = true
            const kept = draft.kept ? draft.kept() : null
            draft.drop()
            await this.commitEdit(edit)
            // The page goes to sign in and comes back: the edit waits for it as one that a
            // reload cut off does.
            if (edit.signedOut && kept) kept()
        }
        const leave = () => {
            editingFinished = true
            draft.drop()
            this.closeEditor(edit)
        }
        const left = () => { if (input.readOnly && waiting) leave(); else finishEditing() }

        if (waiting) {
            input.readOnly = true
            this.fetchFormulaText(element, said).then((text) => {
                if (editingFinished) return
                if (text === null) { leave(); return }
                input.value = `$(${text})`
                input.readOnly = false
                try { input.select() } catch (_) { /* nothing to select */ }
                draft = this.keepDraftOf(element, node, input, input.value)
            })
        }

        // Leaving the window is not leaving the field: the editor stays open, what was typed in
        // it kept, and the field is finished when it is left on the page.
        input.addEventListener('blur', () => { if (!this.blurLeftTheWindow(input)) left() })
        input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && !isMultiline) {
                left()
            }
            if (e.key === 'Escape') leave()
        })
        // For a value set by other means than typing - a colour picked - which then travels the
        // same way a typed one does: the editor is given the value and finished at once.
        return { input, finish: finishEditing }
    }

    /// The text of a formula as the page holds it: the text when it was sent or written here, or
    /// what was fetched for a `{Formula: true}` the server sent in its place - see
    /// `Params::for_the_page` - else null.
    formulaTextOf(said) {
        if (!said || typeof said !== 'object') return null
        if (typeof said.Formula === 'string') return said.Formula
        return this._formulaTexts ? (this._formulaTexts.get(said) ?? null) : null
    }

    /// Ask the server for the text of a formula it sent as `{Formula: true}`, from the text the
    /// page shows, and keep it on the mark: a second editor opened on the same value asks no more.
    /// Null when it cannot be had - the field's place unknown, or the text gone.
    async fetchFormulaText(element, said) {
        const known = this.formulaTextOf(said)
        if (known !== null) return known
        const app = this.app
        if (!app || typeof app.ask !== 'function') return null
        let nodePath
        try { nodePath = this.buildNodePath(element) } catch (_) { return null }
        const showing = app.showing ? app.showing() : {}
        let text = null
        try {
            text = await app.ask('read_overseer_formula', { path: app.currentFile, node_path: nodePath, ...showing })
            if (typeof text !== 'string' && typeof app._currentText === 'string') {
                text = await app.ask('read_overseer_formula', { path: app.currentFile, node_path: nodePath, content: app._currentText })
            }
        } catch (_) { return null }
        if (typeof text !== 'string') return null
        if (!this._formulaTexts) this._formulaTexts = new WeakMap()
        this._formulaTexts.set(said, text)
        return text
    }

    /// The text an editor opens with: the raw value a person wrote, not the displayed fallback
    /// or computed one - a formula as its source.
    editorTextFor(node) {
        const originalParam = node?.parameters?.value
        if (originalParam && typeof originalParam === 'object' && originalParam.Formula !== undefined) {
            const text = this.formulaTextOf(originalParam)
            return text === null ? '' : `$(${text})`
        }
        const raw = (originalParam !== undefined) ? originalParam : (node && node.value !== undefined ? node.value : undefined)
        if (raw === undefined || raw === null) return ''
        // Null is `{Null: null}`; a string is the field's text, the word "null" too.
        if (typeof raw === 'string') return raw
        if (typeof raw === 'object') {
            if (raw.Null !== undefined) return ''
            if (raw.String !== undefined) return String(raw.String)
            if (raw.Integer !== undefined) return String(raw.Integer)
            if (raw.Float !== undefined) return String(raw.Float)
            if (raw.Boolean !== undefined) return String(raw.Boolean)
            if (raw.Date !== undefined) return String(raw.Date)
            if (raw.Timestamp !== undefined) return String(raw.Timestamp)
            if (raw.Formula !== undefined) {
                const text = this.formulaTextOf(raw)
                return text === null ? '' : `$(${text})`
            }
            // Unknown shape -> best-effort
            try { return JSON.stringify(raw) } catch(_) { return '' }
        }
        try { return String(raw) } catch(_) { return '' }
    }

    /// Put an input (a textarea, multiline) in the element's place, focused with its text
    /// selected. The display the element was drawn with is kept to put back, not a fixed one: a
    /// value is a block or an inline-block, and shown again as inline its padding stopped
    /// counting towards the field's height, so the field sat off its neighbours in a row until
    /// it was next drawn.
    openEditor(element, text, isMultiline) {
        const input = document.createElement(isMultiline ? 'textarea' : 'input')
        input.value = text
        input.className = 'field-editor'
        if (isMultiline) {
            input.rows = 3
        }
        const displayBefore = element.style.display
        element.style.display = 'none'
        element.parentNode.insertBefore(input, element.nextSibling)
        input.focus()
        input.select()
        return { input, displayBefore }
    }

    /// Take the editor away and show the element again.
    closeEditor({ element, input, displayBefore }) {
        element.style.display = displayBefore
        try {
            input.remove()
        } catch (e) {
            if (DEBUG_MODE) console.warn('Input element already removed:', e)
        }
    }

    /// Commit what the editor holds. The order matters: the path and the phantom it may sit
    /// under are read before the page is touched; a phantom entry is made before the value is
    /// written, and the value is then written at the entry's real path; the explicit value there
    /// is kept before the write, for a guarded field to be put back; and a value written with
    /// its `on change` handler is the whole commit.
    async commitEdit(edit) {
        const { element, input } = edit
        // Captured before any DOM manipulation (may be synthetic for a phantom)
        edit.fieldPath = null
        try {
            edit.fieldPath = this.buildNodePath(element).join('/')
        } catch (e) {
            if (DEBUG_MODE) console.warn('Failed to build field path before editing:', e)
        }
        edit.phantom = this.phantomHolderOf(element)
        edit.newValue = input.value
        edit.prevDisplay = this.textOf(element)
        edit.isFormula = typeof edit.newValue === 'string' && /\$\([\s\S]*\)/.test(edit.newValue.trim())
        this.closeEditor(edit)
        // Whatever an earlier edit was told no with is old news once another is made.
        this.sayRefused(null, null)

        if (!edit.isFormula) this.showTypedValue(edit)

        // Awaited only under a phantom: an ordinary edit is written before `finish` first
        // yields, so the document holds it as soon as the editor is left.
        edit.madePath = edit.phantom ? await this.materialisePhantomEdit(edit) : null
        if (typeof edit.refused === 'string') {
            // Nothing was made and nothing written: the preview shows what it did.
            this.showTypedValue({ element, node: edit.node, newValue: edit.prevDisplay })
            this.sayRefused(element, edit.refused)
            return
        }
        if (edit.madePath) edit.fieldPath = edit.madePath

        edit.snapshot = this.explicitValueSnapshot(edit.fieldPath)
        edit.held = { value: edit.snapshot, computed: this.nodeOfEdit(edit)?.parameters?._computed_value }
        if (edit.madePath && this.madeEntryShowsEdit(edit)) return

        const handled = await this.writeEdit(edit)
        const skipElementEvent = handled || await this.refreshAfterEdit(edit)
        if (edit.unsent) {
            // Taken off the page with nobody having read it: said with the reason, to be typed or
            // copied in again. Not opened again in an editor, which would take the focus from
            // wherever the person has gone on to, and be left - and sent - by the next press.
            const drawn = this.drawnElementAt(String(edit.fieldPath).split('/'), null)
            if (edit.newValue) this.sayRefused(drawn, `${edit.unsent}. You typed: ${edit.newValue}`)
            return
        }
        if (handled) return
        if (!skipElementEvent) await this.emitEditChange(edit)
    }

    /// The node of the document in hand an edit writes to.
    nodeOfEdit({ fieldPath }) {
        const doc = this.app && this.app.currentDocument
        return fieldPath && doc ? this.findNodeByPath(doc, String(fieldPath).split('/')) : null
    }

    /// The link preview standing in for an entry not made yet, which the element is drawn under.
    phantomHolderOf(element) {
        try {
            let scan = element
            while (scan && scan !== document.body && !scan.hasAttribute?.('data-link-phantom')) { scan = scan.parentElement }
            if (scan && scan.hasAttribute && scan.hasAttribute('data-link-phantom')) return scan
        } catch(_) {}
        return null
    }

    /// Show what was just typed, without waiting for the round trip. Re-resolving a document
    /// takes hundreds of milliseconds, and the display used to keep its old value for that whole
    /// window - so the edit looked like it had been ignored, and on a slow document there was
    /// time to retype it. The authoritative value still arrives with the response and overwrites
    /// this.
    ///
    /// A formula is not shown so: what a field displays is the computed result, which only the
    /// backend can produce, so showing the typed source would be a lie that then flickers.
    showTypedValue({ element, node, newValue }) {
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

    /// Make the entry a phantom link preview stands for, with the edit in it, and give the real
    /// path of the edited field - none when the edit is under no phantom or the entry could not
    /// be made.
    ///
    /// The edit travels with the making. Both are one change - a person typed into one field
    /// once - so making the entry and writing what was typed is one file write and one press of
    /// Undo. The ordinary commit still writes the value; finding the file already says it, that
    /// write records no step of its own.
    async materialisePhantomEdit(edit) {
        const { element, node, newValue, phantom: p } = edit
        let realPath = null
        try {
            const meta = JSON.parse(p.getAttribute('data-link-phantom') || '{}')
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
            let asAValue
            try {
                asAValue = this.app.coerceToOverseerValue(node, newValue)
            } catch (_) { asAValue = undefined }
            const options = { position, value: asAValue }
            realPath = (await this._materializePhantomAndComputePath(metaWithTail, options)) || null
            edit.refused = options.refused
            if (!realPath && typeof edit.refused === 'string') return null

            if (DEBUG_MODE) console.debug('[Overseer] Phantom materialized on edit. Computed realPath:', realPath)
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
        } catch(_) {}
        return realPath
    }

    /// A copy of the value written explicitly at a path, if there is one: what a guarded edit
    /// puts back.
    explicitValueSnapshot(path) {
        try {
            if (path && this.app && this.app.currentDocument) {
                const target = this.findNodeByPath(this.app.currentDocument, String(path).split('/'))
                if (target && target.parameters && target.parameters.value !== undefined) {
                    try { return JSON.parse(JSON.stringify(target.parameters.value)) } catch(_) { return target.parameters.value }
                }
            }
        } catch(_) { /* best-effort */ }
        return undefined
    }

    /// Whether an entry just made from a phantom already shows the value typed - what the person
    /// saw, the value at its path, or what its element shows - so that there is nothing left to
    /// write. Nothing is marked either: the entry and the edit were written as part of being
    /// made, so marking the document would leave it looking unsaved and send the whole of it up
    /// to repeat what the file says.
    madeEntryShowsEdit({ madePath, newValue, prevDisplay }) {
        const sameNumber = (a, b) => { a = parseFloat(a); b = parseFloat(b); return !isNaN(a) && !isNaN(b) && Math.abs(a - b) < 1e-9 }
        const targetPathArr = madePath.split('/')
        try {
            // What the person saw; parseFloat tolerates suffixes like ` kg` in the display.
            const prevStr = String(prevDisplay ?? '')
            const newStr = String(newValue ?? '')
            if (prevStr === newStr || sameNumber(prevStr, newStr)) return true

            const nodeAtTarget = this.findNodeByPath(this.app.currentDocument, targetPathArr)
            if (nodeAtTarget) {
                const currentStr = String(this.getNodeValue(nodeAtTarget) ?? '')
                if (currentStr === newStr || sameNumber(currentStr, newStr)) {
                    // Paint it at once so the person sees the value on the new instance.
                    try {
                        // Try to respect numeric formatting (precision, prefix, suffix)
                        let display = String(newStr)
                        try {
                            const pref = String(this.getParameterValue(nodeAtTarget, 'prefix') ?? '')
                            const suf = String(this.getParameterValue(nodeAtTarget, 'suffix') ?? '')
                            const precRaw = this.getParameterValue(nodeAtTarget, 'precision')
                            let body = newStr
                            const asNum = parseFloat(newStr)
                            if (!isNaN(asNum)) {
                                const p = (precRaw === null || precRaw === undefined) ? undefined : parseInt(precRaw, 10)
                                if (!isNaN(p) && p >= 0) body = asNum.toFixed(p)
                                else body = String(asNum)
                            }
                            display = `${pref}${body}${suf}`
                        } catch(_) { /* fallback to raw newStr */ }
                        this.paintMadeField(targetPathArr, display)
                    } catch(_) { /* best-effort paint */ }
                    return true
                }
            }
        } catch(_) {}

        // What its element shows, once its prefix and suffix are taken off.
        try {
            if (this.app && this.app.currentDocument && typeof newValue === 'string') {
                const el = this.scopedOne(`[data-path='${JSON.stringify(targetPathArr)}']`)
                if (el) {
                    const holder = el.querySelector('.field-value, .text-content, .overseer-list-value') || el
                    const shownRaw = holder ? this.textOf(holder) : ''
                    let prefix = '', suffix = ''
                    try {
                        const n = this.findNodeByPath(this.app.currentDocument, targetPathArr)
                        prefix = String(this.getParameterValue(n, 'prefix') ?? '')
                        suffix = String(this.getParameterValue(n, 'suffix') ?? '')
                    } catch(_) {}
                    let shown = String(shownRaw || '')
                    if (prefix && shown.startsWith(prefix)) shown = shown.slice(prefix.length)
                    if (suffix && shown.endsWith(suffix)) shown = shown.slice(0, -suffix.length)
                    shown = shown.trim()
                    const want = String(newValue ?? '')
                    // A field drawn as its `shown` text does not show its value, so what
                    // it shows says nothing about whether the value is already there.
                    let drawnAsShown = false
                    try { drawnAsShown = this.shownText(this.findNodeByPath(this.app.currentDocument, targetPathArr)) !== null } catch(_) {}
                    if (!drawnAsShown && (shown === want || sameNumber(shown, want))) return true
                }
            }
        } catch(_) {}
        return false
    }

    /// Show a text on the element of a field in an entry just made from a phantom, looked for in
    /// its owning list first to avoid touching stale duplicates - which `dropStrays` removes - or,
    /// with no element drawn yet, draw the owning list again.
    paintMadeField(targetPathArr, text, { dropStrays = false } = {}) {
        const selector = `[data-path='${JSON.stringify(targetPathArr)}']`
        let targetEl = null
        try {
            const listPathArr = targetPathArr.slice(0, -2)
            const listEl = this.scopedOne(`[data-path='${JSON.stringify(listPathArr)}']`)
            if (listEl) {
                if (dropStrays) {
                    for (const m of Array.from(this.scopedAll(selector))) {
                        if (!listEl.contains(m)) {
                            try { m.remove() } catch(_) {}
                        }
                    }
                }
                targetEl = listEl.querySelector(selector)
            }
        } catch(_) { /* ignore; fall back to global */ }
        if (!targetEl) targetEl = this.scopedOne(selector)
        if (targetEl) {
            const holder = targetEl.querySelector('.field-value, .text-content, .overseer-list-value') || targetEl
            this.setTextWithIcons(holder, text)
            return true
        }
        // .../WeightRecord__N/field -> the list path
        try { this.rerenderSubtree(this.app.currentDocument, targetPathArr.slice(0, -2)) } catch(_) {}
        return false
    }

    /// Write the edited value into the document at its path, with what a guarded field needs to
    /// be put back. A field with an `on change` and a file is handed its handler with the value,
    /// and the two are written as one change, as an enum's pick is: written apart, they were two
    /// steps to take back, and the handler's write could land before the value's and lose it. A
    /// formula typed in, and an entry just made from a phantom, keep the ordinary way. Returns
    /// whether the handler took the value, which leaves nothing more to do.
    async writeEdit(edit) {
        const { element, node, fieldPath, newValue, isFormula } = edit
        if (fieldPath && this.app && this.app.currentDocument) {
            if (DEBUG_MODE) console.log('🔧 Updating node in main document at path:', fieldPath, 'with value:', newValue)
            // The node the edit was drawn from, at its path in the document in hand; the node
            // the editor holds only when the document has nothing there.
            if (!this.updateNodeValueByPath(this.app.currentDocument, fieldPath, newValue)) {
                if (DEBUG_MODE) console.warn('⚠️ No node at the edited path; updating the drawn node')
                this.updateNodeValue(node, newValue)
            }
            this.markGuardedEdit(edit)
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
        if (isFormula) {
            try {
                if (!node.parameters) node.parameters = {}
                node.parameters["_computed_value"] = { String: edit.prevDisplay }
            } catch (e) {
                // no-op
            }
        }
        if (DEBUG_MODE) console.log('Field updated:', node.name, newValue)

        edit.handled = this.declaresEvent(node, 'change')
        if (edit.handled && this.app && this.app.currentFile && fieldPath
            && !isFormula && !edit.phantom && !edit.madePath) {
            let target = null
            try { target = this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/')) } catch(_) {}
            const value = this.app.coerceToOverseerValue(target || node, newValue)
            try {
                const taken = await this.emitEvent(node, element, 'change', value)
                // Refused, by the handler or for the value itself, and said: neither was written.
                if (taken === false && typeof this._lastSaid === 'string') {
                    this.app.takeBackRefused([{ path: fieldPath, newValue: value, held: edit.held }], this._lastSaid)
                }
            } catch (e) {
                edit.unsent = this.takeBackUnpressed([{ path: fieldPath, newValue: value, held: edit.held }], e)
                edit.signedOut = !!(e && e.signedOut)
            }
            return true
        }
        return false
    }

    /// Values that went with a press which failed: unless the press was written, they were not
    /// either, so they are taken off the page and why is said. Answers what was said, or null.
    takeBackUnpressed(changes, error) {
        if (error && error.written) return null
        const said = notSaved((error && error.cause) || error)
        this.app.takeBackRefused(changes, said)
        return said
    }

    /// A guarded edit marks its node so the serializer can drop the change, or put back the
    /// explicit value there was before it.
    markGuardedEdit({ element, node, fieldPath, snapshot }) {
        try {
            const mode = this.getEffectiveMutableMode(node, element)
            const wasGuarded = (element && element.getAttribute && element.getAttribute('data-guarded-edit') === '1') || mode === 'guarded'
            if (!wasGuarded) return
            const target = this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/'))
            if (target) {
                if (!target.parameters) target.parameters = {}
                target.parameters._guarded_edit = { Boolean: true }
                if (snapshot === undefined) {
                    // No explicit value existed prior; this override is new in-session -> allow serializer to drop it
                    target.parameters._guarded_was_new_override = { Boolean: true }
                } else {
                    // Preserve the original explicit value to restore during serialization
                    try { target.parameters._guarded_original_value = JSON.parse(JSON.stringify(snapshot)) } catch(_) { target.parameters._guarded_original_value = snapshot }
                }
            }
            try { element.removeAttribute('data-guarded-edit') } catch(_) {}
        } catch(_) { /* best-effort */ }
    }

    /// Mark the document modified and reevaluate it - selectively, by the edited field's path,
    /// when there is one. Returns whether the field's `change` is to be left untold: after a
    /// successful selective update it is, which keeps a chart from redrawing - unless the field
    /// has a handler of its own, which is then asked for after the value is in.
    async refreshAfterEdit(edit) {
        const { fieldPath, oldValue, newValue, handled, madePath, held } = edit
        if (this.app && this.app.markDocumentModified) {
            this.app.markDocumentModified()
        }
        if (!(this.app && this.app.reevaluateDocumentSelective)) return false
        if (!fieldPath) {
            if (DEBUG_MODE) console.warn('No field path available, falling back to full update')
            await this.app.reevaluateDocumentSelective([])
            return false
        }
        if (DEBUG_MODE) console.log('🔄 Triggering selective update for field:', fieldPath)
        // Pass the old and new values to help selective update system
        const updateResult = await this.app.reevaluateDocumentSelective([fieldPath], [{
            path: fieldPath,
            oldValue: oldValue,
            newValue: newValue,
            held
        }])
        // Taken back and said by then, and nothing changed for a handler to be told of.
        if (updateResult && updateResult.refused) {
            if (updateResult.unsent) {
                edit.unsent = updateResult.refused
                edit.signedOut = updateResult.signedOut
            }
            return true
        }
        const skipElementEvent = !!(updateResult && updateResult.success && !handled)
        if (skipElementEvent && DEBUG_MODE) {
            console.log(updateResult.domOnly
                ? '🎯 Skipping element event for DOM-only update (prevents chart refresh)'
                : '🎯 Skipping element event for successful selective backend update (prevents chart refresh)')
        }
        // If we just materialized a phantom, ensure the correct instance element reflects the new value immediately
        if (madePath) {
            try {
                const painted = this.paintMadeField(madePath.split('/'), (newValue == null) ? '' : String(newValue), { dropStrays: true })
                if (DEBUG_MODE) console.debug(painted
                    ? `[Overseer] Painted materialized field at ${madePath}`
                    : `[Overseer] No DOM element yet for ${madePath} — refreshing list subtree again`)
            } catch(_) {}
        }
        return skipElementEvent
    }

    /// Tell the field's `change`, and bubble it to the nearest link proxy holding the field.
    async emitEditChange({ element, node }) {
        try { await this.emitEvent(node, element, 'change') } catch(_) {}
        try {
            let p = element
            while (p && p !== document.body && !p.hasAttribute?.('data-link-proxy')) { p = p.parentElement }
            if (p && p.dataset && p.dataset.path) { await this.emitEvent(node, p, 'change') }
        } catch(_) {}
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
}
