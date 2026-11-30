import {
    DEBUG_MODE, audioTime, SOUND_REQUESTED, SOUND_STOPS_AT, SOUND_BITS_PER_SECOND, megabytes,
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
}
