import { DEBUG_MODE } from './shared.js'

// Updating the page after a change.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class UpdateMethods {
    // Helper function to update a node's value in the document structure by path
    updateNodeValueByPath(document, fieldPath, newValue) {
        try {
            const pathParts = fieldPath.split('/')
            let currentNodes = document
            let targetNode = null
            
            const exactName = (n) => (n ?? '').toString()
            const normalizeName = (n) => exactName(n)
                .replace(/__\d+$/, '')   // drop instance suffix like __6
                .replace(/#\d+$/, '')    // drop ordinal path suffix like #1
            const segInfo = (part) => {
                const idx = part.indexOf('#')
                return idx >= 0 ? { base: part.slice(0, idx), ord: parseInt(part.slice(idx+1), 10) || 0 } : { base: part, ord: 0 }
            }
            const isTransparent = (node) => {
                try {
                    const nn = exactName(node.name)
                    const nt = exactName(node.node_type || node.type)
                    return node.is_hierarchy_transparent === true || !nn || nn.toLowerCase() === nt.toLowerCase()
                } catch (_) { return false }
            }
            const findMatches = (nodes, wantBase, wantOrd) => {
                const baseNorm = normalizeName(wantBase)
                const hasInstanceSuffix = /__\d+$/.test(String(wantBase))
                // 1) Exact name match first
                const exactMatches = nodes.filter(n => exactName(n.name) === wantBase)
                if (wantOrd === 0 && exactMatches.length > 0) return exactMatches[0]
                if (exactMatches.length > wantOrd) return exactMatches[wantOrd]
                // If an explicit instance suffix was provided but no exact match, do not degrade to
                // normalized or type-based matching. This avoids accidentally targeting another item.
                if (hasInstanceSuffix) return null
                // 2) Name normalized match (handles '#k' and '__N')
                const normMatches = nodes.filter(n => normalizeName(n.name) === baseNorm)
                if (normMatches.length > 0) return normMatches[wantOrd] || normMatches[0] || null
                // 3) Fallback: match by node_type when names differ (e.g., '-' vs 'WeightRecord')
                const typeMatches = nodes.filter(n => normalizeName(n.node_type || n.type) === baseNorm)
                if (typeMatches.length > 0) return typeMatches[wantOrd] || typeMatches[0] || null
                // 4) Fallback: match by _original_type parameter (templated list items)
                const origMatches = nodes.filter(n => {
                    try {
                        const ot = n.parameters && (n.parameters._original_type || n.parameters._template_type)
                        return ot && normalizeName(ot) === baseNorm
                    } catch(_) { return false }
                })
                if (origMatches.length > 0) return origMatches[wantOrd] || origMatches[0] || null
                return null
            }
            
            // Navigate to the target node
            for (let i = 0; i < pathParts.length; i++) {
                const part = pathParts[i]
                const { base, ord } = segInfo(part)

                // 1) Try direct match among current level
                let nextNode = findMatches(currentNodes, base, ord)

                // 2) If not found, try searching through any transparent wrappers without consuming extra path segments
                if (!nextNode) {
                    // BFS across transparent wrapper layers (depth-limited)
                    let frontier = currentNodes.slice()
                    let depth = 0
                    const maxDepth = 4
                    while (!nextNode && depth < maxDepth) {
                        const childrenOfTransparents = []
                        for (const n of frontier) {
                            if (isTransparent(n) && Array.isArray(n.children)) {
                                // Check among these children for a match first (at this depth)
                                const candidate = findMatches(n.children, base, ord)
                                if (candidate) { nextNode = candidate; break }
                                // Otherwise, continue to expand
                                childrenOfTransparents.push(...n.children)
                            }
                        }
                        frontier = childrenOfTransparents
                        depth++
                    }
                }

                if (!nextNode) {
                    if (DEBUG_MODE) console.warn('❌ Could not find node at path:', fieldPath, 'missing:', part)
                    return false
                }

                targetNode = nextNode

                // If not the last part, move to children for next iteration
                if (i < pathParts.length - 1) {
                    currentNodes = Array.isArray(targetNode.children) ? targetNode.children : []
                }
            }
            
            if (targetNode) {
                if (DEBUG_MODE) console.log('✅ Found target node:', targetNode.name, 'updating value to:', newValue)
                this.updateNodeValue(targetNode, newValue)
                return true
            } else {
                if (DEBUG_MODE) console.warn('❌ Target node not found at path:', fieldPath)
                return false
            }
        } catch (e) {
                console.warn('❌ Error updating node by path:', e)
            return false
        }
    }

    // Helper function to update a node's value in the document structure
    updateNodeValue(node, newValue) {
        // Update the node's parameters.value with the appropriate OverseerValue type
        if (!node.parameters) {
            node.parameters = {}
        }
        // Handle boolean values (from checkboxes)
        if (typeof newValue === 'boolean') {
            node.parameters.value = { Boolean: newValue }
            return
        }
        // Normalize input
        const text = (newValue ?? '').toString()

        // Emptied, a field of text holds empty text, as its template's default does; anything else
        // holds nothing. Null for a tags field was written to the file as `- flags = null`, which
        // whatever read it next took for a flag named null.
        if (text.trim() === '') {
            const kind = (node.node_type || node.type || '').toLowerCase()
            node.parameters.value = ['string', 'text', 'textbox', 'tags', 'enum'].includes(kind) ? { String: '' } : { Null: null }
            return
        }

        // If user entered a formula like $(...), store as Formula preserving the inner expression
        const formulaMatch = text.match(/^\s*\$\(([\s\S]*)\)\s*$/)
        if (formulaMatch) {
            const inner = formulaMatch[1]
            node.parameters.value = { Formula: inner }
            return
        }

        // Prefer node type when coercing values
        const nodeType = (node.node_type || node.type || '').toLowerCase()
    if (nodeType === 'int') {
            const intVal = parseInt(text, 10)
            if (!isNaN(intVal)) { node.parameters.value = { Integer: intVal }; return }
        }
        if (nodeType === 'float') {
            const floatVal = parseFloat(text)
            if (!isNaN(floatVal)) { node.parameters.value = { Float: floatVal }; return }
        }
        if (nodeType === 'bool' || nodeType === 'boolean') {
            if (text === 'true' || text === 'false') { node.parameters.value = { Boolean: text === 'true' }; return }
        }

        // Try to preserve the original type if possible
        const currentValue = node.parameters.value
        if (currentValue && typeof currentValue === 'object') {
            if (currentValue.Null !== undefined) { node.parameters.value = { String: text }; return }
            if (currentValue.Integer !== undefined) {
                const numValue = parseInt(text, 10)
                if (!isNaN(numValue)) { node.parameters.value = { Integer: numValue }; return }
            }
            if (currentValue.Float !== undefined) {
                const floatValue = parseFloat(text)
                if (!isNaN(floatValue)) { node.parameters.value = { Float: floatValue }; return }
            }
            if (currentValue.Boolean !== undefined) {
                if (text === 'true' || text === 'false') { node.parameters.value = { Boolean: text === 'true' }; return }
            }
        }

        // Default to String type
        node.parameters.value = { String: text }
    }

    // Replace a rendered subtree at a given path with a freshly rendered one from the provided document
    rerenderSubtree(documentArray, pathArray) {
        const done = this._rerenderSubtree(documentArray, pathArray)
        if (done) {
            try { this.reopenDraftIfDrawn() } catch (_) { /* the edit stays kept */ }
        }
        return done
    }
    _rerenderSubtree(documentArray, pathArray) {
        try {
            // Determine the node at this path to infer expected container class
            let node = this.findNodeByPath(documentArray, pathArray)
            if (!node) return false
            // The children of an entry of a tree are rows of the tree, drawn with the whole of it.
            if (this.isTreeBranch(node, pathArray)) {
                const top = this.treeRootAbove(pathArray, node.name)
                node = this.findNodeByPath(documentArray, top)
                pathArray = top
                if (!node) return false
            }
            const nodeType = (node.node_type || node.type || '').toLowerCase()
            const expectedClass = (() => {
                switch (nodeType) {
                    case 'list': return 'overseer-list'
                    case 'grid':
                    case 'array':
                    case 'calendar': return 'overseer-grid'
                    case '-': return 'overseer-list-item'
                    case 'div': return 'overseer-div'
                    default: return null // fall back to any element with matching data-path
                }
            })()

            // The element with exactly this path - preferring one that looks like the expected
            // container, which avoids transparent descendants, and the shallowest of those.
            const el = this.drawnElementAt(pathArray, expectedClass)
            if (!el || !el.parentElement) return false
            const parent = el.parentElement
            if (this.isTab(node) && el.classList.contains('tab-page')) {
                const bg = this.colourHandedAt(parent)
                const done = this.repaintTab(node, el, pathArray, { backgroundColor: bg })
                try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
                try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
                return done
            }
            const idx = Array.prototype.indexOf.call(parent.children, el)

            // Create a temporary wrapper and render into it so dataset.path is correct
            const wrapper = document.createElement('div')
            // Inherit background from current parent to keep look stable during render
            const bg = parent ? this.colourHandedAt(parent) : null
            const inherited = { backgroundColor: bg }
            this.renderNode(node, wrapper, inherited, pathArray)
            const fresh = wrapper.firstElementChild
            if (fresh) {
                parent.replaceChild(fresh, parent.children[idx])
                try { this.repaintCalendarViews(documentArray, pathArray, fresh) } catch (_) { /* never break a repaint over a view */ }
                // What was just put on the page is new elements, which know nothing about any
                // filter over them, or about the table they landed in. Without this a filtered
                // list quietly refills the moment anything else nearby changes - the same shape
                // as the tab that lost its content on a repaint - and a repainted cell drops out
                // of its column.
                try { this.arrangeTables() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeBoards() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeTrees() } catch (_) { /* never break a repaint over a view */ }
                try { this.arrangeGrips() } catch (_) { /* never break a repaint over a view */ }
                try { this.applyFilters() } catch (_) { /* never break a repaint over a view */ }
                return true
            }
            // It draws as nothing now - hidden since, say - so what was drawn for it goes. This
            // used to fall back to drawing the whole document, which draws it as nothing too.
            el.remove()
            return true
        } catch (e) {
            if (DEBUG_MODE) console.warn('Failed to re-render subtree:', e)
        }
        return false
    }

    /**
     * Find a node in the document by its path array
     */
    findNodeByPath(document, pathArray) {
        const matchAt = (nodes, baseName, index) => {
            const matches = nodes.filter(child => child.name === baseName)
            return index < matches.length ? matches[index] : null
        }

        // Unnamed wrapper divs are hierarchy-transparent: they contribute no segment to a
        // rendered path, so resolution has to look through them too. Without this, fields
        // grouped inside such a wrapper (a common layout idiom) resolve to null, which in
        // turn makes the mutability walk fall back to the default and blocks editing.
        const isTransparent = (node) => {
            if (!node) return false
            if (node.is_hierarchy_transparent === true) return true
            const name = String(node.name || '').trim()
            const type = String(node.node_type || node.type || '').trim()
            return !name || name.toLowerCase() === type.toLowerCase()
        }

        // A step names the index-th node of its name across the level, wrappers looked through,
        // as `childPathFor` numbers it and the engine reads it: the second of two cards each in
        // a row of its own is `card#1`.
        const matchInLevel = (nodes, baseName, index) => {
            let seen = 0
            let found = null
            const walk = (level) => {
                for (const node of level) {
                    if (!node) continue
                    if (this.isWrapperNode(node)) {
                        if (Array.isArray(node.children) && walk(node.children)) return true
                    } else if (node.name === baseName) {
                        if (seen === index) { found = node; return true }
                        seen += 1
                    }
                }
                return false
            }
            walk(nodes)
            return found
        }

        const matchThroughTransparent = (nodes, baseName, index) => {
            const inLevel = matchInLevel(nodes, baseName, index)
            if (inLevel) return inLevel
            const direct = matchAt(nodes, baseName, index)
            if (direct) return direct
            // Breadth-first across transparent wrappers only, bounded like the other resolvers.
            let frontier = nodes.slice()
            for (let depth = 0; depth < 4 && frontier.length; depth++) {
                const next = []
                for (const n of frontier) {
                    if (!isTransparent(n) || !Array.isArray(n.children)) continue
                    const candidate = matchAt(n.children, baseName, index)
                    if (candidate) return candidate
                    next.push(...n.children)
                }
                frontier = next
            }
            return null
        }

        let current = { children: document }

        for (const pathSegment of pathArray) {
            if (!current.children) return null

            // Handle array-style names with ordinals (e.g., "item#1")
            const [baseName, ordinal] = pathSegment.includes('#') ?
                pathSegment.split('#') : [pathSegment, '0']

            const next = matchThroughTransparent(current.children, baseName, parseInt(ordinal, 10))
            if (!next) return null
            current = next
        }

        return current
    }
}
