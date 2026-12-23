// Opening a document, showing another in its place, making a new one and saving.
import { open, save } from '@tauri-apps/plugin-dialog'
import { rememberedWholeTabs } from '../tab_stubs.js'
import { wentUnanswered } from '../renderer/shared.js'
import { DEBUG_MODE } from './shared.js'

export class FileMethods {
    async openFile() {
        try {
            // A program can save its own files as Overseer text under an extension of its own,
            // and name it in `extensions.txt` beside the settings; the settings hand them back.
            const settings = await this.ask('settings_read').catch(() => null)
            const extensions = settings?.extensions?.length ? settings.extensions : ['os']
            const selected = await open({
                filters: [
                    {
                        name: 'Overseer Files',
                        extensions
                    },
                    {
                        name: 'All Files',
                        extensions: ['*']
                    }
                ]
            })

            if (selected) {
                await this.loadFile(selected)
            }
        } catch (error) {
            this.showError('Failed to open file', error)
        }
    }

    async loadFile(filePath) {
        try {
            this.setStatus('Loading file...', filePath, 'info')
            const loading = document.getElementById('loading-screen')
            if (!this.currentFile && loading && !loading.classList.contains('active')) this.showLoadingScreen()

            if (DEBUG_MODE) this.setStatus('DEBUG: Starting file load...')

            // The tabs not shown come as stubs, asked for whole when they are - see `readTab`.
            const wholeTabs = rememberedWholeTabs(filePath)
            const { nodes: overseerDocument, version } = await this.ask('open_overseer_document', { path: filePath, whole_tabs: wholeTabs, wholeTabs })
            // The text is named rather than sent, and fetched if something needs it - see
            // `textInHand`. A save is checked against the same version - see `fileVersion`.
            this._currentText = null
            this._textVersion = version
            this._passedOver = false
            this._originalText = null
            this._originalVersion = version
            // What another document's mounts read means nothing for this one.
            this._readFromShown = null
            this._readFromHeard = null
            if (DEBUG_MODE) this.setStatus(`DEBUG: Document parsed, type: ${typeof overseerDocument}, length: ${overseerDocument?.length || 'unknown'}`)
            
            // Debug: Check if any chart nodes have computed series
            if (DEBUG_MODE && overseerDocument) {
                const checkNodes = (nodes, depth = 0) => {
                    for (const node of nodes) {
                        if (node.node_type === 'chart') {
                        if (DEBUG_MODE) this.setStatus('DEBUG: Starting file load...') 
                            for (const child of node.children || []) {
                                if (child.node_type === 'plot') {
                                    const computedSeries = child.parameters?._computed_series
                                    if (DEBUG_MODE) console.log(`DEBUG: Plot ${child.name} _computed_series:`, 
                                        computedSeries ? (typeof computedSeries === 'string' ? computedSeries.substring(0, 100) + '...' : computedSeries) : 'null')
                                }
                            }
                        }
                        if (node.children) {
                            checkNodes(node.children, depth + 1)
                        }
                    }
                }
                checkNodes(overseerDocument)
            }

            this.currentFile = filePath
            // A newly opened document's charts should animate in, unlike a re-render of the
            // one already on screen.
            try { this.renderer.resetChartAnimations() } catch(_) {}
            // What was typed into another document's textboxes means nothing in this one.
            try { this.renderer.forgetTypedText() } catch(_) {}
            this._adoptDocumentPreserveRoot(overseerDocument)
            this.isDocumentModified = false

            this.updateTitle()

            // Clear any previous content; avoid injecting bulky debug blocks into the document area
            const contentDisplay = this.renderer.contentDisplay
            contentDisplay.innerHTML = ''

            if (DEBUG_MODE) this.setStatus('DEBUG: About to call renderer...')
                        this._adoptDocumentPreserveRoot(overseerDocument) 
            // Whether the document is the viewer's to change is known before it is drawn.
            if (this.account) await this.account.ready
            // Render the document
            try {
                this.renderer.renderDocument(this.currentDocument)
            } catch (e) {
                console.error('Render error on initial load:', e)
                this.showError('Render error', e)
                return
            }

            if (DEBUG_MODE) this.setStatus('DEBUG: Renderer called, switching to editor screen...')
            this.showEditorScreen()
            // A field that was being edited when the page went away, opened again as it was.
            try { this.renderer.putBackDraft() } catch (_) { /* the edit is let go */ }
            // Only here, where a document is opened: a save, a catch-up or a re-resolve is not
            // an opening, and does not run it.
            if (this.runsOnLoad(this.currentDocument)) await this.runOnLoad()
            this.startTheClock()
            this.fileMovedForTheSource(this.fileVersion())

            // Final status update handled by updateTitle()
            if (DEBUG_MODE) this.setStatus('File loaded successfully - DEBUG VERSION')
        } catch (error) {
            if (DEBUG_MODE) this.setStatus(`DEBUG: Error occurred - ${error.message}`)
            this.showError('Failed to load file', error)
        }
    }

