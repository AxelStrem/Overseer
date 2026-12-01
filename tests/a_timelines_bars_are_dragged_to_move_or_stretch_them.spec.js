import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A bar of a timeline dragged sideways moves its entry's start and end by the same days; dragged
// by a grip at either side, it moves that side alone. Each drag is written as one change.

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
import { invoke } from '@tauri-apps/api/core'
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

const theDocument = ({ jams, type = 'date', mutable = true, movable = false } = {}) => {
  const parameters = {
    entry: { Template: '<Jam>' }, key: { String: 'title' },
    view: { String: 'timeline' }, start: { String: 'starts' }, end: { String: 'ends' },
    from: { Date: '2026-12-01' }, to: { Date: '2026-12-31' },
  }
  if (movable) parameters.movable = { Boolean: true }
  return [base('t', 'tab', { mutable: { Boolean: mutable } }, [
    base('Jam', 'div', { hidden: { Boolean: true } }, [
      base('title', 'string', { value: { String: '' } }),
      dateField('starts', '', type),
      dateField('ends', '', type),
    ]),
    base('Jams', 'list', parameters, jams || [
      jam('pixel', '2026-12-03', '2026-12-10'),
      jam('oneday', '2026-12-05'),
      jam('winter', '2026-11-27', '2026-12-07'),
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
const bar = (name) => document.querySelector(`[data-path='${JSON.stringify(['t', 'Jams', name])}']`)
const grip = (name, side) => bar(name).querySelector(`:scope > .timeline-grip[data-side="${side}"]`)
const writes = () => invoke.mock.calls.filter(([cmd]) => cmd === 'set_overseer_entry_fields').map(([, args]) => args)

/// Every day 20 pixels wide: a bar is as wide as its days, less a pixel each side.
const layOut = () => {
  for (const el of list().querySelectorAll('.timeline-area > [data-uid]')) {
    const span = Number(el.dataset.timelineTo) - Number(el.dataset.timelineFrom) + 1
    el.getBoundingClientRect = () => ({ left: 0, top: 0, right: span * 20 - 2, bottom: 20, width: span * 20 - 2, height: 20 })
  }
}

const pointer = (target, type, x, keys = {}) => {
  const event = new window.MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: 50, button: 0, ...keys })
  Object.defineProperty(event, 'pointerId', { value: 1 })
  Object.defineProperty(event, 'pointerType', { value: 'mouse' })
  target.dispatchEvent(event)
}

const drag = (target, from, to) => {
  pointer(target, 'pointerdown', from)
  pointer(window, 'pointermove', from + (to > from ? 6 : -6))
  pointer(window, 'pointermove', to)
  pointer(window, 'pointerup', to)
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

describe("A timeline's bars dragged", () => {
  beforeEach(() => { setupDOM(); invoke.mockClear() })
  afterEach(() => { vi.clearAllMocks(); document.body.innerHTML = '' })

  it('moves the start and the end by the same days, in one change', async () => {
    render()
    layOut()
    drag(bar('pixel'), 100, 160)
    await settle()
    expect(writes()).toEqual([expect.objectContaining({
      entry_path: ['t', 'Jams', 'pixel'],
      settings: [
        { node_path: ['starts'], value: { Date: '2026-12-06' } },
        { node_path: ['ends'], value: { Date: '2026-12-13' } },
      ],
    })])
    expect(writes()[0].entryPath).toBeUndefined()
  })

  it('shows the bar where it is let go before the answer comes', () => {
    render()
    layOut()
    pointer(bar('pixel'), 'pointerdown', 100)
    pointer(window, 'pointermove', 106)
    pointer(window, 'pointermove', 140)
    expect(bar('pixel').style.gridColumn).toBe('5 / 13')
    pointer(window, 'pointerup', 140)
  })

  it('moves an entry with no end by its start alone', async () => {
    render()
    layOut()
    drag(bar('oneday'), 10, 50)
    await settle()
    expect(writes()[0].settings).toEqual([{ node_path: ['starts'], value: { Date: '2026-12-07' } }])
  })

  it('stretches a bar by its end grip, writing its end alone', async () => {
    render()
    layOut()
    drag(grip('pixel', 'end'), 150, 210)
    await settle()
    expect(writes()[0].settings).toEqual([{ node_path: ['ends'], value: { Date: '2026-12-13' } }])
  })

  it('stretches a bar by its start grip, never past its end', async () => {
    render()
    layOut()
    drag(grip('pixel', 'start'), 10, 400)
    await settle()
    expect(writes()[0].settings).toEqual([{ node_path: ['starts'], value: { Date: '2026-12-10' } }])
  })

  it('gives an entry with no end one when it is stretched', async () => {
    render()
    layOut()
    drag(grip('oneday', 'end'), 20, 60)
    await settle()
    expect(writes()[0].settings).toEqual([{ node_path: ['ends'], value: { Date: '2026-12-07' } }])
  })

  it('keeps the time of day of a timestamp', async () => {
    render({ type: 'timestamp', jams: [jam('meet', '2026-12-04T09:30:00', '2026-12-05T17:00:00Z', 'timestamp')] })
    layOut()
    drag(bar('meet'), 10, 30)
    await settle()
    expect(writes()[0].settings).toEqual([
      { node_path: ['starts'], value: { Timestamp: '2026-12-05T09:30:00' } },
      { node_path: ['ends'], value: { Timestamp: '2026-12-06T17:00:00Z' } },
    ])
  })

  it('offers no grip on a side drawn cut at the edge of the days shown', () => {
    render()
    expect(grip('winter', 'start')).toBeNull()
    expect(grip('winter', 'end')).not.toBeNull()
  })

  it('writes nothing and offers no grips where the list may not be changed', async () => {
    render({ mutable: false })
    layOut()
    expect(grip('pixel', 'end')).toBeNull()
    drag(bar('pixel'), 100, 160)
    await settle()
    expect(writes()).toEqual([])
  })

  it('writes nothing for a press that does not move, and lets the press through', async () => {
    render()
    layOut()
    const clicked = vi.fn()
    bar('pixel').addEventListener('click', clicked)
    pointer(bar('pixel'), 'pointerdown', 100)
    pointer(window, 'pointerup', 101)
    pointer(bar('pixel'), 'click', 101)
    await settle()
    expect(writes()).toEqual([])
    expect(clicked).toHaveBeenCalled()
  })

  it('puts a bar back when the drag is called off', async () => {
    render()
    layOut()
    pointer(bar('pixel'), 'pointerdown', 100)
    pointer(window, 'pointermove', 106)
    pointer(window, 'pointermove', 160)
    window.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape' }))
    await settle()
    expect(bar('pixel').style.gridColumn).toBe('3 / 11')
    expect(writes()).toEqual([])
  })

  it('does not reorder the list, even where it says movable=true', () => {
    render({ movable: true })
    expect(list().dataset.movable).toBeUndefined()
  })
})
