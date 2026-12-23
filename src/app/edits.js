// Sending a change to the file and taking in what comes back, saving what is left to save, and
// taking the last change back.
import { profileMark, now } from '../profile.js'
import { plainOf } from '../renderer.js'
import { wholeTabsIn } from '../tab_stubs.js'
import { kindOf, notSaved, refusalIn, wentUnanswered } from '../renderer/shared.js'
import { DEBUG_MODE } from './shared.js'

export class EditMethods {
    /// The node of the document in hand at a drawn path joined with `/`, as the page's edits name
    /// it - see `OverseerRenderer.findNodeByPath`.
    nodeAtDrawnPath(fieldPath) {
        if (!this.renderer || !this.currentDocument || fieldPath == null) return null
        return this.renderer.findNodeByPath(this.currentDocument, String(fieldPath).split('/'))
    }

    // Coerce a plain JS value/string to an OverseerValue based on node_type when possible
    coerceToOverseerValue(node, raw) {
        const asString = (v) => (v == null) ? '' : String(v)
        const t = kindOf(node)
        if (typeof raw === 'object' && raw !== null && (raw.Integer!=null || raw.Float!=null || raw.Boolean!=null || raw.String!=null || raw.Null!==undefined || raw.Timestamp!=null || raw.Date!=null || raw.Formula!=null)) {
            return raw // Already shaped
        }
        if (raw == null || (typeof raw === 'string' && raw.trim() === '')) {
            // Emptied, a field of text holds empty text, as its template's default does - Null
            // reached the file as `- flags = null` once a tag field's last chip was taken off.
            return ['string', 'text', 'textbox', 'tags', 'enum'].includes(t) ? { String: '' } : { Null: null }
        }
        // Typed `$(...)` is a formula in a field of any type, as the local apply in updates.js
        // reads it. Coerced by type, an int's would fall through to a quoted string in the file.
        if (typeof raw === 'string') {
            const formula = raw.match(/^\s*\$\(([\s\S]*)\)\s*$/)
            if (formula) return { Formula: formula[1] }
        }
        if (t === 'int') {
            const n = parseInt(asString(raw), 10)
            if (!Number.isNaN(n)) return { Integer: n }
        }
        if (t === 'float') {
            const n = parseFloat(asString(raw))
            if (!Number.isNaN(n)) return { Float: n }
        }
        if (t === 'bool' || t === 'boolean') {
            if (raw === true || raw === false) return { Boolean: !!raw }
            const s = asString(raw).toLowerCase()
            if (s === 'true' || s === 'false') return { Boolean: s === 'true' }
        }
        // Default to String
        return { String: asString(raw) }
    }

    /**
     * Compare two values for equality
     */
    valuesEqual(val1, val2) {
        if (val1 === val2) return true
        // The server sends the four plain kinds bare and the page tags what it makes itself, so
        // `5` and `{Integer: 5}` are one value.
        const plain = (v) => { const p = plainOf(v); return p !== undefined ? p : v }
        const a = plain(val1), b = plain(val2)
        if (a === b) return true
        if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false
        return JSON.stringify(a) === JSON.stringify(b)
    }

    /**
     * True when a response belonging to `ticket` is no longer the newest one issued.
     *
     * Re-evaluating a document takes long enough that a person can edit again before the
     * answer comes back, and that answer describes the document as it was when the request
     * was sent. Adopting it discards everything typed since - silently, because the display
     * simply reverts. Responses are therefore ticketed, and a superseded one is dropped: the
     * request that overtook it was sent from a document that already includes those edits.
     */
    _isSupersededReevaluation(ticket) {
        return ticket !== this._reevaluationTicket
    }

    async reevaluateDocumentSelective(changedFieldPaths = [], fieldChanges = []) {
        // Timed here rather than at each return: the function leaves through a dozen
        // branches, and the one taken is exactly what a slow interaction needs to reveal.
        const profileTotalStart = now()
        try {
            return await this._reevaluateDocumentSelective(changedFieldPaths, fieldChanges)
        } finally {
            profileMark('TOTAL', profileTotalStart)
        }
    }

