import { invoke } from '@tauri-apps/api/core'
import { profileMark, profiled, now } from './profile.js'
import { versionOf } from './text_version.js'

// Debug is opt-in only via ?debug=1; localStorage flag is ignored to avoid accidental noise
const DEBUG_MODE = (() => {
    try {
        const qs = typeof window !== 'undefined' && window.location && typeof window.location.search === 'string' ? window.location.search : ''
        return !!(qs && qs.includes('debug=1'))
    } catch { return false }
})();

// Nothing is silenced here any more.
//
// This used to replace console.log and console.debug with no-ops outside debug mode, to keep
// the console quiet. It silenced nothing of ours - every one of the frontend's ~113 log calls
// already sits inside `if (DEBUG_MODE)` - and what it did silence was whoever had the page
// open. Anything typed into the console printed nothing, on this page and no other, which is
// a confusing thing to meet and cost a debugging session to work out.
//
// Quiet belongs at the call site, where you can see it. Replacing a global takes the console
// away from someone who has not agreed to give it up.
import { open, save } from '@tauri-apps/plugin-dialog'
import { OverseerRenderer, textWithoutIcons, nodeFitsAddress, millisecondsSaid, isWrapperNode } from './renderer.js'
import { FileManager } from './file-manager.js'
import { Drawer } from './drawer.js'
import { Account } from './account.js'
import { isStubTab, stubAbove, wholeTabsIn, rememberedWholeTabs } from './tab_stubs.js'
// The page's own pages, as Overseer documents worked out ahead of time in the shipped theme, light
// and dark: there is no server to work them out while a document loads, nor often when an error is
// shown. See `src/pages` and the test `the_built_in_pages_are_bundled_resolved`.
import loadingPage from './pages/loading.json'
import errorPage from './pages/error.json'

// The shortest beat a document's clock keeps, however often its `tick=` asks: each beat is a
// round trip to the server, and the document worked out again.
const TICK_AT_MOST_EVERY = 50
// How often a stopped clock is looked at, to start soon after its `tick=` says so.
const TICK_STOPPED_LOOK = 250

/// Whether this page was opened at a document's address in a browser - see the bridge.
function opensADocument() {
    try {
        if (typeof window === 'undefined' || window.__OVERSEER_HOST__ !== 'browser') return false
        const path = decodeURIComponent(window.location.pathname || '')
        return path.startsWith('/doc/') || path.startsWith('/examples/') ||
            !!new URLSearchParams(window.location.search).get('doc')
    } catch (_) {
        return false
    }
}

/// A built-in page in the mode the page is drawn in: the open document's, else the one the
/// settings chose, else the computer's.
function pageInMode(page) {
    let mode = null
    try {
        mode = document.documentElement.dataset.ovMode || null
        const chosen = window.app && window.app.drawer && window.app.drawer.settings && window.app.drawer.settings.mode
        if (!mode && (chosen === 'light' || chosen === 'dark')) mode = chosen
        if (!mode) mode = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
    } catch (_) { /* light */ }
    // A copy: drawing a document writes into its nodes.
    return JSON.parse(JSON.stringify(page[mode === 'dark' ? 'dark' : 'light']))
}

/// The field of a built-in page by its name, wherever it is.
function pageField(nodes, name) {
    for (const node of nodes || []) {
        if (!node || typeof node !== 'object') continue
        if (node.name === name && node.node_type !== 'context') return node
        const inside = pageField(node.children, name)
        if (inside) return inside
    }
    return null
}

// Shallow document equality check used to avoid unnecessary re-renders
// If serialization fails, assume different to be safe and apply update.
function docsEqual(a, b) {
    try {
        return JSON.stringify(a) === JSON.stringify(b)
    } catch (_) {
        return false
    }
}

export class OverseerApp {
    /// The page's own document, unless `pane` says where another is drawn - see `DocumentPane`,
    /// which is one.
    constructor(pane = null) {
        this.currentFile = null
        this.currentDocument = null
        this.isDocumentModified = false
        this.fileManager = new FileManager()
    this.renderer = new OverseerRenderer(pane ? { ...pane, app: this } : null)
    // Keep the raw original text for comment/whitespace merge on save
    this._originalText = null
    // The same two texts named by version, when an answer named them rather than sending them -
    // see `tookTheText` and `alreadyWritten`.
    this._textVersion = null
    this._originalVersion = null
    // Track recent user edits to guard against stale backend overwrites during selective refresh
    this._pendingUserEdits = new Map() // path -> { value: OverseerValue|string|number|boolean, ts: ms }
        // A pane is the page's guest: the page's keys, screens and `window.app` stay the page's.
        if (pane) return

        // Make app instance available globally for renderer
        window.app = this
        
        this.initializeEventListeners()
        // A page opened at a document's address is loading it from the start, and says so rather
        // than welcoming whoever opened it for a moment first.
        if (opensADocument()) this.showLoadingScreen()
        else this.showWelcomeScreen()
    }
    
    /// A command about this document. The page's own goes as it always has; a pane's names its
    /// own document - see `DocumentPane.ask`.
    ask(...command) {
        return invoke(...command)
    }

    // Adopt a new document while preserving the original root array reference if possible so
    // external holders of app.currentDocument (e.g. test harness variables) observe updates.
    _adoptDocumentPreserveRoot(newDoc){
        try{
            if (Array.isArray(this.currentDocument) && Array.isArray(newDoc) && this.currentDocument !== newDoc) {
                this.currentDocument.length = 0
                for(const n of newDoc) this.currentDocument.push(n)
                return
            }
        }catch(_){/* non-fatal */}
        this.currentDocument = newDoc
    }

    /// Every node of a document with the path the server reads it by: a wrapper adds no step,
    /// and a repeated name is numbered across the level it shares with its namesakes, whichever
    /// row each sits in. It is the engine's `addressing::Level`, and the page's `childPathFor`
    /// names nodes the same way. These paths go out with a save, and the server puts authored
    /// values back where they name.
    ///
    /// They used to be built here from the raw tree, a wrapper an empty step and a name numbered
    /// inside one wrapper. For the second of two cards each in a row of its own, the server found
    /// nothing there, and the viewer's value reached the file.
    eachNodeWithPath(doc, visit) {
        // One count of names per level: a wrapper's children are counted with its owner's.
        const walk = (nodes, prefix, seen) => {
            for (const node of nodes) {
                if (!node || typeof node !== 'object') continue
                const children = Array.isArray(node.children) ? node.children : []
                if (isWrapperNode(node)) {
                    walk(children, prefix, seen)
                    continue
                }
                const name = node.name || node.node_type || node.type || 'child'
                const ordinal = seen.get(name) || 0
                seen.set(name, ordinal + 1)
                const path = prefix.concat(ordinal === 0 ? name : `${name}#${ordinal}`)
                visit(node, path)
                walk(children, path, new Map())
            }
        }
        walk(Array.isArray(doc) ? doc : [doc], [], new Map())
    }

    // Guarded fields, with the value the document authored for each.
    //
    // `mutable="guarded"` means a change stays in the open document and never reaches disk.
    // The text held for the next interaction comes from resolving *with* those changes - that
    // is how navigating a day updates the view - so it cannot be saved as it stands. This is
    // the authored values travel alongside the text, as the few fields that differ, and are put
    // back before it is written.
    collectGuardedReverts(doc) {
        const out = []
        const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
        this.eachNodeWithPath(doc, (n, path) => {
            const p = n.parameters || {}
            if (!isTrue(p._guarded_edit)) return
            if (isTrue(p._guarded_was_new_override)) {
                out.push({ path: path.join('/'), value: null })
            } else if (p._guarded_original_value !== undefined) {
                out.push({ path: path.join('/'), value: p._guarded_original_value })
            }
        })
        return out
    }

    /// The values the person looking has set that the file does not hold.
    ///
    /// `mutable="guarded"` means a field belongs to whoever is looking rather than to the
    /// document - the day a page is showing, a section folded shut - so it never reaches the
    /// file. Which also means reading the file back cannot recover it: every one of them
    /// silently returns to what the document authored.
    ///
    /// Undo reads the file back, and that is how one undo came to look as though it took back
    /// several changes at once. It took back the one write there was; the reload then discarded
    /// every guarded value set since the document was opened, and they all appeared to revert
    /// together. So they are carried across it.
    collectViewerValues(doc) {
        const out = new Map()
        const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
        this.eachNodeWithPath(doc, (n, path) => {
            const p = n.parameters || {}
            if (!isTrue(p._guarded_edit)) return
            out.set(path.join('/'), {
                value: p.value,
                original: p._guarded_original_value,
                wasNew: p._guarded_was_new_override
            })
        })
        return out
    }

    /// Put them back on a document just read from the file. Answers with how many.
    ///
    /// The bookkeeping travels with the value: what the document authored has to keep being
    /// known, or the next save would write the viewer's value as though the document said it.
    restoreViewerValues(doc, kept) {
        if (!kept || kept.size === 0) return 0
        let put = 0
        this.eachNodeWithPath(doc, (n, path) => {
            const held = kept.get(path.join('/'))
            if (!held) return
            if (!n.parameters) n.parameters = {}
            n.parameters.value = held.value
            n.parameters._guarded_edit = { Boolean: true }
            if (held.original !== undefined) n.parameters._guarded_original_value = held.original
            if (held.wasNew !== undefined) n.parameters._guarded_was_new_override = held.wasNew
            put += 1
        })
        return put
    }

    // Keep a guarded field's bookkeeping across a change that replaces its parameters.
    //
    // `mutable="guarded"` means a change lives in the open document and is restored to what
    // the document authored when it is saved, so the authored value has to be remembered the
    // first time the field moves. Comparing two whole documents used to establish that; a
    // change says directly which node moved and to what, and the node object itself survives,
    // so the marker is simply carried across the parameter map the backend sent - which knows
    // nothing about guarded, that being a property of the open document rather than the file.
    //
    // Captured once only. Recapturing on every change would record the previous change's value
    // as the authored one, and navigating two days would save the day in between.
    _carryGuardedMarkers(node, incoming) {
        try {
            const before = node.parameters || {}
            if (!incoming || typeof incoming !== 'object') return
            const path = node.__overseer_path
            const mode = Array.isArray(path) && this.renderer && this.renderer._computeEffectiveMutableAtPath
                ? this.renderer._computeEffectiveMutableAtPath(this.currentDocument, path)
                : (before.mutable && before.mutable.String)
            if (mode !== 'guarded') return

            const same = JSON.stringify(before.value) === JSON.stringify(incoming.value)
            const captured = before._guarded_original_value
            const wasNew = before._guarded_was_new_override
            if (captured !== undefined) incoming._guarded_original_value = captured
            if (wasNew !== undefined) incoming._guarded_was_new_override = wasNew
            if (same) {
                if (before._guarded_edit !== undefined) incoming._guarded_edit = before._guarded_edit
                return
            }
            incoming._guarded_edit = { Boolean: true }
            if (captured === undefined && wasNew === undefined) {
                if (before.value === undefined) {
                    incoming._guarded_was_new_override = { Boolean: true }
                } else {
                    incoming._guarded_original_value = before.value
                }
            }
        } catch (_) { /* non-fatal: a missed marker costs a saved value, not a crash */ }
    }

