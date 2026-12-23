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
import { OverseerRenderer, textWithoutIcons, nodeFitsAddress, millisecondsSaid, isWrapperNode, plainOf, fillThinned } from './renderer.js'
import { FileManager } from './file-manager.js'
import { Drawer } from './drawer.js'
import { Account } from './account.js'
import { isUnattended, onReturn, sayPaused } from './presence.js'
import { isStubTab, stubAbove, outOfViewAbove, wholeTabsIn, rememberedWholeTabs, stubPathsIn, holdsChipRecords, chipRecordsIn, chipKeysMoved } from './tab_stubs.js'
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
// How long a catch-up waits when it is a touch that ends the page's being unattended: drawn between
// a press and its release, it could take the button away from under the press. The press's own write
// goes first then, and the catch-up waits for it.
const AFTER_A_TOUCH = 300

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
        // A page nobody uses does not follow its document - see `heldBack` - so it does once
        // somebody is there again.
        this._stopAwaitingReturn = onReturn((byTouch) => this.somebodyIsBack(byTouch))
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
        return Promise.resolve(invoke(...command)).then(fillThinned)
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
                // Kept as the server sent it, which is bare for the four plain kinds; the server
                // reads a value back only in its tag, which the field's type gives.
                out.push({ path: path.join('/'), value: this.coerceToOverseerValue(n, p._guarded_original_value) })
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
                : plainOf(before.mutable)
            if (mode !== 'guarded') return

            const same = this.valuesEqual(before.value, incoming.value)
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
        const unseen = new Set(['_explicit_overrides', '_explicit_child_override', '_uid',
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
        // What the page reads of it meanwhile - the records a chip is drawn from - is read again
        // as a stub, once this change is in - see `readStubAgain`. Nor does an entry a window
        // leaves out, which the page holds cut down to its own fields - see `outOfViewAbove`.
        const passedBy = new Set()
        changes = (changes || []).filter((change) => {
            const stub = stubAbove(doc, change.path || [])
            if (stub) passedBy.add(stub)
            return !stub && !outOfViewAbove(doc, change.path || [])
        })
        if (doc === this.currentDocument) {
            const stale = [...passedBy].filter(holdsChipRecords)
            if (stale.length > 0) setTimeout(() => { for (const stub of stale) this.readStubAgain(stub) }, 0)
        }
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
        // The source editor's own history, even while it is read-only and its content is not
        // contenteditable.
        if (typing && typing.closest && typing.closest('.cm-editor')) return
        event.preventDefault()
        this.undoLastChange()
    })
    // Ctrl+U, the browser's "view source": the document's source under it, when the viewer may
    // read its text - see `toggleSource`.
    document.addEventListener('keydown', (event) => {
        if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey || String(event.key).toLowerCase() !== 'u') return
        if (!this.sourceAccess()) return
        event.preventDefault()
        this.toggleSource()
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
            // The version an answer named was the last document's: this one's is worked out from
            // its text - see `fileVersion`.
            this._originalVersion = null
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
            this.setStatus('Failed to save file', error.message, 'error')
            this.showError('Failed to save file', error)
        }
    }

    /// The node of the document in hand at a drawn path joined with `/`, as the page's edits name
    /// it - see `OverseerRenderer.findNodeByPath`.
    nodeAtDrawnPath(fieldPath) {
        if (!this.renderer || !this.currentDocument || fieldPath == null) return null
        return this.renderer.findNodeByPath(this.currentDocument, String(fieldPath).split('/'))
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
                    // A worked-out 0, false or "" comes bare, and is a value all the same.
                    const missingOrNull = nv === undefined || nv === null || isNullObj(nv)
                    if (isFormula(ov) && missingOrNull && nc !== undefined && nc !== null) {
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
                return { domOnly: false, success: false, superseded: true }
            }
            this.drawWhole(answer)
            profileMark('render', profileAt)
            return { domOnly: false, success: true }
        } catch (error) {
            // If selective update fails, fall back to full reevaluation
            console.warn('Selective reevaluation failed, falling back to a full one:', error)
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
        this.fileMovedForTheSource(this.fileVersion())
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
        // In a tab or a fold not read yet, or perhaps in one: read, and looked for again - as
        // many times as there are stubs one inside another on the way.
        for (let tries = 0; tries < 8 && this.renderer.stubsInDocument().length > 0; tries++) {
            if (path && !this.renderer.stubAround(this.renderer.findNodeByPath(this.currentDocument, path))) break
            if (!(await this.readTabsFor(path, address))) break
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
    /// finds nobody using the page, or it part-way through a change, is let go.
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
        if (interval == null || this.tickIntervalOf(owner) == null || this.heldBack() || this.busyForCatchingUp()) {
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
        // A fold is filled in where it stands, so that whatever holds it - a row drawn, a
        // narrowing that has read its texts - goes on holding the same node.
        if (!this.renderer.isTab(stub)) {
            for (const key of Object.keys(stub)) if (!key.startsWith('__')) delete stub[key]
            Object.assign(stub, tab)
            const path = Array.isArray(stub.__overseer_path) ? stub.__overseer_path : null
            if (!path || !this.renderer.rerenderSubtree(this.currentDocument, path)) {
                this.renderer.renderDocument(this.currentDocument)
            }
            try { this.renderer.applyFilters() } catch (_) { /* never break a repaint over a filter */ }
            return true
        }
        level[at[at.length - 1]] = tab
        this.renderer.redrawStubbedTab(stub, tab)
        return true
    }

    /// Read a stub again as a stub, from the text this page now holds, for a change that fell
    /// inside it: the records its lists give chips are taken, and the chips they changed drawn
    /// again. A project item finished went into History on a tab held as a stub, left Items, and
    /// its chips drew uncoloured until a reload. Once at a time for each, as `readTab`; a stub read
    /// whole meanwhile holds its entries, and needs nothing.
    readStubAgain(stub) {
        if (!isStubTab(stub) || !this.currentFile) return Promise.resolve(false)
        if (!this._restubbing) this._restubbing = new Map()
        if (!this._restubbing.has(stub)) {
            this._restubbing.set(stub, this._readStubAgain(stub, 3)
                .catch((e) => {
                    if (DEBUG_MODE) console.warn('[Overseer] reading a stub again failed', e)
                    return false
                })
                .finally(() => this._restubbing.delete(stub)))
        }
        return this._restubbing.get(stub)
    }

    async _readStubAgain(stub, tries) {
        const file = this.currentFile
        const at = this.renderer.indexPathOf(this.currentDocument, stub)
        if (!at) return false
        const shown = JSON.stringify(this.showing())
        const args = { path: file, tab: at, as_stub: true }
        let fresh = await this.ask('read_overseer_tab', { ...args, ...this.showing() })
        if (!fresh && typeof this._currentText === 'string' && JSON.stringify(this.showing()) === shown) {
            fresh = await this.ask('read_overseer_tab', { ...args, content: this._currentText })
        }
        if (file !== this.currentFile || !isStubTab(stub)) return false
        if (!fresh || JSON.stringify(this.showing()) !== shown) {
            if (tries <= 1) return false
            return this._readStubAgain(stub, tries - 1)
        }
        if (this.renderer.indexPathOf(this.currentDocument, stub)?.join() !== at.join()) return false
        const before = chipRecordsIn(stub)
        // The node stays the one the tab bar and the drawn page hold; only what it keeps changes.
        stub.children = Array.isArray(fresh.children) ? fresh.children : []
        const moved = chipKeysMoved(before, chipRecordsIn(stub))
        if (moved.size > 0) this.renderer.redrawChipsOf(moved)
        return true
    }

    /// Ask what the fields of the names wanted hold under each stub - `wanted`, a map from a stub
    /// to the names - for a box narrowing a list by a field folded away, and keep the answer where
    /// the narrowing reads it: see `stubTextsUnder`. All in one request, worked out from the text
    /// this page holds. True when an answer was kept.
    async readStubTexts(wanted) {
        const file = this.currentFile
        if (!file || !wanted || wanted.size === 0) return false
        const paths = stubPathsIn(this.currentDocument)
        const stubs = [...wanted.keys()].filter((stub) => paths.has(stub))
        if (stubs.length === 0) return false
        const names = [...new Set(stubs.flatMap((stub) => [...wanted.get(stub)]))]
        const shown = JSON.stringify(this.showing())
        const args = { path: file, stubs: stubs.map((stub) => paths.get(stub)), names }
        let texts = await this.ask('read_overseer_stub_texts', { ...args, ...this.showing() })
        if (!texts && typeof this._currentText === 'string' && JSON.stringify(this.showing()) === shown) {
            texts = await this.ask('read_overseer_stub_texts', { ...args, content: this._currentText })
        }
        if (!Array.isArray(texts) || file !== this.currentFile || JSON.stringify(this.showing()) !== shown) return false
        const said = this.renderer.stubTextsHere()
        stubs.forEach((stub, i) => {
            const asked = Object.fromEntries(names.map((name) => [name, true]))
            said.set(stub, { asked, held: (texts[i] && typeof texts[i] === 'object') ? texts[i] : {} })
        })
        return true
    }

    /// Read whole every stub a node at this path could be in, for something that has to find it:
    /// the stub it is in; when it is not found, the stub the nearest node on the way to its
    /// `address` stands in, or else every tab sent as a stub. Never every fold: a tracker sends
    /// two for each item. True when something was read.
    async readTabsFor(path, address = null) {
        const doc = this.currentDocument
        if (!doc) return false
        const found = Array.isArray(path) ? this.renderer.findNodeByPath(doc, path) : null
        let stubs
        if (found) {
            const around = this.renderer.stubAround(found)
            stubs = around ? [around] : []
        } else {
            const onTheWay = typeof address === 'string' ? this.stubOnTheWayTo(address) : null
            stubs = onTheWay ? [onTheWay] : this.renderer.stubsInDocument().filter((stub) => this.renderer.isTab(stub))
        }
        let read = false
        for (const stub of stubs) read = (await this.readTab(stub)) || read
        return read
    }

    /// The stub the nearest node found on the way to an address stands in, or null.
    stubOnTheWayTo(address) {
        const steps = String(address).split('/')
        for (let k = steps.length - 1; k > 0; k--) {
            const path = this.renderer.pathOfAddress(steps.slice(0, k).join('/'))
            if (!path) continue
            return this.renderer.stubAround(this.renderer.findNodeByPath(this.currentDocument, path))
        }
        return null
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

    /// What the viewer may do with the open document's text: `"edit"`, `"read"`, or null. A
    /// browser is told by the server - the text accesses, not editing in the page; on the desktop
    /// the person owns the disk, and any file they opened is theirs.
    sourceAccess() {
        if (!this.currentFile) return null
        const account = this.account
        if (account && account.inBrowser) return account.source || null
        return 'edit'
    }

    /// Open the source editor under the document, or close it; `open` says which, else it turns.
    /// See `source_editor.js`, loaded the first time it opens.
    async toggleSource(open) {
        const editor = this._sourceEditor
        const shown = !!(editor && editor.isOpen())
        const want = open === undefined || open === null ? !shown : !!open
        if (!want) {
            if (editor) editor.close()
            return
        }
        const access = this.sourceAccess()
        if (!access) {
            this.setStatus('The source of this document is not yours to read', '', 'warning')
            return
        }
        if (!this._sourceEditor) {
            const { SourceEditor } = await import('./source_editor.js')
            this._sourceEditor = this._sourceEditor || new SourceEditor(this, access)
        }
        this._sourceEditor.allow(access)
        await this._sourceEditor.open()
    }

    /// The file is now `version`: the source editor, if open, reads it again or says it moved on.
    fileMovedForTheSource(version) {
        const editor = this._sourceEditor
        if (editor && editor.isOpen()) editor.fileIs(version)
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
            const nodes = pageInMode(fillThinned(page))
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
