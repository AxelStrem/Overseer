// Catching up with a file something else wrote, and reading the document again whole.
import { versionOf } from '../text_version.js'
import { isUnattended, sayPaused } from '../presence.js'
import { DEBUG_MODE } from './shared.js'

// How long a catch-up waits when it is a touch that ends the page's being unattended: drawn between
// a press and its release, it could take the button away from under the press. The press's own write
// goes first then, and the catch-up waits for it.
const AFTER_A_TOUCH = 300

export class FollowingMethods {
    /// The text this page is showing, named for a change it sends: the answer is applied to what
    /// the page holds by child index, so the backend has to describe it against that and not
    /// against whatever the file says by now - the bot may have written since. Both spellings,
    /// as every other argument a command takes; none at all when the page has neither the text
    /// nor its version, and the change is described as it always was. What its mounts read goes
    /// with it the same way, for a change made since to a file it mounts.
    showing() {
        let version = this._textVersion
        if (!version && typeof this._currentText === 'string') {
            if (this._versionOfText?.text !== this._currentText) {
                this._versionOfText = { text: this._currentText, version: versionOf(this._currentText) }
            }
            version = this._versionOfText.version
        }
        const shown = version ? { shown_version: version, shownVersion: version } : {}
        if (version && this._readFromShown) {
            shown.shown_read_from = this._readFromShown
            shown.shownReadFrom = this._readFromShown
        }
        return shown
    }

    /// The file is now `version`: told by the server each time something writes it - the bot, a
    /// backup, this page itself - and once as the page starts listening. See `watch` and the
    /// bridge.
    ///
    /// The page's own write is told back to it too, and is recognised by the version its answer
    /// gave; anything else is caught up with once nothing here is part-way through - see
    /// `catchUpSoon`.
    heardTheFile(version) {
        if (!this.currentFile || typeof version !== 'string' || !version) return
        this._fileHeardAt = version
        if (isUnattended()) this._sourceHeldBack = true
        else this.fileMovedForTheSource(version)
        if (!this.behindTheFile()) return
        this.catchUpSoon()
    }

    /// The files the document mounts now say `readFrom`: told just before the file's version, by
    /// a server that knows which files those are - see `watch`. The first this page hears is what
    /// it was shown, since it is said as the document was last worked out: the document opened a
    /// moment ago. From then on what it was shown is what its answers say, in `tookTheText`, and a
    /// difference is caught up with - the bot added a food to the catalogue a tracker mounts.
    heardItReads(readFrom) {
        if (!this.currentFile || typeof readFrom !== 'string' || !readFrom) return
        this._readFromHeard = readFrom
        if (!this._readFromShown) this._readFromShown = readFrom
        if (this.behindTheFile()) this.catchUpSoon()
    }

    /// Whether what this page shows is behind what it last heard: the file, or what it mounts.
    behindTheFile() {
        if (this._passedOver) return true
        if (this._fileHeardAt && this._fileHeardAt !== this.fileVersion()) return true
        return !!(this._readFromHeard && this._readFromShown && this._readFromHeard !== this._readFromShown)
    }

    /// A written change's answer was let go because something newer was asked meanwhile. The
    /// newer answer usually brings what it said; when that one is refused or lost, nothing does,
    /// and the version of the file alone would not show it - so it is caught up with, unless an
    /// answer is taken first.
    passedOver() {
        this._passedOver = true
        this.catchUpSoon()
    }

    /// Whether something here is part-way through and must not be drawn over: a change on its way
    /// to the file, a field open for editing, or something being dragged. Its own answer brings
    /// what else was written, so catching up waits for it - and finds, more often than not, there
    /// is nothing left to do.
    busyForCatchingUp() {
        if (this._writingByInstruction > 0 || this._saving || this._rereading || this.isDocumentModified) return true
        if (this.renderer && (this.renderer._entryDrag || this.renderer._timelineDrag || this.renderer._canvasDrag)) return true
        const shown = this.renderer && this.renderer.contentDisplay
        return !!(shown && shown.querySelector('.field-editor, .markdown-editor-container, .tag-picker'))
    }

    /// Catch up with the file once nothing is in the way, asked again until then. However many
    /// writes are heard meanwhile, it is one catch-up, to the last.
    ///
    /// Not while nobody uses the page: a tab left open all day would otherwise have the server work
    /// the document out again for every write it hears, for nobody to see. It is left behind, and
    /// catches up when somebody is there - see `somebodyIsBack`.
    catchUpSoon(wait = 0) {
        if (this._catchingUp || this._catchUpTimer || this.heldBack()) return
        this._catchUpTimer = setTimeout(() => {
            this._catchUpTimer = null
            if (!this.currentFile || !this.behindTheFile() || this.heldBack()) return
            if (this.busyForCatchingUp()) { this.catchUpSoon(300); return }
            this._catchingUp = true
            let failed = false
            const readFrom = this._readFromHeard
            Promise.resolve(this.catchUp())
                .then((took) => {
                    this._catchUpFailures = 0
                    // Caught up, and still not what was heard: the server names what the mounts
                    // read in some other way than the watch does. Asking again would get the same
                    // answer, as often as the page can ask.
                    if (took && readFrom && this._readFromHeard === readFrom) this._readFromShown = readFrom
                })
                .catch((e) => {
                    failed = true
                    this._catchUpFailures = (this._catchUpFailures || 0) + 1
                    if (DEBUG_MODE) console.warn('[Overseer] could not catch up', e)
                })
                .finally(() => {
                    this._catchingUp = false
                    // Written again while this was on its way, or dropped for something begun
                    // meanwhile - or refused, and asked again less and less often.
                    const wait = failed ? Math.min(60000, 1000 * 2 ** this._catchUpFailures) : 300
                    if (this.behindTheFile()) this.catchUpSoon(wait)
                })
        }, wait)
    }

