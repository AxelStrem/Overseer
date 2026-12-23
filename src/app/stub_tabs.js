// What the page was not sent whole - a tab or a fold held as a stub, the entries a list's window
// leaves out - read when something needs it.
import { isStubTab, wholeTabsIn, stubPathsIn, chipRecordsIn, chipKeysMoved } from '../tab_stubs.js'
import { DEBUG_MODE } from './shared.js'

export class StubTabMethods {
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
}
