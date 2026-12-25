import { anchorSides, kindOf, nodeFitsAddress } from './shared.js'

// Folds and floats.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class FoldMethods {
    /// Whether a div says it can be folded away - `foldable=true`.
    isFoldable(node) {
        if (!node || String(node.node_type || node.type || '').toLowerCase() !== 'div') return false
        const said = this.getParameterValue(node, 'foldable')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// The header a foldable div is pressed by: its label, or nothing when it has none.
    foldHeaderLabel(node) {
        const label = this.getParameterValue(node, 'label')
        return (label === null || label === undefined) ? '' : String(label)
    }

    /// What a fold is kept under: where the div is, with an entry of a keyed list named by its key.
    ///
    /// Not the rendered path alone, which names an entry by its place - sort the list, or filter
    /// it, and a fold would stay where it was and land on another item. A list without a key has
    /// nothing better than the place, so there a fold stays with the place.
    foldKeyFor(path) {
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(path) || !Array.isArray(doc)) return JSON.stringify(path || [])
        const segments = []
        let parent = null
        for (let i = 0; i < path.length; i++) {
            const node = this.findNodeByPath(doc, path.slice(0, i + 1))
            let segment = path[i]
            const keyField = parent && String(parent.node_type || parent.type || '').toLowerCase() === 'list'
                ? this.getParameterValue(parent, 'key') : null
            if (node && keyField) {
                const field = (node.children || []).find((c) => c?.name === keyField)
                const held = field ? this.getNodeValue(field) : null
                if (held !== null && held !== undefined && String(held) !== '') segment = `[${held}]`
            }
            segments.push(segment)
            parent = node
        }
        return segments.join('/')
    }

    /// The folds of the document open in this tab, from where they were kept across a reload.
    ///
    /// Per tab, in sessionStorage: a fold is how somebody is looking, so another tab, another
    /// person and the file itself never see it. Each is kept with what the document said when it
    /// was made - see `isFolded`.
    foldsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._folds || this._foldsFile !== file) {
            this._foldsFile = file
            this._folds = new Map()
            try {
                const kept = JSON.parse(sessionStorage.getItem(`overseer.folds:${file}`) || '[]')
                if (Array.isArray(kept)) for (const [key, state] of kept) this._folds.set(key, state)
            } catch (_) { /* nothing kept */ }
        }
        return this._folds
    }

    keepFolds() {
        try {
            sessionStorage.setItem(`overseer.folds:${this._foldsFile || ''}`, JSON.stringify([...this.foldsHere()]))
        } catch (_) { /* not kept past this page */ }
    }

    /// What the document says about a div's fold - `folded`, a value or a formula.
    foldedAsSaid(node) {
        const said = this.getParameterValue(node, 'folded')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// Whether a foldable div is folded now.
    ///
    /// The document says where it starts, and a press or a fold action moves it from there. What
    /// was moved holds only while the document goes on saying what it said when it was moved:
    /// once `folded` reads otherwise - a formula over a guarded flag, say, which a "fold all"
    /// button turns over - the page lets go and the div follows the document. That is how one
    /// press folds every div that reads the flag, and each can still be opened by hand after.
    isFolded(node, path) {
        const said = this.foldedAsSaid(node)
        const folds = this.isFloating(node) ? this.floatsHere() : this.foldsHere()
        const key = this.foldKeyFor(path)
        const state = folds.get(key)
        if (!state) return said
        if (state.said === said) return !!state.folded
        folds.delete(key)
        this.keepFolds()
        return said
    }

    /// Fold a div, or bring it back, and draw what that changes.
    setFolded(node, path, folded) {
        const said = this.foldedAsSaid(node)
        const floating = this.isFloating(node)
        const folds = floating ? this.floatsHere() : this.foldsHere()
        const key = this.foldKeyFor(path)
        // Back to what the document says is the document's again.
        if (folded === said) folds.delete(key)
        else folds.set(key, { folded, said })
        if (floating) this.noteFloatOpener(path, folded)
        else this.keepFolds()
        const doc = this.app && this.app.currentDocument
        // Drawn again from the div, or from the nearest drawn ancestor when it was folded away.
        let drawn = false
        for (let i = path.length; i > 0 && !drawn; i--) {
            drawn = !!this.rerenderSubtree(doc, path.slice(0, i))
        }
        if (!drawn) this.renderDocument(doc)
        // A button that opens this div may be outside what was drawn again.
        this.scopedAll('.overseer-fold-button').forEach((button) => this.showFoldPressed(button))
        if (floating) this.placeFloats()
    }

    /// How many of its last entries a list shows until asked for the rest - `show-last` - or 0
    /// when it shows them all. A list laid out by more than the order of its entries - a table, a
    /// board, a tree - is drawn whole.
    showLastOf(list) {
        if (kindOf(list) !== 'list') return 0
        const said = Math.floor(Number(this.getParameterValue(list, 'show-last')))
        if (!(said > 0)) return 0
        if (this.getParameterValue(list, 'view') || this.treeOf(list) || this.entriesAreTabs(list)) return 0
        return said
    }

    /// The entries a list could draw, in the order it shows them, that stand before its last
    /// `show-last` - whether or not the viewer has asked to see them.
    earlierEntries(list) {
        const last = this.showLastOf(list)
        if (!last) return []
        return this.inDisplayOrder(list).filter((entry) => this.shouldRenderChild(list, entry)).slice(0, -last)
    }

    /// The entries a list keeps out of sight now: the earlier ones, until the viewer asks for them
    /// or a box narrowing the list searches it.
    stashedEntries(list, path) {
        if (!this.showLastOf(list) || !Array.isArray(path)) return []
        return this.showsEarlier(path) || this.isNarrowed(path) ? [] : this.earlierEntries(list)
    }

    /// Kept with the folds, since it is one more way of looking: in this tab, across a reload, by
    /// the entry's key inside a keyed list. Under a name no div's fold can have.
    earlierKeyFor(path) {
        return `earlier:${this.foldKeyFor(path)}`
    }

    showsEarlier(path) {
        return this.foldsHere().has(this.earlierKeyFor(path))
    }

    /// Keep whether a list shows its earlier entries, without drawing it.
    keepEarlierShown(path, shown) {
        if (shown) this.foldsHere().set(this.earlierKeyFor(path), { folded: false, said: true })
        else this.foldsHere().delete(this.earlierKeyFor(path))
        this.keepFolds()
    }

    showEarlier(path, shown) {
        this.keepEarlierShown(path, shown)
        const doc = this.app && this.app.currentDocument
        if (!this.rerenderSubtree(doc, path)) this.renderDocument(doc)
    }

    /// Whether a box that narrows this list holds something.
    isNarrowed(path) {
        const at = path.join('/')
        return [...(this._narrowings?.values() || [])]
            .some((box) => String(box.text || '').trim() !== '' && box.target.join('/') === at)
    }

    /// Draw again the lists that a narrowing box has begun to search, or has let go of: a list
    /// being searched is searched whole, its earlier entries too.
    followNarrowings(doc, targets) {
        for (const target of targets) {
            const list = this.findNodeByPath(doc, target)
            if (!list || !this.showLastOf(list)) continue
            const element = this.drawnElementAt(target, 'overseer-list')
            if (element && (element.dataset.searchedWhole === '1') !== this.isNarrowed(target)) {
                this.rerenderSubtree(doc, target)
            }
        }
    }

    /// The line over the entries of a list that says how many earlier ones there are, and shows
    /// them or puts them away.
    ///
    /// Counted from what is drawn rather than from `show-last`: an entry that a new one has pushed
    /// past the last few stays until the list is drawn again - see `repaintEntries`.
    drawEarlierLine(element, node, path) {
        element.querySelector(':scope > .overseer-entries-earlier')?.remove()
        if (!this.showLastOf(node) || !Array.isArray(path)) return
        const narrowed = this.isNarrowed(path)
        element.dataset.searchedWhole = narrowed ? '1' : ''
        if (narrowed) return
        const shown = this.showsEarlier(path)
        const earlier = this.earlierEntries(node)
        const count = shown ? earlier.length : earlier.filter((entry) => !this.entryElementIn(element, entry)).length
        if (count === 0) return
        const line = document.createElement('div')
        line.className = 'overseer-entries-earlier'
        const said = document.createElement('span')
        said.className = 'overseer-entries-left-out-count'
        said.textContent = count === 1 ? '1 earlier entry' : `${count} earlier entries`
        const ask = document.createElement('button')
        ask.type = 'button'
        ask.className = 'overseer-show-more'
        ask.textContent = shown ? 'hide earlier' : 'show all'
        ask.setAttribute('aria-expanded', shown ? 'true' : 'false')
        ask.addEventListener('click', (event) => {
            event.preventDefault()
            event.stopPropagation()
            this.showEarlier(path, !shown)
        })
        line.append(said, ask)
        element.insertBefore(line, element.firstChild)
    }

    /// The element of an entry among those a list has drawn, if it has.
    entryElementIn(element, entry) {
        if (!entry?.__uid) return null
        return Array.from(element.children).find((el) => el.getAttribute('data-uid') === String(entry.__uid)) || null
    }

    /// Whether a list drawn on the page leaves this entry out as an earlier one.
    isStashed(list, entry) {
        return !!this.showLastOf(list) && !this.drawnElementOf(entry)
            && this.stashedEntries(list, list.__overseer_path).includes(entry)
    }

    /// Whether a foldable div is drawn over the page while it is open - `float=true`.
    isFloating(node) {
        if (!this.isFoldable(node)) return false
        const said = this.getParameterValue(node, 'float')
        return said === true || String(said).toLowerCase() === 'true'
    }

    /// The folds of floating divs: held while the page is looking at this document, and never kept
    /// past a reload. A floating div is short-lived - a menu, a picker - and one that came back
    /// open after a reload would sit over whatever is under it.
    floatsHere() {
        const file = (this.app && this.app.currentFile) || ''
        if (!this._floats || this._floatsFile !== file) {
            this._floatsFile = file
            this._floats = new Map()
            this._floatOpeners = new Map()
        }
        return this._floats
    }

    /// Remember what opened a floating div - the element pressed last, by its drawn path, so that
    /// it is found again after a redraw - and in what order the open ones were opened, for Escape.
    noteFloatOpener(path, folded) {
        this.floatsHere()
        const key = JSON.stringify(path)
        this._floatOpeners.delete(key)
        if (folded) return
        const pressed = this._lastPressed
        const drawn = pressed && typeof pressed.closest === 'function' ? pressed.closest('[data-path]') : null
        this._floatOpeners.set(key, pressed ? { element: pressed, path: drawn ? drawn.dataset.path : null } : null)
    }

    /// A node's `offset-x`/`offset-y` and `on-top`. An offset is drawn with the `translate`
    /// property, which takes no room and moves nothing around the node, and which is apart from
    /// the `transform` a `motion` plays, so a pop does not snap it back; a per cent of it is of the
    /// node's own size. `on-top=true` lifts the node out of the flow and lays it over its parent at
    /// its `anchor`: the parent is the box it is placed in, through a class whose rule yields to
    /// any position the parent has already (a canvas card, a sticky heading). A centred axis is
    /// placed at the middle and pulled back by half the node's size, which the offset adds to.
    applyPlacement(element, node) {
        if (!element || !element.style || !node?.parameters) return
        const p = node.parameters
        // `on_top` is the old spelling of `on-top`, read for a while.
        const onTop = p['on-top'] !== undefined ? 'on-top' : 'on_top'
        const lifted = p[onTop] !== undefined && this.getParameterValue(node, onTop) === true
        const hasOffset = p['offset-x'] !== undefined || p['offset-y'] !== undefined
        if (!lifted && !hasOffset && !element.classList.contains('overseer-on-top') && !element.style.translate) return
        const size = (name) => {
            if (p[name] === undefined) return null
            const v = this.getParameterValue(node, name)
            if (v === null || v === undefined || v === '') return null
            const css = this.convertCssSizeValue(v)
            return typeof css === 'string' && css.trim() ? css.trim() : null
        }
        const shift = { x: [size('offset-x')], y: [size('offset-y')] }
        element.classList.toggle('overseer-on-top', lifted)
        for (const side of ['top', 'right', 'bottom', 'left']) element.style[side] = ''
        if (lifted) {
            const at = anchorSides(this.getParameterValue(node, 'anchor'))
            if (at.x === 'center') { element.style.left = '50%'; shift.x.push('-50%') } else element.style[at.x] = '0'
            if (at.y === 'center') { element.style.top = '50%'; shift.y.push('-50%') } else element.style[at.y] = '0'
            const parent = element.parentElement
            if (parent && parent.classList) parent.classList.add('overseer-holds-on-top')
            // The margins a node is given by default space it from its neighbours in the flow;
            // lifted out of it, they would only push it off its anchor. Margins it states stay.
            const statesMargin = ['margin', 'margin-top', 'margin-bottom', 'margin-left', 'margin-right']
                .some((name) => p[name] !== undefined)
            if (!statesMargin && element.dataset.marginBeforeLift === undefined) {
                element.dataset.marginBeforeLift = element.style.margin
                element.style.margin = '0'
            }
        } else if (element.dataset.marginBeforeLift !== undefined) {
            element.style.margin = element.dataset.marginBeforeLift
            delete element.dataset.marginBeforeLift
        }
        const along = (parts) => {
            const said = parts.filter(Boolean)
            if (said.length === 0) return '0'
            return said.length === 1 ? said[0] : `calc(${said.join(' + ')})`
        }
        const x = along(shift.x)
        const y = along(shift.y)
        element.style.translate = x === '0' && y === '0' ? '' : `${x} ${y}`
    }

    /// An open floating div is drawn where it is in the document, and lifted out of the flow by
    /// its class - see `placeFloats`.
    markFloating(element, node, path) {
        if (!this.isFloating(node) || this.isFolded(node, path)) return
        element.classList.add('overseer-floating')
        this.listenForFloats()
        this.placeFloatsSoon()
    }

    /// Placed once the frame is laid out, however many floating divs were drawn in it.
    placeFloatsSoon() {
        if (this._floatsPlacing) return
        this._floatsPlacing = true
        const place = () => { this._floatsPlacing = false; this.placeFloats() }
        if (typeof requestAnimationFrame === 'function') requestAnimationFrame(place)
        else setTimeout(place, 0)
    }

    /// What a floating div is anchored to: the element that opened it, else a button that opens
    /// it, else - opened by a formula, or its opener drawn away - the place it would have taken.
    floatAnchor(element) {
        const key = element.dataset && element.dataset.path
        if (!key) return null
        const by = this._floatOpeners && this._floatOpeners.get(key)
        if (by && by.element && by.element.isConnected) return by.element
        if (by && by.path) {
            const found = Array.from(this.scopedAll('[data-path]')).find((el) => el.dataset.path === by.path)
            if (found) return found.querySelector('button') || found
        }
        const button = Array.from(this.scopedAll('.overseer-fold-button')).find((b) =>
            JSON.stringify(b.__overseerFoldTarget) === key)
        if (button) return button
        return null
    }

    /// Put every open floating div by what it is anchored to: below it and from its left edge,
    /// from its right edge when that would run off the window, above it when there is no room
    /// below, and always inside the window.
    placeFloats() {
        if (typeof window === 'undefined') return
        const width = window.innerWidth || document.documentElement.clientWidth || 0
        const height = window.innerHeight || document.documentElement.clientHeight || 0
        const margin = 4
        for (const element of this.scopedAll('.overseer-floating')) {
            try {
                // A div that carries on its parent's colour paints nothing, and over the page it
                // would let what is beneath show through; the class gives it the surface instead.
                if (element.style.backgroundColor === 'transparent') element.style.backgroundColor = ''
                // Fixed is measured from the window unless an ancestor is transformed, which makes
                // that ancestor the origin instead: measured at 0,0, it says where the origin is.
                element.style.left = '0px'
                element.style.top = '0px'
                const origin = element.getBoundingClientRect()
                const anchor = this.floatAnchor(element)
                // With nothing that opened it, it stays where it would have been drawn.
                const at = anchor ? anchor.getBoundingClientRect() : this.floatSpot(element)
                if (!at) continue
                const w = origin.width
                const h = origin.height
                let left = at.left
                if (left + w > width - margin) left = at.right - w
                left = Math.max(margin, Math.min(left, width - margin - w))
                let top = at.bottom + 2
                if (top + h > height - margin && at.top - 2 - h >= margin) top = at.top - 2 - h
                top = Math.max(margin, Math.min(top, height - margin - h))
                element.style.left = `${left - origin.left}px`
                element.style.top = `${top - origin.top}px`
            } catch (_) { /* left where it was */ }
        }
    }

    /// Where a floating div with no opener would have been drawn: just under what comes before it,
    /// or at the top of what holds it.
    floatSpot(element) {
        const before = element.previousElementSibling
        if (before) {
            const r = before.getBoundingClientRect()
            return { left: r.left, right: r.left, top: r.bottom, bottom: r.bottom }
        }
        const holder = element.parentElement
        if (!holder) return null
        const r = holder.getBoundingClientRect()
        return { left: r.left, right: r.left, top: r.top, bottom: r.top }
    }

    /// Fold the open floating divs a press landed outside of - outside the div, and outside what
    /// opened it, whose own press folds it - and the one opened last on Escape. Listened for once
    /// a floating div is drawn, by each document for its own.
    listenForFloats() {
        if (this._floatsListening || typeof document === 'undefined') return
        this._floatsListening = true
        const close = (element) => {
            const path = JSON.parse(element.dataset.path)
            const doc = this.app && this.app.currentDocument
            const node = Array.isArray(doc) ? this.findNodeByPath(doc, path) : null
            if (node && this.isFloating(node) && !this.isFolded(node, path)) this.setFolded(node, path, true)
        }
        this.listenWhileOpen(document, 'pointerdown', (e) => {
            for (const element of Array.from(this.scopedAll('.overseer-floating'))) {
                if (!element.isConnected || element.contains(e.target)) continue
                const anchor = this.floatAnchor(element)
                if (anchor && anchor.contains(e.target)) continue
                try { close(element) } catch (_) { /* stays open */ }
            }
        }, true)
        this.listenWhileOpen(document, 'keydown', (e) => {
            if (e.key !== 'Escape' || !this._floatOpeners || this._floatOpeners.size === 0) return
            const open = Array.from(this.scopedAll('.overseer-floating'))
            const keys = [...this._floatOpeners.keys()]
            for (let i = keys.length - 1; i >= 0; i--) {
                const element = open.find((el) => el.dataset.path === keys[i])
                if (!element) continue
                try { close(element) } catch (_) { /* stays open */ }
                return
            }
        })
        if (typeof window !== 'undefined') {
            const again = () => {
                if (this.scopedAll('.overseer-floating').length > 0) this.placeFloatsSoon()
            }
            this.listenWhileOpen(window, 'scroll', again, true)
            this.listenWhileOpen(window, 'resize', again)
        }
    }

    /// The header of a foldable div with a label: pressed anywhere, it folds the div or unfolds it.
    drawFoldHeader(element, node, path) {
        if (!this.isFoldable(node)) return
        const label = this.foldHeaderLabel(node)
        if (!label) return
        const folded = this.isFolded(node, path)
        element.classList.add('foldable')
        element.classList.toggle('folded', folded)
        const header = document.createElement('div')
        header.className = 'overseer-fold-header'
        header.setAttribute('role', 'button')
        header.setAttribute('tabindex', '0')
        header.setAttribute('aria-expanded', folded ? 'false' : 'true')
        const chevron = document.createElement('span')
        chevron.className = 'fold-chevron'
        chevron.setAttribute('aria-hidden', 'true')
        chevron.textContent = folded ? '▸' : '▾'
        const text = document.createElement('span')
        text.className = 'fold-label'
        this.setTextWithIcons(text, label)
        header.appendChild(chevron)
        header.appendChild(text)
        const press = (e) => {
            // The header's alone: a pressable div around it does not see it.
            e.stopPropagation()
            e.preventDefault()
            this.setFolded(node, path, !this.isFolded(node, path))
        }
        header.addEventListener('click', press)
        header.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' || e.key === ' ') press(e)
        })
        element.appendChild(header)
    }

    /// Why the template an instance or a list names could not be had, said where it is drawn.
    ///
    /// The resolver leaves the reason in `_inherit_error` - a file missing or unparsable, a node
    /// the file lacks, an instance that holds itself - and draws the node as it was written.
    /// Without a word on the page, a broken reference just looks like a thinner instance.
    /// Inside a container, at its top: its children are drawn after this, and a list's entries
    /// may already be in it. A field has no room inside it, so the line goes just before it.
    ///
    /// The parser's `_parse_error` is drawn the same way: text it could not read and passed over,
    /// said on the node nearest to it, a line each.
    ///
    /// So is `_spelling_problem`: a spelling the engine still reads, and the one to write instead.
    /// And `_picker_problem`: a lambda where the page needs the one field of each entry it reads.
    /// And `_events_problem`: a calendar's `events=` that names no list it can draw.
    drawInheritError(element, node, container, key = '_inherit_error') {
        const why = this.getParameterValue(node, key)
        if (why === null || why === undefined || why === '') return
        const line = document.createElement('div')
        line.className = 'inherit-error'
        line.textContent = String(why)
        // An instance whose template is missing keeps the template's name as its kind, so it is
        // told for a container by what it holds.
        const kind = String(node.node_type || node.type || '').toLowerCase()
        // An event's block draws nothing, so a button holding only its `on click` has no room
        // inside it either.
        const holds = Array.isArray(node.children) && node.children.some(c => (c.node_type || c.type) !== 'on')
        if (holds || ['div', 'list', 'grid', 'array', 'calendar', 'tab', 'table'].includes(kind)) {
            const header = element.querySelector(':scope > .overseer-fold-header')
            element.insertBefore(line, header ? header.nextSibling : element.firstChild)
        } else if (element.parentNode === container) {
            container.insertBefore(line, element)
        }
    }

    /// The folds a press asked for - `fold`, `unfold`, `toggle_fold` - in the order it asked.
    ///
    /// Found by the child indices the answer names, in the document the answer has just been
    /// applied to, the way `openFieldForEditing` finds its field.
    applyFolds(folds) {
        if (!Array.isArray(folds) || folds.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return
        for (const fold of folds) {
            if (!fold || !Array.isArray(fold.path) || fold.path.length === 0) continue
            let level = doc
            let parent = null
            let node = null
            let path = []
            let above = null
            for (const index of fold.path) {
                above = node
                node = level && level[index]
                if (!node) break
                path = parent ? this.childPathFor(parent, node, path) : this.topPathFor(doc, node)
                parent = node
                level = Array.isArray(node.children) ? node.children : []
            }
            // Found by index, as a change is, and checked by its address the same way - see
            // `applyDocumentChanges`. Two places along from a project item's Talk is a count,
            // which no fold can turn, and the press did nothing at all.
            if (node && !nodeFitsAddress(node, above, fold.address)) {
                this.app?.readWholeAfterAMisfit?.(fold.address)
                continue
            }
            if (!node || !this.isFoldable(node)) continue
            const now = this.isFolded(node, path)
            const wanted = fold.how === 'fold' ? true : fold.how === 'unfold' ? false : !now
            if (wanted !== now) this.setFolded(node, path, wanted)
        }
    }
}
