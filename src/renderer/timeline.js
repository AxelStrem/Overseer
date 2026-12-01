import { DAY_MS, calendarDay, calendarWeekday, WEEK_DAYS, MONTH_NAMES } from './shared.js'

// The longest range a timeline draws, as a calendar's is: past it the page would hold a column for
// every day of decades.
const TIMELINE_MOST_DAYS = 3660

// A list drawn as a timeline: each entry a bar across the days from its start to its end, packed
// into lanes so that none overlap.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class TimelineMethods {
    /**
     * A list drawn as a timeline - `view="timeline", start="starts", end="ends"`, two date or
     * timestamp fields of its entries. Each entry is drawn as it always is, from its template,
     * and then laid across the days it spans, so a bar is styled, pressed and unfolded as the
     * template says, and a filter, a sort and a window work on a timeline as on any list.
     *
     * Written to be run again at any time - see `arrangeTimelines`.
     */
    setUpTimeline(element, node) {
        if (!element || !node) return
        if (String(this.getParameterValue(node, 'view') || '') !== 'timeline') return
        const start = this.pickedField(node, 'start')
        if (!start || this.entriesAreTabs(node) || !this.timelineFieldOf(node, start)) return
        const end = this.pickedField(node, 'end')
        element.dataset.timelineStart = start
        if (end && this.timelineFieldOf(node, end)) element.dataset.timelineEnd = end
        else delete element.dataset.timelineEnd
        // The days lay the timeline out; the list's own direction would only fight them.
        element.classList.add('view-timeline')
        element.classList.remove('layout-vertical', 'layout-horizontal', 'layout-flow')
        // A drag writes the entry's days, so it is offered wherever they could be written.
        if (this.getEffectiveMutableMode(node, element) !== 'false') element.dataset.timelineDrag = '1'
        else delete element.dataset.timelineDrag
        this.arrangeTimeline(element, node)
        if (element.dataset.timelineDrag === '1') this.listenForTimelineDrags(element)
    }

    /// A date or timestamp field of a list's entries, by name: on its first entry, or on the
    /// template it makes them from. Null when the name is no such field.
    timelineFieldOf(list, name) {
        const isDate = (field) => ['date', 'timestamp'].includes(String(field?.node_type || field?.type || '').toLowerCase())
        for (const entry of list.children || []) {
            const found = this.entryField(entry, name)
            if (found) return isDate(found) ? found : null
        }
        const template = this.templateNamed(this.entryTemplateOf(list))
        const found = template ? this.entryField(template, name) : null
        return isDate(found) ? found : null
    }

    /// The day a date or timestamp field of an entry holds, as midnight UTC in milliseconds, or
    /// null. A timestamp counts as the day it falls on, as it is written.
    timelineDayOf(entry, name) {
        if (!name) return null
        const field = this.entryField(entry, name)
        const value = field ? String(this.getNodeValue(field) ?? '').trim() : ''
        return calendarDay(value.slice(0, 10))
    }

    /// Today in the reader's own time zone, counted as a calendar counts its days.
    timelineToday() {
        const now = new Date()
        return Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())
    }

    /// The days a timeline shows, `{ first, last }`: its `from=` and `to=`, or the `period=`
    /// holding `at=` (today when it says nothing), as a calendar reads them; with neither, from
    /// the first start to the last end among its entries. Null when there is nothing to show.
    timelineRange(node, spans) {
        const said = (name) => calendarDay(String(this.getParameterValue(node, name) ?? '').trim().slice(0, 10))
        let first = null
        let last = null
        const period = String(this.getParameterValue(node, 'period') ?? '').trim().toLowerCase()
        if (['day', 'week', 'month', 'year'].includes(period)) {
            const at = said('at') ?? this.timelineToday()
            const d = new Date(at)
            if (period === 'day') { first = at; last = at }
            if (period === 'week') {
                const weekStart = WEEK_DAYS.indexOf(String(this.contextAt(node, 'week_start') ?? '').trim().toLowerCase())
                first = at - ((calendarWeekday(at) - Math.max(weekStart, 0) + 7) % 7) * DAY_MS
                last = first + 6 * DAY_MS
            }
            if (period === 'month') {
                first = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1)
                last = Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)
            }
            if (period === 'year') {
                first = Date.UTC(d.getUTCFullYear(), 0, 1)
                last = Date.UTC(d.getUTCFullYear(), 11, 31)
            }
        }
        first = said('from') ?? first
        last = said('to') ?? last
        if (first === null) first = spans.length ? Math.min(...spans.map((s) => s.from)) : null
        if (last === null) last = spans.length ? Math.max(...spans.map((s) => s.to)) : null
        if (first === null && last === null) return null
        if (first === null) first = last
        if (last === null) last = first
        if (last < first) return null
        if ((last - first) / DAY_MS + 1 > TIMELINE_MOST_DAYS) {
            console.warn('A timeline is drawn over its first ten years only')
            last = first + (TIMELINE_MOST_DAYS - 1) * DAY_MS
        }
        return { first, last }
    }

    /// Lay each entry of a timeline across its days, the header and the days' marks drawn afresh.
    arrangeTimeline(element, node) {
        const startName = element.dataset.timelineStart
        if (!startName) return
        const endName = element.dataset.timelineEnd || ''
        const key = element.dataset.path || ''

        const drawn = new Map()
        for (const el of element.querySelectorAll(':scope > [data-uid], :scope > .overseer-timeline > .timeline-area > [data-uid]')) {
            drawn.set(el.getAttribute('data-uid'), el)
        }
        const old = element.querySelector(':scope > .overseer-timeline')
        const scrolledTo = old ? old.scrollLeft : null
        old?.remove()

        // Each entry drawn, with the days it spans: one day when it has no end, or an end before
        // its start.
        const spans = []
        for (const entry of this.inDisplayOrder(node)) {
            const el = entry && entry.__uid ? drawn.get(entry.__uid) : null
            if (!el) continue
            const from = this.timelineDayOf(entry, startName)
            let to = this.timelineDayOf(entry, endName)
            if (to === null || (from !== null && to < from)) to = from
            spans.push({ el, from, to })
        }
        const range = this.timelineRange(node, spans.filter((s) => s.from !== null))

        const frame = document.createElement('div')
        frame.className = 'overseer-timeline'
        const area = document.createElement('div')
        area.className = 'timeline-area'
        frame.appendChild(area)
        element.insertBefore(frame, element.firstChild)

        const days = range ? Math.round((range.last - range.first) / DAY_MS) + 1 : 0
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        area.style.gridTemplateColumns = `repeat(${Math.max(days, 1)}, var(--ov-timeline-day))`
        area.dataset.headRows = headed && days ? '2' : '0'
        area.dataset.days = String(days)
        if (range) area.dataset.first = String(range.first)

        const put = (className, column, text) => {
            const el = document.createElement('div')
            el.className = className
            el.style.gridColumn = column
            if (text !== undefined) el.textContent = text
            area.appendChild(el)
            return el
        }
        if (days) {
            const today = this.timelineToday()
            for (let i = 0; i < days; i++) {
                const ms = range.first + i * DAY_MS
                const date = new Date(ms)
                if (headed && (i === 0 || date.getUTCDate() === 1)) {
                    // A month is named over its days in view, its year beside it.
                    const monthEnds = Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)
                    const through = Math.min(days, i + Math.round((monthEnds - ms) / DAY_MS) + 1)
                    const month = put('timeline-month', `${i + 1} / ${through + 1}`, `${MONTH_NAMES[date.getUTCMonth()]} ${date.getUTCFullYear()}`)
                    month.style.gridRow = '1'
                }
                if (headed) {
                    const day = put('timeline-date', `${i + 1}`, String(date.getUTCDate()))
                    day.style.gridRow = '2'
                    day.title = date.toISOString().slice(0, 10)
                    if (calendarWeekday(ms) >= 5) day.classList.add('timeline-weekend')
                    if (ms === today) day.classList.add('timeline-today')
                }
                // The days' marks run under the bars, down every lane - see `packTimeline`.
                if (calendarWeekday(ms) >= 5) put('timeline-mark timeline-weekend', `${i + 1}`)
                if (ms === today) put('timeline-mark timeline-today', `${i + 1}`)
            }
        }

        for (const { el, from, to } of spans) {
            area.appendChild(el)
            delete el.dataset.timelineFrom
            delete el.dataset.timelineTo
            el.classList.remove('timeline-cut-start', 'timeline-cut-end')
            // An entry with no start, or none of whose days are in view, has no place to stand.
            const shown = !!range && from !== null && to >= range.first && from <= range.last
            el.classList.toggle('timeline-out', !shown)
            if (!shown) continue
            const a = Math.round((Math.max(from, range.first) - range.first) / DAY_MS)
            const b = Math.round((Math.min(to, range.last) - range.first) / DAY_MS)
            el.dataset.timelineFrom = String(a)
            el.dataset.timelineTo = String(b)
            el.style.gridColumn = `${a + 1} / ${b + 2}`
            // A side that runs on past the range is drawn cut square.
            el.classList.toggle('timeline-cut-start', from < range.first)
            el.classList.toggle('timeline-cut-end', to > range.last)
            this.gripTimelineBar(element, el)
        }
        this.packTimeline(element)

        // Where the reader had scrolled to, kept across the list being drawn again; drawn for the
        // first time, today stands near the left edge when it is in view.
        if (!this._timelineScroll) this._timelineScroll = new Map()
        const kept = scrolledTo ?? this._timelineScroll.get(key)
        frame.addEventListener('scroll', () => this._timelineScroll.set(key, frame.scrollLeft), { passive: true })
        const place = () => {
            if (kept !== undefined && kept !== null) { frame.scrollLeft = kept; return }
            const today = range ? Math.round((this.timelineToday() - range.first) / DAY_MS) : -1
            if (today > 0 && today < days) {
                const width = frame.scrollWidth / Math.max(days, 1)
                frame.scrollLeft = Math.max(0, (today - 2) * width)
            }
        }
        if (element.isConnected) place()
        else requestAnimationFrame(place)
    }

    /// Put the bars a timeline shows into lanes, each in the first lane free from its start
    /// on, earlier starts first and the longer of two that start together; a bar a filter hides
    /// keeps no lane. A lane is as tall as its tallest bar, and the days' marks run down them all.
    packTimeline(element) {
        const area = element.querySelector(':scope > .overseer-timeline > .timeline-area')
        if (!area) return
        const bars = Array.from(area.children)
            .filter((el) => el.hasAttribute('data-uid') && el.dataset.timelineFrom !== undefined)
            .map((el, order) => ({ el, order, a: Number(el.dataset.timelineFrom), b: Number(el.dataset.timelineTo) }))
        const shown = bars.filter(({ el }) => !el.hidden && !el.classList.contains('filtered-out'))
        shown.sort((x, y) => x.a - y.a || (y.b - y.a) - (x.b - x.a) || x.order - y.order)
        const lanesEnd = []
        const headRows = Number(area.dataset.headRows || 0)
        for (const bar of shown) {
            let lane = lanesEnd.findIndex((end) => end < bar.a)
            if (lane < 0) { lane = lanesEnd.length; lanesEnd.push(bar.b) } else lanesEnd[lane] = bar.b
            bar.el.style.gridRow = String(headRows + lane + 1)
        }
        const lanes = Math.max(lanesEnd.length, 1)
        area.style.gridTemplateRows = `${headRows ? 'auto auto ' : ''}repeat(${lanes}, auto)`
        for (const mark of area.querySelectorAll(':scope > .timeline-mark')) {
            mark.style.gridRow = `${headRows + 1} / ${headRows + lanes + 1}`
        }
    }

    /// A bar of a timeline that can be changed has a grip at each side it can be stretched by:
    /// its start, and its end when the list names an end field. Not on a side drawn cut, whose
    /// edge is not its day.
    gripTimelineBar(list, el) {
        const sides = []
        if (list.dataset.timelineDrag === '1') {
            if (!el.classList.contains('timeline-cut-start')) sides.push('start')
            if (list.dataset.timelineEnd && !el.classList.contains('timeline-cut-end')) sides.push('end')
        }
        for (const grip of el.querySelectorAll(':scope > .timeline-grip')) {
            if (!sides.includes(grip.dataset.side)) grip.remove()
        }
        for (const side of sides) {
            if (el.querySelector(`:scope > .timeline-grip[data-side="${side}"]`)) continue
            const grip = document.createElement('div')
            grip.className = `timeline-grip timeline-grip-${side}`
            grip.dataset.side = side
            grip.title = side === 'start' ? 'Drag to change its start' : 'Drag to change its end'
            el.appendChild(grip)
        }
    }

    /// The listeners a timeline's bars are dragged by - once for each list element.
    listenForTimelineDrags(element) {
        if (element.__timelineDrag) return
        element.__timelineDrag = true
        element.addEventListener('pointerdown', (event) => this.armTimelineDrag(event, element))
        // A drag ends in a click on the bar it moved, and that is not a press.
        element.addEventListener('click', (event) => {
            if (!this._dragJustEnded) return
            event.preventDefault()
            event.stopPropagation()
        }, true)
    }

    /// How wide one day of a timeline is on the page: its columns as the browser lays them out,
    /// or else the bar's width over its days.
    timelineDayWidth(area, bar) {
        try {
            const first = parseFloat(String(getComputedStyle(area).gridTemplateColumns || '').split(' ')[0])
            if (first > 0 && !String(getComputedStyle(area).gridTemplateColumns).includes('repeat')) return first
        } catch (_) { /* measured from the bar instead */ }
        const span = Number(bar.dataset.timelineTo) - Number(bar.dataset.timelineFrom) + 1
        const width = bar.getBoundingClientRect().width
        // A bar stands a pixel in from each side of its days.
        return span > 0 && width > 0 ? (width + 2) / span : 28
    }

    /// A date or timestamp's text with its day moved by whole days. A timestamp keeps its time of
    /// day and zone: only the date it starts with changes. Null for text that holds no date.
    shiftedTimelineDay(text, days) {
        const day = calendarDay(String(text).slice(0, 10))
        if (day === null) return null
        return new Date(day + days * DAY_MS).toISOString().slice(0, 10) + String(text).slice(10)
    }

    /**
     * A bar of a timeline pressed: dragged sideways, it moves - its start and its end by the same
     * whole days; by a grip, only that side moves, never past the other, so a bar is at least a
     * day. Let go, the fields are written as one change, each field's `on change` run in it - see
     * `app_api::set_in_entries_at`. An entry with no end stretched at its end gets one, counted
     * from its start.
     *
     * A drag starts only past a few pixels, so a click still presses or unfolds the bar. A finger
     * holds a bar a moment before it drags, as an entry of a list is held, and otherwise scrolls
     * the days; on a grip it drags at once.
     */
    armTimelineDrag(event, list) {
        if (this._timelineDrag || this._entryDrag) return
        if (event.pointerType === 'mouse' && event.button !== 0) return
        if (list.dataset.timelineDrag !== '1') return
        const target = event.target
        if (!(target instanceof Element)) return
        const area = list.querySelector(':scope > .overseer-timeline > .timeline-area')
        if (!area || !area.contains(target)) return
        let bar = target
        while (bar && bar.parentElement !== area) bar = bar.parentElement
        if (!bar || !bar.hasAttribute('data-uid') || bar.dataset.timelineFrom === undefined || !bar.dataset.path) return
        const grip = target.closest('.timeline-grip')
        const side = grip && grip.parentElement === bar ? grip.dataset.side : 'both'
        if (side === 'both' && target.closest('textarea, select, input, button, a[href], [contenteditable="true"]')) return
        const entry = this.nodeDrawnBy(bar)
        const startName = list.dataset.timelineStart
        const endName = list.dataset.timelineEnd || ''
        const from = entry ? this.timelineDayOf(entry, startName) : null
        const first = Number(area.dataset.first)
        if (from === null || !Number.isFinite(first)) return
        const ends = this.timelineDayOf(entry, endName)
        const hasEnd = ends !== null && ends >= from
        const to = hasEnd ? ends : from
        const frame = area.parentElement
        const touch = event.pointerType === 'touch' || event.pointerType === 'pen'
        const drag = {
            list, bar, area, entry, side, from, to, hasEnd, first,
            pointerId: event.pointerId,
            startX: event.clientX, startY: event.clientY,
            startScroll: frame.scrollLeft || 0,
            column: bar.style.gridColumn,
            width: this.timelineDayWidth(area, bar),
            days: 0, started: false, timer: null,
        }
        const days = Math.max(Number(area.dataset.days) || 1, 1)

        // The days moved, kept so the side moved never passes the other.
        const moved = (x) => {
            let d = Math.round((x - drag.startX + (frame.scrollLeft || 0) - drag.startScroll) / drag.width)
            const length = Math.round((to - from) / DAY_MS)
            if (side === 'start') d = Math.min(d, length)
            if (side === 'end') d = Math.max(d, -length)
            return d
        }
        const show = () => {
            const shift = drag.days * DAY_MS
            const a = side === 'end' ? from : from + shift
            const b = side === 'start' ? to : to + shift
            const col = (day) => Math.min(days - 1, Math.max(0, Math.round((day - first) / DAY_MS)))
            bar.style.gridColumn = `${col(a) + 1} / ${col(b) + 2}`
        }
        const begin = () => {
            drag.started = true
            clearTimeout(drag.timer)
            bar.classList.add('timeline-dragged')
            document.body.classList.add('timeline-dragging')
            window.getSelection?.()?.removeAllRanges?.()
        }
        const onMove = (e) => {
            if (e.pointerId !== drag.pointerId) return
            const far = Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY)
            if (!drag.started) {
                if (touch) { if (far > 8) end(false) }
                else if (far > 4) begin()
                if (!drag.started) return
            }
            e.preventDefault()
            // Near an edge of the days shown, they scroll on.
            const r = frame.getBoundingClientRect()
            const step = e.clientX < r.left + 24 ? -16 : e.clientX > r.right - 24 ? 16 : 0
            if (step && r.width > 0 && typeof frame.scrollBy === 'function') frame.scrollBy(step, 0)
            drag.days = moved(e.clientX)
            show()
        }
        const onUp = (e) => { if (e.pointerId === drag.pointerId) end(drag.started) }
        const onCancel = (e) => { if (e.pointerId === drag.pointerId) end(false) }
        const onTouchMove = (e) => { if (drag.started && e.cancelable) e.preventDefault() }
        const onKey = (e) => { if (e.key === 'Escape') end(false) }
        const onMenu = (e) => { if (touch) e.preventDefault() }
        const end = (dropped) => {
            clearTimeout(drag.timer)
            window.removeEventListener('pointermove', onMove)
            window.removeEventListener('pointerup', onUp)
            window.removeEventListener('pointercancel', onCancel)
            window.removeEventListener('touchmove', onTouchMove)
            window.removeEventListener('keydown', onKey)
            window.removeEventListener('contextmenu', onMenu)
            this._timelineDrag = null
            bar.classList.remove('timeline-dragged')
            document.body.classList.remove('timeline-dragging')
            if (!drag.started) return
            // The click the drag ends in is not a press of the bar.
            this._dragJustEnded = true
            setTimeout(() => { this._dragJustEnded = false }, 0)
            const written = dropped && drag.days ? this.timelineWriting(drag) : null
            if (!written) { bar.style.gridColumn = drag.column; return }
            // Shown where it was let go at once; the answer lays it where the file then says.
            this.writeByInstruction(bar, 'set_overseer_entry_fields', written)
                .catch((err) => console.warn('The timeline drag failed:', err))
                .finally(() => this.arrangeTimelines())
        }
        window.addEventListener('pointermove', onMove)
        window.addEventListener('pointerup', onUp)
        window.addEventListener('pointercancel', onCancel)
        window.addEventListener('touchmove', onTouchMove, { passive: false })
        window.addEventListener('keydown', onKey)
        window.addEventListener('contextmenu', onMenu)
        this._timelineDrag = drag
        if (touch && side !== 'both') begin()
        else if (touch) drag.timer = setTimeout(begin, 350)
        if (side !== 'both') event.preventDefault()
    }

    /// What a timeline drag writes: the entry's address, and the fields its days moved in, named
    /// from it. Null when the entry lacks one of them.
    timelineWriting(drag) {
        const { list, bar, entry, side, hasEnd, days } = drag
        const startName = list.dataset.timelineStart
        const endName = list.dataset.timelineEnd || ''
        // The value as it is written, not as the page shows it: a timestamp is shown in the
        // reader's own time, and written back in its own.
        const written = (name) => {
            const field = this.entryField(entry, name)
            return field ? this.editorTextFor(field).trim() : ''
        }
        const startText = written(startName)
        const pairs = []
        if (side !== 'end') pairs.push([startName, this.shiftedTimelineDay(startText, days)])
        if (endName && (side === 'end' || (side === 'both' && hasEnd))) {
            // An end that says nothing, or a day before the start, is counted from the start.
            pairs.push([endName, this.shiftedTimelineDay(hasEnd ? written(endName) : startText, days)])
        }
        const entryPath = JSON.parse(bar.dataset.path)
        const settings = []
        for (const [name, value] of pairs) {
            if (value === null) return null
            const field = this.entryField(entry, name)
            if (!field) return null
            const fieldPath = this.fieldPathIn(entry, entryPath, field)
            const named = fieldPath && fieldPath.slice(0, entryPath.length).every((s, i) => s === entryPath[i])
                ? fieldPath.slice(entryPath.length)
                : [name]
            const type = String(field.node_type || field.type || '').toLowerCase()
            settings.push({ node_path: named, value: type === 'timestamp' ? { Timestamp: value } : { Date: value } })
        }
        return { entry_path: entryPath, settings }
    }

    /** Lay every timeline's bars again across the days their entries now say. */
    arrangeTimelines() {
        const doc = this.app && this.app.currentDocument
        if (!doc) return
        for (const element of this.scopedAll('.overseer-list.view-timeline')) {
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeTimeline(element, node)
        }
    }
}