    async _reevaluateDocumentSelective(changedFieldPaths = [], fieldChanges = []) {
        if (!this.currentDocument) return { domOnly: false }

        // Taken outside the `try`, because the fallback in its `catch` drops a superseded
        // answer by the same ticket.
        this._reevaluationTicket = (this._reevaluationTicket || 0) + 1
        const reevaluationTicket = this._reevaluationTicket
        // Why the change itself was not written, when that was no refusal.
        let unwritten = null
        const giveBack = () => {
            const said = notSaved(unwritten)
            this.takeBackRefused(fieldChanges, said)
            return { domOnly: false, success: false, refused: said, unsent: true, signedOut: unwritten.signedOut === true }
        }

        try {
            // SAFEGUARD: Ensure any parameter-scoped paths (e.g. ".../label", ".../foo") also include the owning
            // node base path so that dependency cascades keyed on the node's value parameter are not skipped.
            // This became necessary after discovering that editing a node's label (with an unnamed transparent
            // wrapper ancestor) failed to trigger recomputation of sibling formulas (C, total) because only
            // "A/label" was present; the backend dependency graph tracks dependencies for "A/value" (and we
            // expand to /value) but never sees the bare base path if no direct value edit occurred. Adding the
            // base path here keeps the cascade consistent with true value edits without mutating user intent.
            try {
                const augmented = new Set(changedFieldPaths)
                for (const p of changedFieldPaths) {
                    if (!p) continue
                    // Ignore already base paths (no slash or last segment empty)
                    if (!p.includes('/')) continue
                    const parts = p.split('/').filter(seg => seg.length > 0)
                    if (parts.length < 2) continue
                    const last = parts[parts.length - 1]
                    // Heuristic: treat typical parameter names (label, header, value) OR any that match a known param on the node
                    // We'll conservatively add the base for any path whose last segment is NOT an instance suffix (like __1)
                    if (/^__\d+$/.test(last)) continue
                    const base = parts.slice(0, -1).join('/')
                    // Avoid adding if base already in set
                    if (!augmented.has(base)) {
                        augmented.add(base)
                    }
                }
                if (augmented.size !== changedFieldPaths.length) changedFieldPaths = Array.from(augmented)
            } catch (_) { /* the paths go as they came */ }

            // Eagerly apply user edits directly to the in-memory document so any backend (or test stub)
            // operating on the serialized form sees the fresh values even if later preservation logic
            // attempts to restore prior state. This guards against cases where stale values survive
            // into the selective recompute (observed in aggregate test where B edit was not reflected).
            try {
                for (const ch of fieldChanges || []) {
                    if (!ch || !ch.path) continue
                    const n = this.nodeAtDrawnPath(ch.path)
                    if (n) {
                        const ov = this.coerceToOverseerValue(n, ch.newValue)
                        if (!n.parameters) n.parameters = {}
                        // If existing value is a Formula and incoming change is a primitive (number/string), treat as computed update
                        const existingVal = n.parameters.value
                        const isFormula = (v) => v && typeof v === 'object' && v.Formula
                        const isPrimitiveUpdate = ov && typeof ov === 'object' && (('Integer' in ov) || ('Float' in ov) || ('String' in ov) || ('Boolean' in ov))
                        if (isFormula(existingVal) && isPrimitiveUpdate && !ch._allowFormulaOverwrite) {
                            n.parameters._computed_value = ov
                        } else {
                            n.parameters.value = ov
                        }
                    }
                }
            } catch(_) { /* non-fatal eager apply */ }

            // Cache recent user edits (even when the DOM update is pure) for merge-on-resolve
            try {
                const now = Date.now()
                for (const ch of (fieldChanges || [])) {
                    if (!ch || !ch.path) continue
                    this._pendingUserEdits.set(ch.path, { value: ch.newValue, ts: now })
                }
            } catch(_) {}

            const profileStart = (typeof performance !== 'undefined' ? performance.now() : Date.now())
            let profileAt = profileStart

            // The document's text, for the ways that send it - never the document itself.
            //
            // Uploading the document to have it serialized measured ~5.5 s for 10.5 MB, and
            // needed every node to carry where it came from in the text. The text is ~250 KB,
            // and the backend hands it back with each resolve; when it is not in hand, the
            // file has it - see `textToWorkFrom`.
            //
            // Worked out only by the ways that send it. A change sent as an instruction sends no
            // text, and the answer to the last one named the text rather than carrying it, so
            // working it out first would fetch it on every edit, for nothing.
            let content = null
            const contentNow = async () => {
                if (typeof content === 'string') return content
                content = await this.textToWorkFrom()
                if (typeof content !== 'string') throw new Error('no text to work the change out from')
                profileAt = profileMark('  document text', profileAt)
                return content
            }
            // Parse + resolve + evaluate on backend with selective updates
            // Build a map of changed field values (as OverseerValue-shaped objects) to send to backend
            const changedValuesMap = (() => {
                const map = {}
                try {
                    for (const ch of fieldChanges || []) {
                        if (!ch || !ch.path) continue
                        // A value the resolver worked out, noted so the page can repaint it.
                        // Writing it would put a computed number where the formula is.
                        if (ch._aggregateSynthetic) continue
                        // Find node to know its type, then coerce value
                        const n = this.nodeAtDrawnPath(ch.path)
                        if (n) {
                            map[ch.path] = this.coerceToOverseerValue(n, ch.newValue)
                        }
                    }
                } catch(_) {}
                return map
            })()
            // Say what changed, rather than sending the document that changed.
            //
            // The whole document used to go up on every edit and come back written over the
            // file, so anything that had written in between - the bot recording a meal, another
            // tab - was gone without a word. Naming the field and the value instead means the
            // change is applied to whatever the file says at that moment, which is how the bot
            // has always written and why it cannot lose somebody else's work.
            //
            // However many fields the change names, as one instruction. A change that rewrites
            // two fields together is still one change: writing them one after another would
            // make two file writes and two steps to take back for something typed once.
            //
            // Counted from what the person actually changed, not from `changedFieldPaths`: that
            // gains the fields the change cascades into as it goes, and those are worked out by
            // the resolver rather than written.
            //
            // None named is a different thing and still goes the old way. Those calls are not
            // writes - something asked for the derived values to be worked out again - so there
            // is nothing to name.
            //
            // Each value names its path once. The door takes `node_path` or `nodePath` for it,
            // and a message holding both is refused as a duplicate field - which is what every
            // field edit did for a while, falling back to sending the whole text, saving the whole
            // document, and coming back without the order of any sorted list on the page.
            const named = Object.keys(changedValuesMap)
            const instruction = (this.currentFile && named.length >= 1)
                ? {
                    path: this.currentFile,
                    ...this.showing(),
                    // By their keys, which still name the same entries in a file the page is
                    // behind - see `pathToSend`.
                    values: named.map((path) => ({
                        node_path: this.renderer.pathToSend(path.split('/').filter(Boolean)),
                        value: changedValuesMap[path]
                    }))
                }
                : null
            // The backend keeps the document it last produced, so it can describe the edit
            // against it - a couple of nodes instead of the ~14 MB the whole document costs to
            // move and to rebuild. It answers with the document when that is not the one this
            // page shows - something else wrote since, see `showing` - or when it has none.
            let update = null
            let refused = null
            if (instruction) {
                this._writingByInstruction = (this._writingByInstruction || 0) + 1
                try {
                    update = await this.ask('write_overseer_values', instruction).catch((e) => {
                        // Said no to for what it writes - a key another entry holds, a word in a
                        // number. Going on from the text would put the same value in it, and
                        // the save after that would write what was just refused.
                        refused = refusalIn(e)
                        if (refused === null) unwritten = e || new Error('')
                        // Swallowing this is what let a whole class of trouble look like a
                        // backend fault: the page falls back to sending the document, shows the
                        // new value, and nothing is written. Say so at least.
                        if (DEBUG_MODE) console.warn('[Overseer] the write was refused', e)
                        return null
                    })
                } finally {
                    this._writingByInstruction -= 1
                }
                if (refused !== null) {
                    this.takeBackRefused(fieldChanges, refused)
                    return { domOnly: false, success: false, refused }
                }
                // Nobody answered. The text does not hold the change, so going on from it would
                // save the document without what was typed and call it saved. If the change was
                // written and only its answer lost, the file's new version is heard of and
                // caught up with.
                if (wentUnanswered(unwritten)) return giveBack()
            } else {
                update = await this.ask('parse_overseer_content_selective_update', { content: await contentNow(), changedFields: changedFieldPaths, changedFieldValues: changedValuesMap }).catch(() => null)
            }
            if (instruction && update) {
                this.alreadyWritten(update)
            }
            if (update && Array.isArray(update.changes)) {
                profileAt = profileMark(`resolve (${update.changes.length} changes)`, profileAt)
                if (this._isSupersededReevaluation(reevaluationTicket)) {
                    this.passedOver()
                    return { domOnly: false, success: false, superseded: true }
                }
                // Only an answer that is shown says what text the page shows.
                this.tookTheText(update)
                const touched = this.applyDocumentChanges(this.currentDocument, update.changes)
                profileAt = profileMark('  apply changes', profileAt)
                try {
                    this.renderer.repaintNodes(touched, this.currentDocument)
                } catch (e) {
                    console.error('Render error (repaint):', e)
                    try { this.renderer.renderDocument(this.currentDocument) } catch(_) {}
                }
                profileMark('  repaint', profileAt)
                return { domOnly: false, success: true }
            }

            // No baseline: the whole document is the answer. It is taken whole and drawn again -
            // see `drawWhole`.
            const answer = (update && Array.isArray(update.nodes))
                ? update
                : await this.ask('parse_overseer_content_selective_with_text', { content: await contentNow(), changedFields: changedFieldPaths, changedFieldValues: changedValuesMap })
            profileAt = profileMark('resolve (backend round trip)', profileAt)
            // Checked before anything is taken from it: an empty answer must leave the text the
            // page works from as it was, for the fallback below.
            if (!answer || !Array.isArray(answer.nodes)) throw new Error('the answer held no document')
            // Another edit was made while this was in flight, and a newer request already
            // carries it. This answer describes the document as it was before that edit, so
            // adopting it would silently undo it.
            if (this._isSupersededReevaluation(reevaluationTicket)) {
                if (instruction) this.passedOver()
                return { domOnly: false, success: false, superseded: true }
            }
            this.drawWhole(answer)
            profileMark('render', profileAt)
            return { domOnly: false, success: true }
        } catch (error) {
            // If selective update fails, fall back to full reevaluation
            console.warn('Selective reevaluation failed, falling back to a full one:', error)
            // The full one works from the file, which was not given the change either.
            if (unwritten) return giveBack()
            // Fallback: do full resolution without selective DOM updates
            try {
                // From the text, which is what the file holds when nothing else is in hand: the
                // change that failed is not in it, and the page shows what is.
                const content = await this.textToWorkFrom()
                if (typeof content !== 'string') throw new Error('no text to work the document out from')
                const wholeTabs = wholeTabsIn(this.currentDocument)
                const resolved = await this.ask('parse_overseer_content', { content, path: this.currentFile, whole_tabs: wholeTabs, wholeTabs })
                this._currentText = content
                this._textVersion = null
                if (this._isSupersededReevaluation(reevaluationTicket)) {
                    return { domOnly: false, success: false, superseded: true }
                }
                this._applyResolvedDocumentWithFormulaPreservation(resolved)
                try { this.renderer.renderDocument(this.currentDocument) } catch (e) { console.error('Render error (fallback full update):', e); this.showError('Render error', e) }
                return { domOnly: false, success: true }
            } catch (fallbackError) {
                console.error('Fallback update also failed:', fallbackError)
                return { domOnly: false, success: false }
            }
        }
    }

