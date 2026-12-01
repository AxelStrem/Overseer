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
        this.arrangeTimeline(element, node)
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
