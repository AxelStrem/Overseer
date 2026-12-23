import { invoke } from '@tauri-apps/api/core'
import {
    BUTTON_HOVERS, BUTTON_STYLES, THEME_KINDS, KINDS_HOLDING, THEME_WORDS, themeFonts
} from './shared.js'

// Themes, contexts and the looks of each kind of element.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ThemeMethods {
    /// A colour read as numbers, or nothing when it cannot be.
    ///
    /// Hex in three, six or eight digits, and `rgb()`/`rgba()`. A named colour, `inherit`, or a
    /// `var(...)` is left alone: arithmetic on something whose value is not known here would
    /// invent a shade rather than derive one, and the stylesheet's own answer beats a guess.
    asChannels(colour) {
        if (typeof colour !== 'string') return null
        const said = colour.trim()
        const hex = /^#([0-9a-fA-F]{3,8})$/.exec(said)
        if (hex) {
            const h = hex[1]
            const wide = h.length === 3 ? h.split('').map((c) => c + c).join('') : h
            if (wide.length !== 6 && wide.length !== 8) return null
            return {
                r: parseInt(wide.slice(0, 2), 16),
                g: parseInt(wide.slice(2, 4), 16),
                b: parseInt(wide.slice(4, 6), 16),
                a: wide.length === 8 ? parseInt(wide.slice(6, 8), 16) / 255 : 1,
            }
        }
        const fn = /^rgba?\(\s*([0-9.]+)[,\s]+([0-9.]+)[,\s]+([0-9.]+)(?:[,/\s]+([0-9.%]+))?\s*\)$/.exec(said)
        if (fn) {
            const alpha = fn[4] === undefined
                ? 1
                : (String(fn[4]).endsWith('%') ? parseFloat(fn[4]) / 100 : parseFloat(fn[4]))
            return {
                r: parseFloat(fn[1]),
                g: parseFloat(fn[2]),
                b: parseFloat(fn[3]),
                a: isNaN(alpha) ? 1 : alpha,
            }
        }
        return null
    }

    /// A colour moved towards white or black, by a proportion of the distance it has left to go.
    ///
    /// Proportional rather than a fixed step, so it behaves at both ends: twenty per cent
    /// brighter than a near-black is still dark, and twenty per cent brighter than a near-white
    /// does not clip to white and lose the difference it was asked for.
    shiftedBy(colour, proportion) {
        const c = this.asChannels(colour)
        if (!c) return null
        const move = (v) => proportion >= 0
            ? Math.round(v + (255 - v) * proportion)
            : Math.round(v * (1 + proportion))
        const clamp = (v) => Math.max(0, Math.min(255, v))
        const r = clamp(move(c.r))
        const g = clamp(move(c.g))
        const b = clamp(move(c.b))
        return c.a >= 1 ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${c.a})`
    }

    /// Whether text on this colour should be dark.
    ///
    /// Perceived brightness rather than the plain average: the eye weights green far above blue,
    /// so a mid blue takes white text while a mid yellow of the same average takes black.
    wantsDarkText(colour) {
        const c = this.asChannels(colour)
        if (!c) return false
        return (0.299 * c.r + 0.587 * c.g + 0.114 * c.b) > 150
    }

    /// The text colour that reads on `colour` painted over `under`, what is known to lie beneath
    /// it: dark, light, or `inherit` where what shows through both decides.
    ///
    /// What lies beneath is the page's, and changes with its look while nothing is drawn again. So
    /// it is not measured: the two are laid over black and over white, and where those want
    /// different text, the text of what is around reads on the page already, and follows it.
    textOn(colour, under = null) {
        const clear = (c) => /^(inherit|transparent)$/i.test(String(c ?? '').trim())
        // A named colour hides what is beneath it, though its shade is not known here.
        if (!clear(colour) && !this.asChannels(colour)) return '#ffffff'
        const layers = [under, colour].map((c) => this.asChannels(c)).filter(Boolean)
        const darkTextOver = (page) => {
            const seen = layers.reduce((below, c) => {
                const mix = (over, beneath) => over * c.a + beneath * (1 - c.a)
                return { r: mix(c.r, below.r), g: mix(c.g, below.g), b: mix(c.b, below.b) }
            }, { r: page, g: page, b: page })
            return this.wantsDarkText(`rgb(${seen.r}, ${seen.g}, ${seen.b})`)
        }
        const overBlack = darkTextOver(0)
        if (overBlack !== darkTextOver(255)) return 'inherit'
        return overBlack ? '#1a1a1a' : '#ffffff'
    }

    /**
     * What a container sees of the theme, written where the browser hands it down: each key of the
     * `theme` copy among its children as an `--ov-<key>` variable on its element, and the `mode`
     * copy as `data-ov-mode`. The resolver puts a copy in a container only where something there
     * changes a context - see the backend's `contexts` - so a container that changes nothing is
     * left to inherit from the one above. The document's own top writes to the page's root, which
     * is also the drawer's: the user's theme is the whole page's.
     */
    applyContexts(element, children) {
        if (!element || !element.style || !Array.isArray(children)) return
        for (const child of children) {
            if ((child?.node_type || child?.type) !== 'context') continue
            if (!this.isContextCopy(child)) continue
            if (child.name === 'theme') {
                if (element === this.styleTop()) {
                    this.writeTheme(element, child)
                    continue
                }
                // What it was above, to tell whether this container's background is its own.
                const above = this.themeAbove(element, 'background')
                const backdropAbove = this.themeAbove(element, 'backdrop') || 'none'
                const sparkleAbove = this.themeAbove(element, 'backdrop-sparkle') || 'none'
                this.writeTheme(element, child)
                // The text's colour is worked out where it is said - the page's body - and handed
                // down as a colour, not as the variable: so a container with a theme of its own
                // says it again. Its background is painted only where it is not the one it sits
                // on, so a container that changes something else keeps what is behind it showing.
                element.classList.add('ov-themed')
                const background = this.contextValue((child.children || []).find((k) => k?.name === 'background'))
                // A backdrop of its own is painted on its background colour, so that what it
                // leaves out - all of it, for one started over with `base=none` - does not show
                // the one around it through.
                const backdrop = element.style.getPropertyValue('--ov-backdrop').trim() || backdropAbove
                const ownBackdrop = backdrop !== backdropAbove || this.ownSparkle(element, sparkleAbove)
                element.classList.toggle('ov-themed-backdrop', ownBackdrop)
                element.classList.toggle('ov-themed-background', ownBackdrop || (background !== null && background !== above))
                this.drawBackdropMotion(element)
            } else if (child.name === 'mode') {
                const mode = this.contextValue(child)
                if (mode === 'dark' || mode === 'light') element.dataset.ovMode = mode
            }
        }
    }

    /**
     * A key of the theme as `--ov-<key>`; and a key that holds keys of its own - how one kind of
     * element looks, `- checkbox { - style = switch }` - as `--ov-<kind>-<key>`. A general key is
     * also written as `--ov-theme-<key>`: the stylesheet gives each kind of element the general
     * keys again from its own, `--ov-button-accent` or else `--ov-theme-accent`, and a variable
     * cannot fall back to itself. A key said in words is written again as the CSS values it means,
     * `--ov-<key>--<part>` (see `THEME_WORDS`). A kind's key that holds another kind's keys -
     * `- table { - button { ... } }` - is written as `--ov-table-button-*`, and handed on to the
     * buttons by each table they are in (`handOnKindsWithin`).
     */
    writeTheme(element, theme, prefix = '--ov-') {
        for (const key of theme.children || []) {
            if (!key?.name || key.name.startsWith('_')) continue
            // Each mode's colours, which the theme's own keys pick from by `mode`: read through
            // them, not by the stylesheet, and no kind of element.
            if (prefix === '--ov-' && (key.name === 'light' || key.name === 'dark')) continue
            // Files to load, not values the stylesheet reads - see `nameThemeFonts`.
            if (key.name === 'fonts' && prefix === '--ov-') {
                this.nameThemeFonts(key)
                continue
            }
            // Layers painted over the background colour, as one CSS background - see `backdropCss`.
            if (key.name === 'backdrop') {
                this.writeBackdrop(element, key, prefix, theme)
                continue
            }
            const value = this.contextValue(key)
            if (value !== null) {
                element.style.setProperty(`${prefix}${key.name}`, value)
                if (prefix === '--ov-') element.style.setProperty(`--ov-theme-${key.name}`, value)
                const words = THEME_WORDS[key.name]
                if (words) {
                    for (const [part, css] of Object.entries(words(String(value).trim()))) {
                        element.style.setProperty(`${prefix}${key.name}--${part}`, css)
                    }
                }
            } else if (Array.isArray(key.children) && key.children.length) {
                const holder = Object.keys(KINDS_HOLDING).find((kind) => prefix === `--ov-${kind}-`)
                if (holder && THEME_KINDS.includes(key.name)) {
                    if (!this._kindsHeld) this._kindsHeld = new Set()
                    this._kindsHeld.add(holder)
                }
                this.writeTheme(element, key, `${prefix}${key.name}-`)
            }
        }
    }

    /**
     * What a theme says of the kinds inside a table or a tab bar, handed to what is
     * inside this one: `--ov-table-button-height` from the nearest theme above that says it,
     * written on the table as `--ov-button-height`, which the buttons in it read as they read any.
     * A container inside the table that says how buttons look is nearer still, and wins.
     */
    handOnKindsWithin(element, kind) {
        if (!this._kindsHeld || !this._kindsHeld.has(kind)) return
        const prefix = `--ov-${kind}-`
        const seen = new Set()
        for (let at = element.parentElement; at; at = at.parentElement) {
            if (!at.style) continue
            for (const name of Array.from(at.style)) {
                if (!name.startsWith(prefix)) continue
                const rest = name.slice(prefix.length)
                if (seen.has(rest) || !THEME_KINDS.some((inner) => rest.startsWith(`${inner}-`))) continue
                seen.add(rest)
                element.style.setProperty(`--ov-${rest}`, at.style.getPropertyValue(name))
            }
        }
    }

    /**
     * Draw a field's checkbox in the look the theme around it gives checkboxes - a box, or a switch
     * where `checkbox/style` is `switch` - and a button in the way it answers hover, `button/hover`.
     * A CSS variable cannot choose a selector, so the page reads the nearest `--ov-checkbox-style`
     * or `--ov-button-hover` and marks the element - but only once it is in the page:
     * most of what is drawn is drawn into a wrapper first, and which theme it is under is known
     * only from where it lands. Every caller puts what it drew in place before it returns, so the
     * boxes drawn in one go are all decided together a microtask later, a walk up each.
     */
    drawInKindLook(box) {
        if (!this._lookPending) {
            this._lookPending = []
            queueMicrotask(() => this.applyKindLooks())
        }
        this._lookPending.push(box)
    }

    applyKindLooks() {
        const pending = this._lookPending || []
        this._lookPending = null
        // What holds other kinds first, so that a table's buttons are marked from what the table
        // says of buttons.
        for (const box of pending) {
            if (!box.isConnected) continue
            const holder = Object.keys(KINDS_HOLDING).find((kind) => box.matches(KINDS_HOLDING[kind]))
            if (holder) this.handOnKindsWithin(box, holder)
        }
        for (const box of pending) {
            if (!box.isConnected) continue
            if (box.classList.contains('overseer-button')) {
                const hover = this.themeAbove(box, 'button-hover')
                for (const way of BUTTON_HOVERS) box.classList.toggle(`ov-hover-${way}`, way === hover)
                // A button the document coloured itself keeps its colours whatever the theme's style.
                const style = box.dataset.ownColour ? null : this.themeAbove(box, 'button-style')
                for (const way of BUTTON_STYLES) box.classList.toggle(`ov-style-${way}`, way === style)
                const label = this.themeAbove(box, 'button-label')
                if (label && !BUTTON_STYLES.includes(style) && !box.dataset.ownText) box.style.color = label
                // The theme's `button/backdrop`, over whatever colour the button's state gives
                // it. Inline, because every state the stylesheet gives a button sets its whole
                // `background`; a variable, so that it follows the theme it is drawn in.
                if (this.themeAbove(box, 'button-backdrop')) {
                    box.style.backgroundImage = 'var(--ov-button-backdrop)'
                    box.style.backgroundSize = 'var(--ov-button-backdrop-size, auto)'
                    box.style.backgroundPosition = 'var(--ov-button-backdrop-position, 0% 0%)'
                    box.style.backgroundRepeat = 'var(--ov-button-backdrop-repeat, repeat)'
                }
            } else if (box.matches('input[type="checkbox"]')) {
                box.classList.toggle('ov-switch', this.themeAbove(box, 'checkbox-style') === 'switch')
            }
        }
    }

    /** A theme key as the nearest element above that says it has it, or the page's root. */
    themeAbove(element, key) {
        const name = `--ov-${key}`
        for (let at = element.parentElement; at; at = at.parentElement) {
            const said = at.style && at.style.getPropertyValue(name)
            if (said) return said.trim()
        }
        return null
    }

    /** Whether a container's backdrop sparkles otherwise than the one around it. */
    ownSparkle(element, above = this.themeAbove(element, 'backdrop-sparkle') || 'none') {
        const own = element.style.getPropertyValue('--ov-backdrop-sparkle').trim() || above
        return own !== above
    }

    /** Whether a container's backdrop is other than the one around it, and so is painted by it. */
    ownBackdrop(element) {
        return element.style.getPropertyValue('--ov-backdrop').trim() !== (this.themeAbove(element, 'backdrop') || 'none') ||
            this.ownSparkle(element)
    }

    /** A theme key as the element itself says it, or else the nearest element above. */
    themeAt(element, key) {
        const own = element.style && element.style.getPropertyValue(`--ov-${key}`)
        return own ? own.trim() : this.themeAbove(element, key)
    }

    /** The document's own top: what it wrote there last time is taken off first. */
    applyDocumentContexts(nodes) {
        const root = this.styleTop()
        if (!root || !root.style) return
        for (const name of Array.from(root.style)) {
            if (name.startsWith('--ov-')) root.style.removeProperty(name)
        }
        delete root.dataset.ovMode
        root._ovBackdropLayers = null
        this._fontsNamed = new Set()
        this.applyContexts(root, Array.isArray(nodes) ? nodes : [])
        this.drawBackdropMotion(root)
    }

    /**
     * The fonts a theme names, each key a family and its value a file in the folders themes are
     * kept in: each is fetched once and added to the page under the family's name, which the
     * theme's `font` and `mono` then name like any installed one. One refused or missing is left
     * out, and the next family in the list is drawn in its place.
     */
    nameThemeFonts(fonts) {
        if (typeof FontFace === 'undefined' || typeof document === 'undefined' || !document.fonts) return
        if (!this._fontsNamed) this._fontsNamed = new Set()
        for (const key of fonts.children || []) {
            const family = key?.name
            const file = this.contextValue(key)
            if (!family || family.startsWith('_') || typeof file !== 'string' || !file) continue
            const at = `${family}\n${file}`
            this._fontsNamed.add(at)
            const known = themeFonts.get(at)
            if (known instanceof FontFace) {
                document.fonts.add(known)
                continue
            }
            if (known !== undefined) continue
            themeFonts.set(at, invoke('load_overseer_font', { font: file })
                .then((got) => {
                    if (!got || typeof got.data !== 'string' || !/^font\//.test(got.mime || '')) return null
                    const bytes = Uint8Array.from(atob(got.data), (c) => c.charCodeAt(0))
                    return new FontFace(family, bytes.buffer).load()
                })
                .catch(() => null)
                .then((face) => {
                    themeFonts.set(at, face)
                    // A theme that stopped naming it while it was on its way does not get it.
                    if (face && this._fontsNamed?.has(at)) document.fonts.add(face)
                }))
        }
    }

    /** Takes off the page the fonts no theme drawn there names any more. */
    dropUnnamedFonts() {
        if (typeof FontFace === 'undefined' || typeof document === 'undefined' || !document.fonts) return
        for (const [at, face] of themeFonts) {
            if (face instanceof FontFace && !this._fontsNamed?.has(at)) document.fonts.delete(face)
        }
    }

    /// Takes off an element what `applyContexts` wrote on it, for it to be written again from
    /// contexts that changed - a view's day, restyled where it stands - see `restyleCalendarViews`.
    forgetContexts(element) {
        if (!element || !element.style) return
        for (const name of Array.from(element.style)) {
            if (name.startsWith('--ov-')) element.style.removeProperty(name)
        }
        element.classList.remove('ov-themed', 'ov-themed-backdrop', 'ov-themed-background')
        delete element.dataset.ovMode
    }

    isContextCopy(node) {
        const marked = node?.parameters?._context_copy
        return marked === true || (marked && typeof marked === 'object' && marked.Boolean === true)
    }

    /** A context's value as CSS can take it, worked out where it has a formula; null for none. */
    contextValue(node) {
        if (!node) return null
        const params = node.parameters || {}
        const raw = params._computed_value !== undefined ? params._computed_value : params.value
        if (raw === undefined || raw === null) return null
        if (typeof raw === 'object') {
            if (raw.Color !== undefined) return this.convertColorValue(raw)
            for (const kind of ['String', 'Integer', 'Float', 'Boolean']) {
                if (raw[kind] !== undefined) return this.convertColorValue(String(raw[kind]))
            }
            return null
        }
        return this.convertColorValue(String(raw))
    }
}
