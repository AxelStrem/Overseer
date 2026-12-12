import { millisecondsSaid } from './shared.js'
import { OPENING_CALLS } from '../calls.js'

// Presses: taps, double taps and holds, and what takes them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class PressMethods {
    /**
     * A whole entry as the thing you press.
     *
     * A button is its own node, so pressing one means hitting it - and on a phone, ticking a
     * shopping item off meant hitting a small button at the end of a row that is mostly not the
     * button. A div that declares `on click` is pressed wherever it is touched instead.
     *
     * Wherever nothing inside it answers for itself, that is - see `whatTakesTheTap`. The press
     * itself goes the way a button's does, by the div's path, and the backend never knew the
     * difference: the owner of an `on click` was always any node.
     *
     * Not a link proxy: that draws a button of its own for an `on click`, in `renderEventControls`,
     * and pressing the proxy as well would be the same action twice.
     */
    makePressable(element, node) {
        const type = (node.node_type || node.type || '').toLowerCase()
        const drawnAsAField = ['tab', 'list', 'string', 'textbox', 'text', 'tags', 'enum', 'int', 'float',
            'date', 'timestamp', 'bool', 'button', 'checkbox', 'chart', 'mount'].includes(type)
        if (drawnAsAField) return
        const taps = this.declaresEvent(node, 'click')
        const doubles = this.declaresEvent(node, 'dblclick')
        if (!taps && !doubles && !this.declaresEvent(node, 'hold')) return
        if (node.parameters && node.parameters.link !== undefined) return

        if (doubles) this.listenForDoubleTap(element, node)
        if (!taps && !this.declaresEvent(node, 'hold')) return

        element.classList.add('overseer-pressable')
        element.setAttribute('role', 'button')
        element.tabIndex = 0

        const reachesThis = (event) => this.whatTakesTheTap(event.target, element) === element
        const press = (how) => {
            if (!taps) return
            this.emitEvent(node, element, 'click', undefined, how)
                .catch((err) => console.warn('Action execution failed:', err))
        }
        this.listenForNewTab(element, node, { reaches: reachesThis, press })
        // Before the click listener below, so that the click ending a hold never reaches it.
        this.listenForHold(element, node, { reaches: reachesThis, onTap: press })

        element.addEventListener('click', (event) => {
            if (!reachesThis(event)) return
            // A drag to select some text ends in a click, and copying a name is not buying it.
            try {
                const selected = window.getSelection()
                if (selected && !selected.isCollapsed && element.contains(selected.anchorNode)) return
            } catch (_) { /* no selection to speak of */ }
            // Whatever let the tap through must not act on it as well: a checkbox that only
            // shows something would flip under the finger and then flip back.
            event.preventDefault()
            press(this.newTabAsked(event, node) ? { newTab: true } : undefined)
        })
        element.addEventListener('keydown', (event) => {
            if (event.target !== element) return
            if (event.key !== 'Enter' && event.key !== ' ') return
            event.preventDefault()
            press()
        })

        // Looking pressable where a tap would press it, and not over a field that keeps its own.
        element.addEventListener('pointerover', (event) => {
            element.classList.toggle('would-press', reachesThis(event))
        })
        element.addEventListener('pointerdown', (event) => {
            if (reachesThis(event)) element.classList.add('is-pressed')
        })
        const letGo = () => element.classList.remove('is-pressed')
        element.addEventListener('pointerup', letGo)
        element.addEventListener('pointercancel', letGo)
        element.addEventListener('pointerleave', () => {
            letGo()
            element.classList.remove('would-press')
        })
    }

    /**
     * A double click - a double tap on a phone - on a node that declares `on dblclick`, wherever
     * nothing inside it answers for itself: a field that can be edited there keeps its own double
     * tap, which edits it. The clicks that make it up are clicks as ever, so a node with both
     * `on click` and `on dblclick` runs its click on each of them first.
     *
     * A node that only answers a double tap is not drawn as pressable: a single click on it does
     * nothing, and a row that lit up under the pointer would say otherwise. It is marked all the
     * same, so that the worked-out values in it pass their double taps on to it, and so that one
     * inside another such node takes the double tap itself.
     */
    listenForDoubleTap(element, node) {
        element.dataset.doubleTaps = '1'
        element.addEventListener('dblclick', (event) => {
            if (this.whatTakesTheTap(event.target, element, 'dblclick') !== element) return
            // The browser selects the word under a double click; here it was a gesture, not that.
            try { window.getSelection()?.removeAllRanges() } catch (_) { /* nothing selected */ }
            this.emitEvent(node, element, 'dblclick')
                .catch((err) => console.warn('Action execution failed:', err))
        })
    }

    /// How long a press on the node has to be held to be a hold, in milliseconds: `hold=2` and
    /// `hold="2s"` are two seconds, `hold="600ms"` is what it says, and a node that says nothing
    /// waits a little over half a second, about as long as a phone's own long press.
    holdTimeOf(node) {
        return millisecondsSaid(this.getParameterValue(node, 'hold')) ?? 600
    }

    /**
     * Tell a tap from a hold, for a node that declares `on hold`.
     *
     * A press held still for the node's hold time runs `on hold`, and the click the browser sends
     * when it is let go is swallowed; one let go sooner is a click as ever, left to the listener
     * registered after this one, which is why this one has to be registered first. A press that
     * moves away or is taken over by a scroll is neither. A right-click is a hold at once, since a
     * mouse has a button for it; a phone's long press brings up the same event, and there the
     * timer decides instead. From the keyboard, Enter or Space held is a hold, and let go sooner
     * is `onTap`.
     *
     * A drag that has begun on a movable list's entry is a drag, and not a hold as well.
     */
    listenForHold(element, node, { reaches = () => true, onTap = () => {} } = {}) {
        if (!this.declaresEvent(node, 'hold')) return
        element.dataset.holds = '1'
        const hold = () => this.emitEvent(node, element, 'hold')
            .catch((err) => console.warn('Action execution failed:', err))
        let timer = null
        let start = null
        let swallow = false
        const stop = () => {
            if (timer) clearTimeout(timer)
            timer = null
            this.hideHoldFill(element)
        }
        const abandon = () => {
            if (!timer) return
            stop()
            swallow = true
        }
        const arm = (onTime) => {
            stop()
            const ms = this.holdTimeOf(node)
            timer = setTimeout(() => {
                timer = null
                this.hideHoldFill(element)
                if (this._entryDrag && this._entryDrag.started) return
                onTime()
            }, ms)
            this.showHoldFill(element, ms)
        }

        element.addEventListener('click', (event) => {
            if (!swallow) return
            swallow = false
            event.preventDefault()
            event.stopImmediatePropagation()
        })
        element.addEventListener('pointerdown', (event) => {
            swallow = false
            if (event.pointerType === 'mouse' && event.button !== 0) return
            if (!reaches(event)) return
            start = { x: event.clientX, y: event.clientY, id: event.pointerId, touch: event.pointerType !== 'mouse' }
            arm(() => { swallow = true; hold() })
        })
        element.addEventListener('pointermove', (event) => {
            if (!timer || !start || event.pointerId !== start.id) return
            if (Math.hypot(event.clientX - start.x, event.clientY - start.y) > 10) abandon()
        })
        element.addEventListener('pointerup', () => { stop(); start = null })
        element.addEventListener('pointercancel', () => { abandon(); start = null })
        element.addEventListener('pointerleave', () => { abandon(); start = null })
        element.addEventListener('contextmenu', (event) => {
            if (!reaches(event)) return
            event.preventDefault()
            // A finger held down is the timer's to decide; the menu a phone offers is not wanted.
            if (timer && start && start.touch) return
            stop()
            start = null
            hold()
        })

        let keyDown = false
        const isPressKey = (event) => event.target === element && (event.key === 'Enter' || event.key === ' ')
        // In the capture phase, so that a pressable div's own keydown, which taps at once, never
        // sees a key that may turn out to be a hold.
        element.addEventListener('keydown', (event) => {
            if (!isPressKey(event)) return
            event.preventDefault()
            event.stopImmediatePropagation()
            if (event.repeat || keyDown) return
            keyDown = true
            arm(() => { keyDown = false; hold() })
        }, true)
        element.addEventListener('keyup', (event) => {
            if (!isPressKey(event)) return
            // A button clicks itself when Space is let go.
            event.preventDefault()
            if (!keyDown) return
            keyDown = false
            stop()
            onTap()
        }, true)
        element.addEventListener('blur', () => { keyDown = false; stop() })
    }

    /// Whether a node has an `on <event>` block - the backend's own test for having something to run.
    /**
     * Whether a click on the node goes to a document: its `on click` calls, at any depth, one of
     * the operations that open one (`OPENING_CALLS`). Only such a node opens in a new tab on a
     * middle click; on any other a middle click would press it, and pressing Undo with the wheel
     * is no one's idea of opening something.
     */
    opensADocument(node) {
        const kids = node && Array.isArray(node.children) ? node.children : []
        const handler = kids.find((c) => c && (c.node_type || c.type) === 'on' && c.name === 'click')
        const calls = (actions) => (Array.isArray(actions) ? actions : []).some((action) => {
            if (!action) return false
            if (String(action.node_type || action.type || '').toLowerCase() === 'call') {
                const said = action.parameters && action.parameters.name
                const name = typeof said === 'string' ? said
                    : said && typeof said === 'object' && typeof said.String === 'string' ? said.String
                    : null
                if (name && OPENING_CALLS.has(name)) return true
            }
            return calls(action.children)
        })
        return !!handler && calls(handler.children)
    }

    /// Whether a click asks for a new tab: Ctrl+click (Cmd on a Mac) as browsers have it, on what
    /// opens a document, in a browser. The desktop app has no tabs, and there it is a plain press.
    newTabAsked(event, node) {
        if (!event || !(event.ctrlKey || event.metaKey)) return false
        return this.inABrowser() && this.opensADocument(node)
    }

    inABrowser() {
        return typeof window !== 'undefined' && window.__OVERSEER_HOST__ === 'browser'
    }

    /**
     * A middle click on what opens a document opens it in a new tab, as it would a link. The
     * wheel's press fires no `click`, only `auxclick`, so without this it did nothing at all. Its
     * `mousedown` is held back too, so Windows' scrolling with the wheel held does not start.
     * Anything else is left to the browser.
     */
    listenForNewTab(element, node, { reaches = () => true, press }) {
        if (!this.inABrowser() || !this.opensADocument(node)) return
        const wheel = (event) => event.button === 1 && reaches(event)
        element.addEventListener('mousedown', (event) => {
            if (wheel(event)) event.preventDefault()
        })
        element.addEventListener('auxclick', (event) => {
            if (!wheel(event)) return
            event.preventDefault()
            press({ newTab: true })
        })
    }

    declaresEvent(node, eventName) {
        const kids = node && Array.isArray(node.children) ? node.children : []
        return kids.some(c => c && (c.node_type || c.type) === 'on' && c.name === eventName)
    }

    /**
     * Which of the things under a tap it belongs to.
     *
     * Walked outwards from what was touched to the pressable entry, and the first thing on the
     * way that answers for itself keeps it. A control that can be changed does: a double tap on
     * an amount has to edit it, and the first tap of the two must not have bought the thing on
     * the way. Anything that cannot be changed from here lets it through - a worked-out name, a
     * checkbox that only shows something, a date, a group or a list with no action of its own -
     * so the whole of an entry is its button except the parts that are something else's. An
     * entry inside another pressable entry is the first thing reached, so the innermost wins.
     * For a double tap, `gesture` is `dblclick`, and a node inside that answers double taps is
     * such an entry too.
     */
    whatTakesTheTap(target, pressable, gesture = 'click') {
        let el = target
        while (el && el !== pressable) {
            if (el.classList && el.classList.contains('overseer-pressable')) return el
            if (gesture === 'dblclick' && el.dataset && el.dataset.doubleTaps === '1') return el
            if (this.answersForItself(el)) return el
            el = el.parentElement
        }
        return pressable
    }

    answersForItself(el) {
        if (!el || !el.tagName) return false
        const tag = el.tagName
        // What the page puts there itself: an editor open on a field, a link in some markdown.
        if (tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable) return true
        if (tag === 'A') return el.hasAttribute('href')
        if (tag === 'INPUT') {
            // A task's box or a selector's option in a text keeps its press when it can be clicked.
            if (el.classList && (el.classList.contains('ov-task') || el.classList.contains('ov-choice'))) return !el.disabled
            // A field's checkbox is decided by its field, which knows whether it can change.
            if (el.type === 'checkbox' && el.parentElement && el.parentElement.closest('.overseer-field')) return false
            return !el.disabled
        }
        if (tag === 'BUTTON') {
            if (el.disabled) return false
            // A vote's option in a text, or a code block's copy button, is drawn by no node of its own.
            if (el.classList.contains('ov-vote') || el.classList.contains('ov-copy')) return true
            // A document's button with nothing to do is as inert as a label.
            const declared = this.nodeDrawnBy(el)
            return declared ? (this.declaresEvent(declared, 'click') || this.declaresEvent(declared, 'hold')) : true
        }
        if (el.classList.contains('overseer-field')) {
            const declared = this.nodeDrawnBy(el)
            return declared ? this.canBeChangedHere(declared, el) : false
        }
        return false
    }

    /// The document node an element was drawn for, when it was drawn for one.
    nodeDrawnBy(el) {
        try {
            const uid = el.dataset && el.dataset.uid
            if (uid && this._uidToNode && this._uidToNode.has(uid)) return this._uidToNode.get(uid)
            if (el.dataset && el.dataset.path) {
                return this.findNodeByPath(this.app.currentDocument, JSON.parse(el.dataset.path))
            }
        } catch (_) { /* not one of ours */ }
        return null
    }

    /**
     * Whether a field can be changed where it is drawn.
     *
     * A date or a timestamp has no editor at all. A worked-out value has one, but it opens on the
     * formula, which is not something anyone means to edit from a list row - so inside something
     * pressable it counts as fixed, and passes its taps on rather than keeping them.
     */
    canBeChangedHere(node, el) {
        const type = (node.node_type || node.type || '').toLowerCase()
        if (!['string', 'textbox', 'text', 'int', 'float', 'bool', 'checkbox', 'tags', 'enum'].includes(type)) return false
        // A textbox's worked-out value is only where it starts; what is typed goes over it.
        if (type !== 'textbox' && this.parameterHasFormula(node, 'value')) return false
        return this.getEffectiveMutableMode(node, el) !== 'false'
    }

    /// A field that passes its taps to the entry it sits in cannot also answer a double tap.
    passesItsTapsOn(el, node) {
        return !!(el && el.closest && el.closest('.overseer-pressable, [data-double-taps="1"]')) && !this.canBeChangedHere(node, el)
    }

    // Render simple controls for event handler blocks (e.g., an on click button)
    renderEventControls(node, container) {
        try {
            if (!node || !Array.isArray(node.children)) return
            const handlers = node.children.filter(ch => (ch?.node_type || ch?.type || '').toLowerCase() === 'on' && this.isEventHandlerName(ch.name))
            for (const h of handlers) {
                const ev = String(h.name).toLowerCase()
                // Look for a button under the handler to derive label/icon
                let label = 'Action'
                let icon = null
                try {
                    const btn = (h.children || []).find(c => (c.node_type || c.type || '').toLowerCase() === 'button')
                    if (btn) {
                        const maybe = this.getParameterValue(btn, 'label')
                        if (maybe) label = String(maybe)
                        const ic = this.getParameterValue(btn, 'icon')
                        if (ic) icon = String(ic)
                    }
                } catch(_) {}

                const btnEl = document.createElement('button')
                btnEl.className = 'overseer-button'
                if (icon) {
                    btnEl.classList.add('icon-button')
                    btnEl.appendChild(this.createIconElement(icon))
                } else {
                    const labelSpan = document.createElement('span')
                    labelSpan.className = 'overseer-button-label'
                    this.setTextWithIcons(labelSpan, label)
                    btnEl.appendChild(labelSpan)
                }
                btnEl.addEventListener('click', async () => {
                    try { await this.emitEvent(node, container, ev) } catch(_) {}
                })
                container.appendChild(btnEl)
            }
        } catch(_) { /* ignore */ }
    }
}
