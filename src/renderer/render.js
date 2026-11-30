import { profiled } from '../profile.js'
import { isStubTab } from '../tab_stubs.js'
import { DEBUG_MODE, floatOf, gridPlaceIn, textWithoutIcons } from './shared.js'

// Drawing the document and a node: `renderDocument`, `renderNode`, links and mounts.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class RenderMethods {
    // Interval management: avoid per-element MutationObservers by clearing on re-render
    _registerInterval(id) {
        try { this._liveIntervals.add(id) } catch(_) {}
        return id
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
        const type = (node?.node_type || node?.type || '').toLowerCase()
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
        const parentType = (parentNode?.node_type || parentNode?.type || '').toLowerCase()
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
        const rendered = profiled('  renderDocument', () => this._renderDocumentProfiled(overseerDocument))
        // Straight away, rather than leaving it to a narrowing box's own timeout: a full
        // render would otherwise show every entry for a frame before hiding most of them again.
        try { this.applyFilters() } catch (_) { /* narrowing must never break a render */ }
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
        try {
            const cleanupNode = (el) => {
                if (!el || typeof el !== 'object') return
                // Chart.js instance cleanup
                if (el._chartInstance && typeof el._chartInstance.destroy === 'function') {
                    try { el._chartInstance.destroy() } catch(_) {}
                    el._chartInstance = null
                }
                // ResizeObserver cleanup
                if (el._resizeObserver && typeof el._resizeObserver.disconnect === 'function') {
                    try { el._resizeObserver.disconnect() } catch(_) {}
                    el._resizeObserver = null
                }
                // Recurse into children
                if (el.children && el.children.length) {
                    for (const child of Array.from(el.children)) cleanupNode(child)
                }
            }
            cleanupNode(this.contentDisplay)
        } catch(_) {}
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

        try { this.applyDocumentContexts(overseerDocument) } catch (_) { /* drawn in the page's own look */ }

        if (Array.isArray(overseerDocument)) {
            if (DEBUG_MODE) console.log('Processing array document with', overseerDocument.length, 'nodes')

            if (overseerDocument.length === 0) {
                if (this.contentDisplay) this.contentDisplay.innerHTML += '<p>Document is empty (no nodes parsed)</p>'
                return
            }

            // Document is an array of root nodes
            for (let i = 0; i < overseerDocument.length; i++) {
                if (DEBUG_MODE) console.log(`Rendering node ${i}:`, overseerDocument[i])
                this.renderNode(overseerDocument[i], this.contentDisplay, {}, [overseerDocument[i].name || overseerDocument[i].node_type || overseerDocument[i].type || `root_${i}`])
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
    if (DEBUG_MODE) console.log('renderNode called with:', node, 'container:', container)

        if (!node || typeof node !== 'object') {
            if (DEBUG_MODE) console.warn('Invalid node:', node)
            return
        }

        // A leading underscore marks something the machinery put there - the resolver, the
        // serializer, or this renderer's own bookkeeping. None of it is content, and a field
        // named that way has no label to explain itself, so it shows up as a bare string of
        // characters in the middle of a document nobody wrote it into.
        if (typeof node.name === 'string' && node.name.startsWith('_')) {
            return
        }

        // A context is what the nodes inside its container see - a theme, a mode - and not one of
        // them: it is read, never drawn.
        if ((node.node_type || node.type) === 'context') return

        // A day only a year draws, as a square of its style: the server worked out nothing under
        // it, so nothing under it is drawn - see `_drawn_by_style`. Its hover gives its date, and
        // a field's value.
        if (Array.isArray(node.children) && node.children.length && node.parameters && '_drawn_by_style' in node.parameters) {
            const square = this.getParameterValue(node, '_drawn_by_style')
            if (square === true || String(square).toLowerCase() === 'true') node = { ...node, children: [] }
        }

        // The children of an entry of a tree are drawn as rows of the tree - see `treeOf`.
        try { if (this.isTreeBranch(node, path)) return } catch (_) { /* drawn as a list */ }

        // Record a stable render path on the node for downstream components (charts, events)
        try { node.__overseer_path = Array.isArray(path) ? path.slice() : [] } catch (_) {}

        // Global hidden parameter: skip rendering entire subtree if hidden=true - unless it is
        // open for editing, see `openFieldForEditing`.
        try {
            const hiddenParam = this.getParameterValue(node, 'hidden')
            if ((hiddenParam === true || String(hiddenParam).toLowerCase() === 'true') && !this.isOpenForEditing(node)) {
                return
            }
        } catch (_) { /* no-op */ }

        // A div folded away with no header to bring it back by is not drawn at all - see `isFolded`.
        try {
            if (this.isFoldable(node) && !this.foldHeaderLabel(node) && this.isFolded(node, path)) return
        } catch (_) { /* drawn open */ }

        // Ensure node has a stable uid (for list items and any node we need to target precisely)
        try {
            if (!node.__uid) {
                const existingUid = (() => {
                    try { const u = node.parameters?._uid; if (u && typeof u === 'object' && u.String !== undefined) return String(u.String) } catch(_) {}
                    return null
                })()
                if (existingUid) {
                    node.__uid = existingUid
                } else {
                    const gen = `uid_${Date.now().toString(36)}_${Math.random().toString(36).slice(2)}`
                    if (!node.parameters) node.parameters = {}
                    node.parameters._uid = { String: gen }
                    node.__uid = gen
                }
                if (!this._uidToNode) this._uidToNode = new Map()
                this._uidToNode.set(node.__uid, node)
            } else {
                if (!this._uidToNode) this._uidToNode = new Map()
                if (!this._uidToNode.has(node.__uid)) this._uidToNode.set(node.__uid, node)
            }
        } catch(_) { /* best-effort */ }

        const element = this.createNodeElement(node)
    if (DEBUG_MODE) console.log('Created element:', element)

        if (element) {
            // Attach path metadata for event handling (DOM-only; do not mutate node)
            try {
                if (element.dataset) {
                    element.dataset.path = JSON.stringify(Array.isArray(path) ? path : [])
                    if (node.__uid) element.dataset.uid = node.__uid
                }
            } catch (_) { /* no-op */ }
            try { this.applyMotion(element, node, path) } catch (_) { /* never break a render over a motion */ }
            try { this.applyEase(element, node, path) } catch (_) { /* never break a render over an easing */ }

            // Guard against null/undefined container (can occur during selective patch attempts when DOM node not found)
            if (!container) { if (DEBUG_MODE) console.warn('renderNode: null container for path', path, 'node', node); return }
            // A tab goes in its parent's tab system rather than straight into the parent.
            if (this.isTab(node)) this.placeTab(element, node, container, path)
            else container.appendChild(element)
            if (DEBUG_MODE) console.log('Appended element to container')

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

            // Apply background-color with correct precedence:
            // 1) Own computed background-color when present
            // 2) If no computed and raw is a literal color, use it
            // 3) Otherwise inherit from parent (except for control elements)
            try {
                const nodeTypeLower = (node.node_type || node.type || '').toLowerCase()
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
                    try {
                        const dbgName = node.name || node.node_type || node.type || 'unknown'
                        if (DEBUG_MODE) console.log(`[BG] enter node=${dbgName} type=${node.node_type || node.type} parentBg=${inheritedStyles?.backgroundColor ?? 'null'}`)
                        if (DEBUG_MODE) console.log(`[BG] node=${dbgName} ownAny=${ownBgAny ? JSON.stringify(ownBgAny) : 'null'} computed=${hasComputedBg} rawFormula=${hasRawFormulaBg} ownEffective=${ownEffectiveBg ?? 'null'} effectiveBg=${effectiveBg ?? 'null'}`)
                    } catch (_) { /* no-op */ }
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

                // A button painted the colour it sits on disappears into it. Brightened from that
                // colour instead, with hover brighter again and press darker, so it reads as a
                // raised thing that answers being pressed.
                //
                // Only when the button says no colour of its own. A document that says what
                // colour a button is gets that colour, which is the point of saying it - and all
                // three can be said: `background-color`, `hover-color`, `press-color`.
                if (nodeTypeLower === 'button') {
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
                        if (base) {
                            // Through the stylesheet only: an inline background outranks its
                            // `:hover` and `:active`, and the button would never change colour.
                            element.style.backgroundColor = ''
                            element.style.setProperty('--overseer-button-bg', base)
                            // Readable on whatever it turned out to be, and only when the
                            // document has not said - the same rule the colour itself follows.
                            const saidTheText = !!(node && node.parameters
                                && node.parameters['font-color'] !== undefined)
                            if (!saidTheText) {
                                element.style.color = this.wantsDarkText(base) ? '#1a1a1a' : '#ffffff'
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
                        }
                        const wash = (share) => `color-mix(in srgb, currentColor ${share}%, transparent)`
                        const hoverAs = hover || (seeThrough ? wash(15) : null)
                        const pressAs = press || (seeThrough ? wash(25) : null)
                        if (hoverAs) element.style.setProperty('--overseer-button-hover', hoverAs)
                        if (pressAs) element.style.setProperty('--overseer-button-press', pressAs)
                    } catch (_) { /* a button left the stylesheet's colour is no disaster */ }
                }

                // Prepare styles to pass to children (inherit current effective bg)
                // Kept on the element too, for a redraw of something inside it - see
                // `colourHandedAt`.
                element.ovHandsOn = effectiveBg ?? null
                const nextInherited = {
                    backgroundColor: effectiveBg,
                    // Keep legacy key for potential future use; not used for decisions now
                    rawBgFormula: null
                }

                // Render children (filter out non-visual action/event nodes)
                // Special case: link proxy — render another subtree inside this container
                // A container declaring (link="/path") acts as a view into that target.
                // Edits and events should route to the target via dataset.path of the rendered subtree.
                // The raw link, and the server's reading of its `$(...)` beside it when there is one.
                let linkVal = null
                try {
                    const p = node.parameters || {}
                    if (p.link !== undefined) {
                        const v = p.link
                        linkVal = (typeof v === 'object' && v !== null && v.String !== undefined) ? v.String : v
                    } else {
                        // Fallback: legacy documents may only have computed
                        linkVal = this.getParameterValue(node, 'link')
                    }
                } catch(_) { linkVal = this.getParameterValue(node, 'link') }
                if (linkVal !== null && linkVal !== undefined) {
                    try {
                        // Resolve target path and node
                        const { targetNode, targetPath, phantomPreviewNode, phantomMeta, computedLink } = this.resolveLinkTarget(linkVal, path, this.workedOutLink(node))
                        // What was followed, for `linkProxiesThatMoved` to compare with. Kept off the
                        // parameters, which are the server's: a parameter set here differed from every
                        // change the server described, and drew the div again for nothing.
                        if (computedLink !== undefined) node.__overseer_link = String(computedLink)
                        if (phantomPreviewNode && phantomMeta) {
                            // Flattened phantom rendering: behave like future materialized node root.
                            this._linkDepth = (this._linkDepth || 0) + 1
                            if (this._linkDepth <= 6) {
                                try { this.renderEventControls(node, element) } catch(_) {}
                                try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
                                try { element.setAttribute('data-link-phantom', JSON.stringify(phantomMeta)) } catch(_) {}
                                try { element.removeAttribute('data-link-target-path') } catch(_) {}
                                // Policy: auto materialize on-access if configured
                                try {
                                    const policyRaw = this.getParameterValue(node, 'phantom-materialize')
                                    const policy = (policyRaw ? String(policyRaw) : 'none').toLowerCase()
                                    if (policy.endsWith('on-access')) {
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
                                    }
                                } catch(_) { /* ignore */ }
                                // Merge phantom root params into proxy without clobbering explicit overrides
                                try {
                                    const tgtParams = phantomPreviewNode.parameters || {}
                                    const proxyParams = node.parameters = node.parameters || {}
                                    const proxyHasBgOverride = proxyParams['background-color'] !== undefined && proxyParams['background-color'] !== null
                                    // Initialize tracking list for injected params if not present
                                    if (!Array.isArray(proxyParams._injected_link_params)) proxyParams._injected_link_params = []
                                    for (const k of Object.keys(tgtParams)) {
                                        // Skip copying target's computed bg and raw bg if proxy explicitly overrides bg
                                        if (proxyHasBgOverride && (k === '_computed_background-color' || k === 'background-color')) continue
                                        if (proxyParams[k] !== undefined) continue
                                        proxyParams[k] = tgtParams[k]
                                        try { if (!proxyParams._injected_link_params.includes(k)) proxyParams._injected_link_params.push(k) } catch(_) {}
                                    }
                                    // Remove any lingering computed bg on proxy if it overrides bg
                                    if (proxyHasBgOverride && proxyParams['_computed_background-color'] !== undefined) {
                                        try { delete proxyParams['_computed_background-color'] } catch(_) {}
                                    }
                                } catch(_) { /* ignore */ }
                                // Determine which background should drive inheritance for the phantom subtree:
                                // 1) Explicit proxy override if present
                                // 2) Otherwise, a literal or computed background on the phantom preview root
                                let phantomEffectiveBg = null
                                try {
                                    // Prefer computed if available on preview (rare), else a literal non-formula value
                                    const p = (phantomPreviewNode && phantomPreviewNode.parameters) ? phantomPreviewNode.parameters : {}
                                    const previewHasComputed = p && p['_computed_background-color'] !== undefined
                                    const previewRaw = p ? p['background-color'] : null
                                    const previewHasFormula = this.parameterHasFormula(phantomPreviewNode, 'background-color')
                                    if (previewHasComputed) {
                                        phantomEffectiveBg = this.convertColorValue(p['_computed_background-color'])
                                    } else if (!previewHasFormula && previewRaw !== null && previewRaw !== undefined) {
                                        phantomEffectiveBg = this.convertColorValue(previewRaw)
                                    }
                                } catch(_) { /* ignore */ }
                                let proxyExplicitBg = null
                                let proxyHasBgOverride = false
                                try {
                                    const p = node.parameters || {}
                                    if (p['background-color'] !== undefined && p['background-color'] !== null) {
                                        proxyHasBgOverride = true
                                        proxyExplicitBg = this.convertColorValue(p['background-color']) || p['background-color']
                                    }
                                } catch(_) { /* ignore */ }
                                // Decide selected background and propagate to current element and children
                                const selectedInheritedBg = (proxyExplicitBg !== null && proxyExplicitBg !== undefined)
                                    ? proxyExplicitBg
                                    : ((phantomEffectiveBg !== null && phantomEffectiveBg !== undefined) ? phantomEffectiveBg : null)
                                // Override element background and update inherited styles for children
                                let inheritedForChildren = nextInherited
                                try {
                                    if (selectedInheritedBg !== null && selectedInheritedBg !== undefined) {
                                        element.style.backgroundColor = selectedInheritedBg
                                        inheritedForChildren = Object.assign({}, nextInherited, { backgroundColor: selectedInheritedBg })
                                    }
                                } catch(_) { /* ignore */ }
                                // Apply overrides recursively to a clone of children
                                let mergedChildren = []
                                try {
                                    const baseChildren = Array.isArray(phantomPreviewNode.children) ? JSON.parse(JSON.stringify(phantomPreviewNode.children)) : []
                                    const overrideSpecs = (node.children || []).filter(ch => ch && !this.isBehaviourNode(ch))
                                    if (overrideSpecs.length > 0) {
                                        const applyOverrideRecursive = (kids, oNode) => {
                                            if (!kids) return
                                            const exact = kids.find(c => c && c.name === oNode.name)
                                            const mergeParams = (target, src) => {
                                                if (!target || !src) return
                                                const sp = src.parameters || {}
                                                if (!target.parameters) target.parameters = {}
                                                for (const k of Object.keys(sp)) target.parameters[k] = sp[k]
                                            }
                                            if (exact) {
                                                mergeParams(exact, oNode)
                                                const oKids = Array.isArray(oNode.children) ? oNode.children : []
                                                for (const ok of oKids) applyOverrideRecursive(exact.children, ok)
                                            }
                                        }
                                        for (const ov of overrideSpecs) applyOverrideRecursive(baseChildren, ov)
                                    }
                                    mergedChildren = baseChildren
                                } catch(_) { mergedChildren = Array.isArray(phantomPreviewNode.children) ? phantomPreviewNode.children : [] }
                                // Sanitize child backgrounds (same as real target flatten path) so inheritance from proxy/phantom works on first paint
                                try {
                                    const proxyBgRaw = (() => { try { const p = node.parameters||{}; return (p['background-color'] !== undefined && p['background-color'] !== null) ? p['background-color'] : null } catch(_) { return null } })()
                                    const useBg = (proxyBgRaw !== null && proxyBgRaw !== undefined) ? proxyBgRaw : selectedInheritedBg
                                    if (useBg !== null && useBg !== undefined) {
                                        const scrubNode = (n) => {
                                            if (!n || !n.parameters) return
                                            // Always remove computed background so proxy override can take effect, even if there is a formula
                                            if (n.parameters['_computed_background-color'] !== undefined) { try { delete n.parameters['_computed_background-color'] } catch(_) {} }
                                            // Remove explicit literal background only when it's not a formula
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula && n.parameters['background-color'] !== undefined) { try { delete n.parameters['background-color'] } catch(_) {} }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) scrubNode(k)
                                        }
                                        mergedChildren = JSON.parse(JSON.stringify(mergedChildren))
                                        for (const c of mergedChildren) scrubNode(c)
                                    }
                                } catch(_) { /* ignore */ }
                                // Leaf target fallback: if link points directly at a field (string/number/etc.) there will be no children to render.
                                // In that case render the target node itself (as if it were a single child) so the field UI appears for editing.
                                try {
                                    if ((!mergedChildren || mergedChildren.length === 0) && phantomPreviewNode && (
                                        !Array.isArray(phantomPreviewNode.children) || phantomPreviewNode.children.length === 0
                                    )) {
                                        // Avoid mutating original preview node; clone shallow.
                                        const leafClone = JSON.parse(JSON.stringify(phantomPreviewNode))
                                        // Ensure it does not accidentally carry a link that would recurse; leaf nodes in tests do not, but guard anyway.
                                        if (leafClone.parameters && leafClone.parameters.link) {
                                            try { delete leafClone.parameters.link } catch(_) {}
                                        }
                                        mergedChildren = [leafClone]
                                    }
                                } catch(_) { /* best-effort leaf fallback */ }
                                const syntheticPath = path.concat(['<phantom>'])
                                const previewParent = { children: mergedChildren }
                                for (const ch of mergedChildren) {
                                    const chPath = this.childPathFor(previewParent, ch, syntheticPath)
                                    this.renderNode(ch, element, inheritedForChildren, chPath)
                                }
                                // Post-pass: enforce inheritance visually for descendants without explicit override using CSS variable
                                try {
                                    if (selectedInheritedBg !== null && selectedInheritedBg !== undefined) {
                                        try {
                                            const conv = selectedInheritedBg
                                            element.style.setProperty('--overseer-link-proxy-bg', conv)
                                            element.setAttribute('data-proxy-bg','1')
                                        } catch(_) {}
                                        const descendants = element.querySelectorAll(':scope *')
                                        for (const d of descendants) {
                                            try {
                                                const styleBg = d.style && d.style.backgroundColor
                                                const hasExplicit = !!styleBg && styleBg !== '' && styleBg !== 'inherit'
                                                if (hasExplicit) {
                                                    if (!d.hasAttribute('data-bg-explicit')) {
                                                        d.style.removeProperty('background-color')
                                                    }
                                                }
                                                if (!d.hasAttribute('data-bg-explicit')) {
                                                    d.style.backgroundColor = 'var(--overseer-link-proxy-bg)'
                                                }
                                            } catch(_) {}
                                        }
                                    }
                                } catch(_) { /* best-effort */ }
                                this._linkDepth -= 1
                                return
                            } else {
                                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested phantom rendering')
                            }
                            this._linkDepth -= 1
                        } else if (targetNode && targetPath && Array.isArray(targetPath)) {
                            // Flattened link rendering: make this proxy element act as the target root visually.
                            this._linkDepth = (this._linkDepth || 0) + 1
                            if (this._linkDepth <= 6) {
                                try { element.removeAttribute('data-link-phantom') } catch(_) {}
                                try { this.renderEventControls(node, element) } catch(_) {}
                                try { element.setAttribute('data-link-proxy', '1') } catch(_) {}
                                try { element.setAttribute('data-link-target-path', JSON.stringify(targetPath)) } catch(_) {}
                                // Merge target root parameters into proxy (without overwriting explicit overrides)
                                try {
                                    const tgtParams = targetNode.parameters || {}
                                    const proxyParams = node.parameters = node.parameters || {}
                                    if (!Array.isArray(proxyParams._injected_link_params)) proxyParams._injected_link_params = []
                                    const proxyHasBgOverride = proxyParams['background-color'] !== undefined && proxyParams['background-color'] !== null
                                    for (const k of Object.keys(tgtParams)) {
                                        // Skip copying target's computed background shadow if proxy overrides bg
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
                                // Prepare cloned children with overrides applied
                                let mergedChildren = []
                                try {
                                    const baseChildren = Array.isArray(targetNode.children) ? JSON.parse(JSON.stringify(targetNode.children)) : []
                                    const overrideSpecs = (node.children || []).filter(ch => ch && !this.isBehaviourNode(ch))
                                    if (overrideSpecs.length > 0) {
                                        const applyOverrideRecursive = (kids, oNode) => {
                                            if (!kids) return
                                            const exact = kids.find(c => c && c.name === oNode.name)
                                            const mergeParams = (target, src) => {
                                                if (!target || !src) return
                                                const sp = src.parameters || {}
                                                if (!target.parameters) target.parameters = {}
                                                for (const k of Object.keys(sp)) target.parameters[k] = sp[k]
                                            }
                                            if (exact) {
                                                mergeParams(exact, oNode)
                                                const oKids = Array.isArray(oNode.children) ? oNode.children : []
                                                for (const ok of oKids) applyOverrideRecursive(exact.children, ok)
                                            }
                                        }
                                        for (const ov of overrideSpecs) applyOverrideRecursive(baseChildren, ov)
                                    }
                                    mergedChildren = baseChildren
                                } catch(_) { mergedChildren = Array.isArray(targetNode.children) ? targetNode.children : [] }
                                // If proxy sets explicit background-color, strip descendant computed background colors so they inherit.
                                try {
                                    const parentHasBgOverride = (() => { try { const raw = this.getParameterValue(node, 'background-color'); return raw !== null && raw !== undefined } catch(_) { return false } })()
                                    if (parentHasBgOverride) {
                                        // Capture original target root bg (computed or literal) to identify inherited duplicates.
                                        let originalRootBg = null
                                        try {
                                            const tp = targetNode.parameters || {}
                                            if (tp['_computed_background-color'] !== undefined) originalRootBg = tp['_computed_background-color']
                                            else if (tp['background-color'] !== undefined) originalRootBg = tp['background-color']
                                        } catch(_) { /* ignore */ }
                                        const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                        const normalize = (v) => {
                                            if (v == null) return null
                                            let s = String(v).trim().toLowerCase()
                                            // Collapse 8-digit hex with full alpha to 6-digit for comparison (#rrggbbff -> #rrggbb)
                                            if (/^#([0-9a-f]{8})$/.test(s)) {
                                                const core = s.slice(1)
                                                const rgb = core.slice(0,6)
                                                const alpha = core.slice(6)
                                                if (alpha === 'ff') s = '#'+rgb
                                            }
                                            return s
                                        }
                                        const normOriginal = normalize(originalRootBg)
                                        const normProxy = normalize(proxyBg)
                                        const stripInheritedBg = (n) => {
                                            if (!n || !n.parameters) return
                                            const p = n.parameters
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula) {
                                                const explicit = p['background-color']
                                                const comp = p['_computed_background-color']
                                                const normExplicit = normalize(explicit)
                                                const normComp = normalize(comp)
                                                // Remove computed shadow always so it can inherit proxy override
                                                if (comp !== undefined) { try { delete p['_computed_background-color'] } catch(_) {} }
                                                // Remove explicit literal if:
                                                //  a) it matches original root bg we're overriding OR
                                                //  b) it matches proxy bg (duplicate not needed) OR
                                                //  c) we cannot determine origin but want inheritance (treat as inherited) AND it is not an explicitly overridden child.
                                                // Heuristic (c): if explicit exists but this node name not present in overrideSpecs list (captured earlier) and normProxy is non-null.
                                                const isExplicitlyOverridden = false // we don't track per-child override mark; future improvement could tag
                                                if (explicit !== undefined) {
                                                    if ((normExplicit === normOriginal && normOriginal !== normProxy) ||
                                                        (normExplicit === normProxy) ||
                                                        (!isExplicitlyOverridden && normProxy)) {
                                                        try { delete p['background-color'] } catch(_) {}
                                                    }
                                                }
                                            }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) stripInheritedBg(k)
                                        }
                                        for (const ch of mergedChildren) stripInheritedBg(ch)
                                    }
                                } catch(_) { /* ignore */ }
                                const basePath = targetPath.slice()
                                // Build sanitized clones so descendants without explicit override inherit proxy bg deterministically.
                                let childrenToRender = mergedChildren
                                try {
                                    const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                    if (proxyBg !== null && proxyBg !== undefined) {
                                        const scrubNode = (n) => {
                                            if (!n || !n.parameters) return
                                            const hasFormula = this.parameterHasFormula(n, 'background-color')
                                            if (!hasFormula) {
                                                if (n.parameters['_computed_background-color'] !== undefined) { try { delete n.parameters['_computed_background-color'] } catch(_) {} }
                                                if (n.parameters['background-color'] !== undefined) { try { delete n.parameters['background-color'] } catch(_) {} }
                                            }
                                            const kids = Array.isArray(n.children) ? n.children : []
                                            for (const k of kids) scrubNode(k)
                                        }
                                        childrenToRender = JSON.parse(JSON.stringify(mergedChildren))
                                        for (const c of childrenToRender) scrubNode(c)
                                    }
                                } catch(_) { /* best-effort */ }
                                for (const ch of childrenToRender) {
                                    const segBase = (ch.name || ch.node_type || ch.type || 'child')
                                    const chPath = basePath.concat([segBase])
                                    this.renderNode(ch, element, nextInherited, chPath)
                                }
                                // Post-pass: enforce inheritance visually for descendants without explicit override.
                                try {
                                    const proxyBg = (() => { try { return this.getParameterValue(node, 'background-color') } catch(_) { return null } })()
                                    if (proxyBg !== null && proxyBg !== undefined) {
                                        // Establish a stable CSS variable for proxy background so descendants consistently inherit it
                                        try {
                                            const conv = this.convertColorValue(proxyBg) || proxyBg
                                            element.style.setProperty('--overseer-link-proxy-bg', conv)
                                            element.setAttribute('data-proxy-bg','1')
                                        } catch(_) {}
                                        const descendants = element.querySelectorAll(':scope *')
                                        for (const d of descendants) {
                                            try {
                                                // If descendant has a hard-coded inline background (not a gradient or transparent), but its dataset path derives from the link target subtree, normalize it.
                                                const styleBg = d.style && d.style.backgroundColor
                                                const hasExplicit = !!styleBg && styleBg !== '' && styleBg !== 'inherit'
                                                if (hasExplicit) {
                                                    // Whitelist: if element carries data-bg-explicit we respect it
                                                    if (!d.hasAttribute('data-bg-explicit')) {
                                                        d.style.removeProperty('background-color')
                                                    }
                                                }
                                                // Always set variable-based background if no explicit override marker.
                                                if (!d.hasAttribute('data-bg-explicit')) {
                                                    d.style.backgroundColor = 'var(--overseer-link-proxy-bg)'
                                                }
                                            } catch(_) {}
                                        }
                                    }
                                } catch(_) { /* best-effort */ }
                                this._linkDepth -= 1
                                return
                            } else {
                                if (DEBUG_MODE) console.warn('Link depth exceeded; skipping nested link rendering')
                            }
                            this._linkDepth -= 1
                        } else {
                            // Show minimal placeholder to indicate broken link
                            const placeholder = document.createElement('div')
                            placeholder.className = 'overseer-link-placeholder'
                            placeholder.textContent = '⚠ broken link: ' + String(linkVal)
                            placeholder.style.opacity = '0.7'
                            placeholder.style.fontStyle = 'italic'
                            element.appendChild(placeholder)
                            // Ensure phantom flag is cleared on broken link as well
                            try { element.removeAttribute('data-link-phantom') } catch(_) {}
                            // Also render any event controls present on this container
                            try { this.renderEventControls(node, element) } catch(_) {}
                            // Skip own children to avoid confusion
                            return
                        }
                    } catch (e) {
                        if (DEBUG_MODE) console.warn('Failed to render link target:', e)
                        const placeholder = document.createElement('div')
                        placeholder.className = 'overseer-link-placeholder'
                        placeholder.textContent = '⚠ link error'
                        placeholder.style.opacity = '0.7'
                        placeholder.style.fontStyle = 'italic'
                        element.appendChild(placeholder)
                        // Render any event controls even if link resolution failed
                        try { this.renderEventControls(node, element) } catch(_) {}
                        return
                    }
                }

                // A view holds no days of its own, and draws those of the calendar it shows.
                if ((node.children && Array.isArray(node.children)) || (nodeTypeLower === 'calendar' && this.calendarViewOf(node))) {
                    // For list nodes, render in UI-sorted order using _ui_sort_key
                    const renderChildren = () => {
                        // A tab sent as a stub holds nothing to draw yet: it is read whole when
                        // it is shown - see `readTabWhenShown`.
                        if (isStubTab(node)) {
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
                        let children = node.children
                        if (nodeTypeLower === 'list') children = this.inDisplayOrder(node)
                        // A view draws the days of the calendar it shows, at their own paths, so
                        // that what is done in one is done to that day - see `calendarViewOf`.
                        const view = nodeTypeLower === 'calendar' ? this.calendarViewOf(node) : null
                        if (view) {
                            children = view.days
                            element.dataset.calendarView = view.at
                            element.dataset.calendarViewOf = view.path.join('/')
                        }
                        // A folded div draws its header and nothing under it.
                        const foldedAway = this.isFoldable(node) && this.isFolded(node, path)
                        const filteredChildren = foldedAway ? [] : children.filter(ch => this.shouldRenderChild(node, ch))
                        if (DEBUG_MODE) console.log('Rendering', filteredChildren.length, 'children for node:', node)
                        for (const child of filteredChildren) {
                            const seg = (child.name || child.node_type || child.type || 'child')
                            const childPath = view ? [...view.path, child.name] : this.childPathFor(node, child, path)
                            if (DEBUG_MODE) {
                                try {
                                    const dbgParent = node.name || node.node_type || node.type || 'unknown'
                                    const dbgChild = seg
                                    if (DEBUG_MODE) console.log(`[BG] pass to child parent=${dbgParent} child=${dbgChild} inheritedBg=${nextInherited.backgroundColor ?? 'null'}`)
                                } catch (_) { /* no-op */ }
                            }
                            this.renderNode(view ? this.dayAsViewed(node, child) : child, element, nextInherited, childPath)
                        }
                    }
                    renderChildren()
                    if (nodeTypeLower === 'grid') this.setUpGrid(element, node)
                    if (nodeTypeLower === 'array') this.setUpArray(element, node)
                    if (nodeTypeLower === 'calendar') this.setUpCalendar(element, node)
                    if (nodeTypeLower === 'list') {
                        this.setUpTree(element, node)
                        this.setUpTable(element, node)
                        this.drawEntriesLeftOut(element, node, path)
                        this.setUpBoard(element, node)
                        this.setUpCanvas(element, node)
                        this.makeEntriesMovable(element, node)
                    }
                } else {
                    if (DEBUG_MODE) console.log('No children for node:', node)
                    // An empty list still draws its heading, which is when a heading says most.
                    if (nodeTypeLower === 'list') {
                        this.setUpTable(element, node)
                        this.setUpBoard(element, node)
                        this.setUpCanvas(element, node)
                        this.makeEntriesMovable(element, node)
                    }
                }
            } catch (e) { if (DEBUG_MODE) console.warn('Style inheritance error:', e) }
        } else {
            if (DEBUG_MODE) console.warn('Failed to create element for node:', node)
        }
    }

    createNodeElement(node) {
        if (this.isTab(node)) return this.createTabElement(node)
        // Handle both possible node structures
        let nodeType = node.node_type || node.type || node.name || 'div'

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
