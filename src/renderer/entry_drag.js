import { failureIn, refusalIn } from './shared.js'

// Dragging entries: within a list, between lanes, in a tree.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class EntryDragMethods {
    /**
     * Let the entries of a list be dragged - to another place in it, or into another list.
     *
     * Only where the document says so: the list says `movable=true`, and writes are allowed
     * where it is, since a drag is a write. Two lists trade entries only when both are movable
     * and make their entries from the same template; the backend checks all of it again, so this
     * decides only what the page offers.
     *
     * One listener on the list rather than one per entry, so entries drawn again after a change
     * are draggable without anybody remembering to say so.
     */
    makeEntriesMovable(element, node) {
        if (!element || !node) return
        const said = String(this.getParameterValue(node, 'movable') ?? '').trim().toLowerCase()
        const moves = said === 'true' || said === 'anywhere'
        // `copyable=true`: a drag with the copy key held - or any drag, where the list does not
        // move its entries - leaves the entry where it is and puts a copy where it is dropped.
        const copies = String(this.getParameterValue(node, 'copyable') ?? '').trim().toLowerCase() === 'true'
        if (!moves && !copies) return
        if (this.getEffectiveMutableMode(node, element) !== 'true') return
        if (this.entriesAreTabs(node)) return
        // A timeline's bars stand on their days, and a drag moves them across those - see
        // `armTimelineDrag`: there is no order on screen to drag them into.
        if (element.classList.contains('view-timeline')) {
            delete element.dataset.movable
            delete element.dataset.copyable
            return
        }
        // Nor is there anywhere to drag to while a reader has it sorted: the order on screen is
        // not the list's, and a drag in it would write an order nobody can see.
        if (this.isColumnSorted(node)) {
            delete element.dataset.movable
            delete element.dataset.copyable
            return
        }
        // A list drawn in an order worked out from its entries has an order to drag into only
        // among the entries it ties, which it draws in the file's order: an entry dropped in it
        // from elsewhere lands where the order puts it.
        const sorted = this.getParameterValue(node, 'sort-by') != null
            || this.getParameterValue(node, 'sort_by') != null
            || this.getParameterValue(node, 'sort') != null
            || (node.children || []).some((c) => c?.parameters?._ui_sort_key !== undefined)
        // A tree's row is dragged with its branch, to a place among the rows - see
        // `followTreeDrag`; in a tree kept sorted, only to where its order puts it. Not one that
        // holds its children nested and is kept sorted, whose rows are entries of other lists.
        const tree = this.treeOf(node) !== '' && element.classList.contains('view-tree')
            && !(sorted && this.isNestedTree(node))
        if (!tree && this.isNestedTree(node)) return
        // A tree's rows, and a canvas's cards, are not copied: they go where their own drags put
        // them.
        const copiesHere = copies && !tree && element.dataset.canvasDrag !== '1'
        if (!moves && !copiesHere) return
        if (moves) element.dataset.movable = '1'
        else delete element.dataset.movable
        if (copiesHere) element.dataset.copyable = '1'
        else delete element.dataset.copyable
        const key = String(this.getParameterValue(node, 'key') ?? '').trim()
        if (key) element.dataset.listKey = key
        else delete element.dataset.listKey
        element.dataset.entryTemplate = this.entryTemplateOf(node)
        if (tree) element.dataset.treeMove = said === 'anywhere' ? 'anywhere' : 'siblings'
        else delete element.dataset.treeMove
        if (sorted) element.dataset.sorted = '1'
        else delete element.dataset.sorted
        this.listenForEntryDrags(element)
    }

    /// The listeners a list's entries are dragged by - once for each list element.
    listenForEntryDrags(element) {
        if (element.__movable) return
        element.__movable = true
        element.addEventListener('pointerdown', (event) => this.armEntryDrag(event, element))
        // A drag ends in a click on whatever it ended over, and that is not a press.
        element.addEventListener('click', (event) => {
            if (!this._dragJustEnded) return
            event.preventDefault()
            event.stopPropagation()
        }, true)
    }

    /// The template a list makes its entries from, by name - what `entry=<...>` says.
    entryTemplateOf(node) {
        const raw = node?.parameters?.entry
        const said = raw && typeof raw === 'object' ? (raw.Template ?? raw.String) : raw
        const last = String(said ?? '').split('/').pop().trim()
        return last.replace(/^<(.*)>$/, '$1').trim()
    }

    /**
     * A pointer went down in a movable list: it becomes a drag once it means one.
     *
     * With a mouse that is a few pixels of movement with the button held, so a click is still a
     * click and a double click still edits. A finger has to hold still a moment first, because a
     * finger that moves straight away is scrolling the page - and the page is used on a phone.
     * Never from inside something that keeps its own pointer: an editor, a box, a link. Nor from a
     * field's value, where a press and a move select its text: an entry is grabbed by what lies
     * around its values - a field's padding and label, the gaps between fields, its own space.
     * A grip (`mark (type="grip")`) the entry holds always drags it, and a finger on one drags at
     * once.
     */
    armEntryDrag(event, list) {
        if (this._entryDrag) return
        if (event.pointerType === 'mouse' && event.button !== 0) return
        const target = event.target
        if (!target || !target.closest) return
        // The innermost movable list a pointer is in is the one it drags in.
        if (target.closest('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"], .overseer-list[data-board-drag="1"], .overseer-list[data-canvas-drag="1"]') !== list) return
        // A grip is there to be dragged by, whatever lies around it.
        const grip = target.closest('.mark-grip')
        const byGrip = !!grip && list.contains(grip)
        if (!byGrip) {
            if (target.closest('textarea, select, input, a[href], [contenteditable="true"]')) return
            // The title an entry drawn under a canvas is held by is grabbed by its words too.
            const field = target.closest('.overseer-field')
            if (field && list.contains(field) && target !== field && !target.closest('label')
                && list.dataset.canvasBeneath === undefined) return
        }
        let entry = target
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry || !entry.dataset || !entry.dataset.uid || !entry.dataset.path) return
        // An entry drawn under another canvas is held by its title; the rest of it is that
        // canvas's bare surface, where a band starts - see `armCanvasBand`.
        if (list.dataset.canvasBeneath !== undefined && !byGrip) {
            const bar = this.canvasTitleBarOf(entry)
            if (!bar || !bar.contains(target)) return
        }
        if (!this.entryCanBeDragged(entry, list)) return

        const touch =event.pointerType === 'touch' || event.pointerType === 'pen'
        // A finger has no key to hold, so a list that only copies is not dragged by one.
        const copyable = list.dataset.copyable === '1' && !touch
        if (touch && list.dataset.movable !== '1' && list.dataset.boardDrag !== '1' && list.dataset.canvasDrag !== '1') return
        const drag = {
            list, entry, touch, copyable,
            copy: this.dragCopies(list, copyable, this.copyKeyHeld(event)),
            pointerId: event.pointerId,
            startX: event.clientX, startY: event.clientY,
            x: event.clientX, y: event.clientY,
            started: false, timer: null, target: null, before: null,
            // Alt or Shift held as an entry drawn under a canvas is taken: the cards on it go too.
            carry: !!(event.altKey || event.shiftKey),
        }
        const end = (dropped) => this.endEntryDrag(dropped)
        const onMove = (e) => {
            if (e.pointerId !== drag.pointerId) return
            drag.x = e.clientX
            drag.y = e.clientY
            this.switchEntryDrag(this.copyKeyHeld(e))
            const far = Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY)
            if (!drag.started) {
                if (drag.touch) { if (far > 8) end(false) }
                else if (far > 5) this.beginEntryDrag()
                return
            }
            e.preventDefault()
            this.followEntryDrag()
        }
        const onUp = (e) => {
            if (e.pointerId !== drag.pointerId) return
            // The key as it is when the entry is let go decides between a move and a copy.
            this.switchEntryDrag(this.copyKeyHeld(e))
            end(drag.started)
        }
        const onCancel = (e) => { if (e.pointerId === drag.pointerId) end(false) }
        // Once a finger is dragging, moving it must not scroll the page as well.
        const onTouchMove = (e) => { if (drag.started && e.cancelable) e.preventDefault() }
        const onKey = (e) => {
            if (e.key === 'Escape') end(false)
            else this.switchEntryDrag(this.copyKeyHeld(e))
        }
        const onKeyUp = (e) => this.switchEntryDrag(this.copyKeyHeld(e))
        // A long press asks for the browser's menu, which would end the drag under it.
        const onMenu = (e) => { if (drag.touch) e.preventDefault() }
        drag.off = () => {
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            window.removeEventListener('touchmove', onTouchMove)
            window.removeEventListener('keydown', onKey)
            window.removeEventListener('keyup', onKeyUp)
            window.removeEventListener('contextmenu', onMenu)
        }
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
        window.addEventListener('touchmove', onTouchMove, { passive: false })
        window.addEventListener('keydown', onKey)
        window.addEventListener('keyup', onKeyUp)
        window.addEventListener('contextmenu', onMenu)
        this._entryDrag = drag
        // A finger on a grip means the drag: the hold only stands in for knowing that.
        if (touch && byGrip) this.beginEntryDrag()
        else if (touch) drag.timer = setTimeout(() => this.beginEntryDrag(), 350)
    }

    /// Whether the key that turns a drag into a copy is held: Option on a Mac, where Ctrl and a
    /// click is the right button's, and Ctrl elsewhere, as file managers have it.
    copyKeyHeld(event) {
        if (!event) return false
        const platform = (typeof navigator !== 'undefined' && (navigator.userAgentData?.platform || navigator.platform || navigator.userAgent)) || ''
        return /mac|iphone|ipad/i.test(platform) ? !!event.altKey : !!event.ctrlKey
    }

    /// Whether a drag in `list` copies: with the key held, where its list says `copyable=true`, and
    /// always where the list copies and does not move - but a board's drag picks a lane, and
    /// copies only with the key held.
    dragCopies(list, copyable, held) {
        if (!copyable) return false
        return held || (list.dataset.movable !== '1' && !list.dataset.board)
    }

    /// The copy key pressed or let go during a drag: it becomes a copy or a move, and the places it
    /// can go are marked again.
    switchEntryDrag(held) {
        const drag = this._entryDrag
        if (!drag) return
        const copy = this.dragCopies(drag.list, drag.copyable, held)
        if (copy === drag.copy) return
        drag.copy = copy
        if (!drag.started) return
        drag.shell?.classList.toggle('is-copy', copy)
        document.body.classList.toggle('overseer-copying', copy)
        for (const shown of this.scopedAll('.accepts-drop, .drop-here')) shown.classList.remove('accepts-drop', 'drop-here')
        for (const target of this.dropTargetsFor(drag)) target.classList.add('accepts-drop')
        this.followEntryDrag()
    }

    /// Whether a keyed list already holds an entry with the dragged entry's key, so that a copy of
    /// it would share an address there.
    holdsKeyOf(list, entry) {
        const key = list.dataset.listKey
        if (!key) return false
        const value = (node) => {
            const field = node ? this.entryField(node, key) : null
            const held = field ? this.getNodeValue(field) : null
            return held === null || held === undefined ? '' : String(held).trim()
        }
        const wanted = value(this.nodeDrawnBy(entry))
        const node = this.nodeDrawnBy(list)
        return (node?.children || []).some((other) => other && value(other) === wanted)
    }

    /**
     * Whether an entry of a list that can be dragged in can be dragged now.
     *
     * Not when it says it stays where it is (`movable=false`, a pinned item's formula, say). Nor
     * in a list the document keeps sorted, when its order ties it with no other entry there and
     * there is no other list on the page that takes its entries.
     */
    entryCanBeDragged(entry, list) {
        // A copy leaves the entry where it is, so one that stays can be copied all the same.
        if (list.dataset.copyable === '1') return !this.isGivenEntry(this.nodeDrawnBy(entry))
        if (this.entryStays(this.nodeDrawnBy(entry))) return false
        // A board's entry is a value to pick, sorted or not, and a canvas's card a place to put.
        if (list.dataset.board || list.dataset.canvasDrag) return true
        if (list.dataset.sorted !== '1') return true
        if (this.entriesTiedWith(list, entry).length > 1) return true
        const template = list.dataset.entryTemplate || ''
        if (template === '') return false
        return Array.from(this.scopedAll('.overseer-list[data-movable="1"]'))
            .some((other) => other !== list && other.dataset.entryTemplate === template && !entry.contains(other))
    }

    /// Whether an entry says `movable=false` - usually from its template, often as a formula. An
    /// entry the template gives always stays: it is the template's, and stands first.
    entryStays(node) {
        if (!node) return false
        if (this.isGivenEntry(node)) return true
        const said = this.getParameterValue(node, 'movable')
        return said === false || String(said ?? '').trim().toLowerCase() === 'false'
    }

    /// Mark each grip on the page as one that drags its entry now or not, which is how it is drawn:
    /// faint where its list cannot be dragged, where its entry stays, or where it has nowhere to go.
    /// After every drawing, since a value can change any of them.
    arrangeGrips() {
        for (const grip of this.scopedAll('.mark-grip')) {
            grip.dataset.live = this.gripCanDrag(grip) ? '1' : '0'
        }
    }

    /// Whether a list entry is one its list's template gives, rather than one the document wrote.
    isGivenEntry(node) {
        const said = node && node.parameters ? node.parameters._entry_from_template : undefined
        return said === true || (said !== null && typeof said === 'object' && said.Boolean === true)
    }

    gripCanDrag(grip) {
        // The same list a press on it would drag in - see `armEntryDrag`.
        const list = grip.closest('.overseer-list[data-movable="1"], .overseer-list[data-copyable="1"], .overseer-list[data-board-drag="1"], .overseer-list[data-canvas-drag="1"]')
        if (!list) return false
        let entry = grip
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry || !entry.dataset || !entry.dataset.uid || !entry.dataset.path) return false
        return this.entryCanBeDragged(entry, list)
    }

    /// Whether an element is one of a list's entries: drawn in it, or in a column of it as a board.
    isEntryElementOf(el, list) {
        const parent = el.parentElement
        if (!parent) return false
        if (parent === list) return true
        const holds = parent.classList.contains('board-column-body')
            || parent.classList.contains('canvas-area')
        return holds && parent.closest('.overseer-list') === list
    }

    /// The pointer means a drag: lift the entry and mark where it can go.
    beginEntryDrag() {
        const drag = this._entryDrag
        if (!drag || drag.started) return
        // Nothing to lift when there is nowhere to put it: a board's entry whose value cannot be
        // picked, say.
        const targets = this.dropTargetsFor(drag)
        if (targets.length === 0) { this.endEntryDrag(false); return }
        drag.started = true
        clearTimeout(drag.timer)
        const rect = drag.entry.getBoundingClientRect()
        drag.offsetX = drag.startX - rect.left
        drag.offsetY = drag.startY - rect.top
        const ghost = drag.entry.cloneNode(true)
        ghost.removeAttribute('data-path')
        ghost.removeAttribute('data-uid')
        for (const inner of ghost.querySelectorAll('[data-path], [data-uid]')) {
            inner.removeAttribute('data-path')
            inner.removeAttribute('data-uid')
        }
        ghost.classList.add('overseer-drag-ghost')
        if (drag.list.dataset.treeMove) {
            // Lifted out of the tree: it stands where the pointer holds it, without its lines.
            ghost.classList.remove('tree-row')
            for (const lines of ghost.querySelectorAll('.tree-lines, .tree-gutter')) lines.remove()
            drag.tree = this.treeDragFrom(drag)
            for (const row of drag.tree?.branch || []) row.element?.classList.add('is-dragged')
        }
        ghost.style.width = `${rect.width}px`
        ghost.style.margin = '0'
        // A canvas card carries its place on the area inline; the shell already stands at the
        // pointer, so the copy kept there would stand that place further from it.
        ghost.style.left = ''
        ghost.style.top = ''
        const shell = this.dragShellFor(drag.entry, rect)
        shell.classList.toggle('is-copy', !!drag.copy)
        document.body.classList.toggle('overseer-copying', !!drag.copy)
        shell.appendChild(ghost)
        document.body.appendChild(shell)
        drag.ghost = ghost
        drag.shell = shell
        const line = document.createElement('div')
        line.className = 'overseer-drop-line'
        line.hidden = true
        document.body.appendChild(line)
        drag.line = line
        drag.entry.classList.add('is-dragged')
        document.body.classList.add('overseer-dragging')
        try { window.getSelection()?.removeAllRanges() } catch (_) { /* nothing selected */ }
        for (const target of targets) target.classList.add('accepts-drop')
        if (drag.list.dataset.canvasDrag) this.liftPickedCards(drag)
        this.followEntryDrag()
    }

    /// What a lifted entry is carried in: an empty copy of what it is drawn in, so that the rules
    /// keyed on its parent - a table row's columns, a board's cards - still shape it under the
    /// pointer. Its columns are frozen at the widths they have now, since one row alone would size
    /// them differently, and it is stripped of everything that would make it a list to drop into.
    dragShellFor(entry, rect) {
        const parent = entry.parentElement
        const shell = parent.cloneNode(false)
        for (const name of ['id', 'data-path', 'data-uid', 'data-movable', 'data-copyable', 'data-board-drag', 'data-canvas-drag', 'data-sorted']) {
            shell.removeAttribute(name)
        }
        shell.classList.remove('accepts-drop', 'drop-here', 'is-dragged', 'filtered-out')
        shell.classList.add('overseer-drag-shell')
        shell.hidden = false
        const computed = getComputedStyle(parent)
        if (computed.display === 'grid' || computed.display === 'inline-grid' || parent.style.gridTemplateColumns) {
            const columns = computed.gridTemplateColumns
            shell.style.gridTemplateColumns = columns && columns !== 'none' ? columns : parent.style.gridTemplateColumns
        }
        for (const property of ['margin', 'padding', 'border', 'outline', 'box-shadow', 'background', 'height', 'min-height', 'max-height', 'max-width']) {
            shell.style.removeProperty(property)
        }
        shell.style.setProperty('margin', '0', 'important')
        shell.style.setProperty('padding', '0', 'important')
        shell.style.setProperty('border', 'none', 'important')
        shell.style.setProperty('outline', 'none', 'important')
        shell.style.setProperty('box-shadow', 'none', 'important')
        shell.style.setProperty('background', 'transparent', 'important')
        shell.style.setProperty('width', `${rect.width}px`, 'important')
        return shell
    }

    /// The entries of a list a drop can go before, in the order they are drawn.
    droppableEntries(list, dragged) {
        return Array.from(list.children).filter((el) => el !== dragged
            && el.dataset && el.dataset.uid && el.dataset.path
            && !el.hidden && !el.classList.contains('filtered-out'))
    }

    /// The entries drawn in a sorted list that its order ties with `entry`, the entry among them,
    /// in the order they are drawn. Ties are drawn in the order the file has them, so these are
    /// the entries it can be dragged among: the drag writes that order, and nothing else.
    entriesTiedWith(list, entry) {
        const key = this.sortKeyOf(this.nodeDrawnBy(entry))
        return this.droppableEntries(list, null).filter((el) => el === entry
            || this.compareSortKeys(this.sortKeyOf(this.nodeDrawnBy(el)), key) === 0)
    }

    /// Where in the file an entry dropped among its ties goes: before the tie it was dropped
    /// before, or - dropped after the last of them - before whatever the file has after that one,
    /// so it ends up after every tie.
    beforeAmongTies(drag) {
        const read = (el) => JSON.parse(el.dataset.path)
        if (drag.before) return read(drag.before)
        const ties = this.entriesTiedWith(drag.list, drag.entry).filter((el) => el !== drag.entry)
        const last = ties[ties.length - 1]
        const entries = this.nodeDrawnBy(drag.list)?.children || []
        const at = last ? entries.indexOf(this.nodeDrawnBy(last)) : -1
        if (at < 0) return null
        const drawn = new Map()
        for (const el of drag.list.children) {
            if (el !== drag.entry && el.dataset && el.dataset.uid && el.dataset.path) drawn.set(this.nodeDrawnBy(el), el)
        }
        for (const node of entries.slice(at + 1)) {
            const el = drawn.get(node)
            if (el) return read(el)
        }
        return null
    }

    /**
     * Where a tree's row stands as it is lifted: the rows of the tree, those of its branch, which
     * go with it, and the rest, which it can be dropped among - with its depth, its parent's row
     * and the sibling it stands before, to tell a drop where it already was.
     */
    treeDragFrom(drag) {
        const rows = drag.list.__treeRows || []
        const at = rows.findIndex((row) => row.element === drag.entry)
        if (at < 0) return null
        const depth = rows[at].depth
        let end = at + 1
        while (end < rows.length && rows[end].depth > depth) end += 1
        const next = rows[end] && rows[end].depth === depth ? rows[end] : null
        return {
            rows, depth, next,
            branch: rows.slice(at, end),
            rest: rows.slice(0, at).concat(rows.slice(end)),
            parent: rows[at].parent >= 0 ? rows[rows[at].parent] : null,
        }
    }

    /// How far each depth of a tree stands in, in pixels - its `indent=`, or the theme's.
    treeIndentOf(element) {
        let said = NaN
        try { said = parseFloat(getComputedStyle(element).getPropertyValue('--tree-indent')) } catch (_) { /* unlaid */ }
        return said > 0 ? said : 18
    }

    /**
     * A tree's row dragged over its tree: the gap between the rows drawn there that the pointer
     * is nearest is where it goes, and how far right it has been carried, a depth for each
     * `indent`, how deep - as in an outliner. In a gap, the depths open run from the row below's,
     * which it would otherwise cut from its parent, to one under the row above, unless that row
     * is folded. With `movable=true` only the depth and parent it has are open, so it stays among
     * its siblings.
     */
    followTreeDrag(drag) {
        const tree = drag.tree
        const line = drag.line
        const shown = tree.rest.filter((row) => row.element && !row.element.hidden
            && !row.element.classList.contains('tree-folded-away')
            && !row.element.classList.contains('filtered-out'))
        let gap = shown.length
        for (let i = 0; i < shown.length; i++) {
            const r = shown[i].element.getBoundingClientRect()
            if (drag.y < r.top + r.height / 2) { gap = i; break }
        }
        const above = gap > 0 ? shown[gap - 1] : null
        const below = gap < shown.length ? shown[gap] : null
        const most = above ? above.depth + (above.folded && above.kids > 0 ? 0 : 1) : 0
        const least = Math.min(below ? below.depth : 0, most)
        const indent = this.treeIndentOf(drag.list)
        const depth = drag.list.dataset.treeMove === 'anywhere'
            ? Math.max(least, Math.min(most, tree.depth + Math.round((drag.x - drag.startX) / indent)))
            : tree.depth
        // Read in all the rows but the branch, folded and filtered ones too: the parent is the
        // nearest row before the gap standing less deep, and the siblings either side are the
        // nearest at the same depth before anything less deep.
        const at = below ? tree.rest.indexOf(below) : tree.rest.length
        let parent = null
        let prev = null
        for (let i = at - 1; i >= 0; i--) {
            const row = tree.rest[i]
            if (row.depth < depth) { parent = row; break }
            if (row.depth === depth && !prev) prev = row
        }
        let next = null
        for (let i = at; i < tree.rest.length; i++) {
            const row = tree.rest[i]
            if (row.depth < depth) break
            if (row.depth === depth) { next = row; break }
        }
        // A tree kept sorted draws siblings in its order, and the file's only among ties: a row
        // goes only where that order puts it among its new siblings.
        const key = drag.list.dataset.sorted === '1' ? this.sortKeyOf(tree.branch[0].entry) : undefined
        const outOfOrder = drag.list.dataset.sorted === '1'
            && ((prev && this.compareSortKeys(this.sortKeyOf(prev.entry), key) > 0)
                || (next && this.compareSortKeys(this.sortKeyOf(next.entry), key) < 0))
        if (depth < least || depth > most || (parent ? parent.depth !== depth - 1 : depth !== 0)
            || (drag.list.dataset.treeMove !== 'anywhere' && parent !== tree.parent) || outOfOrder) {
            line.hidden = true
            return
        }
        drag.treeDrop = { depth, parent, prev, next }
        const table = drag.list.classList.contains('view-table')
        // A tree cell on the row's edge stands in with a row that stands in whole, and so does
        // every cell of a row wrapped into lines.
        const inWithRow = table && drag.list.classList.contains('tree-stands')
            && (drag.list.dataset.treeAt === '1' || drag.list.classList.contains('table-narrow'))
        const startOf = (row) => {
            const cell = table ? row.element.querySelector('.tree-cell') : null
            const r = (cell || row.element).getBoundingClientRect()
            return cell ? r.left - (inWithRow ? row.depth * indent : 0) : r.left - (row.depth + 1) * indent
        }
        const ref = below || above
        const list = drag.list.getBoundingClientRect()
        const left = ref ? startOf(ref) + (depth + 1) * indent : list.left
        const top = below
            ? below.element.getBoundingClientRect().top - 2
            : above ? above.element.getBoundingClientRect().bottom - 1 : list.top
        line.hidden = false
        line.style.left = `${left}px`
        line.style.top = `${top}px`
        line.style.width = `${Math.max(24, list.right - left - 4)}px`
        line.style.height = '3px'
    }

    /**
     * A tree's row let go in a gap of its tree: its entry moves there, its branch with it.
     *
     * In a tree that holds its children nested, that is a move into the list of the parent's row
     * - or the tree's own, at the top - before the sibling that follows. In one by a parent field
     * it is a move within the list that writes the parent too, as one change with the field's
     * `on change` run in it: before the sibling that follows, or, after the last of them, before
     * whatever the file has after the sibling before it - or after the parent, for an only child -
     * since siblings are drawn in the file's order. Its children stay where they are in the file:
     * they name it, wherever it is.
     */
    dropInTree(drag) {
        const { tree, treeDrop: to } = drag
        if (to.parent === tree.parent && to.next === tree.next) return
        const listNode = this.nodeDrawnBy(drag.list)
        const name = this.treeOf(listNode)
        if (!listNode || !name) return
        const read = (el) => JSON.parse(el.dataset.path)
        const pathOf = (row) => (row.element && row.element.dataset.path ? read(row.element) : row.path)
        const entryPath = read(drag.entry)
        const listPath = read(drag.list)
        const failed = (err) => console.warn('The move failed:', err)
        if (this.isNestedTree(listNode)) {
            let into = listPath
            if (to.parent) {
                const kids = this.entryField(to.parent.entry, name, name)
                into = kids ? this.fieldPathIn(to.parent.entry, pathOf(to.parent), kids) : null
                if (!into) return
            }
            this.moveEntry(drag.entry, entryPath, into, to.next ? pathOf(to.next) : null).catch(failed)
            return
        }
        let before = to.next ? pathOf(to.next) : null
        const after = to.next ? null : (to.prev || to.parent)
        if (after) {
            const entries = listNode.children || []
            const byEntry = new Map(tree.rows.map((row) => [row.entry, row]))
            const from = entries.indexOf(after.entry)
            for (const entry of from < 0 ? [] : entries.slice(from + 1)) {
                const row = byEntry.get(entry)
                if (row && row !== tree.branch[0]) { before = pathOf(row); break }
            }
        }
        const keyField = this.getParameterValue(listNode, 'key')
        const keyOf = (entry) => {
            const field = keyField ? this.entryField(entry, keyField) : null
            const held = field ? this.getNodeValue(field) : null
            return held === null || held === undefined ? '' : String(held).trim()
        }
        const entryNode = tree.branch[0].entry || this.nodeDrawnBy(drag.entry)
        const field = this.entryField(entryNode, name)
        const fieldPath = field ? this.fieldPathIn(entryNode, entryPath, field) : null
        // Named from the entry: where it lands, and so what it is called, is the move's to say.
        const named = fieldPath && fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
            ? fieldPath.slice(entryPath.length)
            : [name]
        const parent = to.parent ? keyOf(to.parent.entry) : ''
        this.moveEntry(drag.entry, entryPath, listPath, before, { node_path: named, value: { String: parent } })
            .catch(failed)
    }

    /// Move the lifted entry with the pointer, and say where it would land.
    followEntryDrag() {
        const drag = this._entryDrag
        if (!drag || !drag.started) return
        drag.shell.style.left = `${drag.x - drag.offsetX}px`
        drag.shell.style.top = `${drag.y - drag.offsetY}px`
        const under = typeof document.elementFromPoint === 'function'
            ? document.elementFromPoint(drag.x, drag.y)
            : null
        const wanted = '.board-column.accepts-drop, .canvas-scroll.accepts-drop, .overseer-list.accepts-drop'
        let target = under && under.closest ? under.closest(wanted) : null
        // A tree's row is carried left to stand less deep, which takes the pointer past the
        // tree's edge when the rows start there, as a table's do: level with the tree, it is
        // still over it.
        if (drag.tree && target !== drag.list) {
            const r = drag.list.getBoundingClientRect()
            if (drag.y >= r.top && drag.y <= r.bottom) target = drag.list
        }
        for (const shown of this.scopedAll('.drop-here')) {
            if (shown !== target) shown.classList.remove('drop-here')
        }
        drag.target = target
        drag.before = null
        drag.treeDrop = null
        const line = drag.line
        if (!target) { line.hidden = true; return }
        target.classList.add('drop-here')
        if (target === drag.list && drag.tree) { this.followTreeDrag(drag); return }
        if (target.classList.contains('canvas-scroll')) { this.followCanvasDrag(drag); return }
        let list = target
        let across
        if (target.classList.contains('board-column')) {
            // A lane has a place to drop into only on a board that keeps an order of its own: on
            // any other, the entry stands in its lane where the list has it.
            const board = target.closest('.overseer-list')
            if (board.dataset.movable !== '1' || board.dataset.sorted === '1') { line.hidden = true; return }
            list = target.querySelector(':scope > .board-column-body')
            across = board.dataset.boardLanes === 'rows'
        } else {
            // A list kept sorted orders what comes from elsewhere itself, and what is moved
            // within it only among the entries its order ties with it.
            if (list.dataset.sorted === '1' && list !== drag.list) { line.hidden = true; return }
            across = list.classList.contains('layout-horizontal') || list.classList.contains('layout-flow')
        }
        const entries = list.dataset.sorted === '1' && list === drag.list
            ? this.entriesTiedWith(list, drag.entry).filter((el) => el !== drag.entry)
            : this.droppableEntries(list, drag.entry)
        for (const el of entries) {
            const r = el.getBoundingClientRect()
            const goesBefore = across
                ? (drag.y < r.top || (drag.y <= r.bottom && drag.x < r.left + r.width / 2))
                : drag.y < r.top + r.height / 2
            if (goesBefore) { drag.before = el; break }
        }
        const place = (left, top, width, height) => {
            line.hidden = false
            line.style.left = `${left}px`
            line.style.top = `${top}px`
            line.style.width = `${width}px`
            line.style.height = `${height}px`
        }
        const last = entries[entries.length - 1]
        if (drag.before) {
            const r = drag.before.getBoundingClientRect()
            if (across) place(r.left - 2, r.top, 3, r.height)
            else place(r.left, r.top - 2, r.width, 3)
        } else if (last) {
            const r = last.getBoundingClientRect()
            if (across) place(r.right - 1, r.top, 3, r.height)
            else place(r.left, r.bottom - 1, r.width, 3)
        } else {
            const r = list.getBoundingClientRect()
            place(r.left, r.top, r.width, 3)
        }
    }

    /// Let go: put everything back, and write the move when it was dropped somewhere new.
    endEntryDrag(dropped) {
        const drag = this._entryDrag
        if (!drag) return
        this._entryDrag = null
        clearTimeout(drag.timer)
        drag.off()
        if (!drag.started) return
        drag.shell?.remove()
        drag.line?.remove()
        drag.entry.classList.remove('is-dragged')
        for (const row of drag.tree?.branch || []) row.element?.classList.remove('is-dragged')
        document.body.classList.remove('overseer-dragging', 'overseer-copying')
        for (const list of this.scopedAll('.accepts-drop, .drop-here')) {
            list.classList.remove('accepts-drop', 'drop-here')
        }
        this._dragJustEnded = true
        setTimeout(() => { this._dragJustEnded = false }, 0)
        if (!dropped || !drag.target || !drag.target.classList.contains('canvas-scroll')) this.putBackPickedCards(drag)
        if (!dropped || !drag.target) return
        if (drag.tree) {
            if (drag.target === drag.list && drag.treeDrop) this.dropInTree(drag)
            return
        }
        if (drag.target.classList.contains('board-column')) {
            this.dropInLane(drag)
            return
        }
        if (drag.target.classList.contains('canvas-scroll')) {
            this.dropOnCanvas(drag)
            return
        }
        const sorted = drag.target.dataset.sorted === '1'
        const read = (el) => JSON.parse(el.dataset.path)
        if (drag.copy) {
            // A list kept sorted puts the copy where its order says.
            const before = drag.before && !sorted ? read(drag.before) : null
            this.copyEntry(drag.entry, read(drag.entry), read(drag.target), before)
                .catch((err) => console.warn('The copy failed:', err))
            return
        }
        if (drag.target === drag.list) {
            // Dropped where it was drawn already: nothing to write.
            const entries = sorted
                ? this.entriesTiedWith(drag.list, drag.entry)
                : this.droppableEntries(drag.list, null)
            const next = entries[entries.indexOf(drag.entry) + 1] || null
            if (drag.before === next) return
        }
        let before = drag.before && !sorted ? read(drag.before) : null
        if (sorted && drag.target === drag.list) before = this.beforeAmongTies(drag)
        this.moveEntry(drag.entry, read(drag.entry), read(drag.target), before)
            .catch((err) => console.warn('The move failed:', err))
    }

    /**
     * An entry let go over a lane of a board: it takes the lane's value.
     *
     * On a board that does not say `movable=true` that is all - the value written as its picker
     * would write it, the entry staying where it is in the list. On one that does, the entry is
     * also moved: into the board from another list, or to its place among the lane's entries,
     * and the move and the value are one change, with the field's `on change` run in it.
     */
    dropInLane(drag) {
        const lane = drag.target
        const board = lane.closest('.overseer-list')
        const value = lane.dataset.value
        const entryNode = this.nodeDrawnBy(drag.entry)
        const field = entryNode ? this.entryField(entryNode, board.dataset.board) : null
        if (!field) return
        const held = String(this.getNodeValue(field) ?? '').trim()
        const read = (el) => JSON.parse(el.dataset.path)
        const entryPath = read(drag.entry)
        const fieldPath = this.fieldPathIn(entryNode, entryPath, field)
        if (!fieldPath) return
        if (board.dataset.movable !== '1' && !drag.copy) {
            this.writeEnumValue(field, fieldPath, held, value)
                .catch((err) => console.warn('The write failed:', err))
            return
        }
        const body = lane.querySelector(':scope > .board-column-body')
        if (board === drag.list && value === held && !drag.copy) {
            // Dropped where it was drawn already: nothing to write.
            const entries = this.droppableEntries(body, null)
            const next = entries[entries.indexOf(drag.entry) + 1] || null
            if (drag.before === next) return
        }
        let before = null
        if (board.dataset.sorted !== '1') {
            before = drag.before ? read(drag.before) : this.entryAfterLane(board, body, drag.entry)
        }
        // Named from the entry: where it lands, and so what it is called, is the move's to say.
        const named = fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
            ? fieldPath.slice(entryPath.length)
            : [field.name]
        const setting = { node_path: named, value: { String: value } }
        if (drag.copy) {
            this.copyEntry(drag.entry, entryPath, read(board), before, setting)
                .catch((err) => console.warn('The copy failed:', err))
            return
        }
        this.moveEntry(drag.entry, entryPath, read(board), before, setting)
            .catch((err) => console.warn('The move failed:', err))
    }

    /// Where an entry dropped after the last one of a lane goes in its list: before whichever
    /// entry the list has next, in any lane - or last, when nothing follows.
    entryAfterLane(board, body, dragged) {
        const inLane = Array.from(body.children).filter((el) => el !== dragged && el.dataset && el.dataset.uid)
        const last = inLane[inLane.length - 1]
        if (!last) return null
        const doc = this.app && this.app.currentDocument
        let node = null
        try { node = this.findNodeByPath(doc, JSON.parse(board.dataset.path || '[]')) } catch (_) { node = null }
        if (!node) return null
        const order = this.inDisplayOrder(node)
        const at = order.findIndex((entry) => entry && entry.__uid === last.dataset.uid)
        for (const entry of at < 0 ? [] : order.slice(at + 1)) {
            const el = entry && entry.__uid
                ? Array.from(board.querySelectorAll('.board-column-body > [data-uid]'))
                    .find((e) => e.dataset.uid === entry.__uid)
                : null
            if (el && el !== dragged && el.dataset.path) return JSON.parse(el.dataset.path)
        }
        return null
    }

    /**
     * Ask for an entry to be moved, and show what the file then says.
     *
     * Nothing is moved on the page first: the backend decides, and the answer is the document as
     * it is after the move - the same answer a press gets, taken on the same way. `setting` is a
     * field of the entry, named from it, to write where it lands - see `dropInLane`.
     */
    async moveEntry(element, entryPath, toListPath, beforePath, setting) {
        return this.writeByInstruction(element, 'move_overseer_entry', {
            entry_path: entryPath,
            entryPath,
            to_list_path: toListPath,
            toListPath,
            before: beforePath,
            ...(setting ? { setting } : {}),
        })
    }

    /// Ask for a copy of an entry to be put in a list, as `moveEntry` asks for a move.
    async copyEntry(element, entryPath, toListPath, beforePath, setting) {
        return this.writeByInstruction(element, 'copy_overseer_entry', {
            entry_path: entryPath,
            entryPath,
            to_list_path: toListPath,
            toListPath,
            before: beforePath,
            ...(setting ? { setting } : {}),
        })
    }

    /**
     * Send an instruction that changes the document's shape or several of its values, and show
     * what the file then says - a move, or a card placed on a canvas.
     */
    async writeByInstruction(element, instruction, args) {
        const app = this.app
        if (!app || !app.currentFile) return
        let update = null
        app._writingByInstruction = (app._writingByInstruction || 0) + 1
        try {
            update = await this.ask(instruction, {
                path: app.currentFile,
                ...app.showing?.(),
                ...args,
            })
        } catch (e) {
            // What was shown where it was let go stands where the document says again.
            try { this.arrangeCanvases() } catch (_) { /* the reason is still said */ }
            try { this.arrangeTimelines() } catch (_) { /* the reason is still said */ }
            const said = refusalIn(e)
            if (said !== null) this.sayRefused(element, said)
            else {
                console.warn(`[Overseer] ${instruction} was refused`, e)
                this.sayFailed(element, failureIn(e))
            }
            return
        } finally {
            app._writingByInstruction -= 1
        }
        if (!update) return
        app.alreadyWritten && app.alreadyWritten(update)
        if (Array.isArray(update.changes)) {
            app.tookTheText(update)
            const touched = app.applyDocumentChanges(app.currentDocument, update.changes)
            try {
                this.repaintNodes(touched, app.currentDocument)
            } catch (e) {
                console.error('Render error (move repaint):', e)
                this.renderDocument(app.currentDocument)
            }
        } else if (Array.isArray(update.nodes)) {
            app._currentText = typeof update.text === 'string' ? update.text : null
            app._textVersion = null
            if (typeof app._applyResolvedDocumentWithFormulaPreservation === 'function') {
                app._applyResolvedDocumentWithFormulaPreservation(update.nodes)
            } else {
                app.currentDocument = update.nodes
            }
            this.renderDocument(app.currentDocument)
        }
    }
}
