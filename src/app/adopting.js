// Taking a resolved document in: a change described against it, or the whole of it, and keeping
// what is the viewer's alone across either.
import { profiled } from '../profile.js'
import { nodeFitsAddress, isWrapperNode, plainOf } from '../renderer.js'
import { isStubTab, stubAbove, outOfViewAbove, holdsChipRecords } from '../tab_stubs.js'

export class AdoptingMethods {
    // Adopt a new document while preserving the original root array reference if possible so
    // external holders of app.currentDocument (e.g. test harness variables) observe updates.
    _adoptDocumentPreserveRoot(newDoc){
        try{
            if (Array.isArray(this.currentDocument) && Array.isArray(newDoc) && this.currentDocument !== newDoc) {
                this.currentDocument.length = 0
                for(const n of newDoc) this.currentDocument.push(n)
                return
            }
        }catch(_){/* non-fatal */}
        this.currentDocument = newDoc
    }

    /// Every node of a document with the path the server reads it by: a wrapper adds no step,
    /// and a repeated name is numbered across the level it shares with its namesakes, whichever
    /// row each sits in. It is the engine's `addressing::Level`, and the page's `childPathFor`
    /// names nodes the same way. These paths go out with a save, and the server puts authored
    /// values back where they name.
    ///
    /// They used to be built here from the raw tree, a wrapper an empty step and a name numbered
    /// inside one wrapper. For the second of two cards each in a row of its own, the server found
    /// nothing there, and the viewer's value reached the file.
    eachNodeWithPath(doc, visit) {
        // One count of names per level: a wrapper's children are counted with its owner's.
        const walk = (nodes, prefix, seen) => {
            for (const node of nodes) {
                if (!node || typeof node !== 'object') continue
                const children = Array.isArray(node.children) ? node.children : []
                if (isWrapperNode(node)) {
                    walk(children, prefix, seen)
                    continue
                }
                const name = node.name || node.node_type || node.type || 'child'
                const ordinal = seen.get(name) || 0
                seen.set(name, ordinal + 1)
                const path = prefix.concat(ordinal === 0 ? name : `${name}#${ordinal}`)
                visit(node, path)
                walk(children, path, new Map())
            }
        }
        walk(Array.isArray(doc) ? doc : [doc], [], new Map())
    }

    // Guarded fields, with the value the document authored for each.
    //
    // `mutable="guarded"` means a change stays in the open document and never reaches disk.
    // The text held for the next interaction comes from resolving *with* those changes - that
    // is how navigating a day updates the view - so it cannot be saved as it stands. This is
    // the authored values travel alongside the text, as the few fields that differ, and are put
    // back before it is written.
    collectGuardedReverts(doc) {
        const out = []
        const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
        this.eachNodeWithPath(doc, (n, path) => {
            const p = n.parameters || {}
            if (!isTrue(p._guarded_edit)) return
            if (isTrue(p._guarded_was_new_override)) {
                out.push({ path: path.join('/'), value: null })
            } else if (p._guarded_original_value !== undefined) {
                // Kept as the server sent it, which is bare for the four plain kinds; the server
                // reads a value back only in its tag, which the field's type gives.
                out.push({ path: path.join('/'), value: this.coerceToOverseerValue(n, p._guarded_original_value) })
            }
        })
        return out
    }

    /// The values the person looking has set that the file does not hold.
    ///
    /// `mutable="guarded"` means a field belongs to whoever is looking rather than to the
    /// document - the day a page is showing, a section folded shut - so it never reaches the
    /// file. Which also means reading the file back cannot recover it: every one of them
    /// silently returns to what the document authored.
    ///
    /// Undo reads the file back, and that is how one undo came to look as though it took back
    /// several changes at once. It took back the one write there was; the reload then discarded
    /// every guarded value set since the document was opened, and they all appeared to revert
    /// together. So they are carried across it.
    collectViewerValues(doc) {
        const out = new Map()
        const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
        this.eachNodeWithPath(doc, (n, path) => {
            const p = n.parameters || {}
            if (!isTrue(p._guarded_edit)) return
            out.set(path.join('/'), {
                value: p.value,
                original: p._guarded_original_value,
                wasNew: p._guarded_was_new_override
            })
        })
        return out
    }

