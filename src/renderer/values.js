import { DEBUG_MODE } from './shared.js'

// Values and parameters of a node as the page shows them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ValueMethods {
    getNodeValue(node) {
        // If the node itself is a string, return it
        if (typeof node === 'string') {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: node is a string:', node);
            return node
        }

        // Prefer raw value when it is not a Formula; otherwise defer to computed
        if (node.parameters && node.parameters["value"] !== undefined) {
        const raw = node.parameters["value"]
            const isFormula = typeof raw === 'object' && raw !== null && raw.Formula !== undefined
            if (!isFormula) {
                if (typeof raw === 'string') {
                    // Treat literal "Null" as explicit null and use fallback
                    if (raw.trim().toLowerCase() === 'null') {
                        try {
                            const fb = node.parameters?._computed_fallback
                            if (fb && typeof fb === 'object') {
                                if (fb.String !== undefined) return fb.String
                                if (fb.Integer !== undefined) return String(fb.Integer)
                                if (fb.Float !== undefined) return String(fb.Float)
                                if (fb.Boolean !== undefined) return String(fb.Boolean)
                                if (fb.Date !== undefined) return fb.Date
                                if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                            } else if (typeof fb === 'string') {
                                return fb
                            }
                            const rawFb = node.parameters?.fallback
                            if (rawFb && typeof rawFb === 'object') {
                                if (rawFb.String !== undefined) return rawFb.String
                                if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                                if (rawFb.Float !== undefined) return String(rawFb.Float)
                                if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                                if (rawFb.Date !== undefined) return rawFb.Date
                                if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                            } else if (typeof rawFb === 'string') {
                                return rawFb
                            }
                        } catch(_) { /* fall through */ }
                        return ''
                    }
                    const nt = (node.node_type || node.type || '').toLowerCase()
                    if (nt === 'timestamp') return this.formatTimestampValue(node, raw)
                    return raw
                }
                if (typeof raw === 'object' && raw !== null) {
            if (raw.Null !== undefined) {
                        // If value is explicitly Null, try to surface fallback (computed first, then raw)
                        try {
                            const fb = node.parameters?._computed_fallback
                            if (fb && typeof fb === 'object') {
                                if (fb.String !== undefined) return fb.String
                                if (fb.Integer !== undefined) return String(fb.Integer)
                                if (fb.Float !== undefined) return String(fb.Float)
                                if (fb.Boolean !== undefined) return String(fb.Boolean)
                                if (fb.Date !== undefined) return fb.Date
                                if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                            } else if (typeof fb === 'string') {
                                return fb
                            }
                            const rawFb = node.parameters?.fallback
                            if (rawFb && typeof rawFb === 'object') {
                                if (rawFb.String !== undefined) return rawFb.String
                                if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                                if (rawFb.Float !== undefined) return String(rawFb.Float)
                                if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                                if (rawFb.Date !== undefined) return rawFb.Date
                                if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                            } else if (typeof rawFb === 'string') {
                                return rawFb
                            }
                        } catch (_) { /* ignore and fall through to blank */ }
                        return ''
                    }
                    if (raw.String !== undefined) return raw.String
                    if (raw.Integer !== undefined) return raw.Integer.toString()
                    if (raw.Float !== undefined) return raw.Float.toString()
                    if (raw.Boolean !== undefined) return raw.Boolean.toString()
                    if (raw.Date !== undefined) return raw.Date
                    if (raw.Timestamp !== undefined) return this.formatTimestampValue(node, raw.Timestamp)
                }
                return String(raw)
            }
            // It's a Formula: do not surface raw formula text; fall through to computed or blank
        }

        // Use computed value if present
        if (node.parameters && node.parameters["_computed_value"] !== undefined) {
            const value = node.parameters["_computed_value"]
            if (typeof value === 'string') {
                // Some backends may serialize explicit Null as the literal string "Null"
                // Treat this as an explicit null and surface fallback instead of showing "Null" to users.
                if (value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through to blank */ }
                    return ''
                }
                return value
            }
            if (typeof value === 'object') {
                if (value && value.Null !== undefined) return ''
                if (value.String !== undefined) return value.String
                if (value.Integer !== undefined) return value.Integer.toString()
                if (value.Float !== undefined) return value.Float.toString()
                if (value.Boolean !== undefined) return value.Boolean.toString()
                if (value.Date !== undefined) return value.Date
                if (value.Timestamp !== undefined) return this.formatTimestampValue(node, value.Timestamp)
                // Computed value should not be a Formula at display time; if it is, do not show literal
                if (value.Formula !== undefined) return ''
            }
            return value.toString()
        }

        // Try parameters["value"] next
        if (node.parameters && node.parameters["value"] !== undefined) {
            const value = node.parameters["value"]
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found parameters["value"]:', value, 'in node:', node);
            if (typeof value === 'string') {
                // Guard against literal "Null" strings produced upstream
                if (value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through */ }
                    return ''
                }
                // If this node is a timestamp-typed field, format string value as timestamp
                const nt = (node.node_type || node.type || '').toLowerCase()
                if (nt === 'timestamp') return this.formatTimestampValue(node, value)
                return value
            }
            if (typeof value === 'object') {
                if (value && value.Null !== undefined) return ''
                if (value.String !== undefined) return value.String
                if (value.Integer !== undefined) return value.Integer.toString()
                if (value.Float !== undefined) return value.Float.toString()
                if (value.Boolean !== undefined) return value.Boolean.toString()
                if (value.Date !== undefined) return value.Date
                if (value.Timestamp !== undefined) return this.formatTimestampValue(node, value.Timestamp)
                if (value.Formula !== undefined) return ''
            }
            return value.toString()
        }

        // Fallback: check node.value directly
    if (node.value !== undefined && node.value !== null) {
            if (DEBUG_MODE) console.log('[DEBUG] getNodeValue: found node.value:', node.value, 'in node:', node);
            if (typeof node.value === 'string') {
                // Guard against literal "Null" strings produced upstream
                if (node.value.trim().toLowerCase() === 'null') {
                    try {
                        const fb = node.parameters?._computed_fallback
                        if (fb && typeof fb === 'object') {
                            if (fb.String !== undefined) return fb.String
                            if (fb.Integer !== undefined) return String(fb.Integer)
                            if (fb.Float !== undefined) return String(fb.Float)
                            if (fb.Boolean !== undefined) return String(fb.Boolean)
                            if (fb.Date !== undefined) return fb.Date
                            if (fb.Timestamp !== undefined) return this.formatTimestampValue(node, fb.Timestamp)
                        } else if (typeof fb === 'string') {
                            return fb
                        }
                        const rawFb = node.parameters?.fallback
                        if (rawFb && typeof rawFb === 'object') {
                            if (rawFb.String !== undefined) return rawFb.String
                            if (rawFb.Integer !== undefined) return String(rawFb.Integer)
                            if (rawFb.Float !== undefined) return String(rawFb.Float)
                            if (rawFb.Boolean !== undefined) return String(rawFb.Boolean)
                            if (rawFb.Date !== undefined) return rawFb.Date
                            if (rawFb.Timestamp !== undefined) return this.formatTimestampValue(node, rawFb.Timestamp)
                        } else if (typeof rawFb === 'string') {
                            return rawFb
                        }
                    } catch (_) { /* fall through */ }
                    return ''
                }
                return node.value
            }
            if (typeof node.value === 'object') {
                if (node.value && node.value.Null !== undefined) return ''
                if (node.value.String !== undefined) return node.value.String
                if (node.value.Integer !== undefined) return node.value.Integer.toString()
                if (node.value.Float !== undefined) return node.value.Float.toString()
                if (node.value.Boolean !== undefined) return node.value.Boolean.toString()
                if (node.value.Date !== undefined) return node.value.Date
                if (node.value.Timestamp !== undefined) return this.formatTimestampValue(node, node.value.Timestamp)
        if (node.value.Formula !== undefined) return ''
            }
            return node.value.toString()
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

    // Helper function to extract parameter values from OverseerValue objects
    /// The text `shown` says a field is drawn as, in place of its value, or null where it says
    /// nothing. It is the whole of what is drawn - no precision, format, prefix or suffix is added
    /// to it - and only drawn: the value, and the editor, stay what they are.
    shownText(node) {
        const params = node?.parameters
        if (!params || params.shown === undefined) return null
        // A formula that gives nothing comes back as the bare `Null`, which draws as nothing.
        if (params._computed_shown === 'Null') return ''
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
        // Special-case: internal computed fields already include the prefix
        // e.g. '_computed_series', '_computed_x_min', etc. Read them directly.
        try {
            if (parameterName && parameterName.startsWith('_computed_')) {
                if (node.parameters && node.parameters[parameterName] !== undefined) {
                    const v = node.parameters[parameterName]
                    if (typeof v === 'string') return v
                    if (typeof v === 'object' && v !== null) {
                        if (v.String !== undefined) return v.String
                        if (v.Integer !== undefined) return v.Integer
                        if (v.Float !== undefined) return v.Float
                        if (v.Boolean !== undefined) return v.Boolean
                        if (v.Date !== undefined) return v.Date
                        if (v.Timestamp !== undefined) return v.Timestamp
                        if (v.Formula !== undefined) return v.Formula
                        if (v.Color !== undefined) return v.Color
                        if (v.CssSize !== undefined) return v.CssSize
                        if (v.BorderStyle !== undefined) return v
                    }
                    return v
                }
                return null
            }
        } catch(_) { /* fall through */ }
        // Prefer computed parameter if present
    if (node.parameters && node.parameters[`_computed_${parameterName}`] !== undefined) {
            const paramValue = node.parameters[`_computed_${parameterName}`]
            if (typeof paramValue === 'string') return paramValue
            if (typeof paramValue === 'object' && paramValue !== null) {
                if (paramValue.String !== undefined) return paramValue.String
                if (paramValue.Integer !== undefined) return paramValue.Integer
                if (paramValue.Float !== undefined) return paramValue.Float
                if (paramValue.Boolean !== undefined) return paramValue.Boolean
                if (paramValue.Date !== undefined) return paramValue.Date
        if (paramValue.Timestamp !== undefined) return paramValue.Timestamp
                if (paramValue.Formula !== undefined) return paramValue.Formula
                if (paramValue.Color !== undefined) return paramValue.Color
                if (paramValue.CssSize !== undefined) return paramValue.CssSize
                if (paramValue.BorderStyle !== undefined) return paramValue // keep full shape for converter
            }
            return paramValue
        }

        if (!node.parameters || node.parameters[parameterName] === undefined) {
            return null
        }
        
        const paramValue = node.parameters[parameterName]
        
        // If it's already a simple string, return it
        if (typeof paramValue === 'string') {
            return paramValue
        }
        
        // If it's an OverseerValue object, extract the actual value
        if (typeof paramValue === 'object' && paramValue !== null) {
            if (paramValue.String !== undefined) return paramValue.String
            if (paramValue.Integer !== undefined) return paramValue.Integer
            if (paramValue.Float !== undefined) return paramValue.Float
            if (paramValue.Boolean !== undefined) return paramValue.Boolean
            if (paramValue.Date !== undefined) return paramValue.Date
            if (paramValue.Timestamp !== undefined) return paramValue.Timestamp
            if (paramValue.Formula !== undefined) return paramValue.Formula
            if (paramValue.Color !== undefined) return paramValue.Color
            if (paramValue.CssSize !== undefined) return paramValue.CssSize
            if (paramValue.BorderStyle !== undefined) return paramValue // keep full shape for converter
        }
        
        // Fallback: return as-is (let callers handle unknown shapes)
        return paramValue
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
            if (raw && typeof raw === 'object' && raw.Formula !== undefined) {
                return String(raw.Formula)
            }
        } catch (_) { /* no-op */ }
        return null
    }
}
