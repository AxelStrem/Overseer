import { invoke } from '@tauri-apps/api/core'
import { OverseerRenderer, fillThinned } from './renderer.js'
import { FileManager } from './file-manager.js'
import { Drawer } from './drawer.js'
import { Account } from './account.js'
import { onReturn } from './presence.js'
import { installParts } from './install_parts.js'
import { AdoptingMethods } from './app/adopting.js'
import { FileMethods } from './app/files.js'
import { EditMethods } from './app/edits.js'
import { TextMethods } from './app/text.js'
import { FollowingMethods } from './app/following.js'
import { ClockMethods } from './app/clock.js'
import { StubTabMethods } from './app/stub_tabs.js'
import { SourceViewMethods } from './app/source_view.js'
import { ScreenMethods } from './app/screens.js'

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
}

installParts(OverseerApp, [
    AdoptingMethods,
    FileMethods,
    EditMethods,
    TextMethods,
    FollowingMethods,
    ClockMethods,
    StubTabMethods,
    SourceViewMethods,
    ScreenMethods,
], 'the app')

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