    // Whether new parameters would draw a node any differently. Not when all that moved is the
    // serializer's note of what is overridden, or what this page keeps on a node for itself:
    // marking a task done notes its two lists and the tab as overridden, and drawing the tab again
    // for that was most of what the first press after opening cost the page. Nor `tick=`, which
    // the clock reads as it beats: starting the Game of Life drew the whole game again.
    drawnDifferently(before, after) {
        const unseen = new Set(['_explicit_overrides', '_explicit_child_override', '_override_present', '_uid',
            'tick', '_computed_tick'])
        const was = before || {}
        const now = after || {}
        for (const key of new Set([...Object.keys(was), ...Object.keys(now)])) {
            if (unseen.has(key)) continue
            if (JSON.stringify(was[key]) !== JSON.stringify(now[key])) return true
        }
        return false
    }

    // Apply a described change to the document in hand, returning the nodes to repaint.
    //
    // Changes are located by child index rather than by name, so none of the addressing the
    // backend uses to match nodes across two resolves has to be reimplemented here, where it
    // could drift. An index path is valid in this document because a change is never reported
    // below an ancestor whose shape moved.
    //
    // As long as the backend describes it against the very tree this page holds. When the two
    // differ - the same text worked out in two shapes - an index lands on a neighbour, and a
    // change of parameters makes it look like the node it was meant for: a project item's Talk
    // button drew as a field labelled "moved". So each change is checked against the address it
    // carries, and on the first that does not fit nothing more is applied, nothing is repainted,
    // and the document is read again whole.
    applyDocumentChanges(doc, changes) {
        const nodeAt = (path) => {
            let list = doc
            let node = null
            for (const index of path) {
                node = list && list[index]
                if (!node) return null
                list = node.children || []
            }
            return node
        }
        const listFor = (path) => (path.length <= 1 ? doc : (nodeAt(path.slice(0, -1)) || {}).children)
        const touched = []
        const note = (node) => { if (node && !touched.includes(node)) touched.push(node) }
        // Nodes whose own parameters changed in a way that shows - see `drawnDifferently`.
        const reparametrised = new Set()
        // Lists one of whose entries moved in the order they are shown, for the repaint to put
        // back in order - see `putEntriesInOrder`. Carried on what is returned, since that is what
        // every caller hands to `repaintNodes`.
        const resorted = []
        // A list a reader sorted by its columns is in an order the backend knows nothing about,
        // so a change anywhere inside one of its entries may move that entry.
        const inSortedList = (path) => {
            for (let at = path.length - 2; at >= 1; at--) {
                const node = nodeAt(path.slice(0, at))
                if (node && node.node_type === 'list') {
                    try {
                        if (this.renderer.isColumnSorted(node) && !resorted.includes(node)) resorted.push(node)
                    } catch (_) { /* never break applying a change over a view */ }
                    return
                }
            }
        }

        // Whether the node at a change's path is the one its address names.
        const fits = (change, node) => {
            const path = change.path || []
            const parent = path.length > 1 ? nodeAt(path.slice(0, -1)) : null
            return nodeFitsAddress(node, parent, change.address)
        }
        const misfit = (change) => {
            const none = []
            none.resorted = []
            none.misfit = true
            this.readWholeAfterAMisfit(change.address)
            return none
        }

        // A tab held as a stub takes nothing of what changed inside it: it is read whole when it
        // is shown, as it then stands - see `readTab`. Its own parameters it takes, and stays one.
        changes = (changes || []).filter((change) => !stubAbove(doc, change.path || []))
        for (const change of changes) {
            if (change.kind === 'parameters' || change.kind === 'subtree') inSortedList(change.path)
            if (change.kind === 'parameters') {
                const node = nodeAt(change.path)
                if (!node) continue
                if (!fits(change, node)) return misfit(change)
                this._carryGuardedMarkers(node, change.parameters)
                if (isStubTab(node) && change.parameters) change.parameters._stub = { Boolean: true }
                const shows = this.drawnDifferently(node.parameters, change.parameters)
                const moved = JSON.stringify(node.parameters?._ui_sort_key)
                    !== JSON.stringify(change.parameters?._ui_sort_key)
                node.parameters = change.parameters
                if (moved && change.path.length > 1) {
                    const list = nodeAt(change.path.slice(0, -1))
                    if (list && !resorted.includes(list)) resorted.push(list)
                }
                if (shows) {
                    reparametrised.add(node)
                    note(node)
                }
            } else if (change.kind === 'subtree') {
                const list = listFor(change.path)
                if (!list) continue
                const was = list[change.path[change.path.length - 1]]
                if (was && !fits(change, was)) return misfit(change)
                list[change.path[change.path.length - 1]] = change.node
                // The replaced node is new and has never been rendered, so the parent is what
                // knows where it belongs on screen.
                note(change.path.length <= 1 ? null : nodeAt(change.path.slice(0, -1)))
            } else if (change.kind === 'entries') {
                // A list's entries in their new order: each kept from where it stood here, under
                // the name it has now - an entry named by its place is renamed when one ahead of
                // it goes - or sent whole. The list used to come whole instead, and a history of
                // tasks is megabytes. Applied before anything inside the entries, whose paths
                // count in the new order.
                const list = nodeAt(change.path)
                if (!list) continue
                if (list.node_type !== 'list' || !fits(change, list)) return misfit(change)
                const before = list.children || []
                const added = []
                let renamed = false
                list.children = (change.entries || []).map((entry) => {
                    if (entry.node) {
                        added.push(entry.node)
                        return entry.node
                    }
                    const kept = before[entry.kept]
                    if (kept && typeof entry.name === 'string' && kept.name !== entry.name) {
                        kept.name = entry.name
                        renamed = true
                    }
                    return kept
                }).filter(Boolean)
                const dropped = before.filter((entry) => !list.children.includes(entry))
                // For the repaint: only what came and went is drawn, where it can be - see
                // `repaintEntries`. An entry renamed has the old name in the paths on screen, so
                // then the list is drawn again whole, and each entry with its name.
                list.__entries_changed = { added, dropped, renamed }
                note(list)
            }
        }
        // A list whose own parameters changed as well is drawn again whole.
        for (const node of reparametrised) {
            if (node.__entries_changed) node.__entries_changed.whole = true
        }
        // Removals shift the indices of their later siblings, so they are applied from the end.
        const removals = (changes || []).filter(c => c.kind === 'removed')
        removals.sort((a, b) => b.path.join(',').localeCompare(a.path.join(','), undefined, { numeric: true }))
        for (const change of removals) {
            const list = listFor(change.path)
            if (!list) continue
            const going = list[change.path[change.path.length - 1]]
            if (going && !fits(change, going)) return misfit(change)
            list.splice(change.path[change.path.length - 1], 1)
            note(change.path.length <= 1 ? null : nodeAt(change.path.slice(0, -1)))
        }
        touched.resorted = resorted
        return touched
    }

    initializeEventListeners() {
    // There is no Save and no Reload. Every change writes itself, so Save could only ask for
    // what had already happened, and "discard unsaved changes and reload" named a state that
    // can no longer arise. Undo is what stands in for both: the way back from a change is a
    // step, not a re-read - the drawer's Undo, or Ctrl+Z.
    // Ctrl+Z, unless something is being typed into - inside a field the browser's own undo is
    // the one wanted, and taking the whole document back mid-word would be a surprise.
    document.addEventListener('keydown', (event) => {
        if (!(event.ctrlKey || event.metaKey) || event.key !== 'z' || event.shiftKey) return
        const typing = document.activeElement
        if (typing && ['INPUT', 'TEXTAREA'].includes(typing.tagName)) return
        if (typing && typing.isContentEditable) return
        event.preventDefault()
        this.undoLastChange()
    })
    // A hidden page does not catch up - see `catchUpSoon` - so it does once it is shown, once for
    // however many writes it heard meanwhile.
    document.addEventListener('visibilitychange', () => {
        if (document.visibilityState !== 'hidden' && this.behindTheFile()) this.catchUpSoon()
    })

        // Welcome screen
    const welcomeOpen = document.getElementById('welcome-open-btn')
    if (welcomeOpen) welcomeOpen.addEventListener('click', () => this.openFile())
    const welcomeNew = document.getElementById('welcome-new-btn')
    if (welcomeNew) welcomeNew.addEventListener('click', () => this.newFile())
        
        // Error screen
    const errorBack = document.getElementById('error-back-btn')
    if (errorBack) errorBack.addEventListener('click', () => this.showWelcomeScreen())

        // Keyboard shortcuts
        document.addEventListener('keydown', (e) => {
            if (e.ctrlKey || e.metaKey) {
                switch (e.key) {
                    case 'o':
                        e.preventDefault()
                        this.openFile()
                        break
                    case 'n':
                        e.preventDefault()
                        this.newFile()
                        break
                }
            }
        })
    }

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

            // Read file content
            const content = await this.ask('load_overseer_file', { path: filePath })
            if (DEBUG_MODE) this.setStatus(`DEBUG: File content loaded, length: ${content?.length || 'unknown'}`)

            // Parse the content
            // The tabs not shown come as stubs, asked for whole when they are - see `readTab`.
            const wholeTabs = rememberedWholeTabs(filePath)
            const overseerDocument = await this.ask('parse_overseer_content', { content, path: filePath, whole_tabs: wholeTabs, wholeTabs })
            // The text a resolve starts from, so the first edit need not upload the document.
            this._currentText = content
            this._textVersion = null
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
            this._originalText = content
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

