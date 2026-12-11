import { DAY_MS, calendarDay, calendarWeekday, WEEK_DAYS, packLanes } from './shared.js'

// The entries of a list drawn over a calendar's days: `events="../Trips"` on a calendar shown by
// week or by month. Each entry is a bar from the day its `start=` field holds to the day its
// `end=` field holds, broken into a piece for each week row it crosses.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class CalendarEventsMethods {
    /// The list a calendar draws over its days, `{ list, path, start, end }` - the address the
    /// server settled from its `events=`, and the fields its entries' days are read from, said on
    /// the calendar or else on the list - or null when there is none to draw.
    calendarEventsOf(node) {
        const of = this.getParameterValue(node, '_events_of')
        if (typeof of !== 'string' || !of) return null
        const path = of.split('/')
        const list = this.findNodeByPath(this.app.currentDocument, path)
        if (!list || String(list.node_type || list.type || '').toLowerCase() !== 'list') return null
        const start = this.pickedField(node, 'start') || this.pickedField(list, 'start')
        if (!start || !this.timelineFieldOf(list, start)) return null
        const end = this.pickedField(node, 'end') || this.pickedField(list, 'end')
        return { list, path, start, end: end && this.timelineFieldOf(list, end) ? end : '' }
    }

    /**
     * Draws the bars of a calendar's `events=` afresh: a band under each week row's dates holding
     * a piece of every entry whose days cross that week. Each piece is the whole entry, drawn
     * from its template at its own address, so it is styled, pressed and unfolded as the entry
     * is anywhere; a side that runs on into another week, or past the days in view, is cut
     * square. Each week packs its pieces into lanes of its own.
     *
     * Only for a calendar shown by `week` or `month`. Written to be run again at any time - after
     * the calendar is drawn, and whenever what it draws from changes (see
     * `arrangeCalendarEventsTouching`).
     */
    arrangeCalendarEvents(element, node) {
        if (!element || !node) return
        for (const band of element.querySelectorAll(':scope > .calendar-events')) band.remove()
        if (!element.classList.contains('calendar-week') && !element.classList.contains('calendar-month')) return
        if (this.readEventsWhole(element, node)) return
        const events = this.calendarEventsOf(node)
        if (!events) {
            delete element.dataset.calendarEvents
            return
        }
        element.dataset.calendarEvents = events.path.join('/')

        const said = WEEK_DAYS.indexOf(String(this.contextAt(node, 'week_start') ?? '').trim().toLowerCase())
        const weekStart = said >= 0 ? said : 0
        const weekOf = (ms) => ms - ((calendarWeekday(ms) - weekStart + 7) % 7) * DAY_MS

        // Each week row as it stands: where its band goes - before its first day, after its
        // dates - and the days in view, which are the days drawn.
        const weeks = new Map()
        let first = null
        let last = null
        for (const child of Array.from(element.children)) {
            let ms = null
            const isDay = !!child.dataset.path
            if (isDay) {
                try { ms = calendarDay(String(JSON.parse(child.dataset.path).slice(-1)[0] || '')) } catch (_) { ms = null }
            } else if (child.dataset.day) {
                ms = Number(child.dataset.day)
            }
            if (ms === null || Number.isNaN(ms)) continue
            const begins = weekOf(ms)
            if (!weeks.has(begins)) weeks.set(begins, { begins, before: null, after: null })
            const week = weeks.get(begins)
            if (child.classList.contains('overseer-grid-heading')) week.after = child
            else if (!week.before) week.before = child
            if (isDay) {
                if (first === null || ms < first) first = ms
                if (last === null || ms > last) last = ms
            }
        }
        if (first === null) return

        // Each entry, with its days: one day when it has no end, or an end before its start.
        const spans = []
        for (const entry of this.inDisplayOrder(events.list)) {
            if (!entry || !this.shouldRenderChild(events.list, entry)) continue
            const from = this.timelineDayOf(entry, events.start)
            if (from === null) continue
            let to = this.timelineDayOf(entry, events.end)
            if (to === null || to < from) to = from
            if (to < first || from > last) continue
            spans.push({ entry, from, to })
        }

        const inherited = { backgroundColor: this.colourHandedAt(element) }
        for (const week of weeks.values()) {
            const weekFirst = Math.max(week.begins, first)
            const weekLast = Math.min(week.begins + 6 * DAY_MS, last)
            const band = document.createElement('div')
            band.className = 'calendar-events'
            for (const { entry, from, to } of spans) {
                const a = Math.max(from, weekFirst)
                const b = Math.min(to, weekLast)
                if (a > b) continue
                const wrapper = document.createElement('div')
                this.renderNode(entry, wrapper, inherited, this.childPathFor(events.list, entry, events.path))
                const piece = wrapper.firstElementChild
                if (!piece) continue
                // A piece is another drawing of the entry, at the entry's own address: whatever
                // looks an entry up by its identity finds the list's own drawing, never this one.
                piece.removeAttribute('data-uid')
                for (const inner of piece.querySelectorAll('[data-uid]')) inner.removeAttribute('data-uid')
                piece.classList.add('calendar-event')
                piece.dataset.calendarEventFrom = String(Math.round((a - week.begins) / DAY_MS))
                piece.dataset.calendarEventTo = String(Math.round((b - week.begins) / DAY_MS))
                piece.style.gridColumn = `${Number(piece.dataset.calendarEventFrom) + 1} / ${Number(piece.dataset.calendarEventTo) + 2}`
                piece.classList.toggle('calendar-event-cut-start', from < a)
                piece.classList.toggle('calendar-event-cut-end', to > b)
                band.appendChild(piece)
            }
            if (!band.children.length) continue
            if (week.before) element.insertBefore(band, week.before)
            else if (week.after) element.insertBefore(band, week.after.nextSibling)
            else element.appendChild(band)
        }
        this.packCalendarEvents(element)
    }

    /// When the list a calendar draws is in a tab or a fold the page was sent as a stub - another
    /// tab of the document, not shown - has it read whole, and the bars of every calendar drawing
    /// from that list drawn once it is. The read tab stays hidden as it was. True while it is
    /// being read, so that nothing is drawn from the stub meanwhile.
    readEventsWhole(element, node) {
        const of = this.getParameterValue(node, '_events_of')
        const doc = this.app && this.app.currentDocument
        if (typeof of !== 'string' || !of || !doc || typeof this.app.readTab !== 'function') return false
        const path = of.split('/')
        const stubs = this.stubsOnPath(doc, path)
        if (!stubs.length) return false
        element.dataset.calendarEvents = path.join('/')
        for (const stub of stubs) {
            Promise.resolve(this.app.readTab(stub))
                .then((drawn) => { if (drawn) this.arrangeCalendarEventsTouching([path]) })
                .catch(() => { /* the calendar stays without its bars */ })
        }
        return true
    }

    /// Puts the pieces of each week row of a calendar into lanes of that row; a piece a filter
    /// hides keeps no lane.
    packCalendarEvents(element) {
        for (const band of element.querySelectorAll(':scope > .calendar-events')) {
            const shown = Array.from(band.children)
                .filter((el) => !el.hidden && !el.classList.contains('filtered-out'))
                .map((el) => ({ el, a: Number(el.dataset.calendarEventFrom), b: Number(el.dataset.calendarEventTo) }))
            const packed = packLanes(shown)
            shown.forEach((piece, i) => { piece.el.style.gridRow = String(packed.lanes[i] + 1) })
            band.classList.toggle('calendar-events-empty', packed.count === 0)
        }
    }

    /// Draws again the bars of every calendar on the page whose list is at or under one of these
    /// paths, or holds one of them: an entry edited, added or taken away, or the list drawn anew.
    /// A piece shares its entry's address, and what is repainted by address is the list's own
    /// drawing - see `drawnElementAt`.
    arrangeCalendarEventsTouching(paths) {
        const keys = (paths || []).filter(Array.isArray).map((p) => p.join('/'))
        if (!keys.length) return
        const doc = this.app && this.app.currentDocument
        for (const element of Array.from(this.scopedAll('.overseer-calendar[data-calendar-events]'))) {
            const of = element.dataset.calendarEvents
            const touched = keys.some((key) => key === of || key.startsWith(of + '/') || of.startsWith(key + '/') || key === '')
            if (!touched) continue
            let node = null
            try { node = this.findNodeByPath(doc, JSON.parse(element.dataset.path || '[]')) } catch (_) { node = null }
            if (node) this.arrangeCalendarEvents(element, node)
        }
    }
}
