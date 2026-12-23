// A list drawn as a tree: its rows, lines and folds.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class TreeMethods {
    /**
     * A list drawn as a tree: `tree=` names what makes its hierarchy.
     *
     * Either a list inside each entry that holds its children - `tree="Kids"`, the entries
     * nested in the file - or a field naming the key of each entry's parent - `tree="parent"`,
     * the entries side by side in the file, as the trackers' items are. Both are drawn the same
     * way: one row for each entry, in a run directly inside the list's element, each indented by
     * its depth with lines joining it to its parent. A run rather than boxes inside boxes, so that
     * a row is as wide as the list whatever its depth, and so that a table's columns can line up
     * down the whole tree.
     *
     * The order is worked out here, never kept in the file: each entry stands under its parent,
     * and siblings stand in the order the list shows them, so `sort-by` and a reader's sort order
     * the siblings under each parent and a child never leaves its parent. An entry whose parent
     * is not in the list stands at the top, and so does the first of a cycle of entries naming
     * each other, so that nothing in the file goes unseen.
     */
    treeOf(list) {
        if (String(list?.node_type || list?.type || '').toLowerCase() !== 'list') return ''
        return this.pickedField(list, 'tree')
    }

    /// Whether a list is the children of an entry of a tree that holds them nested, and so is
    /// drawn as rows of that tree rather than as a list of its own.
    isTreeBranch(node, path) {
        if (String(node?.node_type || node?.type || '').toLowerCase() !== 'list') return false
        if (!Array.isArray(path) || path.length < 2) return false
        const doc = this.app && this.app.currentDocument
        if (!doc) return false
        if (this._treeNamesFor !== doc) {
            this._treeNamesFor = doc
            this._treeNames = new Set()
            const visit = (nodes) => {
                for (const n of nodes || []) {
                    const tree = this.treeOf(n)
                    if (tree) this._treeNames.add(tree)
                    if (Array.isArray(n?.children)) visit(n.children)
                }
            }
            visit(Array.isArray(doc) ? doc : [doc])
        }
        if (!this._treeNames.has(node.name)) return false
        return this.treeRootAbove(path, node.name) !== null
    }

    /// Whether a tree list holds its children nested in its entries, rather than naming parents.
    isNestedTree(list) {
        const tree = this.treeOf(list)
        if (!tree) return false
        const first = (list.children || []).find((e) => e && this.entryField(e, tree))
        const held = first ? this.entryField(first, tree) : this.entryField(this.templateNamed(this.entryTemplateOf(list)), tree)
        return String(held?.node_type || held?.type || '').toLowerCase() === 'list'
    }

    /// The path of the outermost tree list above a path that goes down through the lists its
    /// entries hold their children in - the list that draws everything inside it.
    treeRootAbove(path, name = null) {
        const doc = this.app && this.app.currentDocument
        if (!doc || !Array.isArray(path)) return null
        for (let i = 1; i < path.length; i++) {
            const tree = this.treeOf(this.findNodeByPath(doc, path.slice(0, i)))
            if (tree && (name === null || tree === name) && path.slice(i).includes(tree)) return path.slice(0, i)
        }
        return null
    }

    /**
     * A tree list's rows, in the order they are drawn: each with its entry, the path it is drawn
     * at, its depth from 0, how many children it has, and the place of its parent's row (-1 at
     * the top).
     */
    treeRows(list, path) {
        const tree = this.treeOf(list)
        if (!tree || !Array.isArray(path)) return []
        const shown = (holder) => this.inDisplayOrder(holder).filter((e) => e && typeof e === 'object'
            && String(e.node_type || e.type || '').toLowerCase() !== 'context'
            && !(typeof e.name === 'string' && e.name.startsWith('_'))
            && this.shouldRenderChild(holder, e))
        let top = shown(list).map((entry) => ({ entry, path: this.childPathFor(list, entry, path) }))

        let kidsOf
        const isList = (n) => String(n?.node_type || n?.type || '').toLowerCase() === 'list'
        const branch = top.length ? this.entryField(top[0].entry, tree, tree) : null
        if (isList(branch)) {
            // Nested: each entry's own list holds its children.
            kidsOf = (item) => {
                const kids = this.entryField(item.entry, tree, tree)
                if (!isList(kids)) return []
                const at = this.fieldPathIn(item.entry, item.path, kids)
                if (!at) return []
                // Where it would have been drawn, so that a change inside it is drawn again from
                // there - see `_rerenderSubtree`, which draws the whole tree for it.
                try { kids.__overseer_path = at.slice() } catch (_) { /* found by looking */ }
                return shown(kids).map((entry) => ({ entry, path: this.childPathFor(kids, entry, at) }))
            }
        } else {
            // Side by side: each entry names its parent's key.
            const keyField = this.getParameterValue(list, 'key')
            const valueOf = (entry, name) => {
                const field = name ? this.entryField(entry, name) : null
                const held = field ? this.getNodeValue(field) : null
                return held === null || held === undefined ? '' : String(held).trim()
            }
            const byKey = new Map()
            for (const item of top) {
                const key = valueOf(item.entry, keyField)
                if (key !== '' && !byKey.has(key)) byKey.set(key, item)
            }
            const children = new Map(top.map((item) => [item, []]))
            const hasParent = new Set()
            for (const item of top) {
                const said = keyField ? valueOf(item.entry, tree) : ''
                const parent = said !== '' ? byKey.get(said) : null
                if (parent && parent !== item) {
                    children.get(parent).push(item)
                    hasParent.add(item)
                }
            }
            kidsOf = (item) => children.get(item) || []
            const roots = top.filter((item) => !hasParent.has(item))
            // A cycle has no top to be reached from: its first entry stands at the top.
            const reached = new Set()
            const reach = (item) => {
                if (reached.has(item)) return
                reached.add(item)
                for (const kid of kidsOf(item)) reach(kid)
            }
            roots.forEach(reach)
            for (const item of top) {
                if (reached.has(item)) continue
                roots.push(item)
                reach(item)
            }
            top = top.filter((item) => roots.includes(item))
        }

        const rows = []
        const seen = new Set()
        const walk = (items, depth, parent) => {
            for (const item of items) {
                if (seen.has(item.entry)) continue
                seen.add(item.entry)
                const at = rows.length
                rows.push({ entry: item.entry, path: item.path, depth, parent, kids: 0 })
                if (parent >= 0) rows[parent].kids += 1
                walk(kidsOf(item), depth + 1, at)
            }
        }
        walk(top, 0, -1)
        return rows
    }

    /// Draw a tree list's entries, every row of it, into the list's element - see `treeOf`.
    drawTreeRows(element, list, path, inherited) {
        for (const row of this.treeRows(list, path)) this.renderNode(row.entry, element, inherited, row.path)
    }

    /// Lay a tree list out, if it is one: its rows in order, their folds, and the lines.
    setUpTree(element, list) {
        if (!element || !this.treeOf(list) || this.entriesAreTabs(list)) return
        element.classList.add('view-tree')
        if (String(this.getParameterValue(list, 'view') || '') !== 'table') {
            element.classList.remove('layout-horizontal', 'layout-flow')
            element.classList.add('layout-vertical')
        }
        const indent = this.getParameterValue(list, 'indent')
        if (indent !== null && indent !== undefined && String(indent).trim() !== '') {
            // `indent=12px` comes as a size, `{ Pixels: 12 }`, not as text, and `indent=12` as a
            // number: both are read the way any other size is.
            let size = this.convertCssSizeValue(indent)
            if (typeof size === 'string') size = size.trim()
            if (/^\d+(\.\d+)?$/.test(size)) size = `${size}px`
            if (typeof size === 'string' && size) element.style.setProperty('--tree-indent', size)
        }
        this.arrangeTree(element, list)
    }

    /// Put a tree list's rows in order, hide what is folded away, and draw the lines.
    ///
    /// Written to be run again at any time, as `arrangeBoard` is: a row drawn again after a
    /// change comes back without its place in the tree, and a parent written anew moves its row.
    arrangeTree(element, list) {
        const path = list.__overseer_path || []
        const rows = this.treeRows(list, path)
        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid]')) drawn.set(el.getAttribute('data-uid'), el)
        const placed = rows.map((row) => (row.entry.__uid && drawn.get(row.entry.__uid)) || null)
        // A child added or taken away inside an entry of a nested tree is a change to that entry's
        // own list, which has no element of its own to be drawn again in: its rows are drawn or
        // taken off here instead.
        if (placed.some((el) => !el)) {
            const inherited = { backgroundColor: this.colourHandedAt(element) }
            rows.forEach((row, i) => {
                if (placed[i]) return
                const wrapper = document.createElement('div')
                this.renderNode(row.entry, wrapper, inherited, row.path)
                const fresh = wrapper.firstElementChild
                if (!fresh) return
                const before = placed.slice(0, i).filter(Boolean).pop()
                if (before) before.after(fresh)
                else element.insertBefore(fresh, placed.find(Boolean) || element.querySelector(':scope > .overseer-entries-left-out'))
                placed[i] = fresh
            })
        }
        const kept = new Set(placed.filter(Boolean))
        for (const el of drawn.values()) {
            if (el.classList.contains('tree-row') && !kept.has(el)) { el.remove(); this.letGoOfDrawn(el) }
        }
        const present = placed.filter(Boolean)
        if (present.length) {
            const set = new Set(present)
            const now = Array.from(element.children).filter((el) => set.has(el))
            if (now.length !== present.length || !now.every((el, i) => el === present[i])) {
                const after = now[now.length - 1].nextSibling
                for (const el of present) element.insertBefore(el, after)
            }
        }
        // A row folded away under any of its ancestors.
        const folded = rows.map((row) => row.kids > 0 && this.isTreeFolded(row.path))
        const away = rows.map(() => false)
        rows.forEach((row, i) => {
            if (row.parent >= 0) away[i] = away[row.parent] || folded[row.parent]
        })
        element.__treeRows = rows.map((row, i) => ({
            element: placed[i], entry: row.entry, depth: row.depth, parent: row.parent, kids: row.kids,
            folded: folded[i], path: row.path,
        }))
        rows.forEach((row, i) => {
            const el = placed[i]
            if (!el) return
            el.classList.add('tree-row')
            el.classList.toggle('tree-folded-away', away[i])
            el.dataset.treeDepth = String(row.depth)
            el.style.setProperty('--tree-depth', String(row.depth))
        })
        // While the whole document is drawn, the lines wait for it to be done: measuring the
        // page in the middle of drawing it makes the browser work out the style of all of it
        // there and then, and the filters drawn right after draw them again anyway.
        if (this._treeLinesLater) {
            element.__treeLinesDue = true
            this._treeLinesLater.add(element)
            return
        }
        this.drawTreeLines(element)
    }

    /// The lines of several trees: all of them measured first and then all drawn, so that the
    /// page is laid out once for the lot rather than once for each tree after the one before.
    lineTrees(elements) {
        const plans = Array.from(elements, (element) => [element, this.measureTreeLines(element)])
        for (const [element, plan] of plans) if (plan) this.paintTreeLines(element, plan)
    }

    /// Every tree list on screen laid out again - after anything is drawn again inside one.
    arrangeTrees() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        for (const element of this.scopedAll('.overseer-list.view-tree')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeTree(element, node)
        }
    }

    /// The lines of a tree, drawn for the rows that show: a guide down from each ancestor that
    /// has a sibling still to come, an elbow into the row, and the chevron of a row with children.
    /// Drawn again whenever what shows changes - a fold, the filter - since a line runs on only
    /// to a sibling that shows.
    drawTreeLines(element) {
        const plan = this.measureTreeLines(element)
        if (plan) this.paintTreeLines(element, plan)
    }

    /// What `paintTreeLines` needs to know of a tree, read before anything of it is written.
    measureTreeLines(element) {
        element.__treeLinesDue = false
        const rows = element.__treeRows
        if (!Array.isArray(rows)) return null
        const shows = rows.map((row) => !!row.element
            && !row.element.classList.contains('tree-folded-away')
            && !row.element.classList.contains('filtered-out'))
        // Whether a row is the last of its siblings that shows, and whether any child of it shows.
        const last = rows.map(() => true)
        const anyKidShows = rows.map(() => false)
        const lastSeen = new Map()
        rows.forEach((row, i) => {
            if (!shows[i]) return
            if (lastSeen.has(row.parent)) last[lastSeen.get(row.parent)] = false
            lastSeen.set(row.parent, i)
            if (row.parent >= 0) anyKidShows[row.parent] = true
        })
        const treeAt = element.classList.contains('view-table') ? element.dataset.treeAt : ''
        // A theme whose `tree/style` is `none` draws no lines: only the chevrons, and the rows
        // standing in by their depth say where each one is - in a table, the whole row.
        // `tree/stand = "row"` stands the whole row in with its lines as well, and they are drawn
        // in the gutter that leaves on its left, where no row lies (see `.tree-gutter`).
        // A theme's keys are written on the elements it is said on (`writeTheme`), and read here
        // from there rather than from the computed style, which would have the browser work out
        // the style of the whole page to answer.
        const unlined = (this.themeAt(element, 'tree-style') || '') === 'none'
        const standSaid = this.themeAt(element, 'tree-stand') || ''
        // A table too narrow for its columns has none to keep aligned, so its rows stand in whole.
        const narrow = !!treeAt && element.classList.contains('table-narrow')
        const stands = !!treeAt && (narrow || standSaid === 'row' || (unlined && standSaid !== 'column'))
        const guttered = stands && !unlined
        // Before the rows are measured, as standing them in changes where they lie. A class
        // toggled to what it already is changes nothing to lay out again.
        element.classList.toggle('tree-unlined', unlined)
        element.classList.toggle('tree-stands', stands)
        // The lines reach up across the space between rows, to meet the row above.
        let gap = '0px'
        try {
            const said = getComputedStyle(element).rowGap
            if (/^\d+(\.\d+)?px$/.test(said)) gap = said
        } catch (_) { /* rows that touch */ }
        // In a table the lines are measured, as only the drawn page knows the two things they
        // need: how far it is up to the row above, across its margins and borders, and where the
        // middle of the row's first line is - a row's lines of its own (a fold opened, a bar)
        // would otherwise pull the elbow down into them. Where the theme says the elbow, it is
        // the theme's.
        let measured = null
        if (treeAt) {
            const elbowSaid = this.themeAt(element, 'tree-elbow') || ''
            measured = new Map()
            let above = null
            rows.forEach((row, i) => {
                const el = row.element
                if (!shows[i] || !el.isConnected || el.offsetHeight === 0) return
                const style = getComputedStyle(el)
                const box = el.getBoundingClientRect()
                const border = (side) => parseFloat(style[`border${side}Width`] || '0')
                const top = box.top + border('Top')
                const bottom = box.bottom - border('Bottom')
                const cell = el.querySelector(':scope > .tree-cell')
                measured.set(i, {
                    // Where the tree's cell begins in a wrapped row, for the chevron to lie over.
                    start: narrow && cell ? `${cell.offsetLeft}px` : '',
                    gap: above === null ? 0 : Math.max(0, top - above.inner),
                    elbow: elbowSaid || !cell ? '' : `${cell.getBoundingClientRect().top - top + cell.offsetHeight / 2}px`,
                    // A gutter's lines are measured from the row's outside, across its borders,
                    // so that none of them is drawn over the row or the one above.
                    outerGap: above === null ? 0 : Math.max(0, box.top - above.outer),
                    borders: { top: border('Top'), bottom: border('Bottom'), left: border('Left') },
                })
                above = { inner: bottom, outer: box.bottom }
            })
            // Drawn before the page laid the table out: measured again once it has.
            if (measured.size === 0 && shows.some(Boolean) && !element.__treeMeasureAsked) {
                element.__treeMeasureAsked = true
                requestAnimationFrame(() => {
                    element.__treeMeasureAsked = false
                    if (element.isConnected) this.drawTreeLines(element)
                })
            }
        }
        return { rows, shows, last, anyKidShows, treeAt, unlined, guttered, gap, measured }
    }

    /// The lines of a tree as `measureTreeLines` found it, written into its rows.
    paintTreeLines(element, { rows, shows, last, anyKidShows, treeAt, unlined, guttered, gap, measured }) {
        if (element.style.getPropertyValue('--tree-gap') !== gap) element.style.setProperty('--tree-gap', gap)
        rows.forEach((row, i) => {
            const el = row.element
            if (!el) return
            for (const old of el.querySelectorAll(':scope > .tree-lines, :scope > .tree-gutter')) old.remove()
            if (!shows[i]) return
            const lines = document.createElement('div')
            lines.className = 'tree-lines'
            const at = measured && measured.get(i)
            if (treeAt) {
                lines.style.gridColumn = treeAt
                if (at) {
                    lines.style.setProperty('--tree-gap', `${at.gap}px`)
                    if (at.elbow) lines.style.setProperty('--tree-elbow-y', at.elbow)
                    if (at.start) lines.style.left = at.start
                }
            }
            let gutter = null
            if (guttered && row.depth > 0) {
                gutter = document.createElement('div')
                gutter.className = 'tree-gutter'
                if (at) {
                    gutter.style.setProperty('--tree-gap', `${at.outerGap}px`)
                    gutter.style.setProperty('--tree-border-top', `${at.borders.top}px`)
                    gutter.style.setProperty('--tree-border-bottom', `${at.borders.bottom}px`)
                    gutter.style.setProperty('--tree-border-left', `${at.borders.left}px`)
                    if (at.elbow) gutter.style.setProperty('--tree-elbow-y', `calc(${at.elbow} + ${at.borders.top}px)`)
                }
            }
            const line = (kind, column) => {
                if (unlined) return
                // In the gutter, a line under the row's own start would lie under the row.
                if (guttered && (!gutter || kind === 'tree-stem')) return
                const piece = document.createElement('span')
                piece.className = kind
                piece.style.setProperty('--tree-column', String(column))
                ;(gutter || lines).appendChild(piece)
            }
            // Up the chain: a guide in the column of each ancestor below the top that has a
            // sibling still to come under the same parent.
            for (let at = row.parent; at >= 0; at = rows[at].parent) {
                if (rows[at].depth >= 1 && !last[at]) line('tree-guide', rows[at].depth - 1)
            }
            if (row.depth > 0) {
                line(last[i] ? 'tree-elbow tree-elbow-last' : 'tree-elbow', row.depth - 1)
                line(row.kids > 0 ? 'tree-branch' : 'tree-branch tree-branch-leaf', row.depth - 1)
            }
            if (row.kids > 0) {
                // Down from under the chevron to the first child, when one shows.
                if (anyKidShows[i]) line('tree-stem', row.depth)
                const chevron = document.createElement('button')
                chevron.type = 'button'
                chevron.className = 'tree-chevron'
                chevron.style.setProperty('--tree-column', String(row.depth))
                chevron.setAttribute('aria-expanded', row.folded ? 'false' : 'true')
                chevron.setAttribute('aria-label', row.folded ? 'Unfold' : 'Fold')
                // Not the start of a drag, nor a press of the row it is on.
                chevron.addEventListener('pointerdown', (event) => event.stopPropagation())
                chevron.addEventListener('click', (event) => {
                    event.preventDefault()
                    event.stopPropagation()
                    this.setTreeFolded(row.path, !row.folded)
                    const doc = this.app && this.app.currentDocument
                    let list = null
                    try { list = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { list = null }
                    if (list) this.arrangeTree(element, list)
                })
                lines.appendChild(chevron)
            }
            el.appendChild(lines)
            if (gutter) el.appendChild(gutter)
        })
    }

    /// Whether a tree's row has its children folded away. Kept as a div's fold is - by the entry's
    /// key, in this tab - and never written: it is only how somebody is looking.
    isTreeFolded(path) {
        // Apart from a div's fold, since an entry can be a foldable div as well.
        const state = this.foldsHere().get(`tree:${this.foldKeyFor(path)}`)
        return !!(state && state.folded)
    }

    setTreeFolded(path, folded) {
        const folds = this.foldsHere()
        const key = `tree:${this.foldKeyFor(path)}`
        if (folded) folds.set(key, { folded: true })
        else folds.delete(key)
        this.keepFolds()
    }
}
