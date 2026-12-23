import { DEBUG_MODE, refusalIn, failureIn, wentUnanswered, keyFieldOf, keyTextOf, escapeKey } from './shared.js'

/// How long a press runs before what was pressed is marked as working.
const WORKING_AFTER_MS = 300

// Events sent to the server for a node, one at a time.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class EventMethods {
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
            if (!realPath) return typeof options.refused === 'string' ? { refused: options.refused } : null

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

    /// The path a write leaves the page with: each entry of a keyed list named by its key,
    /// `Items/[parser]/body`, where the page names it by its place, `Items/Item__2/body`.
    ///
    /// The server finds the path in the file as the file is when the write arrives, and the page
    /// may be behind it - it does not catch up while a field is open for editing. A place is
    /// another entry once something before it has been added or taken away elsewhere, and a
    /// comment typed meanwhile was written over the comment of the item next to it. A key is the
    /// same entry wherever it now stands, and none at all once it has gone, so such a write is
    /// refused rather than landing on another.
    ///
    /// An entry keeps its name when it has one of its own, and its place when its key cannot be
    /// told for certain: no key or one shared with another entry, a key the page holds only as a
    /// number it cannot write back as the file does, or the key field itself being written - the
    /// page holds the new key by then, and the file the old one.
    pathToSend(path) {
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc) || !Array.isArray(path) || path.includes('<phantom>')) return path
        const target = this.findNodeByPath(doc, path)
        const out = path.slice()
        let parent = this.findNodeByPath(doc, path.slice(0, 1))
        for (let i = 1; i < path.length && parent; i++) {
            const node = this.findNodeByPath(doc, path.slice(0, i + 1))
            const keyField = String(parent.node_type || parent.type || '').toLowerCase() === 'list'
                ? this.getParameterValue(parent, 'key') : null
            // Only an entry named by its place: one written with a name of its own keeps it.
            if (node && keyField && /__\d+$/.test(String(path[i]))) {
                const field = keyFieldOf(node, String(keyField))
                const key = field && field !== target ? keyTextOf(field) : null
                const shared = key !== null && (parent.children || [])
                    .some((other) => other !== node && keyTextOf(keyFieldOf(other, String(keyField))) === key)
                if (key !== null && !shared) out[i] = `[${escapeKey(key)}]`
            }
            parent = node
        }
        return out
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
     *
     * `how`, when given, is how it was pressed - `{ newTab: true }` for a middle click or a
     * Ctrl+click - and goes with the press to the operations it calls; see `runCalls`.
     */
    async emitEvent(node, element, eventName, withValue, how) {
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
            return this._runEventExclusively(node, element, eventName, path, null, null, withValue, how)
        }
        // Held behind something already in flight, so the document is about to change under
        // this path. Remember what it points at now, while that is still true.
        const anchor = this._anchorForPath(path)
        return this._runEventExclusively(node, element, eventName, path, anchor, busy, withValue, how)
    }

    async _runEventExclusively(node, element, eventName, path, anchor, busy, withValue, how) {
        let release
        this._eventInFlight = new Promise((resolve) => { release = resolve })
        const working = this._showWorking(element)
        try {
            if (busy) {
                try { await busy } catch (_) { /* its failure is not this event's business */ }
                if (anchor) {
                    const fresh = this._pathFromAnchor(anchor)
                    if (!fresh) {
                        console.warn('[Overseer] dropping an event whose target is gone', anchor)
                        return false
                    }
                    path = fresh
                }
            }
            return await this._emitEventNow(node, element, eventName, path, withValue, how)
        } finally {
            working()
            this._eventInFlight = null
            release()
        }
    }

    /// Mark what was pressed as working while its press is under way, and give back what takes
    /// the mark away. A press on a large document can take seconds, and a button that looks as it
    /// did before it was pressed reads as one that did nothing. Only once the press has taken a
    /// moment, so a quick one does not flicker; a press waiting behind another is under way too.
    _showWorking(element) {
        if (!element || !element.classList) return () => {}
        // Counted, since the same button pressed twice has two presses under way, and the first
        // to be answered must not take the mark off the second.
        let marked = false
        const timer = setTimeout(() => {
            marked = true
            element._ovWorking = (element._ovWorking || 0) + 1
            element.classList.add('is-working')
            element.setAttribute('aria-busy', 'true')
        }, WORKING_AFTER_MS)
        return () => {
            clearTimeout(timer)
            if (!marked) return
            element._ovWorking -= 1
            if (element._ovWorking > 0) return
            element.classList.remove('is-working')
            element.removeAttribute('aria-busy')
        }
    }

    async _emitEventNow(node, element, eventName, pathOverride, withValue, how) {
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
            if (made && typeof made.refused === 'string') {
                this.sayRefused(element, made.refused)
                return false
            }
            if (made && made.path) path = made.path
            if (made && made.ran) {
                this.emptyTextboxes(Array.isArray(made.answer?.emptied) ? made.answer.emptied : [])
                this.openFieldForEditing(made.answer?.start_editing)
                this.applyFolds(made.answer?.folds)
                this.applyNarrowings(made.answer?.narrowings)
                this.runCalls(made.answer?.calls, how)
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
        // The first thing the backend said no with, for the person if the press comes to nothing:
        // the long way, tried after it, fails the same way and says less.
        let failed = null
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
            // By its keys, which still name the same entries in a file the page is behind.
            const sent = this.app.currentFile ? this.pathToSend(path) : path
            const asAnInstruction = this.app.currentFile
                ? {
                    path: this.app.currentFile,
                    ...this.app.showing?.(),
                    node_path: sent,
                    nodePath: sent,
                    event_name: eventName,
                    eventName,
                    typed: this.typedText(),
                    // By the path as it is now, which a queued event has just found again.
                    ...(withValue !== undefined ? { writing: [{ node_path: sent, value: withValue }] } : {})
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
                            // long way would only ask it again. Nor when nobody answered: the
                            // press may have been done and only its answer lost.
                            if (refusalIn(e) !== null || wentUnanswered(e)) throw e
                            if (DEBUG_MODE) console.warn('[Overseer] the press was refused', e)
                            failed = failed ?? e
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
                    }).catch((e) => {
                        failed = failed ?? e
                        return null
                    })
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
                    this.runCalls(toCall, how)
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
                    failed = failed ?? e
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
                // Not taken, for a caller that has something to give back - see `writeMarkdownText`.
                return false
            }
            try { console.warn('[Overseer] the press failed', failed ?? err, { eventName, path }) } catch(_) {}
            // Said beside it as a refusal is, or the press looks as though it never registered.
            this.sayFailed(element, failureIn(failed ?? err))
            // For a caller whose value went with the press - see `takeBackUnpressed`.
            if (err && typeof err === 'object') {
                err.written = writtenAsAnInstruction
                err.cause = err.cause ?? failed ?? undefined
            }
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
            this.runCalls(toCall, how)
        } else {
            // Backend returned a status/boolean or unexpected shape; keep current document
            if (DEBUG_MODE) console.warn('[Overseer] emitEvent returned non-document value; preserving current document:', updated)
            // As a safety net, re-render the existing document if needed
            try { this.app.renderer.renderDocument(this.app.currentDocument) } catch (_) {}
        }
    // Reschedule timers based on the new document state
    }
}
