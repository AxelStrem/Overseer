import { describe, it, expect, beforeEach, vi } from 'vitest'
import { setupCalendarDOM, calendarDocument } from './helpers/calendar.js'

// A view - a calendar with `of=` - draws the days of the calendar it shows, those in its own
// range, at the days' own paths and in its own view. What its own `entry=` gives a day, which
// the server works out at the day as `_view@<view>@<parameter>`, is drawn in that view alone.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'

const view = (name, layout) => ({
  name, node_type: 'calendar', is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
  parameters: {
    of: { String: '../Days' }, view: { String: layout },
    _view_of: { String: 't/Days' }, _view_at: { String: `t/${name}` },
  },
})

// Days from the 2nd to the 6th; the calendar shows the 6th, the agenda the 4th to the 6th, and
// the heatmap all five, red where the value is over 3.
const documentWithViews = () => {
  const doc = calendarDocument({ from: '2026-11-02', to: '2026-11-06', view: 'day', values: { '2026-11-03': 5 } })
  const tab = doc[0]
  for (const day of tab.children[0].children) {
    const p = day.parameters
    p._in_view = { Boolean: day.name === '2026-11-06' }
    p['_in_view@t/Recent'] = { Boolean: day.name >= '2026-11-04' }
    p['_in_view@t/Heat'] = { Boolean: true }
    p['_view@t/Heat@background-color'] = { Formula: 'value > 3 ? "red" : ""' }
    p['_computed__view@t/Heat@background-color'] = { String: p.value.Integer > 3 ? 'red' : '' }
  }
  // A view arrives with no children at all.
  tab.children.push(view('Recent', 'agenda'), view('Heat', 'year'))
  return doc
}

const key = (name, value) => ({ name, node_type: '-', children: [], parameters: { value: { String: value }, _computed_value: { String: value } } })
const block = (name, children, parameters = {}) => ({ name, node_type: '-', children, parameters })
const copy = (name, children, parameters = {}) => ({
  name, node_type: 'context', children, parameters: { _context_copy: { Boolean: true }, ...parameters },
})

// What a view's own `entry=` declares for a day, worked out at it on the server: a theme whose
// backdrop writes `words` on the day, in a copy marked with the view's address.
const viewCopy = (at, words) => copy('_view_context@0', [
  copy('theme', [block('backdrop', [block('mark', [key('kind', 'text'), key('text', words)])])]),
], { _view_context: { String: at } })

