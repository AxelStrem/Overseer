import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { setupCalendarDOM } from './helpers/calendar.js'

// A calendar with `events="../Trips"` draws the entries of that list over its days in its week
// and month views: under each week's dates, a piece of every entry crossing that week, cut square
// where it runs on, packed into lanes of that week alone. Each piece is the whole entry, drawn at
// its own address.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const iso = (ms) => new Date(ms).toISOString().slice(0, 10)

const trip = (title, starts, ends = '') => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }),
  base('starts', 'date', { value: { Date: starts }, hidden: { Boolean: true } }),
  base('ends', 'date', { value: { Date: ends }, hidden: { Boolean: true } }),
  base('count', 'button', { label: { String: '+' } }, [base('click', 'on', {}, [])]),
])

// November 2026, Monday first: Oct 26 - Nov 1, Nov 2 - 8, Nov 9 - 15, ... and the 30th alone.
const theDocument = ({ view = 'month', find = '', events = { _events_of: { String: 't/Trips' } } } = {}) => {
  const days = []
  for (let ms = Date.parse('2026-11-01'); ms <= Date.parse('2026-11-30'); ms += 86400000) {
    days.push(base(iso(ms), 'int', { value: { Integer: 0 }, _in_view: { Boolean: true } }))
  }
  return [base('t', 'tab', { mutable: { Boolean: true } }, [
    base('find', 'textbox', { value: { String: find }, narrows: { String: '/t/Trips' }, by: { String: 'title' } }),
    base('Trip', 'div', { hidden: { Boolean: true } }, [
      base('title', 'string', { value: { String: '' } }),
      base('starts', 'date', { value: { Date: '' } }),
      base('ends', 'date', { value: { Date: '' } }),
    ]),
    base('Trips', 'list', {
      entry: { Template: '<Trip>' }, key: { String: 'title' }, start: { String: 'starts' }, end: { String: 'ends' },
    }, [
      trip('coast', '2026-11-06', '2026-11-10'),
      trip('city', '2026-11-07', '2026-11-08'),
      trip('oneday', '2026-11-12'),
      trip('early', '2026-10-20', '2026-11-01'),
      trip('far', '2026-12-10', '2026-12-12'),
    ]),
    base('Days', 'calendar', {
      entry: { String: 'int' }, from: { String: '2026-11-01' }, to: { String: '2026-11-30' },
      view: { String: view }, events: { String: '../Trips' }, ...events,
    }, days),
  ])]
}

let app