    /// Whether what the page was about to ask for by itself waits, since nobody is there to see
    /// it - see `presence.js`. A page in sight says it has stopped.
    heldBack() {
        if (!isUnattended()) return false
        sayPaused()
        return true
    }

    /// Somebody is there again: catch up, once for however many writes were heard meanwhile. The
    /// clock needs no telling, since its beats went on being counted.
    somebodyIsBack(byTouch) {
        if (!this.currentFile) return
        if (this._sourceHeldBack) this.fileMovedForTheSource(this._fileHeardAt)
        this._sourceHeldBack = false
        if (this.behindTheFile()) this.catchUpSoon(byTouch ? AFTER_A_TOUCH : 0)
    }

    /// Show what the file says now, described against what this page holds - the answer an edit
    /// gets, for an edit that changed nothing - and taken the way an edit's answer is.
    ///
    /// What is typed into a textbox is kept by the renderer and drawn back into it; what is this
    /// viewer's - a guarded field, the day a calendar shows - comes back as they left it, since
    /// the server works the document out as they see it. An answer that arrives after something
    /// here began is dropped, since it describes the page as it was before that: the change on
    /// its way brings the file with it, and the catch-up is asked again after. True when the
    /// answer was taken.
    async catchUp() {
        const shown = this.showing()
        const file = this.currentFile
        const update = await this.ask('catch_up_overseer_document', { path: file, ...shown })
        // Asked, and nothing to be had: not to be asked for again without end.
        if (!update) this._passedOver = false
        if (!update || file !== this.currentFile) return
        if (this.busyForCatchingUp() || JSON.stringify(this.showing()) !== JSON.stringify(shown)) return
        return this.showLooked(update)
    }

    /// Take an answer that changed nothing in the file - a catch-up, a document's `on load` -
    /// the way an edit's answer is taken. True when it was taken.
    showLooked(update) {
        // A reevaluation still on its way was worked out from the page as it was before this.
        this._reevaluationTicket = (this._reevaluationTicket || 0) + 1
        if (Array.isArray(update.changes)) {
            this.tookTheText(update)
            this.tookTheFile(update)
            if (update.changes.length === 0) return true
            const touched = this.applyDocumentChanges(this.currentDocument, update.changes)
            try {
                this.renderer.repaintNodes(touched, this.currentDocument)
            } catch (e) {
                console.error('Render error (catching up):', e)
                try { this.renderer.renderDocument(this.currentDocument) } catch (_) { /* best-effort */ }
            }
            return true
        } else if (Array.isArray(update.nodes)) {
            this.showWhole(update)
            return true
        }
    }

    /// Take an answer that is the whole document, and draw it again left scrolled where it was.
    showWhole(update) {
        this.tookTheFile(update)
        this.drawWhole(update)
    }

    /// Take a whole document and draw it again, as `showWhole` does, leaving what the file is
    /// known to hold alone: an edit's answer says so through `alreadyWritten`, and only when it
    /// was written - the answer to a refused one holds a value the file does not.
    drawWhole(update) {
        this.tookTheText(update)
        const display = this.renderer && this.renderer.contentDisplay
        const scrolled = { page: window.scrollY, display: display ? display.scrollTop : 0 }
        this._applyResolvedDocumentWithFormulaPreservation(update.nodes)
        this.renderer.renderDocument(this.currentDocument)
        if (display) display.scrollTop = scrolled.display
        if (window.scrollY !== scrolled.page) window.scrollTo(window.scrollX, scrolled.page)
    }

    /// Read the document back from the file and take its text as the baseline again.
    ///
    /// Undo is the only caller: taking a write back happens in the file, so the page has to be
    /// told. This used to ask whether to discard unsaved changes, and asked without waiting for
    /// the answer - so the re-read began either way. With every change written as it is made
    /// there is nothing to discard, which is what removed the question rather than fixing it.
    /// Read the document again whole, because an answer did not fit the tree this page holds - see
    /// `applyDocumentChanges`. Said in the console, since it is a fault somewhere that this
    /// covers for, and once at a time: answers arriving meanwhile are taken by the re-read.
    readWholeAfterAMisfit(address) {
        console.warn(`[Overseer] a change for '${address}' does not fit the page; reading the document again`)
        if (this._readingWholeAfterAMisfit) return
        this._readingWholeAfterAMisfit = Promise.resolve()
            .then(() => this.rereadFromDisk())
            .catch((e) => { if (DEBUG_MODE) console.warn('[Overseer] reading the document again failed', e) })
            .finally(() => { this._readingWholeAfterAMisfit = null })
    }

    async rereadFromDisk() {
        if (!this.currentFile) return
        // Read whole, so there is nothing for a catch-up to add meanwhile - see `catchUpSoon`.
        this._rereading = true
        try {
            await this.loadFile(this.currentFile)
        } finally {
            this._rereading = false
        }
    }
}