    /// Values the file was not given, taken off the page again: each field goes back to what it
    /// held, and why is said beside it. `held` in a change is what the field's node held before
    /// the edit; without it the old value is all there is to go by. A field given something else
    /// since keeps that, which has a write of its own.
    takeBackRefused(changes, said) {
        const back = []
        for (const ch of changes || []) {
            const node = ch && ch.path ? this.nodeAtDrawnPath(ch.path) : null
            if (!node || !node.parameters) continue
            const p = node.parameters
            const typed = this.coerceToOverseerValue(node, ch.newValue)
            if (!this.valuesEqual(p.value, typed) && !this.valuesEqual(p._computed_value, typed)) continue
            const held = ch.held || { value: this.coerceToOverseerValue(node, ch.oldValue) }
            for (const [name, value] of [['value', held.value], ['_computed_value', held.computed]]) {
                if (value === undefined) delete p[name]
                else p[name] = value
            }
            this._pendingUserEdits.delete(ch.path)
            back.push({ node, path: ch.path })
        }
        // The save the edit asked for has nothing to write.
        this.alreadyWritten(null)
        if (back.length === 0) return
        try {
            this.renderer.repaintNodes(back.map((b) => b.node), this.currentDocument)
        } catch (e) {
            console.error('Render error (refused edit):', e)
            try { this.renderer.renderDocument(this.currentDocument) } catch (_) {}
        }
        this.renderer.sayRefused(this.renderer.drawnElementAt(back[0].path.split('/'), null), said)
    }