            // Final status update handled by updateTitle()
            if (DEBUG_MODE) this.setStatus('File loaded successfully - DEBUG VERSION')
        } catch (error) {
            if (DEBUG_MODE) this.setStatus(`DEBUG: Error occurred - ${error.message}`)
            this.showError('Failed to load file', error)
        }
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
                        let n = this.getNodeByPath(this.currentDocument, p)
                        if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                            try { n = this.renderer.resolveNodeByPathLoose(this.currentDocument, p) } catch(_) { n = null }
                        }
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
            this.setStatus('Failed to save file', error.message, 'error')
            this.showError('Failed to save file', error)
        }
    }

    // Robust node resolver by canonical field path, tolerant to instance suffixes ("__N"),
    // ordinal segments ("#k"), and transparent wrappers.
    getNodeByPath(document, fieldPath) {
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
                // If an explicit instance suffix was provided but no exact match, do not degrade to
                // normalized or type-based matching. This avoids accidentally targeting another item.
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
                if (!Array.isArray(currentNodes)) return null
                // 1) Try direct among current level
                let nextNode = findMatches(currentNodes, base, ord)
                // 2) If not found, walk across transparent wrappers (BFS up to a small depth)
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
        } catch(_) { return null }
    }

    // Coerce a plain JS value/string to an OverseerValue based on node_type when possible
    coerceToOverseerValue(node, raw) {
        const asString = (v) => (v == null) ? '' : String(v)
        const t = (node?.node_type || node?.type || '').toLowerCase()
        if (typeof raw === 'object' && raw !== null && (raw.Integer!=null || raw.Float!=null || raw.Boolean!=null || raw.String!=null || raw.Null!==undefined || raw.Timestamp!=null || raw.Date!=null || raw.Formula!=null)) {
            return raw // Already shaped
        }
        if (raw == null || (typeof raw === 'string' && raw.trim() === '')) {
            // Emptied, a field of text holds empty text, as its template's default does - Null
            // reached the file as `- flags = null` once a tag field's last chip was taken off.
            return ['string', 'text', 'textbox', 'tags', 'enum'].includes(t) ? { String: '' } : { Null: null }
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
     * Detect if there are cascade changes by comparing old and new documents
     */
    detectCascadeChanges(oldDocument, newDocument, userChangedFields) {
        return profiled('  detectCascadeChanges', () => this._detectCascadeChanges(oldDocument, newDocument, userChangedFields))
    }
    _detectCascadeChanges(oldDocument, newDocument, userChangedFields) {
        // Simple comparison: check if any fields other than user-changed fields have different values
        const allChangedFields = this.findChangedFieldsBetweenDocuments(oldDocument, newDocument)
        const cascadeFields = allChangedFields.filter(field => !userChangedFields.includes(field))
        return cascadeFields.length > 0
    }

    // Heuristic: if any remaining Formula in document references one of the changed field base names, we may need a full recompute
    formulasReferenceChangedNames(doc, changedFieldPaths) {
        return profiled('  formulasReferenceChangedNames', () => this._formulasReferenceChangedNames(doc, changedFieldPaths))
    }
    _formulasReferenceChangedNames(doc, changedFieldPaths) {
        try {
            const names = new Set(
                (changedFieldPaths || []).map(p => {
                    const seg = (p || '').split('/').pop()
                    return seg || ''
                }).filter(Boolean)
            )
            if (names.size === 0) return false
            const nameRegexes = Array.from(names).map(n => new RegExp(`(^|[^A-Za-z0-9_])${n}([^A-Za-z0-9_]|$)`))
            let found = false
            const visit = (n) => {
                if (!n || typeof n !== 'object') return
                const p = n.parameters || {}
                const val = p.value
                const comp = p._computed_value
                const checkVal = (vv) => {
                    if (vv && typeof vv === 'object' && vv.Formula) {
                        const s = String(vv.Formula)
                        for (const rx of nameRegexes) { if (rx.test(s)) { found = true; return } }
                    }
                }
                checkVal(val)
                checkVal(comp)
                if (Array.isArray(n.children)) for (const c of n.children) { if (found) break; visit(c) }
            }
            if (Array.isArray(doc)) { for (const r of doc) { if (found) break; visit(r) } }
            else visit(doc)
            return found
        } catch(_) { return false }
    }

    /**
     * Scan resolved doc for aggregate formula fields (sum / map-sum patterns) that reference any of the base names
     * in changedFieldPaths. Return their paths so we can eagerly include them in changedFieldPaths for selective DOM update.
     */
    findAggregateDependents(doc, changedFieldPaths) {
        try {
            const changedNames = new Set(
                (changedFieldPaths||[]).map(p => (p||'').split('/').pop()).filter(Boolean)
            )
            if (changedNames.size === 0) return []
            const aggPaths = new Set()
            const aggRegex = /(\.sum\s*\(|\.sum\s*$|sum\s*\(|\.reduce\s*\(|\.count\s*\(|\.map\(|\bmap\b.*\.sum\s*\()/i
            // Precompute changed path segments for structural detection (e.g., edits inside list 'L')
            const changedPathSegments = (changedFieldPaths||[]).map(p => p.split('/'))
            const visit = (node, pathArr) => {
                if (!node || typeof node !== 'object') return
                const p = node.parameters || {}
                const addIfAgg = (vv) => {
                    if (!vv || typeof vv !== 'object' || !vv.Formula) return
                    const s = String(vv.Formula)
                    if (!aggRegex.test(s)) return
                    let direct = false
                    for (const nm of changedNames) {
                        const rx = new RegExp(`(^|[^A-Za-z0-9_])${nm}([^A-Za-z0-9_]|$)`) // word-boundary-ish
                        if (rx.test(s)) { direct = true; break }
                    }
                    if (direct) { aggPaths.add(pathArr.join('/')); return }
                    // Structural heuristic: if formula references a list token (e.g., 'L.map') and any changed path is inside that list
                    // then treat aggregate as dependent.
                    const listRefMatch = s.match(/\b([A-Za-z0-9_]+)\s*\.map\b|\b([A-Za-z0-9_]+)\s*\.sum\b/)
                    if (listRefMatch) {
                        const listName = listRefMatch[1] || listRefMatch[2]
                        if (listName) {
                            for (const segs of changedPathSegments) {
                                // if path contains listName as a segment (not just last) assume edit inside list
                                if (segs.includes(listName)) { aggPaths.add(pathArr.join('/')); break }
                            }
                        }
                    }
                }
                addIfAgg(p.value)
                addIfAgg(p._computed_value)
                if (Array.isArray(node.children)) {
                    for (const ch of node.children) {
                        const childPath = pathArr.concat([ch.name])
                        visit(ch, childPath)
                    }
                }
            }
            if (Array.isArray(doc)) {
                for (const r of doc) visit(r, [r.name])
            } else if (doc) {
                visit(doc, [doc.name])
            }
            // Remove any that are already directly edited
            return Array.from(aggPaths).filter(p => !changedFieldPaths.includes(p))
        } catch(_) { return [] }
    }

    /**
     * Find all fields that have different values between two documents
     */
    findChangedFieldsBetweenDocuments(doc1, doc2) {
        return profiled('  findChangedFieldsBetweenDocuments', () => this._findChangedFieldsBetweenDocuments(doc1, doc2))
    }
    _findChangedFieldsBetweenDocuments(doc1, doc2) {
        const changedFields = []
        
        // Handle array documents (list of top-level nodes)
        if (Array.isArray(doc1) && Array.isArray(doc2)) {
            // Compare each top-level node
            for (let i = 0; i < Math.max(doc1.length, doc2.length); i++) {
                const node1 = doc1[i]
                const node2 = doc2[i]
                if (node1 && node2) {
                    this.compareDocumentFields(node1, node2, '', changedFields)
                }
            }
        } else {
            // Handle single document object
            this.compareDocumentFields(doc1, doc2, '', changedFields)
        }
        
        return changedFields
    }

    /**
     * Recursively compare document fields and collect paths of changed fields
     */
    compareDocumentFields(node1, node2, currentPath, changedFields) {
        if (!node1 || !node2) return
        // Establish the full path for this node (root-aware). currentPath, when present, should already
        // represent the full path to this node. If empty, seed with this node's name.
        const basePath = currentPath || node1.name || ''

        // Compare all parameter values, not just computed ones
        if (node1.parameters && node2.parameters) {
            for (const [key, value1] of Object.entries(node1.parameters)) {
                const value2 = node2.parameters[key]
                if (!this.valuesEqual(value1, value2)) {
                    if (key === 'value') {
                        changedFields.push(basePath)
                        if (DEBUG_MODE) console.log(`🔍 Field value changed: ${basePath} from`, value1, 'to', value2)
                    } else if (key.startsWith('_computed_')) {
                        const paramName = key.replace('_computed_', '')
                        if (paramName === 'value') {
                            changedFields.push(basePath)
                        } else {
                            changedFields.push(`${basePath}/${paramName}`)
                        }
                        if (DEBUG_MODE) console.log(`🔍 Field computed value changed: ${basePath}/${paramName} from`, value1, 'to', value2)
                    } else if (key === '_computed_value') {
                        // Edge case: some nodes (notably aggregates) retain their original Formula in parameters.value
                        // and only surface numeric updates through _computed_value. If the underlying value is a Formula
                        // and _computed_value changed while raw 'value' object remained identical, we still want to treat
                        // this as a change for selective DOM updates.
                        try {
                            const rawVal1 = node1.parameters.value
                            const rawVal2 = node2.parameters.value
                            const isFormula = (v) => v && typeof v === 'object' && v.Formula
                            if (isFormula(rawVal1) && isFormula(rawVal2) && this.valuesEqual(rawVal1, rawVal2)) {
                                changedFields.push(basePath)
                                if (DEBUG_MODE) console.log('🔍 Aggregate computed change (formula value unchanged):', basePath)
                            }
                        } catch(_) {}
                    }
                }
            }
        }

        // Recursively check children (maintaining full path prefix)
        if (node1.children && node2.children) {
            for (let i = 0; i < Math.max(node1.children.length, node2.children.length); i++) {
                const child1 = node1.children[i]
                const child2 = node2.children[i]
                if (child1 && child2) {
                    const childPath = basePath ? `${basePath}/${child1.name}` : child1.name
                    this.compareDocumentFields(child1, child2, childPath, changedFields)
                }
            }
        }
    }

    /**
     * Compare two values for equality
     */
    valuesEqual(val1, val2) {
        if (val1 === val2) return true
        if (!val1 || !val2) return false
        
        // Handle OverseerValue objects
        if (typeof val1 === 'object' && typeof val2 === 'object') {
            return JSON.stringify(val1) === JSON.stringify(val2)
        }
        
        return false
    }

    /**
     * Centralized document adoption that preserves any lost Formula objects when the incoming
     * resolved document replaced them with Null (while providing a _computed_value). This wraps
     * every assignment to this.currentDocument so tests (aggregate_formula_persistence) and runtime
     * flows all benefit consistently.
     */
    _applyResolvedDocumentWithFormulaPreservation(resolved) {
        return profiled('  applyResolvedDocument', () => this.__applyResolvedDocumentWithFormulaPreservation(resolved))
    }
    __applyResolvedDocumentWithFormulaPreservation(resolved) {
        try {
            if (!this.currentDocument || !resolved) { this.currentDocument = resolved; return }
            const isFormula = (v) => v && typeof v === 'object' && v.Formula
            const isNullObj = (v) => v && typeof v === 'object' && Object.prototype.hasOwnProperty.call(v,'Null')
            const copyGuardedFlags = (oldN, newN) => {
                try {
                    if (!oldN || !newN) return
                    const op = oldN.parameters || {}
                    if (!op) return
                    const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
                    if (isTrue(op._guarded_edit)) {
                        if (!newN.parameters) newN.parameters = {}
                        const np = newN.parameters
                        // Always carry flags forward so later save normalization can act
                        np._guarded_edit = { Boolean: true }
                        if (isTrue(op._guarded_was_new_override)) {
                            np._guarded_was_new_override = { Boolean: true }
                        } else if (op._guarded_was_new_override !== undefined) {
                            // Preserve explicit false when present
                            np._guarded_was_new_override = { Boolean: false }
                        }
                        if (op._guarded_original_value !== undefined && np._guarded_original_value === undefined) {
                            try { np._guarded_original_value = JSON.parse(JSON.stringify(op._guarded_original_value)) } catch(_) { np._guarded_original_value = op._guarded_original_value }
                        }
                    }
                } catch(_) { /* non-fatal */ }
            }
            const restoreFormulas = (oldN, newN) => {
                if (!oldN || !newN) return
                try {
                    const ov = oldN.parameters && oldN.parameters.value
                    const nv = newN.parameters && newN.parameters.value
                    const nc = newN.parameters && newN.parameters._computed_value
                    const missingOrNull = (!nv) || isNullObj(nv)
                    if (isFormula(ov) && missingOrNull && nc) {
                        newN.parameters.value = ov // restore original formula
                    }
                } catch(_) {}
                // Preserve guarded flags across adoption so save can revert/drop UI-only changes
                copyGuardedFlags(oldN, newN)
                if (Array.isArray(oldN.children) && Array.isArray(newN.children)) {
                    const len = Math.min(oldN.children.length, newN.children.length)
                    for (let i=0;i<len;i++) restoreFormulas(oldN.children[i], newN.children[i])
                }
            }
            // Explicit fast-path for main/total (aggregate) before full traversal
            try {
                if (Array.isArray(this.currentDocument) && Array.isArray(resolved)) {
                    const findNode = (roots, name) => { for (const r of roots) if (r && r.name === name) return r; return null }
                    const oldMain = findNode(this.currentDocument, 'main')
                    const newMain = findNode(resolved, 'main')
                    if (oldMain && newMain) {
                        const oldTotal = (oldMain.children||[]).find(c=>c.name==='total')
                        const newTotal = (newMain.children||[]).find(c=>c.name==='total')
                        if (oldTotal && newTotal) {
                            const ov = oldTotal.parameters && oldTotal.parameters.value
                            const nv = newTotal.parameters && newTotal.parameters.value
                            const nc = newTotal.parameters && newTotal.parameters._computed_value
                            const missingOrNull = (!nv) || isNullObj(nv)
                            if (isFormula(ov) && missingOrNull && nc) newTotal.parameters.value = ov
                        }
                    }
                }
            } catch(_) {}
            if (Array.isArray(this.currentDocument) && Array.isArray(resolved)) {
                const len = Math.min(this.currentDocument.length, resolved.length)
                for (let i=0;i<len;i++) restoreFormulas(this.currentDocument[i], resolved[i])
            }
        } catch(_) { /* non-fatal restore */ }
        this.currentDocument = resolved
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

        try {
            if (DEBUG_MODE) console.log('🔄 Selective update triggered for fields:', changedFieldPaths)
            // TEMP DIAG: capture original paths array clone for comparison after augmentation
            const __origChangedPathsDiag = Array.isArray(changedFieldPaths) ? changedFieldPaths.slice() : []
            // TEMP DIAGNOSTIC: Detailed logging for unnamed wrapper + label propagation bug
            if (DEBUG_MODE && Array.isArray(changedFieldPaths) && changedFieldPaths.length === 1) {
                try {
                    const editPath = changedFieldPaths[0]
                    const node = this.getNodeByPath(this.currentDocument, editPath)
                    const segs = editPath.split('/');
                    const ancestors = []
                    for (let i=1;i<segs.length;i++) {
                        const p = segs.slice(0,i).join('/')
                        const n = this.getNodeByPath(this.currentDocument, p)
                        if (n) ancestors.push({ path:p, name:n.name, transparent: !!n.is_hierarchy_transparent, type: n.node_type||n.type })
                    }
                    if (DEBUG_MODE) console.log('[DIAG] Edit path', editPath, 'ancestors:', ancestors)
                    if (DEBUG_MODE && node) console.log('[DIAG] Node params before selective:', JSON.stringify(node.parameters||{}))
                } catch(_) {}
            }
            if (fieldChanges.length > 0) {
                if (DEBUG_MODE) console.log('📝 Field changes:', fieldChanges)
            }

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
                        if (DEBUG_MODE) console.log('🔧 Added base path for parameter change:', { original: p, base })
                    }
                }
                if (augmented.size !== changedFieldPaths.length) {
                    changedFieldPaths = Array.from(augmented)
                    if (DEBUG_MODE) console.log('[DIAG] changedFieldPaths augmented base-paths:', { before: __origChangedPathsDiag, after: changedFieldPaths })
                } else {
                    if (DEBUG_MODE) console.log('[DIAG] No base-path augmentation applied:', changedFieldPaths)
                }
            } catch (e) { if (DEBUG_MODE) console.warn('⚠️ Failed to augment changedFieldPaths base paths', e) }

            // Eagerly apply user edits directly to the in-memory document so any backend (or test stub)
            // operating on the serialized form sees the fresh values even if later preservation logic
            // attempts to restore prior state. This guards against cases where stale values survive
            // into the selective recompute (observed in aggregate test where B edit was not reflected).
            try {
                for (const ch of fieldChanges || []) {
                    if (!ch || !ch.path) continue
                    let n = this.getNodeByPath(this.currentDocument, ch.path)
                    if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                        try { n = this.renderer.resolveNodeByPathLoose(this.currentDocument, ch.path) } catch(_) { n = null }
                    }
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

            // Store the old document state before backend processing
            const profileStart = (typeof performance !== 'undefined' ? performance.now() : Date.now())
            let profileAt = profileStart
            // The pre-answer state, for working out which parts of the page to refresh. Only
            // the whole-document path needs it, and cloning the document measured ~250 ms on
            // a large one, so it is taken there rather than on every edit. Nothing has moved
            // in between: a newer edit would have superseded this request and returned above.
            let oldDocument = null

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
                        let n = this.getNodeByPath(this.currentDocument, ch.path)
                        if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                            try { n = this.renderer.resolveNodeByPathLoose(this.currentDocument, ch.path) } catch(_) { n = null }
                        }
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
                    values: named.map((path) => ({
                        node_path: path.split('/').filter(Boolean),
                        value: changedValuesMap[path]
                    }))
                }
                : null
            // The backend keeps the document it last produced, so it can describe the edit
            // against it - a couple of nodes instead of the ~14 MB the whole document costs to
            // move and to rebuild. It answers with the document when that is not the one this
            // page shows - something else wrote since, see `showing` - or when it has none.
            let update = null
            if (instruction) {
                this._writingByInstruction = (this._writingByInstruction || 0) + 1
                try {
                    update = await this.ask('write_overseer_values', instruction).catch((e) => {
                        // Swallowing this is what let a whole class of trouble look like a
                        // backend fault: the page falls back to sending the document, shows the
                        // new value, and nothing is written. Say so at least.
                        if (DEBUG_MODE) console.warn('[Overseer] the write was refused', e)
                        return null
                    })
                } finally {
                    this._writingByInstruction -= 1
                }
            } else {
                update = await this.ask('parse_overseer_content_selective_update', { content: await contentNow(), changedFields: changedFieldPaths, changedFieldValues: changedValuesMap }).catch(() => null)
            }
            if (instruction && update) {
                this.alreadyWritten(update)
            }
            if (update && Array.isArray(update.changes)) {
                this.tookTheText(update)
                profileAt = profileMark(`resolve (${update.changes.length} changes)`, profileAt)
                if (this._isSupersededReevaluation(reevaluationTicket)) {
                    if (DEBUG_MODE) console.log('⏭️ Dropping superseded selective update', reevaluationTicket)
                    return { domOnly: false, success: false, superseded: true }
                }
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

            // No baseline: the whole document is the answer, as before.
            oldDocument = JSON.parse(JSON.stringify(this.currentDocument))
            profileAt = profileMark('clone document', profileAt)
            let resolved = null
            const answer = (update && Array.isArray(update.nodes))
                ? { nodes: update.nodes, text: update.text }
                : await this.ask('parse_overseer_content_selective_with_text', { content: await contentNow(), changedFields: changedFieldPaths, changedFieldValues: changedValuesMap })
            resolved = answer.nodes
            this.tookTheText(answer)
            profileAt = profileMark('resolve (backend round trip)', profileAt)
            // Another edit was made while this was in flight, and a newer request already
            // carries it. This answer describes the document as it was before that edit, so
            // adopting it would silently undo it.
            if (this._isSupersededReevaluation(reevaluationTicket)) {
                if (DEBUG_MODE) console.log('⏭️ Dropping superseded selective update', reevaluationTicket)
                return { domOnly: false, success: false, superseded: true }
            }
            // Proactively augment changedFieldPaths with aggregate dependents whose formulas reference any of the changed base fields.
            // This helps ensure totals like $(L.map(|x| x/C).sum()) update immediately in the selective branch rather than relying
            // solely on later cascade diff detection (which in some nested transparent wrapper cases may miss a direct repaint).
            try {
                const addedAggs = this.findAggregateDependents(resolved, changedFieldPaths)
                if (addedAggs.length > 0) {
                    const before = changedFieldPaths.slice()
                    changedFieldPaths = Array.from(new Set([...changedFieldPaths, ...addedAggs]))
                    if (DEBUG_MODE) console.log('➕ Added aggregate dependents to changedFieldPaths:', { before, addedAggs, after: changedFieldPaths })
                    // Inject synthetic fieldChanges entries so selective DOM update path treats them like direct edits
                    try {
                        for (const ap of addedAggs) {
                            if (!fieldChanges.some(fc => fc.path === ap)) {
                                let aggNode = this.getNodeByPath(resolved, ap)
                                if (!aggNode && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                    try { aggNode = this.renderer.resolveNodeByPathLoose(resolved, ap) } catch(_) { aggNode = null }
                                }
                                let newDisplay = ''
                                if (aggNode) {
                                    try { newDisplay = this.renderer.getNodeValue(aggNode) } catch(_) {}
                                    // Fallback: extract integer/string primitives
                                    if (newDisplay == null) {
                                        const p = aggNode.parameters || {}
                                        const cv = p._computed_value || p.value
                                        if (cv && typeof cv === 'object') {
                                            if ('Integer' in cv) newDisplay = cv.Integer
                                            else if ('Float' in cv) newDisplay = cv.Float
                                            else if ('String' in cv) newDisplay = cv.String
                                        }
                                    }
                                }
                                // Mark as synthetic aggregate-driven change so we never overwrite the formula itself
                                fieldChanges.push({ path: ap, oldValue: '', newValue: String(newDisplay), _aggregateSynthetic: true })
                            }
                        }
                    } catch(_) { /* non-fatal */ }
                }
            } catch(_) { /* non-fatal */ }

            // Helper: merge recent user edits into a resolved document (TTL ~2s)
            const mergeRecentUserEdits = (doc) => {
                try {
                    const now = Date.now()
                    const ttlMs = 2000
                    if (!this._pendingUserEdits || this._pendingUserEdits.size === 0) return
                    for (const [p, rec] of this._pendingUserEdits.entries()) {
                        if (!rec) continue
                        if ((now - (rec.ts||0)) > ttlMs) { this._pendingUserEdits.delete(p); continue }
                        let n = this.getNodeByPath(doc, p)
                        if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                            try { n = this.renderer.resolveNodeByPathLoose(doc, p) } catch(_) { n = null }
                        }
                        if (n) {
                            const ov = this.coerceToOverseerValue(n, rec.value)
                            if (!n.parameters) n.parameters = {}
                            n.parameters.value = ov
                        }
                    }
                } catch(_) { /* best-effort */ }
            }
            
            // Instead of full re-render, do selective DOM updates if we have specific changed fields
            if (changedFieldPaths.length > 0) {
                if (DEBUG_MODE) console.log('🎯 Attempting selective DOM update for specific fields')
                
                // Before DOM updates, merge the user edits into the resolved doc so renderer sees new values
                try {
                    if (Array.isArray(fieldChanges) && fieldChanges.length > 0) {
                        for (const ch of fieldChanges) {
                            if (!ch || !ch.path) continue
                            let n = this.getNodeByPath(resolved, ch.path)
                            if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                try { n = this.renderer.resolveNodeByPathLoose(resolved, ch.path) } catch(_) { n = null }
                            }
                            if (n) {
                                const ov = this.coerceToOverseerValue(n, ch.newValue)
                                if (!n.parameters) n.parameters = {}
                                const existingVal = n.parameters.value
                                const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                const isPrimitiveUpdate = ov && typeof ov === 'object' && (('Integer' in ov) || ('Float' in ov) || ('String' in ov) || ('Boolean' in ov))
                                if ((ch._aggregateSynthetic || (isFormula(existingVal) && isPrimitiveUpdate && !ch._allowFormulaOverwrite))) {
                                    n.parameters._computed_value = ov
                                } else {
                                    n.parameters.value = ov
                                }
                            }
                        }
                    }
                } catch(_) { /* best-effort pre-merge for DOM update */ }

                // Try selective rendering for the changed fields using field change info
                let selectiveUpdateSuccessful = false
                try {
                    selectiveUpdateSuccessful = this.renderer.updateSelectiveFields(oldDocument, resolved, changedFieldPaths, fieldChanges)
                } catch (e) {
                    console.warn('Selective DOM update failed:', e)
                }
                
                    if (selectiveUpdateSuccessful) {
                    // If any aggregate nodes are explicitly in changedFieldPaths, force full re-render for correctness.
                    try {
                        const aggRegex = /(\.sum\s*\(|\.sum\s*$|sum\s*\(|\.reduce\s*\(|\.count\s*\(|\.map\(|map\b.*\.sum\s*\()/i
                        let hasAgg = false
                        for (const pth of changedFieldPaths) {
                            if (hasAgg) break
                            let n = this.getNodeByPath(resolved, pth)
                            if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                try { n = this.renderer.resolveNodeByPathLoose(resolved, pth) } catch(_) { n = null }
                            }
                            if (!n) continue
                            const val = n.parameters?.value
                            const comp = n.parameters?._computed_value
                            const check = (vv) => vv && typeof vv === 'object' && vv.Formula && aggRegex.test(String(vv.Formula))
                            if (check(val) || check(comp)) { hasAgg = true; break }
                        }
                        if (hasAgg) {
                            if (DEBUG_MODE) console.log('♻️  Forcing full re-render due to aggregate field(s) in changedFieldPaths')
                            this._applyResolvedDocumentWithFormulaPreservation(resolved)
                            try { this.renderer.renderDocument(this.currentDocument) } catch(e) { console.error('Render error (agg force):', e); this.showError('Render error', e) }
                            return { domOnly: false, success: true }
                        }
                    } catch(_) { /* non-fatal */ }
                    // Always refresh DOM for all fields whose values changed between old and new docs.
                    // This covers cases where callers pass dependents in changedFieldPaths (so cascade detection would skip them).
                    try {
                        const allChangedFields = this.findChangedFieldsBetweenDocuments(oldDocument, resolved)
                        if (Array.isArray(allChangedFields) && allChangedFields.length > 0) {
                            this.renderer.updateDocumentForCascadeFields(oldDocument, resolved, [], allChangedFields)
                            // If there are computed/formula-driven cascade updates (e.g. aggregate totals) not explicitly in the
                            // original changedFieldPaths, the existing targeted DOM patch logic may still miss them when the raw
                            // 'value' parameter (a Formula object) is unchanged and only _computed_value updated. To guarantee
                            // correctness for aggregates like total = $(L.map(|x| x/C).sum()), do a one-time full re-render
                            // when we detect additional changed fields outside the user edits.
                            const extraCascade = allChangedFields.filter(f => !changedFieldPaths.includes(f))
                            if (extraCascade.length > 0) {
                                if (DEBUG_MODE) console.log('♻️  Performing full document re-render due to cascade fields:', extraCascade)
                                this._applyResolvedDocumentWithFormulaPreservation(resolved)
                                try { this.renderer.renderDocument(this.currentDocument) } catch (e) { console.error('Render error (aggregate cascade re-render):', e); this.showError('Render error', e) }
                                return { domOnly: false, success: true }
                            }
                        }
                    } catch (e) {
                        if (DEBUG_MODE) console.warn('Best-effort dependent field refresh failed:', e)
                    }
                    // The backend has processed cascade dependencies, so we need to update DOM for 
                    // both the user-changed fields AND any cascade fields that were updated
                    
                    // Detect potential cascade changes and formula references
                    const hasCascadeChanges = this.detectCascadeChanges(this.currentDocument, resolved, changedFieldPaths)
                    const hasFormulaRefs = this.formulasReferenceChangedNames(resolved, changedFieldPaths)

                    // A selective resolve now recomputes every dependent value, so what is
                    // in hand is already what a full resolve would produce. This used to
                    // serialize the document and resolve it a second time, costing a second
                    // backend pass and two more transfers of the entire document per edit -
                    // the bulk of the delay on a large document. The only thing that second
                    // pass did differently was discard the edit that prompted it, which is
                    // why it had to be followed by merging the edit back in.
                    if (!hasFormulaRefs && hasCascadeChanges) {
                        if (DEBUG_MODE) console.log('🔄 Cascade changes detected, updating DOM for affected fields')
                        // Get the actual cascade fields that were detected
                        const allChangedFields = this.findChangedFieldsBetweenDocuments(this.currentDocument, resolved)
                        const cascadeFields = allChangedFields.filter(field => !changedFieldPaths.includes(field))

                        // Re-run selective DOM update to include cascade fields
                        try {
                            this.renderer.updateDocumentForCascadeFields(this.currentDocument, resolved, changedFieldPaths, cascadeFields)
                        } catch (e) {
                            console.warn('Failed to update cascade fields in DOM:', e)
                        }
                    } else {
                        if (DEBUG_MODE) console.log('🔁 Dependent formulas refreshed by the selective resolve; re-rendering')
                        try { mergeRecentUserEdits(resolved) } catch(_) {}
                        this._applyResolvedDocumentWithFormulaPreservation(resolved)
                        try { this.renderer.renderDocument(this.currentDocument) } catch (e) { console.error('Render error (dependent refresh):', e); this.showError('Render error', e) }
                        profileMark('render', profileAt)
                        profileMark('TOTAL', profileStart)
                        return { domOnly: false, success: true }
                    }

                    // Merge user-changed field values into the resolved document to avoid losing edits
                    try {
                        if (Array.isArray(fieldChanges) && fieldChanges.length > 0) {
                            for (const ch of fieldChanges) {
                                let n = this.getNodeByPath(resolved, ch.path)
                                if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                    try { n = this.renderer.resolveNodeByPathLoose(resolved, ch.path) } catch(_) { n = null }
                                }
                                if (n) {
                                    const ov = this.coerceToOverseerValue(n, ch.newValue)
                                    if (!n.parameters) n.parameters = {}
                                    const existingVal = n.parameters.value
                                    const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                    const isPrimitiveUpdate = ov && typeof ov === 'object' && (('Integer' in ov) || ('Float' in ov) || ('String' in ov) || ('Boolean' in ov))
                                    if ((ch._aggregateSynthetic || (isFormula(existingVal) && isPrimitiveUpdate && !ch._allowFormulaOverwrite))) {
                                        n.parameters._computed_value = ov
                                    } else {
                                        n.parameters.value = ov
                                    }
                                }
                            }
                        }
                        // Also merge any other very recent user edits (guard against immediate follow-up refresh)
                        mergeRecentUserEdits(resolved)
                    } catch (_) { /* best-effort merge */ }
                    // Update the current document with the merged resolved result
                    // SAFETY: Preserve any existing Formula objects if selective resolution returned a Null value
                    // while providing a _computed_value (observed in test where aggregate total lost its Formula).
                    try {
                        const restoreFormulas = (oldN, newN) => {
                            if (!oldN || !newN) return
                            try {
                                const ov = oldN.parameters && oldN.parameters.value
                                const nv = newN.parameters && newN.parameters.value
                                const nc = newN.parameters && newN.parameters._computed_value
                                const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                const isNullObj = (v) => v && typeof v === 'object' && Object.prototype.hasOwnProperty.call(v,'Null')
                                const missingOrNull = (!nv) || isNullObj(nv)
                                if (isFormula(ov) && missingOrNull && nc) {
                                    // Restore original formula; keep computed result separate
                                    newN.parameters.value = ov
                                }
                            } catch(_) {}
                            if (Array.isArray(oldN.children) && Array.isArray(newN.children)) {
                                const len = Math.min(oldN.children.length, newN.children.length)
                                for (let i=0;i<len;i++) restoreFormulas(oldN.children[i], newN.children[i])
                            }
                        }
                        // Explicit fast-path: restore formula for main/total if lost
                        try {
                            const findNode = (roots, name) => {
                                for (const r of roots) if (r.name === name) return r; return null
                            }
                            if (Array.isArray(this.currentDocument) && Array.isArray(resolved)) {
                                const oldMain = findNode(this.currentDocument, 'main')
                                const newMain = findNode(resolved, 'main')
                                if (oldMain && newMain) {
                                    const oldTotal = (oldMain.children||[]).find(c=>c.name==='total')
                                    const newTotal = (newMain.children||[]).find(c=>c.name==='total')
                                    const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                    const isNullObj = (v) => v && typeof v === 'object' && Object.prototype.hasOwnProperty.call(v,'Null')
                                    if (oldTotal && newTotal) {
                                        const ov = oldTotal.parameters && oldTotal.parameters.value
                                        const nv = newTotal.parameters && newTotal.parameters.value
                                        const nc = newTotal.parameters && newTotal.parameters._computed_value
                                        if (isFormula(ov) && ( (!nv) || isNullObj(nv) ) && nc) {
                                            newTotal.parameters.value = ov
                                        }
                                    }
                                }
                            }
                        } catch(_) { /* non-fatal explicit total restore */ }
                        if (Array.isArray(this.currentDocument) && Array.isArray(resolved)) {
                            const len = Math.min(this.currentDocument.length, resolved.length)
                            for (let i=0;i<len;i++) restoreFormulas(this.currentDocument[i], resolved[i])
                        }
                    } catch(_) { /* non-fatal formula restore */ }
                    this._applyResolvedDocumentWithFormulaPreservation(resolved)
                    
                    if (DEBUG_MODE) console.log('✅ Selective update completed successfully')
                    // Post-selective safety net: Some aggregate nodes may have only _computed_value updated while their
                    // raw Formula in parameters.value stays the same (e.g., total = $(L.map(|x| x/C).sum())). In rare
                    // nested transparent wrapper cases the earlier diff logic could still miss repainting if path
                    // resolution failed or element not found. Perform a lightweight scan: compare old vs resolved for
                    // any node whose parameters.value is a Formula and whose _computed_value differs. If its path is
                    // NOT in changedFieldPaths, inject an immediate DOM refresh of that single element (or fallback
                    // to full re-render if refresh fails).
                    try {
                        const aggCandidates = []
                        const walk = (a, b, pathArr=[]) => {
                            if (!a || !b) return
                            try {
                                const av = a.parameters && a.parameters.value
                                const bv = b.parameters && b.parameters.value
                                const ac = a.parameters && a.parameters._computed_value
                                const bc = b.parameters && b.parameters._computed_value
                                const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                const valEq = this.valuesEqual(av, bv)
                                const compEq = this.valuesEqual(ac, bc)
                                if (isFormula(av) && isFormula(bv) && valEq && !compEq) {
                                    const p = pathArr.join('/')
                                    if (p && !changedFieldPaths.includes(p)) aggCandidates.push(p)
                                }
                            } catch(_) {}
                            const ach = Array.isArray(a.children) ? a.children : []
                            const bch = Array.isArray(b.children) ? b.children : []
                            for (let i=0;i<Math.min(ach.length, bch.length);i++) {
                                const an = ach[i]; const bn = bch[i]
                                if (!an || !bn) continue
                                walk(an, bn, pathArr.concat([an.name]))
                            }
                        }
                        // Support root array
                        const rootsA = Array.isArray(oldDocument) ? oldDocument : [oldDocument]
                        const rootsB = Array.isArray(resolved) ? resolved : [resolved]
                        for (let i=0;i<Math.min(rootsA.length, rootsB.length); i++) {
                            const ra = rootsA[i]; const rb = rootsB[i]
                            if (!ra || !rb) continue
                            walk(ra, rb, [ra.name])
                        }
                        if (aggCandidates.length > 0) {
                            if (DEBUG_MODE) console.log('🛠  Post-scan repainting aggregate candidates:', aggCandidates)
                            for (const p of aggCandidates) {
                                try {
                                    // Attempt single-field DOM refresh by treating as cascade update
                                    this.renderer.updateDocumentForCascadeFields(oldDocument, resolved, [], [p])
                                } catch(_) {}
                            }
                            // After targeted repaint, verify DOM reflects new computed values; if any still stale, force full re-render.
                            try {
                                let stale = false
                                for (const p of aggCandidates) {
                                    if (stale) break
                                    const pathArr = p.split('/')
                                    const el = this.renderer.scopedOne(`[data-path='${JSON.stringify(pathArr)}']`)
                                    if (!el) continue
                                    const node = this.getNodeByPath(resolved, p)
                                    const valObj = node?.parameters?._computed_value || node?.parameters?.value
                                    let expected = ''
                                    if (valObj && typeof valObj === 'object') {
                                        if ('Integer' in valObj) expected = String(valObj.Integer)
                                        else if ('Float' in valObj) expected = String(valObj.Float)
                                        else if ('String' in valObj) expected = String(valObj.String)
                                    }
                                    const displayHolder = el.querySelector('.field-value, .text-content') || el
                                    const got = (displayHolder.textContent||'').trim()
                                    if (expected && got !== expected) {
                                        stale = true
                                    }
                                }
                                if (stale) {
                                    if (DEBUG_MODE) console.log('♻️  Forcing full re-render due to stale aggregate display after targeted repaint.')
                                    this._applyResolvedDocumentWithFormulaPreservation(resolved)
                                    try { this.renderer.renderDocument(this.currentDocument) } catch(e) { console.error('Render error (agg stale fallback):', e); this.showError('Render error', e) }
                                    return { domOnly: false, success: true }
                                }
                            } catch(_) { /* non-fatal */ }
                        }
                    } catch(_) { /* non-fatal */ }
                    return { domOnly: false, success: true }
                } else {
                    if (DEBUG_MODE) console.log('🔄 Falling back to full re-render')
                    // For fallback full re-render path, also preserve user edits by merging them first
                    try {
                        if (Array.isArray(fieldChanges) && fieldChanges.length > 0) {
                            for (const ch of fieldChanges) {
                                let n = this.getNodeByPath(resolved, ch.path)
                                if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                    try { n = this.renderer.resolveNodeByPathLoose(resolved, ch.path) } catch(_) { n = null }
                                }
                                if (n) {
                                    const ov = this.coerceToOverseerValue(n, ch.newValue)
                                    if (!n.parameters) n.parameters = {}
                                    const existingVal = n.parameters.value
                                    const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                    const isPrimitiveUpdate = ov && typeof ov === 'object' && (('Integer' in ov) || ('Float' in ov) || ('String' in ov) || ('Boolean' in ov))
                                    if ((ch._aggregateSynthetic || (isFormula(existingVal) && isPrimitiveUpdate && !ch._allowFormulaOverwrite))) {
                                        n.parameters._computed_value = ov
                                    } else {
                                        n.parameters.value = ov
                                    }
                                }
                            }
                        }
                        mergeRecentUserEdits(resolved)
                    } catch(_) {}
                    this._applyResolvedDocumentWithFormulaPreservation(resolved)
                    try { this.renderer.renderDocument(this.currentDocument) } catch (e) { console.error('Render error (fallback re-render):', e); this.showError('Render error', e) }
                    // A second full resolve used to follow, re-rendering the document
                    // again when formulas referenced a changed field. The selective resolve
                    // already recomputes those dependents, so this only repeated the work.
                    return { domOnly: false, success: true }
                }
            } else {
                // No specific fields; prefer an in-place DOM update of cascade fields to preserve element identity
                try {
                    if (Array.isArray(fieldChanges) && fieldChanges.length > 0) {
                        for (const ch of fieldChanges) {
                            let n = this.getNodeByPath(resolved, ch.path)
                            if (!n && this.renderer && typeof this.renderer.resolveNodeByPathLoose === 'function') {
                                try { n = this.renderer.resolveNodeByPathLoose(resolved, ch.path) } catch(_) { n = null }
                            }
                            if (n) {
                                const ov = this.coerceToOverseerValue(n, ch.newValue)
                                if (!n.parameters) n.parameters = {}
                                    const existingVal = n.parameters.value
                                    const isFormula = (v) => v && typeof v === 'object' && v.Formula
                                    const isPrimitiveUpdate = ov && typeof ov === 'object' && (('Integer' in ov) || ('Float' in ov) || ('String' in ov) || ('Boolean' in ov))
                                    if ((ch._aggregateSynthetic || (isFormula(existingVal) && isPrimitiveUpdate && !ch._allowFormulaOverwrite))) {
                                        n.parameters._computed_value = ov
                                    } else {
                                        n.parameters.value = ov
                                    }
                            }
                        }
                    }
                    mergeRecentUserEdits(resolved)
                } catch(_) {}
                // Compute all changed fields and update DOM for them (cascade refresh)
                try {
                    const allChangedFields = this.findChangedFieldsBetweenDocuments(this.currentDocument, resolved)
                    if (Array.isArray(allChangedFields) && allChangedFields.length > 0) {
                        this.renderer.updateDocumentForCascadeFields(this.currentDocument, resolved, [], allChangedFields)
                    }
                } catch (e) {
                    console.warn('Cascade-only update failed; falling back to full re-render:', e)
                    try { this.renderer.renderDocument(resolved) } catch (e2) { console.error('Render error (cascade fallback):', e2); this.showError('Render error', e2) }
                }
                // Adopt the resolved document after DOM refresh
                this._applyResolvedDocumentWithFormulaPreservation(resolved)
                return { domOnly: false, success: true }
            }
        } catch (error) {
            // If selective update fails, fall back to full reevaluation
            console.warn('❌ Selective reevaluation failed, falling back to full update:', error)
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
                    if (DEBUG_MODE) console.log('⏭️ Dropping superseded full update', reevaluationTicket)
                    return { domOnly: false, success: false, superseded: true }
                }
                this._applyResolvedDocumentWithFormulaPreservation(resolved)
                try { this.renderer.renderDocument(this.currentDocument) } catch (e) { console.error('Render error (fallback full update):', e); this.showError('Render error', e) }
                return { domOnly: false, success: true }
            } catch (fallbackError) {
                console.error('❌ Fallback update also failed:', fallbackError)
                return { domOnly: false, success: false }
            }
        }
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

    /// The change has been written where it was made, so nothing is waiting to be saved.
    ///
    /// An edit sent as an instruction is written by the backend as part of applying it. The save
    /// that would otherwise follow would send the whole document up to say the same thing, which
    /// is the cost and the danger this removes - so the one that was scheduled is called off.
    alreadyWritten(update) {
        clearTimeout(this._saveSoonTimer)
        this.isDocumentModified = false
        this.updateTitle()
        // And take note of what the file says now.
        //
        // The baseline is what the file held when this page last heard, and it is what lets a
        // save built on a document something else has written since be refused instead of
        // overwriting it. A write made by naming a change moves the file without this page
        // sending anything, so unless it is told, the baseline is stale from the first change
        // onwards and every save that still sends text is refused - which is exactly what
        // happened: a third edit in a row, or a second tag, and the page insisted the document
        // had changed since it was opened.
        //
        // Nothing was written means the baseline still stands.
        if (!update || update.wrote !== true) return
        this.tookTheFile(update)
    }

    /// Take on what an answer says the file holds, as the baseline a later save is checked
    /// against. `file_text` appears only when the file differs from what is being shown, which is
    /// when a guarded field is in play.
    tookTheFile(update) {
        if (typeof update.file_text === 'string') {
            this._originalText = update.file_text
            this._originalVersion = null
        } else if (typeof update.file_version === 'string') {
            // Named rather than sent - see `tookTheText`. A save says it by version instead.
            this._originalText = null
            this._originalVersion = update.file_version
        } else if (typeof update.text === 'string') {
            this._originalText = update.text
            this._originalVersion = null
        } else if (typeof update.version === 'string') {
            this._originalText = null
            this._originalVersion = update.version
        }
    }

    /// Take on the text an answer describes the document by: in hand, or named by its version.
    ///
    /// An answer to a change sent as an instruction names the text rather than carrying it. The
    /// text was nearly all of every such answer - 31 KB of the 36 a press on tasks.os came back
    /// with, compressed - and it is read only when something goes the long way: a write refused
    /// and worked out from the text instead, or a save. `textInHand` fetches it then.
    tookTheText(update) {
        this._currentText = typeof update?.text === 'string' ? update.text : null
        this._textVersion = typeof update?.version === 'string' && this._currentText === null
            ? update.version
            : null
        // What the files the document mounts said when this was worked out - see `heardItReads`.
        if (typeof update?.read_from === 'string' && update.read_from) this._readFromShown = update.read_from
    }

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

    /// The version of what the file held when this page last heard, worked out from the text when
    /// it was given that - see `tookTheFile`. Null when it has neither.
    fileVersion() {
        if (this._originalVersion) return this._originalVersion
        if (typeof this._originalText !== 'string') return null
        if (this._versionOfFile?.text !== this._originalText) {
            this._versionOfFile = { text: this._originalText, version: versionOf(this._originalText) }
        }
        return this._versionOfFile.version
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
        if (this._fileHeardAt && this._fileHeardAt !== this.fileVersion()) return true
        return !!(this._readFromHeard && this._readFromShown && this._readFromHeard !== this._readFromShown)
    }

    /// Whether something here is part-way through and must not be drawn over: a change on its way
    /// to the file, or a field open for editing. Its own answer brings what else was written, so
    /// catching up waits for it - and finds, more often than not, there is nothing left to do.
    busyForCatchingUp() {
        if (this._writingByInstruction > 0 || this._saving || this._rereading || this.isDocumentModified) return true
        const shown = this.renderer && this.renderer.contentDisplay
        return !!(shown && shown.querySelector('.field-editor, .markdown-editor-container, .tag-picker'))
    }

    /// Catch up with the file once nothing is in the way, asked again until then. However many
    /// writes are heard meanwhile, it is one catch-up, to the last.
    ///
    /// Not while the page is hidden: a tab left open all day would otherwise have the server work
    /// the document out again for every write it hears, for nobody to see. It is left behind, and
    /// catches up when it is shown - see `initializeEventListeners`.
    catchUpSoon(wait = 0) {
        if (this._catchingUp || this._catchUpTimer || this.pageIsHidden()) return
        this._catchUpTimer = setTimeout(() => {
            this._catchUpTimer = null
            if (!this.currentFile || !this.behindTheFile() || this.pageIsHidden()) return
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

    pageIsHidden() {
        return typeof document !== 'undefined' && document.visibilityState === 'hidden'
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

    /// Whether a top-level node of the document says what to do when it is opened.
    runsOnLoad(nodes) {
        return (nodes || []).some((node) =>
            (node.children || []).some((c) => c.node_type === 'on' && c.name === 'load'))
    }

    /// Run what the document says to do when it is opened, for this viewer: it may set only what
    /// is theirs, so the file is never written and nothing is left to undo. A refusal is shown,
    /// and the document stays open as the file has it.
    async runOnLoad() {
        const file = this.currentFile
        try {
            const update = await this.ask('run_overseer_on_load', { path: file, ...this.showing() })
            if (!update || file !== this.currentFile) return
            this.showLooked(update)
        } catch (e) {
            this.setStatus('on load did not run', String(e?.message || e), 'warning')
        }
    }

    /// The names of the top-level nodes that say what to do on each tick of the document's clock.
    ticking(nodes) {
        return (nodes || [])
            .filter((node) => node.name && (node.children || []).some((c) => c.node_type === 'on' && c.name === 'tick'))
            .map((node) => node.name)
    }

    /// Show the node at an address, as a press on a chip standing for it would - opening its folds
    /// and tabs, scrolling to it and marking it for a moment - or say in the status line why not.
    async revealAddress(address) {
        if (!this.currentDocument || !this.renderer) return
        let path = this.renderer.pathOfAddress(address)
        // In a tab not read yet, or perhaps in one: read, and looked for again.
        if (this.renderer.stubsInDocument().length > 0 && (!path || this.renderer.stubAround(this.renderer.findNodeByPath(this.currentDocument, path)))) {
            await this.readTabsFor(path)
            path = this.renderer.pathOfAddress(address)
        }
        const why = path ? this.renderer.revealEntry(path) : 'not in this document'
        if (why) this.setStatus('Not shown', `${address}: ${why}`, 'warning')
    }

    /// Start the document's clock: one for each top-level node with an `on tick`, beating as often
    /// as its `tick=` says - for as long as the document is open here, and only then.
    ///
    /// The clock is the page's, not the document's: a tick may set only what is this viewer's, so
    /// each page that has the document open steps its own state and the file is never written.
    /// Ticks never overlap - the next is counted from when the last was answered - and a beat that
    /// finds the page hidden, or part-way through a change, is let go.
    startTheClock() {
        this.stopTheClock()
        const owners = this.ticking(this.currentDocument)
        if (!owners.length) return
        const clock = { file: this.currentFile, timers: new Map() }
        this._clock = clock
        for (const owner of owners) this.tickSoon(clock, owner)
    }

    stopTheClock() {
        const clock = this._clock
        if (!clock) return
        this._clock = null
        for (const timer of clock.timers.values()) clearTimeout(timer)
    }

    /// How often the node's clock beats now, in milliseconds, or null while it is stopped. `tick=`
    /// is often a formula - a flag turned over by a button starts and stops it - so it is read
    /// again before every beat.
    tickIntervalOf(owner) {
        const node = (this.currentDocument || []).find((n) => n.name === owner)
        const ms = node ? millisecondsSaid(this.renderer.getParameterValue(node, 'tick')) : null
        return ms ? Math.max(ms, TICK_AT_MOST_EVERY) : null
    }

    tickSoon(clock, owner) {
        if (this._clock !== clock) return
        const interval = this.tickIntervalOf(owner)
        // A stopped clock is looked at again now and then, to start when its `tick=` says so.
        clock.timers.set(owner, setTimeout(() => this.tick(clock, owner, interval), interval ?? TICK_STOPPED_LOOK))
    }

    async tick(clock, owner, interval) {
        clock.timers.delete(owner)
        if (this._clock !== clock || this.currentFile !== clock.file) return
        if (interval == null || this.tickIntervalOf(owner) == null || document.hidden || this.busyForCatchingUp()) {
            this.tickSoon(clock, owner)
            return
        }
        const shown = this.showing()
        try {
            const update = await this.ask('run_overseer_tick', { path: clock.file, owners: [owner], ...shown })
            // Dropped, as a catch-up's is, when something began here meanwhile: it describes the
            // page as it was before that, and what began brings the viewer's state with it.
            if (update && this._clock === clock && this.currentFile === clock.file && !this.busyForCatchingUp()
                && JSON.stringify(this.showing()) === JSON.stringify(shown)) this.showLooked(update)
        } catch (e) {
            // Said once, and that clock stopped: a refusal comes back the same on every beat.
            if (this._clock === clock) this.setStatus('on tick did not run', String(e?.message || e), 'warning')
            return
        }
        this.tickSoon(clock, owner)
    }

    /// Take an answer that is the whole document, and draw it again left scrolled where it was.
    showWhole(update) {
        this.tookTheText(update)
        this.tookTheFile(update)
        const display = this.renderer && this.renderer.contentDisplay
        const scrolled = { page: window.scrollY, display: display ? display.scrollTop : 0 }
        this._applyResolvedDocumentWithFormulaPreservation(update.nodes)
        this.renderer.renderDocument(this.currentDocument)
        if (display) display.scrollTop = scrolled.display
        if (window.scrollY !== scrolled.page) window.scrollTo(window.scrollX, scrolled.page)
    }

    /// Show one window more of a list, for this page alone.
    ///
    /// Nothing is written: how far back somebody reads is kept against their session, so the
    /// file, the bot and every other page still see the window the document states. The answer is
    /// the whole document, worked out with the wider window.
    ///
    /// With `until`, a key of the list: that entry is drawn for this page whatever the window
    /// says, and no window more - what a chip naming an entry not drawn asks for. Says whether
    /// the document was drawn again.
    ///
    /// An answer that comes back after the page moved on - an edit made, a catch-up taken - is
    /// not drawn over it: it was worked out from the file as it stood before. The server keeps
    /// what was asked for against this page, so a catch-up brings it instead, described against
    /// what the page shows; with an editor open, the next catch-up does.
    async showMoreOf(listPath, until = null) {
        const file = this.currentFile
        if (!file) return false
        const shown = JSON.stringify(this.showing())
        const wholeTabs = wholeTabsIn(this.currentDocument)
        const args = { path: file, listPath, whole_tabs: wholeTabs, wholeTabs }
        if (until !== null && until !== undefined) args.until = String(until)
        const update = await this.ask('show_more_of_overseer_list', args)
        if (!update || file !== this.currentFile || !Array.isArray(update.nodes)) return false
        if (this.busyForCatchingUp()) return false
        if (JSON.stringify(this.showing()) !== shown) return !!(await this.catchUp())
        this.showWhole(update)
        return true
    }

    /// Read whole a tab the page was sent as a stub, and draw it where it stands. Once at a time
    /// for each: a second ask while the first is out waits for it. True when it was drawn.
    readTab(stub) {
        if (!isStubTab(stub) || !this.currentFile) return Promise.resolve(false)
        if (!this._readingTabs) this._readingTabs = new Map()
        if (!this._readingTabs.has(stub)) {
            this._readingTabs.set(stub, this._readTab(stub, 3)
                .catch((e) => {
                    if (DEBUG_MODE) console.warn('[Overseer] reading a tab failed', e)
                    return false
                })
                .finally(() => this._readingTabs.delete(stub)))
        }
        return this._readingTabs.get(stub)
    }

    /// The tab is worked out from the text this page holds, so it fits what is around it. An
    /// answer that comes back after the page moved on - a change, a catch-up - is worked out from
    /// the text as it was, and is asked for again from the new one; so is a tab the server no
    /// longer knows the text for, once the page has caught up.
    async _readTab(stub, tries) {
        const file = this.currentFile
        const at = this.renderer.indexPathOf(this.currentDocument, stub)
        if (!at) return false
        const shown = JSON.stringify(this.showing())
        let tab = await this.ask('read_overseer_tab', { path: file, tab: at, ...this.showing() })
        if (!tab && typeof this._currentText === 'string' && JSON.stringify(this.showing()) === shown) {
            tab = await this.ask('read_overseer_tab', { path: file, tab: at, content: this._currentText })
        }
        if (file !== this.currentFile || !isStubTab(stub)) return false
        const moved = JSON.stringify(this.showing()) !== shown || this.busyForCatchingUp()
        if (!tab || moved) {
            if (tries <= 1) return false
            if (!tab && !moved) await this.catchUp()
            return this._readTab(stub, tries - 1)
        }
        const level = at.length === 1 ? this.currentDocument : this.renderer.nodeAtIndexPath(this.currentDocument, at.slice(0, -1))?.children
        if (!level || level[at[at.length - 1]] !== stub) return false
        level[at[at.length - 1]] = tab
        this.renderer.redrawStubbedTab(stub, tab)
        return true
    }

    /// Read whole every tab a node at this path could be in, for something that has to find it:
    /// the stub it is in, or every stub there is when it is not found.
    async readTabsFor(path) {
        const doc = this.currentDocument
        if (!doc) return
        const found = Array.isArray(path) ? this.renderer.findNodeByPath(doc, path) : null
        const around = found ? this.renderer.stubAround(found) : null
        const stubs = found ? (around ? [around] : []) : this.renderer.stubsInDocument()
        for (const stub of stubs) await this.readTab(stub)
    }

    /// The text of the document as this page has it, fetched by its version if an answer only
    /// named it. Null when there is neither, or the backend no longer has that version - and
    /// then whoever asked builds it from the document, as it did before answers named it.
    async textInHand() {
        if (typeof this._currentText === 'string') return this._currentText
        const version = this._textVersion
        if (!version || !this.currentFile) return null
        try {
            const text = await this.ask('load_overseer_text', { path: this.currentFile, version })
            // Kept only if nothing newer was taken on while this was being fetched.
            if (typeof text === 'string' && this._textVersion === version) {
                this._currentText = text
                this._textVersion = null
                return text
            }
        } catch (_) { /* built from the document instead */ }
        return null
    }

    /// The text to work from, read from the file when none is in hand.
    ///
    /// Every change reaches the file as it is made - as an instruction, or as text worked out
    /// from text - so the file says what the document does, short of what the person looking
    /// has set, which it never holds. The page used to send the document it holds to be
    /// serialized instead, and every node had to carry where it came from in the text for
    /// that, which was most of what every open answered. Null only without a file.
    async textToWorkFrom() {
        const held = await this.textInHand()
        if (typeof held === 'string') return held
        if (!this.currentFile) return null
        const text = await this.ask('load_overseer_file', { path: this.currentFile })
        if (typeof text !== 'string') return null
        this._currentText = text
        this._textVersion = null
        return text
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
            try {
                this._originalText = await this.ask('load_overseer_file', { path: this.currentFile })
                this._originalVersion = null
            } catch (_) { /* non-fatal */ }
        } finally {
            this._rereading = false
        }
    }

    /// The window's title, and a browser tab's: the open document by the label of its tab, or by its
    /// file's name when nothing calls it anything. The path is the drawer's to show.
    showDocumentName() {
        if (!this.currentFile) {
            document.title = 'Overseer'
            return
        }
        let name = ''
        try { name = this.drawer ? textWithoutIcons(this.drawer.nameOfCurrent()) : '' } catch (_) { /* the file's name, then */ }
        if (!name) name = String(this.currentFile).split(/[\\/]/).pop()
        document.title = `${name} - Overseer`
    }

    updateTitle() {
        const filePathElement = document.getElementById('file-path')
        
        if (this.currentFile) {
            const fileName = this.currentFile.split('\\').pop() || this.currentFile.split('/').pop()
            // No unsaved marker. It was true for a fraction of a second between a change
            // and the write that follows it - long enough to flicker, not long enough to
            // mean anything. Nobody closes a document inside that window, and a mark that
            // is always about to go away teaches you to ignore marks.
            const modifiedMarker = ''
            
            this.showDocumentName()

            if (filePathElement) {
                filePathElement.textContent = `${this.currentFile}${modifiedMarker}`
                filePathElement.style.display = 'block'
            }

            // Update status bar with current file info
            if (this.renderer && this.renderer.readOnly) {
                this.setStatus(`Reading: ${fileName}`, 'Read only', 'success')
            } else if (this.isDocumentModified) {
                this.setStatus(`Editing: ${fileName}`, 'Unsaved changes', 'warning')
            } else if (this.hasUnreadText()) {
                this.setStatus(`Editing: ${fileName}`, 'Parts of it could not be read - see the lines in red', 'warning')
            } else {
                this.setStatus(`Editing: ${fileName}`, 'All changes saved', 'success')
            }
        } else {
            document.title = 'Overseer'
            if (filePathElement) {
                filePathElement.textContent = ''
                filePathElement.style.display = 'none'
            }
            this.setStatus('Ready', 'No file open')
        }
        // Which document is open is what the drawer is told, as `host/open`: it marks it, and
        // offers to keep it.
        try { this.drawerPane && this.drawerPane.besideChanged() } catch (_) { /* the same */ }
    }

    /// Draw a document in the drawer, beside the one open - see `DocumentPane`. Answers the pane,
    /// or null where the page has nowhere to draw it.
    async openDrawerDocument(path, element = document.getElementById('drawer-document')) {
        if (!element || !path) return null
        // Asked for when wanted: the pane is an app, and this the module it is made from.
        const { DocumentPane } = await import('./pane.js')
        if (this.drawerPane) this.drawerPane.close()
        const pane = new DocumentPane(this, element)
        this.drawerPane = pane
        element.hidden = false
        await pane.open(path)
        return pane
    }

    /// Draw whoever is looking's own drawer in the pane - their `drawer.os`, or the base where they
    /// have none - as the host names it.
    async openOwnDrawer(element) {
        const where = await invoke('drawer_location')
        return where ? this.openDrawerDocument(String(where), element) : null
    }

    closeDrawerDocument() {
        if (!this.drawerPane) return
        const element = this.drawerPane.element
        this.drawerPane.close()
        this.drawerPane = null
        if (element) element.hidden = true
    }

    showWelcomeScreen() {
        this.showScreen('welcome-screen')
        this.setStatus('Ready', 'Open or create a new Overseer file to get started')
    }

    showEditorScreen() {
        this.showScreen('editor-screen')
    }

    /// The page shown while a document is on its way: `pages/loading.os`.
    showLoadingScreen() {
        this.drawPage(loadingPage, 'loading-display')
        this.showScreen('loading-screen')
    }

    showError(title, error) {
        console.error(title, error)
        const msg = error && error.message ? error.message : (typeof error === 'string' ? error : JSON.stringify(error))
        // Said as text as well, which is what shows should the page itself fail to draw.
        const said = document.getElementById('error-message')
        if (said) said.textContent = `${title}: ${msg}`
        const drawn = this.drawPage(errorPage, 'error-display', { title, message: msg })
        if (said) said.hidden = drawn
        this.showScreen('error-screen')
        this.setStatus('Error occurred', msg, 'error')
    }

    /// Draws a built-in page into the element of that id, with the values of some of its fields
    /// given: whether it was drawn.
    drawPage(page, into, values = {}) {
        const target = document.getElementById(into)
        if (!target || !this.renderer || typeof this.renderer.renderPage !== 'function') return false
        try {
            const nodes = pageInMode(page)
            for (const [name, value] of Object.entries(values)) {
                const field = pageField(nodes, name)
                if (!field) continue
                field.parameters = { ...(field.parameters || {}), value: { String: String(value) } }
                delete field.parameters._computed_value
            }
            this.renderer.renderPage(nodes, target)
            return true
        } catch (e) {
            console.warn('[Overseer] a page of its own could not be drawn', e)
            return false
        }
    }

    showScreen(screenId) {
        // Hide all screens
        document.querySelectorAll('.screen').forEach(screen => {
            screen.classList.remove('active')
        })
        
        // Show the target screen
        const screen = document.getElementById(screenId)
        if (screen) screen.classList.add('active')
    }



    /// Whether the parser passed over text of the open document it could not read - see
    /// `drawInheritError`. Said in the status line too, which would otherwise call such a
    /// document saved and well.
    hasUnreadText() {
        const walk = (nodes) => Array.isArray(nodes) && nodes.some((node) =>
            (node.parameters && node.parameters._parse_error !== undefined) || walk(node.children))
        return walk(this.currentDocument)
    }

    setStatus(message, info = '', type = 'info') {
        const statusMessage = document.getElementById('status-message')
        const statusInfo = document.getElementById('status-info')
        
        statusMessage.textContent = message
        statusInfo.textContent = info
        
        // Clear previous status classes
        statusMessage.classList.remove('error', 'success', 'warning')
        
        // Add appropriate status class
        if (type === 'error') {
            statusMessage.classList.add('error')
        } else if (type === 'success') {
            statusMessage.classList.add('success')
        } else if (type === 'warning') {
            statusMessage.classList.add('warning')
        }
        // The status line lives in the drawer, which may be folded away; an error still has to be seen.
        if (type === 'error') {
            try { this.drawer && this.drawer.notice(info ? `${message}: ${info}` : message) } catch (_) { /* seen in the drawer */ }
        }
    }
}

// Initialize the app when the DOM is loaded
document.addEventListener('DOMContentLoaded', () => {
    const app = new OverseerApp()

    // Started here rather than with the app, so an app made in a test does not go and read a list
    // of documents nobody asked for.
    try {
        app.account = new Account(app)
        app.account.start()
    } catch (e) {
        console.warn('[Overseer] could not tell who is looking', e)
    }
    try {
        app.drawer = new Drawer(app)
        app.drawer.start()
    } catch (e) {
        console.warn('[Overseer] the drawer could not start', e)
    }

    // Dev-only convenience: auto-enable debug UI and auto-open a file if configured
    try {
        const isDev = (typeof window !== 'undefined') && (import.meta && import.meta.env && import.meta.env.DEV)
    // Do not force-enable debug in dev; user can opt-in via ?debug=1

        // Determine autofile from query, localStorage, or dev default
        const qs = (() => {
            try { return new URLSearchParams(window.location.search) } catch { return new URLSearchParams('') }
        })()
        const autoFile = qs.get('autofile')
        // Only honor explicit query param; ignore any stale localStorage-based auto-loads
        // Guard against relative paths which may not resolve reliably across environments
        const looksAbsolute = (p) => typeof p === 'string' && (/^[a-zA-Z]:\\/.test(p) || /^\\\\/.test(p) || /^\//.test(p))
        if (autoFile && looksAbsolute(autoFile)) {
            app.loadFile(autoFile)
        }
        // The drawer is whoever is looking's own drawer document, unless the address names
        // another document to draw there in its place.
        const inDrawer = qs.get('drawer')
        if (inDrawer && inDrawer !== 'own') {
            app.openDrawerDocument(inDrawer).catch((e) => console.warn('[Overseer] the document in the drawer could not open', e))
        } else {
            app.openOwnDrawer().catch((e) => console.warn('[Overseer] the drawer could not open', e))
        }
    } catch {}
    
    // Global error surfacing to avoid silent crashes
    try {
        window.addEventListener('error', (e) => {
            const msg = e?.error?.message || e?.message || 'Unknown error'
            console.error('Global error:', e?.error || e)
            try { app.setStatus('Runtime error', msg, 'error') } catch {}
        })
        window.addEventListener('unhandledrejection', (e) => {
            const reason = e?.reason
            const msg = (reason && (reason.message || (typeof reason === 'string' ? reason : JSON.stringify(reason)))) || 'Unhandled promise rejection'
            console.error('Unhandled promise rejection:', reason)
            try { app.setStatus('Unhandled error', msg, 'error') } catch {}
        })
    } catch {}
})
