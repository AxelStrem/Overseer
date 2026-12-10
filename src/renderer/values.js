import { DEBUG_MODE, isNullValue, plainOf } from './shared.js'

// Values and parameters of a node as the page shows them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ValueMethods {
    getNodeValue(node) {
        // If the node itself is a string, return it
        if (typeof node === 'string') {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: node is a string:', node);
            return node
        }
        const params = node.parameters
        const isFormula = (v) => !!v && typeof v === 'object' && v.Formula !== undefined

        // A value of Null shows its fallback - the worked-out one first, then as written - or
        // nothing.
        const fallbackText = () => {
            for (const fb of [params?._computed_fallback, params?.fallback]) {
                const plain = plainOf(fb)
                if (plain !== undefined) return String(plain)
                if (!fb || typeof fb !== 'object') continue
                if (fb.Date !== undefined) return fb.Date
                if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
            }
            return ''
        }
        // A value as text. The four plain kinds arrive bare from the server, and so a string is
        // only ever text: a field holding the word "Null" shows it, and Null itself is
        // `{Null: null}`.
        const textOf = (v, { formatString = false, nullShows = fallbackText } = {}) => {
            if (isNullValue(v)) return nullShows()
            if (typeof v === 'string') {
                const nt = (node.node_type || node.type || '').toLowerCase()
                return formatString && nt === 'timestamp' ? this.formatTimestampValue(node, v) : v
            }
            if (typeof v === 'object') {
                const plain = plainOf(v)
                if (plain !== undefined) return String(plain)
                if (v.Date !== undefined) return v.Date
                if (v.Timestamp !== undefined) return this.formatTimestampValue(node, v.Timestamp)
                // A formula's text is never shown as its value.
                if (v.Formula !== undefined) return ''
            }
            return String(v)
        }

        // The value as written, unless it is a formula: then what it worked out to, or nothing.
        if (params && params.value !== undefined && !isFormula(params.value)) {
            return textOf(params.value, { formatString: true })
        }
        if (params && params._computed_value !== undefined) {
            return textOf(params._computed_value, { nullShows: () => '' })
        }
        if (params && params.value !== undefined) return ''

        // Fallback: check node.value directly
        if (node.value !== undefined && node.value !== null) {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found node.value:', node.value, 'in node:', node);
            return textOf(node.value)
        }

        // Fallback: check node.String (for string nodes)
        if (node.String !== undefined && node.String !== null) {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found node.String:', node.String, 'in node:', node);
            return node.String
        }

        // As a last resort, return the first string property that isn't a metadata field.
        // What the page and the server keep on a node for themselves is not a value: a field
        // with no value drew its `__uid` here, the id the page gives every node.
        if (typeof node === 'object' && node !== null) {
            const skip = new Set(['name', 'type', 'node_type', 'parameters', 'children', 'label', 'template', 'source_id'])
            for (const key in node) {
                if (!skip.has(key) && !key.startsWith('_') && typeof node[key] === 'string') {
                    if (DEBUG_MODE) console.log(`[DEBUG] getNodeValue: found string property '${key}' in node:`, node);
                    return node[key]
                }
            }
        }

        if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: no value found for node:', node);
        return null
    }

    // Format a RFC3339 timestamp string according to node parameters 'format' or 'precision'
    // Render in the user's local timezone (serialization remains UTC).
    // format overrides precision when provided.
    // Supported precision: 'seconds' (default), 'minutes', 'hours', 'days'
    // Supported format: 'datetime' (YYYY-MM-DD HH:MM:SS), 'date', 'time', 'iso'
    formatTimestampValue(node, rfc3339) {
        if (!rfc3339 || typeof rfc3339 !== 'string') return rfc3339
        // Parse to a Date to get local components
        const d = new Date(rfc3339)
        if (isNaN(d.getTime())) return rfc3339
        const pad = (n) => String(n).padStart(2, '0')
        const Y = d.getFullYear()
        const M = pad(d.getMonth() + 1)
        const D = pad(d.getDate())
        const h = pad(d.getHours())
        const m = pad(d.getMinutes())
        const s = pad(d.getSeconds())

        const datePart = `${Y}-${M}-${D}`
        const timePart = `${h}:${m}:${s}`

        // Extract format and precision preferences (computed or raw)
        const formatPref = (this.getParameterValue(node, 'format') || '').toString().toLowerCase()
        const precision = (this.getParameterValue(node, 'precision') || 'seconds').toString().toLowerCase()

        // Apply explicit format if provided
        switch (formatPref) {
            case 'date':
                return datePart
            case 'time':
                // Honours precision, like the default path does. A meal wants the clock to the
                // minute; seconds on it are noise, and a `format` that silently ignored the
                // `precision` beside it would be one more parameter that means nothing where
                // you happened to put it.
                if (precision === 'minutes' || precision === 'minute') return `${h}:${m}`
                if (precision === 'hours' || precision === 'hour') return `${h}:00`
                return timePart
            case 'iso': {
                // ISO-like local (no Z to avoid implying UTC)
                return `${datePart}T${timePart}`
            }
            case 'datetime':
                // fall through to precision default below
                break
            default:
                // no explicit format -> use precision rules
                break
        }

        // Apply precision (local time)
        switch (precision) {
            case 'days':
            case 'day':
                return datePart
            case 'hours':
            case 'hour':
                return `${datePart} ${h}:00:00`
            case 'minutes':
            case 'minute':
                return `${datePart} ${h}:${m}:00`
            case 'seconds':
            case 'second':
            default:
                return `${datePart} ${timePart}`
        }
    }

    /// The text `shown` says a field is drawn as, in place of its value, or null where it says
    /// nothing. It is the whole of what is drawn - no precision, format, prefix or suffix is added
    /// to it - and only drawn: the value, and the editor, stay what they are.
    shownText(node) {
        const params = node?.parameters
        if (!params || params.shown === undefined) return null
        // A formula that gives nothing comes back as Null, read as null, which draws as nothing.
        const said = this.getParameterValue(node, 'shown')
        if (said === null || said === undefined) return ''
        // Nothing the formula could give that has no text of its own - a list, a null - is drawn.
        if (typeof said === 'object') return ''
        return String(said)
    }

    /// The field of each entry a parameter names, as text: a board's `by`, a canvas's `x` and `y`,
    /// a tree's `tree`, a narrowing box's `by`. Each takes a field name, or a lambda reading one
    /// field of the entry - `by=$(|x| x/stage)` is `by="stage"`. These are written back, so a
    /// lambda that works something out names no field: '' here, and the engine says why on the
    /// node.
    pickedField(node, name) {
        const said = this.getParameterValue(node, name)
        if (said === null || said === undefined || typeof said === 'object') return ''
        const text = String(said).trim()
        if (!text.startsWith('|')) return text
        const read = /^\|\s*([\p{L}\p{N}_]+)\s*\|\s*(\S+)$/u.exec(text)
        if (!read || !read[2].startsWith(read[1] + '/')) return ''
        const field = read[2].slice(read[1].length + 1)
        return /^[\p{L}\p{N}_-]+(\/[\p{L}\p{N}_-]+)*$/u.test(field) ? field : ''
    }

    getParameterValue(node, parameterName) {
        // What a parameter says, out of its tag: the four plain kinds as they are, a date or a
        // timestamp as its text, a formula as its text, a colour or a size as its shape - a border
        // whole, for the converter - and Null as null.
        const said = (v) => {
            if (isNullValue(v)) return null
            if (typeof v !== 'object') return v
            const plain = plainOf(v)
            if (plain !== undefined) return plain
            if (v.Date !== undefined) return v.Date
            if (v.Timestamp !== undefined) return v.Timestamp
            // A formula sent without its text has its value beside it, read above.
            if (v.Formula !== undefined) return typeof v.Formula === 'string' ? v.Formula : null
            if (v.Color !== undefined) return v.Color
            if (v.CssSize !== undefined) return v.CssSize
            return v
        }
        const params = node?.parameters
        if (!params) return null
        // Internal computed fields already include the prefix - '_computed_series',
        // '_computed_x_min' - and are read directly.
        if (parameterName && parameterName.startsWith('_computed_')) {
            return params[parameterName] !== undefined ? said(params[parameterName]) : null
        }
        // Prefer computed parameter if present
        const computed = params[`_computed_${parameterName}`]
        if (computed !== undefined) return said(computed)
        if (params[parameterName] === undefined) return null
        return said(params[parameterName])
    }

    // Helper to compute a stable name-based path from the current DOM render context
    buildNodePath(node) {
        // Prefer dataset.path created during render
        try {
            if (node && node.dataset && node.dataset.path) {
                return JSON.parse(node.dataset.path)
            }
        } catch (_) { /* ignore */ }
        // Fallback: attempt to find nearest ancestor with data-path
        try {
            let el = node
            while (el && !el.dataset?.path) el = el.parentElement
            if (el && el.dataset && el.dataset.path) return JSON.parse(el.dataset.path)
        } catch (_) { /* ignore */ }
        return ['root']
    }

    // Detects whether the raw parameter (not computed) is a Formula
    parameterHasFormula(node, parameterName) {
        try {
            if (!node?.parameters) return false
            const raw = node.parameters[parameterName]
            if (!raw || typeof raw !== 'object') return false
            return raw.Formula !== undefined
        } catch (_) { return false }
    }

    // Returns the raw formula string for a parameter, if any
    getRawFormulaText(node, parameterName) {
        try {
            if (!node?.parameters) return null
            const raw = node.parameters[parameterName]
            // A formula sent without its text - `{Formula: true}` - is still a formula.
            if (raw && typeof raw === 'object' && raw.Formula !== undefined) {
                return typeof raw.Formula === 'string' ? raw.Formula : ''
            }
        } catch (_) { /* no-op */ }
        return null
    }
}