    /// Put them back on a document just read from the file. Answers with how many.
    ///
    /// The bookkeeping travels with the value: what the document authored has to keep being
    /// known, or the next save would write the viewer's value as though the document said it.
    restoreViewerValues(doc, kept) {
        if (!kept || kept.size === 0) return 0
        let put = 0
        this.eachNodeWithPath(doc, (n, path) => {
            const held = kept.get(path.join('/'))
            if (!held) return
            if (!n.parameters) n.parameters = {}
            n.parameters.value = held.value
            n.parameters._guarded_edit = { Boolean: true }
            if (held.original !== undefined) n.parameters._guarded_original_value = held.original
            if (held.wasNew !== undefined) n.parameters._guarded_was_new_override = held.wasNew
            put += 1
        })
        return put
    }

    // Keep a guarded field's bookkeeping across a change that replaces its parameters.
    //
    // `mutable="guarded"` means a change lives in the open document and is restored to what
    // the document authored when it is saved, so the authored value has to be remembered the
    // first time the field moves. Comparing two whole documents used to establish that; a
    // change says directly which node moved and to what, and the node object itself survives,
    // so the marker is simply carried across the parameter map the backend sent - which knows
    // nothing about guarded, that being a property of the open document rather than the file.
    //
    // Captured once only. Recapturing on every change would record the previous change's value
    // as the authored one, and navigating two days would save the day in between.
    _carryGuardedMarkers(node, incoming) {
        try {
            const before = node.parameters || {}
            if (!incoming || typeof incoming !== 'object') return
            const path = node.__overseer_path
            const mode = Array.isArray(path) && this.renderer && this.renderer._computeEffectiveMutableAtPath
                ? this.renderer._computeEffectiveMutableAtPath(this.currentDocument, path)
                : plainOf(before.mutable)
            if (mode !== 'guarded') return

            const same = this.valuesEqual(before.value, incoming.value)
            const captured = before._guarded_original_value
            const wasNew = before._guarded_was_new_override
            if (captured !== undefined) incoming._guarded_original_value = captured
            if (wasNew !== undefined) incoming._guarded_was_new_override = wasNew
            if (same) {
                if (before._guarded_edit !== undefined) incoming._guarded_edit = before._guarded_edit
                return
            }
            incoming._guarded_edit = { Boolean: true }
            if (captured === undefined && wasNew === undefined) {
                if (before.value === undefined) {
                    incoming._guarded_was_new_override = { Boolean: true }
                } else {
                    incoming._guarded_original_value = before.value
                }
            }
        } catch (_) { /* non-fatal: a missed marker costs a saved value, not a crash */ }
    }

    // Whether new parameters would draw a node any differently. Not when all that moved is the
    // serializer's note of what is overridden, or what this page keeps on a node for itself:
    // marking a task done notes its two lists and the tab as overridden, and drawing the tab again
    // for that was most of what the first press after opening cost the page. Nor `tick=`, which
    // the clock reads as it beats: starting the Game of Life drew the whole game again.
    drawnDifferently(before, after) {
        const unseen = new Set(['_explicit_overrides', '_explicit_child_override', '_uid',
            'tick', '_computed_tick'])
        const was = before || {}
        const now = after || {}
        for (const key of new Set([...Object.keys(was), ...Object.keys(now)])) {
            if (unseen.has(key)) continue
            if (JSON.stringify(was[key]) !== JSON.stringify(now[key])) return true
        }
        return false
    }

