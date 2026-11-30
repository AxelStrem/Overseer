import { floatOf } from './shared.js'

// Entries in display order, and sorting a table by its columns.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ColumnSortMethods {
    /// A list's entries in the order it shows them: by the list's own order (`_ui_sort_key`, from
    /// `sort-by`), then by the columns the reader sorted it by, and where neither says anything,
    /// by where they stand. The list's own order comes first so that what it keeps on top - a
    /// pinned item, say - stays there however a reader sorts the rest.
    inDisplayOrder(list) {
        const sorts = this.columnSortsOf(list)
        const byColumns = sorts.map(({ field, way }) => {
            const vocabulary = this.columnVocabulary(list, field)
            return { field, way, vocabulary }
        })
        return (list.children || [])
            .map((ch, idx) => ({
                ch, idx,
                keys: byColumns.map(({ field, vocabulary }) => this.columnSortValue(ch, field, vocabulary)),
            }))
            .sort((a, b) => {
                const order = this.compareSortKeys(this.sortKeyOf(a.ch), this.sortKeyOf(b.ch))
                if (order !== 0) return order
                for (let i = 0; i < byColumns.length; i++) {
                    const order = this.compareColumnValues(a.keys[i], b.keys[i], byColumns[i].way)
                    if (order !== 0) return order
                }
                return a.idx - b.idx
            })
            .map((x) => x.ch)
    }

    /// An entry's place in its list's own order - what `sort-by` worked out for it - if it has one.
    sortKeyOf(node) {
        return node?.parameters ? node.parameters['_ui_sort_key'] : undefined
    }

    /// How two entries' sort keys order them. An entry without one goes after those with one, and
    /// two without one are left to whatever decides next.
    compareSortKeys(ka, kb) {
        if (ka === undefined && kb === undefined) return 0
        const va = this.coerceSortKey(ka)
        const vb = this.coerceSortKey(kb)
        if (va < vb) return -1
        if (va > vb) return 1
        return 0
    }

    /**
     * The fields a reader may sort a list by: what its `sortable` names, in a table view only.
     *
     * Outside a table there is no heading to click, and so nothing to sort by.
     */
    sortableColumnsOf(list) {
        if (!list || String(this.getParameterValue(list, 'view') || '') !== 'table') return []
        const said = this.getParameterValue(list, 'sortable')
        if (said === null || said === undefined) return []
        return String(said).split(',').map((s) => s.trim()).filter(Boolean)
    }

    /// Where the sorts of the document open in this tab are kept, by list - see `foldsHere`.
    columnSortsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._columnSorts || this._columnSortsFile !== file) {
            this._columnSortsFile = file
            this._columnSorts = new Map()
            try {
                const kept = JSON.parse(sessionStorage.getItem(`overseer.sorts:${file}`) || '[]')
                if (Array.isArray(kept)) for (const [key, sorts] of kept) this._columnSorts.set(key, sorts)
            } catch (_) { /* nothing kept */ }
        }
        return this._columnSorts
    }

    keepColumnSorts() {
        try {
            sessionStorage.setItem(`overseer.sorts:${this._columnSortsFile || ''}`, JSON.stringify([...this.columnSortsHere()]))
        } catch (_) { /* not kept past this page */ }
    }

    /**
     * The columns a list is sorted by now, the one that decides first ahead: `{ field, way }`,
     * `way` being `desc` or `asc`.
     *
     * A sort is how somebody is looking, like a fold, so it is the tab's and never the
     * document's. One kept for a column the list no longer offers is passed over.
     */
    columnSortsOf(list) {
        const offered = this.sortableColumnsOf(list)
        if (offered.length === 0) return []
        const kept = this.columnSortsHere().get(this.foldKeyFor(list.__overseer_path || []))
        if (!Array.isArray(kept)) return []
        return kept.filter((s) => s && offered.includes(s.field) && (s.way === 'asc' || s.way === 'desc'))
    }

    /// Whether a reader has sorted a list by any of its columns.
    isColumnSorted(list) {
        return this.columnSortsOf(list).length > 0
    }

    /**
     * A column's heading was clicked: none, then descending, then ascending, then none again.
     *
     * The column clicked last decides first, and the ones clicked before it break its ties.
     */
    cycleColumnSort(list, field) {
        const key = this.foldKeyFor(list.__overseer_path || [])
        const sorts = this.columnSortsOf(list)
        const now = sorts.find((s) => s.field === field)
        const rest = sorts.filter((s) => s.field !== field)
        const next = !now ? 'desc' : (now.way === 'desc' ? 'asc' : null)
        const after = next ? [{ field, way: next }, ...rest] : rest
        const all = this.columnSortsHere()
        if (after.length) all.set(key, after)
        else all.delete(key)
        this.keepColumnSorts()
    }

    /// The vocabulary a column's values are ordered by, read from the list's entry template.
    columnVocabulary(list, field) {
        const entry = (list.children || []).find((ch) => this.columnField(ch, field))
        const node = entry && this.columnField(entry, field)
        if (!node) return null
        const type = String(node.node_type || node.type || '').toLowerCase()
        if (type !== 'enum' && type !== 'tags') return null
        const vocabulary = this.tagVocabulary(node)
        return { type, order: new Map([...vocabulary.keys()].map((tag, i) => [tag, i])) }
    }

    /// The field of an entry with this name, looking through the containers that do not count.
    columnField(entry, field) {
        for (const child of entry?.children || []) {
            if (!child) continue
            if (child.name === field) return child
            if (child.is_hierarchy_transparent) {
                const inside = this.columnField(child, field)
                if (inside) return inside
            }
        }
        return null
    }

    /// The nodes a path step chooses among at one level: these, with every wrapper replaced by
    /// what it holds. A wrapper is no step of an address, so `../selected_date` reaches a field
    /// that sits in an unnamed row beside the link, as it does in a formula.
    namedLevel(nodes) {
        const out = []
        for (const node of Array.isArray(nodes) ? nodes : []) {
            if (!node) continue
            if (this.isWrapperNode(node)) out.push(...this.namedLevel(node.children))
            else out.push(node)
        }
        return out
    }

    /**
     * What an entry holds in a column, as it sorts: null for nothing, a number, a text, or for
     * tags the places in the vocabulary of the tags it holds, highest first.
     *
     * An enum sorts by its place in the vocabulary, and tags as a number with a bit for each tag,
     * a later tag in the vocabulary a higher bit - so the tags compared highest first is the same
     * order as those numbers, without one to overflow.
     */
    columnSortValue(entry, field, vocabulary) {
        const node = this.columnField(entry, field)
        if (!node) return null
        const p = node.parameters || {}
        let raw = p.value
        if (raw && typeof raw === 'object' && raw.Formula !== undefined) raw = p._computed_value
        if (raw && typeof raw === 'object') {
            if (raw.Null !== undefined) return null
            if (raw.Integer !== undefined) return Number(raw.Integer)
            if (raw.Float !== undefined) return floatOf(raw.Float)
            if (raw.Boolean !== undefined) return raw.Boolean ? 1 : 0
            raw = raw.String ?? raw.Date ?? raw.Timestamp ?? null
        }
        if (raw === null || raw === undefined) return null
        if (typeof raw === 'number') return raw
        if (typeof raw === 'boolean') return raw ? 1 : 0
        const text = String(raw).trim()
        if (text === '' || text.toLowerCase() === 'null') return null
        const type = String(node.node_type || node.type || '').toLowerCase()
        if (vocabulary && vocabulary.type === 'tags') {
            const places = text.split(',').map((t) => t.trim()).filter(Boolean)
                .map((t) => vocabulary.order.has(t) ? vocabulary.order.get(t) : -1)
            return places.length ? { tags: places.sort((a, b) => b - a) } : null
        }
        if (vocabulary && vocabulary.type === 'enum') {
            return vocabulary.order.has(text) ? vocabulary.order.get(text) : { text, unknown: true }
        }
        if (type === 'timestamp') {
            const at = Date.parse(text)
            return isNaN(at) ? text : at
        }
        if (['int', 'integer', 'float', 'number', 'percent', 'money'].includes(type)) {
            const n = Number(text)
            return isNaN(n) ? text : n
        }
        return text
    }

    /// Two column values in the order a sort asks for; nothing goes last whichever way it sorts.
    compareColumnValues(a, b, way) {
        const empty = (v) => v === null || v === undefined
        if (empty(a) || empty(b)) return empty(a) === empty(b) ? 0 : (empty(a) ? 1 : -1)
        // A value the vocabulary does not know goes after the ones it does, as an empty one does.
        const unknown = (v) => typeof v === 'object' && v.unknown
        if (unknown(a) !== unknown(b)) return unknown(a) ? 1 : -1
        let order
        if (a.tags && b.tags) {
            order = 0
            for (let i = 0; i < Math.max(a.tags.length, b.tags.length) && order === 0; i++) {
                if (i >= a.tags.length) order = -1
                else if (i >= b.tags.length) order = 1
                else order = a.tags[i] - b.tags[i]
            }
        } else if (typeof a === 'number' && typeof b === 'number') {
            order = a - b
        } else {
            const ta = typeof a === 'object' ? String(a.text ?? '') : String(a)
            const tb = typeof b === 'object' ? String(b.text ?? '') : String(b)
            order = ta.localeCompare(tb, undefined, { numeric: true, sensitivity: 'base' })
        }
        order = Math.sign(order)
        return way === 'desc' ? -order : order
    }
}
