import { LIBRARY_ICON } from './shared.js'

// Tags and enums as fields.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class TagEnumMethods {
    /**
     * A set of tags, drawn as what it is rather than as the line it is stored on.
     *
     * The value is a comma-separated set - already a real collection to the evaluator, which
     * can `filter` and `count` it - but it was rendered as a plain string, so a field holding
     * six labels read as forty characters of prose. Here each one gets a chip.
     *
     * `vocabulary` names a keyed list of the tags that exist: its entries supply the label to
     * show and the colour to show it in, so the palette is document data rather than something
     * the renderer decides. Without one the chips take a default colour, which is what an
     * existing document with a bare `tags` field gets.
     *
     * Editing goes through the same path as every other field: the set is written back as the
     * line it came from and `reevaluateDocumentSelective` works out the rest. There is nothing
     * here the server needs to know about.
     */
    /// `own`, when given, is where the value lives instead of the document: `read()` answers the
    /// set as its text and `write(text)` keeps a new one. A textbox with a vocabulary passes the
    /// page's own store, so it picks tags exactly as a tags field does while what is picked stays
    /// in the page - see `createTextboxElement`.
    createTagsElement(node, own = null) {
        const container = document.createElement('div')
        container.className = own ? 'overseer-field textbox-field tags-field' : 'overseer-field tags-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const chips = document.createElement('span')
        chips.className = `tag-chips chip-${this.chipShape(node)}`
        container.appendChild(chips)

        const held = () => String((own ? own.read() : this.getNodeValue(node)) || '')
            .split(',').map(s => s.trim()).filter(Boolean)

        const write = (tags) => {
            if (own) {
                own.write(tags.join(', '))
                return
            }
            // Read before writing: the backend is told what this changed *from* and *to*, and
            // the first of those is gone the moment the node is updated.
            const before = String(this.getNodeValue(node) || '')
            const after = tags.join(', ')
            this.updateNodeValue(node, after)
            try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
            try {
                // The value has to travel, not just the path. What gets written to the file is
                // the text the backend produced, and it can only put this edit into that text
                // if it is told what the edit was - without it the tag shows on screen, the
                // save writes text resolved from content that never had it, and the tag is gone
                // on the next load.
                const path = this.buildNodePath(container).join('/')
                this.app.reevaluateDocumentSelective(
                    [path], [{ path, oldValue: before, newValue: after }]
                )
            } catch (_) {
                try { this.app.reevaluateDocumentSelective([]) } catch (_) {}
            }
        }

        // A box that narrows a list is a view, picked from wherever the document may not be changed.
        const editable = () => (own && own.view) || this.getEffectiveMutableMode(node, container) !== 'false'

        // A box can say how many keys it holds: `limit=1` picks one, the food a record names.
        const stated = own ? Number(this.getParameterValue(node, 'limit')) : NaN
        const limit = Number.isInteger(stated) && stated > 0 ? stated : Infinity
        // And which fields of the vocabulary's entries its picker finds in - unless it narrows a
        // list, where `by` names that list's fields instead.
        const searchBy = own && !own.view
            ? this.pickedField(node, 'by').split(',').map(s => s.trim()).filter(Boolean)
            : []

        const paint = () => {
            chips.textContent = ''
            const vocabulary = this.tagVocabulary(node)
            const placeholder = own ? this.getParameterValue(node, 'placeholder') : null
            if (placeholder && held().length === 0) {
                const hint = document.createElement('span')
                hint.className = 'tag-placeholder'
                hint.textContent = String(placeholder)
                chips.appendChild(hint)
            }
            // Not yet held, and offered - nor the entry this field is part of: a task does not
            // wait on itself.
            const spare = () => {
                const itself = this.entryHolding(container, vocabulary)
                return [...vocabulary.keys()]
                    .filter(tag => !held().includes(tag) && vocabulary.get(tag).offered !== false && !itself(tag))
            }
            for (const tag of held()) {
                const removing = editable()
                    ? () => { write(held().filter(t => t !== tag)); paint() }
                    : null
                const chip = this.fieldChip(node, tag, vocabulary.get(tag), removing)
                if (limit === 1 && editable() && spare().length > 0) {
                    // A box holding one key is changed the way an enum is: its chip is pressed,
                    // and the one picked takes its place.
                    chip.classList.add('enum-choice')
                    chip.addEventListener('click', (event) => {
                        event.stopPropagation()
                        this.offerTags(chip, spare(), vocabulary, (picked) => { write([picked]); paint() }, searchBy)
                    })
                } else {
                    this.letChipReveal(chip, vocabulary.get(tag))
                }
                chips.appendChild(chip)
            }
            if (!editable() || held().length >= limit) return
            // Offered rather than always shown: a hundred tasks each with a picker open is
            // unreadable, and the tags themselves are what you came to look at.
            const add = document.createElement('button')
            add.className = 'tag-add'
            add.textContent = '+'
            add.title = 'add a tag'
            add.addEventListener('click', (event) => {
                event.stopPropagation()
                this.offerTags(add, spare(), vocabulary, (tag) => { write([...held(), tag]); paint() }, searchBy)
            })
            chips.appendChild(add)
        }
        paint()

        // The same baseline a string, a number, a date and a timestamp all get, and the one
        // value field that was not asking for it. Without it the chips sat flush against the
        // edge of whatever held them while every value beside them was inset - plain as soon as
        // a tags field was the leftmost thing in a row.
        //
        // Not the `margin`/`padding` fault recorded separately: that one is a stated padding
        // failing to reach a wrapped value. This was a missing call.
        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * One value out of a list of them: a task's stage, say.
     *
     * A tags field holding exactly one tag, in all but name - the same vocabulary list, the same
     * chip in the same colour - and drawn by the same means, so a stage and a tag look like the
     * family they are. What differs is the choosing: pressing the chip offers every other value,
     * in the order the list gives them, and the one picked replaces it. Held as the plain text of
     * the value, so a formula compares it with `==` like any string.
     *
     * A field can say what happens when it changes, as any field can, with `on change`. With a
     * file to write to, the value travels with the handler and the two are written as one change.
     * Without one, the value is worked in first and the handler asked for after, against the entry
     * it was picked on: the write can move the entry - a list kept in order of stage puts it
     * somewhere else - so the entry is found again by its key.
     */
    createEnumElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field tags-field enum-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const chips = document.createElement('span')
        chips.className = `tag-chips chip-${this.chipShape(node)}`
        container.appendChild(chips)

        const held = () => String(this.getNodeValue(node) ?? '').trim()
        const editable = () => this.getEffectiveMutableMode(node, container) !== 'false'
        // `view="select"` draws the value as a drop-down's box rather than a chip: the same
        // value, picker and write, only drawn as a form's control.
        // `view="segments"` draws every value as a button of one row, the held one pressed.
        const view = String(this.getParameterValue(node, 'view') || '').toLowerCase()
        const asSelect = view === 'select'
        const asSegments = view === 'segments'
        if (asSelect) container.classList.add('enum-select-field')
        if (asSegments) container.classList.add('enum-segments-field')

        const choose = async (after) => {
            const before = held()
            if (after === before) return
            const writing = this.writeEnumValue(node, this.buildNodePath(container), before, after)
            paint()
            await writing
        }

        const paint = () => {
            chips.textContent = ''
            const vocabulary = this.tagVocabulary(node)
            const value = held()
            if (asSegments) {
                chips.appendChild(this.enumSegments(node, container, vocabulary, value, editable(), choose))
                return
            }
            let chip
            const shown = this.shownText(node)
            if (shown !== null) {
                // Its text in place of the chip, pressed as the chip would be.
                chip = document.createElement('span')
                chip.className = 'tag-chip enum-shown'
                this.setTextWithIcons(chip, shown, node)
            } else if (value) {
                // A box says the name in full, whatever `chip="icon"` asks of a chip.
                chip = asSelect
                    ? this.tagChip(value, vocabulary.get(value), null)
                    : this.fieldChip(node, value, vocabulary.get(value), null)
                if (!vocabulary.has(value)) chip.title = 'not one of the values this field lists'
            } else {
                // A placeholder stated empty is a place to press with nothing in it: a column
                // most of whose rows hold nothing - an item with no parent - is not a column of
                // dashes.
                const said = this.getParameterValue(node, 'placeholder')
                chip = document.createElement('span')
                chip.className = 'tag-chip tag-placeholder'
                this.setTextWithIcons(chip, said === null || said === undefined ? '—' : String(said))
            }
            if (asSelect) chip = this.selectBox(chip)
            chips.appendChild(chip)
            // Values not to offer just now, usually worked out: a task cannot be finished while
            // anything under it is still open, and the picker is where that is said.
            const withheld = new Set(String(this.getParameterValue(node, 'withhold') ?? '')
                .split(',').map(s => s.trim()).filter(Boolean))
            const others = [...vocabulary.keys()]
                .filter(v => v !== value && !withheld.has(v) && vocabulary.get(v).offered !== false)
            const empty = value ? this.enumEmptyChoice(node) : null
            if (!editable() || (others.length === 0 && empty === null)) {
                // Nothing to pick, so a press shows what the value stands for instead.
                if (value) this.letChipReveal(chip, vocabulary.get(value))
                return
            }
            chip.classList.add('enum-choice')
            if (!chip.dataset.fullChip) chip.title = chip.title ? `${chip.title} - press to change` : 'press to change'
            chip.addEventListener('click', (event) => {
                event.stopPropagation()
                // Nor the entry this field is part of: an item is not its own parent.
                const itself = this.entryHolding(container, vocabulary)
                this.offerTags(chip, others.filter(v => !itself(v)), vocabulary, (picked) => { choose(picked) }, [], empty)
            })
        }
        paint()

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * What the empty choice of a `clearable` enum reads - its placeholder, or a dash where that
     * says nothing, since a choice in a picker must show something to be pressed - or null for an
     * enum that offers none. Only a field that asks for it can be emptied: most enums - a stage -
     * always hold one of their values.
     */
    enumEmptyChoice(node) {
        const clearable = this.getParameterValue(node, 'clearable')
        if (!(clearable === true || String(clearable).toLowerCase() === 'true')) return null
        const said = this.getParameterValue(node, 'placeholder')
        return said === null || said === undefined || String(said) === '' ? '—' : String(said)
    }

    /**
     * The row an enum drawn as `view="segments"` shows in place of its chip: a button for each
     * value the picker would offer, in the list's order, the held one pressed and filled with its
     * own colour or the accent. What `withhold` names is drawn but cannot be pressed, and nothing
     * can when the field may not be changed; a held value the list does not have presses none.
     */
    enumSegments(node, container, vocabulary, value, editable, choose) {
        const row = document.createElement('span')
        row.className = 'enum-segments'
        row.setAttribute('role', 'group')
        const withheld = new Set(String(this.getParameterValue(node, 'withhold') ?? '')
            .split(',').map(s => s.trim()).filter(Boolean))
        const itself = this.entryHolding(container, vocabulary)
        const empty = this.enumEmptyChoice(node)
        if (empty !== null) {
            const segment = document.createElement('button')
            segment.type = 'button'
            segment.className = 'enum-segment enum-segment-empty'
            segment.dataset.tag = ''
            const name = document.createElement('span')
            name.className = 'chip-name'
            this.setTextWithIcons(name, empty)
            segment.appendChild(name)
            const chosen = value === ''
            segment.setAttribute('aria-pressed', chosen ? 'true' : 'false')
            if (chosen) segment.classList.add('chosen')
            if (!editable) segment.disabled = true
            segment.addEventListener('click', (event) => {
                event.stopPropagation()
                if (segment.disabled || chosen) return
                choose('')
            })
            row.appendChild(segment)
        }
        for (const [tag, known] of vocabulary) {
            if (tag !== value && (known.offered === false || itself(tag))) continue
            const segment = document.createElement('button')
            segment.type = 'button'
            segment.className = 'enum-segment'
            segment.dataset.tag = tag
            if (typeof known.icon === 'string' && LIBRARY_ICON.test(known.icon.trim())) {
                const icon = this.createIconElement(known.icon.trim())
                icon.classList.add('chip-icon')
                segment.appendChild(icon)
            }
            const name = document.createElement('span')
            name.className = 'chip-name'
            this.setTextWithIcons(name, known.name || tag)
            segment.appendChild(name)
            if (known.hover) segment.title = String(known.hover)
            const chosen = tag === value
            segment.setAttribute('aria-pressed', chosen ? 'true' : 'false')
            if (chosen) {
                segment.classList.add('chosen')
                if (known.colour) {
                    segment.style.backgroundColor = known.colour
                    segment.style.color = this.readableOn(known.colour)
                }
            }
            if (!chosen && withheld.has(tag)) segment.classList.add('enum-segment-held')
            if (!editable || (!chosen && withheld.has(tag))) segment.disabled = true
            segment.addEventListener('click', (event) => {
                event.stopPropagation()
                if (segment.disabled || chosen) return
                choose(tag)
            })
            row.appendChild(segment)
        }
        return row
    }

    /**
     * The box an enum drawn as `view="select"` shows in place of its chip: what the chip says -
     * the entry's icon and name, a placeholder, an unlisted value - in the field's own colours,
     * so the choice reads as a form's control rather than a label. The caret is the stylesheet's,
     * drawn only while there is something to pick.
     */
    selectBox(chip) {
        const box = document.createElement('span')
        box.className = 'enum-select'
        if (chip.dataset.tag !== undefined) box.dataset.tag = chip.dataset.tag
        if (chip.classList.contains('tag-placeholder')) box.classList.add('enum-select-empty')
        if (chip.classList.contains('tag-unknown')) box.classList.add('tag-unknown')
        if (chip.title) box.title = chip.title
        while (chip.firstChild) box.appendChild(chip.firstChild)
        return box
    }

    /**
     * Send a ticked box's value with the handlers it has for the tick, as one instruction, when
     * there is a file - as a typed value and a picked enum go. Says whether it did; otherwise the
     * box writes its value the way it always has - straight away, since whether to send is
     * decided before anything is waited for.
     *
     * The value goes with the first handler only, and those after it run on what that wrote.
     * Written first and the handlers asked for after, a box's value and its handler's write were
     * two changes that raced, and a `checkbox` came back holding the text `"true"`.
     */
    sendTickWithHandlers(node, container, checked, events) {
        const declared = events.filter((ev) => this.declaresEvent(node, ev))
        if (declared.length === 0 || !this.app || !this.app.currentFile) return false
        const path = this.buildNodePath(container)
        const holder = { dataset: { path: JSON.stringify(path) } }
        const tick = [{ path: path.join('/'), oldValue: !checked, newValue: checked }]
        ;(async () => {
            for (const [i, ev] of declared.entries()) {
                try {
                    const taken = await this.emitEvent(node, holder, ev, i === 0 ? { Boolean: checked } : undefined)
                    if (i > 0 || taken !== false) continue
                    // Refused, and said: the tick was not written, and there is nothing for the
                    // handlers after it to follow.
                    if (typeof this._lastSaid === 'string') this.app.takeBackRefused(tick, this._lastSaid)
                    return
                } catch (e) {
                    if (i === 0 && this.takeBackUnpressed(tick, e)) return
                }
            }
        })()
        return true
    }

    /**
     * Write one value into an enum field, as picking it does - from its chip, or by dropping its
     * entry in another column of a board - or into a number drawn as icons, as pressing one does.
     *
     * The value is put in the document here first, so whatever shows it can be drawn straight
     * away. Then, when the field has an `on change` and there is a file, the value and what its
     * handler does go as one instruction: as two, taking back the second left the first, and a
     * task picked as finished came back on the list still saying finished. Otherwise the value is
     * written, and the handler asked for afterwards, of the entry the value was picked on -
     * wherever the write has put it since.
     */
    async writeEnumValue(node, path, before, after) {
        const anchor = this._anchorForPath(path)
        this.updateNodeValue(node, after)
        try { this.arrangeBoards() } catch (_) { /* never break a write over a view */ }
        try { this.arrangeTrees() } catch (_) { /* never break a write over a view */ }
        try { this.arrangeGrips() } catch (_) { /* never break a write over a view */ }
        if (this.declaresEvent(node, 'change') && this.app.currentFile) {
            try {
                const taken = await this.emitEvent(node, { dataset: { path: JSON.stringify(path) } }, 'change',
                    this.app.coerceToOverseerValue(node, after))
                // Refused by the handler, and said: the value was not written either.
                if (taken === false && typeof this._lastSaid === 'string') {
                    this.app.takeBackRefused([{ path: path.join('/'), oldValue: before, newValue: after }], this._lastSaid)
                }
            } catch (e) {
                this.takeBackUnpressed([{ path: path.join('/'), oldValue: before, newValue: after }], e)
            }
            return
        }
        try { this.app.markDocumentModified && this.app.markDocumentModified() } catch (_) {}
        try {
            // With the value - see the note in `createTagsElement`. Waited for, unlike the
            // other fields, because a handler below may be about to read it from the file.
            const joined = path.join('/')
            const result = await this.app.reevaluateDocumentSelective(
                [joined], [{ path: joined, oldValue: before, newValue: after }]
            )
            // Taken back and said by then, and nothing changed for a handler to be told of.
            if (result && result.refused) return
        } catch (_) {
            try { await this.app.reevaluateDocumentSelective([]) } catch (_) {}
        }
        const now = anchor ? this._pathFromAnchor(anchor) : path
        if (!now) return
        try { await this.emitEvent(node, { dataset: { path: JSON.stringify(now) } }, 'change') } catch (_) {}
    }
}