    /// Something changed. `atOnce` for a change that is one thing a person did.
    ///
    /// Typing is a stream and wants collecting: a word should be one step to take back, not
    /// eight. A press is a single act, and waiting after one only risks it being swept into the
    /// same step as whatever gets typed next - which is what made undo look as though it took
    /// back two changes at a time.
    markDocumentModified(atOnce = false) {
        if (!this.isDocumentModified) {
            this.isDocumentModified = true
            this.updateTitle()
        }
        this.saveSoon(atOnce)
    }

    /// Write what has changed, shortly.
    ///
    /// Open, edit, save was right when a document was a local file and this app was the only way
    /// in. The server owns them now, they are reached from a browser and from a bot, and a
    /// change that is not written is one that is going to be lost - to a forgotten Save, or to
    /// the bot writing over it. So every change writes itself, and the Save button is only there
    /// for reassurance.
    ///
    /// Put here rather than in either backend because there are two of them - the desktop app's
    /// commands and the server's dispatcher - and one of anything is better than two that can
    /// disagree. It also means the write goes through the save path that already knows to keep
    /// the viewer's own fields out of the file.
    ///
    /// Waited on briefly, because typing into a field marks the document changed on every
    /// keystroke and a write per keystroke would be absurd. A press lands within the blink.
    saveSoon(atOnce = false) {
        if (!this.currentFile || this._autosave === false) return
        clearTimeout(this._saveSoonTimer)
        this._saveSoonTimer = setTimeout(() => {
            // A change already on its way to being written is not one to send the document
            // for. The field handler marks the document changed and only then asks for the
            // write, so this timer is running while that write is in flight - and firing it
            // sends the text as it was *before* the edit. On a small document the write
            // answers well inside the wait and calls the save off; on a large one it does not,
            // and whichever landed second won. That is an edit that applies on screen, takes a
            // second doing it, and is gone after a refresh.
            if (this._writingByInstruction) { this.saveSoon(); return }
            // A save already running is left to finish; whatever came after it marks the
            // document again and asks for another.
            if (this._saving) { this.saveSoon(); return }
            this._saving = true
            Promise.resolve(this.saveFile())
                .catch((e) => {
                    // Refusals are the interesting case - somebody else wrote - and `saveFile`
                    // has already said so on the status bar.
                    if (DEBUG_MODE) console.warn('[Overseer] autosave did not go through', e)
                })
                .finally(() => { this._saving = false })
        }, atOnce ? 0 : 400)
    }

