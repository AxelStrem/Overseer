import {
    gridColumnLetters, gridCellPlace, DAY_MS, calendarDay, calendarWeekday, WEEKDAY_NAMES, WEEK_DAYS,
    MONTH_NAMES, CALENDAR_LAYOUTS, textWithoutIcons
} from './shared.js'

// Divs, grids, arrays and calendars.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ContainerMethods {
    /// How narrow a column may get before the row holds one fewer.
    ///
    /// `flow` fits as many equal columns as it can, and what "as many as it can" means depends
    /// entirely on how much room a card needs to stay readable - which the document knows and
    /// the stylesheet cannot. Given none, the sheet's own minimum applies.
    applyFlowColumns(element, node, layout) {
        if (layout !== 'flow') return
        const raw = this.getParameterValue(node, 'min-width')
        if (raw === null || raw === undefined) return
        const min = this.convertCssSizeValue(raw)
        if (!min) return
        element.style.gridTemplateColumns = `repeat(auto-fit, minmax(${min}, 1fr))`
    }

    createDivElement(node) {
        const div = document.createElement('div')
        div.className = 'overseer-div'

        // A div written without a name groups its children for layout and stands for nothing
        // itself - the same rule the addresses, the formulas and the actions follow. Drawing it
        // a box of its own is the visual version of giving it an address: every group added for
        // arrangement becomes another frame, and the borders stop meaning anything.
        const isWrapper = node.is_hierarchy_transparent &&
            (!node.name || node.name === node.node_type)
        if (isWrapper) {
            div.classList.add('layout-wrapper')
        }

        if (node.name) {
            div.setAttribute('data-name', node.name)
        }
    // legacy div hidden handling removed in favor of global hidden check
        
        // Apply layout (use effective layout calculated by resolver, or fall back to explicit parameter)
        const layout = this.getEffectiveLayout(node)
        div.classList.add(`layout-${layout}`)
        this.applyFlowColumns(div, node, layout)
        
        this.sayOnHover(div, node, textWithoutIcons(this.getParameterValue(node, 'label') || ''),
            { fromContext: false })

        // Apply spacing and margins
        this.applyLayoutStyles(div, node)
        this.applyNodeStyles(div, node)
        return div
    }

    /// A grid: its cells in rows and columns, each drawn as its template is. The resolver gives
    /// them in order, row by row, so the cells are placed by the order they are drawn in rather
    /// than each by a place of its own, which a cell drawn again after an edit would lose.
    createGridElement(node) {
        const grid = document.createElement('div')
        grid.className = 'overseer-grid'
        if (node.name) grid.setAttribute('data-name', node.name)
        this.applyLayoutStyles(grid, node)
        this.applyNodeStyles(grid, node)
        return grid
    }

    /// The grid's size, and its headings - column letters above, row numbers to the left -
    /// unless it says `header=false`. A grid with fewer cells than columns is one the server
    /// refused to make, for having too many: its size is as it was written, and headings for
    /// all of it would hang the page.
    setUpGrid(element, node) {
        const columns = Number(this.getParameterValue(node, 'columns')) || 0
        if (columns <= 0 || (node.children || []).length < columns) return
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        element.style.gridTemplateColumns = (headed ? 'auto ' : '') + `repeat(${columns}, minmax(0, 1fr))`
        if (!headed) return
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const cells = Array.from(element.children).filter(el => el.dataset && el.dataset.path)
        const first = cells[0] || null
        element.insertBefore(heading('', 'corner'), first)
        for (let c = 0; c < columns; c++) element.insertBefore(heading(gridColumnLetters(c), 'column'), first)
        let row = null
        for (const cell of cells) {
            let name = ''
            try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no place */ }
            const place = gridCellPlace(name)
            if (!place || place.row === row) continue
            row = place.row
            element.insertBefore(heading(String(row + 1), 'row'), cell)
        }
    }

    /// An array: one row of a grid, headed by its letters, or with `layout="vertical"` one
    /// column with the letters to the left. `header=false` leaves them out. One the server
    /// refused to make is left alone, as a grid is.
    setUpArray(element, node) {
        const length = Number(this.getParameterValue(node, 'length')) || 0
        if (length <= 0 || (node.children || []).length < length) return
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        const vertical = String(this.getParameterValue(node, 'layout') || '').toLowerCase() === 'vertical'
        element.style.gridTemplateColumns = vertical
            ? (headed ? 'auto ' : '') + 'minmax(0, 1fr)'
            : `repeat(${length}, minmax(0, 1fr))`
        if (!headed) return
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const cells = Array.from(element.children).filter(el => el.dataset && el.dataset.path)
        if (vertical) {
            for (const cell of cells) {
                let name = ''
                try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no place */ }
                element.insertBefore(heading(name, 'row'), cell)
            }
        } else {
            const first = cells[0] || null
            for (let c = 0; c < length; c++) element.insertBefore(heading(gridColumnLetters(c), 'column'), first)
        }
    }

    /// A calendar: its days in view, drawn as `view=` says - `agenda` (one to a row, the date to
    /// the left; the default), `day`, `week`, `month` or `year` (the heatmap). `header=false`
    /// leaves the headings out.
    ///
    /// As in a grid, every day is placed by the order it is drawn in, never by a place of its
    /// own: a day drawn again after an edit replaces its element, and would lose one. So the
    /// days are put in order here, with blanks for the days of a week that are not in view.
    /// A calendar with `of=` is a view of another: the server marks it with that calendar's
    /// address and its own, and each day of that calendar with whether it is in the view's range.
    /// The view draws those days where they are, `Days/2026-11-04`, so an edit or a press in one
    /// writes the day itself. Null for any other calendar, and for a view of nothing.
    calendarViewOf(node) {
        const of = this.getParameterValue(node, '_view_of')
        const at = this.getParameterValue(node, '_view_at')
        if (typeof of !== 'string' || !of || typeof at !== 'string') return null
        const path = of.split('/')
        const target = this.findNodeByPath(this.app.currentDocument, path)
        return { at, path, days: Array.isArray(target?.children) ? target.children : [] }
    }

    /// A day as a view draws it: with what the view's own `entry=` gives it over its own
    /// parameters - `_view@<view>@background-color`, worked out at the day on the server - and the
    /// contexts it declares, which the server works out at the day too and holds in a copy marked
    /// with the view's address (`_view_context`): their copies go after the day's own, and are
    /// laid over them. The day itself when the view gives nothing.
    dayAsViewed(view, day) {
        const at = this.getParameterValue(view, '_view_at')
        const prefix = `_view@${at}@`
        const own = day?.parameters || {}
        const given = Object.keys(own).filter(key => key.startsWith(prefix))
        const children = Array.isArray(day?.children) ? day.children : []
        const held = at ? children.find(c => this.viewCopyFor(c) === at) : null
        if (!at || (!given.length && !held)) return day
        const parameters = { ...own }
        for (const key of given) {
            const name = key.slice(prefix.length)
            parameters[name] = own[key]
            if (own[`_computed_${key}`] !== undefined) parameters[`_computed_${name}`] = own[`_computed_${key}`]
            else delete parameters[`_computed_${name}`]
        }
        if (!held) return { ...day, parameters }
        const others = children.filter(c => this.viewCopyFor(c) === null)
        const copies = others.filter(c => (c?.node_type || c?.type) === 'context' && this.isContextCopy(c))
        const rest = others.filter(c => !copies.includes(c))
        return { ...day, parameters, children: [...copies, ...(held.children || []), ...rest] }
    }

    /// The address of the view whose contexts a copy among a day's children holds, or null for
    /// any other child - see `dayAsViewed`. The calendar draws its own days without them: the
    /// copy holding them is named for no context the page reads.
    viewCopyFor(child) {
        if ((child?.node_type || child?.type) !== 'context' || !this.isContextCopy(child)) return null
        const at = this.getParameterValue(child, '_view_context')
        return typeof at === 'string' && at ? at : null
    }

    /// Draws again the days a view shows of what was just drawn at `pathArray` elsewhere: every
    /// view of the calendar there, or the same day in every view showing it. A day is in the page
    /// once for each calendar showing it, and a repaint finds only one of them by its path.
    repaintCalendarViews(documentArray, pathArray, except) {
        const key = pathArray.join('/')
        const wanted = JSON.stringify(pathArray)
        for (const viewEl of Array.from(this.scopedAll('[data-calendar-view]'))) {
            if (except && (viewEl === except || except.contains(viewEl))) continue
            let viewPath = null
            try { viewPath = JSON.parse(viewEl.dataset.path || 'null') } catch (_) { viewPath = null }
            if (!Array.isArray(viewPath)) continue
            if (viewEl.dataset.calendarViewOf === key) {
                this._rerenderSubtree(documentArray, viewPath)
                continue
            }
            const view = this.findNodeByPath(documentArray, viewPath)
            const day = view && this.findNodeByPath(documentArray, pathArray)
            if (!day) continue
            for (const cell of Array.from(viewEl.children)) {
                if (cell.getAttribute('data-path') !== wanted) continue
                const wrapper = document.createElement('div')
                this.renderNode(this.dayAsViewed(view, day), wrapper, { backgroundColor: this.colourHandedAt(viewEl) }, pathArray)
                if (wrapper.firstElementChild) this.letGoOfDrawn(viewEl.replaceChild(wrapper.firstElementChild, cell))
            }
        }
    }

    /// Lays each view's own styles over the days it shows again, from the document as it is now:
    /// a value edited elsewhere moves a heatmap's colour without the day being drawn again.
    restyleCalendarViews(documentArray) {
        for (const viewEl of Array.from(this.scopedAll('[data-calendar-view]'))) {
            let view = null
            try { view = this.findNodeByPath(documentArray, JSON.parse(viewEl.dataset.path || '[]')) } catch (_) { view = null }
            if (!view) continue
            for (const cell of Array.from(viewEl.children)) {
                if (!cell.dataset || !cell.dataset.path) continue
                let day = null
                try { day = this.findNodeByPath(documentArray, JSON.parse(cell.dataset.path)) } catch (_) { day = null }
                const viewed = day && this.dayAsViewed(view, day)
                if (!viewed || viewed === day) continue
                const themed = viewed.children !== day.children
                if (themed) this.forgetContexts(cell)
                cell.style.backgroundColor = ''
                this.applyNodeStyles(cell, viewed)
                if (themed) this.applyContexts(cell, viewed.children)
            }
        }
    }

    setUpCalendar(element, node) {
        const header = this.getParameterValue(node, 'header')
        const headed = !(header === false || String(header).toLowerCase() === 'false')
        const asked = String(this.getParameterValue(node, 'view') || this.getParameterValue(node, 'layout') || '').toLowerCase()
        const layout = CALENDAR_LAYOUTS.includes(asked) ? asked : 'agenda'
        element.classList.add('overseer-calendar', `calendar-${layout}`)

        // The day its weeks start on, Monday 0: the nearest `week_start`, which the server settled
        // from the locale where the settings say "system", and Monday where nothing says one, as
        // the server counts a week's span.
        const said = WEEK_DAYS.indexOf(String(this.contextAt(node, 'week_start') ?? '').trim().toLowerCase())
        const start = said >= 0 ? said : 0
        const weekday = (ms) => WEEKDAY_NAMES[calendarWeekday(ms)]

        const days = []
        for (const cell of Array.from(element.children).filter(el => el.dataset && el.dataset.path)) {
            let name = ''
            try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no day */ }
            const ms = calendarDay(name)
            if (ms !== null) days.push({ cell, name, ms })
        }
        const heading = (text, kind) => {
            const h = document.createElement('div')
            h.className = `overseer-grid-heading ${kind}`
            h.textContent = text
            return h
        }
        const blank = () => {
            const b = document.createElement('div')
            b.className = 'overseer-calendar-blank'
            return b
        }
        // The days by their weeks, each from its first day, each a day in view or null.
        const weeks = () => {
            const byDay = new Map(days.map(d => [d.ms, d]))
            const out = []
            if (!days.length) return out
            const first = days[0].ms - ((calendarWeekday(days[0].ms) - start + 7) % 7) * DAY_MS
            const last = days[days.length - 1].ms
            for (let begins = first; begins <= last; begins += 7 * DAY_MS) {
                out.push(Array.from({ length: 7 }, (_, i) => ({ ms: begins + i * DAY_MS, day: byDay.get(begins + i * DAY_MS) || null })))
            }
            return out
        }
        const put = (items) => { for (const item of items) element.appendChild(item) }
        // Nothing is drawn after the last day: blanks there would only make the grid longer.
        const lastDay = days.length ? days[days.length - 1].ms : 0

        if (layout === 'agenda') {
            element.style.gridTemplateColumns = (headed ? 'auto ' : '') + 'minmax(0, 1fr)'
            if (headed) for (const d of days) element.insertBefore(heading(d.name, 'row'), d.cell)
            return
        }

        if (layout === 'day') {
            // The first day in view; the others stay in the page, hidden by the stylesheet, so
            // that one drawn again after an edit is hidden too.
            element.style.gridTemplateColumns = 'minmax(0, 1fr)'
            if (headed && days.length) {
                const d = new Date(days[0].ms)
                element.insertBefore(heading(`${weekday(days[0].ms)}, ${d.getUTCDate()} ${MONTH_NAMES[d.getUTCMonth()]} ${d.getUTCFullYear()}`, 'column day'), days[0].cell)
            }
            return
        }

        if (layout === 'week' || layout === 'month') {
            element.style.gridTemplateColumns = 'repeat(7, minmax(0, 1fr))'
            const items = []
            if (headed && layout === 'month') {
                for (let i = 0; i < 7; i++) items.push(heading(WEEKDAY_NAMES[(start + i) % 7].slice(0, 3), 'column'))
            }
            for (const week of weeks()) {
                if (headed) {
                    // A week names its days by weekday and date, a month by the date alone, its
                    // weekdays being named once above.
                    for (const { ms, day } of week) {
                        const date = new Date(ms).getUTCDate()
                        const h = heading(layout === 'week' ? `${weekday(ms).slice(0, 3)} ${date}` : String(date), 'column date')
                        if (!day) h.classList.add('outside')
                        h.dataset.day = String(ms)
                        items.push(h)
                    }
                }
                for (const { ms, day } of week) {
                    if (ms > lastDay) continue
                    if (day) { items.push(day.cell); continue }
                    // A blank knows its day, so that the week it stands in can be told - see
                    // `arrangeCalendarEvents`.
                    const b = blank()
                    b.dataset.day = String(ms)
                    items.push(b)
                }
            }
            put(items)
            this.arrangeCalendarEvents(element, node)
            return
        }

        // The year: weeks as columns, weekdays as rows, each day a small square coloured by its
        // own style; the month names above the week each begins in, the weekdays to the left.
        element.style.gridTemplateRows = (headed ? 'auto ' : '') + 'repeat(7, var(--ov-calendar-square))'
        element.style.gridTemplateColumns = headed ? 'max-content' : ''
        const items = []
        if (headed) {
            items.push(heading('', 'corner'))
            for (let i = 0; i < 7; i++) items.push(heading([0, 2, 4].includes(i) ? WEEKDAY_NAMES[(start + i) % 7].slice(0, 3) : '', 'row'))
        }
        const all = weeks()
        // A month that begins in a week names it; the first week names its own month only when the
        // next month's name is not about to start over it.
        const begins = all.map(week => {
            const first = week.find(({ ms, day }) => day && new Date(ms).getUTCDate() === 1)
            return first ? new Date(first.ms).getUTCMonth() : null
        })
        if (all.length && begins[0] === null && !begins.slice(1, 3).some(m => m !== null)) {
            begins[0] = new Date(days[0].ms).getUTCMonth()
        }
        all.forEach((week, w) => {
            if (headed) items.push(heading(begins[w] === null ? '' : MONTH_NAMES[begins[w]].slice(0, 3), 'column month'))
            for (const { ms, day } of week) if (ms <= lastDay) items.push(day ? day.cell : blank())
        })
        put(items)
        this.keepYearAtItsEnd(element)
        // A square shows its day's value on hover. Set when the pointer comes, rather than once
        // here, so that a day drawn again after an edit shows its new value.
        if (!element._calendarHover) {
            element._calendarHover = true
            element.addEventListener('mouseover', (event) => {
                let cell = event.target
                while (cell && cell.parentElement !== element) cell = cell.parentElement
                if (!cell || !cell.dataset || !cell.dataset.path) return
                let name = ''
                try { name = String(JSON.parse(cell.dataset.path).slice(-1)[0] || '') } catch (_) { /* no day */ }
                const values = Array.from(cell.querySelectorAll('.field-value')).map(v => v.textContent.trim()).filter(Boolean)
                const shown = values.length ? values.join(', ') : cell.textContent.trim()
                cell.title = shown ? `${name}: ${shown}` : name
            })
        }
    }

    /// Wider than a phone, a year scrolls sideways, and is shown at its end, the latest days, the
    /// way a contribution graph is. It is placed when it first has a size rather than when drawn:
    /// on a tab or in a fold not yet open it has none, and a scroll then sets nothing. Where the
    /// reader scrolled it, it keeps their place, through redraws too, which draw a new element;
    /// scrolled back to the end, it follows the end again.
    keepYearAtItsEnd(element) {
        if (!this._yearScrolledTo) this._yearScrolledTo = new Map()
        const kept = this._yearScrolledTo
        const key = element.dataset.path || ''
        const place = () => {
            if (!element.clientWidth) return
            element.scrollLeft = kept.has(key) ? kept.get(key) : element.scrollWidth
            // A scroll event follows a scroll set here as well as the reader's; this tells them apart.
            element._yearPlacedAt = element.scrollLeft
        }
        element.addEventListener('scroll', () => {
            if (element.scrollLeft === element._yearPlacedAt) return
            element._yearPlacedAt = null
            if (element.scrollLeft + element.clientWidth >= element.scrollWidth - 1) kept.delete(key)
            else kept.set(key, element.scrollLeft)
        })
        if (typeof ResizeObserver === 'undefined') {
            requestAnimationFrame(place)
            return
        }
        const observer = new ResizeObserver(() => {
            if (!element.isConnected) { observer.disconnect(); return }
            place()
        })
        observer.observe(element)
        element._resizeObserver = observer
    }
}
