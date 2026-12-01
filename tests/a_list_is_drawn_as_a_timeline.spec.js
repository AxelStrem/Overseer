import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A list that says `view="timeline", start="starts", end="ends"` draws each entry as a bar across
// the days from its start to its end, a column a day, packed into lanes so that none overlap.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <div id="toolbar"><button id="open-file-btn"></button><button id="new-file-btn"></button>
        </div>
      <button id="welcome-open-btn"></button><button id="welcome-new-btn"></button>
      <button id="error-back-btn"></button>
      <div id="tab-container"></div><div id="content-display"></div>
      <div id="status-bar"><span id="status-message"></span><span id="status-info"></span>
        <span id="file-path"></span></div>
      <div id="welcome-screen" class="screen"></div><div id="editor-screen" class="screen"></div>
      <div id="error-screen" class="screen"></div><div id="error-message"></div>
    </div>`
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const dateField = (name, value, type = 'date') =>
  base(name, type, { value: type === 'date' ? { Date: value } : { Timestamp: value }, hidden: { Boolean: true } })

const jam = (title, starts, ends = '', type = 'date') => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }),
  dateField('starts', starts, type),
  dateField('ends', ends, type),
])

const theDocument = ({ range = { from: '2026-12-01', to: '2026-12-31' }, jams, type = 'date', start = 'starts', find = '', extra = {} } = {}) => {
  const parameters = {
    entry: { Template: '<Jam>' }, key: { String: 'title' },
    view: { String: 'timeline' }, start: { String: start }, end: { String: 'ends' }, ...extra,
  }
  if (range.from) parameters.from = { Date: range.from }
  if (range.to) parameters.to = { Date: range.to }
  return [base('t', 'tab', { mutable: { Boolean: true } }, [
    base('find', 'textbox', { value: { String: find }, narrows: { String: '/t/Jams' }, by: { String: 'title' } }),
    base('Jam', 'div', { hidden: { Boolean: true } }, [
      base('title', 'string', { value: { String: '' } }),
      dateField('starts', '', type),
      dateField('ends', '', type),
    ]),
    base('Jams', 'list', parameters, jams || [
      jam('winter', '2026-11-27', '2026-12-07'),
      jam('pixel', '2026-12-03', '2026-12-10'),
      jam('oneday', '2026-12-05'),
      jam('solstice', '2026-12-12', '2026-12-21'),
      jam('sketches', '2026-12-28', '2027-01-20'),
      jam('later', '2027-02-01', '2027-02-03'),
    ]),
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

const list = () => document.querySelector(`.overseer-list[data-path='${JSON.stringify(['t', 'Jams'])}']`)
const area = () => list().querySelector('.overseer-timeline > .timeline-area')
const bar = (name) => document.querySelector(`[data-path='${JSON.stringify(['t', 'Jams', name])}']`)
const lane = (name) => Number(bar(name).style.gridRow) - 2

describe('A list drawn as a timeline', () => {
  beforeEach(() => { setupDOM() })
  afterEach(() => { vi.clearAllMocks(); document.body.innerHTML = '' })

  it('lays each entry across the columns of the days it spans', () => {
    render()
    expect(list().classList.contains('view-timeline')).toBe(true)
    expect(area().style.gridTemplateColumns).toBe('repeat(31, var(--ov-timeline-day))')
    expect(bar('pixel').parentElement).toBe(area())
    expect(bar('pixel').style.gridColumn).toBe('3 / 11')
    expect(bar('solstice').style.gridColumn).toBe('12 / 22')
  })

  it('draws an entry with no end as one day', () => {
    render()
    expect(bar('oneday').style.gridColumn).toBe('5 / 6')
  })

  it('cuts a bar square where it runs past the days in view, and leaves out one wholly outside them', () => {
    render()
    expect(bar('winter').style.gridColumn).toBe('1 / 8')
    expect(bar('winter').classList.contains('timeline-cut-start')).toBe(true)
    expect(bar('sketches').style.gridColumn).toBe('28 / 32')
    expect(bar('sketches').classList.contains('timeline-cut-end')).toBe(true)
    expect(bar('later').classList.contains('timeline-out')).toBe(true)
    expect(bar('pixel').classList.contains('timeline-cut-start')).toBe(false)
  })

  it('puts bars that overlap in separate lanes and lets the others share one', () => {
    render()
    expect(lane('winter')).toBe(1)
    expect(lane('pixel')).toBe(2)
    expect(lane('oneday')).toBe(3)
    expect(lane('solstice')).toBe(1)
    expect(lane('sketches')).toBe(1)
    expect(area().style.gridTemplateRows).toBe('auto auto repeat(3, auto)')
  })

  it('names the months and the dates above the days, and marks the weekends', () => {
    render()
    expect(area().querySelector('.timeline-month').textContent).toBe('December 2026')
    const dates = Array.from(area().querySelectorAll('.timeline-date')).map((el) => el.textContent)
    expect(dates.slice(0, 3)).toEqual(['1', '2', '3'])
    // 5 and 6 December 2026 are a Saturday and a Sunday.
    expect(area().querySelectorAll('.timeline-date.timeline-weekend')[0].textContent).toBe('5')
  })

  it('leaves the header out when it says header=false', () => {
    render({ extra: { header: { Boolean: false } } })
    expect(area().querySelector('.timeline-month')).toBeNull()
    expect(lane('winter')).toBe(-1)
    expect(bar('winter').style.gridRow).toBe('1')
  })

  it('shows the month a period names', () => {
    render({ range: {}, extra: { period: { String: 'month' }, at: { Date: '2027-01-15' } } })
    expect(area().style.gridTemplateColumns).toBe('repeat(31, var(--ov-timeline-day))')
    expect(bar('sketches').style.gridColumn).toBe('1 / 21')
    expect(bar('pixel').classList.contains('timeline-out')).toBe(true)
  })

  it('runs from the first start to the last end when nothing names its days', () => {
    render({ range: {}, jams: [jam('a', '2026-12-03', '2026-12-04'), jam('b', '2026-12-06', '2026-12-09')] })
    expect(area().style.gridTemplateColumns).toBe('repeat(7, var(--ov-timeline-day))')
    expect(bar('b').style.gridColumn).toBe('4 / 8')
  })

  it('counts a timestamp as the day it falls on', () => {
    render({ type: 'timestamp', jams: [jam('meet', '2026-12-04T09:30:00', '2026-12-05T17:00:00', 'timestamp')] })
    expect(bar('meet').style.gridColumn).toBe('4 / 6')
  })

  it('packs the lanes with only the bars a filter lets through', () => {
    render({ find: 'sol' })
    expect(bar('pixel').classList.contains('filtered-out')).toBe(true)
    expect(lane('solstice')).toBe(1)
    expect(area().style.gridTemplateRows).toBe('auto auto repeat(1, auto)')
  })

  it('is drawn as an ordinary list when start names no date field', () => {
    render({ start: 'title' })
    expect(list().classList.contains('view-timeline')).toBe(false)
    expect(list().querySelector('.overseer-timeline')).toBeNull()
  })
})
