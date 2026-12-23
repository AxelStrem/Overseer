import { CANVAS_MIN_SIZE, kindOf } from './shared.js'

// A list drawn as a canvas: placing, sizing, picking and dragging its cards, and the lines between them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class CanvasMethods {
    /**
     * A list drawn as a canvas: each entry a card on an open area, at the position two number
     * fields of it hold - `view="canvas", x="x", y="y"`, in pixels from the area's top left.
     *
     * Only the drawing changes, as on a board: the entries are drawn as they always are and then
     * placed, so a filter, a sort and a window work on a canvas as on any list. Dragging a card
     * writes both fields as one change - see `dropOnCanvas` - and moves nothing in the list.
     *
     * An entry stands where its fields say, the template's values included: a new one is at the
     * template's place, and several may be piled there until they are dragged apart. The area
     * grows to hold its farthest card, and scrolls both ways.
     *
     * Written to be run again at any time - see `arrangeCanvases`.
     */
    setUpCanvas(element, node) {
        if (!element || !node) return
        if (String(this.getParameterValue(node, 'view') || '') !== 'canvas') return
        const x = this.pickedField(node, 'x')
        const y = this.pickedField(node, 'y')
        if (!x || !y || this.entriesAreTabs(node)) return
        element.dataset.canvasX = x
        element.dataset.canvasY = y
        const said = (name) => String(this.getParameterValue(node, name) ?? '').trim()
        for (const [name, key] of [['lines', 'canvasLines'], ['w', 'canvasW'], ['h', 'canvasH'], ['under', 'canvasUnder']]) {
            if (said(name)) element.dataset[key] = said(name)
            else delete element.dataset[key]
        }
        // The cards lay the canvas out; the list's own direction would only fight them.
        element.classList.add('view-canvas')
        element.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        // A drop is a write of both fields, so it is offered wherever they could be written, and
        // so is a card's resize grip.
        const movable = this.getEffectiveMutableMode(node, element) !== 'false'
        if (movable) element.dataset.canvasDrag = '1'
        else delete element.dataset.canvasDrag
        this.arrangeCanvas(element, node)
        if (movable) this.listenForEntryDrags(element)
    }

    /// The area a canvas's own cards stand on - for a list drawn under another, its own layer,
    /// which lies exactly over the other's area.
    ownCanvasArea(list) {
        return list ? list.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area') : null
    }

    /// The cards standing on a canvas's area - its own entries, not those of a layer under it.
    canvasCardsOn(area) {
        return Array.from(area.children).filter((el) => el.hasAttribute('data-uid'))
    }

    /// The canvas a card on the page is one of.
    canvasListOf(el) {
        return el && el.parentElement ? el.parentElement.closest('.overseer-list') : null
    }

    /// What an entry drawn under another canvas is taken hold of by: its first node drawn - a
    /// title, a row of them. The rest of it is the bare surface of the canvas it lies under.
    canvasTitleBarOf(entry) {
        for (const child of entry.children) {
            if (child.hidden || child.classList.contains('canvas-resize')) continue
            return child
        }
        return null
    }

    /**
     * The lists a canvas says to draw under its cards, `under="/project/Areas"`: each one's own
     * element, drawn wherever the document has it, is laid on this canvas's area behind the
     * cards, so it is drawn there and nowhere else, and its entries are dragged and resized by
     * its own fields, as on any canvas. A list drawn again whole is put back here, and when the
     * canvas is drawn again whole, the layer it held is carried over to it.
     */
    placeUnderLayers() {
        if (!this._canvasUnderLayers) this._canvasUnderLayers = new Map()
        for (const host of this.scopedAll('.overseer-list.view-canvas[data-canvas-under]')) {
            const area = this.ownCanvasArea(host)
            if (!area) continue
            let layer = area.querySelector(':scope > .canvas-under')
            if (!layer) {
                layer = document.createElement('div')
                layer.className = 'canvas-under'
                area.insertBefore(layer, area.firstChild)
            }
            const wanted = []
            for (const said of String(host.dataset.canvasUnder || '').split(',')) {
                const segments = said.split('/').map((s) => s.trim()).filter(Boolean)
                if (segments.length === 0) continue
                const path = JSON.stringify(segments)
                if (path === host.dataset.path) continue
                const drawn = Array.from(this.scopedAll('.overseer-list.view-canvas'))
                    .filter((el) => el.dataset.path === path && el !== host && !el.contains(host))
                const kept = this._canvasUnderLayers.get(path)
                // One drawn afresh at its own place is the newest; else the one already here;
                // else the one the canvas held before it was drawn again.
                const el = drawn.find((d) => d.parentElement !== layer)
                    || drawn.find((d) => d.parentElement === layer)
                    || (kept && !kept.isConnected && !kept.contains(host) ? kept : null)
                if (!el) continue
                el.classList.add('canvas-beneath')
                el.dataset.canvasBeneath = host.dataset.path || ''
                if (el.parentElement !== layer) layer.appendChild(el)
                this._canvasUnderLayers.set(path, el)
                wanted.push(el)
            }
            for (const child of Array.from(layer.children)) if (!wanted.includes(child)) child.remove()
            this.sizeCanvas(area)
        }
    }

    /// Where an entry stands on its canvas, or null when its fields hold no numbers. An entry
    /// that holds the template's values stands at them like any other.
    canvasPlaceOf(entry, element) {
        const read = (name) => {
            const field = this.entryField(entry, name)
            return field ? Number(this.getNodeValue(field)) : NaN
        }
        const x = read(element.dataset.canvasX)
        const y = read(element.dataset.canvasY)
        if (!Number.isFinite(x) || !Number.isFinite(y)) return null
        const at = { x: Math.max(0, x), y: Math.max(0, y) }
        if (element.dataset.canvasW && element.dataset.canvasH) {
            const w = read(element.dataset.canvasW)
            const h = read(element.dataset.canvasH)
            if (Number.isFinite(w) && Number.isFinite(h)) {
                at.w = Math.max(CANVAS_MIN_SIZE, w)
                at.h = Math.max(CANVAS_MIN_SIZE, h)
            }
        }
        return at
    }

    /// Put each card of a canvas where its entry says; one whose fields are no numbers is left
    /// where it was drawn, below the area, rather than lost.
    arrangeCanvas(element, node) {
        if (!element.dataset.canvasX) return
        let frame = element.querySelector(':scope > .overseer-canvas')
        if (!frame) {
            frame = document.createElement('div')
            frame.className = 'overseer-canvas'
            const scroll = document.createElement('div')
            scroll.className = 'canvas-scroll'
            const area = document.createElement('div')
            area.className = 'canvas-area'
            scroll.appendChild(area)
            frame.append(scroll)
            element.insertBefore(frame, element.firstChild)
            // Where the viewer had scrolled to, kept across the list being drawn again whole.
            const key = element.dataset.path || ''
            const kept = this._canvasScroll && this._canvasScroll.get(key)
            if (kept) requestAnimationFrame(() => { scroll.scrollLeft = kept.left; scroll.scrollTop = kept.top })
            scroll.addEventListener('scroll', () => {
                if (!this._canvasScroll) this._canvasScroll = new Map()
                this._canvasScroll.set(key, { left: scroll.scrollLeft, top: scroll.scrollTop })
            }, { passive: true })
            // The card last pressed in - a fold opened, a button, an edit begun - is drawn above
            // the others, so what it grows to show is not covered by the cards placed after it.
            // Kept by the entry's address, as the scroll is, across the card or the whole document
            // being drawn again - an entry's uid is made anew when the document is read again.
            area.addEventListener('pointerdown', (event) => {
                let el = event.target instanceof Element ? event.target : null
                while (el && el.parentElement !== area) el = el.parentElement
                if (!el || !el.hasAttribute('data-uid')) return
                if (!this._canvasFront) this._canvasFront = new Map()
                this._canvasFront.set(key, el.dataset.path || '')
                for (const other of area.querySelectorAll(':scope > .canvas-front')) other.classList.remove('canvas-front')
                el.classList.add('canvas-front')
            }, { capture: true })
            // Cards are picked to be moved together - see `pickCanvasCard` and `armCanvasBand`.
            area.addEventListener('click', (event) => this.pickCanvasCard(event, element, area), { capture: true })
            scroll.addEventListener('pointerdown', (event) => this.armCanvasBand(event, element, area))
        }
        const area = frame.querySelector(':scope > .canvas-scroll > .canvas-area')

        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid], :scope > .overseer-canvas > .canvas-scroll > .canvas-area > [data-uid]')) {
            drawn.set(el.getAttribute('data-uid'), el)
        }
        const front = this._canvasFront && this._canvasFront.get(element.dataset.path || '')
        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? drawn.get(entry.__uid) : null
            if (!el) continue
            const at = this.canvasPlaceOf(entry, element)
            el.classList.toggle('canvas-front', !!at && !!front && el.dataset.path === front)
            if (!at) continue
            el.style.left = `${at.x}px`
            el.style.top = `${at.y}px`
            this.sizeCanvasCard(element, el, at)
            area.appendChild(el)
        }
        this.markPickedCards(element)
        this.sizeCanvas(area)
        this.drawCanvasLines(element, node)
        // A layer drawn under another canvas grows that one's area as its own cards do.
        const hostArea = this.hostAreaOf(element)
        if (hostArea) this.sizeCanvas(hostArea)
        // Drawn before it is on the page, a card has no size yet to grow the area by, nor an
        // edge for a line to meet.
        if (!element.isConnected) requestAnimationFrame(() => {
            this.sizeCanvas(area)
            this.drawCanvasLines(element, node)
        })
    }

    /// The area of the canvas a list is drawn under, or null when it is drawn at its own place.
    hostAreaOf(element) {
        const layer = element && element.parentElement
        return layer && layer.classList.contains('canvas-under') ? layer.parentElement : null
    }

    /// A card of a canvas that says `w=` and `h=` is drawn at the size its entry holds, whatever
    /// its template's width says, and has a grip at its bottom right corner to resize it by.
    sizeCanvasCard(list, el, at) {
        if (at.w === undefined) {
            el.querySelector(':scope > .canvas-resize')?.remove()
            el.classList.remove('canvas-sized')
            return
        }
        el.classList.add('canvas-sized')
        el.style.width = `${at.w}px`
        el.style.height = `${at.h}px`
        el.style.minWidth = '0'
        el.style.maxWidth = 'none'
        el.style.minHeight = '0'
        el.style.maxHeight = 'none'
        let grip = el.querySelector(':scope > .canvas-resize')
        if (list.dataset.canvasDrag !== '1') { grip?.remove(); return }
        if (!grip) {
            grip = document.createElement('div')
            grip.className = 'canvas-resize'
            grip.title = 'Drag to resize'
            grip.addEventListener('pointerdown', (event) => this.armCanvasResize(event, el))
            el.appendChild(grip)
        }
    }

    /**
     * A card's resize grip pressed: dragged, the card follows the pointer, no smaller than
     * `CANVAS_MIN_SIZE` either way; let go, both its fields are written as one change, as a drop
     * writes its place.
     */
    armCanvasResize(event, el) {
        if (event.pointerType === 'mouse' && event.button !== 0) return
        if (this._entryDrag) return
        const list = this.canvasListOf(el)
        if (!list || list.dataset.canvasDrag !== '1') return
        event.preventDefault()
        event.stopPropagation()
        const start = { x: event.clientX, y: event.clientY }
        const from = {
            w: parseFloat(el.style.width) || el.offsetWidth || CANVAS_MIN_SIZE,
            h: parseFloat(el.style.height) || el.offsetHeight || CANVAS_MIN_SIZE,
        }
        let size = null
        const measure = (e) => ({
            w: Math.max(CANVAS_MIN_SIZE, Math.round(from.w + e.clientX - start.x)),
            h: Math.max(CANVAS_MIN_SIZE, Math.round(from.h + e.clientY - start.y)),
        })
        const onMove = (e) => {
            if (e.pointerId !== event.pointerId) return
            e.preventDefault()
            size = measure(e)
            el.style.width = `${size.w}px`
            el.style.height = `${size.h}px`
            document.body.classList.add('canvas-banding')
        }
        const off = () => {
            this._canvasDrag = false
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            document.body.classList.remove('canvas-banding')
            // The click the resize ends in is not a press of the card under it.
            this._dragJustEnded = true
            setTimeout(() => { this._dragJustEnded = false }, 0)
        }
        const onUp = (e) => {
            if (e.pointerId !== event.pointerId) return
            off()
            if (!size || (size.w === from.w && size.h === from.h)) return
            const written = this.canvasWriting(list, el, [[list.dataset.canvasW, size.w], [list.dataset.canvasH, size.h]])
            if (!written) {
                el.style.width = `${from.w}px`
                el.style.height = `${from.h}px`
                return
            }
            const area = this.hostAreaOf(list) || this.ownCanvasArea(list)
            if (area) this.sizeCanvas(area)
            this.writeByInstruction(el, 'set_overseer_entry_fields', {
                entry_path: written.entry_path, entryPath: written.entry_path, settings: written.settings,
            }).catch((err) => console.warn('The resize failed:', err))
        }
        const onCancel = (e) => {
            if (e.pointerId !== event.pointerId) return
            el.style.width = `${from.w}px`
            el.style.height = `${from.h}px`
            off()
        }
        // Nothing is caught up with meanwhile - see `busyForCatchingUp`.
        this._canvasDrag = true
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
    }

    /**
     * The lines of a canvas: `lines=` names fields of its entries, each holding the key of
     * another entry of the same list, or several, and a line joins the two cards. A field that is
     * a formula joins whatever its rule names, so the canvas needs no rule of its own.
     *
     * The field, as its template writes it, says how its lines look: `line-color`, `line-style`
     * (`solid`, `dashed`, `dotted`) and `line-arrow=true` for a relation one way, drawn with a
     * head at the card named. One that is not one way is mutual: a pair is drawn once, whichever
     * side names it. A card with no place, filtered out or hidden draws none.
     *
     * Read from where the cards stand on the page, so a card just let go is joined where it
     * shows, and written to be run again at any time.
     */
    drawCanvasLines(element, node) {
        const area = element.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        if (!area) return
        const SVG = 'http://www.w3.org/2000/svg'
        let svg = area.querySelector(':scope > svg.canvas-lines')
        const names = String(element.dataset.canvasLines || '').split(',').map((s) => s.trim()).filter(Boolean)
        if (names.length === 0 || !node) {
            if (svg) svg.remove()
            return
        }
        if (!svg) {
            svg = document.createElementNS(SVG, 'svg')
            svg.setAttribute('class', 'canvas-lines')
            svg.setAttribute('aria-hidden', 'true')
            area.insertBefore(svg, area.firstChild)
        }
        while (svg.firstChild) svg.removeChild(svg.firstChild)

        const keyName = String(this.getParameterValue(node, 'key') ?? '').trim()
        const template = this.templateNamed(this.entryTemplateOf(node))
        const byUid = new Map()
        for (const el of this.canvasCardsOn(area)) byUid.set(el.getAttribute('data-uid'), el)
        const cards = []
        const byKey = new Map()
        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? byUid.get(entry.__uid) : null
            if (!el || el.hidden || el.classList.contains('filtered-out')) continue
            const left = parseFloat(el.style.left)
            const top = parseFloat(el.style.top)
            if (!Number.isFinite(left) || !Number.isFinite(top)) continue
            const w = el.offsetWidth || 220
            const h = el.offsetHeight || 80
            const keyField = keyName ? this.entryField(entry, keyName) : null
            const key = keyField ? String(this.getNodeValue(keyField) ?? '').trim() : ''
            const card = { entry, key, box: { cx: left + w / 2, cy: top + h / 2, hw: w / 2, hh: h / 2 } }
            cards.push(card)
            if (key && !byKey.has(key)) byKey.set(key, card)
        }

        // Each relation is drawn once: a mutual one for the pair, a one-way one for its direction,
        // with a second head when both cards name each other.
        const drawn = new Map()
        for (const name of names) {
            const style = (template && this.entryField(template, name)) || null
            const read = (param) => {
                const own = style ? this.getParameterValue(style, param) : null
                return own === null || own === undefined ? null : own
            }
            const arrow = String(read('line-arrow') ?? '').toLowerCase() === 'true'
            const colour = read('line-color')
            const look = {
                colour: colour !== null ? String(this.convertColorValue(colour) || colour) : '',
                dash: String(read('line-style') ?? 'solid').toLowerCase(),
                label: String(read('label') ?? name),
                arrow,
            }
            for (const from of cards) {
                const field = this.entryField(from.entry, name)
                if (!field) continue
                const named = String(this.getNodeValue(field) ?? '').split(',').map((s) => s.trim()).filter(Boolean)
                for (const key of named) {
                    const to = byKey.get(key)
                    if (!to || to === from) continue
                    const pair = [from.key, to.key].sort().join('\u0000')
                    const id = `${name}\u0000${pair}`
                    const had = drawn.get(id)
                    if (had) {
                        if (arrow && had.from !== from) had.both = true
                        continue
                    }
                    drawn.set(id, { from, to, look, both: false })
                }
            }
        }

        const defs = document.createElementNS(SVG, 'defs')
        svg.appendChild(defs)
        const heads = new Map()
        const headFor = (colour) => {
            if (heads.has(colour)) return heads.get(colour)
            if (!this._canvasHeadCount) this._canvasHeadCount = 0
            const id = `canvas-head-${++this._canvasHeadCount}`
            const marker = document.createElementNS(SVG, 'marker')
            marker.setAttribute('id', id)
            marker.setAttribute('viewBox', '0 0 10 10')
            marker.setAttribute('refX', '10')
            marker.setAttribute('refY', '5')
            marker.setAttribute('markerWidth', '7')
            marker.setAttribute('markerHeight', '7')
            marker.setAttribute('orient', 'auto-start-reverse')
            const tip = document.createElementNS(SVG, 'path')
            tip.setAttribute('d', 'M 0 0 L 10 5 L 0 10 z')
            if (colour) { tip.setAttribute('fill', colour); tip.setAttribute('fill-opacity', '0.55') }
            else tip.setAttribute('class', 'canvas-line-head')
            marker.appendChild(tip)
            defs.appendChild(marker)
            heads.set(colour, id)
            return id
        }
        // Where the line from one card's centre towards another's leaves its border.
        const edge = (box, dx, dy) => {
            const t = Math.min(dx ? box.hw / Math.abs(dx) : Infinity, dy ? box.hh / Math.abs(dy) : Infinity)
            return { x: box.cx + dx * t, y: box.cy + dy * t }
        }
        const dashes = { dashed: '8 5', dotted: '2 4' }
        // Two cards joined by several relations get a line for each, side by side.
        const sharing = new Map()
        for (const one of drawn.values()) {
            const pair = [one.from.key, one.to.key].sort().join('\u0000')
            if (!sharing.has(pair)) sharing.set(pair, [])
            sharing.get(pair).push(one)
        }
        for (const { from, to, look, both } of drawn.values()) {
            const dx = to.box.cx - from.box.cx
            const dy = to.box.cy - from.box.cy
            if (!dx && !dy) continue
            const a = edge(from.box, dx, dy)
            const b = edge(to.box, -dx, -dy)
            const pair = sharing.get([from.key, to.key].sort().join('\u0000'))
            if (pair.length > 1) {
                // Measured across the pair the same way whichever card the line starts from.
                const flip = from.key < to.key ? 1 : -1
                const length = Math.hypot(dx, dy)
                const shift = 7 * (pair.findIndex((one) => one.from === from && one.to === to && one.look === look) - (pair.length - 1) / 2)
                const nx = (-dy / length) * shift * flip
                const ny = (dx / length) * shift * flip
                a.x += nx; a.y += ny; b.x += nx; b.y += ny
            }
            const line = document.createElementNS(SVG, 'line')
            line.setAttribute('x1', String(Math.round(a.x)))
            line.setAttribute('y1', String(Math.round(a.y)))
            line.setAttribute('x2', String(Math.round(b.x)))
            line.setAttribute('y2', String(Math.round(b.y)))
            line.setAttribute('class', 'canvas-line')
            line.dataset.from = from.key
            line.dataset.to = to.key
            // Inline, as the stylesheet's own stroke would win over an attribute.
            if (look.colour) line.style.stroke = look.colour
            if (dashes[look.dash]) line.setAttribute('stroke-dasharray', dashes[look.dash])
            if (look.arrow) {
                const head = `url(#${headFor(look.colour)})`
                line.setAttribute('marker-end', head)
                if (both) line.setAttribute('marker-start', head)
            }
            const title = document.createElementNS(SVG, 'title')
            title.textContent = `${from.key} ${look.label} ${to.key}`
            line.appendChild(title)
            svg.appendChild(line)
        }
        svg.setAttribute('width', area.style.width ? String(parseFloat(area.style.width)) : '0')
        svg.setAttribute('height', area.style.height ? String(parseFloat(area.style.height)) : '0')

        // A card that folds open moves its edge; the lines follow it.
        if (typeof ResizeObserver !== 'undefined') {
            if (!area._linesObserver) {
                area._linesObserver = new ResizeObserver(() => {
                    if (area._linesPending) return
                    area._linesPending = true
                    requestAnimationFrame(() => {
                        area._linesPending = false
                        if (area.isConnected) this.drawCanvasLines(element, this.canvasNodeOf(element))
                    })
                })
            }
            for (const el of byUid.values()) area._linesObserver.observe(el)
        }
    }

    /// The list a canvas on the page draws, as the document now holds it.
    canvasNodeOf(element) {
        const doc = this.app && this.app.currentDocument
        if (!doc) return null
        try { return this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { return null }
    }

    /// Grow a canvas's area to hold its farthest card, and the farthest of the layers drawn
    /// under it, with room beyond it to drag one further.
    sizeCanvas(area) {
        let right = 0
        let bottom = 0
        const layers = Array.from(area.querySelectorAll(':scope > .canvas-under > .overseer-list'))
            .map((list) => this.ownCanvasArea(list)).filter(Boolean)
        for (const el of [area, ...layers].flatMap((a) => this.canvasCardsOn(a))) {
            const x = parseFloat(el.style.left)
            const y = parseFloat(el.style.top)
            if (!Number.isFinite(x) || !Number.isFinite(y)) continue
            right = Math.max(right, x + (el.offsetWidth || parseFloat(el.style.width) || 220))
            bottom = Math.max(bottom, y + (el.offsetHeight || parseFloat(el.style.height) || 80))
        }
        area.style.width = `${Math.ceil(right) + 160}px`
        area.style.height = `${Math.ceil(bottom) + 160}px`
    }

    /** Put every canvas's cards back where their entries now say. */
    arrangeCanvases() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        this.placeUnderLayers()
        for (const element of this.scopedAll('.overseer-list.view-canvas')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeCanvas(element, node)
        }
    }

    /// The cards picked on a canvas to be moved together, by their entries' addresses - kept by
    /// the list's address, as its scroll is, so a card drawn again is still picked.
    pickedCards(element) {
        return (this._canvasPicked && this._canvasPicked.get(element.dataset.path || '')) || new Set()
    }

    setPickedCards(element, paths) {
        if (!this._canvasPicked) this._canvasPicked = new Map()
        const key = element.dataset.path || ''
        if (paths.size) this._canvasPicked.set(key, paths)
        else this._canvasPicked.delete(key)
        this.markPickedCards(element)
        if (!this._canvasPickEscape && typeof window !== 'undefined') {
            this._canvasPickEscape = true
            this.listenWhileOpen(window, 'keydown', (event) => {
                if (event.key !== 'Escape' || this._entryDrag || !this._canvasPicked?.size) return
                this._canvasPicked.clear()
                for (const canvas of this.scopedAll('.overseer-list.view-canvas')) this.markPickedCards(canvas)
            })
        }
    }

    markPickedCards(element) {
        const area = element.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        if (!area) return
        const picked = this.pickedCards(element)
        for (const el of this.canvasCardsOn(area)) {
            el.classList.toggle('canvas-picked', picked.has(el.dataset.path || ''))
        }
    }

    /// The cards of a canvas that are picked and drawn, a filter having hidden none of them.
    pickedCardElements(element, area) {
        const picked = this.pickedCards(element)
        return this.canvasCardsOn(area).filter((el) => picked.has(el.dataset.path || '')
            && !el.hidden && !el.classList.contains('filtered-out'))
    }

    /// Ctrl or Cmd, or Shift, held as a card is clicked: the card is picked, or let go of, to be
    /// moved with the others, and the click does nothing else - not a press, not an edit.
    pickCanvasCard(event, element, area) {
        if (element.dataset.canvasDrag !== '1' || this._dragJustEnded) return
        if (!(event.ctrlKey || event.metaKey || event.shiftKey)) return
        let el = event.target instanceof Element ? event.target : null
        if (el && el.closest('textarea, input, select, [contenteditable="true"]')) return
        while (el && el.parentElement !== area) el = el.parentElement
        if (!el || !el.hasAttribute('data-uid') || !el.dataset.path) return
        event.preventDefault()
        event.stopPropagation()
        const picked = new Set(this.pickedCards(element))
        if (picked.has(el.dataset.path)) picked.delete(el.dataset.path)
        else picked.add(el.dataset.path)
        this.setPickedCards(element, picked)
    }

    /**
     * A mouse pressed on a canvas where no card stands: dragged, it draws a band that picks every
     * card it touches, added to those picked already when Ctrl, Cmd or Shift is held; let go
     * without moving, it lets go of them all. A finger there scrolls the canvas, as it always has.
     */
    armCanvasBand(event, element, area) {
        if (element.dataset.canvasDrag !== '1' || this._entryDrag) return
        if (event.pointerType !== 'mouse' || event.button !== 0) return
        const scroll = area.parentElement
        const target = event.target
        const bare = target === scroll || target === area
            || (target instanceof Element && target.closest('svg.canvas-lines') && !target.closest('.canvas-line'))
            || this.isBareUnder(target, area)
        if (!bare) return
        event.preventDefault()
        const adding = event.ctrlKey || event.metaKey || event.shiftKey
        const before = adding ? new Set(this.pickedCards(element)) : new Set()
        const start = { x: event.clientX, y: event.clientY }
        let band = null
        const box = (e) => ({
            left: Math.min(start.x, e.clientX), top: Math.min(start.y, e.clientY),
            right: Math.max(start.x, e.clientX), bottom: Math.max(start.y, e.clientY),
        })
        const touched = (b) => {
            const picked = new Set(before)
            for (const el of this.canvasCardsOn(area)) {
                if (el.hidden || el.classList.contains('filtered-out') || !el.dataset.path) continue
                const r = el.getBoundingClientRect()
                if (r.left <= b.right && r.right >= b.left && r.top <= b.bottom && r.bottom >= b.top) picked.add(el.dataset.path)
            }
            return picked
        }
        const onMove = (e) => {
            if (e.pointerId !== event.pointerId) return
            if (!band) {
                if (Math.hypot(e.clientX - start.x, e.clientY - start.y) <= 4) return
                band = document.createElement('div')
                band.className = 'canvas-band'
                area.appendChild(band)
                document.body.classList.add('canvas-banding')
            }
            const b = box(e)
            const r = area.getBoundingClientRect()
            band.style.left = `${b.left - r.left}px`
            band.style.top = `${b.top - r.top}px`
            band.style.width = `${b.right - b.left}px`
            band.style.height = `${b.bottom - b.top}px`
            this.setPickedCards(element, touched(b))
        }
        const off = () => {
            this._canvasDrag = false
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            band?.remove()
            document.body.classList.remove('canvas-banding')
        }
        const onUp = (e) => {
            if (e.pointerId !== event.pointerId) return
            if (band) this.setPickedCards(element, touched(box(e)))
            else if (!adding) this.setPickedCards(element, new Set())
            off()
        }
        const onCancel = (e) => {
            if (e.pointerId !== event.pointerId) return
            this.setPickedCards(element, before)
            off()
        }
        // Nothing is caught up with meanwhile - see `busyForCatchingUp`.
        this._canvasDrag = true
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
    }

    /// Whether a press on a canvas fell on the body of an entry drawn under it, which is bare
    /// surface: not its title, by which it is dragged, nor a value, a control or a resize grip.
    isBareUnder(target, area) {
        if (!(target instanceof Element)) return false
        const layer = target.closest('.canvas-under')
        if (!layer || layer.parentElement !== area) return false
        if (target.closest('textarea, select, input, button, a[href], [contenteditable="true"], .canvas-resize, .mark-grip, .overseer-pressable')) return false
        const list = target.closest('.overseer-list')
        if (!list || list.parentElement !== layer) return true
        let entry = target
        while (entry && !this.isEntryElementOf(entry, list)) entry = entry.parentElement
        if (!entry) return true
        const bar = this.canvasTitleBarOf(entry)
        if (bar && bar.contains(target)) return false
        const field = target.closest('.overseer-field')
        return !(field && entry.contains(field) && target !== field && !target.closest('label'))
    }

    /// A card lifted on its canvas: when it is one of several picked, the others go with it;
    /// when it is not picked, it goes alone and the others are let go of.
    liftPickedCards(drag) {
        const list = drag.list
        const area = list.querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
        const at = (el) => ({ el, left: parseFloat(el.style.left), top: parseFloat(el.style.top) })
        drag.from = area && drag.entry.parentElement === area ? at(drag.entry) : null
        drag.along = []
        if (!area || !drag.from || !Number.isFinite(drag.from.left) || !Number.isFinite(drag.from.top)) return
        const picked = this.pickedCards(list)
        if (!picked.has(drag.entry.dataset.path || '')) {
            if (picked.size) this.setPickedCards(list, new Set())
            this.liftCardsInside(drag, at)
            return
        }
        drag.along = this.pickedCardElements(list, area)
            .filter((el) => el !== drag.entry)
            .map(at)
            .filter((c) => Number.isFinite(c.left) && Number.isFinite(c.top))
        this.liftCardsInside(drag, at)
    }

    /// An entry drawn under a canvas, taken with Alt or Shift held: the cards of that canvas whose
    /// top left corner lies inside it - or inside any of the picked ones going with it - are
    /// carried along, all of them written in the one change the drop makes.
    liftCardsInside(drag, at) {
        if (!drag.carry || drag.list.dataset.canvasBeneath === undefined) return
        const hostArea = this.hostAreaOf(drag.list)
        if (!hostArea) return
        const boxes = [drag.from, ...drag.along].map((c) => ({
            left: c.left, top: c.top,
            right: c.left + (parseFloat(c.el.style.width) || c.el.offsetWidth || 0),
            bottom: c.top + (parseFloat(c.el.style.height) || c.el.offsetHeight || 0),
        }))
        for (const el of this.canvasCardsOn(hostArea)) {
            if (el.hidden || el.classList.contains('filtered-out')) continue
            const card = at(el)
            if (!Number.isFinite(card.left) || !Number.isFinite(card.top)) continue
            const inside = boxes.some((b) => card.left >= b.left && card.left <= b.right && card.top >= b.top && card.top <= b.bottom)
            if (inside) drag.along.push(card)
        }
    }

    /// How far the cards carried on a canvas have come, in the area's pixels: no card of them is
    /// taken past the area's top or left edge, so the group keeps its shape.
    canvasDragOffset(drag, area) {
        const r = area.getBoundingClientRect()
        let dx = Math.round(drag.x - drag.offsetX - r.left) - drag.from.left
        let dy = Math.round(drag.y - drag.offsetY - r.top) - drag.from.top
        for (const c of [drag.from, ...drag.along]) {
            dx = Math.max(dx, -c.left)
            dy = Math.max(dy, -c.top)
        }
        return { dx, dy }
    }

    /// The cards that went with a lifted one put back where they stood: the drag came to nothing.
    putBackPickedCards(drag) {
        for (const c of drag.along || []) {
            c.el.style.left = `${c.left}px`
            c.el.style.top = `${c.top}px`
        }
    }

    /// A card carried over its canvas: near an edge of what is shown, the area scrolls on.
    followCanvasDrag(drag) {
        drag.line.hidden = true
        if (drag.along?.length) {
            const area = this.ownCanvasArea(drag.list)
            if (area) {
                const { dx, dy } = this.canvasDragOffset(drag, area)
                for (const c of drag.along) {
                    c.el.style.left = `${c.left + dx}px`
                    c.el.style.top = `${c.top + dy}px`
                }
            }
        }
        const scroll = drag.target
        const r = scroll.getBoundingClientRect()
        const edge = 32
        const step = (near, far, at) => (at < near + edge ? -16 : at > far - edge ? 16 : 0)
        const dx = step(r.left, r.right, drag.x)
        const dy = step(r.top, r.bottom, drag.y)
        if (dx || dy) scroll.scrollBy(dx, dy)
    }

    /**
     * A card let go over its canvas: its entry takes the place it was let go at, both fields in
     * one change, with each field's `on change` run in it - see `app_api::set_in_entries_at`.
     * The picked cards carried with it move by as much, all of them in that one change.
     */
    dropOnCanvas(drag) {
        const list = drag.list
        const area = this.ownCanvasArea(list)
        if (!area) return
        const r = area.getBoundingClientRect()
        const moved = []
        if (drag.from && Number.isFinite(drag.from.left) && Number.isFinite(drag.from.top)) {
            const { dx, dy } = this.canvasDragOffset(drag, area)
            for (const c of [drag.from, ...drag.along]) moved.push({ el: c.el, x: c.left + dx, y: c.top + dy })
        } else {
            moved.push({
                el: drag.entry,
                x: Math.max(0, Math.round(drag.x - drag.offsetX - r.left)),
                y: Math.max(0, Math.round(drag.y - drag.offsetY - r.top)),
            })
        }
        // Each card is written by its own canvas's fields: those carried along by an entry drawn
        // under them are another list's.
        const entries = []
        for (const m of moved) {
            m.list = m.el === drag.entry ? list : this.canvasListOf(m.el)
            const written = this.canvasPlacing(m.list, m.el, m.x, m.y)
            if (!written) { this.putBackPickedCards(drag); return }
            entries.push(written)
        }
        // Shown where they were let go at once; the answer draws them where the file then says.
        for (const m of moved) {
            m.el.style.left = `${m.x}px`
            m.el.style.top = `${m.y}px`
            if (m.el === drag.entry && m.el.parentElement !== area) area.appendChild(m.el)
        }
        for (const canvas of new Set(moved.map((m) => m.list))) {
            if (canvas.dataset.canvasLines) this.drawCanvasLines(canvas, this.canvasNodeOf(canvas))
        }
        const args = entries.length === 1
            ? { entry_path: entries[0].entry_path, entryPath: entries[0].entry_path, settings: entries[0].settings }
            : { entries }
        this.writeByInstruction(drag.entry, 'set_overseer_entry_fields', args)
            .catch((err) => console.warn('The placing failed:', err))
    }

    /// What placing a card at `x`, `y` writes: its entry's address, and its two fields named from
    /// it, as a board's drop names its field. Null when the entry has not both fields.
    canvasPlacing(list, el, x, y) {
        return this.canvasWriting(list, el, [[list.dataset.canvasX, x], [list.dataset.canvasY, y]])
    }

    /// What writing number fields of a card's entry takes - its place, or its size: the entry's
    /// address, and each field named from it. Null when the entry lacks any of them.
    canvasWriting(list, el, pairs) {
        const entryNode = this.nodeDrawnBy(el)
        if (!entryNode || !el.dataset.path) return null
        const entryPath = JSON.parse(el.dataset.path)
        const settings = []
        for (const [name, value] of pairs) {
            const field = this.entryField(entryNode, name)
            if (!field) return null
            const fieldPath = this.fieldPathIn(entryNode, entryPath, field)
            const named = fieldPath && fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
                ? fieldPath.slice(entryPath.length)
                : [name]
            const type = kindOf(field)
            settings.push({ node_path: named, value: type === 'int' ? { Integer: value } : { Float: value } })
        }
        return { entry_path: entryPath, settings }
    }
}
