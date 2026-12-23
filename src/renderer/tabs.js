import { isStubTab, stubsIn, rememberWholeTab } from '../tab_stubs.js'

// Tabs: their headers, which one is shown, and tabs sent as stubs.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class TabMethods {
    /**
     * A tab: one page of whatever holds it.
     *
     * The tabs that share a parent are one tab system - a bar of their labels and a page each, one
     * showing at a time - standing where the first of them stands among the parent's children; see
     * `placeTab`. At the top of a document the parent is the document, and the bar is the page-wide
     * one above it. Anywhere else the system is drawn in place: in a div, in a list whose entries
     * are tabs, in another tab.
     *
     * Grouped by parent rather than by standing next to each other. Siblings are siblings, and two
     * of them being adjacent says nothing about belonging together; two tab systems at one level
     * are two divs, each holding its own.
     *
     * Only the page is made here. What the tab holds is drawn into it as into a div, and it is put
     * in its system when it is put in its parent.
     */
    createTabElement(node) {
        const page = document.createElement('div')
        page.className = 'tab-page'
        // A tab that says how to arrange what it holds is arranged so. One that says nothing is
        // drawn as a tab always was, so no document that already has tabs moves.
        const stated = this.getParameterValue(node, 'layout')
        if (stated) page.classList.add(`layout-${String(stated)}`)
        this.applyNodeStyles(page, node)
        return page
    }

    /// Put a tab's page in its parent's tab system, making the system if this is its first tab.
    placeTab(page, node, container, path) {
        // Drawn again on its own - see `repaintTab` - and put back by whoever asked for that.
        if (this._drawingOneTab === node) {
            container.appendChild(page)
            return
        }
        if (container === this.contentDisplay) {
            this.placeTopLevelTab(page, node, container)
            return
        }
        let system = Array.from(container.children).find((c) => c.classList && c.classList.contains('overseer-tabs'))
        if (!system) {
            system = document.createElement('div')
            system.className = 'overseer-tabs'
            // The parent's layout places the bar - beside the pages when the parent lays its
            // children out in a row, above them otherwise. That is all `layout` means anywhere,
            // applied to the system as one of the parent's children.
            if (container.classList.contains('layout-horizontal')) system.classList.add('tabs-beside')
            const bar = document.createElement('div')
            bar.className = 'tab-bar'
            bar.setAttribute('role', 'tablist')
            this.drawInKindLook(bar)
            const pages = document.createElement('div')
            pages.className = 'tab-pages'
            system.append(bar, pages)
            system.dataset.tabsOf = container.dataset.path || JSON.stringify((path || []).slice(0, -1))
            container.appendChild(system)
        }
        const bar = system.firstElementChild
        const pages = system.lastElementChild
        const key = system.dataset.tabsOf
        const id = this.tabIdAmong(pages.children, node)
        page.dataset.tabId = id
        pages.appendChild(page)
        bar.appendChild(this.tabHeader(node, id, () => this.showTab(bar, pages, key, id)))
        this.showTabOnArrival(bar, pages, key, id)
    }

    /// The top of a document: the page goes in the document, its header in the bar above it.
    placeTopLevelTab(page, node, container) {
        page.classList.add('tab-content')
        const bar = this.tabContainer
        // No bar - headless, or a test that leaves it out - and nothing to choose with: shown.
        if (!bar) {
            container.appendChild(page)
            return
        }
        const id = this.tabIdAmong(Array.from(container.children).filter((c) => c.classList.contains('tab-content')), node)
        page.dataset.tabId = id
        container.appendChild(page)
        const header = this.tabHeader(node, id, () => this.showTab(bar, container, 'document', id))
        const existing = Array.from(bar.children).find((b) => b.dataset && b.dataset.tabId === id)
        if (existing) bar.replaceChild(header, existing)
        else bar.appendChild(header)
        this.showTabOnArrival(bar, container, 'document', id)
    }

    /// What a tab is known by in its system: its name, numbered when another tab there has it -
    /// two unnamed tabs are both called `tab`.
    tabIdAmong(pages, node) {
        const name = node.name || 'tab'
        const taken = Array.from(pages).filter((p) => p.dataset && p.dataset.tabId !== undefined
            && (p.dataset.tabId === name || p.dataset.tabId.startsWith(`${name}#`))).length
        return taken ? `${name}#${taken}` : name
    }

    /// A tab's header: its label, and what it says on hover - its own, never what it hands down.
    tabHeader(node, id, choose) {
        const header = document.createElement('button')
        header.className = 'tab-button'
        header.setAttribute('role', 'tab')
        header.dataset.tab = node.name || ''
        header.dataset.tabId = id
        this.labelTabHeader(header, node)
        header.addEventListener('click', choose)
        return header
    }

    labelTabHeader(header, node) {
        this.setTextWithIcons(header, this.getParameterValue(node, 'label') || node.name || 'Tab')
        // A sentence. `true` would say the label, which the header already shows.
        const said = this.getParameterValue(node, 'hover-text')
        const text = (typeof said === 'string' && said !== 'true' && said !== 'false') ? said.trim() : ''
        if (text) header.dataset.hoverText = text
        else delete header.dataset.hoverText
    }

    /// Show one tab of a system and hide the rest, remembering the choice unless told not to.
    showTab(bar, pages, key, id, remember = true) {
        for (const page of pages.children) {
            if (page.dataset && page.dataset.tabId !== undefined) {
                page.style.display = page.dataset.tabId === id ? '' : 'none'
            }
        }
        for (const header of bar.children) {
            const on = !!(header.dataset && header.dataset.tabId === id)
            header.classList.toggle('active', on)
            header.setAttribute('aria-selected', on ? 'true' : 'false')
        }
        bar.dataset.showing = id
        if (remember) this.rememberTab(key, id)
        this.readTabWhenShown(pages, id)
    }

    /// Once the drawing that showed it is done - a tab shown for a moment while the drawing
    /// reaches the one chosen is not read - remember which tab of its system is shown, for the
    /// next open to ask for it whole, and read it whole if it came as a stub.
    readTabWhenShown(pages, id) {
        const page = Array.from(pages.children).find((p) => p.dataset && p.dataset.tabId === id)
        const node = page && page.dataset.uid && this._uidToNode ? this._uidToNode.get(page.dataset.uid) : null
        if (!node) return
        setTimeout(() => {
            if (!page.isConnected || page.style.display === 'none') return
            const doc = this.app && this.app.currentDocument
            const at = doc ? this.indexPathOf(doc, node) : null
            if (!at) return
            rememberWholeTab(this.app.currentFile, at)
            if (isStubTab(node) && typeof this.app.readTab === 'function') this.app.readTab(node)
        }, 0)
    }

    /// Draw the whole tab read for a stub in the stub's place, shown or hidden as it was.
    redrawStubbedTab(stub, tab) {
        const page = this.drawnElementOf(stub)
        if (!page || !page.classList.contains('tab-page') || !page.parentElement) {
            this.renderDocument(this.app.currentDocument)
            return
        }
        const path = Array.isArray(stub.__overseer_path) ? stub.__overseer_path : []
        this.repaintTab(tab, page, path, { backgroundColor: this.colourHandedAt(page.parentElement) })
        try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
        try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
    }

    /// The stub a node stands in, or null: the node itself when it is one.
    stubAround(node) {
        for (let at = node; at; at = this.parentOf(at)) {
            if (isStubTab(at)) return at
        }
        return null
    }

    /// The stubs a drawn path runs into: those on the way down to the node it names, and where a
    /// step finds nothing, the stubs among the wrappers of that level - an unnamed tab sent as a
    /// stub is passed through like any wrapper, and the step may be inside it. Empty when the path
    /// meets none.
    stubsOnPath(doc, path) {
        let chain = []
        let level = doc
        for (let i = 0; i < (path || []).length; i++) {
            const next = this.findNodeChainByPath(doc, path.slice(0, i + 1))
            if (!next) {
                const found = chain.filter(isStubTab)
                const among = (nodes) => {
                    for (const node of nodes || []) {
                        if (!node || !this.isWrapperNode(node)) continue
                        if (isStubTab(node)) found.push(node)
                        else among(node.children)
                    }
                }
                among(level)
                return found
            }
            chain = next
            level = chain[chain.length - 1].children || []
        }
        return chain.filter(isStubTab)
    }

    stubsInDocument() {
        return stubsIn(this.app && this.app.currentDocument)
    }

    /// The node at an index path, or null.
    nodeAtIndexPath(doc, path) {
        let level = doc
        let node = null
        for (const index of path || []) {
            node = level && level[index]
            if (!node) return null
            level = node.children || []
        }
        return node
    }

    /// As each tab is put in its system: the one chosen this session, as soon as it arrives; until
    /// then - or if it is gone - the first.
    showTabOnArrival(bar, pages, key, id) {
        if (!bar.dataset.showing || id === this.rememberedTab(key)) {
            this.showTab(bar, pages, key, id, false)
            return
        }
        const page = Array.from(pages.children).find((p) => p.dataset && p.dataset.tabId === id)
        if (page) page.style.display = 'none'
    }

    /// Which tab was chosen, for this document and this system, for as long as the browser tab is
    /// open - as a value marked `guarded` is the viewer's: never written to the file, never
    /// anyone else's, and still there after a reload.
    tabMemoryKey(key) {
        const file = (this.app && this.app.currentFile) || ''
        return `overseer.tab|${file}|${key}`
    }

    rememberTab(key, id) {
        if (!this._tabsChosen) this._tabsChosen = new Map()
        const at = this.tabMemoryKey(key)
        this._tabsChosen.set(at, id)
        try { sessionStorage.setItem(at, id) } catch (_) { /* this page's memory still has it */ }
    }

    rememberedTab(key) {
        const at = this.tabMemoryKey(key)
        if (this._tabsChosen && this._tabsChosen.has(at)) return this._tabsChosen.get(at)
        try { return sessionStorage.getItem(at) } catch (_) { return null }
    }

    /// Draw one tab again where it stands: its page swapped for a new one, showing or not as the old
    /// one was, and its header brought up to date - rather than drawn as the first tab of a new
    /// system in whatever it was drawn into.
    ///
    /// A tab is drawn again on its own whenever its own parameters change, which an event does
    /// every time it touches a list inside the tab: the resolver records the overrides on it.
    repaintTab(node, oldPage, path, inherited) {
        const parent = oldPage.parentElement
        if (!parent) return false
        const header = this.headerOfTabPage(oldPage)
        const wrapper = document.createElement('div')
        this._drawingOneTab = node
        try {
            this.renderNode(node, wrapper, inherited || {}, path)
        } finally {
            this._drawingOneTab = null
        }
        const fresh = wrapper.firstElementChild
        if (!fresh) {
            // Hidden since: the page and its header go.
            if (header) header.remove()
            oldPage.remove()
            this.letGoOfDrawn(oldPage)
            return true
        }
        fresh.dataset.tabId = oldPage.dataset.tabId
        if (oldPage.classList.contains('tab-content')) fresh.classList.add('tab-content')
        fresh.style.display = oldPage.style.display
        this.letGoOfDrawn(parent.replaceChild(fresh, oldPage))
        if (header) this.labelTabHeader(header, node)
        return true
    }

    /// The header that shows and hides this page.
    headerOfTabPage(page) {
        const id = page.dataset && page.dataset.tabId
        if (id === undefined) return null
        const bar = page.classList.contains('tab-content')
            ? this.tabContainer
            : page.parentElement && page.parentElement.parentElement && page.parentElement.parentElement.firstElementChild
        if (!bar) return null
        return Array.from(bar.children).find((b) => b.dataset && b.dataset.tabId === id) || null
    }

    /// Whether a list's entries are tabs, which draw as one system rather than as rows - so the
    /// ways of repainting a list entry by entry do not apply to it.
    entriesAreTabs(list) {
        return (list.children || []).some((c) => this.isTab(c))
    }

    /// Whether a node is a tab: written as one, or made from a template that is one - an entry of a
    /// list takes its template's name for a type, and keeps what it was made from beside it.
    isTab(node) {
        if (!node) return false
        if ((node.node_type || node.type || '').toLowerCase() === 'tab') return true
        return String(this.getParameterValue(node, '_original_type') || '').toLowerCase() === 'tab'
    }
}
