import { TEXT_COMMANDS } from '../text_commands.js'
import {
    DEBUG_MODE, escapeHtml, CHIP_IN_HTML, MAY_HOLD_A_CHIP, raiseToTopLayer, SOUND_REQUESTED,
    withSoundAlt, withTaskTicked, withChoiceMade, withVoteToggled, withTextControlPressed,
    restartMarkdownCounts, iconAttributes, markIcons, drawIconMarks, writtenInTags, markColourTags, drawColourMarks,
    markdown, colourWaitingCode
} from './shared.js'
import {
    chipMarkAtCaret, vocabularyMatches, runTextCommand, replaceIn, caretPlaceIn, TEXT_VIEW_MEMORY,
    textViewWanted, TextSurface
} from './text_surface.js'
import { copyText } from '../clipboard.js'

// Markdown: drawing it, editing it, and the controls in a text.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class MarkdownMethods {
    /**
     * A drop-down of the vocabulary a chip mark reads, while one is typed in `textarea`: `#ma`
     * offers the entries of the `#` lists `node` sees that answer `ma`, and picking one writes
     * `<#markdown-editor>` in place of what was typed. Arrows move, Enter or Tab or a click
     * picks, and Escape closes the drop-down alone - the editor's own keys but Ctrl+Enter wait while it
     * is open.
     * A mark no vocabulary names lists for offers nothing. Answers what closes it for good.
     */
    offerMarksTypedIn(textarea, node) {
        let menu = null
        let typed = null
        let keys = []
        let lit = 0

        const close = () => {
            if (menu) menu.remove()
            menu = null
            typed = null
        }
        const light = (at) => {
            lit = (at + keys.length) % keys.length
            menu.querySelectorAll('.mark-option').forEach((row, i) => row.classList.toggle('mark-option-lit', i === lit))
            menu.children[lit]?.scrollIntoView?.({ block: 'nearest' })
        }
        const pick = (key) => {
            if (!typed) return
            const written = `<${typed.mark}${key}>`
            const { start, end } = typed
            close()
            const at = start + written.length
            replaceIn(textarea, { from: start, to: end, insert: written, selFrom: at, selTo: at })
        }
        const place = () => {
            const box = textarea.getBoundingClientRect()
            let left = box.left
            let top = box.bottom
            try {
                const caret = textarea.caretRect ? textarea.caretRect() : caretPlaceIn(textarea)
                left = box.left + caret.left
                top = box.top + Math.min(caret.top + caret.height, box.height)
            } catch (_) { /* below the textarea */ }
            menu.style.left = `${Math.max(0, Math.min(left, window.innerWidth - menu.offsetWidth - 4))}px`
            menu.style.top = `${top + 2}px`
        }
        const offer = () => {
            const found = chipMarkAtCaret(textarea.value, textarea.selectionStart)
            if (!found || textarea.selectionStart !== textarea.selectionEnd || !this.vocabularyFor(node, found.mark)) return close()
            // The page holds the records of only the old entries its text names; the rest are
            // asked for once, and offered as they come.
            const asking = this.wantEveryChipRecord(this.vocabularyFor(node, found.mark))
            if (asking) asking.then(() => { if (textarea.isConnected) offer() })
            const vocabulary = this.tagVocabulary(node, found.mark)
            // Every list the vocabulary names, not only the first a field's picker offers: a
            // mention can name a closed item as well as an open one. The first list's come first.
            const matching = vocabularyMatches(vocabulary, found.query, 20, true)
            if (matching.length === 0) return close()
            typed = found
            keys = matching
            if (!menu) {
                menu = document.createElement('div')
                menu.className = 'mark-complete'
                menu.setAttribute('role', 'listbox')
                // Beside the editor rather than on the body, so that it is drawn in the theme the
                // text is.
                const beside = textarea.parentNode?.parentNode || document.body
                beside.appendChild(menu)
                raiseToTopLayer(menu)
            }
            menu.textContent = ''
            for (const key of keys) {
                const known = vocabulary.get(key)
                const row = document.createElement('div')
                row.className = 'mark-option'
                row.setAttribute('role', 'option')
                row.dataset.key = key
                const chip = this.tagChip(key, known, null)
                chip.classList.add('inline-chip')
                chip.dataset.mark = found.mark
                row.appendChild(chip)
                // Beside the chip, what tells one entry from another when the chip alone may not:
                // its title, else its key under a name.
                const says = known?.hover || (known?.named ? key : '')
                if (says) {
                    const aside = document.createElement('span')
                    aside.className = 'mark-option-says'
                    this.setTextWithIcons(aside, String(says))
                    row.appendChild(aside)
                }
                // Pressed without taking the focus from the text, which would close the drop-down first.
                row.addEventListener('mousedown', (e) => { e.preventDefault(); pick(key) })
                menu.appendChild(row)
            }
            light(0)
            place()
        }

        textarea.addEventListener('input', offer)
        textarea.addEventListener('click', offer)
        textarea.addEventListener('blur', close)
        textarea.addEventListener('scroll', () => { if (menu) place() })
        textarea.addEventListener('keydown', (e) => {
            if (!menu) return
            const held = () => { e.preventDefault(); e.stopImmediatePropagation() }
            // Ctrl+Enter still saves: the drop-down only closes.
            if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) close()
            else if (e.key === 'ArrowDown') { held(); light(lit + 1) }
            else if (e.key === 'ArrowUp') { held(); light(lit - 1) }
            else if (e.key === 'Enter' || e.key === 'Tab') { held(); pick(keys[lit]) }
            else if (e.key === 'Escape') { held(); close() }
            else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') {
                setTimeout(offer, 0)
            }
        })
        return close
    }

    /// `startWith` is a text to open with other than the field's own - one whose write was
    /// turned down, given back to be put right or saved again.
    makeMarkdownFieldEditable(element, node, startWith = null) {
        // Get the raw markdown text from the node, not the rendered HTML
        const rawMarkdown = this.getNodeValue(node) || ''
        const opening = typeof startWith === 'string' ? startWith : rawMarkdown
        
        // Create a container for the markdown editor
        const editorContainer = document.createElement('div')
        editorContainer.className = 'markdown-editor-container'
        
        // Create toolbar
        const toolbar = document.createElement('div')
        toolbar.className = 'markdown-toolbar'
        
        // Mode toggle button
        const modeToggle = document.createElement('button')
        modeToggle.textContent = 'Preview'
        modeToggle.className = 'mode-toggle-btn'
        toolbar.appendChild(modeToggle)

        // The source or the formatted view, whichever is not open; the one used last is kept.
        const viewToggle = document.createElement('button')
        viewToggle.type = 'button'
        viewToggle.className = 'view-toggle-btn'
        toolbar.appendChild(viewToggle)
        
        // Save button
        const saveBtn = document.createElement('button')
        saveBtn.textContent = 'Save'
        saveBtn.className = 'save-btn'
        toolbar.appendChild(saveBtn)
        
        // Cancel button
        const cancelBtn = document.createElement('button')
        cancelBtn.textContent = 'Cancel'
        cancelBtn.className = 'cancel-btn'
        toolbar.appendChild(cancelBtn)
        
        editorContainer.appendChild(toolbar)
        const formatBar = this.createFormatBar(() => editor)
        editorContainer.appendChild(formatBar)
        
        // Create textarea for editing
        const textarea = document.createElement('textarea')
        textarea.value = opening
        textarea.className = 'markdown-editor'
        textarea.rows = 10
        textarea.placeholder = 'Enter markdown text...'
        editorContainer.appendChild(textarea)
        // The text, in whichever view shows it: everything below works on it, not on the textarea.
        const editor = new TextSurface(textarea, opening, {
            drawMark: (source) => this.drawnMark(source, node),
            // Signed as a click on the drawn text is - see `pressTextControl`.
            pressControl: (text, kind, line) => {
                const viewer = this.viewer || (typeof window !== 'undefined' && window.app && window.app.renderer && window.app.renderer.viewer) || ''
                const signer = viewer && this.themeAt(element, 'markdown-sign') === 'me' ? viewer : null
                return withTextControlPressed(text, kind, line, signer)
            },
        })
        // Before the editor's own keys, so that Enter and Escape reach the drop-down first.
        const dropMarks = this.offerMarksTypedIn(editor, node)
        const dropRecording = this.addRecordButton(toolbar, editor)
        
        // Create preview div (initially hidden)
        const preview = document.createElement('div')
        preview.className = 'markdown-preview'
        preview.style.display = 'none'
        editorContainer.appendChild(preview)
        
        // Insert editor container. The value is shown again as it was drawn, for the reason
        // makeFieldEditable gives.
        const displayBefore = element.style.display
        element.style.display = 'none'
    element.parentNode.insertBefore(editorContainer, element.nextSibling)
        textarea.focus()
        const draft = this.keepDraftOf(element, node, editor, rawMarkdown)
        this.takeFilesInto(editor)

        const nameView = () => {
            viewToggle.textContent = editor.formatted ? 'Source' : 'Formatted'
            viewToggle.title = editor.formatted ? 'Edit the markdown source' : 'Edit the text as it is drawn'
        }
        const useView = async (wanted) => {
            if (wanted === 'source') editor.useSource()
            else {
                try {
                    await editor.useFormatted()
                } catch (_) {
                    try { this.app && this.app.setStatus && this.app.setStatus('The formatted view could not be loaded; the source is shown', '', 'warning') } catch (_) { /* no status bar */ }
                }
            }
            nameView()
        }
        nameView()
        // Pressed without taking the focus from the text, which the view opened then takes.
        viewToggle.addEventListener('mousedown', (e) => e.preventDefault())
        viewToggle.addEventListener('click', () => {
            const wanted = editor.formatted ? 'source' : 'formatted'
            try { localStorage.setItem(TEXT_VIEW_MEMORY, wanted) } catch (_) { /* this time only */ }
            useView(wanted)
        })
        // Opened in the view used last; settled once it is open, for whatever waits on it.
        editor.ready = textViewWanted() === 'formatted' ? useView('formatted') : Promise.resolve()

        let isPreviewMode = false
        
        // Mode toggle functionality
        modeToggle.addEventListener('click', () => {
            if (isPreviewMode) {
                // Switch to edit mode
                editor.show(true)
                formatBar.style.display = ''
                viewToggle.style.display = ''
                preview.style.display = 'none'
                modeToggle.textContent = 'Preview'
                isPreviewMode = false
                editor.focus()
            } else {
                // Switch to preview mode
                preview.innerHTML = this.renderMarkdown(editor.text, node)
                colourWaitingCode(preview)
                editor.show(false)
                formatBar.style.display = 'none'
                viewToggle.style.display = 'none'
                preview.style.display = 'block'
                modeToggle.textContent = 'Edit'
                isPreviewMode = true
            }
        })
        
    let finishing = false
    const finishEditing = async (save = true) => {
            if (finishing) return
            finishing = true
            // A recording under way is part of the edit being saved: it is stopped and kept, and
            // the text waits for its reference - as for any sound or image still on its way.
            if (save) {
                const recorded = dropRecording({ keep: true })
                if (recorded || this._keepsUnderWay > 0) {
                    saveBtn.disabled = true
                    await recorded
                    await this._keeping
                }
            }
            dropMarks()
            dropRecording()
            draft.drop()
            // A textarea gives its text with every line break made `\n`: a text that came with
            // `\r\n` and was not touched is saved as it came, not as a change of its breaks.
            const edited = editor.text
            const newValue = edited === rawMarkdown.replace(/\r\n/g, '\n') ? rawMarkdown : edited
            editor.close()
            if (save) {
                // Update the element with rendered markdown
                element.innerHTML = this.renderMarkdown(newValue, node)
                this.wakeControls(element, node)
                
                const taken = await this.writeMarkdownText(element, node, newValue, () => {
                    element.style.display = displayBefore
                    editorContainer.remove()
                })
                // Given back in an editor of its own, which this one must not show the value beside.
                if (taken === false) return
            }
            
            // Clean up
            element.style.display = displayBefore
            editorContainer.remove()
        }
        
        // Event handlers
        saveBtn.addEventListener('click', () => finishEditing(true))
        cancelBtn.addEventListener('click', () => finishEditing(false))
        
        // Keyboard shortcuts. Each prevents the default, which keeps it from the formatted view's
        // own keys as well: Ctrl+Enter there would add a line to the text being saved.
        editor.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') {
                e.preventDefault()
                finishEditing(false)
            }
            if (e.ctrlKey && e.key === 'Enter') {
                e.preventDefault()
                finishEditing(true)
            }
            if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
                const command = TEXT_COMMANDS.find((c) => c.key && c.key === e.key.toLowerCase())
                if (command) {
                    e.preventDefault()
                    runTextCommand(editor, command)
                }
            }
        })
    }

    /// The row of formatting buttons above the text editor: one for each of TEXT_COMMANDS, drawn
    /// with its library icon, each applied to the selection of the editor `editorOf` answers. A
    /// press keeps the focus and the selection where they are.
    createFormatBar(editorOf) {
        const bar = document.createElement('div')
        bar.className = 'markdown-format-bar'
        bar.setAttribute('role', 'toolbar')
        let group = null
        for (const command of TEXT_COMMANDS) {
            if (!group || command.group) {
                group = document.createElement('div')
                group.className = 'markdown-format-group'
                bar.appendChild(group)
            }
            const button = document.createElement('button')
            button.type = 'button'
            button.className = `format-btn format-${command.name}`
            button.dataset.command = command.name
            const title = command.key ? `${command.title} (Ctrl+${command.key.toUpperCase()})` : command.title
            button.title = title
            button.setAttribute('aria-label', command.title)
            const icon = document.createElement('span')
            icon.className = 'icon'
            for (const [attr, value] of Object.entries(iconAttributes(command.icon))) icon.setAttribute(attr, value)
            button.appendChild(icon)
            button.addEventListener('mousedown', (e) => e.preventDefault())
            button.addEventListener('click', () => runTextCommand(editorOf(), command))
            group.appendChild(button)
        }
        return bar
    }

    /// A tick or an untick of the box on a sound in a text, `element`: that one reference's alt
    /// text is rewritten, to `transcribe` or to nothing, and the text is written as an edit of it
    /// would be. Only where the theme shows the box, and only into a text that may be changed and
    /// holds what is drawn - not a formula's result, nor a `shown` text; anywhere else the box
    /// stays as it was drawn.
    askForTranscription(element, node, player, wanted) {
        if (this.themeAt(player, 'audio-request') !== 'transcription') return null
        return this.rewriteDrawnText(element, node, (was) =>
            withSoundAlt(was, Number(player.dataset.audioIndex), wanted ? SOUND_REQUESTED : '', player.dataset.audioFile))
    }

    /// The text drawn in `element` - the node it holds, found again in the document - if a
    /// control drawn in it may rewrite it: one that may be changed and holds what is drawn, not a
    /// formula's result nor a `shown` text. Null anywhere else.
    rewritableText(element, node) {
        const doc = this.app && this.app.currentDocument
        let target = null
        try { target = (doc && this.findNodeByPath(doc, this.buildNodePath(element))) || node } catch (_) { target = node }
        if (!target || this.getEffectiveMutableMode(target, element) !== 'true') return null
        if (this.shownText(target) !== null) return null
        const raw = target.parameters && target.parameters.value
        if (raw && typeof raw === 'object' && raw.Formula !== undefined) return null
        return target
    }

    /// Rewrites the text drawn in `element` from a control drawn in it - a sound's transcription
    /// box, a task's box: `rewrite` is given what the text says and gives what it is to say, or
    /// null for nothing. It is drawn again from that and written as an edit of it would be. Only
    /// into a `rewritableText`; anywhere else nothing changes.
    rewriteDrawnText(element, node, rewrite) {
        const target = this.rewritableText(element, node)
        if (!target) return null
        const was = String(this.getNodeValue(target) ?? '')
        const now = rewrite(was)
        if (now === null || now === undefined || now === was) return null
        element.innerHTML = this.renderMarkdown(now, target)
        this.wakeControls(element, target)
        return this.writeMarkdownText(element, target, now)
    }

    /// Opens the controls of the markdown drawn in `element` - task boxes, selectors' and votes'
    /// options - where a click may rewrite the text: see `rewritableText`. They are drawn shut, so
    /// a text that cannot be changed keeps them so. Options are numbered here, in the order they
    /// stand, which is the order `withChoiceMade` and `withVoteAdded` count them in.
    wakeControls(element, node) {
        if (!element || !element.querySelector) return
        this.addCopyButtons(element)
        colourWaitingCode(element)
        const controls = element.querySelectorAll('.ov-task, .ov-choice, .ov-vote')
        if (!controls.length) return
        element.querySelectorAll('.ov-choice').forEach((option, i) => { option.dataset.choiceIndex = String(i) })
        element.querySelectorAll('.ov-vote').forEach((option, i) => { option.dataset.voteIndex = String(i) })
        const open = !!this.rewritableText(element, node)
        for (const control of controls) control.disabled = !open
        this.drawSignatures(element, node)
    }

    /// A copy button in the corner of each fenced code block of a drawn text, where agents leave
    /// commands to paste. The block goes into a holder the button stands in, so it stays in its
    /// corner while a wide block scrolls. Redrawn text is new HTML, so no block gets two.
    addCopyButtons(element) {
        for (const pre of element.querySelectorAll('pre')) {
            if (!pre.querySelector('code') || pre.parentElement.classList.contains('ov-code-block')) continue
            const holder = document.createElement('div')
            holder.className = 'ov-code-block'
            pre.replaceWith(holder)
            holder.appendChild(pre)
            const button = document.createElement('button')
            button.type = 'button'
            button.className = 'ov-copy'
            button.title = 'Copy'
            button.setAttribute('aria-label', 'Copy')
            button.textContent = 'Copy'
            holder.appendChild(button)
        }
    }

    /// A click on a code block's copy button: what the block shows goes on the clipboard, and
    /// the status line says so, since a clipboard shows nothing of what went onto it.
    async pressCopyButton(button) {
        const code = button.parentElement && button.parentElement.querySelector('pre code')
        const what = code ? code.textContent.replace(/\r?\n$/, '') : ''
        const app = this.app && (this.app.host || this.app)
        const say = (message, kind) => { try { app && app.setStatus && app.setStatus(message, '', kind) } catch (_) { /* copied all the same */ } }
        try {
            await copyText(what)
            say('Copied.', 'info')
        } catch (_) {
            say('Could not copy: the browser refused.', 'error')
        }
    }

    /// The person chips a task, a selector's option or a vote's ends with - who ticked, chose or
    /// voted, as a signed click writes them (see `pressTextControl`) - drawn as their icons alone,
    /// as on a bench, the full chip on hover. Drawn wherever the text holds them, whether or not
    /// the theme signs: the text says who.
    drawSignatures(element, node) {
        const holders = element.querySelectorAll(
            'li.ov-task-item > .ov-task-text, li.ov-choice-item > .ov-choice-text, li.ov-vote-item > .ov-vote-text, ' +
            'li.ov-choice-item > p:first-child, li.ov-vote-item > p:first-child')
        let people = null
        for (const holder of holders) {
            for (let at = holder.lastChild; at; at = at.previousSibling) {
                if (at.nodeType === 3 && !at.textContent.trim()) continue
                const chip = at.nodeType === 1 && at.classList.contains('inline-chip') && at.dataset.mark === '@' ? at : null
                if (!chip || chip.classList.contains('chip-icon-only')) break
                if (!people) people = this.tagVocabulary(node, '@')
                const known = people.get(chip.dataset.tag)
                if (known) this.iconOnlyChip(chip, chip.dataset.tag, known)
            }
        }
    }

    /// A click on a control drawn in the markdown of `element` - a task's box, a selector's or a
    /// vote's option: the control does not change itself - the text's line for it is rewritten,
    /// and the text drawn again from what it then says.
    /// Where the theme's `markdown/sign` is `me` and someone is signed in, the click is signed
    /// with their chip at the line's end.
    pressTextControl(element, node, control) {
        const list = control.classList
        // A pane beside the page has a renderer of its own, and the page's knows who is looking.
        const viewer = this.viewer || (typeof window !== 'undefined' && window.app && window.app.renderer && window.app.renderer.viewer) || ''
        const signer = viewer && this.themeAt(element, 'markdown-sign') === 'me' ? viewer : null
        return this.rewriteDrawnText(element, node, (was) => {
            if (list.contains('ov-task')) return withTaskTicked(was, Number(control.dataset.taskIndex), !control.hasAttribute('checked'), signer)
            if (list.contains('ov-choice')) return withChoiceMade(was, Number(control.dataset.choiceIndex), signer)
            if (list.contains('ov-vote')) return withVoteToggled(was, Number(control.dataset.voteIndex), signer)
            return null
        })
    }

    /// Writes a markdown text's new value: into the document, and then through its `on change`
    /// when it has one, which carries the text with it as one change, else as an edit of the
    /// field. The markdown editor's Save and a sound's transcription box both write through it.
    /// `beforeHandler` runs just before the handler is asked, for what has to leave the page first.
    async writeMarkdownText(element, node, newValue, beforeHandler = () => {}) {
        // Compute field path for selective updates and guarded marking
        let fieldPath = null
        try { fieldPath = this.buildNodePath(element).join('/') } catch(_) {}
        // Snapshot any pre-existing explicit value to support guarded restore on save
        let preExistingValueSnapshot = undefined
        let targetNode = null
        try {
            if (fieldPath && this.app && this.app.currentDocument) {
                targetNode = this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/'))
                if (targetNode && targetNode.parameters && targetNode.parameters.value !== undefined) {
                    try { preExistingValueSnapshot = JSON.parse(JSON.stringify(targetNode.parameters.value)) } catch(_) { preExistingValueSnapshot = targetNode.parameters.value }
                }
            }
        } catch(_) { /* best-effort */ }
        
        // What it said before, read before it is overwritten - see the call below.
        let was = null
        try { was = this.getNodeValue(targetNode || node) } catch(_) {}

        // Update the node value in the document structure (prefer resolved target by path)
        try {
            if (targetNode) this.updateNodeValue(targetNode, newValue)
            else this.updateNodeValue(node, newValue)
        } catch(_) { this.updateNodeValue(node, newValue) }
        if (DEBUG_MODE) console.log('Markdown field updated:', node.name, newValue)

        // If this was a guarded edit, mark flags so serializer can drop/revert
        try {
            const wasGuarded = element && element.getAttribute && element.getAttribute('data-guarded-edit') === '1'
            if (wasGuarded && (targetNode || fieldPath)) {
                const tgt = targetNode || (this.findNodeByPath(this.app.currentDocument, String(fieldPath).split('/')))
                if (tgt) {
                    if (!tgt.parameters) tgt.parameters = {}
                    tgt.parameters._guarded_edit = { Boolean: true }
                    if (preExistingValueSnapshot === undefined) {
                        tgt.parameters._guarded_was_new_override = { Boolean: true }
                    } else {
                        try { tgt.parameters._guarded_original_value = JSON.parse(JSON.stringify(preExistingValueSnapshot)) } catch(_) { tgt.parameters._guarded_original_value = preExistingValueSnapshot }
                    }
                }
                try { element.removeAttribute('data-guarded-edit') } catch(_) {}
            }
        } catch(_) { /* best-effort */ }

        // With an `on change` and a file, the text travels with the handler and the two
        // are written as one change, as an enum's pick is. Written first and the handler
        // asked for after, the handler's write landed before the text's did, and the
        // text was lost: a comment edited in a project tracker came back empty.
        if (this.declaresEvent(node, 'change') && this.app && this.app.currentFile) {
            beforeHandler()
            let taken = true
            try { taken = (await this.emitEvent(node, element, 'change', { String: newValue })) !== false } catch(_) { taken = false }
            if (!taken) this.giveBackUnwritten(element, targetNode || node, was, newValue)
            return taken
        }

        // Mark document as modified
        if (this.app && this.app.markDocumentModified) {
            this.app.markDocumentModified()
        }
        // Trigger reevaluation so formulas/computed params refresh
        if (this.app && this.app.reevaluateDocumentSelective) {
            // Try to determine field path for selective update
            try {
                const fp = fieldPath || this.buildNodePath(element).join('/')
                // With the value - see the note in `createTagsElement`, which had the
                // same fault. Naming only the path says "this changed, work out what
                // follows from it" and leaves the change itself to the save, so the
                // document went up as text and was written over the file. Every other
                // field already passes the value; this one did not, so editing a
                // markdown field was the one edit that still sent the document.
                Promise.resolve(this.app.reevaluateDocumentSelective(
                    [fp], [{ path: fp, oldValue: was, newValue }]
                )).then((result) => {
                    // The value is off the page by then, and why said beside it.
                    if (result && result.refused) this.giveBackUnwritten(element, targetNode || node, was, newValue)
                }).catch(() => { /* drawn as it was */ })
            } catch (e) {
                if (DEBUG_MODE) console.warn('Failed to build field path, falling back to full update:', e)
                this.app.reevaluateDocumentSelective([])
            }
        }
// Emit change event for actions
try { await this.emitEvent(node, element, 'change') } catch(_) {}
// Also bubble a change event to the nearest link-proxy container (if any),
// so containers can react (e.g., ensure_in_list for phantom links)
try {
    let p = element
    while (p && p !== document.body && !p.hasAttribute?.('data-link-proxy')) { p = p.parentElement }
    if (p && p.dataset && p.dataset.path) {
        await this.emitEvent(node, p, 'change')
    }
} catch(_) {}
    }

    /// A text whose write was turned down - the entry it was written in gone from the file, or
    /// the document saying no - is not lost with its editor: the field is shown as the file still
    /// has it, and opened again with the text, beside the line that says why.
    giveBackUnwritten(element, node, was, text) {
        try { this.updateNodeValue(node, was ?? '') } catch (_) { /* shown as it was drawn */ }
        const drawn = element && element.isConnected ? element
            : (node && node.__uid ? this.scopedOne(`[data-uid="${node.__uid}"]`) : null)
        const value = drawn && (drawn.classList.contains('field-value') || drawn.classList.contains('text-content')
            ? drawn : drawn.querySelector('.field-value, .text-content'))
        if (!value || !value.parentNode) return
        value.innerHTML = this.renderMarkdown(String(was ?? ''), node)
        colourWaitingCode(value)
        const said = this._lastSaid
        this.makeMarkdownFieldEditable(value, node, text)
        // Said again under the editor: the field it was said beside may have been drawn again
        // while the write was on its way.
        const editor = value.nextElementSibling
        if (said && editor && editor.classList.contains('markdown-editor-container')) {
            this.sayRefused(editor, `${said.replace(/[.\s]*$/, "")}. The text is kept here.`)
        }
        // Kept as typed text is, should the page go before it is saved - to sign in again, say.
        const typed = editor && editor.querySelector('textarea.markdown-editor')
        if (typed) typed.dispatchEvent(new Event('input', { bubbles: true }))
    }

    renderMarkdown(text, node = null) {
        const html = this.drawingHere(() => this._renderMarkdownAlone(text))
        return typeof text === 'string' && MAY_HOLD_A_CHIP.test(text) ? this.drawChipsInHtml(html, node) : html
    }

    /// One of Overseer's marks - a chip, an icon, a coloured or moving span, an image or a sound -
    /// drawn from its source alone as the markdown of `node` draws it, for the text editor's
    /// formatted view to show in its place. Null when what is drawn holds nothing but text: a
    /// mark that does not parse stays the text it is.
    drawnMark(source, node) {
        const holder = document.createElement('div')
        holder.innerHTML = this.renderMarkdown(source, node)
        const drawn = holder.children.length === 1 && holder.firstElementChild.tagName === 'P' ? holder.firstElementChild : null
        if (!drawn || !drawn.querySelector('*')) return null
        const mark = document.createElement('span')
        mark.className = 'markdown-enabled'
        mark.append(...drawn.childNodes)
        return mark
    }

    /// The `<#key>`s of drawn markdown, as chips - outside code, where `<#key>` is how the
    /// marker itself is written about, and outside the tags, whose attributes hold text alone.
    /// See `inlineChip`.
    drawChipsInHtml(html, node) {
        return html.split(/(<code[\s\S]*?<\/code>|<[^<>]*>)/).map((part, i) => i % 2 === 1 ? part
            : part.replace(CHIP_IN_HTML, (_, mark, key) => this.inlineChip(key, node, mark).outerHTML)).join('')
    }

    _renderMarkdownAlone(text) {
        restartMarkdownCounts()
        try {
            const withIcons = typeof text === 'string' && text.indexOf('<icon=') !== -1 ? markIcons(text) : text
            return drawColourMarks(drawIconMarks(writtenInTags(markdown.parse(markColourTags(withIcons)))));
        } catch (error) {
            console.warn('Markdown parsing error:', error);
            // Fallback to basic markdown rendering, of the text escaped first for the same reason.
            return drawIconMarks(escapeHtml(markIcons(String(text ?? '')))
                .replace(/\*\*(.*?)\*\*/g, '<strong>$1</strong>')
                .replace(/\*(.*?)\*/g, '<em>$1</em>')
                .replace(/\n/g, '<br>'));
        }
    }
}
