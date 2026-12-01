import { DEBUG_MODE } from './shared.js'

// Updating the page after a change.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class UpdateMethods {
    /// Writes a value to the node a drawn path names, joined with `/` - see `findNodeByPath`.
    /// False when the document has no node there.
    updateNodeValueByPath(document, fieldPath, newValue) {
        const target = this.findNodeByPath(document, String(fieldPath).split('/'))
        if (!target) return false
        this.updateNodeValue(target, newValue)
        return true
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
                try { this.arrangeCalendarEventsTouching([pathArray]) } catch (_) { /* never break a repaint over a view */ }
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

    /// The node a drawn path names: the path `childPathFor` gave it, a step for each named node
    /// on the way down. A step is a name, or a node's type where it has none, and `name#k` is the
    /// k-th node of that name across the level, wrappers looked through - as the engine reads it.
    /// Nothing is guessed: a step the level does not have finds nothing, rather than some other
    /// node of that name further down, which is how a press once reached the wrong card.
    findNodeByPath(document, pathArray) {
        const chain = this.findNodeChainByPath(document, pathArray)
        return chain ? (chain.length ? chain[chain.length - 1] : { children: document }) : null
    }

    /// Every node from the top down to the one a drawn path names, the wrappers passed through
    /// on the way included - for what is inherited down the tree, such as `mutable`, which a
    /// wrapper can say though no path names it. Null when the path finds nothing.
    findNodeChainByPath(document, pathArray) {
        // The node of `baseName` numbered `index` across a level, and the wrappers that hold it.
        const matchInLevel = (nodes, baseName, index) => {
            let seen = 0
            let found = null
            const trail = []
            const walk = (level) => {
                for (const node of level) {
                    if (!node) continue
                    if (this.isWrapperNode(node)) {
                        trail.push(node)
                        if (Array.isArray(node.children) && walk(node.children)) return true
                        trail.pop()
                    } else if ((node.name || node.node_type || node.type) === baseName) {
                        if (seen === index) { found = node; return true }
                        seen += 1
                    }
                }
                return false
            }
            walk(nodes)
            return found ? [...trail, found] : null
        }

        const chain = []
        let current = { children: document }

        for (const pathSegment of pathArray) {
            if (!current.children) return null

            // Handle array-style names with ordinals (e.g., "item#1")
            const [baseName, ordinal] = pathSegment.includes('#') ?
                pathSegment.split('#') : [pathSegment, '0']

            const step = matchInLevel(current.children, baseName, parseInt(ordinal, 10))
            if (!step) return null
            chain.push(...step)
            current = step[step.length - 1]
        }

        return chain
    }
}