    /// Show the document `name` in this page, in a browser, in place of starting the page again
    /// at its address: the drawer, the settings and the scripts are already here, and each would be
    /// a round trip and a parse again. `access` is the server's `access` answer for it, when the
    /// caller has asked already. The address is the caller's to set first: whose the document is
    /// is read from it. Answers false where it cannot be switched to in place - the bridge cannot
    /// (an example's page), or a write here does not land in time - and the caller goes there
    /// as before.
    async showInPlace(name, access = null) {
        if (!this.canShowInPlace() || !name) return false
        const switchTo = window.__overseerSwitch
        // Everything asked from here on is about the new document, so nothing of this one may
        // still be on its way: a change being written, or one waiting to be.
        if (!(await this.settledForLeaving())) return false
        this.stopTheClock()
        clearTimeout(this._catchUpTimer)
        this._catchUpTimer = null
        this._catchUpFailures = 0
        // A reevaluation still on its way was asked of the last document.
        this._reevaluationTicket = (this._reevaluationTicket || 0) + 1
        this._fileHeardAt = null
        this._pendingUserEdits.clear()
        if (this._sourceEditor && this._sourceEditor.isOpen()) {
            try { this._sourceEditor.close() } catch (_) { /* closed with the page */ }
        }
        try {
            const popup = this.renderer._hoverPopup
            if (popup) popup.style.display = 'none'
        } catch (_) { /* none shown */ }
        // Nothing open while it loads: `loadFile` shows the loading screen, and what hears of
        // the last document's file has nothing to apply it to.
        this.currentFile = null
        // Shown, or overtaken by another document opened meanwhile - back pressed while it loads -
        // which is the page's to show now; either way there is nothing to go to instead.
        this.switching = true
        try {
            await switchTo(name, async () => {
                if (this.account) {
                    if (access) {
                        this.account.take(access)
                        this.account.ready = Promise.resolve()
                    } else {
                        this.account.ready = this.account.ask()
                    }
                }
                await this.loadFile(name)
                try {
                    window.scrollTo(0, 0)
                    this.renderer.contentDisplay.scrollTop = 0
                } catch (_) { /* where it was */ }
            })
        } finally {
            this.switching = false
        }
        return true
    }

    /// Whether the bridge can switch this page to another document - not on an example's page,
    /// nor in the desktop app, which opens a file in place by itself.
    canShowInPlace() {
        return typeof window !== 'undefined' && typeof window.__overseerSwitch === 'function'
    }

    /// Whether nothing of this document is still on its way to the file, waited for a little: a
    /// press's write, a save, or the typing that asks for one. False if one is still going after
    /// a few seconds.
    async settledForLeaving(within = 5000) {
        const until = Date.now() + within
        const busy = () => this._writingByInstruction > 0 || this._saving || this._rereading || this.isDocumentModified
        while (busy()) {
            if (Date.now() > until) return false
            await new Promise((resolve) => setTimeout(resolve, 25))
        }
        return true
    }

