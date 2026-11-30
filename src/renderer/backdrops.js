import {
    COLOR_VALUE, BACKDROP_MOTIONS, SPARKLE_COUNT, SPARKLE_MOST, iconTurnOrigin, iconParts,
    backdropIconText, sparkleSources, sparkleSignature, paintable
} from './shared.js'

// Backdrops: their layers, motion and sparkles.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class BackdropMethods {
    /**
     * A theme's `backdrop` as a CSS `background-image` list: each layer in the order written, the
     * first drawn on top, as CSS draws a list of backgrounds. A layer of a kind the page does not
     * draw - `none`, to hide one handed down, or one yet to come - is left out, and a backdrop
     * with nothing left is `none`. See `backdropLayers` for the sizes and places that go with it.
     */
    backdropCss(backdrop, textColour = null) {
        return this.backdropLayers(backdrop, textColour).image
    }

    /**
     * A theme's `backdrop` as the CSS background lists it is painted with - `image`, and `size`,
     * `position` and `repeat` beside it, one item for each layer drawn - and `waiting`, the icons
     * still on their way, which are left out until they come.
     *
     * A `gradient` goes from `from` to `to` along `angle` (degrees, 180 top to bottom). The blend
     * is centred on `center`, a place along that direction, and is as wide as `sharpness` leaves
     * it: 0% across the whole length, 100% a hard edge. It covers the box as a background does.
     *
     * An `icon` draws `source` - what `<icon=...>` takes: a library icon, or an SVG beside the
     * document - once, in `colour` (the text's where it says none; an SVG of the document's keeps
     * its own colours unless given one), at `opacity`, `size` high (of the box's height; larger is
     * cropped by the box) and at `position`, a CSS background position.
     *
     * A `text` draws the words `text` says on one line, as an icon is drawn: in `colour`, at
     * `opacity`, the line `size` high (`1em`, the box's own letters' size) and at `position`;
     * `weight` makes it bold.
     *
     * `layers` is the same, one entry for each layer drawn, with its `name`, its `motion` - one of
     * `BACKDROP_MOTIONS`, or null for a still one - and `period`, in seconds, and for a gradient
     * what it is made of, so that `drawBackdropMotion` can draw it again in a box of its own.
     */
    backdropLayers(backdrop, textColour = null) {
        const lists = { image: [], size: [], position: [], repeat: [] }
        const layers = []
        const waiting = []
        const number = (node, otherwise) => {
            const said = parseFloat(this.contextValue(node))
            return Number.isFinite(said) ? said : otherwise
        }
        for (const layer of backdrop.children || []) {
            if (!layer?.name || layer.name.startsWith('_')) continue
            const key = (name) => (layer.children || []).find((k) => k?.name === name)
            const kind = this.contextValue(key('kind'))
            const motionSaid = String(this.contextValue(key('motion')) ?? '').trim()
            const motion = Object.hasOwn(BACKDROP_MOTIONS, motionSaid) ? motionSaid : null
            const periodSaid = /^(\d+(?:\.\d+)?)(ms|s)?$/.exec(String(this.contextValue(key('period')) ?? '').trim())
            const seconds = periodSaid ? parseFloat(periodSaid[1]) / (periodSaid[2] === 'ms' ? 1000 : 1) : 0
            const period = seconds > 0 ? seconds : (BACKDROP_MOTIONS[motion] || 0)
            const drawn = () => layers.push({
                name: layer.name, motion, period, gradient: null,
                image: lists.image.at(-1), size: lists.size.at(-1),
                position: lists.position.at(-1), repeat: lists.repeat.at(-1),
            })
            if (kind !== 'gradient' && kind !== 'icon' && kind !== 'text') continue
            const opacitySaid = String(this.contextValue(key('opacity')) ?? '').trim()
            let opacity = parseFloat(opacitySaid)
            if (opacitySaid.endsWith('%')) opacity /= 100
            opacity = Number.isFinite(opacity) ? Math.max(0, Math.min(1, opacity)) : 1
            // A bare number is a share of the box's height; anything else must be one CSS
            // length, and a place only words and lengths, so nothing can reach the other layers.
            const sizeOf = (otherwise) => {
                const said = String(this.contextValue(key('size')) ?? otherwise).trim()
                return /^\d+(\.\d+)?$/.test(said) ? `${said}%`
                    : /^\d+(\.\d+)?(%|px|em|rem|vh|vw|vmin|vmax)$/.test(said) ? said : otherwise
            }
            // Words, lengths and `calc()` of them: no comma, quote or `url`, which could reach
            // the other layers.
            const placeOf = () => {
                const said = String(this.contextValue(key('position')) ?? '').trim()
                return /^[a-z0-9.%\s()+*/-]+$/i.test(said) && !/url/i.test(said) ? said : 'center'
            }
            // How wide an icon is stretched, as `size` is read but a share of the box's width; null
            // where it says none, or nothing the page reads, and the icon keeps its shape.
            const widthOf = () => {
                const said = String(this.contextValue(key('width')) ?? '').trim()
                return /^\d+(\.\d+)?$/.test(said) ? `${said}%`
                    : /^\d+(\.\d+)?(%|px|em|rem|vh|vw|vmin|vmax)$/.test(said) ? said : null
            }
            if (kind === 'gradient') {
                const from = this.contextValue(key('from'))
                const to = this.contextValue(key('to'))
                if (from === null || to === null) continue
                const gradient = {
                    from, to,
                    angle: number(key('angle'), 180),
                    center: number(key('center'), 50),
                    width: 100 - Math.max(0, Math.min(100, number(key('sharpness'), 0))),
                }
                lists.image.push(this.gradientImage(gradient))
                // Given a `size`, the gradient fills a box that high (and `width` wide, or as
                // wide as high) at `position`, and keeps that size whatever the box it is
                // painted on grows to; without one it fills the whole box.
                const size = key('size') ? sizeOf(null) : null
                if (size) {
                    lists.size.push(`${widthOf() ?? size} ${size}`)
                    lists.position.push(placeOf())
                    lists.repeat.push('no-repeat')
                } else {
                    lists.size.push('auto')
                    lists.position.push('0% 0%')
                    lists.repeat.push('repeat')
                }
                drawn()
                layers.at(-1).gradient = gradient
                layers.at(-1).sized = Boolean(size)
                continue
            }
            const paint = (svg, size, width = null) => {
                const position = placeOf()
                lists.image.push(`url("data:image/svg+xml,${encodeURIComponent(svg)}")`)
                lists.size.push(`${width ?? 'auto'} ${size}`)
                lists.position.push(position)
                lists.repeat.push('no-repeat')
                drawn()
                if (motion === 'turn') layers.at(-1).origin = iconTurnOrigin(position, size, width)
            }
            if (kind === 'text') {
                // Words have no copies to scatter, so a sparkle draws nothing, as it does still.
                if (motion === 'sparkle') continue
                const colour = paintable(this.contextValue(key('color') || key('colour'))) ?? paintable(textColour)
                const svg = this.backdropTextSvg(this.contextValue(key('text')), colour, opacity,
                    this.contextValue(key('weight')))
                if (svg) paint(svg, sizeOf('1em'))
            } else {
                const colourOf = (parts) => {
                    const said = paintable(this.contextValue(key('color') || key('colour')) ?? parts.color)
                    return said ?? (parts.key ? paintable(textColour) : null)
                }
                if (motion === 'sparkle') {
                    // Drawn only as it moves, by `drawBackdropMotion`: still, there is nothing of
                    // it to paint, as its copies are where and while they show.
                    const sources = sparkleSources(this.contextValue(key('source')))
                    if (sources instanceof Promise) {
                        waiting.push(sources)
                        continue
                    }
                    const images = []
                    for (const source of sources) {
                        const parts = iconParts(source)
                        if (!parts.key && !parts.file) continue
                        const text = this.drawingHere(() => backdropIconText(parts))
                        if (text instanceof Promise) {
                            waiting.push(text)
                            continue
                        }
                        const svg = text && this.backdropIconSvg(text, colourOf(parts), opacity)
                        if (svg) images.push(`url("data:image/svg+xml,${encodeURIComponent(svg)}")`)
                    }
                    if (!images.length) continue
                    const count = Math.round(number(key('count'), SPARKLE_COUNT))
                    layers.push({
                        name: layer.name, motion, period, gradient: null,
                        sparkle: { images, count: Math.max(0, Math.min(SPARKLE_MOST, count)), size: sizeOf('5%') },
                    })
                    continue
                }
                const parts = iconParts(this.contextValue(key('source')))
                if (!parts.key && !parts.file) continue
                const text = this.drawingHere(() => backdropIconText(parts))
                if (text instanceof Promise) {
                    waiting.push(text)
                    continue
                }
                if (!text) continue
                const width = widthOf()
                const svg = this.backdropIconSvg(text, colourOf(parts), opacity, width !== null)
                if (!svg) continue
                paint(svg, sizeOf('100%'), width)
            }
        }
        if (!lists.image.length) return { image: 'none', size: 'auto', position: '0% 0%', repeat: 'repeat', layers, waiting }
        return {
            image: lists.image.join(', '),
            size: lists.size.join(', '),
            position: lists.position.join(', '),
            repeat: lists.repeat.join(', '),
            layers,
            waiting,
        }
    }

    /**
     * A backdrop's gradient as CSS. `scale` is how many times larger than the gradient the box it
     * is painted in is: the blend is drawn that much shorter, about the middle, so that it looks
     * the same and the box has room to move.
     */
    gradientImage(gradient, scale = 1) {
        const round = (n) => Math.round(n * 100) / 100
        const at = (place) => round(50 + (place - 50) / scale)
        const { from, to, angle, center, width } = gradient
        return `linear-gradient(${round(angle)}deg, ${from} ${at(center - width / 2)}%, ${to} ${at(center + width / 2)}%)`
    }

    /**
     * Where a layer of a theme's backdrop moves on its own (`motion`), the whole backdrop is drawn
     * in boxes of its own, one for each layer, inside a holder behind what the element shows: an
     * animation of a variable inside `--ov-backdrop` would restyle everything under the theme on
     * every frame, since a variable's `var()`s are filled in where it is said and then inherited.
     * The boxes only turn, move and fade (`rotate`, `translate`, `opacity`), which the browser
     * does without restyling or repainting. A gradient that turns or drifts is drawn in a square
     * as wide as the box's diagonal - larger for a drift - so that no edge of it ever shows.
     *
     * `element` is the one the theme was written on: the page's root, painted by the body, or a
     * container that paints a backdrop of its own. Drawn again, the boxes are kept, so a redraw
     * does not start them over; where nothing moves - or motion is not wanted there - the holder
     * goes and the backdrop is painted as a background again.
     */
    drawBackdropMotion(element) {
        if (!element || typeof document === 'undefined') return
        const root = element === document.documentElement
        const painter = root ? document.body : element
        if (!painter) return
        const layers = (root || element.classList.contains('ov-themed-backdrop')) ? (element._ovBackdropLayers || []) : []
        const moving = layers.some((layer) => layer.motion) && this.motionWanted(element)
        let holder = Array.from(painter.children).find((child) => child.classList.contains('ov-backdrop-motion'))
        painter.classList.toggle('ov-backdrop-moving', moving)
        if (!moving) {
            if (holder) holder.remove()
            if (painter.dataset.ovBackdropPlaced) {
                painter.style.position = ''
                delete painter.dataset.ovBackdropPlaced
            }
            return
        }
        if (!holder) {
            holder = document.createElement('div')
            holder.className = 'ov-backdrop-motion'
            holder.setAttribute('aria-hidden', 'true')
            painter.appendChild(holder)
        }
        // A container is given its holder before its children are drawn into it; it goes after
        // them once they are, so that the rules for a container's first child still find theirs.
        queueMicrotask(() => {
            if (holder.parentElement === painter && painter.lastElementChild !== holder) painter.appendChild(holder)
        })
        // The holder is placed over the element's box, which needs it to be placed itself.
        if (!root && !painter.dataset.ovBackdropPlaced) {
            const position = typeof getComputedStyle === 'function' ? getComputedStyle(painter).position : ''
            if (!position || position === 'static') {
                painter.style.position = 'relative'
                painter.dataset.ovBackdropPlaced = '1'
            }
        }
        const kept = new Map(Array.from(holder.children).map((box) => [box.dataset.layer, box]))
        // Last in the holder is drawn on top, as the first of a background list is.
        layers.slice().reverse().forEach((layer, index) => {
            let box = kept.get(layer.name)
            kept.delete(layer.name)
            if (!box) {
                box = document.createElement('div')
                box.dataset.layer = layer.name
            }
            if (layer.sparkle) {
                this.drawSparkles(box, layer)
                if (holder.children[index] !== box) holder.insertBefore(box, holder.children[index] || null)
                return
            }
            const square = layer.gradient && !layer.sized && (layer.motion === 'turn' || layer.motion === 'drift')
            const scale = layer.motion === 'drift' ? 1.5 : 1
            const className = ['ov-backdrop-layer', square ? 'ov-backdrop-square' : '',
                layer.motion ? `ov-backdrop-${layer.motion}` : ''].filter(Boolean).join(' ')
            if (box.className !== className) box.className = className
            const style = box.style
            style.backgroundImage = square ? this.gradientImage(layer.gradient, scale) : layer.image
            style.backgroundSize = square ? 'auto' : layer.size
            style.backgroundPosition = square ? 'center' : layer.position
            style.backgroundRepeat = square ? 'no-repeat' : layer.repeat
            style.setProperty('--ov-backdrop-scale', String(scale))
            style.setProperty('--ov-backdrop-period', `${layer.period || 1}s`)
            // An icon turns on its own middle; a gradient, drawn in a square, on the box's.
            style.transformOrigin = layer.origin || ''
            if (layer.motion === 'drift') {
                // Back and forth along the gradient, a quarter of the box's diagonal each way -
                // a share of the square's side, which is what `translate` takes a share of; an
                // icon from side to side.
                const reach = layer.gradient ? 25 / scale : 8
                const radians = (layer.gradient ? layer.gradient.angle : 90) * Math.PI / 180
                const round = (n) => Math.round(n * 100) / 100
                style.setProperty('--ov-backdrop-drift-x', `${round(Math.sin(radians) * reach)}%`)
                style.setProperty('--ov-backdrop-drift-y', `${round(-Math.cos(radians) * reach)}%`)
            }
            if (holder.children[index] !== box) holder.insertBefore(box, holder.children[index] || null)
        })
        for (const box of kept.values()) box.remove()
    }

    /**
     * A `sparkle` layer's box: `count` copies of its icons, each at a place and of an icon picked
     * at random, fading in and out over the layer's period, each at its own time. A copy is placed
     * anew each time it has faded out, so the sparkles wander over the box. Drawn again with the
     * same icons, count and size, the copies are kept as they are, so a redraw does not start them
     * over.
     */
    drawSparkles(box, layer) {
        const { images, count, size } = layer.sparkle
        const signature = sparkleSignature([layer])
        box.className = 'ov-backdrop-layer ov-backdrop-sparkles'
        box.style.setProperty('--ov-backdrop-period', `${layer.period || 1}s`)
        if (box.dataset.sparkle === signature) return
        box.dataset.sparkle = signature
        box.textContent = ''
        // A share of the box is a share of its height, as an icon layer's `size` is.
        box.style.setProperty('--ov-sparkle-side', size.endsWith('%') ? `${parseFloat(size)}cqh` : size)
        const place = (copy) => {
            copy.style.backgroundImage = images[Math.floor(Math.random() * images.length)]
            copy.style.left = `${(Math.random() * 100).toFixed(2)}%`
            copy.style.top = `${(Math.random() * 100).toFixed(2)}%`
        }
        for (let i = 0; i < count; i++) {
            const copy = document.createElement('i')
            // Started part way through, each at its own place in the round, so that they do not
            // all come in together the moment the page is drawn.
            copy.style.animationDelay = `${(-Math.random() * (layer.period || 1)).toFixed(2)}s`
            place(copy)
            copy.addEventListener('animationiteration', () => place(copy))
            box.appendChild(copy)
        }
    }

    /**
     * An icon's SVG as a backdrop draws it: what it paints in `currentColor` in `colour` - an
     * image has no text colour of its own - and the whole at `opacity`; `stretched`, made to fill
     * whatever box it is drawn in rather than keep its shape. Null for text that is no SVG, or a
     * colour the page does not accept.
     */
    backdropIconSvg(text, colour, opacity, stretched = false) {
        const paint = colour === null || colour === undefined ? null : String(colour).trim()
        if (paint !== null && !new RegExp(`^${COLOR_VALUE}$`).test(paint)) return null
        if (typeof DOMParser === 'undefined' || typeof XMLSerializer === 'undefined') return null
        const parsed = new DOMParser().parseFromString(text, 'image/svg+xml')
        const svg = parsed.documentElement
        if (!svg || svg.localName !== 'svg' || parsed.getElementsByTagName('parsererror').length) return null
        if (paint) {
            for (const el of [svg, ...svg.querySelectorAll('*')]) {
                for (const attr of ['fill', 'stroke', 'color']) {
                    if (el.getAttribute(attr) === 'currentColor') el.setAttribute(attr, paint)
                }
            }
        }
        if (opacity < 1) svg.setAttribute('opacity', String(opacity))
        if (stretched) {
            svg.setAttribute('preserveAspectRatio', 'none')
            // Drawn out one way only, a line icon's strokes would thicken along that way; they
            // keep one width instead, so a stretched icon still looks drawn with one pen.
            for (const el of svg.querySelectorAll('path, line, polyline, polygon, rect, circle, ellipse')) {
                el.setAttribute('vector-effect', 'non-scaling-stroke')
            }
        }
        return new XMLSerializer().serializeToString(svg)
    }

    /**
     * Words as a backdrop draws them: one line of `text` in `colour` at `opacity`, `weight` bold or
     * a number, in an SVG as wide as the line, so that sized by its height it keeps its letters'
     * proportions. Null for no words, or a colour the page does not accept.
     */
    backdropTextSvg(text, colour, opacity, weight) {
        const words = String(text ?? '').replace(/\s+/g, ' ').trim()
        if (!words) return null
        const paint = colour === null || colour === undefined ? 'currentColor' : String(colour).trim()
        if (paint !== 'currentColor' && !new RegExp(`^${COLOR_VALUE}$`).test(paint)) return null
        const weightSaid = String(weight ?? '').trim()
        const bold = /^(bold|bolder|[1-9]00)$/.test(weightSaid) ? weightSaid : 'normal'
        // Measured where the page can, at the font the SVG names; else about how wide such
        // letters are, which only leaves a little room at the end.
        const font = 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif'
        const SIZE = 100
        let width = words.length * SIZE * 0.6
        if (typeof OffscreenCanvas !== 'undefined') {
            const measure = new OffscreenCanvas(1, 1).getContext('2d')
            if (measure) {
                measure.font = `${bold} ${SIZE}px ${font}`
                width = measure.measureText(words).width
            }
        }
        width = Math.ceil(width) + 4
        const escape = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;').replace(/'/g, '&apos;')
        const fade = opacity < 1 ? ` opacity="${opacity}"` : ''
        return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${SIZE * 1.25}"${fade}>` +
            `<text x="2" y="${SIZE}" font-size="${SIZE}" font-weight="${bold}" font-family="${escape(font)}" ` +
            `fill="${escape(paint)}">${escape(words)}</text></svg>`
    }

    /**
     * Writes a theme's `backdrop` as `<prefix>backdrop` and the lists painted with it, `-size`,
     * `-position` and `-repeat`. An icon still on its way is drawn once it comes, and a container
     * it gives a backdrop of its own is then painted with it.
     */
    writeBackdrop(element, backdrop, prefix, theme) {
        // A text colour that only hands on another, as `inherit` does, is no colour inside an
        // image, so the one it hands on is looked for further up.
        const said = this.contextValue((theme?.children || []).find((k) => k?.name === 'text'))
        let textColour = paintable(said) || paintable(element.style.getPropertyValue('--ov-text'))
        for (let at = element.parentElement; !textColour && at; at = at.parentElement) {
            textColour = paintable(at.style && at.style.getPropertyValue('--ov-text'))
        }
        textColour = textColour ||
            (document.body && typeof getComputedStyle === 'function' ? getComputedStyle(document.body).color : null) || null
        const layers = this.backdropLayers(backdrop, textColour)
        element.style.setProperty(`${prefix}backdrop`, layers.image)
        element.style.setProperty(`${prefix}backdrop-size`, layers.size)
        element.style.setProperty(`${prefix}backdrop-position`, layers.position)
        element.style.setProperty(`${prefix}backdrop-repeat`, layers.repeat)
        // A sparkle paints nothing into the lists above, so what it is is said beside them: a
        // container whose backdrop differs from the one around it only by a sparkle still has
        // a backdrop of its own.
        element.style.setProperty(`${prefix}backdrop-sparkle`, sparkleSignature(layers.layers))
        if (prefix === '--ov-') element._ovBackdropLayers = layers.layers
        if (!layers.waiting.length) return
        Promise.all(layers.waiting).then(() => {
            if (!element.isConnected) return
            this.writeBackdrop(element, backdrop, prefix, theme)
            if (prefix !== '--ov-') return
            if (element === this.styleTop()) return this.drawBackdropMotion(element)
            const own = this.ownBackdrop(element)
            element.classList.toggle('ov-themed-backdrop', own)
            if (own) element.classList.add('ov-themed-background')
            this.drawBackdropMotion(element)
        })
    }
}
