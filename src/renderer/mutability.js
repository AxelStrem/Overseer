// Who may change what: the effective `mutable` mode of a node.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class MutabilityMethods {
    // Compute effective mutability mode at a specific path within a provided document tree.
    // Returns one of: 'true' | 'false' | 'guarded'. Falls back to top-level default when unspecified.
    _computeEffectiveMutableAtPath(doc, pathArr) {
        const parseMode = (v) => {
            if (v === null || v === undefined) return 'inherited'
            if (typeof v === 'boolean') return v ? 'true' : 'false'
            const s = String(v).toLowerCase().trim()
            if (s === 'true') return 'true'
            if (s === 'false') return 'false'
            if (s === 'guarded') return 'guarded'
            if (s === 'inherit' || s === 'inherited') return 'inherited'
            return 'inherited'
        }
        const readMutableParam = (n) => this._readMutableParam(n)
        try {
            if (!doc || !Array.isArray(pathArr) || pathArr.length === 0) {
                return this._defaultTopLevelMutable ? 'true' : 'false'
            }
            const ancestors = this._mutabilityChain(doc, pathArr)
            for (const anc of ancestors) {
                const raw = readMutableParam(anc)
                const mode = parseMode(raw)
                if (mode !== 'inherited') return mode
            }
            return this._defaultTopLevelMutable ? 'true' : 'false'
        } catch(_) {
            return this._defaultTopLevelMutable ? 'true' : 'false'
        }
    }

    /// The nodes a path inherits `mutable` from, deepest first: the node itself, its ancestors,
    /// and the wrappers between them. A wrapper is no step of a path, so the path's prefixes
    /// alone would never reach it, though a `mutable` written on it holds for what it contains -
    /// as the engine's `mutability::chain` has it.
    _mutabilityChain(doc, pathArr) {
        const chain = this.findNodeChainByPath(doc, pathArr)
        if (chain) return chain.reverse()
        // A path that finds nothing still inherits from the part of it that does.
        for (let i = pathArr.length - 1; i >= 1; i--) {
            const found = this.findNodeChainByPath(doc, pathArr.slice(0, i))
            if (found) return found.reverse()
        }
        return []
    }

    // Tag value changes that came from backend actions for nodes that are mutable=guarded so they won’t persist on save.
    // This function walks the new document and compares against the old document by canonical path (name + ordinal).
    _tagGuardedChangesAfterBackendUpdate(oldDoc, newDoc) {
        try {
            if (!oldDoc || !newDoc) return
            const deepClone = (obj) => {
                try { if (typeof structuredClone === 'function') return structuredClone(obj) } catch(_) {}
                try { return JSON.parse(JSON.stringify(obj)) } catch(_) { return obj }
            }
            const valuesEqual = (a, b) => {
                try { return this.app?.valuesEqual ? this.app.valuesEqual(a, b) : JSON.stringify(a) === JSON.stringify(b) } catch(_) { return false }
            }
            const walk = (node, parent, pathArr) => {
                if (!node || typeof node !== 'object') return
                // A wrapper holds no value and is reached by its owner's path, so only what it
                // holds is compared.
                if (this.isWrapperNode(node)) {
                    for (const ch of node.children || []) {
                        if (ch && typeof ch === 'object') walk(ch, node, this.childPathFor(node, ch, pathArr))
                    }
                    return
                }
                const p = node.parameters || {}
                const oldNode = this.findNodeByPath(oldDoc, pathArr)
                const oldVal = oldNode && oldNode.parameters ? oldNode.parameters.value : undefined
                const newVal = p ? p.value : undefined
                // Determine effective mutability at this path using the NEW doc
                const mode = this._computeEffectiveMutableAtPath(newDoc, pathArr)
                if (mode === 'guarded') {
                    const changed = !valuesEqual(oldVal, newVal)
                    if (!oldNode) {
                        // Newly created node (e.g., new override) under guarded scope
                        if (!node.parameters) node.parameters = {}
                        node.parameters._guarded_edit = { Boolean: true }
                        node.parameters._guarded_was_new_override = { Boolean: true }
                    } else if (changed) {
                        if (!node.parameters) node.parameters = {}
                        node.parameters._guarded_edit = { Boolean: true }
                        // The value to restore on save is the one the document was authored
                        // with, not the one from just before the latest change. Capturing
                        // `oldVal` unconditionally makes each change overwrite the last
                        // capture, so a second edit records the first edit's value as the
                        // "original" - navigate two days and the document saves the day in
                        // between. Once captured, it must not be recaptured.
                        const alreadyCaptured = oldNode.parameters
                            ? oldNode.parameters._guarded_original_value
                            : undefined
                        if (alreadyCaptured !== undefined) {
                            try { node.parameters._guarded_original_value = deepClone(alreadyCaptured) } catch(_) { node.parameters._guarded_original_value = alreadyCaptured }
                        } else if (node.parameters._guarded_original_value === undefined) {
                            if (oldVal === undefined) {
                                node.parameters._guarded_was_new_override = { Boolean: true }
                            } else {
                                try { node.parameters._guarded_original_value = deepClone(oldVal) } catch(_) { node.parameters._guarded_original_value = oldVal }
                            }
                        }
                        // Carry a new-override marker forward too, for the same reason.
                        try {
                            const wasNew = oldNode.parameters && oldNode.parameters._guarded_was_new_override
                            if (wasNew !== undefined && node.parameters._guarded_was_new_override === undefined) {
                                node.parameters._guarded_was_new_override = deepClone(wasNew)
                            }
                        } catch(_) { /* non-fatal */ }
                    }
                }
                // Recurse with the paths the page draws and finds by: a wrapper adds no step, and
                // a repeated name is numbered across the level it shares with its namesakes.
                if (Array.isArray(node.children)) {
                    for (const ch of node.children) {
                        if (!ch || typeof ch !== 'object') continue
                        walk(ch, node, this.childPathFor(node, ch, pathArr))
                    }
                }
            }
            // Root(s)
            const rootsNew = Array.isArray(newDoc) ? newDoc : [newDoc]
            for (let i = 0; i < rootsNew.length; i++) {
                const r = rootsNew[i]
                if (!r) continue
                walk(r, null, this.topPathFor(rootsNew, r))
            }
        } catch(_) { /* best-effort tagging */ }
    }

    // Resolve effective mutability mode for a node: 'true' | 'false' | 'guarded'
    // Parameter forms supported: boolean true/false, string 'true'|'false'|'inherited'|'guarded'
    // Inheritance walks up parent chain using node.__overseer_path or nearest DOM data-path.
    _parseMutableMode(v) {
        if (v === null || v === undefined) return 'inherited'
        if (typeof v === 'boolean') return v ? 'true' : 'false'
        const s = String(v).toLowerCase().trim()
        if (s === 'true') return 'true'
        if (s === 'false') return 'false'
        if (s === 'guarded') return 'guarded'
        if (s === 'inherit' || s === 'inherited') return 'inherited'
        return 'inherited'
    }

    _readMutableParam(n) {
        // An entry the template gives is the template's to change: it reads as `mutable=false`,
        // as the server refuses any write into it.
        if (this.isGivenEntry(n)) return false
        try {
            // Prefer computed if available, else raw
            const comp = this.getParameterValue(n, '_computed_mutable')
            if (comp !== null && comp !== undefined) return comp
        } catch(_) { /* ignore */ }
        try { return this.getParameterValue(n, 'mutable') } catch(_) { return null }
    }

    /**
     * Closest explicit `mutable` declared on a DOM ancestor that carries a data-path.
     *
     * A link proxy renders its target's subtree inside itself, so the field's canonical
     * path bypasses the proxy entirely — a `mutable` on the proxy would otherwise never
     * apply to the fields it displays, even though that container is exactly what the
     * user sees the field inside. Returns null when nothing explicit is found.
     */
    _mutableFromDisplayChain(elementHint, doc) {
        try {
            if (!elementHint || !doc) return null
            let el = elementHint.parentElement
            let hops = 0
            while (el && hops < 64) {
                hops++
                const raw = el.dataset ? el.dataset.path : null
                if (raw) {
                    let p = null
                    try { p = JSON.parse(raw) } catch(_) { p = null }
                    if (Array.isArray(p) && p.length > 0) {
                        const n = this.findNodeByPath(doc, p)
                        if (n) {
                            const mode = this._parseMutableMode(this._readMutableParam(n))
                            if (mode !== 'inherited') return mode
                        }
                    }
                }
                el = el.parentElement
            }
        } catch(_) { /* ignore */ }
        return null
    }

    // What a person may change in a field, as the document says it - unless the document is
    // shared with them only to read, when nothing is, whatever it says. A guarded field still
    // changes, since it is never written.
    getEffectiveMutableMode(node, elementHint = null) {
        const mode = this._declaredMutableMode(node, elementHint)
        return this.readOnly && mode === 'true' ? 'false' : mode
    }

    _declaredMutableMode(node, elementHint = null) {
        const parseMode = (v) => this._parseMutableMode(v)
        const readMutableParam = (n) => this._readMutableParam(n)
        // 1) If the node itself declares an explicit mode, honor it immediately (works for phantom previews as well)
        try {
            const selfRaw = readMutableParam(node)
            const selfMode = parseMode(selfRaw)
            if (selfMode !== 'inherited') return selfMode
        } catch(_) { /* ignore */ }
        // Resolve the path to walk ancestors
        let pathArr = []
        try {
            if (node && Array.isArray(node.__overseer_path)) pathArr = node.__overseer_path.slice()
        } catch(_) {}
        if ((!pathArr || pathArr.length === 0) && elementHint && elementHint.dataset && elementHint.dataset.path) {
            try { pathArr = JSON.parse(elementHint.dataset.path) } catch(_) { pathArr = [] }
        }
        // Walk from node up to root looking for explicit mode
        try {
            const doc = this.app?.currentDocument
            if (!Array.isArray(pathArr) || pathArr.length === 0 || !doc) {
                // Without a resolvable path the displayed chain is the only signal available.
                const displayMode = this._mutableFromDisplayChain(elementHint, doc)
                if (displayMode) return displayMode
                // Fallback to default
                return this._defaultTopLevelMutable ? 'true' : 'false'
            }
            const ancestors = this._mutabilityChain(doc, pathArr)
            // First explicit non-inherited wins (closest ancestor first)
            for (const anc of ancestors) {
                const raw = readMutableParam(anc)
                const mode = parseMode(raw)
                if (mode !== 'inherited') return mode
            }
            // Nothing explicit along the canonical chain. Fall back to the chain the field
            // is actually displayed in, which for a link proxy includes the container the
            // canonical path bypasses.
            const displayMode = this._mutableFromDisplayChain(elementHint, doc)
            if (displayMode) return displayMode
            // No explicit setting found: default at top-level
            return this._defaultTopLevelMutable ? 'true' : 'false'
        } catch(_) {
            return this._defaultTopLevelMutable ? 'true' : 'false'
        }
    }
}
