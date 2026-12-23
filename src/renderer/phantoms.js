import { DEBUG_MODE, isWrapperNode, kindOf, notSaved, refusalIn, wentUnanswered } from './shared.js'

// Phantom entries: a preview of a list entry that is not written yet, and making it real.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class PhantomMethods {
    // Build a non-persistent preview item based on list's entry template, with key preset.
    _buildPhantomItemPreview(documentArray, listNode, templateName, keyField, keyValue) {
        try {
            // Find template definition by name at document root
            const roots = Array.isArray(documentArray) ? documentArray : []
            let tmpl = null
            if (templateName) {
                // Deep-search for a node with matching name anywhere in the document (DFS)
                const findByName = (nodes, name) => {
                    if (!Array.isArray(nodes)) return null
                    for (const n of nodes) {
                        if (!n) continue
                        if (n.name === name) return n
                        const found = findByName(n.children || [], name)
                        if (found) return found
                    }
                    return null
                }
                tmpl = findByName(roots, templateName) || null
                // A list a document inherits names its entry template where the base declares
                // it, `/.../calories_template.os/DayRecord`, and the base's nodes are part of the
                // resolved tree under their own name.
                const last = templateName.split('/').pop()
                if (!tmpl && last && last !== templateName) tmpl = findByName(roots, last) || null
            }
            // If no template found, create a minimal generic container
            const preview = tmpl ? JSON.parse(JSON.stringify(tmpl)) : { name: templateName || 'Item', node_type: 'div', parameters: {}, children: [] }
            // Ensure key field child exists and has the keyValue
            if (!preview.children) preview.children = []
            // The key field may sit in an unnamed row of the template, beside the day's buttons.
            let keyChild = this.columnField(preview, keyField)
            if (!keyChild) {
                keyChild = { name: keyField, node_type: 'string', parameters: {}, children: [] }
                preview.children.unshift(keyChild)
            }
            if (!keyChild.parameters) keyChild.parameters = {}
            // Coerce key value to match key field type when possible
            const ty = kindOf(keyChild)
            const toDate = (s) => {
                const str = String(s || '')
                // Accept YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD or RFC3339
                const m = str.match(/^(\d{4})[./-](\d{2})[./-](\d{2})(?:.*)?$/)
                if (m) return `${m[1]}-${m[2]}-${m[3]}`
                const d = new Date(str); if (!isNaN(d.getTime())) {
                    const pad = (n) => String(n).padStart(2, '0')
                    return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}`
                }
                return String(str)
            }
            const toTs = (s) => {
                const str = String(s || '')
                // If already RFC3339-like keep it, else assume day precision start of day UTC
                if (/^\d{4}-\d{2}-\d{2}T/.test(str)) return str
                const d = toDate(str)
                return `${d}T00:00:00Z`
            }
            const toNum = (s, f=false) => {
                const n = f ? parseFloat(String(s)) : parseInt(String(s), 10)
                return isNaN(n) ? null : n
            }
            let coerced
            switch (ty) {
                case 'date':
                    // Store as String normalized to YYYY-MM-DD so tests and existing data match
                    coerced = { String: toDate(keyValue) }
                    break
                case 'timestamp':
                    // Store as String day-precision (YYYY-MM-DD) for consistency with existing documents
                    coerced = { String: toDate(keyValue) }
                    break
                case 'int':
                case 'integer': {
                    const n = toNum(keyValue, false)
                    coerced = n === null ? { String: String(keyValue) } : { Integer: n }
                    break
                }
                case 'float': {
                    const n = toNum(keyValue, true)
                    coerced = n === null ? { String: String(keyValue) } : { Float: n }
                    break
                }
                case 'bool':
                case 'boolean': {
                    const s = String(keyValue).toLowerCase()
                    if (s === 'true' || s === 'false') coerced = { Boolean: s === 'true' }
                    else coerced = { String: String(keyValue) }
                    break
                }
                default:
                    coerced = (typeof keyValue === 'number') ? { Integer: keyValue } : { String: String(keyValue) }
            }
            // Assign coerced value and also override any stale computed value coming from the template
            // so the preview displays the selected key immediately (even if template had $today()).
            keyChild.parameters.value = coerced
            try { keyChild.parameters._computed_value = coerced } catch(_) {}
            // Reflect that this is a template-derived instance for styling/layout if needed
            preview.parameters = Object.assign({}, preview.parameters || {}, { _from_template: true })

            // Clean any stale computed shadows copied from the template to avoid misleading values in preview
            const scrubComputed = (node) => {
                if (!node || typeof node !== 'object') return
                if (node.parameters && typeof node.parameters === 'object') {
                    try { if ('_computed_value' in node.parameters) delete node.parameters._computed_value } catch(_) {}
                    try { if ('_computed_fallback' in node.parameters) delete node.parameters._computed_fallback } catch(_) {}
                }
                const ch = Array.isArray(node.children) ? node.children : []
                for (const c of ch) scrubComputed(c)
            }
            scrubComputed(preview)

            return preview
        } catch(_) { return { name: templateName || 'Item', node_type: 'div', parameters: {}, children: [] } }
    }

    /// The path that reaches a child, given the path that reaches its parent.
    ///
    /// A wrapper adds nothing. A div with no name of its own is there to arrange what is inside
    /// it, and nothing addresses it - the same rule the resolver and the serializer use, which
    /// is `is_hierarchy_transparent` together with having no name, or a name that is only the
    /// node type said twice.
    ///
    /// Where siblings share a name an ordinal tells them apart. Asked of one place rather than
    /// written out twice, because it was written out twice: a phantom preview built its
    /// children's paths without this, so an unnamed row of buttons contributed a segment called
    /// `div`, and the press that followed named a node the document does not have. Nothing
    /// failed - the backend looks for an `on click` where it is told, finds none, and answers
    /// with the document untouched - so the button simply did nothing.
    ///
    /// The ordinal is counted across the whole level, as `addressing::Level` counts it in the
    /// engine: everything the addressing parent holds, with wrappers looked through. Two cards
    /// each in a row of their own are `card` and `card#1`. Counted inside the row instead, both
    /// were `card`, and a press in the second card ran the first card's handler.
    childPathFor(parent, child, path) {
        const owner = this.isWrapperNode(parent) ? this.levelOwnerOf(parent, path) : parent
        if (child && typeof child === 'object' && owner) this.levelOwners.set(child, owner)
        if (this.isWrapperNode(child)) return path
        const segBase = (child.name || child.node_type || child.type || 'child')
        const sharing = this.sameNamedBefore(owner, child, segBase)
            ?? this.sameNamedBefore(parent, child, segBase)
            ?? 0
        return [...path, sharing > 0 ? `${segBase}#${sharing}` : segBase]
    }

    /// The path of a node at the top of the document. The top is a level like any other, as the
    /// engine's `addressing::top_step` has it: a wrapper there is no step, and a repeated name is
    /// counted through the wrappers. A wrapper's path was its type, `div`, and the engine no
    /// longer finds anything by such a step.
    topPathFor(doc, node) {
        const level = Array.isArray(doc) ? doc : [doc]
        return this.childPathFor({ children: level }, node, [])
    }

    /// Whether a node is only layout: a div with no name of its own, or a name that is only its
    /// type said twice. No address names it, so what it holds belongs to its parent's level.
    isWrapperNode(node) {
        return isWrapperNode(node)
    }

    /// The nodes whose children a wrapper's children are numbered among, remembered as each walk
    /// passes down - every walk that builds paths goes from the top, so a wrapper has been met as
    /// a child before its own children are. Weak, so a document read again leaves nothing behind.
    get levelOwners() {
        if (!this._levelOwners) this._levelOwners = new WeakMap()
        return this._levelOwners
    }

    /// The node that owns a wrapper's level. A wrapper not met on the way down - one at the top of
    /// the document, or a part drawn by itself - is found from the path, which a wrapper adds no
    /// step to and so still names the owner; at the top that is the document itself.
    levelOwnerOf(wrapper, path) {
        const known = this.levelOwners.get(wrapper)
        if (known) return known
        const doc = this.app && this.app.currentDocument
        if (!Array.isArray(doc)) return null
        if (!Array.isArray(path) || path.length === 0) return { children: doc }
        try { return this.findNodeByPath(doc, path) } catch (_) { return null }
    }

    /// How many nodes called `name` come before `child` in `owner`'s level, wrappers looked
    /// through; null when the level does not hold `child`, so the caller can ask another.
    sameNamedBefore(owner, child, name) {
        const nodes = owner && Array.isArray(owner.children) ? owner.children : null
        if (!nodes) return null
        let count = 0
        const walk = (level) => {
            for (const node of level) {
                if (!node) continue
                if (node === child) return true
                if (this.isWrapperNode(node)) {
                    if (Array.isArray(node.children) && walk(node.children)) return true
                } else if ((node.name || node.node_type || node.type) === name) {
                    count += 1
                }
            }
            return false
        }
        return walk(nodes) ? count : null
    }

    /// What a key reads as, once the list's `keyPrecision` has had its say.
    ///
    /// A day-precision history holds `2026-08-04` and is pointed at by a timestamp that may carry
    /// an hour, so the two are compared as the day they fall on. Lifted out of the link resolver
    /// because making a preview real has to find the entry the resolver failed to find, and two
    /// copies of this would eventually disagree about which entry a key names.
    keyReadsAs(precision, value) {
        try {
            if (value === null || value === undefined) return ''
            const said = String(value)
            if (!precision) return said
            const p = String(precision).toLowerCase()
            if (p === 'day' || p === 'days') {
                // Accept YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD, or RFC3339 strings
                const m = said.match(/^(\d{4})[./-](\d{2})[./-](\d{2})(?:.*)?$/)
                if (m) return `${m[1]}-${m[2]}-${m[3]}`
                const d = new Date(said)
                if (!isNaN(d.getTime())) {
                    const pad = (n) => String(n).padStart(2, '0')
                    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
                }
                return said
            }
            return said
        } catch (_) { return String(value) }
    }

    /// The entry of this list whose key reads as `key`, if it has one.
    entryKeyed(listNode, keyField, key) {
        const precisionRaw = listNode?.parameters?.keyPrecision
            ?? listNode?.parameters?._computed_keyPrecision
        const precision = (precisionRaw && typeof precisionRaw === 'object')
            ? precisionRaw.String : precisionRaw
        const wanted = this.keyReadsAs(precision, key)
        // An empty key names no entry. Read as '', it would otherwise match the first entry
        // that has no key field to read.
        if (wanted === '') return null
        const children = Array.isArray(listNode?.children) ? listNode.children : []
        return children.find((entry) => {
            const field = this.columnField(entry, keyField)
            const held = field?.parameters
                ? (field.parameters._computed_value ?? field.parameters.value)
                : undefined
            const plain = (held && typeof held === 'object')
                ? (held.String ?? held.Timestamp ?? held.Date ?? held.Integer ?? held.Float ?? held.Boolean)
                : held
            return this.keyReadsAs(precision, plain) === wanted
        }) || null
    }

    /// Make the preview real: ask for the entry at this key, and carry the edit that asked.
    ///
    /// A view onto a key the list lacks shows the template as a preview. The moment a field in it
    /// is edited the entry has to exist, at that key, and the edit has to land on it - and from
    /// then on the view is an ordinary view onto an ordinary entry.
    ///
    /// The page used to do all of that in its own copy of the document and leave the whole text
    /// to be saved over the file. Three things were wrong with that beyond the write itself:
    /// asked twice it made two entries at one key, on prepending it wrote values into the entries
    /// that were already there - looking for a child named `weight`, by that name - and the entry
    /// it made carried no mark saying it was new, so `freeze=true` never fired on a day created
    /// this way while a day the bot created froze correctly.
    ///
    /// One instruction says the whole sentence instead, against whatever the file holds at that
    /// moment. Doing nothing when the entry is already there is the same sentence rather than a
    /// special case, which is what lets a view stop caring whether what it shows was a preview.
    ///
    /// `options.value` is the edit, already shaped as a value, and it travels with the making so
    /// the two are one change: one file write, one press of Undo.
    async _materializePhantomAndComputePath(meta, options = {}) {
        // Said out loud, every one of them. A preview that cannot be made real leaves the
        // press naming a node the document has not got, and the only thing said about that is
        // the backend's "owner node not found" - which reports where the press landed and
        // nothing at all about why it was sent there. Three rounds of guessing went into
        // finding that out once.
        const gaveUp = (why, extra) => {
            try { console.warn('[Overseer] the preview could not be made real:', why, extra || '') } catch (_) {}
            return null
        }
        try {
            if (!this.app || !this.app.currentDocument) return gaveUp('no document is open')
            const listPathArr = Array.isArray(meta.listPath) ? meta.listPath : []
            if (listPathArr.length === 0) return gaveUp('the view does not say which list', meta)
            const listNode = this.findNodeByPath(this.app.currentDocument, listPathArr)
            if (!listNode || (listNode.node_type || '').toLowerCase() !== 'list') {
                return gaveUp('nothing at that path is a list', listPathArr.join('/'))
            }

            // What the list is keyed by and what its entries are made from, where the link did
            // not say.
            const said = (v, fallback) => {
                if (typeof v === 'string') return v
                if (v && typeof v === 'object') {
                    if (v.Template !== undefined) return String(v.Template)
                    if (v.String !== undefined) return String(v.String)
                }
                return fallback
            }
            const keyField = meta.keyField
                || said(listNode.parameters?.key ?? listNode.parameters?._computed_key, 'id')
            let template = meta.templateName || said(listNode.parameters?.entry, null)
            if (template && template.startsWith('<') && template.endsWith('>')) {
                template = template.slice(1, -1)
            }
            if (!template) return gaveUp('the list does not say what its entries are made from')

            // A document with no address cannot be written to, and this is a write - the same as
            // every other change the page makes. Making the entry in the page's own copy instead
            // is what this replaced; keeping that as a second path is how two would drift apart.
            if (!this.app.currentFile) {
                return gaveUp('the document has no address to write to')
            }

            // Named relative to the entry, which is how the instruction takes them. The ordinals
            // the preview path carries are about where a field sat in the preview and mean
            // nothing to a list that has never held this entry.
            const tail = (Array.isArray(meta.tailSegments) ? meta.tailSegments : [])
                .map((seg) => String(seg).split('#')[0])
                .filter((seg) => seg.length > 0)
            const fields = {}
            if (options.value !== undefined && options.value !== null && tail.length > 0) {
                fields[tail.join('/')] = options.value
            }

            const asAValue = (plain) => {
                if (plain && typeof plain === 'object') return plain
                if (typeof plain === 'boolean') return { Boolean: plain }
                if (typeof plain === 'number') {
                    return Number.isInteger(plain) ? { Integer: plain } : { Float: plain }
                }
                return { String: String(plain ?? '') }
            }
            // One spelling of each name, and it matters.
            //
            // The older commands take their arguments at the top level, where the backend reads
            // either spelling, and the page sends both for safety. These arrive inside one
            // object that the backend reads as a struct whose fields accept the other spelling
            // as an alias - and to that, both at once is a *duplicate field*. The whole request
            // is refused, the refusal becomes a null, the preview is never made real, and the
            // press that follows names a node the document has not got. Which is silence, and
            // it cost three rounds of looking in the wrong place.
            const wanted = {
                list_path: listPathArr,
                key_field: keyField,
                key_value: asAValue(meta.keyValue),
                template,
                // `append` or `prepend`, as `phantom-materialize` said it.
                position: options.position || 'append',
                fields,
            }
            // A press that asked for the entry runs in the same instruction, named from the entry
            // down: two instructions were two file writes, and two steps to take back for one
            // press. `options.answered` tells the caller it has run, so it is not sent again.
            if (options.press) {
                wanted.then = { within: tail, event: options.press.event, typed: options.press.typed || [] }
            }

            // Said out loud for the same reason the edit and press paths say it: a save left over
            // from an earlier change must not go out on top of this write.
            this.app._writingByInstruction = (this.app._writingByInstruction || 0) + 1
            let update = null
            try {
                update = await this.ask('ensure_overseer_entry', {
                    path: this.app.currentFile,
                    ...this.app.showing?.(),
                    wanted,
                }).catch((e) => {
                    // The sentence, for whoever asked to show it.
                    const said = refusalIn(e)
                    if (said !== null) options.refused = said
                    else if (wentUnanswered(e)) options.refused = notSaved(e)
                    if (DEBUG_MODE) console.warn('[Overseer] the entry was refused', e)
                    return null
                })
            } finally {
                this.app._writingByInstruction -= 1
            }
            if (!update) return gaveUp('the backend refused to make the entry', wanted)
            if (options.press) options.answered = update

            // Written as part of making it, so nothing is waiting to be saved - and the answer
            // says what the file now holds, which the page has to take on or its next save is
            // refused for being built on a document it moved.
            try { this.app.alreadyWritten && this.app.alreadyWritten(update) } catch (_) {}
            // Two shapes of answer, and this needs both.
            //
            // A change is described as a delta when the backend still holds the document it last
            // worked out for this exact text. It does not when the document was worked out for a
            // viewer rather than plainly - and a guarded field makes that so for anybody who has
            // moved the day, which is everybody who reaches a day the history has not got. Then
            // the answer is the whole document, and taking only the delta meant taking nothing:
            // the page never learned the entry existed, the search for it by key found nothing,
            // and the press that followed kept its preview path and named a node the document
            // does not have. Silently, because that is how a press that names nothing fails.
            // Two shapes of answer, and this needs both.
            //
            // A change is described as a delta when the backend still holds the document it last
            // worked out for this exact text. It does not when the document was worked out for a
            // viewer rather than plainly - and a guarded field makes that so for anybody who has
            // moved the day, which is everybody who reaches a day the history has not got. Then
            // the answer is the whole document, and taking only the delta meant taking nothing:
            // the page never learned the entry existed, the search for it by key found nothing,
            // and the press that followed kept its preview path and named a node the document
            // does not have. Silently, because that is how a press that names nothing fails.
            if (Array.isArray(update.changes)) {
                this.app.tookTheText(update)
                try {
                    const touched = this.app.applyDocumentChanges(
                        this.app.currentDocument, update.changes)
                    this.repaintNodes(touched, this.app.currentDocument)
                } catch (e) {
                    if (DEBUG_MODE) console.warn('[Overseer] repaint after making the entry failed', e)
                }
            } else if (Array.isArray(update.nodes)) {
                this.app.tookTheText(update)
                const older = this.app.currentDocument
                try { this._tagGuardedChangesAfterBackendUpdate(older, update.nodes) } catch (_) {}
                try {
                    if (typeof this.app._applyResolvedDocumentWithFormulaPreservation === 'function') {
                        this.app._applyResolvedDocumentWithFormulaPreservation(update.nodes)
                    } else {
                        this.app.currentDocument = update.nodes
                    }
                } catch (_) { this.app.currentDocument = update.nodes }
                // The whole document moved, so the whole of it is drawn again. Making an entry
                // real happens once, when a day is first written to, so this is not a cost
                // anything pays twice.
                try { this.renderDocument(this.app.currentDocument) } catch (e) {
                    if (DEBUG_MODE) console.warn('[Overseer] redraw after making the entry failed', e)
                }
            } else if (DEBUG_MODE) {
                console.warn('[Overseer] the entry was made but the answer described nothing')
            }

            // Found by its key rather than by where it went. A keyed list is written at either
            // end, and which end is the document's business rather than something to assume from
            // here - the same reading of the key that failed to find it a moment ago.
            const listNow = this.findNodeByPath(this.app.currentDocument, listPathArr)
            const entry = this.entryKeyed(listNow, keyField, meta.keyValue)
            if (!entry) {
                return gaveUp('the entry was made but cannot be found by its key', {
                    key: meta.keyValue,
                    keyField,
                    holds: (listNow?.children || []).length,
                    answered: Array.isArray(update.changes) ? 'changes'
                        : (Array.isArray(update.nodes) ? 'the whole document' : 'nothing'),
                })
            }
            const siblings = Array.isArray(listNow.children) ? listNow.children : []
            const at = siblings.indexOf(entry)
            const sharing = siblings.slice(0, at).filter((s) => s && s.name === entry.name).length
            const entrySeg = sharing > 0 ? `${entry.name}#${sharing}` : entry.name
            const realPath = listPathArr.concat([entrySeg], tail).join('/')
            try {
            } catch (_) { /* best-effort */ }
            return realPath
        } catch (e) { return gaveUp('it went wrong', e) }
    }
}
