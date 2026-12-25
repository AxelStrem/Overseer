import { PROFILE, drawTimed, profiled } from '../profile.js'
import { isStubTab } from '../tab_stubs.js'
import { DEBUG_MODE, floatOf, gridPlaceIn, textWithoutIcons, kindOf } from './shared.js'

// Drawing the document and a node: `renderDocument`, `renderNode`, links and mounts.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class RenderMethods {
    // A timer that keeps an element up to date, stopped with the element - see `letGoOfDrawn` - and,
    // whatever became of that, when the whole document is drawn again.
    _registerInterval(id, element = null) {
        try { this._liveIntervals.add(id) } catch(_) {}
        if (element) element._liveInterval = id
        return id
    }

    /// Lets go of what was running for an element taken off the page, and for all it held: its
    /// timer, its chart, what watched its size. Left, each runs on for something nobody sees, one
    /// more for every time its place is drawn again.
    letGoOfDrawn(element) {
        if (!element || typeof element !== 'object') return
        if (element._liveInterval) {
            clearInterval(element._liveInterval)
            this._liveIntervals.delete(element._liveInterval)
            element._liveInterval = null
        }
        if (element._chartInstance && typeof element._chartInstance.destroy === 'function') {
            try { element._chartInstance.destroy() } catch (_) { /* gone already */ }
            element._chartInstance = null
        }
        for (const watching of ['_resizeObserver', '_linesObserver']) {
            if (!element[watching] || typeof element[watching].disconnect !== 'function') continue
            try { element[watching].disconnect() } catch (_) { /* gone already */ }
            element[watching] = null
        }
        for (const child of Array.from(element.children || [])) this.letGoOfDrawn(child)
    }
    _clearAllIntervals() {
        try {
            for (const id of this._liveIntervals) {
                clearInterval(id)
            }
            this._liveIntervals.clear()
        } catch(_) {}
    }

    // Non-visual node helpers
    isEventHandlerName(name) {
        if (!name) return false
        const n = String(name).toLowerCase()
        // The events the page fires, and no others: a name it never fires is an ordinary node.
        const eventNames = ['click', 'hold', 'change', 'dblclick']
        return eventNames.includes(n)
    }

    isActionName(name) {
        if (!name) return false
        const n = String(name).toLowerCase()
        // Action nodes are not visual. The engine's own names, as `execute_action` dispatches
        // on them in actions.rs - a test reads that list and holds this one to it.
        const actionNames = [
            'set','inc','dec','toggle','clear','clear_list','set_now','set_now_ts',
            'ensure_in_list','set_in_list','remove','remove_from_list','append','prepend','move','sort',
            'if','each','press','refuse','start_editing','fold','unfold','toggle_fold','narrow','call',
            'load_mount','unload_mount'
        ]
        return actionNames.includes(n)
    }

    /// An event block or an action statement: what happens, not something to see. Both are known
    /// by their type - `on click` is an `on` named `click`, `set (...)` a `set` - never by a name,
    /// which a field of any type may share.
    isBehaviourNode(node) {
        const type = kindOf(node)
        return type === 'on' || this.isActionName(type)
    }

    /// Say how many of a list's entries were left out of view.
    ///
    /// A windowed list draws three of forty-three, and without a word about it the other forty
    /// look deleted. The count comes from the resolver, which is the only thing that knows: the
    /// entries are in the document but nothing was worked out for them, so counting the rows on
    /// screen would not find them.
    ///
    /// And offer one window more of them, for this reader alone - see `showMoreOf`.
    ///
    /// A list kept in parts reads only its newest parts, and the server counts the entries the
    /// older ones hold from what it keeps of each part, without reading them: the note says how
    /// many entries are left in all, and asking for more reads them one window at a time. Without
    /// that count - a part that could not be read, or a tree, whose window counts branches - it
    /// says how many parts were left.
    drawEntriesLeftOut(element, node, path) {
        try {
            element.querySelector(':scope > .overseer-entries-left-out')?.remove()
            const number = (name) => {
                const raw = node?.parameters?.[name]
                const said = Number((raw && typeof raw === 'object') ? (raw.Integer ?? raw.Float) : raw)
                return Number.isFinite(said) && said > 0 ? said : 0
            }
            let count = number('_left_out_of_view')
            let parts = number('_parts_left_unread')
            const tree = this.treeOf(node)
            if (parts > 0 && !tree && node?.parameters?._parts_entries_unread !== undefined) {
                count += number('_parts_entries_unread')
                parts = 0
            }
            if (count <= 0 && parts <= 0) return
            const note = document.createElement('div')
            note.className = 'overseer-entries-left-out'
            const said = document.createElement('span')
            said.className = 'overseer-entries-left-out-count'
            // A tree's window counts its top-level branches, each with all that is under it.
            const what = tree ? ['branch', 'branches'] : ['entry', 'entries']
            const older = parts === 1 ? '1 older part' : `${parts} older parts`
            if (count <= 0) said.textContent = `${older} not shown`
            else {
                said.textContent = count === 1 ? `1 earlier ${what[0]} not shown` : `${count} earlier ${what[1]} not shown`
                if (parts > 0) said.textContent += `, and ${older}`
            }
            note.appendChild(said)
            const app = typeof window !== 'undefined' ? this.app : null
            if (Array.isArray(path) && app && typeof app.showMoreOf === 'function') {
                const window_ = Number(this.getParameterValue(node, 'window')) || count
                const more = parts > 0 ? window_ : Math.min(window_, count)
                const ask = document.createElement('button')
                ask.type = 'button'
                ask.className = 'overseer-show-more'
                ask.textContent = `show ${more} more`
                ask.addEventListener('click', (event) => {
                    event.preventDefault()
                    event.stopPropagation()
                    ask.disabled = true
                    Promise.resolve(app.showMoreOf(path))
                        .catch((err) => console.warn('Could not show more:', err))
                        .finally(() => { ask.disabled = false })
                })
                note.appendChild(ask)
            }
            element.appendChild(note)
        } catch (_) { /* a missing note is not worth failing a render over */ }
    }

    shouldRenderChild(parentNode, childNode) {
        const parentType = kindOf(parentNode)
        const childName = childNode?.name
        const childType = (childNode?.node_type || childNode?.type || '').toLowerCase()

    // Timer nodes are visual now; don't filter them out
        // An `on` block is what happens, never something to see, whatever event it names. It is
        // known by its type: a field may well be named `change` or `move`, and is drawn.
        if (this.isBehaviourNode(childNode)) return false

        // Hide plot nodes - they are configuration for chart nodes, not visual elements
        if (childType === 'plot') return false

        // A grid draws its cells. What its block wrote for a place outside it is kept in the file
        // and said as a problem on the grid, and has nowhere to be drawn.
        if (parentType === 'grid' || parentType === 'array') {
            const place = gridPlaceIn(parentType, childName)
            const array = parentType === 'array'
            const columns = Number(this.getParameterValue(parentNode, array ? 'length' : 'columns')) || 0
            const rows = array ? 1 : Number(this.getParameterValue(parentNode, 'rows')) || 0
            if (!place || place.column >= columns || place.row >= rows) return false
        }

        // A calendar draws the days in view. The others it holds - written outside the range, or
        // set by an action - are kept, and drawn when the range comes round to them.
        if (parentType === 'calendar') {
            const view = this.calendarViewOf(parentNode)
            const seen = this.getParameterValue(childNode, view ? `_in_view@${view.at}` : '_in_view')
            if (!(seen === true || String(seen).toLowerCase() === 'true')) return false
        }

        // A list entry the resolver left out of view. Not merely hidden: nothing was worked out
        // for it and no template was copied onto it, so there is nothing here to draw - such a
        // row comes out as unformatted text showing raw handles, which is exactly what it is.
        // How many were left out is said once, under the list - see `drawEntriesLeftOut`.
        //
        // Read through `getParameterValue` because a parameter arrives tagged by its type -
        // `{ Boolean: true }`, not `true`. Comparing against the raw value silently never matched.
        try {
            const left = this.getParameterValue(childNode, '_out_of_view')
            if (left === true || String(left).toLowerCase() === 'true') return false
        } catch (_) { /* a node without parameters is not out of view */ }
        
        // Respect hidden=true on child nodes - unless it is open for editing, see
        // `openFieldForEditing`.
        try {
            const hid = this.getParameterValue(childNode, 'hidden')
            if ((hid === true || String(hid).toLowerCase() === 'true') && !this.isOpenForEditing(childNode)) return false
        } catch(_) {}
        // For buttons specifically, do not render any children other than explicit visual content (none today)
        if (parentType === 'button') return false
        return true
    }

    /**
     * One of the page's own pages - the one shown while a document loads, or an error - drawn
     * into `container` as a document is into the page's content, its theme the whole page's as a
     * document's is. Nothing of it is anyone's to change, and the document's tabs, which it has
     * none of, are left as they are.
     */
    renderPage(nodes, container) {
        const content = this.contentDisplay
        const tabs = this.tabContainer
        const readOnly = this.readOnly
        this.contentDisplay = container
        this.tabContainer = null
        this.readOnly = true
        try {
            return this._renderDocumentProfiled(nodes)
        } finally {
            this.contentDisplay = content
            this.tabContainer = tabs
            this.readOnly = readOnly
        }
    }

    renderDocument(overseerDocument) {
        // Trees' lines are drawn once the whole document is - see `setUpTree`.
        const outer = this._treeLinesLater
        const later = this._treeLinesLater = new Set()
        let rendered
        try {
            rendered = profiled('  renderDocument', () => this._renderDocumentProfiled(overseerDocument))
        } finally {
            this._treeLinesLater = outer
        }
        // Straight away, rather than leaving it to a narrowing box's own timeout: a full
        // render would otherwise show every entry for a frame before hiding most of them again.
        try { this.applyFilters() } catch (_) { /* narrowing must never break a render */ }
        // The trees the filters did not draw again, as there were none to apply.
        try { this.lineTrees([...later].filter((el) => el.__treeLinesDue && el.isConnected)) } catch (_) { /* drawn without lines */ }
        try { this.reopenDraftIfDrawn() } catch (_) { /* the edit stays kept */ }
        try { this.placeUnderLayers() } catch (_) { /* never break a render over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a render over a grip */ }
        return rendered
    }
    _renderDocumentProfiled(overseerDocument) {
        if (DEBUG_MODE) {
            try {
                console.log('Rendering document:', overseerDocument)
                console.log('Document type:', typeof overseerDocument)
                console.log('Document is array:', Array.isArray(overseerDocument))
                console.log('Document length:', overseerDocument?.length)
            } catch(_) {}
        }

        // Clear previous content
    // Also clear any active intervals from previous render to prevent leaks
    this._clearAllIntervals()
        // Clean up DOM-attached resources (charts, observers) from previous render
        try { this.letGoOfDrawn(this.contentDisplay) } catch (_) { /* never break a render over it */ }
        // Defensive guards: in headless test environments elements can be null
        this.watchForHoverText(this.contentDisplay)
        this.watchForHoverText(this.tabContainer)
        this.watchForChipPresses(this.contentDisplay)
        if (this.contentDisplay) {
            try { this.contentDisplay.innerHTML = '' } catch(_) {}
        }
        if (this.tabContainer) {
            try { this.tabContainer.innerHTML = '' } catch(_) {}
            // And what it was showing, which outlives its buttons: left, the first tab of the
            // next drawing took itself for one not chosen and hid, and the page drew blank.
            delete this.tabContainer.dataset.showing
        }

        // Optional lightweight debug info (avoid dumping full document JSON)
        if (DEBUG_MODE) {
            const debugInfo = document.createElement('div')
            debugInfo.style.cssText = 'background: #f0f0f0; padding: 6px 10px; margin: 8px; border: 1px solid #ccc; font-family: monospace; color: #000;'
            const rootCount = Array.isArray(overseerDocument) ? overseerDocument.length : 1
            debugInfo.textContent = `DEBUG: roots=${rootCount} type=${typeof overseerDocument}`
            if (this.contentDisplay) this.contentDisplay.appendChild(debugInfo)
        }

        if (!overseerDocument) {
            console.error('Document is null or undefined')
            if (this.contentDisplay) this.contentDisplay.innerHTML += '<p>No document provided</p>'
            return
        }

        try { profiled('  applyDocumentContexts', () => this.applyDocumentContexts(overseerDocument)) } catch (_) { /* drawn in the page's own look */ }

        if (Array.isArray(overseerDocument)) {
            if (DEBUG_MODE) console.log('Processing array document with', overseerDocument.length, 'nodes')

            if (overseerDocument.length === 0) {
                if (this.contentDisplay) this.contentDisplay.innerHTML += '<p>Document is empty (no nodes parsed)</p>'
                return
            }

            // Document is an array of root nodes
            for (let i = 0; i < overseerDocument.length; i++) {
                if (DEBUG_MODE) console.log(`Rendering node ${i}:`, overseerDocument[i])
                this.renderNode(overseerDocument[i], this.contentDisplay, {}, this.topPathFor(overseerDocument, overseerDocument[i]))
            }
        } else if (overseerDocument && typeof overseerDocument === 'object') {
            if (DEBUG_MODE) console.log('Processing single root node:', overseerDocument)
            // Single root node
            this.renderNode(overseerDocument, this.contentDisplay, {}, [overseerDocument.name || overseerDocument.node_type || overseerDocument.type || 'root'])
        } else {
            if (DEBUG_MODE) console.warn('Unexpected document format:', overseerDocument)
            this.contentDisplay.innerHTML += '<p>Unexpected document format</p>'
        }

        try { this.dropUnnamedFonts() } catch (_) { /* the fonts stay until the next */ }

    if (DEBUG_MODE) console.log('Content display after rendering:', this.contentDisplay.innerHTML)
    }

    renderNode(node, container, inheritedStyles = {}, path = []) {
        if (PROFILE) {
            drawTimed(this.drawKindOf(node), () => this.drawNode(node, container, inheritedStyles, path))
            return
        }
        this.drawNode(node, container, inheritedStyles, path)
    }

    // A node's kind as the drawing profile counts it: its type, and an entry's as `entry`.
    drawKindOf(node) {
        if (!node || typeof node !== 'object') return 'none'
        const type = node.node_type || node.type
        if (type === 'context' && node.name) return `context ${node.name}`
        return String(type || (node.name === '-' ? 'entry' : 'div'))
    }

    // Draws the node, and says whether anything was drawn.
    drawNode(node, container, inheritedStyles, path) {
    if (DEBUG_MODE) console.log('renderNode called with:', node, 'container:', container)

        node = this.nodeToDraw(node, path)
        if (!node) return false
        this.ensureUid(node)

        const element = this.createNodeElement(node)
    if (DEBUG_MODE) console.log('Created element:', element)
        if (!element) {
            if (DEBUG_MODE) console.warn('Failed to create element for node:', node)
            return false
        }

        // Guard against null/undefined container (can occur during selective patch attempts when DOM node not found)
        if (!this.attachNodeElement(element, node, container, path)) return false

        // One guard for all that follows, as a node drawn half-way is better than none.
        try {
            const nextInherited = this.paintBackground(element, node, inheritedStyles)
            if (this.drawLinkProxy(element, node, path, nextInherited)) return true
            this.drawChildren(element, node, path, nextInherited)
        } catch (e) { if (DEBUG_MODE) console.warn('Style inheritance error:', e) }
        return true
    }

    // The node as it is to be drawn, or null when it is not drawn at all - in this order.
    nodeToDraw(node, path) {
        if (!node || typeof node !== 'object') {
            if (DEBUG_MODE) console.warn('Invalid node:', node)
            return null
        }

        // A leading underscore marks something the machinery put there - the resolver, the
        // serializer, or this renderer's own bookkeeping. None of it is content, and a field
        // named that way has no label to explain itself, so it shows up as a bare string of
        // characters in the middle of a document nobody wrote it into.
        if (typeof node.name === 'string' && node.name.startsWith('_')) return null

        // A context is what the nodes inside its container see - a theme, a mode - and not one of
        // them: it is read, never drawn.
        if ((node.node_type || node.type) === 'context') return null

        // A day only a year draws, as a square of its style: the server worked out nothing under
        // it, so nothing under it is drawn - see `_drawn_by_style`. Its hover gives its date, and
        // a field's value. Only its contexts are kept, which paint it and are never drawn: a
        // backdrop a heatmap's own `entry=` declares - see `dayAsViewed`.
        if (Array.isArray(node.children) && node.children.length && node.parameters && '_drawn_by_style' in node.parameters) {
            const square = this.getParameterValue(node, '_drawn_by_style')
            if (square === true || String(square).toLowerCase() === 'true') {
                node = { ...node, children: node.children.filter(c => (c?.node_type || c?.type) === 'context') }
            }
        }

        // The children of an entry of a tree are drawn as rows of the tree - see `treeOf`.
        try { if (this.isTreeBranch(node, path)) return null } catch (_) { /* drawn as a list */ }

        // Record a stable render path on the node for downstream components (charts, events)
        try { node.__overseer_path = Array.isArray(path) ? path.slice() : [] } catch (_) {}

        // Global hidden parameter: skip rendering entire subtree if hidden=true - unless it is
        // open for editing, see `openFieldForEditing`.
        try {
            const hiddenParam = this.getParameterValue(node, 'hidden')
            if ((hiddenParam === true || String(hiddenParam).toLowerCase() === 'true') && !this.isOpenForEditing(node)) {
                return null
            }
        } catch (_) { /* no-op */ }

        // A div folded away with no header to bring it back by is not drawn at all - see `isFolded`.
        try {
            if (this.isFoldable(node) && !this.foldHeaderLabel(node) && this.isFolded(node, path)) return null
        } catch (_) { /* drawn open */ }

        return node
    }

    // Ensure node has a stable uid (for list items and any node we need to target precisely)
    ensureUid(node) {
        try {
            if (!this._uidToNode) this._uidToNode = new Map()
            if (node.__uid) {
                if (!this._uidToNode.has(node.__uid)) this._uidToNode.set(node.__uid, node)
                return
            }
            let existingUid = null
            try { const u = node.parameters?._uid; if (u && typeof u === 'object' && u.String !== undefined) existingUid = String(u.String) } catch(_) {}
            if (existingUid) {
                node.__uid = existingUid
            } else {
                const gen = `uid_${Date.now().toString(36)}_${Math.random().toString(36).slice(2)}`
                if (!node.parameters) node.parameters = {}
                node.parameters._uid = { String: gen }
                node.__uid = gen
            }
            this._uidToNode.set(node.__uid, node)
        } catch(_) { /* best-effort */ }
    }

    // The element into its container, with what belongs to it before its background and
    // children: its path, motion, presses, contexts, fold header and the problems it carries.
    // False when there is no container to put it in.
    attachNodeElement(element, node, container, path) {
        // Attach path metadata for event handling (DOM-only; do not mutate node)
        try {
            if (element.dataset) {
                element.dataset.path = JSON.stringify(Array.isArray(path) ? path : [])
                if (node.__uid) element.dataset.uid = node.__uid
            }
        } catch (_) { /* no-op */ }
        try { this.applyMotion(element, node, path) } catch (_) { /* never break a render over a motion */ }
        try { this.applyEase(element, node, path) } catch (_) { /* never break a render over an easing */ }

        if (!container) { if (DEBUG_MODE) console.warn('renderNode: null container for path', path, 'node', node); return false }
        // A tab goes in its parent's tab system rather than straight into the parent.
        if (this.isTab(node)) this.placeTab(element, node, container, path)
        else container.appendChild(element)

        // A div that says `on click` is pressed wherever it is touched - see `makePressable`.
        try { this.makePressable(element, node) } catch (_) { /* it still shows, unpressable */ }

        // What this container changes of the theme, for everything drawn inside it.
        try { this.applyContexts(element, node.children) } catch (_) { /* drawn in the theme above */ }

        // Before the children, so it is the first thing in the div - see `drawFoldHeader`.
        try { this.drawFoldHeader(element, node, path) } catch (_) { /* it still shows, unfoldable */ }
        try { this.markFloating(element, node, path) } catch (_) { /* drawn in the flow */ }
        try { this.applyPlacement(element, node) } catch (_) { /* drawn where its turn puts it */ }

        // After the fold header, so the header stays first - see `drawInheritError`.
        try { this.drawInheritError(element, node, container) } catch (_) { /* drawn as written */ }
        try { this.drawInheritError(element, node, container, '_parse_error') } catch (_) { /* drawn as read */ }
        try { this.drawInheritError(element, node, container, '_spelling_problem') } catch (_) { /* drawn as written */ }
        try { this.drawInheritError(element, node, container, '_picker_problem') } catch (_) { /* drawn as written */ }
        try { this.drawInheritError(element, node, container, '_events_problem') } catch (_) { /* drawn without its bars */ }
        return true
    }

    // The node's background, and the styles its children inherit.
    //
    // Precedence:
    // 1) Own computed background-color when present
    // 2) If no computed and raw is a literal color, use it
    // 3) Otherwise inherit from parent (except for control elements)
    paintBackground(element, node, inheritedStyles) {
        const nodeTypeLower = kindOf(node)
        const hasComputedBg = !!(node?.parameters && node.parameters['_computed_background-color'] !== undefined)
        const hasRawFormulaBg = this.parameterHasFormula(node, 'background-color')
        const ownBgAny = this.getParameterValue(node, 'background-color')

        // Compute own effective background only if we can trust it (computed or literal)
        const ownEffectiveBg = hasComputedBg
            ? this.convertColorValue(ownBgAny)
            : (!hasRawFormulaBg && ownBgAny !== null && ownBgAny !== undefined
                ? this.convertColorValue(ownBgAny)
                : null)

        // Controls/fields should not force inherit to keep native look unless explicitly set
        const skipBgInherit = ['button','checkbox','string','textbox','text','int','float','bool','date','timestamp'].includes(nodeTypeLower)
        const effectiveBg = (ownEffectiveBg !== null && ownEffectiveBg !== undefined)
            ? ownEffectiveBg
            : (!skipBgInherit ? (inheritedStyles.backgroundColor ?? null) : null)

        if (DEBUG_MODE) {
            const dbgName = node.name || node.node_type || node.type || 'unknown'
            console.log(`[BG] node=${dbgName} parentBg=${inheritedStyles?.backgroundColor ?? 'null'} computed=${hasComputedBg} rawFormula=${hasRawFormulaBg} ownEffective=${ownEffectiveBg ?? 'null'} effectiveBg=${effectiveBg ?? 'null'}`)
        }

        // Painted only where the colour changes. A node that carries on the colour it was
        // handed shows its parent through instead of painting it again: a translucent
        // tint painted at every level compounds into a darker shade per level, where an
        // opaque one only looked the same. `transparent` rather than nothing, so that a
        // surface the stylesheet gives the element does not cover the parent either.
        // `effectiveBg` still goes to the children and to the button shading below.
        const handedBg = inheritedStyles.backgroundColor ?? null
        const carriesItOn = effectiveBg === null || effectiveBg === undefined
            || (handedBg !== null && String(effectiveBg).trim() === String(handedBg).trim())
        if (carriesItOn) {
            // A container whose theme has a background of its own paints it - see
            // `applyContexts` - unless it is given a colour outright.
            const themed = element.classList.contains('ov-themed-background')
            if (!skipBgInherit) element.style.backgroundColor = themed ? 'var(--ov-background)' : 'transparent'
            // A field keeps its native look, but `applyNodeStyles` has already painted
            // it with the colour it carries, which is its parent's.
            else if (handedBg !== null && ownEffectiveBg !== null && ownEffectiveBg !== undefined) {
                element.style.backgroundColor = ''
            }
        } else {
            try { element.style.backgroundColor = effectiveBg } catch (_) {}
        }

        if (nodeTypeLower === 'button') this.shadeButton(element, node, handedBg)

        // Kept on the element too, for a redraw of something inside it - see `colourHandedAt`.
        element.ovHandsOn = effectiveBg ?? null
        return {
            backgroundColor: effectiveBg,
            // Keep legacy key for potential future use; not used for decisions now
            rawBgFormula: null
        }
    }

    // A button painted the colour it sits on disappears into it. Brightened from that colour
    // instead, with hover brighter again and press darker, so it reads as a raised thing that
    // answers being pressed.
    //
    // Only when the button says no colour of its own. A document that says what colour a button
    // is gets that colour, which is the point of saying it - and all three can be said:
    // `background-color`, `hover-color`, `press-color`.
    shadeButton(element, node, handedBg) {
        try {
            const stated = (name) => {
                const raw = this.getParameterValue(node, name)
                if (raw === null || raw === undefined) return null
                const asColour = this.convertColorValue(raw)
                return typeof asColour === 'string' ? asColour : null
            }
            const ownColour = stated('background-color')
            if (ownColour) element.dataset.ownColour = '1'
            const sitsOn = ownColour ? null : handedBg
            const base = ownColour || this.shiftedBy(sitsOn, 0.2)
            const hover = stated('hover-color') || this.shiftedBy(base, 0.12)
            const press = stated('press-color') || this.shiftedBy(base, -0.12)
            const saidTheText = !!(node && node.parameters
                && node.parameters['font-color'] !== undefined)
            if (base) {
                // Through the stylesheet only: an inline background outranks its
                // `:hover` and `:active`, and the button would never change colour.
                element.style.backgroundColor = ''
                element.style.setProperty('--overseer-button-bg', base)
                // Readable on whatever it turned out to be, and only when the
                // document has not said - the same rule the colour itself follows.
                if (!saidTheText) {
                    element.style.color = this.textOn(base, handedBg)
                } else {
                    element.dataset.ownText = '1'
                }
            }
            // Handed no colour but "show what is behind you" - a row tinted only
            // sometimes says `inherit` the rest of the time. Nothing to brighten, so it
            // stays see-through, and hover and press wash it with its own text colour.
            const seeThrough = !ownColour && !base
                && /^(inherit|transparent)$/i.test(String(sitsOn || '').trim())
            if (seeThrough) {
                element.style.backgroundColor = ''
                element.style.setProperty('--overseer-button-bg', 'transparent')
                if (!saidTheText) element.style.color = this.textOn(sitsOn)
            }
            const wash = (share) => `color-mix(in srgb, currentColor ${share}%, transparent)`
            const hoverAs = hover || (seeThrough ? wash(15) : null)
            const pressAs = press || (seeThrough ? wash(25) : null)
            if (hoverAs) element.style.setProperty('--overseer-button-hover', hoverAs)
            if (pressAs) element.style.setProperty('--overseer-button-press', pressAs)
        } catch (_) { /* a button left the stylesheet's colour is no disaster */ }
    }

    // The raw link, and the server's reading of its `$(...)` beside it when there is one.
    linkOf(node) {
        try {
            const p = node.parameters || {}
            if (p.link !== undefined) {
                const v = p.link
                return (typeof v === 'object' && v !== null && v.String !== undefined) ? v.String : v
            }
            // Fallback: legacy documents may only have computed
            return this.getParameterValue(node, 'link')
        } catch(_) { return this.getParameterValue(node, 'link') }
    }

    // A container declaring (link="/path") acts as a view into that target: it draws the
    // target's children in place of its own, and edits and events route to the target via
    // dataset.path of the rendered subtree. A target not yet in the document - a phantom - is
    // drawn from the server's preview of it. True when the link drew the node's insides, a
    // placeholder for a broken one included; false when there is no link, or links nest too
    // deep, and the node's own children are drawn.
    drawLinkProxy(element, node, path, nextInherited) {
        const linkVal = this.linkOf(node)
        if (linkVal === null || linkVal === undefined) return false
        try {
            const { targetNode, targetPath, phantomPreviewNode, phantomMeta, computedLink } = this.resolveLinkTarget(linkVal, path, this.workedOutLink(node))
            // What was followed, for `linkProxiesThatMoved` to compare with. Kept off the
            // parameters, which are the server's: a parameter set here differed from every
            // change the server described, and drew the div again for nothing.
            if (computedLink !== undefined) node.__overseer_link = String(computedLink)
            if (phantomPreviewNode && phantomMeta) {
                this._linkDepth = (this._linkDepth || 0) + 1
                if (this._linkDepth <= 6) {
                    this.drawPhantomLink(element, node, path, nextInherited, phantomPreviewNode, phantomMeta)
                    this._linkDepth -= 1
                    return true
                }
                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested phantom rendering')
                this._linkDepth -= 1
                return false
            }
            if (targetNode && targetPath && Array.isArray(targetPath)) {
                this._linkDepth = (this._linkDepth || 0) + 1
                if (this._linkDepth <= 6) {
                    this.drawLinkedTarget(element, node, nextInherited, targetNode, targetPath)
                    this._linkDepth -= 1
                    return true
                }
                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested link rendering')
                this._linkDepth -= 1
                return false
            }
            // Show minimal placeholder to indicate broken link
            this.drawLinkPlaceholder(element, '⚠ broken link: ' + String(linkVal))
            // Ensure phantom flag is cleared on broken link as well
            try { element.removeAttribute('data-link-phantom') } catch(_) {}
            // Also render any event controls present on this container
            try { this.renderEventControls(node, element) } catch(_) {}
            // Skip own children to avoid confusion
            return true
        } catch (e) {
            if (DEBUG_MODE) console.warn('Failed to render link target:', e)
            this.drawLinkPlaceholder(element, '⚠ link error')
            // Render any event controls even if link resolution failed
            try { this.renderEventControls(node, element) } catch(_) {}
            return true
        }
    }

    drawLinkPlaceholder(element, text) {
        const placeholder = document.createElement('div')
        placeholder.className = 'overseer-link-placeholder'
        placeholder.textContent = text
        placeholder.style.opacity = '0.7'
        placeholder.style.fontStyle = 'italic'
        element.appendChild(placeholder)
    }

    // A link to a target not yet in the document, drawn from the server's preview of it as the
    // node it would become once it is made.
    drawPhantomLink(element, node, path, nextInherited, preview, phantomMeta) {
        try { this.renderEventControls(node, element) } catch(_) {}
        try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
        try { element.setAttribute('data-link-phantom', JSON.stringify(phantomMeta)) } catch(_) {}
        try { element.removeAttribute('data-link-target-path') } catch(_) {}
        this.materializePhantomOnAccess(element, node, nextInherited, phantomMeta)
        this.mergeLinkRootParams(node, preview)

        // The background that drives the phantom's inheritance: the proxy's own, which the merge
        // above has filled from the preview root's literal one when the proxy says none; else
        // the preview root's computed or literal colour. A real target has no such step - its
        // root's colour reaches its children through the merged parameters alone.
        // Parameters come wrapped (`{ String: '#ff0000' }`), and `convertColorValue` does not
        // unwrap every form, so each colour is read through `getParameterValue` first.
        const asColour = (v) => (v === null || v === undefined) ? null : (this.convertColorValue(v) || v)
        let previewBg = null
        try {
            const p = preview.parameters || {}
            if (p['_computed_background-color'] !== undefined) {
                previewBg = asColour(this.getParameterValue(preview, '_computed_background-color'))
            } else if (!this.parameterHasFormula(preview, 'background-color') && p['background-color'] !== null && p['background-color'] !== undefined) {
                previewBg = asColour(this.getParameterValue(preview, 'background-color'))
            }
        } catch(_) { /* ignore */ }
        const proxyRaw = this.ownLinkBackground(node)
        let proxyBg = null
        try { if (proxyRaw !== null) proxyBg = asColour(this.getParameterValue(node, 'background-color')) } catch(_) { /* ignore */ }
        const selectedBg = (proxyBg !== null && proxyBg !== undefined)
            ? proxyBg
            : ((previewBg !== null && previewBg !== undefined) ? previewBg : null)
        let inheritedForChildren = nextInherited
        try {
            if (selectedBg !== null && selectedBg !== undefined) {
                element.style.backgroundColor = selectedBg
                inheritedForChildren = Object.assign({}, nextInherited, { backgroundColor: selectedBg })
            }
        } catch(_) { /* ignore */ }

        let children = this.cloneChildrenWithOverrides(preview, node)
        // So that inheritance from the proxy or the preview root works on the first paint. A
        // phantom's descendants lose their computed colour even under a formula, as the preview
        // computed it for the target's place, not the proxy's.
        const useBg = proxyRaw !== null ? proxyRaw : selectedBg
        if (useBg !== null && useBg !== undefined) children = this.scrubLinkedBackgrounds(children, { formulaShadowToo: true })

        // Leaf target fallback: a link that points straight at a field has no children to
        // render, so the target itself is drawn as the single child, for the field to be edited.
        try {
            if ((!children || children.length === 0) && (
                !Array.isArray(preview.children) || preview.children.length === 0
            )) {
                const leafClone = JSON.parse(JSON.stringify(preview))
                // Ensure it does not accidentally carry a link that would recurse.
                if (leafClone.parameters && leafClone.parameters.link) {
                    try { delete leafClone.parameters.link } catch(_) {}
                }
                children = [leafClone]
            }
        } catch(_) { /* best-effort leaf fallback */ }

        // A phantom's children have no real address yet: they are drawn under a stand-in one.
        const syntheticPath = path.concat(['<phantom>'])
        const previewParent = { children }
        for (const ch of children) {
            this.renderNode(ch, element, inheritedForChildren, this.childPathFor(previewParent, ch, syntheticPath))
        }
        if (selectedBg !== null && selectedBg !== undefined) this.inheritProxyBackground(element, selectedBg)
    }

    // A phantom that says `phantom-materialize="append-on-access"` (or prepend) is made real as
    // soon as it is drawn, and drawn again at its real place.
    materializePhantomOnAccess(element, node, nextInherited, phantomMeta) {
        try {
            const policyRaw = this.getParameterValue(node, 'phantom-materialize')
            const policy = (policyRaw ? String(policyRaw) : 'none').toLowerCase()
            if (!policy.endsWith('on-access')) return
            const isPrepend = policy.startsWith('prepend')
            this._materializePhantomAndComputePath(Object.assign({}, phantomMeta), { position: isPrepend ? 'prepend' : 'append' })
                .then((realPath) => {
                    if (!realPath) return
                    try { element.removeAttribute('data-link-phantom') } catch(_) {}
                    const pathArr = String(realPath).split('/')
                    const nodeReal = this.findNodeByPath(this.app.currentDocument, pathArr)
                    if (nodeReal) {
                        try { element.innerHTML = '' } catch(_) {}
                        this.renderNode(nodeReal, element, nextInherited, pathArr)
                    }
                })
                .catch(() => {/* ignore */})
        } catch(_) { /* ignore */ }
    }

    // Flattened link rendering: the proxy element acts as the target root visually, its
    // children drawn at the target's own addresses.
    drawLinkedTarget(element, node, nextInherited, targetNode, targetPath) {
        try { element.removeAttribute('data-link-phantom') } catch(_) {}
        try { this.renderEventControls(node, element) } catch(_) {}
        try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
        try { element.setAttribute('data-link-target-path', JSON.stringify(targetPath)) } catch(_) {}
        this.mergeLinkRootParams(node, targetNode)

        let children = this.cloneChildrenWithOverrides(targetNode, node)
        // Unlike a phantom's, a real target's descendants keep a colour worked out by a formula:
        // it was worked out where they are.
        let proxyBg = null
        try { proxyBg = this.getParameterValue(node, 'background-color') } catch(_) { proxyBg = null }
        if (proxyBg !== null && proxyBg !== undefined) children = this.scrubLinkedBackgrounds(children, { formulaShadowToo: false })

        for (const ch of children) {
            const segBase = (ch.name || ch.node_type || ch.type || 'child')
            this.renderNode(ch, element, nextInherited, targetPath.concat([segBase]))
        }
        if (proxyBg !== null && proxyBg !== undefined) {
            let colour = proxyBg
            try { colour = this.convertColorValue(proxyBg) || proxyBg } catch(_) { /* as said */ }
            this.inheritProxyBackground(element, colour)
        }
    }

    // The background the proxy says itself, as written, or null.
    ownLinkBackground(node) {
        try {
            const p = node.parameters || {}
            return (p['background-color'] !== undefined && p['background-color'] !== null) ? p['background-color'] : null
        } catch(_) { return null }
    }

    // The link root's parameters merged into the proxy, without overwriting what the proxy
    // says itself; the ones taken are listed in `_injected_link_params`. A proxy that says its
    // own background takes neither of the root's.
    mergeLinkRootParams(node, root) {
        try {
            const tgtParams = root.parameters || {}
            const proxyParams = node.parameters = node.parameters || {}
            if (!Array.isArray(proxyParams._injected_link_params)) proxyParams._injected_link_params = []
            const proxyHasBgOverride = proxyParams['background-color'] !== undefined && proxyParams['background-color'] !== null
            for (const k of Object.keys(tgtParams)) {
                if (proxyHasBgOverride && (k === '_computed_background-color' || k === 'background-color')) continue
                if (proxyParams[k] !== undefined) continue
                proxyParams[k] = tgtParams[k]
                try { if (!proxyParams._injected_link_params.includes(k)) proxyParams._injected_link_params.push(k) } catch(_) {}
            }
            // If proxy overrides background-color, remove any lingering computed bg so style block uses override
            if (proxyHasBgOverride && proxyParams['_computed_background-color'] !== undefined) {
                try { delete proxyParams['_computed_background-color'] } catch(_) {}
            }
        } catch(_) { /* ignore */ }
    }

    // A copy of the link root's children with the proxy's own children laid over them: a child
    // of the proxy names one of the root's, and its parameters replace that one's, all the way
    // down.
    cloneChildrenWithOverrides(root, node) {
        try {
            const baseChildren = Array.isArray(root.children) ? JSON.parse(JSON.stringify(root.children)) : []
            const overrideSpecs = (node.children || []).filter(ch => ch && !this.isBehaviourNode(ch))
            const applyOverride = (kids, oNode) => {
                if (!kids) return
                const exact = kids.find(c => c && c.name === oNode.name)
                if (!exact) return
                const sp = oNode.parameters || {}
                if (!exact.parameters) exact.parameters = {}
                for (const k of Object.keys(sp)) exact.parameters[k] = sp[k]
                const oKids = Array.isArray(oNode.children) ? oNode.children : []
                for (const ok of oKids) applyOverride(exact.children, ok)
            }
            for (const ov of overrideSpecs) applyOverride(baseChildren, ov)
            return baseChildren
        } catch(_) { return Array.isArray(root.children) ? root.children : [] }
    }

    // A copy of the children without the backgrounds they carry, so that they inherit the
    // proxy's: a literal colour goes unless a formula gives it, and the computed one goes with
    // it - under a formula too when `formulaShadowToo`.
    scrubLinkedBackgrounds(children, { formulaShadowToo }) {
        try {
            const scrub = (n) => {
                if (!n || !n.parameters) return
                const hasFormula = this.parameterHasFormula(n, 'background-color')
                if ((formulaShadowToo || !hasFormula) && n.parameters['_computed_background-color'] !== undefined) {
                    try { delete n.parameters['_computed_background-color'] } catch(_) {}
                }
                if (!hasFormula && n.parameters['background-color'] !== undefined) {
                    try { delete n.parameters['background-color'] } catch(_) {}
                }
                const kids = Array.isArray(n.children) ? n.children : []
                for (const k of kids) scrub(k)
            }
            const copy = JSON.parse(JSON.stringify(children))
            for (const c of copy) scrub(c)
            return copy
        } catch(_) { return children }
    }

    // Post-pass: every descendant drawn inside the proxy takes its background, through a CSS
    // variable, unless it is marked `data-bg-explicit`.
    inheritProxyBackground(element, colour) {
        try {
            try {
                element.style.setProperty('--overseer-link-proxy-bg', colour)
                element.setAttribute('data-proxy-bg','1')
            } catch(_) {}
            for (const d of element.querySelectorAll(':scope *')) {
                try {
                    if (!d.hasAttribute('data-bg-explicit')) {
                        const styleBg = d.style && d.style.backgroundColor
                        if (styleBg && styleBg !== 'inherit') d.style.removeProperty('background-color')
                        d.style.backgroundColor = 'var(--overseer-link-proxy-bg)'
                    }
                } catch(_) {}
            }
        } catch(_) { /* best-effort */ }
    }

    // The node's children: lists in display order, stub tabs, trees, calendar views and folds,
    // and what a list, grid, array or calendar sets up once they are drawn.
    drawChildren(element, node, path, nextInherited) {
        const nodeTypeLower = kindOf(node)
        // A view holds no days of its own, and draws those of the calendar it shows. A stub may
        // come with nothing under it at all, and draws what waits for it to be read.
        if (!((node.children && Array.isArray(node.children)) || isStubTab(node) || (nodeTypeLower === 'calendar' && this.calendarViewOf(node)))) {
            if (DEBUG_MODE) console.log('No children for node:', node)
            // An empty list still draws its heading, which is when a heading says most.
            if (nodeTypeLower === 'list') {
                this.setUpTable(element, node)
                this.setUpBoard(element, node)
                this.setUpCanvas(element, node)
                this.setUpTimeline(element, node)
                this.makeEntriesMovable(element, node)
            }
            return
        }
        this.drawEachChild(element, node, path, nextInherited, nodeTypeLower)
        if (nodeTypeLower === 'grid') this.setUpGrid(element, node)
        if (nodeTypeLower === 'array') this.setUpArray(element, node)
        if (nodeTypeLower === 'calendar') this.setUpCalendar(element, node)
        if (nodeTypeLower === 'list') {
            this.setUpTree(element, node)
            this.setUpTable(element, node)
            this.drawEntriesLeftOut(element, node, path)
            this.drawEarlierLine(element, node, path)
            this.setUpBoard(element, node)
            this.setUpCanvas(element, node)
            this.setUpTimeline(element, node)
            this.makeEntriesMovable(element, node)
        }
    }

    drawEachChild(element, node, path, nextInherited, nodeTypeLower) {
        // A tab sent as a stub holds nothing to draw yet: it is read whole when it is shown -
        // see `readTabWhenShown`. A fold sent as one is read whole once it is unfolded, here,
        // and drawn as any fold while it stays folded.
        const stubbedFold = isStubTab(node) && !this.isTab(node)
        if (stubbedFold && this.isFoldable(node) && this.isFolded(node, path)) {
            return
        }
        if (isStubTab(node)) {
            if (stubbedFold && this.app && typeof this.app.readTab === 'function') {
                setTimeout(() => this.app.readTab(node), 0)
            }
            const waiting = document.createElement('div')
            waiting.className = 'tab-reading'
            waiting.textContent = 'Loading…'
            element.appendChild(waiting)
            return
        }
        // A tree draws every row of itself, at every depth - see `treeOf`.
        if (nodeTypeLower === 'list' && this.treeOf(node) && !this.entriesAreTabs(node)) {
            this.drawTreeRows(element, node, path, nextInherited)
            return
        }
        // A list draws its entries in UI-sorted order - see `inDisplayOrder`.
        let children = node.children
        if (nodeTypeLower === 'list') children = this.inDisplayOrder(node)
        // A view draws the days of the calendar it shows, at their own paths, so that what is
        // done in one is done to that day - see `calendarViewOf`.
        const view = nodeTypeLower === 'calendar' ? this.calendarViewOf(node) : null
        if (view) {
            children = view.days
            element.dataset.calendarView = view.at
            element.dataset.calendarViewOf = view.path.join('/')
        }
        // A folded div draws its header and nothing under it.
        const foldedAway = this.isFoldable(node) && this.isFolded(node, path)
        const stashed = nodeTypeLower === 'list' ? new Set(this.stashedEntries(node, path)) : null
        const filteredChildren = foldedAway ? []
            : children.filter(ch => this.shouldRenderChild(node, ch) && !stashed?.has(ch))
        if (DEBUG_MODE) console.log('Rendering', filteredChildren.length, 'children for node:', node)
        for (const child of filteredChildren) {
            const childPath = view ? [...view.path, child.name] : this.childPathFor(node, child, path)
            this.renderNode(view ? this.dayAsViewed(node, child) : child, element, nextInherited, childPath)
        }
    }

    createNodeElement(node) {
        if (this.isTab(node)) return this.createTabElement(node)
        // Handle both possible node structures
        let nodeType = kindOf(node) || node.name || 'div'

        if (DEBUG_MODE) {
            if (DEBUG_MODE) console.log('[DEBUG] createNodeElement:', { nodeType, node });
            if (node.children && Array.isArray(node.children)) {
                if (DEBUG_MODE) console.log(`[DEBUG] Node ${nodeType} has ${node.children.length} children:`, node.children.map(c => ({ name: c.name, type: c.node_type, parameters: c.parameters })));
            }
        }

        switch (nodeType.toLowerCase()) {
            case '-':
                // Simple list entry (dash) parsed form
                return this.createListItemElement(node)
            case 'tab':
                return this.createTabElement(node)
            case 'div':
                return this.createDivElement(node)
            case 'list':
                return this.createListElement(node)
            case 'grid':
            case 'array':
            case 'calendar':
                return this.createGridElement(node)
            case 'string':
                return this.createStringElement(node)
            case 'textbox':
                return this.createTextboxElement(node)
            case 'text':
                return this.createTextElement(node)
            case 'tags':
                return this.createTagsElement(node)
            case 'enum':
                return this.createEnumElement(node)
            case 'int':
            case 'float':
                return this.createNumberElement(node)
            case 'date':
                return this.createDateElement(node)
            case 'timestamp':
                return this.createTimestampElement(node)
            case 'bool':
                return this.createBooleanElement(node)
            case 'button':
                return this.createButtonElement(node)
            case 'checkbox':
                return this.createCheckboxElement(node)
            case 'chart':
                return this.createChartElement(node)
            case 'image':
                return this.createImageElement(node)
            case 'audio':
                return this.createAudioElement(node)
            case 'mark':
                return this.createMarkElement(node)
            case 'mount':
                return this.createMountElement(node)
            default:
                // Treat unknown node types as divs (custom templates/components)
                return this.createDivElement(node)
        }
    }

    // The link the server sent worked out - each `$(...)` in it evaluated as a formula - if it did.
    workedOutLink(node) {
        const v = node && node.parameters ? node.parameters._computed_link : undefined
        if (v && typeof v === 'object' && typeof v.String === 'string') return v.String
        return typeof v === 'string' ? v : undefined
    }

    // Resolve a link value (string or object-wrapped String) to a target node and its disambiguated path array.
    // `workedOut` is the server's reading of the link, followed as it is when given.
    resolveLinkTarget(linkParam, currentPathArray, workedOut) {
        try {
            let linkStr = (typeof linkParam === 'string') ? linkParam
                : (linkParam && typeof linkParam === 'object' && linkParam.String !== undefined) ? linkParam.String
                : String(linkParam)
            const doc = (this.app && this.app.currentDocument) ? this.app.currentDocument : null
            if (!doc || !linkStr) return { targetNode: null, targetPath: null }
            // Without the server's reading, each $(...) inside the link - e.g.
            // "/Root/List[key=$(../selected_date)]" - is read here, as a path only: the page has
            // no formula evaluator. Brackets inside are counted, as the server counts them, so a
            // call is one $(...) that reads as nothing rather than a path cut at its own `)`.
            const eachFormula = (s, read) => {
                let out = ''
                let rest = String(s)
                for (let open = rest.indexOf('$('); open >= 0; open = rest.indexOf('$(')) {
                    out += rest.slice(0, open)
                    let depth = 1
                    let close = open + 2
                    for (; close < rest.length && depth > 0; close++) {
                        if (rest[close] === '(') depth++
                        else if (rest[close] === ')') depth--
                    }
                    if (depth > 0) return out + rest.slice(open)
                    out += read(rest.slice(open + 2, close - 1))
                    rest = rest.slice(close)
                }
                return out + rest
            }
            const interpolate = (s) => {
                try {
                    return eachFormula(s, (expr) => {
                        const e = String(expr || '').trim()
                        // Only support absolute/relative path reads for now
                        // e.g., ../selected_date or /Root/A/B
                        // Evaluate relative to the CURRENT node, not its parent (the resolver bases on parent)
                        const baseForExpr = Array.isArray(currentPathArray) ? currentPathArray.concat(['<self>']) : ['<self>']
                        const target = this.resolvePathStringToNode(doc, baseForExpr, e)
                        if (target && target.node) {
                            // Prefer raw underlying value (unformatted) for link keys to avoid timezone drift
                            try {
                                const params = target.node.parameters || {}
                                const raw = (params._computed_value !== undefined) ? params._computed_value : params.value
                                if (raw !== undefined && raw !== null) {
                                    if (typeof raw === 'object') {
                                        if (raw.Timestamp !== undefined) return String(raw.Timestamp)
                                        if (raw.Date !== undefined) return String(raw.Date)
                                        if (raw.String !== undefined) return String(raw.String)
                                        if (raw.Integer !== undefined) return String(raw.Integer)
                                        if (raw.Float !== undefined) return String(raw.Float)
                                        if (raw.Boolean !== undefined) return String(raw.Boolean)
                                    } else {
                                        return String(raw)
                                    }
                                }
                            } catch(_) { /* fall back to display value */ }
                            const v = this.getNodeValue(target.node)
                            return (v === null || v === undefined) ? '' : String(v)
                        }
                        return ''
                    })
                } catch(_) { return s }
            }
            linkStr = (typeof workedOut === 'string') ? workedOut : interpolate(linkStr)
            const resolved = this.resolvePathStringToNode(doc, currentPathArray, String(linkStr))
            if (resolved && resolved.phantomMeta) {
                return { targetNode: null, targetPath: null, phantomPreviewNode: resolved.phantomPreviewNode, phantomMeta: resolved.phantomMeta, computedLink: linkStr }
            }
            const { node, path } = resolved
            return { targetNode: node, targetPath: path, phantomPreviewNode: null, phantomMeta: null, computedLink: linkStr }
        } catch (_) {
            return { targetNode: null, targetPath: null, computedLink: undefined }
        }
    }

    // Resolve a path string to a node and canonical path array with name#k disambiguation
    // Supports:
    // - absolute paths starting with '/'
    // - relative paths from the parent of currentPathArray
    // - ordinal suffixes using name#k (existing)
    // - list indexing via bracket syntax: List[2] -> selects the 3rd list item (0-based)
    // - list key selection via bracket syntax: List[id=foo] -> selects item whose field 'id' equals 'foo'
    // - an entry of a keyed list by its key, as a step of its own: List/[foo], as the API writes it,
    //   with `\` escaping a `/`, `[` or `]` in a step
    //
    // A step names the node of that name across its level, wrappers looked through, and `name#k`
    // the k-th of them; a step the level does not have finds nothing.
    resolvePathStringToNode(documentArray, currentPathArray, pathStr) {
        const unescaped = (s) => s.replace(/\\(.)/g, '$1')
        const segsRaw = String(pathStr).split(/(?<!\\)\//).filter(s => s.length > 0)
        let startNodes = documentArray
        let basePath = []
        if (String(pathStr).startsWith('/')) {
            // Absolute from root; first segment must match a root node name
            if (segsRaw.length === 0) return { node: null, path: null }
        } else {
            // Relative: start from parent of current node path
            const parentPath = Array.isArray(currentPathArray) ? currentPathArray.slice(0, -1) : []
            // Resolve parentPath into a concrete node to get its children
            const parentNode = this.findNodeByPath(documentArray, parentPath)
            // A node written `{}` comes from the server with no `children` at all; it is still
            // where the path starts, or `..` would climb from the top of the document.
            if (parentNode) {
                startNodes = Array.isArray(parentNode.children) ? parentNode.children : []
                basePath = parentPath.slice()
            }
        }

        // Helper: parse an ordinal suffix (e.g., "Title#1") into base name + ordinal integer
        const parseSeg = (seg) => {
            if (typeof seg !== 'string') return { base: String(seg), ord: 0 }
            const idx = seg.lastIndexOf('#')
            if (idx > 0) {
                const base = seg.slice(0, idx)
                const ordStr = seg.slice(idx + 1)
                const ord = Math.max(0, parseInt(ordStr, 10) || 0)
                return { base, ord }
            }
            return { base: seg, ord: 0 }
        }
        // Helper: stringify an OverseerValue into a JS primitive for comparison/rendering
        const toPrimitive = (val) => {
            if (val === null || val === undefined) return null
            if (typeof val !== 'object') return val
            if ('String' in val) return String(val.String)
            if ('Integer' in val) return Number(val.Integer)
            if ('Float' in val) return floatOf(val.Float)
            if ('Boolean' in val) return !!val.Boolean
            if ('Date' in val) return String(val.Date)
            if ('Timestamp' in val) return String(val.Timestamp)
            return String(val)
        }
        // Helper: get a child field value by name from a complex node
        const getFieldValue = (node, fieldName) => {
            try {
                if (!node || !Array.isArray(node.children)) return null
                const ch = this.columnField(node, fieldName)
                if (!ch) return null
                const v = ch.parameters ? (ch.parameters._computed_value ?? ch.parameters.value) : undefined
                return toPrimitive(v)
            } catch { return null }
        }

        let currentNodes = startNodes
        let outPath = basePath
        let currentNode = null
        for (let i = 0; i < segsRaw.length; i++) {
            let raw = segsRaw[i]
            if (!Array.isArray(currentNodes)) return { node: null, path: null }

            // Support explicit current and parent directory semantics in relative paths
            if (raw === '.' || raw === '') {
                // no-op, stay at current level
                currentNode = this.findNodeByPath(documentArray, outPath) || currentNode
                continue
            }
            if (raw === '..') {
                // Move up one level in base path and reset currentNodes accordingly
                outPath = outPath.slice(0, -1)
                const parentNode = this.findNodeByPath(documentArray, outPath)
                currentNodes = outPath.length === 0 || !parentNode ? documentArray
                    : (Array.isArray(parentNode.children) ? parentNode.children : [])
                currentNode = parentNode || null
                continue
            }
            currentNodes = this.namedLevel(currentNodes)

            // An entry of the list reached so far, by what its key field holds.
            if (typeof raw === 'string' && raw.startsWith('[') && raw.endsWith(']')) {
                const listNode = currentNode
                if (!listNode || (listNode.node_type || listNode.type) !== 'list') return { node: null, path: null }
                const field = String(this.getParameterValue(listNode, 'key') || '')
                const key = unescaped(raw.slice(1, -1))
                const entries = Array.isArray(listNode.children) ? listNode.children : []
                const entry = field ? entries.find((e) => String(this.entryValue(e, field) ?? '') === key) : null
                if (!entry) return { node: null, path: null }
                outPath = this.childPathFor(listNode, entry, outPath)
                currentNode = entry
                currentNodes = Array.isArray(entry.children) ? entry.children : []
                continue
            }
            raw = unescaped(raw)

            // Support bracket syntax on this segment: Name[expr]
            // expr can be a numeric index (0-based) or key selection key=value
            const bracket = (typeof raw === 'string') ? raw.match(/^(.*)\[(.+)\]$/) : null
            if (bracket) {
                // baseName may itself have an ordinal suffix (#k).
                const baseNameRaw = bracket[1]
                const selectorRaw = bracket[2]
                const { base: baseName, ord: baseOrd } = parseSeg(baseNameRaw)
                // First pick the base node among currentNodes
                const baseMatches = currentNodes.filter(n => (n && n.name === baseName))
                if (baseMatches.length === 0) return { node: null, path: null }
                const basePicked = baseMatches[baseOrd]
                if (!basePicked) return { node: null, path: null }
                // Canonicalize base segment with its actual ordinal
                const idxBase = currentNodes.findIndex(n => n === basePicked)
                const actualBaseOrd = currentNodes.slice(0, idxBase).filter(n => n && n.name === baseName).length
                const baseSegWithOrd = actualBaseOrd > 0 ? `${baseName}#${actualBaseOrd}` : baseName
                outPath = outPath.concat([baseSegWithOrd])

                // Now select child under the picked base
                const children = Array.isArray(basePicked.children) ? basePicked.children : []
                if (!Array.isArray(children)) return { node: null, path: null }

                // Determine selection type: numeric index or key=value
                let pickedChild = null
                const numIdx = selectorRaw.match(/^\s*(\d+)\s*$/)
                if (numIdx) {
                    const k = parseInt(numIdx[1], 10)
                    pickedChild = (k >= 0 && k < children.length) ? children[k] : null
                } else {
                    // key selection: fieldName=value (value may be quoted; allow empty)
                    const kv = selectorRaw.match(/^\s*([A-Za-z0-9_]+)\s*=\s*(.*)\s*$/)
                    if (!kv) return { node: null, path: null }
                    let keyField = kv[1]
                    let rhs = kv[2]
                    // Strip quotes if present
                    if ((rhs.startsWith('"') && rhs.endsWith('"')) || (rhs.startsWith("'") && rhs.endsWith("'"))) {
                        rhs = rhs.slice(1, -1)
                    }
                    // Try number if purely numeric
                    const rhsPrim = /^-?\d+(?:\.\d+)?$/.test(rhs) && rhs !== '' ? Number(rhs) : rhs
                    // Normalize by keyPrecision when present (e.g., day precision for dates)
                    const keyPrecisionRaw = basePicked?.parameters?.keyPrecision || basePicked?.parameters?._computed_keyPrecision
                    const keyPrecision = (typeof keyPrecisionRaw === 'object' && keyPrecisionRaw.String !== undefined) ? String(keyPrecisionRaw.String) : (typeof keyPrecisionRaw === 'string' ? keyPrecisionRaw : '')
                    const normalizeByPrecision = (prec, val) => this.keyReadsAs(prec, val)
                    // If selector used 'key=value', use the list's configured key field name
                    if (keyField.toLowerCase() === 'key') {
                        try {
                            const listKey = basePicked?.parameters?.key || basePicked?.parameters?._computed_key
                            if (typeof listKey === 'string') keyField = listKey
                            else if (listKey && typeof listKey === 'object' && listKey.String !== undefined) keyField = String(listKey.String)
                        } catch(_) {}
                    }
                    const rhsNorm = normalizeByPrecision(keyPrecision, rhsPrim)
                    // An empty key names no entry: read as '', it would match the first entry
                    // whose key field this walk could not read.
                    pickedChild = rhsNorm === '' ? null : children.find(ch => {
                        const v = getFieldValue(ch, keyField)
                        const vNorm = normalizeByPrecision(keyPrecision, v)
                        // Loose equality on normalized values
                        return (vNorm == rhsNorm)
                    }) || null

                    // If no such item exists (or key empty), construct a phantom preview and return with meta
                    if (!pickedChild) {
                        // Determine template name
                        let tmplName = null
                        try {
                            const entry = basePicked?.parameters?.entry
                            if (entry) {
                                if (typeof entry === 'string') tmplName = entry
                                else if (typeof entry === 'object' && entry.Template !== undefined) tmplName = String(entry.Template)
                                else if (typeof entry === 'object' && entry.String !== undefined) tmplName = String(entry.String)
                            }
                        } catch(_) {}
                        if (tmplName && tmplName.startsWith('<') && tmplName.endsWith('>') && tmplName.length >= 2) {
                            tmplName = tmplName.slice(1, -1)
                        }
                        const previewItem = this._buildPhantomItemPreview(documentArray, basePicked, tmplName, keyField, rhsNorm)
                        // Follow remaining segments (if any) into preview tree
                        let previewNode = previewItem
                        let relNodes = Array.isArray(previewItem.children) ? previewItem.children : []
                        const tail = segsRaw.slice(i + 1)
                        let tailPath = []
                        for (const t of tail) {
                            const { base: tb, ord: to } = parseSeg(t)
                            relNodes = this.namedLevel(relNodes)
                            const matches = relNodes.filter(n => n && n.name === tb)
                            if (matches.length === 0) { previewNode = null; break }
                            const picked = matches[to] || matches[0]
                            const idxp = relNodes.findIndex(n => n === picked)
                            const aord = relNodes.slice(0, idxp).filter(n => n && n.name === tb).length
                            const segWithOrd = aord > 0 ? `${tb}#${aord}` : tb
                            tailPath.push(segWithOrd)
                            previewNode = picked
                            relNodes = Array.isArray(picked.children) ? picked.children : []
                        }
                        // Pack meta
                        const phantomMeta = {
                            listPath: outPath.slice(),
                            keyField,
                            keyValue: rhsNorm,
                            templateName: tmplName,
                            tailSegments: segsRaw.slice(i + 1)
                        }
                        return { node: null, path: null, phantomMeta, phantomPreviewNode: previewNode || previewItem }
                    }
                }

                if (!pickedChild) return { node: null, path: null }
                // Append canonical child segment using its display name + ordinal among siblings
                const childBase = (pickedChild.name || pickedChild.node_type || pickedChild.type || 'child')
                const idxChild = children.findIndex(n => n === pickedChild)
                const childOrd = children.slice(0, idxChild).filter(n => (n && (n.name || n.node_type || n.type) === childBase)).length
                const childSeg = childOrd > 0 ? `${childBase}#${childOrd}` : childBase
                outPath = outPath.concat([childSeg])
                currentNode = pickedChild
                currentNodes = Array.isArray(pickedChild.children) ? pickedChild.children : []
                continue
            }

            // Default: support name and optional #ordinal suffix
            const { base, ord } = parseSeg(raw)
            // Choose among children by exact base name match and ordinal
            const matches = currentNodes.filter(n => (n && (n.name === base)))
            if (matches.length === 0) return { node: null, path: null }
            const picked = matches[ord]
            if (!picked) return { node: null, path: null }
            // Determine actual ordinal of picked among siblings with same base name
            const idxOfPicked = currentNodes.findIndex(n => n === picked)
            const actualOrd = currentNodes.slice(0, idxOfPicked).filter(n => n && n.name === base).length
            const segWithOrd = actualOrd > 0 ? `${base}#${actualOrd}` : base
            outPath = outPath.concat([segWithOrd])
            currentNode = picked
            currentNodes = Array.isArray(picked.children) ? picked.children : []
        }
    return { node: currentNode, path: outPath }
    }

    // Mount placeholder renderer (Phase 1): shows summary/placeholder, defers loading
    createMountElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-div overseer-mount'

        // A mount brought in on open and there now has nothing to load and nothing to report:
        // it draws what it holds and no more, as a project's definition does in its tracker.
        const lazy = this.getParameterValue(node, 'lazy')
        const notLazy = lazy === false || String(lazy).trim().toLowerCase() === 'false'
        if (notLazy && this.getParameterValue(node, '_mount_status') === 'loaded'
            && !this.getParameterValue(node, '_mount_error')) {
            container.classList.add('mount-in-place')
            this.applyLayoutStyles(container, node)
            this.applyNodeStyles(container, node)
            return container
        }

        // Header/title from placeholder or source
        const placeholder = this.getParameterValue(node, 'placeholder') || ''
        const source = this.getParameterValue(node, 'source') || ''
        const title = document.createElement('div')
        title.className = 'mount-title'
        title.textContent = placeholder ? String(placeholder) : (source ? String(source) : 'Mount')
        container.appendChild(title)

        // Status line (reflects _mount_status if present)
        const status = document.createElement('div')
        status.className = 'mount-status'
        const st = this.getParameterValue(node, '_mount_status') || 'unloaded'
        status.textContent = `Status: ${st}`
        container.appendChild(status)

        // Error details (if any)
        const err = this.getParameterValue(node, '_mount_error')
        if (err) {
            const errDiv = document.createElement('div')
            errDiv.className = 'mount-error'
            errDiv.textContent = String(err)
            // basic inline style to highlight error without relying on external CSS
            errDiv.style.color = '#b00020'
            errDiv.style.marginTop = '4px'
            container.appendChild(errDiv)
        }

        // Load button (emits 'load' event; backend handling will come later)
        const btn = document.createElement('button')
        btn.className = 'overseer-button'
        const icon = (this.getParameterValue(node, 'icon') || '').toString().trim()
        if (icon) {
            btn.classList.add('icon-button')
            btn.appendChild(this.createIconElement(icon))
            const title = textWithoutIcons(this.getParameterValue(node, 'label') || '') || icon
            if (title) btn.setAttribute('aria-label', String(title))
            if (!this.sayOnHover(btn, node, String(title)) && title) btn.title = String(title)
        } else {
            const label = this.getParameterValue(node, 'label') || 'Load'
            const labelSpan = document.createElement('span')
            labelSpan.className = 'overseer-button-label'
            this.setTextWithIcons(labelSpan, label)
            btn.appendChild(labelSpan)
        }
        btn.addEventListener('click', async () => {
            if (btn.disabled) return
            // The children, not the text: a label's icons would not come back from its text.
            const prev = Array.from(btn.childNodes)
            btn.disabled = true
            btn.textContent = 'Loading…'
            try {
                await this.emitEvent(node, container, 'load')
            } catch (e) {
                // backend surfaces errors via _mount_error
            } finally {
                btn.disabled = false
                btn.replaceChildren(...prev)
            }
        })
        container.appendChild(btn)

    // Apply general styles
    this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }
}
