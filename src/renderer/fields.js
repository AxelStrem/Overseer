import {
    DEBUG_MODE, ICON_IN_TEXT, CHIP_IN_TEXT, MAY_HOLD_A_CHIP, textWithoutIcons, imageBeside,
    audioBeside, documentImageAddress, showDocumentImage, documentAudioAddress, audioPlayerHtml,
    iconAttributes, nameHtml, NAME_MARKUP, linkPreview
} from './shared.js'

// What `limit=` can ask of a number drawn as icons.
const MOST_ICONS_IN_A_ROW = 100

// A `create*Element` for each kind of field.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class FieldMethods {
    /**
     * Black or white, whichever can be read on this background.
     *
     * The document picks the colours and has no way to say what to write on them, so this is
     * worked out rather than asked for. Perceived brightness rather than a plain average: a
     * saturated blue and a saturated yellow average the same and want opposite ink.
     */
    readableOn(colour) {
        // Kept by colour: a page of comments draws hundreds of chips in a handful of colours, and
        // each answer costs a style recalculation.
        if (!this._readable) this._readable = new Map()
        if (!this._readable.has(colour)) this._readable.set(colour, this._readableOn(colour))
        return this._readable.get(colour)
    }

    _readableOn(colour) {
        try {
            const probe = document.createElement('span')
            probe.style.color = colour
            document.body.appendChild(probe)
            const computed = getComputedStyle(probe).color
            probe.remove()
            const [r, g, b] = (computed.match(/\d+/g) || ['0', '0', '0']).map(Number)
            return (0.299 * r + 0.587 * g + 0.114 * b) > 140 ? '#101010' : '#f5f5f5'
        } catch (_) {
            return '#f5f5f5'
        }
    }

    createStringElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field string-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        this.setTextWithIcons(value, this.shownText(node) ?? (this.getNodeValue(node) || ''), node)
        
        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', () => {
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            this.makeFieldEditable(value, node)
        })

        if (this.holdsAColour(node)) {
            // One row, the square before the code: a field stacks what it holds.
            const row = document.createElement('span')
            row.className = 'colour-value'
            row.appendChild(this.colourSwatch(node, value))
            row.appendChild(value)
            container.appendChild(row)
        } else if (this.showsAPreview(node)) {
            container.classList.add('link-preview-field')
            container.appendChild(this.linkPreviewCard(node, value))
            container.appendChild(value)
        } else {
            container.appendChild(value)
        }

    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// How a string or a textbox is shown: its `view=`, else the old `kind=`, read on while it is
    /// reported.
    shownAs(node) {
        return this.getParameterValue(node, 'view') ?? this.getParameterValue(node, 'kind')
    }

    /// A string or a textbox saying `view="color"`: what it holds is a colour, written `#rrggbb`.
    holdsAColour(node) {
        return String(this.shownAs(node) ?? '').trim().toLowerCase() === 'color'
    }

    /// A string saying `view="preview"`: what it holds is a link to a page, drawn as the page's
    /// picture and title.
    showsAPreview(node) {
        return String(this.shownAs(node) ?? '').trim().toLowerCase() === 'preview'
    }

    /**
     * The card a link to a page is drawn as: the page's picture and its title, which open the
     * page. The server reads the page - see `link_preview.rs` - and only once the field comes into
     * view, so a long list asks for the cards it shows. Until the answer comes, and for a page that
     * cannot be read, the field is its plain address. The address stays under the card where the
     * field may be changed, to be edited as any string is; a field that may not be shows the card
     * alone.
     */
    linkPreviewCard(node, value) {
        const card = document.createElement('a')
        card.className = 'link-preview'
        card.target = '_blank'
        card.rel = 'noopener noreferrer'
        card.referrerPolicy = 'no-referrer'
        card.hidden = true
        let shown = null
        const draw = async () => {
            const address = (value.textContent || '').trim()
            if (address === shown) return
            shown = address
            const answer = await linkPreview(address)
            // Changed while it was being read: the newer address draws its own.
            if (shown !== address) return
            card.replaceChildren()
            const field = value.parentElement
            if (!answer) {
                card.hidden = true
                if (field) field.classList.remove('link-previewed')
                return
            }
            card.href = address
            card.title = address
            if (answer.image) {
                const picture = document.createElement('img')
                picture.className = 'link-preview-image'
                picture.src = answer.image
                picture.alt = ''
                picture.referrerPolicy = 'no-referrer'
                picture.loading = 'lazy'
                picture.addEventListener('error', () => picture.remove())
                card.appendChild(picture)
            }
            const words = document.createElement('span')
            words.className = 'link-preview-words'
            const title = document.createElement('span')
            title.className = 'link-preview-title'
            title.textContent = answer.title || address
            const host = document.createElement('span')
            host.className = 'link-preview-host'
            try { host.textContent = new URL(address).hostname.replace(/^www\./, '') } catch (_) {}
            words.append(title, host)
            card.appendChild(words)
            card.hidden = false
            if (field) {
                field.classList.add('link-previewed')
                field.classList.toggle('link-preview-fixed', this.getEffectiveMutableMode(node, value) === 'false')
            }
        }
        // The value is painted again in place when it changes; the card follows it.
        try {
            new MutationObserver(() => { if (shown !== null) draw() })
                .observe(value, { childList: true, characterData: true, subtree: true })
        } catch (_) {}
        if (typeof IntersectionObserver === 'function') {
            const seen = new IntersectionObserver((entries) => {
                if (!entries.some(e => e.isIntersecting)) return
                seen.disconnect()
                draw()
            }, { rootMargin: '200px' })
            seen.observe(value)
        } else {
            queueMicrotask(draw)
        }
        return card
    }

    /// The colour a code names, as the browser's picker spells it, or null for anything else.
    /// The picker reads and writes only `#rrggbb`; a short `#rgb` is the same colour spelled out.
    colourCode(text) {
        const s = String(text ?? '').trim().toLowerCase()
        if (/^#[0-9a-f]{6}$/.test(s)) return s
        if (/^#[0-9a-f]{3}$/.test(s)) return '#' + [...s.slice(1)].map(c => c + c).join('')
        return null
    }

    /**
     * The colour a string holds, shown as one beside its code, and picked rather than typed.
     *
     * The swatch is the browser's own colour input, made invisible and laid over a filled square,
     * so a tap opens the native picker on the desktop and on a phone alike. What is picked is
     * written exactly as a typed code is - the field's editor is opened, given the value and
     * finished - so mutability, a guarded edit and `on change` all hold without a second path.
     * The code beside it is still there to read, and still edited with a double tap.
     */
    colourSwatch(node, value) {
        const swatch = document.createElement('span')
        swatch.className = 'colour-swatch'
        const paint = (text) => {
            const code = this.colourCode(text)
            swatch.style.backgroundColor = code || ''
            // A value that is not a colour is drawn as an empty square, not guessed at.
            swatch.classList.toggle('colour-unset', !code)
            swatch.title = code ? code : 'not a colour code'
        }
        paint(value.textContent)

        const picker = document.createElement('input')
        picker.type = 'color'
        picker.className = 'colour-picker'
        picker.value = this.colourCode(value.textContent) || '#000000'
        const unchangeable = () => this.getEffectiveMutableMode(node, value) === 'false'
            || this.passesItsTapsOn(value, node)
        picker.addEventListener('click', (event) => {
            // Mutability is read on the tap, not when drawn: until it is in the page the swatch
            // has no surroundings to inherit it from.
            event.stopPropagation()
            if (unchangeable()) event.preventDefault()
        })
        picker.addEventListener('change', () => {
            if (unchangeable()) return
            const picked = picker.value
            if (picked === this.colourCode(value.textContent)) return
            if (this.getEffectiveMutableMode(node, value) === 'guarded') {
                try { value.setAttribute('data-guarded-edit', '1') } catch (_) {}
            }
            paint(picked)
            const editor = this.makeFieldEditable(value, node)
            editor.input.value = picked
            editor.finish()
        })
        swatch.appendChild(picker)
        return swatch
    }

    /**
     * A box to type into.
     *
     * A string is edited with a double tap on a value that is mostly for reading, which is right
     * for a string and wrong for something whose whole purpose is to be filled in - a form, above
     * all, where every field is empty and an empty string is a few pixels wide. This is drawn as
     * the box it is and takes the cursor with one tap.
     *
     * What is typed belongs to the page and is never written to the file. The file says what the
     * box starts with, through the usual means - a value, or a formula - and that is all it ever
     * says. The text is held here by path, so a repaint does not lose it, and sent along with a
     * press, which is the only time the backend sees it: `append (from=...)` copying a form into a
     * new entry is what it is for. A press that copied a box says so, and the box is emptied - see
     * `emptyTextboxes`.
     */
    createTextboxElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field textbox-field'

        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

        const input = document.createElement('input')
        const key = JSON.stringify(Array.isArray(node.__overseer_path) ? node.__overseer_path : [])
        // A secret box - a password - is masked, and what is typed into it goes to no press: only
        // to the operation a `call` names it for - see `runCalls`.
        const secret = this.isSecretBox(node)
        if (secret) {
            this._secret.add(key)
            input.type = 'password'
            input.autocomplete = 'off'
        } else {
            this._secret.delete(key)
            // A colour is picked with the browser's own picker, and held like anything typed.
            input.type = this.holdsAColour(node) ? 'color' : 'text'
        }
        input.className = 'textbox-input'
        const placeholder = this.getParameterValue(node, 'placeholder')
        if (placeholder) input.placeholder = String(placeholder)
        if (!secret && this.getParameterValue(node, 'narrows')) return this.createNarrowingBox(node, key)
        const typed = this._typed.get(key)
        const starting = this.getNodeValue(node)
        input.value = typed !== undefined ? typed : (starting === null || starting === undefined ? '' : String(starting))

        // Given a vocabulary, the box picks from it instead of being typed into - the tag field's
        // own chips and picker, with what is picked held here like anything typed. A form can
        // then offer tags the way every other place does, and they reach the new entry as the
        // text a set of tags is.
        // A pick is what commits such a box, as Enter does a typed one, so a box that says
        // `on change` is pressed by each pick and its actions read what was picked.
        if (!secret && this.getParameterValue(node, 'vocabulary')) {
            const pressed = this.declaresEvent(node, 'change')
            const picker = this.createTagsElement(node, {
                read: () => {
                    const now = this._typed.get(key)
                    return now !== undefined ? now : (starting === null || starting === undefined ? '' : String(starting))
                },
                write: (text) => {
                    this._typed.set(key, text)
                    this.sayRefused(null, null)
                    if (pressed) {
                        this.emitEvent(node, picker, 'change')
                            .catch((err) => console.warn('Action execution failed:', err))
                    }
                },
            })
            return picker
        }

        if (this.getEffectiveMutableMode(node, container) === 'false') {
            // A colour input ignores readOnly and opens its picker regardless.
            input.readOnly = true
            if (input.type === 'color') input.disabled = true
        } else {
            input.addEventListener('input', () => { this._typed.set(key, input.value); this.sayRefused(null, null) })
            // What is typed is sent with a press, so a box that says `on change` is its own press
            // once the text is committed - Enter, or leaving the box - and its actions read it.
            if (!secret && this.declaresEvent(node, 'change')) {
                input.addEventListener('change', () => {
                    this._typed.set(key, input.value)
                    this.emitEvent(node, container, 'change')
                        .catch((err) => console.warn('Action execution failed:', err))
                })
            }
        }
        container.appendChild(input)

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * A textbox that says `narrows=` hides the entries of that list its text does not match, as
     * it is typed into. Matched against the fields `by` names: typed text is found in any of
     * them, and tags picked from a `vocabulary` must all be held by a tags field - any of them
     * by an enum field, which holds one.
     *
     * What it holds is a view, like a fold: it is never written, never sent with a press and
     * never emptied by one, and it can be typed into where nothing else can be changed. It is
     * kept here by the box's path, so a repaint of the list it narrows does not clear it.
     */
    createNarrowingBox(node, key) {
        const target = String(this.getParameterValue(node, 'narrows') || '').split('/').filter(Boolean)
        const by = this.pickedField(node, 'by')
            .split(',').map(s => s.trim()).filter(Boolean)
        let narrowing = this._narrowings.get(key)
        if (!narrowing) {
            const starting = this.getNodeValue(node)
            narrowing = { text: starting === null || starting === undefined ? '' : String(starting) }
            this._narrowings.set(key, narrowing)
        }
        // The document may have been reloaded with the box saying something else.
        Object.assign(narrowing, {
            target,
            by,
            picks: !!this.getParameterValue(node, 'vocabulary'),
            branch: [true, 'true'].includes(this.getParameterValue(node, 'branch')),
        })
        // Applied after this returns, when the list it narrows is on the page too.
        this.applyFiltersSoon()

        if (narrowing.picks) {
            return this.createTagsElement(node, {
                read: () => narrowing.text,
                write: (text) => { narrowing.text = text; this.applyFilters() },
                view: true,
            })
        }

        const container = document.createElement('div')
        container.className = 'overseer-field textbox-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const input = document.createElement('input')
        input.type = 'text'
        input.className = 'textbox-input'
        const placeholder = this.getParameterValue(node, 'placeholder')
        if (placeholder) input.placeholder = String(placeholder)
        input.value = narrowing.text
        // On input, not on blur: the point of typing into it is watching the list shrink.
        input.addEventListener('input', () => { narrowing.text = input.value; this.applyFilters() })
        container.appendChild(input)

        this.applyLayoutStyles(container, node)
        this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// A textbox saying `view="secret"`.
    isSecretBox(node) {
        return !!node && String(node.node_type || node.type || '').toLowerCase() === 'textbox'
            && this.shownAs(node) === 'secret'
    }

    /// Everything typed, as a press sends it: each path once, in the one spelling the door takes.
    /// Never what a secret box holds.
    typedText() {
        const out = []
        for (const [key, text] of this._typed) {
            if (this._secret.has(key)) continue
            try { out.push({ node_path: JSON.parse(key), value: { String: text } }) } catch (_) { /* not a path */ }
        }
        return out
    }

    /// Forget what was typed, for a document that is not this one.
    forgetTypedText() {
        this._typed = new Map()
        this._secret = new Set()
        this._narrowings = new Map()
    }

    /// Put the boxes a press copied from back to what they start with.
    emptyTextboxes(paths) {
        for (const path of paths || []) {
            if (!Array.isArray(path)) continue
            this._typed.delete(JSON.stringify(path))
            try { this.rerenderSubtree(this.app.currentDocument, path) } catch (_) { /* repainted with the rest */ }
        }
    }

    /// Show the sentence a refused press gave beside what was pressed, or with no sentence take
    /// away the one shown. Only one at a time: another press, or anything typed, means the person
    /// has moved on from it.
    sayRefused(element, sentence) {
        for (const shown of this.scopedAll('.overseer-refusal')) shown.remove()
        // Kept for what is given back after the press - see `giveBackUnwritten`.
        this._lastSaid = typeof sentence === 'string' ? sentence : null
        if (typeof sentence !== 'string' || !element || !element.isConnected) return
        const note = document.createElement('div')
        note.className = 'overseer-refusal'
        note.setAttribute('role', 'alert')
        note.textContent = sentence
        element.insertAdjacentElement('afterend', note)
    }

    /// Say beside what was pressed that its press could not be done, and why when the backend
    /// gave a sentence a person may read. Shown and taken away as a refusal is.
    sayFailed(element, why) {
        this.sayRefused(element, why ? `This could not be done: ${why}` : 'This could not be done.')
    }

    createTextElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field text-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
        const value = document.createElement('div')
        value.className = 'field-value text-content'
        
    // Check if markdown is enabled for this text field. Default to true when not specified.
    const markdownParam = this.getParameterValue(node, 'markdown')
    const isMarkdownEnabled = (markdownParam === undefined || markdownParam === null) ? true : markdownParam === true
        const textContent = this.shownText(node) ?? (this.getNodeValue(node) || '')
        
        if (isMarkdownEnabled) {
            // Use markdown rendering
            value.innerHTML = this.renderMarkdown(textContent, node)
            value.classList.add('markdown-enabled')
            this.wakeControls(value, node)
        } else {
            // Plain text with line breaks preserved
            this.setTextWithIcons(value, textContent, node)
            value.style.whiteSpace = 'pre-wrap'
        }
        
        value.addEventListener('ov-audio-request', (e) => {
            const player = e.target && e.target.closest ? e.target.closest('.ov-audio[data-audio-index]') : null
            if (player) this.askForTranscription(value, node, player, Boolean(e.detail && e.detail.wanted))
        })

        // A task's box, a selector's or a vote's option, or a code block's copy button, is the
        // control's alone: the press does not reach the entry the text is in.
        value.addEventListener('click', (e) => {
            const copy = e.target && e.target.closest ? e.target.closest('.ov-copy') : null
            if (copy && value.contains(copy)) {
                e.preventDefault()
                e.stopPropagation()
                this.pressCopyButton(copy)
                return
            }
            const control = e.target && e.target.closest ? e.target.closest('.ov-task, .ov-choice, .ov-vote') : null
            if (!control || !value.contains(control)) return
            e.preventDefault()
            e.stopPropagation()
            if (!control.disabled) this.pressTextControl(value, node, control)
        })

        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', (e) => {
            // Two quick clicks on a vote are two votes, and on a copy button two copies, not a wish to
            // edit the text.
            if (e && e.target && e.target.closest && e.target.closest('.ov-task, .ov-choice, .ov-vote, .ov-copy')) return
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            const hasFormula = node?.parameters && typeof node.parameters.value === 'object' && node.parameters.value?.Formula !== undefined
            if (hasFormula) {
                // Always use formula editor when a formula exists
                this.makeFieldEditable(value, node, true)
                return
            }
            if (isMarkdownEnabled) {
                this.makeMarkdownFieldEditable(value, node)
            } else {
                this.makeFieldEditable(value, node, true)
            }
        })
        
        container.appendChild(value)
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// `mark (type="grip")`: something drawn for the eye and the hand, with no value of its own.
    /// A grip is what an entry of a movable list, or a board card, is always dragged by. A type
    /// this page does not know draws an empty element, so a document written for a later page
    /// shows nothing here rather than something wrong.
    ///
    /// `mark (type="separator")` is a line. It runs across the way its parent lays things out -
    /// down a row, along a column - unless its own `layout` says which way; the resolver works
    /// that out as it does for a field's label. How it is drawn is the theme's `separator` key.
    createMarkElement(node) {
        const element = document.createElement('span')
        const type = String(this.getParameterValue(node, 'type') ?? '').trim().toLowerCase()
        element.className = 'overseer-mark'
        if (type) element.dataset.mark = type
        if (type === 'grip') {
            element.classList.add('mark-grip')
            element.appendChild(this.createIconElement('grip-vertical'))
        } else if (type === 'separator') {
            const said = String(this.getParameterValue(node, 'layout') ?? '').toLowerCase()
            const along = said === 'horizontal' || said === 'vertical'
                ? said
                : (this.getParameterValue(node, '_label_layout') === 'horizontal' ? 'horizontal' : 'vertical')
            element.classList.add('mark-separator', `separator-${along}`)
        }
        this.applyLayoutStyles(element, node)
        this.applyNodeStyles(element, node)
        return element
    }

    /// `audio memo (label="Voice memo") = "sounds/memo.webm"`: a sound beside the document, drawn
    /// as a small player. Its label heads it; one refused or missing is a player that cannot play.
    createAudioElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field audio-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const file = String(this.getNodeValue(node) ?? '').trim()
        const beside = audioBeside(file)
        const url = beside ? this.drawingHere(() => documentAudioAddress(file)) : null
        const name = labelText ? textWithoutIcons(labelText) : (node.name || '')
        container.insertAdjacentHTML('beforeend', audioPlayerHtml(beside ? file : '', name, url))
        this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /// `image photo (width=50%) = "images/plate.jpg"`: a raster image beside the document, drawn
    /// as large as the node is given room for. Its label, if it has one, is its alt text and
    /// heads it; otherwise its name is the alt text. One that is refused or missing is an empty space.
    createImageElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field image-field'
        const labelText = this.getParameterValue(node, 'label')
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        const img = document.createElement('img')
        img.className = 'image-content'
        img.alt = labelText ? textWithoutIcons(labelText) : (node.name || '')
        const file = String(this.getNodeValue(node) ?? '').trim()
        if (imageBeside(file)) {
            img.dataset.imageFile = file
            const url = this.drawingHere(() => documentImageAddress(file))
            if (url !== undefined) showDocumentImage(img, url)
        } else {
            img.classList.add('image-missing')
        }
        const params = node.parameters || {}
        if (params.width) img.style.width = '100%'
        if (params.height) img.style.height = '100%'
        container.appendChild(img)
        this.applyLayoutStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    createNumberElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field number-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        // Support precision, prefix, suffix formatting for numeric nodes
        const rawVal = this.getNodeValue(node)
        const pref = this.getParameterValue(node, 'prefix') || ''
        const suf = this.getParameterValue(node, 'suffix') || ''
        const precRaw = this.getParameterValue(node, 'precision')
        // `format="trim"` makes `precision` a limit rather than a width: two portions of
        // something reads as "2", one and a half as "1.5". A count is not a measurement, and
        // writing it "2.00" says a precision nobody claimed.
        const numberFormat = (this.getParameterValue(node, 'format') || '').toString().toLowerCase()
        const fmtNumber = (v) => {
            if (v === null || v === undefined) return ''
            if (typeof v === 'string') {
                const t = v.trim()
                if (t === '') return ''
                // treat literal "Null" as empty
                if (t.toLowerCase() === 'null') return ''
            }
            // Try to coerce to number when possible
            let n = (typeof v === 'number') ? v : Number(v)
            if (!isNaN(n)) {
                const p = (precRaw === null || precRaw === undefined) ? undefined : parseInt(precRaw, 10)
                if (!isNaN(p) && p >= 0) {
                    const fixed = n.toFixed(p)
                    if (numberFormat === 'trim' && fixed.includes('.')) {
                        // The zeros, and the point if nothing is left after it.
                        return fixed.replace(/0+$/, '').replace(/\.$/, '')
                    }
                    return fixed
                }
                // No precision specified; render integers without decimals
                if (Number.isInteger(n)) return String(n)
                return String(n)
            }
            // Fallback to string
            return String(v)
        }
        const shown = this.shownText(node)
        value.textContent = shown !== null ? shown : `${pref}${fmtNumber(rawVal)}${suf}`
        
        // Make it editable on double-click (respect mutable)
        value.addEventListener('dblclick', () => {
            const mode = this.getEffectiveMutableMode(node, value)
            if (mode === 'false') return
            if (this.passesItsTapsOn(value, node)) return
            if (mode === 'guarded') { try { value.setAttribute('data-guarded-edit','1') } catch(_) {} }
            this.makeFieldEditable(value, node)
        })
        
        container.appendChild(value)

        // `view="progress"` draws the number as a bar. The figure stays in the page, hidden: it
        // is what editing opens on and what every repaint after a change writes to, so the bar
        // only has to be redrawn beside it rather than taught to every one of those paths.
        if (this.isProgressBar(node)) {
            container.classList.add('progress-field')
            value.classList.add('progress-figure')
            const track = document.createElement('div')
            track.className = 'progress-track'
            track.setAttribute('role', 'progressbar')
            const fill = document.createElement('div')
            fill.className = 'progress-fill'
            track.appendChild(fill)
            track.addEventListener('dblclick', () => value.dispatchEvent(new MouseEvent('dblclick')))
            container.appendChild(track)
        }

        // `view="icons"` draws it as a row of icons, beside the figure hidden the same way.
        const asIcons = this.isIconRow(node)
        if (asIcons) {
            container.classList.add('icons-field')
            value.classList.add('icons-figure')
            const row = document.createElement('span')
            row.className = 'number-icons'
            container.appendChild(row)
        }
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
        
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        if (this.isProgressBar(node)) this.paintProgress(container, node)
        if (asIcons) this.paintIconRow(container, node)
        return container
    }

    /// Only an int: the nth icon stands for n, and a fraction would have none.
    isIconRow(node) {
        return String(node.node_type || node.type || '').toLowerCase() === 'int'
            && String(this.getParameterValue(node, 'view') || '').toLowerCase() === 'icons'
    }

    /// Draw an icon field's row for the node's value: `limit=` icons, five unless it says, those up
    /// to the value filled with `color=`. Pressing the nth writes n, as picking an enum's value does.
    ///
    /// Where the value may not be changed the icons are not buttons, so a press on them goes to
    /// whatever they stand in. That is read here, for how the row is drawn, and again on the press.
    paintIconRow(container, node) {
        const row = container.querySelector(':scope > .number-icons')
        if (!row) return
        const stated = Math.floor(Number(this.getParameterValue(node, 'limit')))
        // Bounded, so a limit mistyped or worked out wrong cannot fill the page.
        const limit = stated >= 1 ? Math.min(stated, MOST_ICONS_IN_A_ROW) : 5
        const icon = String(this.getParameterValue(node, 'icon') || '').trim() || 'star-filled'
        const amount = Number(this.getNodeValue(node)) || 0
        const editable = this.canBeChangedHere(node, container)
        const colour = this.getParameterValue(node, 'color')
        if (colour) row.style.setProperty('--icons-filled', this.convertColorValue(colour))
        else row.style.removeProperty('--icons-filled')
        const named = container.querySelector(':scope > label')
        const name = named ? this.textOf(named).trim() : ''
        row.setAttribute('role', editable ? 'group' : 'img')
        row.setAttribute('aria-label', editable ? name : `${name} ${amount} of ${limit}`.trim())
        row.classList.toggle('can-press', editable)
        row.textContent = ''
        for (let n = 1; n <= limit; n++) {
            const one = document.createElement(editable ? 'button' : 'span')
            one.className = 'number-icon'
            one.classList.toggle('filled', n <= amount)
            one.appendChild(this.createIconElement(icon))
            if (editable) {
                one.type = 'button'
                one.setAttribute('aria-label', `${n} of ${limit}`)
                one.setAttribute('aria-pressed', n === amount ? 'true' : 'false')
                one.addEventListener('click', (event) => {
                    event.stopPropagation()
                    if (n === amount || !this.canBeChangedHere(node, container)) return
                    const writing = this.writeEnumValue(node, this.buildNodePath(container), amount, n)
                    this.paintIconRow(container, node)
                    return writing
                })
                // Two quick presses are two presses, not a double tap on the entry around them.
                one.addEventListener('dblclick', (event) => event.stopPropagation())
            }
            row.appendChild(one)
        }
    }

    isProgressBar(node) {
        return String(this.getParameterValue(node, 'view') || '').toLowerCase() === 'progress'
    }

    /// Draw a progress field's bar for the node's value: full at `limit=`, which is 1 for a
    /// float, a share, and 100 for an int, a percentage.
    ///
    /// Only a `layout` the field states itself turns the bar upright. The one the resolver works
    /// out from the nesting says where a label goes, and following it would stand every bar in
    /// a horizontal row on its end.
    paintProgress(container, node) {
        const track = container.querySelector(':scope > .progress-track')
        const fill = track && track.querySelector('.progress-fill')
        if (!fill) return
        const type = String(node.node_type || node.type || '').toLowerCase()
        const stated = Number(this.getParameterValue(node, 'limit'))
        const limit = Number.isFinite(stated) && stated > 0 ? stated : (type === 'float' ? 1 : 100)
        const amount = Number(this.getNodeValue(node))
        const share = Number.isFinite(amount) ? Math.min(1, Math.max(0, amount / limit)) : 0
        const upright = String(this.getParameterValue(node, 'layout') || '').toLowerCase() === 'vertical'
        container.classList.toggle('progress-vertical', upright)
        // A bar lying across a field that states its height is that thick, edge to edge - a thin
        // line along the bottom of a card - rather than the usual bar in the middle of a taller box.
        const thick = !upright && this.getParameterValue(node, 'height') != null
        track.style.height = thick ? '100%' : ''
        track.style.margin = thick ? '0' : ''
        fill.style.width = upright ? '' : `${share * 100}%`
        fill.style.height = upright ? `${share * 100}%` : ''
        const colour = this.getParameterValue(node, 'color')
        fill.style.background = colour ? this.convertColorValue(colour) : ''
        track.setAttribute('aria-valuemin', '0')
        track.setAttribute('aria-valuemax', String(limit))
        track.setAttribute('aria-valuenow', Number.isFinite(amount) ? String(amount) : '0')
        // A hover text that reads the value - "40% done" - is worked out again with it.
        const saying = this.hoverTextFor(node, container.querySelector(':scope > label'))
        if (saying) container.dataset.hoverText = saying
        else delete container.dataset.hoverText
        container._hoverNode = node
    }

    createDateElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field date-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
    const value = document.createElement('span')
    value.className = 'field-value'
        this.setTextWithIcons(value, this.shownText(node) ?? (this.getNodeValue(node) || ''), node)
        
        container.appendChild(value)
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
        
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    createTimestampElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field date-field'

        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }

    const value = document.createElement('span')
    value.className = 'field-value'
        container.appendChild(value)

        // `format="elapsed"` or `"remaining"` draws the time as a running duration, in the clock
        // style `clock=` names. The old `mode=` said the same, with the style in `format=`; it is
        // read on while it is reported, so a document written with it draws as it did.
        const said = (name) => (this.getParameterValue(node, name) || '').toString().toLowerCase()
        const format = said('format')
        const relative = format === 'elapsed' || format === 'remaining'
        const mode = relative ? format : said('mode')
        const fmt = said('clock') || (relative ? '' : format)

        // Helper to extract a raw RFC3339 timestamp string from node
        const extractTs = () => {
            const params = node.parameters || {}
            const pick = (x) => {
                if (!x) return null
                if (typeof x === 'string') return x
                if (typeof x === 'object') {
                    if (x.Timestamp !== undefined) return x.Timestamp
                    if (x.String !== undefined) return x.String
                    if (x.Date !== undefined) return `${x.Date}T00:00:00Z`
                }
                return null
            }
            // Prefer computed value when available
            if (params._computed_value !== undefined) {
                const v = params._computed_value
                const picked = pick(v)
                if (picked) return picked
            }
            if (params.value !== undefined) {
                const picked = pick(params.value)
                if (picked) return picked
            }
            return null
        }

        // Relative formatter borrowed from timer
        const formatRelative = (ms) => {
            const timerFormat = fmt
            const sign = ms >= 0 ? 1 : -1
            const absMs = Math.abs(ms)
            if (absMs <= 0) return timerFormat === 'seconds' ? '0' : '00:00'
            const totalSec = Math.ceil(absMs / 1000)
            const days = Math.floor(totalSec / 86400)
            const hrsTotal = Math.floor(totalSec / 3600)
            const hrs = Math.floor((totalSec % 86400) / 3600)
            const mins = Math.floor((totalSec % 3600) / 60)
            const secs = totalSec % 60
            const prefix = sign < 0 ? '-' : ''
            switch (timerFormat) {
                case 'seconds':
                    return prefix + String(totalSec)
                case 'hh:mm:ss':
                    return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                case 'mm:ss':
                case '':
                    if (days > 0) return prefix + `${days}d ${hrs}h ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    if (hrsTotal > 0) return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    return prefix + `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                case 'long':
                    return prefix + (days > 0
                        ? `${days} day${days>1?'s':''} ${hrs} hour${hrs!==1?'s':''} ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                        : (hrsTotal > 0
                            ? `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                            : `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`))
                default:
                    if (days > 0) return prefix + `${days}d ${hrs}h ${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    if (hrsTotal > 0) return prefix + `${String(hrsTotal).padStart(2,'0')}:${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
                    return prefix + `${String(mins).padStart(2,'0')}:${String(secs).padStart(2,'0')}`
            }
        }

        let intervalId = null
        const shown = this.shownText(node)
        const update = () => {
            if (shown !== null) { value.textContent = shown; return }
            const ts = extractTs()
            if (!ts) { value.textContent = '\u2014'; return }
            if (!mode) {
                // Absolute formatting
                value.textContent = this.formatTimestampValue(node, ts) || ''
                return
            }
            const due = Date.parse(ts)
            if (isNaN(due)) { value.textContent = '\u2014'; return }
            if (mode === 'elapsed') {
                value.textContent = formatRelative(Date.now() - due)
            } else if (mode === 'remaining') {
                value.textContent = formatRelative(due - Date.now())
            } else {
                value.textContent = this.formatTimestampValue(node, ts) || ''
            }
        }
        update()
        if (shown === null && (mode === 'elapsed' || mode === 'remaining')) {
            intervalId = this._registerInterval(setInterval(update, 1000))
        }

    this.applyLayoutStyles(container, node)
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }


    createBooleanElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field boolean-field'
        
        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        // Through the accessor, like everywhere else: the parameter arrives as
        // { String: "Irregular" }, and setting that as text gives "[object Object]".
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            this.setTextWithIcons(label, labelText, node)
            container.appendChild(label)
        }
        
        const checkbox = document.createElement('input')
        checkbox.type = 'checkbox'
        checkbox.checked = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
        this.drawInKindLook(checkbox)

        container.appendChild(checkbox)

        // Handle changes (respect mutability)
        checkbox.addEventListener('change', () => {
            const mode = this.getEffectiveMutableMode(node, checkbox)
            if (mode === 'false') {
                // Revert UI toggle to the current node value
                const current = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
                if (checkbox.checked !== current) checkbox.checked = current
                return
            }
            if (mode === 'guarded') { try { checkbox.setAttribute('data-guarded-edit','1') } catch(_) {} }
            const was = this.getNodeValue(node)
            this.updateNodeValue(node, checkbox.checked)
            if (mode !== 'guarded' && this.sendTickWithHandlers(node, container, checkbox.checked, ['change'])) return
            if (this.app && this.app.markDocumentModified) {
                this.app.markDocumentModified()
            }
            if (this.app && this.app.reevaluateDocumentSelective) {
                // Try to determine field path for selective update
                try {
                    const fieldPath = this.buildNodePath(container).join('/')
                    // With the value, or the save writes text that never saw this - see the
                    // note in `createTagsElement`, which had the same fault.
                    this.app.reevaluateDocumentSelective(
                        [fieldPath],
                        [{ path: fieldPath, oldValue: was, newValue: checkbox.checked }]
                    )
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                    this.app.reevaluateDocumentSelective([])
                }
            }
            // Mark guarded flag on target if applicable so serializer may skip it
            try {
                if (mode === 'guarded') {
                    const fieldPath = this.buildNodePath(container).join('/')
                    const target = this.findNodeByPath(this.app.currentDocument, fieldPath.split('/'))
                    if (target) {
                        if (!target.parameters) target.parameters = {}
                        target.parameters._guarded_edit = { Boolean: true }
                    }
                    try { checkbox.removeAttribute('data-guarded-edit') } catch(_) {}
                }
            } catch(_) { /* best-effort */ }
        })
        
    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }

    /**
     * An icon as `<icon=...>` names it: from the library the build ships in `/icons`, drawn in
     * the colour of the text around it (see `.icon` in styles.css), or an SVG beside the document,
     * drawn in its own colours - either in the colour a `color=` after it gives instead. A name
     * the library cannot have, a path the document may not reach, or a quote that would end the
     * address draws an empty slot, as a name the library does not have does.
     */
    createIconElement(name) {
        const span = document.createElement('span')
        span.className = 'icon'
        span.setAttribute('aria-hidden', 'true')
        for (const [attr, value] of Object.entries(this.drawingHere(() => iconAttributes(name)))) span.setAttribute(attr, value)
        return span
    }

    /**
     * Draws a document's text into `el`, with an icon for each `<icon=name>` in it. Everything
     * else stays text - nodes are appended, never parsed as HTML - and text with no icon is set
     * as `textContent`, as it always was. The text as written is kept in `data-text`, because
     * what the element then holds as `textContent` has lost the icons' names.
     *
     * A `<#key>` in it is a chip, named and coloured by the vocabulary `node` reaches - see
     * `inlineChip`. Without a node it is still a chip, of the key alone.
     */
    setTextWithIcons(el, text, node = null) {
        const s = text == null ? '' : String(text)
        if (s.indexOf('<icon=') === -1 && !MAY_HOLD_A_CHIP.test(s)) {
            el.textContent = s
            if (el.dataset && el.dataset.text !== undefined) delete el.dataset.text
            return el
        }
        el.textContent = ''
        let last = 0
        const marks = [...s.matchAll(ICON_IN_TEXT), ...s.matchAll(CHIP_IN_TEXT)].sort((a, b) => a.index - b.index)
        for (const m of marks) {
            if (m.index < last) continue
            if (m.index > last) el.appendChild(document.createTextNode(s.slice(last, m.index)))
            el.appendChild(m[0].startsWith('<icon=') ? this.createIconElement(m[1]) : this.inlineChip(m[2], node, m[1]))
            last = m.index + m[0].length
        }
        if (last < s.length) el.appendChild(document.createTextNode(s.slice(last)))
        el.dataset.text = s
        return el
    }

    /**
     * Draws a vocabulary entry's name into a chip, as inline markdown - see `nameHtml`. It is
     * held in one span: the chip lays its parts out with a gap between, and a name coloured
     * letter by letter is one word. A name with no markup is drawn as `setTextWithIcons` draws
     * it, and either way `data-text` keeps the name as written.
     */
    setChipName(el, text) {
        const s = text == null ? '' : String(text)
        if (!NAME_MARKUP.test(s)) return this.setTextWithIcons(el, s)
        const held = document.createElement('span')
        held.className = 'chip-name'
        held.innerHTML = this.drawChipsInHtml(this.drawingHere(() => nameHtml(s)), null)
        el.textContent = ''
        el.appendChild(held)
        el.dataset.text = s
        return el
    }

    /// What an element drawn by `setTextWithIcons` says, as written.
    textOf(el) {
        if (!el) return ''
        return el.dataset && el.dataset.text !== undefined ? el.dataset.text : String(el.textContent ?? '')
    }

    createButtonElement(node) {
        const button = document.createElement('button')
        button.className = 'overseer-button'
        // Support icon-only or icon+label buttons
        const icon = (this.getParameterValue(node, 'icon') || '').toString().trim()
        const labelText = this.getParameterValue(node, 'label')
        const labelSays = textWithoutIcons(labelText ?? '').trim()
        // What an icon-only button goes by, having no words of its own to show.
        let named = ''
        if (!icon && labelSays === '' && labelText && String(labelText).indexOf('<icon=') !== -1) {
            // A label of icons alone is the long way of saying `icon=`, and is drawn the same.
            button.classList.add('icon-button')
            this.setTextWithIcons(button, labelText)
            if (node.name) named = String(node.name)
        } else if (icon && (!labelText || String(labelText).trim() === '')) {
            // Icon-only button
            button.classList.add('icon-button')
            button.appendChild(this.createIconElement(icon))
            named = String(node.name || icon)
        } else {
            // Label (and optional leading icon)
            if (icon) {
                const span = this.createIconElement(icon)
                // small spacing between icon and text
                span.style.marginRight = '6px'
                button.appendChild(span)
            }
            const labelSpan = document.createElement('span')
            labelSpan.className = 'overseer-button-label'
            // Button label comes from explicit 'label' parameter; do not use node name
            this.setTextWithIcons(labelSpan, labelText ? String(labelText) : '')
            button.appendChild(labelSpan)
        }
        this.labelButtonForHover(button, node, named || labelSays, named)
        // Guard: ensure no internal children (like event handlers/actions) are appended
        // If any children exist, they are non-visual and handled by emitEvent only
        // We intentionally do not render node.children for buttons
        // Wire to backend actions on click (path is read from dataset set by renderNode)
        const tap = async (how) => {
            try {
                await this.emitEvent(node, button, 'click', undefined, how)
            } catch (err) {
                console.warn('Action execution failed:', err)
            }
        }
        // Before the click listener, so that the click ending a hold never reaches it.
        this.listenForHold(button, node, { onTap: () => tap() })
        this.listenForNewTab(button, node, { press: tap })
        button.addEventListener('click', (event) => tap(this.newTabAsked(event, node) ? { newTab: true } : undefined))
    // Honor explicit margin/padding on buttons (do not apply container defaults)
    this.applyLayoutStyles(button, node)
    this.applyNodeStyles(button, node)
        this.markFoldButton(button, node)
        this.drawInKindLook(button)
        return button
    }

    /// What a button says on hover: its `hover-text`, or the nearest `context hover-text`, with
    /// `true` saying its label - or, on an icon-only button, the name it goes by. The browser's
    /// own title says that name only where nothing else does, so the two never show together; a
    /// screen reader is given the name either way.
    labelButtonForHover(button, node, label, named) {
        if (named) button.setAttribute('aria-label', named)
        if (this.sayOnHover(button, node, label)) button.removeAttribute('title')
        else if (named) button.title = named
    }

    createCheckboxElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-field checkbox-field'

        const checkbox = document.createElement('input')
        checkbox.type = 'checkbox'
        checkbox.checked = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
        this.drawInKindLook(checkbox)

        // Only show a label if a user-friendly label is provided (e.g., via a 'label' parameter)
        const labelText = this.getParameterValue(node, 'label');
        if (labelText) {
            const label = document.createElement('label')
            label.appendChild(checkbox)
            const words = document.createElement('span')
            label.appendChild(this.setTextWithIcons(words, labelText))
            container.appendChild(label)
        } else {
            // Just the checkbox without any label for unnamed or internal checkboxes
            container.appendChild(checkbox)
        }

        // Handle checkbox changes (respect mutability). `toggle`, `check` and `uncheck` are old
        // spellings of `change`, sent only by this old type, still run while a document using
        // them is told so - see `spellings.rs`; they go when its rows for them do.
        checkbox.addEventListener('change', async () => {
            const mode = this.getEffectiveMutableMode(node, checkbox)
            if (mode === 'false') {
                // Revert UI toggle to the current node value
                const current = this.getNodeValue(node) === 'true' || this.getNodeValue(node) === true
                if (checkbox.checked !== current) checkbox.checked = current
                return
            }
            if (mode === 'guarded') { try { checkbox.setAttribute('data-guarded-edit','1') } catch(_) {} }
            if (DEBUG_MODE) console.log('Checkbox changed:', node.name, checkbox.checked)
            const was = this.getNodeValue(node)
            this.updateNodeValue(node, checkbox.checked)
            const ticked = ['toggle', checkbox.checked ? 'check' : 'uncheck', 'change']
            if (mode !== 'guarded' && this.sendTickWithHandlers(node, container, checkbox.checked, ticked)) return

            // Mark document as modified
            if (this.app && this.app.markDocumentModified) {
                this.app.markDocumentModified()
            }
            // Trigger reevaluation so formulas/computed params refresh
            if (this.app && this.app.reevaluateDocumentSelective) {
                // Try to determine field path for selective update
                try {
                    const fieldPath = this.buildNodePath(container).join('/')
                    // With the value - see the note in `createTagsElement`.
                    this.app.reevaluateDocumentSelective(
                        [fieldPath],
                        [{ path: fieldPath, oldValue: was, newValue: checkbox.checked }]
                    )
                } catch (e) {
                    if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                    this.app.reevaluateDocumentSelective([])
                }
            }
            // Determine which events are defined to avoid unnecessary backend calls
            const hasHandler = (evt) => Array.isArray(node.children) && node.children.some(c => (c.name||'').toLowerCase() === evt)
            const eventsToEmit = ['toggle']
            if (checkbox.checked) eventsToEmit.push('check')
            else eventsToEmit.push('uncheck')
            for (const evt of eventsToEmit) {
                if (hasHandler(evt)) {
                    try { await this.emitEvent(node, checkbox, evt) } catch(_) {}
                }
            }
            // Also keep legacy 'change' if present
            if (hasHandler('change')) {
                try { await this.emitEvent(node, checkbox, 'change') } catch(_) {}
            }
            // Mark guarded flag on target if applicable so serializer may skip it
            try {
                if (mode === 'guarded') {
                    const fieldPath = this.buildNodePath(container).join('/')
                    const target = this.findNodeByPath(this.app.currentDocument, fieldPath.split('/'))
                    if (target) {
                        if (!target.parameters) target.parameters = {}
                        target.parameters._guarded_edit = { Boolean: true }
                    }
                    try { checkbox.removeAttribute('data-guarded-edit') } catch(_) {}
                }
            } catch(_) { /* best-effort */ }
        })

    // Apply layout overrides (only explicit margins/padding; defaults handled for containers)
    this.applyLayoutStyles(container, node)
    // Apply default field styling if no explicit parameters are set
    this.applyFieldDefaultStyles(container, node)
        this.applyNodeStyles(container, node)
        return container
    }
}
