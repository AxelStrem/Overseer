import { textWithoutIcons } from './shared.js'
import { isStubTab } from '../tab_stubs.js'

// The filter, and narrowing a list to the entries that match.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class FilterMethods {
    /** A field the entries of a list hold, from the first entry that has it. */
    fieldIn(list, name) {
        for (const entry of (list && list.children) || []) {
            const field = this.entryField(entry, name)
            if (field) return field
        }
        return null
    }

    /**
     * The field of an entry with this name, searched all the way down but never into a handler
     * or a button. An `on change` that copies the entry elsewhere holds lines named after its
     * fields - `- labels = $(../labels)` - and a field placed before `labels` would otherwise
     * answer with that formula instead of the field.
     *
     * `within`, when given, names a list not to look into: the list an entry of a tree holds its
     * children in, whose fields are theirs and not the entry's.
     */
    entryField(entry, name, within = null) {
        const seek = (node) => {
            for (const child of (node && node.children) || []) {
                if (!child) continue
                const type = String(child.node_type || child.type || '').toLowerCase()
                if (type === 'on' || type === 'button') continue
                if (child.name === name) return child
                if (within && child.name === within && type === 'list') continue
                const found = seek(child)
                if (found) return found
            }
            return null
        }
        return seek(entry)
    }

    /**
     * What the fields named `name` hold under the stubs of an entry - folds the server sent
     * without what they hold - as far as the server has said: `values`, and `unread` when a stub
     * has not been asked yet, which is noted in `this._stubsToRead` for `applyFilters` to ask for.
     * Looked for as `entryField` looks, never into a handler, a button or the list `within`.
     */
    stubTextsUnder(entry, name, within = null) {
        const values = []
        let unread = false
        const said = this.stubTextsHere()
        const seek = (node) => {
            for (const child of (node && node.children) || []) {
                if (!child) continue
                const type = String(child.node_type || child.type || '').toLowerCase()
                if (type === 'on' || type === 'button') continue
                if (within && child.name === within && type === 'list') continue
                if (isStubTab(child) && !this.isTab(child)) {
                    const texts = said.get(child)
                    if (texts && Object.prototype.hasOwnProperty.call(texts.asked, name)) {
                        values.push(...(texts.held[name] || []))
                    } else {
                        unread = true
                        if (this._stubsToRead) {
                            if (!this._stubsToRead.has(child)) this._stubsToRead.set(child, new Set())
                            this._stubsToRead.get(child).add(name)
                        }
                    }
                    continue
                }
                seek(child)
            }
        }
        seek(entry)
        return { values, unread }
    }

    /// What the server said the stubs of this document hold, by stub, for the text the page
    /// holds now: anything said of another text is let go, since a stub takes none of the changes
    /// made inside it.
    stubTextsHere() {
        const version = JSON.stringify([this.app?.currentFile, this.app?.showing ? this.app.showing() : null])
        if (!this._stubTexts || this._stubTexts.version !== version) {
            this._stubTexts = { version, said: new WeakMap() }
        }
        return this._stubTexts.said
    }

    /// Ask the server once what the stubs `applyFilters` met hold, and narrow again when it says.
    readStubTexts(wanted) {
        if (!wanted || wanted.size === 0 || this._readingStubTexts || !this.app || typeof this.app.readStubTexts !== 'function') return
        this._readingStubTexts = true
        this.app.readStubTexts(wanted)
            .then((read) => {
                this._readingStubTexts = false
                if (read) this.applyFilters()
            })
            .catch(() => { this._readingStubTexts = false })
    }

    /// The filters applied once the drawing under way is done: once for all the narrowing boxes
    /// drawn meanwhile, and not at all when something applies them before it comes to it - as
    /// `renderDocument` does straight after drawing.
    applyFiltersSoon() {
        if (this._filtersSoon) return
        this._filtersSoon = true
        setTimeout(() => { if (this._filtersSoon) this.applyFilters() }, 0)
    }

    /** What a field holds, or what every field under a list or a group holds - handlers and buttons left out, as `entryField` leaves them. */
    valuesWithin(node) {
        const value = this.getParameterValue(node, 'value')
        if (value !== null && value !== undefined) return [String(value)]
        const found = []
        for (const child of node.children || []) {
            if (!child) continue
            const type = String(child.node_type || child.type || '').toLowerCase()
            if (type === 'on' || type === 'button') continue
            found.push(...this.valuesWithin(child))
        }
        return found
    }

    /**
     * Hide the entries of every narrowed list that the boxes narrowing it do not let through.
     *
     * Called after any render as well as on every keystroke, because a repaint replaces the
     * entries with fresh elements that know nothing about the boxes. Reading the fields from
     * the document rather than from the page: what is on screen is abbreviated, formatted and
     * sometimes hidden, and none of that is what you meant to search.
     */
    applyFilters() {
        this._filtersSoon = false
        const narrowings = this._narrowings ? [...this._narrowings.values()] : []
        if (narrowings.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!doc) return

        // The boxes that narrow each list. An entry shows when all of them let it through.
        const narrowed = new Map()
        for (const narrowing of narrowings) {
            if (narrowing.target.length === 0) continue
            const key = narrowing.target.join('/')
            if (!narrowed.has(key)) narrowed.set(key, { target: narrowing.target, boxes: [] })
            narrowed.get(key).boxes.push(narrowing)
        }

        // Every element that carries a path, gathered once. Asking the document for each entry
        // in turn instead - `querySelectorAll` per row - cost 338ms for one keystroke over 120
        // rows, which is what the document-side filter would have cost and the reason this one
        // is here at all. Several elements can share a path, because a transparent layout div
        // contributes no segment of its own.
        const byPath = new Map()
        for (const element of this.scopedAll('[data-path]')) {
            const held = byPath.get(element.dataset.path)
            if (held) held.push(element)
            else byPath.set(element.dataset.path, [element])
        }

        // The stubs whose texts a box reached for and nobody has asked for yet.
        this._stubsToRead = new Map()

        for (const { target, boxes } of narrowed.values()) {
            const list = this.findNodeByPath(doc, target)
            if (!list || !Array.isArray(list.children)) continue
            // Only the boxes holding something: an empty one lets everything through.
            const asking = boxes.filter((box) => String(box.text || '').trim() !== '')
            // Every field but a tags field holds one value, so an entry can only hold one of the
            // values picked: two handles picked ask for either, not for an entry that is both.
            const kinds = asking.map((box) => {
                const field = box.picks ? this.fieldIn(list, box.by[0]) : null
                return !!field && String(field.node_type || field.type || '').toLowerCase() !== 'tags'
            })
            const matchOf = (entry, within = null) =>
                asking.every((box, i) => this.entryMatchesNarrowing(entry, box, kinds[i], within))

            // A tree is filtered at every depth, and a match keeps its ancestors in sight - dimmed
            // where they do not match themselves - while the rest of the tree goes.
            const tree = this.treeOf(list)
            if (tree) {
                const rows = this.treeRows(list, target)
                const matches = rows.map((row) => matchOf(row.entry, tree))
                // A box that says `branch` brings everything under a match along with it. Rows
                // come parents first, so one pass down reaches every depth.
                const branching = asking.filter((box) => box.branch)
                if (branching.length > 0) {
                    const others = asking.map((box, i) => [box, i]).filter(([box]) => !box.branch)
                    const ownMatch = (entry) =>
                        others.every(([box, i]) => this.entryMatchesNarrowing(entry, box, kinds[i], tree))
                    const inBranch = rows.map(() => false)
                    rows.forEach((row, i) => {
                        const below = row.parent >= 0 && inBranch[row.parent]
                        inBranch[i] = below || branching.every((box) =>
                            this.entryMatchesNarrowing(row.entry, box, kinds[asking.indexOf(box)], tree))
                    })
                    rows.forEach((row, i) => { matches[i] = inBranch[i] && ownMatch(row.entry) })
                }
                const leadsToOne = rows.map(() => false)
                for (let i = rows.length - 1; i >= 0; i--) {
                    const parent = rows[i].parent
                    if (parent >= 0 && (matches[i] || leadsToOne[i])) leadsToOne[parent] = true
                }
                rows.forEach((row, i) => {
                    for (const element of byPath.get(JSON.stringify(row.path)) || []) {
                        element.classList.toggle('filtered-out', !matches[i] && !leadsToOne[i])
                        element.classList.toggle('tree-ancestor', !matches[i] && leadsToOne[i])
                    }
                })
            }

            for (const entry of tree ? [] : list.children) {
                const matches = matchOf(entry)
                const path = JSON.stringify([...target, entry.name])
                for (const element of byPath.get(path) || []) {
                    element.classList.toggle('filtered-out', !matches)
                }
            }
        }
        const toRead = this._stubsToRead
        this._stubsToRead = null
        this.readStubTexts(toRead)
        // A board's columns say how many they show, and the boxes have just changed that.
        for (const board of this.scopedAll('.overseer-board')) this.countBoardColumns(board)
        // A timeline's lanes are packed with the bars that show.
        for (const timeline of this.scopedAll('.overseer-list.view-timeline')) this.packTimeline(timeline)
        // And a calendar's, with the pieces of the entries the boxes let through.
        for (const calendar of this.scopedAll('.overseer-calendar[data-calendar-events]')) this.packCalendarEvents(calendar)
        // A tree's lines run on only to what shows.
        this.lineTrees(this.scopedAll('.overseer-list.view-tree'))
        // And a canvas's to the cards that show.
        for (const canvas of this.scopedAll('.overseer-list.view-canvas[data-canvas-lines]')) {
            this.drawCanvasLines(canvas, this.canvasNodeOf(canvas))
        }
    }

    /**
     * Whether one entry gets past a box that narrows its list: the text found in any of the
     * fields `by` names, or for a box that picks, every picked value held by them - or any, when
     * the field is an enum, which holds only one.
     */
    entryMatchesNarrowing(entry, box, anyOf, within = null) {
        if (box.picks) {
            const picked = String(box.text || '').split(',').map(s => s.trim()).filter(Boolean)
            const held = new Set()
            let unread = false
            for (const name of box.by) {
                const field = this.entryField(entry, name, within)
                let values = [field ? this.getParameterValue(field, 'value') : null]
                // A field in a fold the server sent as a stub is held there.
                if (!field) {
                    const stubbed = this.stubTextsUnder(entry, name, within)
                    values = stubbed.values
                    unread = unread || stubbed.unread
                }
                for (const value of values) {
                    for (const one of String(value ?? '').split(',')) held.add(one.trim())
                }
            }
            const matches = anyOf ? picked.some((value) => held.has(value)) : picked.every((value) => held.has(value))
            // Shown until the server has said what its stubs hold, rather than hidden and back.
            return matches || unread
        }
        const wanted = String(box.text || '').trim().toLowerCase()
        let unread = false
        const haystack = box.by.map((name) => {
            const child = this.entryField(entry, name, within)
            if (child) return textWithoutIcons(this.valuesWithin(child).join(' '))
            const stubbed = this.stubTextsUnder(entry, name, within)
            unread = unread || stubbed.unread
            return textWithoutIcons(stubbed.values.join(' '))
        }).join(' ').toLowerCase()
        return haystack.includes(wanted) || unread
    }
}
