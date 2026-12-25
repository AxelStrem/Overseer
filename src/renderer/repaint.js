import { PROFILE } from '../profile.js'

// Repainting nodes and entries in place, rather than rebuilding the document around them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class RepaintMethods {
    /// Let charts animate again, for when a different document is opened.
    resetChartAnimations() {
        this._animatedCharts = new Set()
    }

    // Link proxies whose target has moved.
    //
    // A proxy declares (link="/History[key=$(../selected_date)]") and resolves that at render
    // time. The server sends the link worked out (`_computed_link`), but a document worked out
    // without it is read here, and then changing the date moves what it shows without changing
    // the proxy node at all - a described change would repaint the date and leave the day's
    // contents showing yesterday. So each proxy is followed again and compared with what it
    // followed when drawn (`__overseer_link`): one pass over a handful of proxies, against a
    // full render otherwise.
    linkProxiesThatMoved(doc) {
        const moved = []
        const rawLink = (p) => {
            if (!p || p.link === undefined) return null
            const v = p.link
            return (v && typeof v === 'object' && v.String !== undefined) ? v.String : v
        }
        const visit = (nodes) => {
            for (const node of nodes || []) {
                if (!node || typeof node !== 'object') continue
                const p = node.parameters || {}
                const link = rawLink(p)
                if (link !== null && link !== undefined && Array.isArray(node.__overseer_path)) {
                    try {
                        const { computedLink } = this.resolveLinkTarget(link, node.__overseer_path, this.workedOutLink(node))
                        if (computedLink !== undefined && String(computedLink) !== String(node.__overseer_link)) {
                            moved.push(node)
                        }
                    } catch (_) { /* an unresolvable link is not a moved one */ }
                }
                if (Array.isArray(node.children)) visit(node.children)
            }
        }
        visit(Array.isArray(doc) ? doc : [doc])
        return moved
    }

    // Repaint just these nodes, rather than rebuilding the document around them.
    //
    // Rendering a large document measured about two seconds for 15,000 elements, and a field
    // edit changes a couple of them. A node remembers where it was rendered, so the subtree
    // can be replaced in place. A node that has never been rendered - or one whose place is
    // unknown - means falling back to a full render, which is correct but is the thing being
    // avoided, so it is worth knowing when it happens.
    repaintNodes(nodes, document_) {
        const doc = document_ || (this.app && this.app.currentDocument)
        // Lists an entry moved in - see `applyDocumentChanges`. An entry's place can be all that
        // changed about it, and then nothing else here is touched.
        const resorted = Array.isArray(nodes?.resorted) ? nodes.resorted : []
        if (!doc || !Array.isArray(nodes) || (nodes.length === 0 && resorted.length === 0)) return false
        // Whatever the document says changed, plus anything the client derives from it that
        // has moved as a result.
        const all = nodes.slice()
        try {
            for (const proxy of this.linkProxiesThatMoved(doc)) {
                if (!all.includes(proxy)) all.push(proxy)
            }
        } catch (_) { /* non-fatal */ }
        // What has been drawn afresh in this pass, so nothing inside it is drawn a second time.
        const drawn = []
        // The elements a changed theme was written on again in this pass - see `restyleContext`.
        const restyled = new Set()
        const hasLinks = !!this.scopedOne('[data-link-proxy]')
        const within = (path) => Array.isArray(path)
            && drawn.some((d) => d.length <= path.length && d.every((s, i) => s === path[i]))
        const redraw = (path) => {
            if (!Array.isArray(path) || path.length === 0 || !this.rerenderSubtree(doc, path)) return false
            drawn.push(path.slice())
            return true
        }
        for (const changed of all) {
            const node = this.drawnInPlaceOf(doc, changed)
            const path = node && node.__overseer_path
            const entries = node && node.__entries_changed
            if (node) delete node.__entries_changed
            if (within(path)) continue
            if (entries && this.repaintEntries(node, entries)) continue
            if (redraw(path)) continue
            const chain = this.ancestorsOf(doc, node)
            if (chain && this.restyleContext(doc, node, chain, restyled)) continue
            // Not on screen, and nothing to draw while it still is not: a field of a template, a
            // value that is hidden, anything under a hidden container. Every press on tasks.os
            // used to end in drawing the whole document for this, since marking a task done
            // moves the counts kept on the hidden template of a rule.
            if (chain && this.leftUndrawn(node, chain)) {
                // Left off the screen where it is, and still on it through a link: a day of a
                // hidden history drawn as the selected day carries the history's paths. A card's
                // fold opened there changed nothing that is drawn, so the card it is in is drawn
                // again. Looked for only when the page shows a link at all.
                if (hasLinks) {
                    chain.slice().reverse().some((above) => within(above.__overseer_path)
                        || (!!this.drawnElementAt(above.__overseer_path || []) && redraw(above.__overseer_path)))
                }
                continue
            }
            // To be seen now: the nearest thing above it that is on screen draws it.
            if (chain && chain.slice().reverse().some((above) => within(above.__overseer_path) || redraw(above.__overseer_path))) continue
            // Reported under the profiling flag rather than the debug one: falling back to a
            // full render is the cost this exists to avoid, so it should be visible to whoever
            // is measuring, and the debug flag needs a query string the desktop app has no way
            // to set.
            if (PROFILE) console.warn(`[profile] FULL RENDER: '${node && node.name}' is not on screen at ${JSON.stringify(path)}`)
            this.renderDocument(doc)
            return false
        }
        // Then whatever moved in its list, once everything drawn afresh is in place. A list drawn
        // again whole above is in order already.
        for (const list of resorted) {
            if (!within(list.__overseer_path) && !this.putEntriesInOrder(list)) redraw(list.__overseer_path)
        }
        // A calendar draws the entries of a list over its days, and they may have just changed.
        if (this.scopedOne('.overseer-calendar[data-calendar-events]')) try {
            // A field never drawn - hidden in its entry - is known by the nearest node above it
            // that was.
            const drawnPath = (n) => n && (n.__overseer_path
                || (this.ancestorsOf(doc, n) || []).slice().reverse().map((a) => a.__overseer_path).find(Array.isArray))
            this.arrangeCalendarEventsTouching([...all.map(drawnPath), ...resorted.map(drawnPath)])
        } catch (_) { /* never break a repaint over a view */ }
        // An entry repainted in a board stays in the column it was drawn in until asked again.
        try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
        return true
    }

    /// What is drawn for a node that changed: the node, or for a plot the chart it is in. A plot is
    /// never drawn itself - its chart draws its figures from it - so a plot whose numbers alone
    /// moved, a pie's `_computed_amount` after an entry was added, was taken for something off
    /// the screen and its chart kept the old figures until a reload. A line chart seemed to follow
    /// only because its bounds, kept on the chart, usually moved too.
    drawnInPlaceOf(doc, node) {
        const type = String(node?.node_type || node?.type || '').toLowerCase()
        if (type !== 'plot') return node
        const chain = this.ancestorsOf(doc, node)
        const chart = chain && chain[chain.length - 1]
        return chart && String(chart.node_type || chart.type || '').toLowerCase() === 'chart' ? chart : node
    }

    /// Put a list's entries on screen back in the order it shows them, by moving them.
    ///
    /// An entry whose sort key moves is repainted where it stands, and nothing else here asked
    /// where it should stand now. So an exercise marked done stayed at the top of a list sorted by
    /// when each was last done, until the page was reloaded - and seemed to work before only
    /// because something else in the same answer drew the whole document again. Moved rather
    /// than drawn: the elements are right, only their order is not.
    putEntriesInOrder(list) {
        const path = list && list.__overseer_path
        if (!Array.isArray(path) || path.length === 0 || list.node_type !== 'list') return false
        if (this.entriesAreTabs(list)) return false
        const element = this.drawnElementAt(path, 'overseer-list')
        if (!element) return false
        if (this.treeOf(list)) {
            this.arrangeTree(element, list)
            return true
        }
        const drawnFor = new Map()
        for (const el of element.children) {
            const uid = el.getAttribute('data-uid')
            if (uid) drawnFor.set(uid, el)
        }
        // Sorted anew, a list that shows its last few may show others.
        const stashed = this.stashedEntries(list, path)
        if (stashed.length > 0) {
            const shown = this.inDisplayOrder(list)
                .filter((node) => this.shouldRenderChild(list, node) && !stashed.includes(node))
            if (shown.some((node) => !drawnFor.has(String(node.__uid)))) return false
        }
        const ordered = this.inDisplayOrder(list)
            .map((node) => (node && node.__uid && drawnFor.get(node.__uid)) || null)
            .filter(Boolean)
        if (ordered.length < 2) return true
        const now = Array.from(element.children).filter((el) => ordered.includes(el))
        if (now.every((el, i) => el === ordered[i])) return true
        // Where the entries end, so anything after them - a line saying how many are left out -
        // stays after them, and anything before - a table's heading - stays before.
        const after = now[now.length - 1].nextSibling
        for (const el of ordered) element.insertBefore(el, after)
        return true
    }

    /// The nodes above this one, outermost first - found by looking, since a node does not know its
    /// parent. Null when it is not in the document.
    ancestorsOf(doc, target) {
        const chain = []
        const look = (nodes) => {
            for (const n of nodes || []) {
                if (n === target) return true
                chain.push(n)
                if (look(n.children)) return true
                chain.pop()
            }
            return false
        }
        return look(doc) ? chain : null
    }

    /// A theme that changed, written again where it is said, with nothing drawn again: what it
    /// changes, the page takes from the variables it writes. A backdrop that follows a count - the
    /// Game of Life's glow follows its population - used to draw the whole document again on every
    /// tick, which started every motion on the page over. Its own `motion` and `fonts` are read as
    /// things are drawn, so a change there is drawn again as before.
    restyleContext(doc, node, chain, restyled) {
        const isContext = (n) => (n?.node_type || n?.type) === 'context'
        const at = isContext(node) ? chain.length : chain.findIndex(isContext)
        if (at < 0) return false
        const context = at < chain.length ? chain[at] : node
        if (!this.isContextCopy(context)) return false
        // What a view declares for a day is drawn in the view alone, which lays it over the day
        // where it shows it - see `dayAsViewed`.
        if (this.viewCopyFor(context) !== null) {
            if (!restyled.has('calendar views')) {
                restyled.add('calendar views')
                this.restyleCalendarViews(doc)
            }
            return true
        }
        const key = at < chain.length ? (chain[at + 1] || node) : null
        if (context.name === 'theme' && (!key || key.name === 'motion' || key.name === 'fonts')) return false
        const owner = at > 0 ? chain[at - 1] : null
        // An unnamed container shares its address with its parent's, so only its uid tells its
        // element apart.
        const element = !owner ? this.styleTop()
            : owner.__uid ? this.scopedOne(`[data-uid="${String(owner.__uid).replace(/[\\"]/g, '\\$&')}"]`) : null
        if (!element) return false
        if (restyled.has(element)) return true
        restyled.add(element)
        if (!owner) this.applyDocumentContexts(doc)
        else this.applyContexts(element, owner.children)
        return true
    }

    /// Whether a node is left off the screen as things stand, by itself or by anything above it -
    /// by the same rules drawing it would follow.
    leftUndrawn(node, chain) {
        const links = [...chain, node]
        for (let i = 0; i < links.length; i++) {
            const n = links[i]
            if (typeof n?.name === 'string' && n.name.startsWith('_')) return true
            if (i > 0) {
                if (!this.shouldRenderChild(links[i - 1], n) || this.isStashed(links[i - 1], n)) return true
                continue
            }
            const hidden = this.getParameterValue(n, 'hidden')
            if ((hidden === true || String(hidden).toLowerCase() === 'true') && !this.isOpenForEditing(n)) return true
        }
        return false
    }

    /// Draw what a list's new entries changed, rather than the list: those sent new put in where
    /// the list sorts them, those gone taken off, those kept left as they are - see the `entries`
    /// change in `applyDocumentChanges`. A history of tasks is most of what that page draws, and
    /// drawing it again for one entry more was most of what marking a task done cost the page.
    ///
    /// False when it cannot be done this way, and the list is drawn again whole: an entry was
    /// renamed, and its elements carry the old name in their paths; the list changed in some other
    /// way as well; it is a table, which lays its rows out across the list; or what is on screen
    /// does not come out in the order the list sorts.
    repaintEntries(list, change) {
        const path = list.__overseer_path
        if (!Array.isArray(path) || path.length === 0 || change.renamed || change.whole) return false
        const view = String(this.getParameterValue(list, 'view') || '')
        if (view === 'table' || view === 'board' || view === 'canvas' || view === 'timeline') return false
        // A tree works out where each entry stands from the others - see `arrangeTree`.
        if (this.treeOf(list)) return false
        // Entries that are tabs are drawn as one system, not as rows of the list.
        if (this.entriesAreTabs(list)) return false
        const element = this.drawnElementAt(path, 'overseer-list')
        if (!element) return false
        // Each entry's element, by the uid it was drawn with - looked up once, since a history
        // holds hundreds and asking each element in turn for each entry costs their square.
        const drawnFor = new Map()
        for (const el of element.children) {
            const uid = el.getAttribute('data-uid')
            if (uid) drawnFor.set(uid, el)
        }
        const entryElement = (node) => (node && node.__uid && drawnFor.get(node.__uid)) || null

        for (const gone of change.dropped || []) {
            const drawnGone = entryElement(gone)
            drawnGone?.remove()
            this.letGoOfDrawn(drawnGone)
            if (gone && gone.__uid) drawnFor.delete(gone.__uid)
        }

        const ordered = this.inDisplayOrder(list)
        const stashed = new Set(this.stashedEntries(list, path))
        const inherited = { backgroundColor: this.colourHandedAt(element) }
        for (const node of change.added || []) {
            if (!this.shouldRenderChild(list, node) || stashed.has(node)) continue
            const at = ordered.indexOf(node)
            const next = ordered.slice(at + 1).map(entryElement).find(Boolean) || null
            const last = next ? null : ordered.slice(0, at).map(entryElement).filter(Boolean).pop() || null
            // With nothing drawn either side there is nowhere to say it goes.
            if (!next && !last) return false
            const wrapper = document.createElement('div')
            this.renderNode(node, wrapper, inherited, this.childPathFor(list, node, path))
            const fresh = wrapper.firstElementChild
            if (!fresh) continue
            if (next) element.insertBefore(fresh, next)
            else last.after(fresh)
            if (node.__uid) drawnFor.set(node.__uid, fresh)
        }

        // What is on screen, in the order the list sorts - or it is drawn again.
        const sorted = ordered.map(entryElement).filter(Boolean)
        const entries = new Set(sorted)
        const onScreen = Array.from(element.children).filter((el) => entries.has(el))
        if (onScreen.length !== sorted.length || onScreen.some((el, i) => el !== sorted[i])) return false
        // An entry the list now shows among its last, with one after it gone, is not drawn yet. One
        // that a new entry has pushed past them stays where it is until the list is drawn again:
        // it may be the comment being answered.
        if (this.showLastOf(list)) {
            if (ordered.some((node) => this.shouldRenderChild(list, node) && !stashed.has(node) && !entryElement(node))) return false
            this.drawEarlierLine(element, list, path)
        }
        try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
        return true
    }

    /// The element drawn for this path, preferring one of this class and the one nearest the top.
    drawnElementAt(pathArray, expectedClass) {
        // Compared as the text it was written as - see `renderNode` - rather than read back from
        // every element on the page, which on tasks.os is thousands of paths parsed per repaint.
        const wanted = JSON.stringify(pathArray)
        let matches
        try {
            const quoted = wanted.replace(/\\/g, '\\\\').replace(/"/g, '\\"')
            matches = Array.from(this.scopedAll(`[data-path="${quoted}"]`))
        } catch (_) {
            matches = Array.from(this.scopedAll('[data-path]')).filter((el) => el.getAttribute('data-path') === wanted)
        }
        // A calendar's bar is another drawing of an entry, at the entry's address; what is drawn
        // again by address is the list's own, and the calendar draws its bars again after - see
        // `arrangeCalendarEventsTouching`.
        matches = matches.filter((el) => !el.closest('.calendar-events'))
        if (matches.length === 0) return null
        let candidates = matches
        if (expectedClass) {
            const typed = matches.filter((el) => el.classList && el.classList.contains(expectedClass))
            if (typed.length > 0) candidates = typed
        }
        let el = null
        let bestDepth = Number.POSITIVE_INFINITY
        for (const cand of candidates) {
            let depth = 0, cur = cand
            while (cur && cur !== document.body) { depth++; cur = cur.parentElement }
            if (depth < bestDepth) { bestDepth = depth; el = cand }
        }
        return el
    }
}
