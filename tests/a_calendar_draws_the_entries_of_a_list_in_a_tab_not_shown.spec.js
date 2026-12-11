import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { setupCalendarDOM } from './helpers/calendar.js'

// A calendar's `events=` may name a list in another tab of its document. An open sends the tabs a
// page is not showing as stubs, without what they hold, so the list is not on the page: the
// calendar has the tab read whole, and draws its bars once it is.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: node_type === 'tab' && name === '',
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const iso = (ms) => new Date(ms).toISOString().slice(0, 10)

const trip = (title, starts, ends = '') => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }),
  base('starts', 'date', { value: { Date: starts }, hidden: { Boolean: true } }),
  base('ends', 'date', { value: { Date: ends }, hidden: { Boolean: true } }),
])

const trips = (entries) => base('Trips', 'list', {
  entry: { Template: '<Trip>' }, key: { String: 'title' }, start: { String: 'starts' }, end: { String: 'ends' },
}, entries)

const tripsTab = (stubbed) => base('', 'tab', {
  label: { String: 'Trips' }, ...(stubbed ? { _stub: { Boolean: true } } : {}),
}, stubbed ? [] : [trips([trip('coast', '2026-11-06', '2026-11-10'), trip('oneday', '2026-11-12')])])

const theDocument = () => {
  const days = []
  for (let ms = Date.parse('2026-11-01'); ms <= Date.parse('2026-11-30'); ms += 86400000) {
    days.push(base(iso(ms), 'int', { value: { Integer: 0 }, _in_view: { Boolean: true } }))
  }
  return [base('t', 'tab', { mutable: { Boolean: true } }, [
    base('', 'tab', { label: { String: 'Month' } }, [
      base('Trip', 'div', { hidden: { Boolean: true } }, [
        base('title', 'string', { value: { String: '' } }),
        base('starts', 'date', { value: { Date: '' } }),
        base('ends', 'date', { value: { Date: '' } }),
      ]),
      base('Days', 'calendar', {
        entry: { String: 'int' }, from: { String: '2026-11-01' }, to: { String: '2026-11-30' },
        view: { String: 'month' }, events: { String: '../Trips' }, _events_of: { String: 't/Trips' },
      }, days),
    ]),
    tripsTab(true),
  ])]
}

let app
const settle = () => new Promise((resolve) => setTimeout(resolve, 0))
const pieces = () => Array.from(document.querySelectorAll('.overseer-calendar .calendar-events > .calendar-event'))
const asked = () => invoke.mock.calls.filter(([cmd]) => cmd === 'read_overseer_tab')

describe('a calendar draws the entries of a list in a tab not shown', () => {
  beforeEach(async () => {
    await new Promise((resolve) => setTimeout(resolve, 5))
    setupCalendarDOM()
    try { sessionStorage.clear() } catch (_) { /* nothing kept */ }
    invoke.mockReset()
    invoke.mockImplementation(async (cmd) => cmd === 'read_overseer_tab' ? tripsTab(false) : null)
    app = new OverseerApp()
    app.currentFile = 'd.os'
    app._currentText = 'TEXT'
    app.currentDocument = theDocument()
    app.renderer.renderDocument(app.currentDocument)
  })
  afterEach(() => { vi.clearAllMocks(); document.body.innerHTML = '' })

  it('has the stubbed tab holding its list read whole, once', async () => {
    await settle()
    await settle()
    expect(asked()).toHaveLength(1)
    expect(asked()[0][1].tab).toEqual([0, 1])
  })

  it('draws the list\'s entries over its days once the tab is read', async () => {
    await settle()
    await settle()
    await settle()
    const titles = pieces().map((el) => JSON.parse(el.dataset.path).slice(-1)[0])
    expect(titles).toContain('coast')
    expect(titles).toContain('oneday')
  })

  it('leaves the tab it read hidden and the calendar\'s tab shown', async () => {
    await settle()
    await settle()
    await settle()
    const shown = Array.from(document.querySelectorAll('.tab-button.active')).map((b) => b.textContent)
    expect(shown).toContain('Month')
    expect(shown).not.toContain('Trips')
  })
})