const render = (doc) => {
  const app = new OverseerApp()
  app.currentDocument = doc
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const days = (selector) => Array.from(document.querySelector(selector).children)
  .filter(el => el.dataset && el.dataset.path)
  .map(el => JSON.parse(el.dataset.path))

describe('a calendar view', () => {
  beforeEach(() => setupCalendarDOM())

  it('draws the days of the calendar it shows in its own range, at their own paths', () => {
    render(documentWithViews())
    expect(days('[data-calendar-view="t/Recent"]')).toEqual([
      ['t', 'Days', '2026-11-04'], ['t', 'Days', '2026-11-05'], ['t', 'Days', '2026-11-06'],
    ])
    expect(days('[data-calendar-view="t/Heat"]').length).toBe(5)
    expect(days('.overseer-calendar:not([data-calendar-view])')).toEqual([['t', 'Days', '2026-11-06']])
  })

  it('draws in its own view', () => {
    render(documentWithViews())
    expect(document.querySelector('[data-calendar-view="t/Recent"]').classList.contains('calendar-agenda')).toBe(true)
    expect(document.querySelector('[data-calendar-view="t/Heat"]').classList.contains('calendar-year')).toBe(true)
  })

  it('styles the days with its own entry, and only in that view', () => {
    render(documentWithViews())
    const cell = (selector, day) => document.querySelector(`${selector} > [data-path='${JSON.stringify(['t', 'Days', day])}']`)
    expect(cell('[data-calendar-view="t/Heat"]', '2026-11-03').style.backgroundColor).toBe('red')
    expect(cell('[data-calendar-view="t/Heat"]', '2026-11-04').style.backgroundColor).toBe('')
    expect(cell('[data-calendar-view="t/Recent"]', '2026-11-05').style.backgroundColor).not.toBe('red')
  })

  it('shapes the days with a radius of several values from its own entry', () => {
    const doc = documentWithViews()
    for (const day of doc[0].children[0].children) day.parameters['_view@t/Heat@border-radius'] = { String: '0 50%' }
    render(doc)
    const cell = document.querySelector(`[data-calendar-view="t/Heat"] > [data-path='${JSON.stringify(['t', 'Days', '2026-11-03'])}']`)
    expect(cell.style.borderRadius).toBe('0 50%')
  })

  it('lays the contexts its own entry declares over the days it shows, and nowhere else', () => {
    const doc = documentWithViews()
    const days = doc[0].children[0].children
    for (const day of days) day.children = [viewCopy('t/Heat', day.name === '2026-11-03' ? 'leaf' : ''), viewCopy('t/Other', 'star'), ...day.children]
    // Only the heatmap draws it: a square, sent with its copies and nothing else under it.
    const square = days.find(d => d.name === '2026-11-03')
    square.parameters._drawn_by_style = { Boolean: true }
    square.children = square.children.filter(c => c.node_type === 'context')
    const app = render(doc)
    const viewed = app.renderer.dayAsViewed(doc[0].children[2], days.find(d => d.name === '2026-11-03'))
    const contexts = viewed.children.filter(c => c.node_type === 'context')
    expect(contexts.map(c => c.name)).toEqual(['theme'])
    expect(contexts[0].children[0].children[0].children[1].parameters._computed_value).toEqual({ String: 'leaf' })
    const cell = (selector, day) => document.querySelector(`${selector} > [data-path='${JSON.stringify(['t', 'Days', day])}']`)
    expect(cell('[data-calendar-view="t/Heat"]', '2026-11-03').classList.contains('ov-themed-backdrop')).toBe(true)
    expect(cell('[data-calendar-view="t/Heat"]', '2026-11-03').style.getPropertyValue('--ov-backdrop')).toContain('leaf')
    expect(cell('[data-calendar-view="t/Heat"]', '2026-11-04').style.getPropertyValue('--ov-backdrop')).not.toContain('star')
    expect(cell('[data-calendar-view="t/Recent"]', '2026-11-05').classList.contains('ov-themed')).toBe(false)
    expect(cell('.overseer-calendar:not([data-calendar-view])', '2026-11-06').classList.contains('ov-themed')).toBe(false)
  })

  it('draws a context its own entry declares again from the document as it is now', () => {
    const doc = documentWithViews()
    for (const day of doc[0].children[0].children) day.children = [viewCopy('t/Heat', ''), ...day.children]
    const app = render(doc)
    const square = () => document.querySelector(`[data-calendar-view="t/Heat"] > [data-path='${JSON.stringify(['t', 'Days', '2026-11-04'])}']`)
    expect(square().style.getPropertyValue('--ov-backdrop')).not.toContain('leaf')
    const after = documentWithViews()
    for (const day of after[0].children[0].children) day.children = [viewCopy('t/Heat', day.name === '2026-11-04' ? 'leaf' : ''), ...day.children]
    app.currentDocument = after
    // As a change to the words inside the copy reaches the page: restyled, nothing drawn again.
    const drawn = square()
    const words = after[0].children[0].children.find(d => d.name === '2026-11-04').children[0].children[0].children[0].children[0].children[1]
    const chain = app.renderer.ancestorsOf(after, words)
    expect(app.renderer.restyleContext(after, words, chain, new Set())).toBe(true)
    expect(square()).toBe(drawn)
    expect(square().style.getPropertyValue('--ov-backdrop')).toContain('leaf')
    expect(square().style.backgroundColor).toBe('')
  })

  it('takes a colour the document now gives a day, once updated', () => {
    const app = render(documentWithViews())
    const after = documentWithViews()
    const p = after[0].children[0].children.find(d => d.name === '2026-11-04').parameters
    p.value = { Integer: 9 }
    p['_computed__view@t/Heat@background-color'] = { String: 'red' }
    app.currentDocument = after
    app.renderer.restyleCalendarViews(after)
    const square = document.querySelector(`[data-calendar-view="t/Heat"] > [data-path='${JSON.stringify(['t', 'Days', '2026-11-04'])}']`)
    expect(square.style.backgroundColor).toBe('red')
  })
})