    // Apply a described change to the document in hand, returning the nodes to repaint.
    //
    // Changes are located by child index rather than by name, so none of the addressing the
    // backend uses to match nodes across two resolves has to be reimplemented here, where it
    // could drift. An index path is valid in this document because a change is never reported
    // below an ancestor whose shape moved.
    //
    // As long as the backend describes it against the very tree this page holds. When the two
    // differ - the same text worked out in two shapes - an index lands on a neighbour, and a
    // change of parameters makes it look like the node it was meant for: a project item's Talk
    // button drew as a field labelled "moved". So each change is checked against the address it
    // carries, and on the first that does not fit nothing more is applied, nothing is repainted,
    // and the document is read again whole.
    applyDocumentChanges(doc, changes) {
        const nodeAt = (path) => {
            let list = doc
            let node = null
            for (const index of path) {
                node = list && list[index]
                if (!node) return null
                list = node.children || []
            }
            return node
        }
        const listFor = (path) => (path.length <= 1 ? doc : (nodeAt(path.slice(0, -1)) || {}).children)
        const touched = []
        const note = (node) => { if (node && !touched.includes(node)) touched.push(node) }
        // Nodes whose own parameters changed in a way that shows - see `drawnDifferently`.
        const reparametrised = new Set()
        // Lists one of whose entries moved in the order they are shown, for the repaint to put
        // back in order - see `putEntriesInOrder`. Carried on what is returned, since that is what
        // every caller hands to `repaintNodes`.
        const resorted = []
        // A list a reader sorted by its columns is in an order the backend knows nothing about,
        // so a change anywhere inside one of its entries may move that entry.
        const inSortedList = (path) => {
            for (let at = path.length - 2; at >= 1; at--) {
                const node = nodeAt(path.slice(0, at))
                if (node && node.node_type === 'list') {
                    try {
                        if (this.renderer.isColumnSorted(node) && !resorted.includes(node)) resorted.push(node)
                    } catch (_) { /* never break applying a change over a view */ }
                    return
                }
            }
        }

        // Whether the node at a change's path is the one its address names.
        const fits = (change, node) => {
            const path = change.path || []
            const parent = path.length > 1 ? nodeAt(path.slice(0, -1)) : null
            return nodeFitsAddress(node, parent, change.address)
        }
        const misfit = (change) => {
            const none = []
            none.resorted = []
            none.misfit = true
            this.readWholeAfterAMisfit(change.address)
            return none
        }

        // A tab held as a stub takes nothing of what changed inside it: it is read whole when it
        // is shown, as it then stands - see `readTab`. Its own parameters it takes, and stays one.
        // What the page reads of it meanwhile - the records a chip is drawn from - is read again
        // as a stub, once this change is in - see `readStubAgain`. Nor does an entry a window
        // leaves out, which the page holds cut down to its own fields - see `outOfViewAbove`.
        const passedBy = new Set()
        changes = (changes || []).filter((change) => {
            const stub = stubAbove(doc, change.path || [])
            if (stub) passedBy.add(stub)
            return !stub && !outOfViewAbove(doc, change.path || [])
        })
        if (doc === this.currentDocument) {
            const stale = [...passedBy].filter(holdsChipRecords)
            if (stale.length > 0) setTimeout(() => { for (const stub of stale) this.readStubAgain(stub) }, 0)
        }
        for (const change of changes) {
            if (change.kind === 'parameters' || change.kind === 'subtree') inSortedList(change.path)
            if (change.kind === 'parameters') {
                const node = nodeAt(change.path)
                if (!node) continue
                if (!fits(change, node)) return misfit(change)
                this._carryGuardedMarkers(node, change.parameters)
                if (isStubTab(node) && change.parameters) change.parameters._stub = { Boolean: true }
                const shows = this.drawnDifferently(node.parameters, change.parameters)
                const moved = JSON.stringify(node.parameters?._ui_sort_key)
                    !== JSON.stringify(change.parameters?._ui_sort_key)
                node.parameters = change.parameters
                if (moved && change.path.length > 1) {
                    const list = nodeAt(change.path.slice(0, -1))
                    if (list && !resorted.includes(list)) resorted.push(list)
                }
                if (shows) {
                    reparametrised.add(node)
                    note(node)
                }
            } else if (change.kind === 'subtree') {
                const list = listFor(change.path)
                if (!list) continue
                const was = list[change.path[change.path.length - 1]]
                if (was && !fits(change, was)) return misfit(change)
                list[change.path[change.path.length - 1]] = change.node
                // The replaced node is new and has never been rendered, so the parent is what
                // knows where it belongs on screen.
                note(change.path.length <= 1 ? null : nodeAt(change.path.slice(0, -1)))
            } else if (change.kind === 'entries') {
                // A list's entries in their new order: each kept from where it stood here, under
                // the name it has now - an entry named by its place is renamed when one ahead of
                // it goes - or sent whole. The list used to come whole instead, and a history of
                // tasks is megabytes. Applied before anything inside the entries, whose paths
                // count in the new order.
                const list = nodeAt(change.path)
                if (!list) continue
                if (list.node_type !== 'list' || !fits(change, list)) return misfit(change)
                const before = list.children || []
                const added = []
                let renamed = false
                list.children = (change.entries || []).map((entry) => {
                    if (entry.node) {
                        added.push(entry.node)
                        return entry.node
                    }
                    const kept = before[entry.kept]
                    if (kept && typeof entry.name === 'string' && kept.name !== entry.name) {
                        kept.name = entry.name
                        renamed = true
                    }
                    return kept
                }).filter(Boolean)
                const dropped = before.filter((entry) => !list.children.includes(entry))
                // For the repaint: only what came and went is drawn, where it can be - see
                // `repaintEntries`. An entry renamed has the old name in the paths on screen, so
                // then the list is drawn again whole, and each entry with its name.
                list.__entries_changed = { added, dropped, renamed }
                note(list)
            }
        }
        // A list whose own parameters changed as well is drawn again whole.
        for (const node of reparametrised) {
            if (node.__entries_changed) node.__entries_changed.whole = true
        }
        // Removals shift the indices of their later siblings, so they are applied from the end.
        const removals = (changes || []).filter(c => c.kind === 'removed')
        removals.sort((a, b) => b.path.join(',').localeCompare(a.path.join(','), undefined, { numeric: true }))
        for (const change of removals) {
            const list = listFor(change.path)
            if (!list) continue
            const going = list[change.path[change.path.length - 1]]
            if (going && !fits(change, going)) return misfit(change)
            list.splice(change.path[change.path.length - 1], 1)
            note(change.path.length <= 1 ? null : nodeAt(change.path.slice(0, -1)))
        }
        touched.resorted = resorted
        return touched
    }

