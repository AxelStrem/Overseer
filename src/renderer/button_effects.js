import { runCall } from '../calls.js'

// What a button does besides its actions: folds, narrowings and calls.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ButtonEffectMethods {
    /// The path of the div a button opens - by `toggle_fold` or `unfold` in its `on click` - found
    /// from the button's own drawn path the way the server finds an action's: `..` up a level,
    /// wrappers taking no step of their own. Null for a button that opens no div.
    foldTargetOf(node) {
        const own = node && node.__overseer_path
        if (!Array.isArray(own) || !Array.isArray(node.children)) return null
        const click = node.children.find((c) => String(c?.name || '').toLowerCase() === 'click')
        // Looked for inside an `if` or an `each` too: a button that opens its div only when
        // something holds is still the button that opens it.
        const find = (actions) => {
            for (const c of actions || []) {
                const kind = String(c?.node_type || c?.type || c?.name || '').toLowerCase()
                if (kind === 'toggle_fold' || kind === 'unfold') return c
                if (kind === 'if' || kind === 'each') {
                    const inside = find(c.children)
                    if (inside) return inside
                }
            }
            return null
        }
        const action = find(click?.children)
        const said = action ? this.getParameterValue(action, 'path') : null
        return this.foldPathFrom(own, said)
    }

    /// Where a fold's `path` leads from the drawn path of the node it is said in.
    foldPathFrom(own, said) {
        if (!Array.isArray(own) || typeof said !== 'string' || said.trim() === '') return null
        const at = said.trim().startsWith('/') ? [] : own.slice()
        for (const segment of said.trim().split('/')) {
            const step = segment.trim()
            if (step === '' || step === '.') continue
            if (step === '..') {
                if (at.length === 0) return null
                at.pop()
            } else {
                at.push(step)
            }
        }
        return at.length > 0 ? at : null
    }

    /// The folds and narrowings a press makes when they are all it does: every action of its
    /// `on <event>` a `fold`, `unfold` or `toggle_fold` with a written-out `path` to a foldable
    /// div that is drawn, or a `narrow` of a box that is drawn to a value the page can read - see
    /// `localNarrowingOf`. Null for any other press - one that sets something too, decides with an
    /// `if`, or names its div by a formula - which the server has to work out.
    localFoldsOf(node, eventName, own) {
        const kids = node && Array.isArray(node.children) ? node.children : []
        const handler = kids.find((c) => c && (c.node_type || c.type) === 'on' && c.name === eventName)
        const actions = handler && Array.isArray(handler.children) ? handler.children : []
        if (actions.length === 0) return null
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return null
        const folds = []
        for (const action of actions) {
            const how = String(action?.node_type || action?.type || '').toLowerCase()
            if (how === 'narrow') {
                const narrowing = this.localNarrowingOf(node, action, own)
                if (!narrowing) return null
                folds.push(narrowing)
                continue
            }
            if (how !== 'fold' && how !== 'unfold' && how !== 'toggle_fold') return null
            const said = action.parameters && action.parameters.path
            const literal = typeof said === 'string' ? said
                : said && typeof said === 'object' && typeof said.String === 'string' ? said.String
                : null
            const path = this.foldPathFrom(own, literal)
            const div = path ? this.findNodeByPath(doc, path) : null
            if (!div || !this.isFoldable(div)) return null
            folds.push({ div, path, how })
        }
        return folds
    }

    /// A `narrow` the page can do without asking: its `path` written out to a box that narrows a
    /// list, and its value written out too, or a field of the node pressed - `$(./handle)` on an
    /// entry, which is how a row picks itself. Null for anything else, which the server works out.
    localNarrowingOf(node, action, own) {
        const literal = (said) => typeof said === 'string' ? said
            : said && typeof said === 'object' && typeof said.String === 'string' ? said.String
            : null
        const at = this.foldPathFrom(own, literal(action.parameters && action.parameters.path))
        const doc = this.app && this.app.currentDocument
        const box = at && doc ? this.findNodeByPath(doc, at) : null
        if (!box || String(box.node_type || box.type || '').toLowerCase() !== 'textbox') return null
        if (!this.getParameterValue(box, 'narrows')) return null
        const said = action.parameters && action.parameters.value
        let value = literal(said)
        if (value === null && said && typeof said === 'object' && typeof said.Formula === 'string') {
            const name = /^\s*(?:\$\(\s*)?(?:\.\/)?([A-Za-z_][\w]*)\s*\)?\s*$/.exec(said.Formula)
            const field = name ? this.entryField(node, name[1]) : null
            const held = field ? this.getNodeValue(field) : undefined
            if (held === undefined) return null
            value = held === null ? '' : String(held)
        }
        if (value === null) return null
        return { narrow: JSON.stringify(Array.isArray(box.__overseer_path) ? box.__overseer_path : at), value }
    }

    /// Put a value in a box that narrows a list, by the key it is kept under, and narrow the list
    /// by it. A box given what it holds already lets go of it instead, so a second tap on the row
    /// that picked it shows the whole list again.
    narrowTo(key, value) {
        const wanted = String(value ?? '').trim()
        let narrowing = this._narrowings.get(key)
        if (!narrowing) {
            narrowing = { text: '', target: [], by: [] }
            this._narrowings.set(key, narrowing)
        }
        narrowing.text = String(narrowing.text || '').trim() === wanted ? '' : wanted
        try {
            const path = JSON.parse(key)
            if (Array.isArray(path) && path.length > 0) this.rerenderSubtree(this.app.currentDocument, path)
        } catch (_) { /* drawn again with the rest */ }
        this.applyFilters()
    }

    /**
     * The operations a press asked the host for - `call` - in order, once its answer is on screen.
     *
     * Not waited for: an operation may take a round trip of its own, or go to another page, and
     * the press it came from is over. Each one's answer, or its failure, goes into its `into`
     * field as though typed there - a guarded field, so the viewer's and never written - and a
     * failure with no field is said on the status line.
     */
    runCalls(calls) {
        if (!Array.isArray(calls) || calls.length === 0 || !this.app) return Promise.resolve()
        // A pane's calls are the page's to run: `undo` and `keep` mean the document open beside it.
        const app = this.app.host || this.app
        return (async () => {
            for (const call of calls) {
                const secrets = []
                const { answer, failed } = await runCall(this.withSecrets(call, secrets), app)
                if (secrets.length > 0) this.emptyTextboxes(secrets)
                if (call.into && answer !== null && this.writeCallAnswer(call.into, answer)) continue
                if (failed) {
                    try { app.setStatus && app.setStatus(answer, '', 'error') } catch (_) { /* said in the console */ }
                } else if (call.name === 'copy' && answer) {
                    // A clipboard shows nothing of what went onto it, so the page says it did.
                    try { app.setStatus && app.setStatus(answer, '', 'info') } catch (_) { /* copied all the same */ }
                }
            }
        })()
    }

    /// The call with each secret box it names, `{secret: {address, path}}`, given what is typed
    /// into it - read here, so that it goes from the box to the operation and nowhere else. The
    /// boxes' paths go into `used`, to be emptied once the operation has run, whatever it said.
    withSecrets(call, used) {
        const args = call && call.args
        if (!args || typeof args !== 'object') return call
        const doc = this.app && this.app.currentDocument
        const out = {}
        for (const [name, value] of Object.entries(args)) {
            const secret = value && typeof value === 'object' ? value.secret : undefined
            if (!secret || typeof secret !== 'object') {
                out[name] = value
                continue
            }
            let node = null
            let level = doc
            for (const index of Array.isArray(secret.path) ? secret.path : []) {
                node = Array.isArray(level) ? level[index] : null
                if (!node) break
                level = node.children
            }
            const at = node && this.isSecretBox(node) && Array.isArray(node.__overseer_path) ? node.__overseer_path : null
            const typed = at ? this._typed.get(JSON.stringify(at)) : undefined
            out[name] = typed === undefined ? '' : typed
            if (at) used.push(at)
        }
        return { ...call, args: out }
    }

    /// What an operation answered, into the field its call named, found by the child indices
    /// the answer to the press gave. False when the document no longer has that field.
    writeCallAnswer(into, value) {
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc) || !Array.isArray(into.path) || into.path.length === 0) return false
        let node = null
        let parent = null
        let worked = []
        let level = doc
        for (const index of into.path) {
            node = level && level[index]
            if (!node) return false
            // Worked out as it goes, as a draft's is: a field in a part hidden while it is empty
            // - where an answer usually goes - has not been drawn, and carries no drawn path.
            worked = parent ? this.childPathFor(parent, node, worked) : [node.name || node.node_type || node.type || `root_${index}`]
            parent = node
            level = Array.isArray(node.children) ? node.children : []
        }
        const at = Array.isArray(node.__overseer_path) && node.__overseer_path.length ? node.__overseer_path : worked
        if (!Array.isArray(at) || at.length === 0) return false
        const before = this.getNodeValue(node)
        this.updateNodeValue(node, value)
        // Drawn now, as typing draws what was typed: the answer to the write says what the page
        // already holds, so nothing in it would draw the field again.
        try { this.rerenderSubtree(doc, at) } catch (_) { /* drawn with the next change */ }
        const joined = at.join('/')
        try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
        Promise.resolve(this.app.reevaluateDocumentSelective(
            [joined], [{ path: joined, oldValue: before, newValue: value }]
        )).catch(() => {})
        return true
    }

    /// The narrowings a press asked for - `narrow` - found by the child indices the answer names,
    /// as its folds are.
    applyNarrowings(narrowings) {
        if (!Array.isArray(narrowings) || narrowings.length === 0) return
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return
        for (const one of narrowings) {
            if (!one || !Array.isArray(one.path) || one.path.length === 0) continue
            let level = doc
            let node = null
            for (const index of one.path) {
                node = level && level[index]
                if (!node) break
                level = Array.isArray(node.children) ? node.children : []
            }
            const path = node && Array.isArray(node.__overseer_path)
                ? node.__overseer_path
                : String(one.address || '').split('/').filter(Boolean)
            if (path.length > 0) this.narrowTo(JSON.stringify(path), one.value)
        }
    }

    /// A button that opens a div is drawn pressed while the div is open, so the row says which
    /// of its sections are showing. Kept on the button, and brought up to date by `setFolded`,
    /// which redraws only the div - not the row the button sits in.
    markFoldButton(button, node) {
        const target = this.foldTargetOf(node)
        if (!target) return
        button.__overseerFoldTarget = target
        button.classList.add('overseer-fold-button')
        this.showFoldPressed(button)
    }

    showFoldPressed(button) {
        try {
            const target = button.__overseerFoldTarget
            const doc = this.app && this.app.currentDocument
            const div = Array.isArray(doc) && target ? this.findNodeByPath(doc, target) : null
            if (!div || !this.isFoldable(div)) {
                button.classList.remove('toggled')
                button.removeAttribute('aria-pressed')
                return
            }
            const open = !this.isFolded(div, target)
            button.classList.toggle('toggled', open)
            button.setAttribute('aria-pressed', open ? 'true' : 'false')
        } catch (_) { /* drawn unpressed */ }
    }
}
