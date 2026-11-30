import {
    MOTIONS_ONCE, MOTIONS_LOOPING, EASED_PROPERTIES, easeDuration, easedValues, HOLD_STYLES,
    HOLD_DOTS, BURST_DOTS
} from './shared.js'

// Motion and easing of a node, and the fill of a hold.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class MotionMethods {
    /** Whether motion is wanted where this element is: the theme's `motion`, and the system's. */
    motionWanted(element) {
        if (this.themeAt(element, 'motion') === 'none') return false
        try {
            if (typeof window !== 'undefined' && window.matchMedia &&
                window.matchMedia('(prefers-reduced-motion: reduce)').matches) return false
        } catch (_) { /* a page without media queries moves */ }
        return true
    }

    /**
     * A node's `motion=`, a named motion. A looping one (`pulse`) is drawn for as long as the value
     * names it. One played once (`pop`, `shake`, `fade`, `burst`) plays when the worked-out value
     * changes to it - never because the node was drawn again, which an unrelated press does to
     * whole containers: the value last seen is remembered by the document and the node's address,
     * across every redraw. An address seen for the first time plays nothing, so opening a document
     * does not play every motion in it. `name:<anything>` is the motion `name`, the rest only there
     * to give a new value, so that the same motion can be played again.
     */
    applyMotion(element, node, path) {
        if (!element || !element.classList || !node?.parameters || node.parameters.motion === undefined) return
        // A formula not worked out yet says nothing - not even that the motion has changed.
        if (this.parameterHasFormula(node, 'motion') && node.parameters._computed_motion === undefined) return
        const said = String(this.getParameterValue(node, 'motion') ?? '').trim()
        const name = said.split(':')[0].trim().toLowerCase()
        if (!this._motionsSeen) this._motionsSeen = new Map()
        const file = (typeof window !== 'undefined' && this.app && this.app.currentFile) || ''
        const key = `${file}\n${JSON.stringify(Array.isArray(path) ? path : [])}`
        const seen = this._motionsSeen.has(key)
        const before = this._motionsSeen.get(key)
        this._motionsSeen.set(key, said)

        for (const way of MOTIONS_LOOPING) element.classList.toggle(`ov-motion-${way}`, way === name)
        if (!MOTIONS_ONCE.includes(name) || !seen || before === said) return
        // Whether motion is wanted is known only once the element is in the page, under its theme.
        queueMicrotask(() => {
            if (!element.isConnected || !this.motionWanted(element)) return
            this.playMotionOnce(element, name)
        })
    }

    /**
     * A node's `ease=`, a duration: whenever its colours, shadow or opacity change, they ease from
     * what was drawn before to what is drawn now. A redraw puts a new element in place of the old
     * one, so a CSS transition has nothing to start from; the values last drawn are remembered by
     * the document and the node's address instead, as `motion` remembers its own. Where the old
     * element is still easing, it is still in the page while its replacement is drawn, and the new
     * element starts from where the old one had got to. An address seen for the first time eases
     * nothing, so opening a document does not animate.
     */
    applyEase(element, node, path) {
        if (!element || !node?.parameters || node.parameters.ease === undefined) return
        if (this.parameterHasFormula(node, 'ease') && node.parameters._computed_ease === undefined) return
        const duration = easeDuration(this.getParameterValue(node, 'ease'))
        if (!this._easesSeen) this._easesSeen = new Map()
        const file = (typeof window !== 'undefined' && this.app && this.app.currentFile) || ''
        const key = `${file}\n${JSON.stringify(Array.isArray(path) ? path : [])}`
        const seen = this._easesSeen.get(key)
        let from = seen ? seen.values : null
        // Read now, while an old element still easing is in the page: once it is replaced, where
        // its easing had got to is lost. One not easing is where it was last drawn, and is not read,
        // which on a board of hundreds of cells would work out the style of each.
        if (seen && seen.animation && seen.animation.playState === 'running' && seen.element.isConnected) {
            try { from = easedValues(seen.element) } catch (_) { /* the values last drawn will do */ }
        }
        const entry = { element, values: from, animation: null }
        this._easesSeen.set(key, entry)
        queueMicrotask(() => {
            if (this._easesSeen.get(key) !== entry || !element.isConnected) return
            // An element patched in place may still be easing towards its old value; what it is
            // drawn as now is read without that easing.
            if (seen && seen.animation && seen.element === element) seen.animation.cancel()
            let to
            try { to = easedValues(element) } catch (_) { return }
            entry.values = to
            if (!from || !duration || typeof element.animate !== 'function' || !this.motionWanted(element)) return
            const start = {}
            const end = {}
            for (const property of EASED_PROPERTIES) {
                if (from[property] === to[property]) continue
                start[property] = from[property]
                end[property] = to[property]
            }
            if (!Object.keys(end).length) return
            entry.animation = element.animate([start, end], { duration, easing: 'ease-out' })
        })
    }

    /** One motion played on an element, its class taken off again once it has run. */
    playMotionOnce(element, name) {
        const cls = `ov-motion-${name}`
        for (const way of MOTIONS_ONCE) element.classList.remove(`ov-motion-${way}`)
        // Read the layout between taking the class off and putting it back, or the browser sees
        // no change and plays nothing.
        void element.offsetWidth
        element.classList.add(cls)
        const placed = name === 'burst' ? this.anchorOverlays(element) : () => {}
        let dots = null
        if (name === 'burst') {
            dots = document.createElement('span')
            dots.className = 'ov-burst'
            dots.setAttribute('aria-hidden', 'true')
            for (let i = 0; i < BURST_DOTS; i++) {
                const dot = document.createElement('i')
                dot.style.setProperty('--ov-burst-angle', `${Math.round(i * 360 / BURST_DOTS)}deg`)
                dots.appendChild(dot)
            }
            element.appendChild(dots)
        }
        // A timer as well as `animationend`: an element that never draws - hidden, or under a
        // stylesheet that turned the motion off - sends no event.
        let done = false
        const end = () => {
            if (done) return
            done = true
            element.classList.remove(cls)
            if (dots) dots.remove()
            placed()
        }
        element.addEventListener('animationend', (event) => { if (event.target === element || event.target === dots?.lastChild) end() })
        setTimeout(end, 1000)
    }

    /**
     * Makes an element the place what is drawn over it - a burst, a hold's fill - is positioned
     * from, if it is not one already, and gives back what undoes that.
     */
    anchorOverlays(element) {
        if (element.classList.contains('ov-overlay-anchor')) return () => {}
        let position = ''
        try { position = getComputedStyle(element).position } catch (_) { /* no layout */ }
        if (position && position !== 'static') return () => {}
        element.classList.add('ov-overlay-anchor')
        return () => element.classList.remove('ov-overlay-anchor')
    }

    /**
     * What a hold under way looks like, the theme's `hold/style`: a fill or a ring that grows over
     * the hold time, drawn over the element and taken off when the press ends one way or another.
     * Where motion is not wanted it is a still tint for as long as the press lasts. `hold/particles
     * = dots` adds dots flying out from the middle for as long as it lasts, where motion is wanted.
     */
    showHoldFill(element, ms) {
        this.hideHoldFill(element)
        const moving = this.motionWanted(element)
        const overlay = (className) => {
            const span = document.createElement('span')
            span.className = `ov-hold ${className}`
            span.setAttribute('aria-hidden', 'true')
            span.style.setProperty('--ov-hold-time', `${ms}ms`)
            span._unanchor = this.anchorOverlays(element)
            element.appendChild(span)
            return span
        }
        const style = this.themeAt(element, 'hold-style')
        if (HOLD_STYLES.includes(style)) {
            const fill = overlay(`ov-hold-${style}`)
            if (!moving) fill.classList.add('ov-hold-still')
        }
        if (this.themeAt(element, 'hold-particles') === 'dots' && moving) {
            const dots = overlay('ov-hold-dots')
            for (let i = 0; i < HOLD_DOTS; i++) {
                const dot = document.createElement('i')
                // Each a little after the one before, and about a quarter of the way round from it,
                // so the stream comes out all round rather than in a ring at a time.
                dot.style.setProperty('--ov-burst-angle', `${(i * 97) % 360}deg`)
                dot.style.setProperty('--ov-hold-dot-delay', `${i * 50}ms`)
                dots.appendChild(dot)
            }
        }
    }

    hideHoldFill(element) {
        for (const fill of element.querySelectorAll(':scope > .ov-hold')) {
            if (fill._unanchor) fill._unanchor()
            fill.remove()
        }
    }
}
