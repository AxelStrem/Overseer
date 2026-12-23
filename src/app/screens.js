// What the page shows around the document: its name and title, the screens, the status line, and
// the document in the drawer.
import { invoke } from '@tauri-apps/api/core'
import { textWithoutIcons, fillThinned } from '../renderer.js'
// The page's own pages, as Overseer documents worked out ahead of time in the shipped theme, light
// and dark: there is no server to work them out while a document loads, nor often when an error is
// shown. See `src/pages` and the test `the_built_in_pages_are_bundled_resolved`.
import loadingPage from '../pages/loading.json'
import errorPage from '../pages/error.json'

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

export class ScreenMethods {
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
        const { DocumentPane } = await import('../pane.js')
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
        // Fetched meanwhile for `openDrawerDocument`, which is what says so if it cannot be had.
        import('../pane.js').catch(() => {})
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