    /// Take back the last change to this document, and say what happened.
    ///
    /// Not the browser's undo and not a stack of edits held here: the backend keeps what the
    /// document said before each write, and taking one back is putting that text back. So it
    /// takes back whatever wrote last - a press here, or the bot recording a meal - which is
    /// the honest thing for a document two things are writing to, and the reason this says what
    /// it did rather than quietly changing the page.
    async undoLastChange() {
        if (!this.currentFile) {
            this.setStatus('No document open', '', 'warning')
            return
        }
        // What the person looking has set, which the file does not hold and the reload below
        // would otherwise drop. See `collectViewerValues`.
        const viewers = this.collectViewerValues(this.currentDocument)
        try {
            const outcome = await this.ask('undo_overseer_file', { path: this.currentFile })
            await this.rereadFromDisk()
            if (this.restoreViewerValues(this.currentDocument, viewers) > 0) {
                // Drawn again with them. The text just read from the file is kept: it does not
                // hold these, but the file never does, and a change goes to the backend as an
                // instruction - the document is not sent to be serialized.
                try { this.renderer.renderDocument(this.currentDocument) } catch (_) { /* best-effort */ }
            }
            const left = outcome && typeof outcome.steps_left === 'number'
                ? ` (${outcome.steps_left} more to take back)`
                : ''
            this.setStatus(`Took back the last change${left}`, this.currentFile, 'info')
        } catch (error) {
            // Nothing to take back is the ordinary case, not a failure worth alarming about.
            const said = String(error && error.message ? error.message : error)
            const nothing = said.includes('nothing to take back')
            this.setStatus(nothing ? 'Nothing left to take back' : `Could not undo: ${said}`,
                           this.currentFile, nothing ? 'info' : 'error')
        }
    }
}
