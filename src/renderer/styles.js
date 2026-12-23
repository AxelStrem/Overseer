import { CHIP_MARKS } from './shared.js'

// Whether a parameter says anything. Not the same as truthy: `width=0` comes bare, as 0.
const isStated = (v) => v !== undefined && v !== null && v !== ''

// Layout and styles of a node, hover text, and CSS values read from parameters.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class StyleMethods {
    getEffectiveLayout(node) {
        // First check if resolver calculated an effective layout
        if (node.parameters && node.parameters._effective_layout) {
            return this.getParameterValue(node, '_effective_layout') || 'vertical'
        }
        
        // Fall back to explicit layout parameter or default
        return this.getParameterValue(node, 'layout') || 'vertical'
    }

    applyLayoutStyles(element, node) {
        if (!node.parameters) return
        
          // Check if user wants zero spacing/margin layout (tight grid)
        const spacing = this.getParameterValue(node, 'spacing')
        const margin = this.getParameterValue(node, 'margin')
        const isTightLayout = (spacing === 0 || margin === 0)
        // Mark tight layout so CSS rules can respect it (e.g., suppress top breathing room)
        try {
            if (isTightLayout) {
                element.setAttribute('data-tight', '1')
            } else {
                element.removeAttribute('data-tight')
            }
        } catch (_) { /* no-op */ }
        // Apply cross-axis alignment if provided (near|center|far)
        const layout = this.getEffectiveLayout(node)
        const align = (this.getParameterValue(node, '_effective_alignment') || this.getParameterValue(node, 'alignment') || '').toString().toLowerCase()
        const mapAlign = (a) => (a === 'center' ? 'center' : (a === 'far' ? 'flex-end' : (a === 'near' ? 'flex-start' : '')))
        const crossAlign = mapAlign(align)
        if (crossAlign) {
            if (layout === 'horizontal') {
                // horizontal layout => align vertically
                element.style.alignItems = crossAlign
            } else if (layout === 'vertical') {
                // vertical layout => align horizontally
                element.style.alignItems = crossAlign
            }
            // add class for CSS-based child align-self helpers
            if (['near','center','far'].includes(align)) {
                element.classList.remove('align-near','align-center','align-far')
                element.classList.add(`align-${align}`)
            }
        }

        // A margin or padding as CSS says it.
        //
        // A parameter arrives as the value it was parsed into - `{ CssSize: { Pixels: 4 } }` for
        // `4px`, `{ Integer: 0 }` for `0` - and this used to take it for a number or a string, so
        // `padding=4px` became the style `[object Object]`, which the browser throws away. What
        // was stated still counted as stated, and so suppressed the default: a field asked for 4px
        // or 12px and got none at all, and `padding=0` and `margin=0` looked right by accident.
        // Worked-out values first, for a formula; anything that cannot be said in CSS is skipped
        // rather than written in.
        const cssSize = (raw) => {
            if (raw === null || raw === undefined) return undefined
            let v = raw
            if (typeof v === 'object') {
                if (v.Integer !== undefined) v = v.Integer
                else if (v.Float !== undefined) v = v.Float
                else if (v.String !== undefined) v = v.String
                else v = this.convertCssSizeValue(v)
            }
            if (typeof v === 'number') return Number.isFinite(v) ? `${v}px` : undefined
            if (typeof v !== 'string') return undefined
            const s = v.trim()
            return s ? s : undefined
        }
        const stated = (name) => {
            const worked = node.parameters[`_computed_${name}`]
            return worked !== undefined ? worked : node.parameters[name]
        }

        // `spacing`, the gap between a container's children: a number is pixels, a size is as
        // written. A word the specification does not define sets nothing, rather than a gap
        // the browser would throw away anyway.
        if (node.parameters.spacing !== undefined) {
            const v = cssSize(stated('spacing'))
            if (v !== undefined && /^\d*\.?\d+(px|em|rem|%|vh|vw|ch)?$/.test(v)) {
                element.style.gap = /^\d*\.?\d+$/.test(v) ? `${v}px` : v
            }
        }

        // Apply explicit margin/padding if provided
        const hasExplicitMargin = node.parameters.margin !== undefined ||
                                  node.parameters['margin-top'] !== undefined ||
                                  node.parameters['margin-bottom'] !== undefined ||
                                  node.parameters['margin-left'] !== undefined ||
                                  node.parameters['margin-right'] !== undefined
        const hasExplicitPadding = node.parameters.padding !== undefined ||
                                   node.parameters['padding-top'] !== undefined ||
                                   node.parameters['padding-bottom'] !== undefined ||
                                   node.parameters['padding-left'] !== undefined ||
                                   node.parameters['padding-right'] !== undefined

        if (node.parameters.margin !== undefined) {
            const v = cssSize(stated('margin'))
            if (v !== undefined) element.style.margin = v
        }
        if (node.parameters['margin-top'] !== undefined) {
            const v = cssSize(stated('margin-top')); if (v !== undefined) element.style.marginTop = v
        }
        if (node.parameters['margin-bottom'] !== undefined) {
            const v = cssSize(stated('margin-bottom')); if (v !== undefined) element.style.marginBottom = v
        }
        if (node.parameters['margin-left'] !== undefined) {
            const v = cssSize(stated('margin-left')); if (v !== undefined) element.style.marginLeft = v
        }
        if (node.parameters['margin-right'] !== undefined) {
            const v = cssSize(stated('margin-right')); if (v !== undefined) element.style.marginRight = v
        }

        if (node.parameters.padding !== undefined) {
            const v = cssSize(stated('padding'))
            if (v !== undefined) element.style.padding = v
        }
        if (node.parameters['padding-top'] !== undefined) {
            const v = cssSize(stated('padding-top')); if (v !== undefined) element.style.paddingTop = v
        }
        if (node.parameters['padding-bottom'] !== undefined) {
            const v = cssSize(stated('padding-bottom')); if (v !== undefined) element.style.paddingBottom = v
        }
        if (node.parameters['padding-left'] !== undefined) {
            const v = cssSize(stated('padding-left')); if (v !== undefined) element.style.paddingLeft = v
        }
        if (node.parameters['padding-right'] !== undefined) {
            const v = cssSize(stated('padding-right')); if (v !== undefined) element.style.paddingRight = v
        }

        // Apply defaults only if not explicitly set
        if (!hasExplicitMargin) {
            if (isTightLayout) {
                element.style.margin = '0px'
            } else {
                element.style.marginTop = '8px'
                element.style.marginBottom = '8px'
                // Ours, so the theme's `field/spacing` and a table's rows may change it.
                element.dataset.marginIsDefault = '1'
            }
        }
        if (!hasExplicitPadding) {
            const nodeTypeLower = ((node.node_type || node.type || '') + '').toLowerCase()
            // Keep button internal padding from CSS; only override if explicitly set
            if (nodeTypeLower !== 'button') {
                if (isTightLayout) {
                    element.style.padding = '0px'
                } else {
                    element.style.padding = '8px'
                }
                // Ours, not the document's. A table undoes this to get a row down to one line,
                // and must not undo a padding that was asked for - see `arrangeTable`.
                element.dataset.paddingIsDefault = '1'
            }
        }
    }

    /**
     * The colour what is drawn inside `element` sits on, as a whole draw hands it down - for a
     * redraw of part of the page, which starts below the top. Not the computed style, which says
     * `rgba(0, 0, 0, 0)` both where nothing is painted and on a row that says
     * `background-color="inherit"`, where a whole draw hands nothing and `inherit`: a button shades
     * itself from what it is handed, and would be drawn differently after the redraw.
     */
    colourHandedAt(element) {
        for (let at = element; at; at = at.parentElement) {
            if ('ovHandsOn' in at) return at.ovHandsOn
        }
        return null
    }

    /** Whether an element inside `element` belongs to a node drawn inside it, rather than to it. */
    liesInAnotherNode(inner, element) {
        for (let at = inner.parentElement; at && at !== element; at = at.parentElement) {
            if (at.dataset && at.dataset.path !== undefined) return true
        }
        return false
    }

    /** The node's width and height, and the limits on its width, put on the element drawn for it. */
    applySizes(element, node) {
        const params = node.parameters
        if (!params) return

        // Width parameter. A width in parts (`2fr`) or `auto` is a share of what a horizontal row
        // has left once its other widths and gaps are taken; it is no CSS width, so it goes on as
        // a class the row's flex rules read (see `.takes-parts`). Outside a row, parts mean nothing.
        const width = isStated(params.width) ? this.convertCssSizeValue(params.width) : ''
        const parts = /^(\d+(?:\.\d+)?)fr$/.exec(String(width))
        element.classList.toggle('takes-parts', !!parts)
        element.classList.toggle('takes-rest', width === 'auto')
        if (parts) element.style.setProperty('--ov-parts', parts[1])
        else element.style.removeProperty('--ov-parts')
        if (isStated(params.width) && !parts) {
            element.style.width = width
        }
        // A width in pixels is a size the document asked for, not a share of the row: in a row too
        // narrow for it, the row wraps or scrolls rather than squeezing it (see `.keeps-width`).
        const widthCss = isStated(params.width) ? String(element.style.width) : ''
        element.classList.toggle('keeps-width', widthCss.endsWith('px'))
        // One as wide as its content is placed where an aligning parent says, not stretched (see
        // `.fits-content` in styles.css).
        element.classList.toggle('fits-content', widthCss === 'fit-content')

        // Limits on the width: with `width=fit-content` a card grows with what it holds between
        // the two. On a `flow` container `min-width` is how narrow its columns may get, not a
        // size of its own (see `applyFlowColumns`), so it is left off the container there.
        const maxWidth = params['max-width'] !== undefined && params['max-width'] !== null
            ? this.convertCssSizeValue(this.getParameterValue(node, 'max-width')) : ''
        element.style.maxWidth = maxWidth || ''
        const minWidth = params['min-width'] !== undefined && params['min-width'] !== null &&
            this.getEffectiveLayout(node) !== 'flow'
            ? this.convertCssSizeValue(this.getParameterValue(node, 'min-width')) : ''
        element.style.minWidth = minWidth || ''

        // Height parameter. A height in parts is a share of what a column has left once its other
        // children are drawn, as a width in parts is of a row's; at the top of a document the
        // column is the window (see `.takes-height-parts`).
        const height = isStated(params.height) ? this.convertCssSizeValue(params.height) : ''
        const heightParts = /^(\d+(?:\.\d+)?)fr$/.exec(String(height))
        element.classList.toggle('takes-height-parts', !!heightParts)
        if (heightParts) {
            element.style.setProperty('--ov-height-parts', heightParts[1])
            element.style.height = ''
        } else element.style.removeProperty('--ov-height-parts')
        if (isStated(params.height) && !heightParts) {
            element.style.height = height
        }
    }

    applyNodeStyles(element, node) {
        if (!node.parameters) return
        
        // Apply basic styling parameters
        const params = node.parameters
        
        // Legacy background support (keep for compatibility) and computed background
        // Do not override background already set by renderNode's effectiveBg logic.
        if (!element.style.backgroundColor) {
            if (params.background) {
                element.style.backgroundColor = params.background
            } else {
                // New styling parameters (prefer computed values)
                const bgColor = this.getParameterValue(node, 'background-color')
                const hasComputedBg = !!(node?.parameters && node.parameters['_computed_background-color'] !== undefined)
                const hasRawFormulaBg = this.parameterHasFormula(node, 'background-color')
                if (bgColor !== null) {
                    // Avoid setting raw Formula as a CSS color; wait for computed value or inherit
                    if (!(hasRawFormulaBg && !hasComputedBg)) {
                        element.style.backgroundColor = this.convertColorValue(bgColor)
                    }
                }
            }
        }
        
        // A style given to a node is that node's alone: it goes on the node and on the parts it
        // draws itself - a field's value - and never on a node drawn inside it, which keeps the
        // theme (see `.ov-own-font` in styles.css, which stops the stylesheet handing a colour,
        // a size or a weight down). Set inline without `!important`: an inline style already
        // beats every class rule, the theme's kind keys among them, and the stylesheet sets
        // none of these with `!important` of its own.
        const own = (selector) => Array.from(element.querySelectorAll(selector))
            .filter((inner) => !this.liesInAnotherNode(inner, element))
        const ownValues = () => own('.field-value')
        const fontColor = this.getParameterValue(node, 'font-color')
        if (fontColor !== null) {
            element.style.color = this.convertColorValue(fontColor)
            element.classList.add('ov-own-font')
            ownValues().forEach(fieldValue => {
                fieldValue.style.color = this.convertColorValue(fontColor)
            })
        }
        
        const fontSize = this.getParameterValue(node, 'font-size')
        if (fontSize !== null) {
            element.style.fontSize = this.convertCssSizeValue(fontSize)
            element.classList.add('ov-own-font')
            ownValues().forEach(fieldValue => {
                fieldValue.style.fontSize = this.convertCssSizeValue(fontSize)
            })
        }

        // Bold or not, from a formula as readily as a size: a task with things under it reads
        // in bold in the project documents, `$(../kids > 0 ? "bold" : "normal")`. Only a weight
        // CSS knows is applied, so a formula not yet worked out is never written into the style.
        const fontWeight = this.getParameterValue(node, 'font-weight')
        if (fontWeight !== null && fontWeight !== undefined) {
            const weight = String(fontWeight).trim().toLowerCase()
            if (/^(normal|bold|bolder|lighter|[1-9]00)$/.test(weight)) {
                element.style.fontWeight = weight
                element.classList.add('ov-own-font')
                ownValues().forEach(fieldValue => {
                    fieldValue.style.fontWeight = weight
                })
            }
        }

        this.applySizes(element, node)

        // Explicit overflow control parameters. They arrive wrapped - `auto` as {"CssSize":"Auto"},
        // `hidden` as {"String":"hidden"} - and were once assigned as they came, which the browser
        // ignores, so no container could ever scroll.
        const overflow = this.overflowValue(node, 'overflow')
        const overflowX = this.overflowValue(node, 'overflow-x')
        const overflowY = this.overflowValue(node, 'overflow-y')
        if (overflow) element.style.overflow = overflow
        if (overflowX) element.style.overflowX = overflowX
        if (overflowY) element.style.overflowY = overflowY
        // A container that keeps its contents within its own height takes the height its parent
        // gives it rather than making that space bigger: in a row, the row's stated height or
        // else its neighbours' (see `.scrolls` in styles.css).
        const clipsDown = (overflowY || overflow || 'visible') !== 'visible'
        element.classList.toggle('scrolls', clipsDown)
        element.classList.toggle('scrolls-free-width', clipsDown && !isStated(params.width))
        element.classList.toggle('states-height', isStated(params.height))

        // Border style parameter (prefer computed value)
        {
            const borderParam = this.getParameterValue(node, 'border-style') ?? params['border-style']
            if (borderParam !== undefined) {
                // No border is no frame at all: the shadow that draws a card goes with it, from
                // the node and from the value a field draws in it.
                if (this.isBorderNone(borderParam)) {
                    for (const el of [element, ...own('.field-value, .overseer-list-value')]) {
                        el.style.border = 'none'
                        el.style.boxShadow = 'none'
                    }
                } else {
                    const borderStyle = this.convertBorderStyleValue(borderParam)
                    if (borderStyle) {
                        element.style.border = borderStyle
                    }
                }
            }
        }
        
        // Selective border controls, read as `border-style` is: a formula's worked-out value
        // when there is one. A formula not yet worked out is left alone rather than written into
        // the style as its own text.
        for (const [name, property] of [['border-top', 'borderTop'], ['border-bottom', 'borderBottom'],
                                        ['border-left', 'borderLeft'], ['border-right', 'borderRight']]) {
            const raw = params[name]
            if (!raw) continue
            const computed = params[`_computed_${name}`] !== undefined
            if (!computed && raw.Formula !== undefined) continue
            const borderStyle = this.convertBorderStyleValue(this.getParameterValue(node, name) ?? raw)
            if (borderStyle) {
                element.style[property] = borderStyle
            }
        }
        
        // Shadow, either by name or as a css value of its own. Named, because a document is
        // describing what a thing is rather than dictating pixels - and because four sizes
        // that agree with each other look better than four that were each guessed at.
        if (params.shadow !== undefined) {
            const asked = String(this.getParameterValue(node, 'shadow') ?? '').trim()
            const named = {
                none: 'none',
                soft: '0 1px 2px rgba(0, 0, 0, 0.20)',
                lifted: '0 2px 6px rgba(0, 0, 0, 0.28)',
                floating: '0 6px 16px rgba(0, 0, 0, 0.35)',
            }
            const shadow = named[asked.toLowerCase()] ?? asked
            if (shadow) {
                element.style.boxShadow = shadow
            }
        }

        // Border radius parameter for controlling corner rounding
        // Read worked out, so that `border-radius=$(...)` is the value its formula gives.
        // A formula not yet worked out sets nothing, rather than its own text.
        const radiusSaid = params['border-radius']
        const radiusPending = radiusSaid && radiusSaid.Formula !== undefined
            && params['_computed_border-radius'] === undefined
        const statedRadius = radiusSaid !== undefined && radiusSaid !== null && !radiusPending
            ? this.getParameterValue(node, 'border-radius') : null
        if (statedRadius !== undefined && statedRadius !== null && statedRadius !== '') {
            const radius = this.convertCssSizeValue(statedRadius)
            for (const el of [element, ...ownValues()]) {
                el.style.borderRadius = radius
            }
        }
        
        // Legacy border support (keep for compatibility) - but do not override explicit none
        if (params.border) {
            const currentBorder = element.style.getPropertyValue('border')
            const hasBorderNone = currentBorder && currentBorder.trim().toLowerCase() === 'none'
            if (!hasBorderNone) {
                element.style.border = params.border
            }
        }
        
        // Legacy horizontal-size support (keep for compatibility)
        if (params['horizontal-size']) {
            element.style.width = params['horizontal-size']
        }
        
        // Apply margins to all elements
        this.applyMarginStyles(element, node)
        
        // Add more style mappings as needed
    }

    /// Whether this field is somewhere that has asked for labels not to be shown.
    ///
    /// `context hide-labels = true` is said on a container and meant for everything inside it - a
    /// list drawn as a table whose heading already names the columns, or a group of fields whose
    /// names are obvious from where they sit. A field's own `hide-labels` is that field's alone,
    /// and a container within that says `context hide-labels = false` gets its labels back.
    ///
    /// Two shapes arrive here depending on how the value was written - `true` and `"true"` - and
    /// both mean the same thing.
    labelsAreHidden(node) {
        let said = this.getParameterValue(node, 'hide-labels')
        if (said === undefined || said === null) said = this.contextAt(node, 'hide-labels')
        return said === true || said === 'true'
    }

    /// What this field should say when the mouse rests on it, or nothing.
    ///
    /// `hover-text="..."` says it outright. `hover-text=true` says the label instead, which is
    /// the useful half: a label can be hidden, and a field in a column too narrow to name can
    /// then carry its name here and show nothing but its value. The two are the same sentence -
    /// something this field says about itself that is only read when somebody asks.
    ///
    /// The field's own, or else the nearest `context hover-text`, so a list's entry template says
    /// it once and every cell answers with the name of its own column. A div or a chart reads
    /// only its own: the context says how the fields and buttons inside are drawn, and a div
    /// answering an inherited `true` would cover everything in it with its own name.
    ///
    /// `label` is the label element, or the name as text where there is no element to read it
    /// from - a button's label, or the name an icon-only button goes by.
    hoverTextFor(node, label, { fromContext = true } = {}) {
        let said = this.getParameterValue(node, 'hover-text')
        if ((said === undefined || said === null) && fromContext) said = this.contextAt(node, 'hover-text')
        if (said === undefined || said === null || said === false || said === 'false') return null
        if (said === true || said === 'true') {
            const named = typeof label === 'string' ? label : (label ? this.textOf(label) : '')
            return named && named.trim() !== '' ? named : null
        }
        const given = String(said)
        return given.trim() === '' ? null : given
    }

    /// Settle what a button, a div or a chart says on hover, on the element the popup finds it on.
    sayOnHover(element, node, named, { fromContext = true } = {}) {
        const saying = this.hoverTextFor(node, named, { fromContext })
        if (saying) {
            element.dataset.hoverText = saying
            element._hoverNode = node
        } else {
            delete element.dataset.hoverText
        }
        return saying
    }

    /// The one popup the page draws, made when something first asks for it.
    ///
    /// One element rather than one per field, and one listener rather than thousands: a table of
    /// five hundred rows has a few thousand cells, and giving each its own listener and its own
    /// node is a cost paid on every render for something at most one of them shows at a time.
    theHoverPopup() {
        if (this._hoverPopup && this._hoverPopup.isConnected) return this._hoverPopup
        const popup = document.createElement('div')
        popup.className = 'overseer-hover-text'
        popup.setAttribute('role', 'tooltip')
        popup.style.display = 'none'
        document.body.appendChild(popup)
        this._hoverPopup = popup
        return popup
    }

    /// Watch the document for a field that has something to say.
    ///
    /// Delegated, and installed once for the life of the page: `mouseover` and `mouseout` both
    /// bubble, unlike `mouseenter`, so one listener at the top can serve every field - including
    /// the ones a later render replaces, which is why nothing is re-wired on re-render.
    ///
    /// A title attribute would have been three lines and no listener. It cannot be styled, it
    /// waits about a second before appearing, and on a touch screen it never appears at all -
    /// and the thing most worth showing this way is a label that has been hidden, which would
    /// then be unreadable rather than merely tucked away.
    ///
    /// A finger cannot rest on something without pressing it, so on a touch screen a long press
    /// shows the popup, the click that ends it is swallowed - an icon button held to read what it
    /// is does not also run - and the next touch anywhere puts it away. A node that declares
    /// `on hold` has asked for that gesture itself, and keeps it.
    watchForHoverText(within) {
        if (!within || within.dataset.hoverTextWatched === '1') return
        within.dataset.hoverTextWatched = '1'

        const show = (target) => {
            const chip = target.classList.contains('tag-chip') ? target : null
            const field = target.closest('[data-hover-text]')
            const text = field?.dataset.hoverText
            const node = field?._hoverNode || null
            // A chip drawn as its icon alone shows the whole chip, and under it what is said of it.
            const full = chip && typeof chip._fullChip === 'function' ? chip._fullChip : null
            // A chip whose entry has a title says that, in place of its field's text - all of its
            // title, with whatever has been added to it. Unless the field's text names this very
            // chip: then that text is about it, and the chip's own comes under it.
            const own = chip && chip.dataset.ownHover !== undefined
                ? (chip.getAttribute('title') || chip.dataset.ownHover) : ''
            const named = Boolean(chip && text && [...CHIP_MARKS].some(mark => text.includes(`<${mark}${chip.dataset.tag}>`)))
            const lines = own && !named ? [own] : [text, own].filter(Boolean)
            if (lines.length === 0 && !full) return
            const popup = this.theHoverPopup()
            popup.textContent = ''
            if (full && !named) popup.appendChild(full())
            if (!popup.firstChild && lines.length === 1) {
                this.setTextWithIcons(popup, lines[0], node)
            } else {
                for (const line of lines) {
                    const said = document.createElement('div')
                    if (popup.firstChild) said.className = 'hover-text-under-chip'
                    this.setTextWithIcons(said, line, node)
                    popup.appendChild(said)
                }
            }
            if (own) {
                // The popup says it now, so the browser's own tooltip is put away until the mouse
                // leaves, rather than saying it a second time on top.
                this._hoverTitled = { chip, title: chip.getAttribute('title') }
                chip.removeAttribute('title')
            }
            popup.style.display = 'block'
            // Placed against the field rather than the pointer, so it does not follow the mouse
            // around inside a wide cell. Above where there is room and below where there is not.
            const box = target.getBoundingClientRect()
            const mine = popup.getBoundingClientRect()
            const gap = 6
            const room = box.top > mine.height + gap
            const top = room ? box.top - mine.height - gap : box.bottom + gap
            let left = box.left + (box.width - mine.width) / 2
            left = Math.max(gap, Math.min(left, window.innerWidth - mine.width - gap))
            popup.style.top = `${Math.round(top + window.scrollY)}px`
            popup.style.left = `${Math.round(left + window.scrollX)}px`
        }
        const hide = () => {
            if (this._hoverPopup) this._hoverPopup.style.display = 'none'
            if (this._hoverTimer) {
                clearTimeout(this._hoverTimer)
                this._hoverTimer = null
            }
            if (this._hoverTitled) {
                const { chip, title } = this._hoverTitled
                if (title && !chip.hasAttribute('title')) chip.title = title
                this._hoverTitled = null
            }
        }

        const saying = '[data-full-chip], [data-own-hover], [data-hover-text]'
        within.addEventListener('mouseover', (event) => {
            // A tap sends the mouse events of old after it, and a popup shown by those would stay
            // up after every tap on a field; on a touch screen the long press below shows it.
            if (this._lastPointer && this._lastPointer !== 'mouse') return
            const target = event.target?.closest?.(saying)
            if (!target) return
            if (this._hoverTimer) clearTimeout(this._hoverTimer)
            // A moment's pause, so running the mouse across a table does not flash a popup for
            // every column it passes over.
            this._hoverTimer = setTimeout(() => show(target), 300)
        })
        within.addEventListener('mouseout', (event) => {
            const target = event.target?.closest?.(saying)
            if (!target) return
            hide()
        })

        let longPress = null
        let swallow = false
        const letGo = () => {
            if (longPress) clearTimeout(longPress.timer)
            longPress = null
        }
        within.addEventListener('pointerdown', (event) => {
            swallow = false
            letGo()
            if (event.pointerType === 'mouse') return
            const target = event.target?.closest?.(saying)
            if (!target) return
            // A node with `on hold` keeps the long press where the press would reach it; a field
            // inside one that answers for itself is not the hold's, and says what it says.
            const holder = event.target.closest('[data-holds]')
            if (holder && this.whatTakesTheTap(event.target, holder) === holder) return
            longPress = {
                x: event.clientX,
                y: event.clientY,
                id: event.pointerId,
                // A little shorter than a hold's own default, so the two are not one gesture apart.
                timer: setTimeout(() => {
                    longPress = { ...longPress, timer: null, shown: true }
                    swallow = true
                    show(target)
                }, 500),
            }
        })
        within.addEventListener('pointermove', (event) => {
            if (!longPress || longPress.shown || event.pointerId !== longPress.id) return
            if (Math.hypot(event.clientX - longPress.x, event.clientY - longPress.y) > 10) letGo()
        })
        within.addEventListener('pointerup', () => { if (longPress && !longPress.shown) letGo() })
        within.addEventListener('pointercancel', () => { if (longPress && !longPress.shown) letGo() })
        // In the capture phase, so the button or the pressable div under the finger never sees it.
        within.addEventListener('click', (event) => {
            if (!swallow) return
            swallow = false
            event.preventDefault()
            event.stopImmediatePropagation()
        }, true)
        within.addEventListener('contextmenu', (event) => {
            if (!longPress) return
            // Where the text can be edited, the phone's own menu to select and copy it is wanted.
            const el = event.target
            if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable)) return
            event.preventDefault()
        }, true)
        // Anything that moves what is on screen leaves the popup pointing at nothing.
        window.addEventListener('scroll', hide, { passive: true })
        if (this._touchHidesHoverText) return
        this._touchHidesHoverText = true
        // The next touch anywhere puts a long press's popup away, and does what it would anyway.
        // Ahead of everything, which is also where it is told what kind of pointer comes next.
        document.addEventListener('pointerdown', (event) => {
            this._lastPointer = event.pointerType || 'mouse'
            if (event.pointerType !== 'mouse') hide()
        }, true)
    }

    // Apply conservative default styles for fields (string/number/text/date/timestamp/bool/checkbox)
    // without overriding explicit parameters. This mainly ensures labels/values are readable
    // and laid out consistently even when no styling parameters are provided.
    applyFieldDefaultStyles(container, node) {
        try {
            const params = node?.parameters || {}
            const hasExplicitFont = params['font-color'] !== undefined || params['font-size'] !== undefined

            // Where the label sits relative to the value.
            //
            // Alternating with the nesting, the way a div's layout does: above the value inside
            // a horizontal row, beside it inside a vertical column. The resolver works it out -
            // same calculation as a container's, same `layout` parameter to override it - and
            // leaves the answer under `_label_layout`.
            //
            // Only when there is a label to place. A field written `label=""` renders the value
            // alone, and making its container a flex row would change how that value sizes for
            // no reason at all.
            const label = container.querySelector('label')

            // What this field says when the mouse rests on it, settled now, while the label is
            // still there to read it from. A table takes the label out of every cell once the
            // fields are built - the heading names the column - so asking later would find
            // nothing, and that is the very case this is for.
            const saying = this.hoverTextFor(node, label)
            if (saying) container.dataset.hoverText = saying
            // The field the text belongs to, whose vocabulary draws a `<#key>` in it.
            container._hoverNode = node

            if (label && this.labelsAreHidden(node)) {
                // Hidden, not left out. The text is still the only place this field says what
                // it is, and something will want to read it - a heading above the column, or
                // the popup that appears when the mouse rests here. Taking it out of the page
                // would mean putting it back from somewhere else.
                //
                // A checkbox sits inside its own label, so that clicking the words toggles it.
                // Hiding the label around it would hide the box as well; it moves out first
                // and loses that affordance, which is the price of not showing the words.
                const inside = label.querySelector('input')
                if (inside) container.insertBefore(inside, label)
                label.classList.add('label-hidden')
                label.style.display = 'none'
            } else if (label) {
                const beside = this.getParameterValue(node, '_label_layout') === 'horizontal'
                container.classList.add(beside ? 'label-beside' : 'label-above')
                // Inline, because these are inline already and an inline style wins: leaving
                // the stylesheet to say it would be overruled by the line below.
                if (!label.style.marginBottom) label.style.marginBottom = beside ? '0' : '4px'
                if (!label.style.display) label.style.display = beside ? 'inline-block' : 'block'
            }

            // Value element defaults
            const valueEl = container.querySelector('.field-value') || container.querySelector('.text-content')
            if (valueEl) {
                // Avoid collapsing to 0 height when empty
                if (!valueEl.style.minHeight) {
                    valueEl.style.minHeight = this.constructor.VALUE_MIN_HEIGHT
                    valueEl.dataset.minHeightIsDefault = '1'
                }

                // What the value's own box is padded by, where the document says so.
                //
                // `padding` on a field styles the container around the value, not the box the
                // text sits in - and that box carries `padding: 6px 8px` from the stylesheet.
                // Two fields stacked in a column therefore keep twelve pixels between their
                // lines, six under one and six over the next, with nothing able to say
                // otherwise. A name with a smaller sub-name beneath it wants those two sides
                // closed and the sides kept, which is a sentence only the document can say.
                //
                // Any CSS padding will do - `0`, `0 8px`, `2px 8px 0`.
                const padding = this.getParameterValue(node, 'value-padding')
                if (padding !== undefined && padding !== null && String(padding) !== '') {
                    valueEl.style.padding = String(padding)
                }
                // Keep inline-block so borders/padding wrap text nicely - except where the
                // value is meant to line up under its heading. An inline-block is only as wide
                // as its digits and sits at the left of the field, so `text-align` has nothing
                // to move: the heading went to the right edge and the figure stayed at the
                // left, which reads as every heading belonging to the column after it.
                //
                // Set here rather than in the stylesheet because this is an inline style, and
                // an inline style wins.
                if (!valueEl.style.display) {
                    const linesUpUnderItsHeading = container.classList.contains('number-field')
                    valueEl.style.display = linesUpUnderItsHeading ? 'block' : 'inline-block'
                }
                // Inherit typography unless explicitly overridden later
                if (!hasExplicitFont) {
                    valueEl.style.color = 'inherit'
                    valueEl.style.fontSize = 'inherit'
                }
            }

            // Container baseline padding only if nothing else is set; layout/margin handled elsewhere
            const hasExplicitPadding = params.padding !== undefined ||
                params['padding-top'] !== undefined || params['padding-bottom'] !== undefined ||
                params['padding-left'] !== undefined || params['padding-right'] !== undefined
            if (!hasExplicitPadding) {
                if (!container.style.padding) {
                    container.style.padding = this.constructor.FIELD_PADDING
                    container.dataset.paddingIsDefault = '1'
                }
            }
        } catch (_) { /* no-op */ }
    }

    applyMarginStyles(element, node) {
        if (!node || !node.parameters) return
        const get = (k) => this.getParameterValue(node, k)
        const setSize = (prop, val) => {
            if (val === null || val === undefined) return
            if (typeof val === 'object' || typeof val === 'number') {
                element.style[prop] = this.convertCssSizeValue(val)
            } else {
                element.style[prop] = String(val)
            }
        }
        // Shorthand margin (can be a CSS string like "8px 4px")
        const m = get('margin')
        if (m !== null && m !== undefined) {
            if (typeof m === 'string') {
                element.style.margin = m
            } else {
                element.style.margin = this.convertCssSizeValue(m)
            }
        }
        // Side-specific margins override shorthand
        setSize('marginTop', get('margin-top'))
        setSize('marginBottom', get('margin-bottom'))
        setSize('marginLeft', get('margin-left'))
        setSize('marginRight', get('margin-right'))
    }

    convertColorValue(colorParam) {
        // Handle different color value types from the Rust backend
        if (typeof colorParam === 'string') {
            // Support 8-digit hex (#RRGGBBAA) by converting to rgba() for wider compatibility
            const hex = colorParam.trim()
            const m = /^#([0-9a-fA-F]{8})$/.exec(hex)
            if (m) {
                const h = m[1]
                const r = parseInt(h.slice(0, 2), 16)
                const g = parseInt(h.slice(2, 4), 16)
                const b = parseInt(h.slice(4, 6), 16)
                const a = parseInt(h.slice(6, 8), 16) / 255
                return `rgba(${r}, ${g}, ${b}, ${a})`
            }
            return colorParam // Legacy string colors
        }
        
        if (typeof colorParam === 'object' && colorParam !== null) {
            // Wrapped enum variant: { Color: { ... } }
            if (colorParam.Color) {
                const color = colorParam.Color
                if (color.Hex) return color.Hex
                if (color.Named) return color.Named
                if (color.Rgb) {
                    const [r, g, b] = color.Rgb
                    const r255 = Math.round(r * 255)
                    const g255 = Math.round(g * 255)
                    const b255 = Math.round(b * 255)
                    return `rgb(${r255}, ${g255}, ${b255})`
                }
            }
            // Unwrapped inner variant: { Hex: "#..." } | { Named: "blue" } | { Rgb: [r,g,b] }
            if (colorParam.Hex) return colorParam.Hex
            if (colorParam.Named) return colorParam.Named
            if (colorParam.Rgb) {
                const [r, g, b] = colorParam.Rgb
                const r255 = Math.round(r * 255)
                const g255 = Math.round(g * 255)
                const b255 = Math.round(b * 255)
                return `rgb(${r255}, ${g255}, ${b255})`
            }
        }
        
        return colorParam // Fallback
    }

    convertCssSizeValue(sizeParam) {
        // Handle different CSS size value types from the Rust backend
        // A unit variant comes as its bare name, "Auto" or "FitContent", wrapped or not.
        const unitVariants = { Auto: 'auto', FitContent: 'fit-content' }
        // A size without a unit is in pixels: `width=150` comes as { Integer: 150 }, or as 150
        // once read through `getParameterValue`, and a bare number is no CSS length.
        const bare = (typeof sizeParam === 'object' && sizeParam !== null)
            ? (sizeParam.Integer ?? sizeParam.Float) : sizeParam
        if (typeof bare === 'number' && Number.isFinite(bare)) return `${bare}px`
        // A quoted size - `border-radius="0 50%"`, `width="calc(100% - 8px)"` - comes tagged as
        // `{ String: ... }`, and is CSS as written. Handed on as the object, the browser threw
        // the style away.
        if (typeof sizeParam === 'object' && sizeParam !== null && typeof sizeParam.String === 'string') {
            return unitVariants[sizeParam.String] || sizeParam.String
        }
        if (typeof sizeParam === 'string') {
            return unitVariants[sizeParam] || sizeParam // Legacy string sizes
        }

        if (typeof sizeParam === 'object' && sizeParam !== null) {
            if (typeof sizeParam.CssSize === 'string') return unitVariants[sizeParam.CssSize] || sizeParam.CssSize
            // Wrapped enum variant: { CssSize: { ... } }
            if (sizeParam.CssSize) {
                const size = sizeParam.CssSize
                if (size.Pixels !== undefined) return `${size.Pixels}px`
                if (size.Percentage !== undefined) return `${size.Percentage}%`
                if (size.Em !== undefined) return `${size.Em}em`
                if (size.Rem !== undefined) return `${size.Rem}rem`
                if (size.ViewportWidth !== undefined) return `${size.ViewportWidth}vw`
                if (size.ViewportHeight !== undefined) return `${size.ViewportHeight}vh`
                if (size.Auto !== undefined) return 'auto'
                if (size.FitContent !== undefined) return 'fit-content'
                if (size.Fraction !== undefined) return `${size.Fraction}fr`
            }
            // Unwrapped inner variant: { Pixels: n } | { Percentage: n } | ...
            if (sizeParam.Pixels !== undefined) return `${sizeParam.Pixels}px`
            if (sizeParam.Percentage !== undefined) return `${sizeParam.Percentage}%`
            if (sizeParam.Em !== undefined) return `${sizeParam.Em}em`
            if (sizeParam.Rem !== undefined) return `${sizeParam.Rem}rem`
            if (sizeParam.ViewportWidth !== undefined) return `${sizeParam.ViewportWidth}vw`
            if (sizeParam.ViewportHeight !== undefined) return `${sizeParam.ViewportHeight}vh`
            if (sizeParam.Auto !== undefined) return 'auto'
            if (sizeParam.FitContent !== undefined) return 'fit-content'
            if (sizeParam.Fraction !== undefined) return `${sizeParam.Fraction}fr`
        }
        
        return sizeParam // Fallback
    }

    /** A stated overflow as the CSS keyword it names, or nothing for anything else. */
    overflowValue(node, name) {
        let v = this.getParameterValue(node, name)
        if (v && typeof v === 'object') v = v.CssSize !== undefined ? v.CssSize : v.String
        if (typeof v !== 'string') return null
        v = v.trim().toLowerCase()
        return /^(visible|hidden|clip|scroll|auto)$/.test(v) ? v : null
    }

    convertBorderStyleValue(borderParam) {
        // Handle different border style value types from the Rust backend
        if (typeof borderParam === 'string') {
            // Accept common keywords; normalize 'none' to CSS none
            if (borderParam.toLowerCase() === 'none') return 'none'
            if (borderParam.toLowerCase() === 'default') return ''
            return borderParam // Legacy string borders
        }
        
        if (typeof borderParam === 'object' && borderParam !== null) {
            if (borderParam.BorderStyle) {
                const style = borderParam.BorderStyle
                if (style === 'None') return 'none'
                if (style === 'Default') return '' // Use default browser styling
                if (style.Solid) {
                    const [thickness, color] = style.Solid
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} solid ${colorStr}`
                }
                if (style.Dashed) {
                    const [thickness, color] = style.Dashed
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} dashed ${colorStr}`
                }
                if (style.Dotted) {
                    const [thickness, color] = style.Dotted
                    const thicknessStr = this.convertCssSizeValue({CssSize: thickness})
                    const colorStr = this.convertColorValue({Color: color})
                    return `${thicknessStr} dotted ${colorStr}`
                }
            }
        }
        
        return borderParam // Fallback
    }

    isBorderNone(borderParam) {
        if (borderParam === undefined || borderParam === null) return false
        if (typeof borderParam === 'string') return borderParam.toLowerCase() === 'none'
        if (typeof borderParam === 'object') {
            // Wrapped enum
            if (borderParam.BorderStyle) {
                const style = borderParam.BorderStyle
                if (style === 'None') return true
                // Unwrapped spellings sometimes serialize as { None: null }
                if (style.None !== undefined) return true
            }
            // Alternative shape: { BorderStyle: { None: null } }
            if (borderParam.None !== undefined) return true
        }
        return false
    }
}
