import { DEBUG_MODE, floatOf, kindOf } from './shared.js'

// Lists, tables and boards, and an entry of a list.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ListMethods {
    createListElement(node) {
        const list = document.createElement('div')
        list.className = 'overseer-list'
        
        // Don't show list name as header - we just want the list contents
        // Lists should be transparent containers for their items
        
        // Apply layout (use effective layout calculated by resolver, or fall back to explicit parameter)
        const layout = this.getEffectiveLayout(node)
        list.classList.add(`layout-${layout}`)
        this.applyFlowColumns(list, node, layout)
        
    // Apply spacing and margins
    this.applyLayoutStyles(list, node)
    this.applyNodeStyles(list, node)
        return list
    }

    /**
     * A list drawn as a table: columns that line up all the way down.
     *
     * Rows line up today only by coincidence - every row carries the same percentage widths - and
     * the coincidence breaks wherever a field is hidden, because a hidden field is not rendered
     * at all and everything after it slides left to fill the gap. A task with children shows a
     * percentage and a leaf does not, so the two kinds of row disagree about where every later
     * column starts, and a list of both reads ragged.
     *
     * So the columns are declared once on the list and each cell is placed in the one that is
     * its own. A cell that is missing leaves its column empty instead of moving its neighbours.
     *
     * The column set comes from the resolver, which reads it off the entry template - see
     * `table_columns` there - and it has to come from the template rather than from the rows: no
     * single row knows the whole set, and a list with nothing in it has no rows to ask.
     *
     * `view` rather than `layout`, because a table is not a direction: a table of rows and a
     * table of columns are both tables, and `layout` means something already on every other kind
     * of node.
     */
    setUpTable(list, node) {
        if (!list || String(this.getParameterValue(node, 'view') || '') !== 'table') return
        const columns = this.getParameterValue(node, '_columns')
        if (!columns) return
        // Kept on the element so a later repaint can put back what it undid without the node.
        list.dataset.columns = String(columns)
        list.dataset.header = this.getParameterValue(node, 'header') ? '1' : ''
        list.dataset.stickyHeader = this.getParameterValue(node, 'sticky') ? '1' : ''
        // A tree in a table draws its outline down one column: its key's, since the key is what
        // a parent names - see `arrangeTable`.
        if (this.treeOf(node) && !this.entriesAreTabs(node)) list.dataset.treeKey = String(this.getParameterValue(node, 'key') || '')
        else delete list.dataset.treeKey
        // The columns a reader may sort by, and how they are sorted now - for the heading, which
        // is drawn again with every arrangement and has only the element to go by.
        const sortable = this.sortableColumnsOf(node)
        if (sortable.length) {
            list.dataset.sortable = JSON.stringify(sortable)
            list.dataset.columnSorts = JSON.stringify(this.columnSortsOf(node))
            list.dataset.listPath = JSON.stringify(node.__overseer_path || [])
        } else {
            delete list.dataset.sortable
            delete list.dataset.columnSorts
        }
        // Drawn again, it starts as it was last seen: starting wide would change its height, and so
        // where the page is scrolled to, before `watchTableWidth` measured it.
        list.classList.toggle('table-narrow', !!this._narrowTables?.has(list.dataset.path))
        this.arrangeTable(list)
        this.watchTableWidth(list)
        // A table can say how the kinds inside it look.
        this.drawInKindLook(list)
    }

    /**
     * How wide a table has to be for its columns to hold anything: the widths given in pixels,
     * and room for a chip or a word in each of the rest, which a percentage would otherwise take
     * down to nothing beside the fixed ones.
     */
    tableWidthNeeded(list) {
        let columns
        try { columns = JSON.parse(list.dataset.columns || '[]') } catch (_) { return 0 }
        if (!Array.isArray(columns)) return 0
        return columns
            .filter((c) => !c.span)
            .reduce((sum, c) => sum + (/^\d+(\.\d+)?px$/.test(c.width || '') ? parseFloat(c.width) : 48), 0)
    }

    /**
     * Keep a table in the form its width has room for: columns, or, where they do not fit - on a
     * phone - each row wrapped into lines (`.table-narrow`).
     *
     * Watched rather than measured while drawing, which would lay the page out in the middle of
     * it; the watcher is told before the first paint. A table on a tab not shown has no width,
     * and is left as it is until it has one.
     */
    watchTableWidth(list) {
        if (typeof ResizeObserver === 'undefined') return
        if (list._tableObserver) list._tableObserver.disconnect()
        const arrange = (narrow) => {
            list.classList.toggle('table-narrow', narrow)
            this.arrangeTable(list)
            if (list.classList.contains('view-tree')) this.drawTreeLines(list)
        }
        const observer = new ResizeObserver(() => {
            if (!list.isConnected) { observer.disconnect(); return }
            if (!list.clientWidth) return
            const need = this.tableWidthNeeded(list)
            const was = list.classList.contains('table-narrow')
            if ((list.clientWidth < need) !== was) {
                arrange(!was)
                // A table as wide as what it holds may be too narrow again once in columns: it
                // stays wrapped then, rather than going back and forth.
                if (was && list.clientWidth < need) arrange(true)
                // Its height changed under its watcher, and under those of the tables it is in,
                // which the browser would report as an error if they were still watching: they
                // are taken up again on the next frame.
                for (let table = list; table; table = table.parentElement?.closest('.view-table')) {
                    const watcher = table._tableObserver
                    if (!watcher) continue
                    watcher.unobserve(table)
                    requestAnimationFrame(() => {
                        if (table.isConnected && table._tableObserver === watcher) watcher.observe(table)
                    })
                }
            }
            // A tree drawn while it was not shown had no rows to measure its lines by.
            if (list.__treeLinesUnmeasured && list.classList.contains('view-tree')) this.drawTreeLines(list)
            if (!this._narrowTables) this._narrowTables = new Set()
            if (list.classList.contains('table-narrow')) this._narrowTables.add(list.dataset.path)
            else this._narrowTables.delete(list.dataset.path)
        })
        observer.observe(list)
        list._tableObserver = observer
    }

    /**
     * What a wrapped row needs of a cell beyond the stylesheet: the title's kind of column, a
     * quarter of the table or more or whatever is left, on a line of its own, and the name of a
     * figure or a time before it, as no heading stands over it. Taken off again in columns.
     */
    wrapTableCell(cell, column, narrow) {
        const width = (column && column.width) || ''
        const wide = width === 'auto' || (/%$/.test(width) && parseFloat(width) >= 25)
        cell.classList.toggle('table-wide-cell', narrow && wide)
        const named = cell.querySelector(':scope > .table-cell-name')
        const wants = narrow && column && column.label
            && (cell.classList.contains('number-field') || cell.classList.contains('date-field'))
            && !cell.classList.contains('icons-field')
        if (!wants) {
            if (named) named.remove()
        } else if (!named) {
            const name = document.createElement('span')
            name.className = 'table-cell-name'
            this.setTextWithIcons(name, column.label)
            cell.insertBefore(name, cell.firstChild)
        }
    }

    /**
     * Put every cell in its column.
     *
     * Written to be run again at any time. Anything repainted underneath a table - one field
     * re-rendered after an edit - comes back as fresh elements that know nothing about the grid
     * over them, which is the same hazard the filter has and is handled the same way.
     */
    arrangeTable(list) {
        let columns
        try { columns = JSON.parse(list.dataset.columns || '[]') } catch (_) { return }
        if (!Array.isArray(columns) || columns.length === 0) return

        const across = columns.filter((c) => !c.span)
        const ownLine = new Set(columns.filter((c) => c.span).map((c) => c.name))
        if (across.length === 0) return

        // The list stops arranging its children itself and becomes the grid they sit in. Its
        // layout classes carry `display: flex !important`, so they have to go rather than be
        // overridden - which also keeps every rule here free of `!important`, and so below the
        // one that hides a filtered row.
        list.classList.add('view-table')
        list.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        // `auto` is what is left: a share of it like `1fr`, but never narrower than what the
        // column holds - the same as in a horizontal row (see `.takes-rest`).
        //
        // A percentage is a share of the room the table has to give, not of its whole width: a
        // grid reads a `%` track against the container as if nothing else were in it, so widths
        // that add up to 100% - which is how they are written - plus a column with no width, or
        // a fixed one, made the rows overflow the list on the right. As a fraction of one `fr` it
        // is the same share of what is left, and widths adding up to less than 100% still leave
        // the rest empty, since flex factors that sum to under one take only that part of it. A
        // column with no width is then as wide as what it holds, rather than the rest.
        const shared = across.some((c) => /^\d+(\.\d+)?%$/.test(c.width || ''))
        list.style.gridTemplateColumns = across
            .map((c) => {
                const width = c.width || ''
                if (width === 'auto') return 'minmax(auto, 1fr)'
                if (/^\d+(\.\d+)?%$/.test(width)) return `minmax(0, ${Number((parseFloat(width) / 100).toFixed(6))}fr)`
                return width || (shared ? 'auto' : '1fr')
            })
            .join(' ')
        const narrow = list.classList.contains('table-narrow')
        const described = new Map(across.map((c) => [c.name, c]))

        const column = new Map(across.map((c, i) => [c.name, i + 1]))
        const aligned = new Map(columns.map((c) => [c.name, c.align || '']))
        // The column a tree's lines are drawn in, and its rows stand in by their depth: the key's,
        // or the first where the key is not a column. Kept on the element for `drawTreeLines`,
        // which draws the lines again without the table.
        const treeAt = list.dataset.treeKey === undefined ? 0 : (column.get(list.dataset.treeKey) || 1)
        if (treeAt) list.dataset.treeAt = String(treeAt)
        else delete list.dataset.treeAt

        for (const row of Array.from(list.children)) {
            if (row.classList.contains('table-header')) continue
            // The note under a windowed list is no entry: made a row, its words and its button
            // would each be squeezed into one of the table's columns.
            if (row.classList.contains('overseer-entries-left-out')) continue
            row.classList.add('table-row')
            row.classList.remove('layout-horizontal', 'layout-vertical', 'layout-flow')
            // A horizontal row centres its children on the line and lets them be as tall as they
            // are. A table row wants the opposite: cells that fill its height, so that a
            // separator drawn between two of them runs the whole way down instead of stopping
            // where the shorter one's text does. The content is centred inside the cell instead.
            row.style.alignItems = ''

            // A mark has no name to find its column by, so it goes by its place among the row's
            // marks, as the resolver numbered the template's: `mark#0`, `mark#1`.
            let marks = 0
            for (let cell of Array.from(row.children)) {
                // A tree's lines are no cell: they lie over the start of the tree's column.
                if (cell.classList.contains('tree-gutter')) continue
                if (cell.classList.contains('tree-lines')) {
                    cell.style.gridColumn = treeAt ? String(treeAt) : ''
                    continue
                }
                // A node lifted with `on-top` is no cell: it lies over the row, which is its box.
                // A lifted mark still counts among the row's marks, as the resolver counts it.
                if (cell.classList.contains('overseer-on-top')) {
                    if (cell.classList.contains('overseer-mark')) marks++
                    cell.style.gridColumn = ''
                    continue
                }
                cell = this.tableCellFor(cell)
                if (!cell) continue
                const held = cell.classList.contains('table-cell') ? cell.firstElementChild : cell
                const name = held.classList.contains('overseer-mark') ? `mark#${marks++}` : this.fieldNameOf(held)
                cell.classList.toggle('tree-cell', treeAt > 0 && column.get(name) === treeAt)
                // The cells before the tree's column, which move with a row that stands in whole
                // (see `.tree-stands`), the first of them on the row's edge.
                cell.classList.toggle('tree-before', treeAt > 1 && column.get(name) < treeAt)
                cell.classList.toggle('tree-edge', treeAt > 1 && column.get(name) === 1)
                // The column owns the width now. Left on the cell, a percentage would be read
                // against its own column rather than the row, and every cell would be a sliver
                // of the space it asked for.
                cell.style.width = ''
                held.style.width = ''
                if (column.has(name)) {
                    cell.style.gridColumn = String(column.get(name))
                    this.alignInColumn(cell, aligned.get(name))
                } else if (ownLine.has(name)) {
                    // Its own line under the rest, inside the row - so it keeps the row's box
                    // and whatever colour the row is tinted, rather than becoming a row of its
                    // own that happens to sit next to it.
                    cell.style.gridColumn = '1 / -1'
                    cell.classList.add('table-own-line')
                    // A line of its own has no column to line up with, but its field can still
                    // place its value along the row: a stamp in the row's far corner.
                    this.alignInColumn(cell, aligned.get(name))
                }
                // In a table a row is a row whatever its template says, so a separator is turned
                // by where the table put it: down its column, or across the row on a line of its own.
                if (held.classList.contains('mark-separator')) {
                    held.classList.toggle('separator-vertical', column.has(name))
                    held.classList.toggle('separator-horizontal', !column.has(name))
                }
                // The heading says what the column holds, so the cell need not repeat it.
                const label = cell.querySelector(':scope > label')
                if (label) label.remove()
                cell.classList.remove('label-beside', 'label-above')
                this.wrapTableCell(cell, described.get(name), narrow)

                // Room a table does not have.
                //
                // A field is padded to sit in a form, one of half a dozen down a page. In a
                // table it is one of a hundred rows, and that padding was about two thirds of
                // the height of one.
                //
                // Only a padding the renderer chose is dropped; one the document asked for is
                // its own business. Which is which is read from the flag set where the default
                // is applied, rather than by recognising the value - there are three of those
                // and they would drift.
                if (cell.dataset.paddingIsDefault) cell.style.padding = ''
                const value = cell.querySelector(':scope > .field-value, :scope > .text-content')
                if (value && value.dataset.minHeightIsDefault) value.style.minHeight = ''
            }
        }

        this.drawTableHeading(list, across)
    }

    /**
     * The heading row.
     *
     * Rebuilt rather than patched: this runs again after every repaint, and appending would
     * leave a table wearing three headings - the same bug the tab bar had.
     */
    drawTableHeading(list, across) {
        const existing = list.querySelector(':scope > .table-header')
        if (existing) existing.remove()
        if (list.dataset.header !== '1') return

        const header = document.createElement('div')
        header.className = 'table-header'
        // Sticky holds it at the top of the scrolling area while the table is on screen, and
        // lets it leave with the table - which is what sticky does by itself, being confined to
        // its parent's box. Nothing on the way up to the scroller sets an `overflow`, which is
        // the usual reason this silently does nothing.
        if (list.dataset.stickyHeader === '1') header.classList.add('sticky')

        let sortable = []
        let sorts = []
        try {
            sortable = JSON.parse(list.dataset.sortable || '[]')
            sorts = JSON.parse(list.dataset.columnSorts || '[]')
        } catch (_) { /* not sortable */ }
        across.forEach((c, i) => {
            // A separator runs on through the heading, so its line is one from top to bottom.
            if (c.separator) {
                const line = document.createElement('span')
                line.className = 'overseer-mark mark-separator separator-vertical'
                line.style.gridColumn = String(i + 1)
                header.appendChild(line)
                return
            }
            const cell = document.createElement('span')
            cell.className = 'table-heading'
            this.setTextWithIcons(cell, c.label || '')
            cell.style.gridColumn = String(i + 1)
            this.alignInColumn(cell, c.align)
            if (sortable.includes(c.name)) this.makeHeadingSort(list, cell, c.name, sorts)
            header.appendChild(cell)
        })
        // Over wrapped rows a heading names no column, and is there only to sort by.
        header.classList.toggle('nothing-to-sort', !header.querySelector('.sortable'))
        list.insertBefore(header, list.firstChild)
    }

    /**
     * A cell or a heading placed across its column as the field's `alignment` says - `near`, the
     * start, where it says nothing; `center`; or `far`, the end. The heading takes the field's
     * word, so a centred chip has its name centred over it.
     */
    alignInColumn(cell, align) {
        cell.classList.toggle('column-center', align === 'center')
        cell.classList.toggle('column-far', align === 'far')
    }

    /**
     * A heading a reader sorts its column by: an icon beside its label, and a click that turns
     * the column's sort to the next one and draws the list again in that order.
     */
    makeHeadingSort(list, cell, field, sorts) {
        const way = sorts.find((s) => s.field === field)?.way || null
        cell.classList.add('sortable')
        if (way) cell.classList.add('sorted')
        cell.dataset.sort = way || 'none'
        // The label gives way in a narrow column, and the icon stays whole.
        const label = document.createElement('span')
        label.className = 'sort-label'
        label.append(...Array.from(cell.childNodes))
        cell.appendChild(label)
        const icon = this.createIconElement(
            way === 'desc' ? 'arrow-down-wide-narrow' : (way === 'asc' ? 'arrow-up-narrow-wide' : 'arrow-up-down'))
        icon.classList.add('sort-icon')
        cell.appendChild(icon)
        cell.title = way === 'desc' ? 'Sorted descending' : (way === 'asc' ? 'Sorted ascending' : 'Sort')
        cell.addEventListener('click', (event) => {
            event.preventDefault()
            event.stopPropagation()
            const doc = this.app && this.app.currentDocument
            let path = []
            try { path = JSON.parse(list.dataset.listPath || '[]') } catch (_) { return }
            const node = doc && this.findNodeByPath(doc, path)
            if (!node) return
            this.cycleColumnSort(node, field)
            if (!this.rerenderSubtree(doc, path)) this.renderDocument(doc)
            try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
        })
    }

    /**
     * The element that is a button's place in a table: a cell of its own around it.
     *
     * A field fills its column, so the rule down the column's edge can be its own left border. A
     * button is only as wide as itself: made the cell, it sits at the start of the column, and
     * the rule takes the place of its left border, which then stays put when the rest of its
     * border lights up on hover. So the rule goes on the cell, and the button sits in the middle
     * of it with all four of its sides.
     *
     * Run again on every arrangement, like the rest of it: a button repainted in place lands
     * back in its cell, and a cell whose button has gone since is taken out with it.
     */
    tableCellFor(element) {
        if (element.classList.contains('table-cell')) {
            if (element.firstElementChild) return element
            element.remove()
            return null
        }
        if (!element.classList.contains('overseer-button')) return element
        const cell = document.createElement('div')
        cell.className = 'table-cell'
        element.replaceWith(cell)
        cell.appendChild(element)
        return cell
    }

    /** Which field a cell holds, by the last segment of the path it carries. */
    fieldNameOf(element) {
        try {
            const path = JSON.parse(element.dataset.path || '[]')
            return Array.isArray(path) && path.length ? String(path[path.length - 1]) : ''
        } catch (_) {
            return ''
        }
    }

    /** Re-place every table on the page, after something underneath one was repainted. */
    arrangeTables() {
        for (const list of this.scopedAll('.view-table')) this.arrangeTable(list)
    }

    /**
     * A list drawn as a board: one column for each value an `enum` field of its entries can hold,
     * in the order its vocabulary lists them, and each entry in the column of the value it holds.
     *
     * `view="board", by="stage"`. Only the drawing changes: the entries are drawn as they always
     * are and then put in their columns, in the order the list shows them, so a filter, a sort
     * and a window work on a board as on any list. Moving an entry to another column writes the
     * field - see `writeEnumValue` - and does not move it in the list.
     *
     * The columns come from the field's vocabulary, which the field says on the template, so a
     * board with nothing in it still has its columns. A value the vocabulary does not list has a
     * column of its own at the end, to show what the file holds; nothing is dropped there.
     *
     * Written to be run again at any time: a value written, an entry repainted, and the entry is
     * put back in the column it now belongs in - see `arrangeBoards`.
     */
    setUpBoard(element, node) {
        if (!element || !node) return
        if (String(this.getParameterValue(node, 'view') || '') !== 'board') return
        const by = this.pickedField(node, 'by')
        if (!by || this.entriesAreTabs(node)) return
        const field = this.boardFieldOf(node, by)
        // An empty vocabulary still makes a board: every entry stands among the values not listed.
        if (!field) return
        element.dataset.board = by
        // `layout` says which way the lanes run, as said in the file: stacked as rows when it
        // says `vertical`, side by side as columns otherwise - unsaid included, which is what a
        // board is first thought of as.
        const layout = String(this.getParameterValue(node, 'layout') ?? '').trim().toLowerCase()
        element.dataset.boardLanes = layout === 'vertical' ? 'rows' : 'columns'
        // The lanes lay the board out; the list's own direction would only fight them.
        element.classList.add('view-board')
        element.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        this.arrangeBoard(element, node)
        // A drop is a write of the field, so it is offered wherever the field could be picked.
        if (this.getEffectiveMutableMode(node, element) === 'false') return
        element.dataset.boardDrag = '1'
        this.listenForEntryDrags(element)
    }

    /// The field a board is drawn by: on its first entry, or on the template it makes them from.
    boardFieldOf(list, by) {
        for (const entry of list.children || []) {
            const found = this.entryField(entry, by)
            if (found) return this.isEnum(found) ? found : null
        }
        const template = this.templateNamed(this.entryTemplateOf(list))
        const found = template ? this.entryField(template, by) : null
        return found && this.isEnum(found) ? found : null
    }

    isEnum(node) {
        return kindOf(node) === 'enum'
    }

    /// The node a list's `entry=<...>` names, looked for in the open document.
    templateNamed(name) {
        const doc = this.app && this.app.currentDocument
        if (!name || !doc) return null
        const stack = (Array.isArray(doc) ? doc : [doc]).slice().reverse()
        while (stack.length) {
            const at = stack.pop()
            if (!at || typeof at !== 'object') continue
            const type = String(at.node_type || at.type || '').toLowerCase()
            if (at.name === name && type !== 'list') return at
            const kids = Array.isArray(at.children) ? at.children : []
            for (let i = kids.length - 1; i >= 0; i--) stack.push(kids[i])
        }
        return null
    }

    /// The value an entry holds in the field its board is drawn by.
    boardValueOf(entry, by) {
        const field = this.entryField(entry, by)
        return field ? String(this.getNodeValue(field) ?? '').trim() : ''
    }

    /// Where a field of an entry is drawn - the path a write to it names.
    fieldPathIn(entry, entryPath, field) {
        const seek = (node, path) => {
            for (const child of (node && node.children) || []) {
                if (!child) continue
                const at = this.childPathFor(node, child, path)
                if (child === field) return at
                const found = seek(child, at)
                if (found) return found
            }
            return null
        }
        return seek(entry, entryPath)
    }

    /// Put each entry of a board in its column, the columns drawn afresh.
    arrangeBoard(element, node) {
        const by = element.dataset.board
        if (!by) return
        const field = this.boardFieldOf(node, by)
        if (!field) return
        const vocabulary = this.tagVocabulary(field)

        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid], :scope > .overseer-board > .board-column > .board-column-body > [data-uid]')) {
            drawn.set(el.getAttribute('data-uid'), el)
        }
        element.querySelector(':scope > .overseer-board')?.remove()

        const board = document.createElement('div')
        const rows = element.dataset.boardLanes === 'rows'
        board.className = `overseer-board ${rows ? 'board-rows' : 'board-columns'}`
        const columns = new Map()
        const column = (value, known, unlisted) => {
            const el = document.createElement('div')
            el.className = 'board-column'
            el.dataset.value = value
            if (unlisted) el.dataset.unlisted = '1'
            const head = document.createElement('div')
            head.className = 'board-column-head'
            let chip
            if (unlisted) {
                chip = document.createElement('span')
                chip.className = 'tag-chip tag-placeholder'
                chip.textContent = '—'
                chip.title = 'not one of the values this field lists'
            } else {
                chip = this.tagChip(value, known, null)
                // A row's head is a band of the value's colour, as a tier list draws it.
                if (rows && known && known.colour) {
                    head.style.backgroundColor = known.colour
                    head.style.color = this.readableOn(known.colour)
                }
            }
            const chips = document.createElement('span')
            chips.className = `tag-chips chip-${this.chipShape(field)}`
            chips.appendChild(chip)
            const count = document.createElement('span')
            count.className = 'board-column-count'
            head.append(chips, count)
            const body = document.createElement('div')
            body.className = 'board-column-body'
            el.append(head, body)
            board.appendChild(el)
            return body
        }
        for (const [value, known] of vocabulary) columns.set(value, column(value, known, false))
        let elsewhere = null

        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? drawn.get(entry.__uid) : null
            if (!el) continue
            const body = columns.get(this.boardValueOf(entry, by))
                || (elsewhere = elsewhere || column('', null, true))
            body.appendChild(el)
        }
        element.insertBefore(board, element.firstChild)
        this.countBoardColumns(board)
    }

    /// How many entries each column of a board shows, the filter's narrowing taken into account.
    countBoardColumns(board) {
        for (const column of board.querySelectorAll(':scope > .board-column')) {
            const body = column.querySelector(':scope > .board-column-body')
            const shown = Array.from(body ? body.children : [])
                .filter((el) => !el.hidden && !el.classList.contains('filtered-out')).length
            const count = column.querySelector(':scope > .board-column-head > .board-column-count')
            if (count) count.textContent = String(shown)
        }
    }

    /** Put every board's entries back in the columns they now belong in. */
    arrangeBoards() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        for (const element of this.scopedAll('.overseer-list.view-board')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeBoard(element, node)
        }
        this.arrangeCanvases()
        this.arrangeTimelines()
    }

    /**
     * The lanes of a board a dragged entry can be dropped in: the values its field would offer.
     *
     * Its own lane only where a drop there means something - a board that says `movable=true`
     * and is not sorted, where it puts the entry in another place among its neighbours.
     */
    lanesTaking(board, entry, own) {
        const entryNode = this.nodeDrawnBy(entry)
        const field = entryNode ? this.entryField(entryNode, board.dataset.board) : null
        if (!field || !this.isEnum(field) || this.getEffectiveMutableMode(field, entry) === 'false') return []
        const vocabulary = this.tagVocabulary(field)
        const held = String(this.getNodeValue(field) ?? '').trim()
        const reorders = board.dataset.movable === '1' && board.dataset.sorted !== '1'
        // The same values the field's own picker leaves out - see `createEnumElement`.
        const withheld = new Set(String(this.getParameterValue(field, 'withhold') ?? '')
            .split(',').map(s => s.trim()).filter(Boolean))
        return Array.from(board.querySelectorAll(':scope > .overseer-board > .board-column'))
            .filter((c) => c.dataset.unlisted !== '1'
                && (!own || reorders || c.dataset.value !== held)
                && !withheld.has(c.dataset.value)
                && vocabulary.get(c.dataset.value)?.offered !== false)
    }

    /**
     * Everywhere a dragged entry can be dropped: lists, and lanes of boards.
     *
     * A board's own lanes always, since a drop there is a value picked. Anything else only from
     * a movable list or board, into a movable one made from the same template - the backend
     * moves nothing else.
     */
    dropTargetsFor(drag) {
        const out = []
        // A tree's row goes to a place in its own tree, its branch with it.
        if (drag.list.dataset.treeMove) return [drag.list]
        // A canvas's card goes to a place on its own canvas, and nowhere else.
        // One drawn under another canvas goes to a place on that one, which its layer lies over.
        if (drag.list.dataset.canvasDrag) {
            const area = drag.list.dataset.canvasBeneath !== undefined && this.hostAreaOf(drag.list)
                ? this.hostAreaOf(drag.list).parentElement
                : drag.list.querySelector(':scope > .overseer-canvas > .canvas-scroll')
            return area ? [area] : []
        }
        if (drag.copy) return this.copyTargetsFor(drag)
        // Not moved where it says it stays - dragged at all only because its list copies too.
        if (drag.list.dataset.copyable === '1' && this.entryStays(this.nodeDrawnBy(drag.entry))) return []
        const template = drag.list.dataset.movable === '1' ? (drag.list.dataset.entryTemplate || '') : null
        for (const list of template === null ? [] : this.scopedAll('.overseer-list[data-movable="1"]')) {
            if (list.dataset.board || list.dataset.treeMove || list.dataset.canvasX) continue
            const accepts = list === drag.list
                ? list.dataset.sorted !== '1' || this.entriesTiedWith(list, drag.entry).length > 1
                :(template !== '' && list.dataset.entryTemplate === template && !drag.entry.contains(list))
            if (accepts) out.push(list)
        }
        for (const board of this.scopedAll('.overseer-list.view-board')) {
            const own = board === drag.list
            if (!own && (!template || board.dataset.movable !== '1'
                || board.dataset.entryTemplate !== template || drag.entry.contains(board))) continue
            out.push(...this.lanesTaking(board, drag.entry, own))
        }
        return out
    }

    /**
     * Everywhere a copy of a dragged entry can be dropped: its own list, and any list or board's
     * lane made from the same template that says `movable=true` or `copyable=true` - but never a
     * keyed list holding its key already, its own among them. The backend checks it all again.
     */
    copyTargetsFor(drag) {
        const out = []
        const template = drag.list.dataset.entryTemplate || ''
        const shares = (list) => list === drag.list
            || (template !== '' && list.dataset.entryTemplate === template && !drag.entry.contains(list))
        for (const list of this.scopedAll('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"]')) {
            if (list.dataset.board || list.dataset.treeMove || list.dataset.canvasX) continue
            if (shares(list) && !this.holdsKeyOf(list, drag.entry)) out.push(list)
        }
        for (const board of this.scopedAll('.overseer-list.view-board')) {
            if (board.dataset.movable !== '1' && board.dataset.copyable !== '1') continue
            if (shares(board) && !this.holdsKeyOf(board, drag.entry)) out.push(...this.lanesTaking(board, drag.entry, false))
        }
        return out
    }

    coerceSortKey(key) {
        // Support numbers and string keys; fall back to string comparison
        if (key === null || key === undefined) return Number.MAX_SAFE_INTEGER
        if (typeof key === 'number') return key
        // If OverseerValue serialized object, try common shapes
        if (typeof key === 'object') {
            if (key.Integer !== undefined) return Number(key.Integer)
            if (key.Float !== undefined) return floatOf(key.Float)
            if (key.String !== undefined) return String(key.String)
            // try toString last
            try { return String(key) } catch (_) { return Number.MAX_SAFE_INTEGER }
        }
        const n = Number(key)
        return isNaN(n) ? String(key) : n
    }

    createListItemElement(node) {
        const listItem = document.createElement('div')
        listItem.className = 'overseer-list-item'

    if (DEBUG_MODE) console.log('[DEBUG] createListItemElement:', { nodeType: node.node_type, node });

        // Check if this is a simple value list item (has a value parameter but no children)
        const hasValue = node.parameters && node.parameters["value"] !== undefined
        const hasChildren = node.children && Array.isArray(node.children) && node.children.length > 0
        
        if (hasValue && !hasChildren) {
            // This is a simple value list item like - "some string"
            if (DEBUG_MODE) console.log('[DEBUG] List item is simple value node:', node);
            const value = this.getNodeValue(node)
            if (value !== null && value !== undefined) {
                const valueElement = document.createElement('span')
                valueElement.className = 'overseer-list-value'
                this.setTextWithIcons(valueElement, value, node)
                listItem.appendChild(valueElement)
            }
        } else {
            // Check if it's a typed value node (string, int, float, bool, date, text)
            const valueTypes = ['string', 'int', 'float', 'bool', 'date', 'text']
            const nodeType = kindOf(node)
            
            if (valueTypes.includes(nodeType)) {
                let valueElement
                if (DEBUG_MODE) console.log('[DEBUG] List item is typed value node, extracting value:', node);
                switch (nodeType) {
                    case 'string':
                        valueElement = this.createStringElement(node)
                        break
                    case 'int':
                    case 'float':
                        valueElement = this.createNumberElement(node)
                        break
                    case 'bool':
                        valueElement = this.createBooleanElement(node)
                        break
                    case 'date':
                        valueElement = this.createDateElement(node)
                        break
                    case 'text':
                        valueElement = this.createTextElement(node)
                        break
                    default:
                        valueElement = this.setTextWithIcons(document.createElement('span'), this.getNodeValue(node) || '', node)
                }
                listItem.appendChild(valueElement)
            } else {
                // Complex list item with children: do NOT render children here.
                // Let the generic renderNode() flow render node.children exactly once
                // so inherited background-color is computed consistently per parent.
                if (hasChildren) {
                    if (DEBUG_MODE) console.log(`[DEBUG] List item is complex node with ${node.children.length} children (deferred to renderNode):`, node.children.map(c => ({ name: c.name, type: c.node_type, parameters: c.parameters })));
                } else {
                    if (DEBUG_MODE) console.log('[DEBUG] List item has no value or children:', node);
                }
            }
        }

    // Apply layout and node styles so spacing/appearance are consistent
    try { this.applyLayoutStyles(listItem, node) } catch(_) {}
    this.applyNodeStyles(listItem, node)
        return listItem
    }
}