    async newFile() {
        try {
            const selected = await save({
                filters: [
                    {
                        name: 'Overseer Files',
                        extensions: ['os']
                    }
                ]
            })

            if (selected) {
                // Create a basic template
                const template = `// New Overseer file
tab Main {
    div (hidden=true) {
        div Item {
            string Name = ""
            text Description = ""
            int Priority = 0
            date Created = today()
        }
    }
    
    list Data (entry=../Item) {
        // Add your items here
    }
}`

                await this.ask('save_overseer_file', { 
                    path: selected, 
                    content: template 
                })

                await this.loadFile(selected)
            }
        } catch (error) {
            this.showError('Failed to create new file', error)
        }
    }

    async saveFile() {
        if (!this.currentDocument) {
            this.setStatus('No document to save', '', 'warning')
            return
        }

        try {
            this.setStatus('Saving file...', this.currentFile, 'info')
            // Best-effort: merge recent user edits (within a short TTL) into currentDocument
            try {
                const now = Date.now()
                const ttlMs = 2000
                if (this._pendingUserEdits && this._pendingUserEdits.size > 0) {
                    for (const [p, rec] of this._pendingUserEdits.entries()) {
                        if (!rec) continue
                        if ((now - (rec.ts||0)) > ttlMs) { this._pendingUserEdits.delete(p); continue }
                        const n = this.nodeAtDrawnPath(p)
                        if (n) {
                            // Skip merge if this node is under a guarded edit; its value should not persist to disk
                            try {
                                const gp = n.parameters || {}
                                const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
                                if (isTrue(gp._guarded_edit)) {
                                    continue
                                }
                            } catch(_) { /* ignore */ }
                            const ov = this.coerceToOverseerValue(n, rec.value)
                            if (!n.parameters) n.parameters = {}
                            n.parameters.value = ov
                        }
                    }
                }
            } catch(_) { /* non-fatal safeguard */ }
            
            // Without a file there is nowhere to write it.
            if (!this.currentFile) {
                this.setStatus('Nothing to save to (no file selected)', '', 'info')
                // Do not attempt disk writes without a target path
                this.isDocumentModified = false
                this.updateTitle()
                return
            }

            // Write the text in hand - the page never sends the document to be serialized.
            // Guarded fields are the one thing the text gets wrong: it came from resolving with
            // their UI-only values applied, so the values the document authored travel
            // alongside and are restored before writing.
            const content = await this.textToWorkFrom()
            const guarded = this.collectGuardedReverts(this.currentDocument)
            // What the file said when this page last heard - as text, or by version when the
            // answer that told it only named the text. Sent both ways, because the server reads
            // its own spelling and the desktop app the other.
            const baseline = typeof this._originalText === 'string'
                ? { original: this._originalText }
                : this._originalVersion
                    ? { original: null, original_version: this._originalVersion, originalVersion: this._originalVersion }
                    : { original: null }

            await this.ask('save_overseer_file_from_text', {
                path: this.currentFile,
                content,
                guarded,
                // What the file said when this page loaded it. The backend refuses the
                // write if the file has moved on since, because the text being sent was
                // built without whatever moved it - and overwriting is silent.
                ...baseline
            })
            try {
                this._originalText = await this.ask('load_overseer_file', { path: this.currentFile })
                this._originalVersion = null
            } catch (_) { /* non-fatal */ }
            
            // Mark document as saved
            this.isDocumentModified = false
            this.updateTitle() // This will update status to show "All changes saved"
            
        } catch (error) {
            // Said in the status line, with the document left on the page: what was not saved is
            // only there. Tried again by itself when nobody answered.
            this.setStatus('Failed to save file', error && error.message ? error.message : String(error), 'error')
            if (wentUnanswered(error)) {
                clearTimeout(this._saveSoonTimer)
                this._saveSoonTimer = setTimeout(() => this.saveSoon(true), 5000)
            }
        }
    }
}