    /**
     * Centralized document adoption that preserves any lost Formula objects when the incoming
     * resolved document replaced them with Null (while providing a _computed_value). This wraps
     * every assignment to this.currentDocument so tests (aggregate_formula_persistence) and runtime
     * flows all benefit consistently.
     */
    _applyResolvedDocumentWithFormulaPreservation(resolved) {
        return profiled('  applyResolvedDocument', () => this.__applyResolvedDocumentWithFormulaPreservation(resolved))
    }

    __applyResolvedDocumentWithFormulaPreservation(resolved) {
        try {
            if (!this.currentDocument || !resolved) { this.currentDocument = resolved; return }
            const isFormula = (v) => v && typeof v === 'object' && v.Formula
            const isNullObj = (v) => v && typeof v === 'object' && Object.prototype.hasOwnProperty.call(v,'Null')
            const copyGuardedFlags = (oldN, newN) => {
                try {
                    if (!oldN || !newN) return
                    const op = oldN.parameters || {}
                    if (!op) return
                    const isTrue = (v) => v === true || (v && typeof v === 'object' && v.Boolean === true)
                    if (isTrue(op._guarded_edit)) {
                        if (!newN.parameters) newN.parameters = {}
                        const np = newN.parameters
                        // Always carry flags forward so later save normalization can act
                        np._guarded_edit = { Boolean: true }
                        if (isTrue(op._guarded_was_new_override)) {
                            np._guarded_was_new_override = { Boolean: true }
                        } else if (op._guarded_was_new_override !== undefined) {
                            // Preserve explicit false when present
                            np._guarded_was_new_override = { Boolean: false }
                        }
                        if (op._guarded_original_value !== undefined && np._guarded_original_value === undefined) {
                            try { np._guarded_original_value = JSON.parse(JSON.stringify(op._guarded_original_value)) } catch(_) { np._guarded_original_value = op._guarded_original_value }
                        }
                    }
                } catch(_) { /* non-fatal */ }
            }
            const restoreFormulas = (oldN, newN) => {
                if (!oldN || !newN) return
                try {
                    const ov = oldN.parameters && oldN.parameters.value
                    const nv = newN.parameters && newN.parameters.value
                    const nc = newN.parameters && newN.parameters._computed_value
                    // A worked-out 0, false or "" comes bare, and is a value all the same.
                    const missingOrNull = nv === undefined || nv === null || isNullObj(nv)
                    if (isFormula(ov) && missingOrNull && nc !== undefined && nc !== null) {
                        newN.parameters.value = ov // restore original formula
                    }
                } catch(_) {}
                // Preserve guarded flags across adoption so save can revert/drop UI-only changes
                copyGuardedFlags(oldN, newN)
                if (Array.isArray(oldN.children) && Array.isArray(newN.children)) {
                    const len = Math.min(oldN.children.length, newN.children.length)
                    for (let i=0;i<len;i++) restoreFormulas(oldN.children[i], newN.children[i])
                }
            }
            if (Array.isArray(this.currentDocument) && Array.isArray(resolved)) {
                const len = Math.min(this.currentDocument.length, resolved.length)
                for (let i=0;i<len;i++) restoreFormulas(this.currentDocument[i], resolved[i])
            }
        } catch(_) { /* non-fatal restore */ }
        this.currentDocument = resolved
    }
}