const render = (options) => {
  app = new OverseerApp()
  app.currentDocument = theDocument(options)
  app.currentFile = 'd.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}

const calendar = () => document.querySelector('.overseer-calendar')
const bands = () => Array.from(calendar().querySelectorAll(':scope > .calendar-events'))
const pieces = (name) => Array.from(calendar().querySelectorAll('.calendar-events > .calendar-event'))
  .filter((el) => el.dataset.path === JSON.stringify(['t', 'Trips', name]))
const lane = (el) => Number(el.style.gridRow)
// The day the band of a piece stands before: the week it is drawn in.
const weekOf = (el) => {
  const next = el.parentElement.nextElementSibling
  return next.dataset.day ? iso(Number(next.dataset.day)) : JSON.parse(next.dataset.path).slice(-1)[0]
}

describe('A calendar draws a list\'s entries over its days', () => {
  beforeEach(() => { setupCalendarDOM(); invoke.mockClear() })
  afterEach(() => { vi.clearAllMocks(); document.body.innerHTML = '' })

  it('puts a band under each week\'s dates that has an entry, its pieces across the days they span', () => {
    render()
    // Weeks 1, 2 and 3 hold entries; the rest none.
    expect(bands()).toHaveLength(3)
    for (const band of bands()) expect(band.previousElementSibling.classList.contains('date')).toBe(true)
    const [city] = pieces('city')
    expect(city.style.gridColumn).toBe('6 / 8')
    expect(weekOf(city)).toBe('2026-11-02')
  })

  it('breaks an entry crossing a week row into a piece for each, cut square where it runs on', () => {
    render()
    const [first, second] = pieces('coast')
    expect(pieces('coast')).toHaveLength(2)
    expect(first.style.gridColumn).toBe('5 / 8')
    expect(first.classList.contains('calendar-event-cut-end')).toBe(true)
    expect(first.classList.contains('calendar-event-cut-start')).toBe(false)
    expect(second.style.gridColumn).toBe('1 / 3')
    expect(weekOf(second)).toBe('2026-11-09')
    expect(second.classList.contains('calendar-event-cut-start')).toBe(true)
    expect(second.classList.contains('calendar-event-cut-end')).toBe(false)
  })

  it('draws every piece as the whole entry, its fields and buttons in each', () => {
    render()
    for (const piece of pieces('coast')) {
      expect(piece.textContent).toContain('coast')
      expect(piece.querySelector(`[data-path='${JSON.stringify(['t', 'Trips', 'coast', 'count'])}']`)).not.toBeNull()
      expect(piece.hasAttribute('data-uid')).toBe(false)
    }
  })

  it('packs the pieces into lanes of each week alone', () => {
    render()
    const [coastFirst, coastSecond] = pieces('coast')
    expect(lane(coastFirst)).toBe(1)
    expect(lane(pieces('city')[0])).toBe(2)
    expect(lane(coastSecond)).toBe(1)
    // Coast's second piece ends on the Tuesday, so the Thursday's trip takes the same lane.
    expect(lane(pieces('oneday')[0])).toBe(1)
  })

  it('draws an entry with no end as one day', () => {
    render()
    expect(pieces('oneday')[0].style.gridColumn).toBe('4 / 5')
  })

  it('cuts an entry at the days in view, and leaves out one wholly outside them', () => {
    render()
    const [early] = pieces('early')
    expect(pieces('early')).toHaveLength(1)
    expect(early.style.gridColumn).toBe('7 / 8')
    expect(early.classList.contains('calendar-event-cut-start')).toBe(true)
    expect(pieces('far')).toHaveLength(0)
  })

  it('draws the bars in a week view too, and none by agenda', () => {
    render({ view: 'week' })
    expect(bands().length).toBeGreaterThan(0)
    document.body.innerHTML = ''
    setupCalendarDOM()
    render({ view: 'agenda' })
    expect(bands()).toHaveLength(0)
  })

  it('presses the entry itself from a piece', async () => {
    render()
    const button = pieces('coast')[1].querySelector(`[data-path='${JSON.stringify(['t', 'Trips', 'coast', 'count'])}']`)
    button.click()
    await new Promise((resolve) => setTimeout(resolve, 0))
    const pressed = invoke.mock.calls.filter(([cmd]) => cmd === 'run_overseer_event').map(([, args]) => args.node_path)
    expect(pressed).toContainEqual(['t', 'Trips', 'coast', 'count'])
  })

  it('draws the pieces again when an entry changes', () => {
    render()
    const coast = app.currentDocument[0].children[2].children[0]
    coast.children[2].parameters.value = { Date: '2026-11-07' }
    app.renderer.repaintNodes([coast.children[2]], app.currentDocument)
    expect(pieces('coast')).toHaveLength(1)
    expect(pieces('coast')[0].style.gridColumn).toBe('5 / 7')
  })

  it('repacks a week\'s lanes with the pieces a filter lets through', () => {
    render({ find: 'city' })
    app.renderer.applyFilters()
    expect(pieces('coast').every((el) => el.classList.contains('filtered-out'))).toBe(true)
    expect(lane(pieces('city')[0])).toBe(1)
  })

  it('says why it draws no bars when events= names no list', () => {
    render({ events: { _events_problem: { String: "calendar 'Days': events= names no list" } } })
    expect(bands()).toHaveLength(0)
    expect(calendar().querySelector('.inherit-error').textContent).toContain('names no list')
  })
})
