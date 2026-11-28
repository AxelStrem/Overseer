import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A canvas that says `w=` and `h=` draws each card at the size its entry holds, with a grip at its
// corner that writes both fields as one change. `under=` lays other canvases' entries on its area
// behind its cards: dragged there by their title, their body bare area, and carrying the cards
// inside them with Alt or Shift held.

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

const num = (name, value) => base(name, 'float', { value: { Float: value }, hidden: { Boolean: true } })

const card = (title, x, y) => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }), num('x', x), num('y', y),
])

const zone = (title, x, y, w, h) => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }),
  base('note', 'string', { value: { String: 'what it holds' } }),
  num('x', x), num('y', y), num('w', w), num('h', h),
])

const theDocument = ({ mutable = true } = {}) => [base('t', 'tab', { mutable: { Boolean: mutable } }, [
  base('Card', 'div', { hidden: { Boolean: true } }, [base('title', 'string', { value: { String: '' } }), num('x', 0), num('y', 0)]),
  base('Zone', 'div', { hidden: { Boolean: true } }, [
    base('title', 'string', { value: { String: '' } }), base('note', 'string', { value: { String: '' } }),
    num('x', 0), num('y', 0), num('w', 300), num('h', 200),
  ]),
  base('Notes', 'list', {
    entry: { Template: '<Card>' }, key: { String: 'title' },
    view: { String: 'canvas' }, x: { String: 'x' }, y: { String: 'y' }, under: { String: '/t/Zones' },
  }, [card('inside', 120, 60), card('outside', 500, 60)]),
  base('Zones', 'list', {
    entry: { Template: '<Zone>' }, key: { String: 'title' },
    view: { String: 'canvas' }, x: { String: 'x' }, y: { String: 'y' }, w: { String: 'w' }, h: { String: 'h' },
  }, [zone('core', 100, 40, 300, 200)]),
])]

let app

const render = (options) => {
  app = new OverseerApp()
  app.currentDocument = theDocument(options)
  app.currentFile = 'd.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}

const listOf = (name) => document.querySelector(`.overseer-list[data-path='${JSON.stringify(['t', name])}']`)
const area = () => listOf('Notes').querySelector(':scope > .overseer-canvas > .canvas-scroll > .canvas-area')
const scroller = () => listOf('Notes').querySelector(':scope > .overseer-canvas > .canvas-scroll')
const entryAt = (list, name) => document.querySelector(`[data-path='${JSON.stringify(['t', list, name])}']`)
const fieldOf = (entry, name) => Array.from(entry.querySelectorAll('[data-path]'))
  .find((el) => el.dataset.path === JSON.stringify([...JSON.parse(entry.dataset.path), name]))
const placings = () => invoke.mock.calls.filter(([cmd]) => cmd === 'set_overseer_entry_fields').map(([, args]) => args)
const picked = () => Array.from(area().querySelectorAll(':scope > .canvas-picked')).map((el) => JSON.parse(el.dataset.path).pop())

const rect = (left, top, width, height) => ({
  left, top, width, height, right: left + width, bottom: top + height, x: left, y: top,
})

/// The scroll frame at (10, 100), both areas over it; a card 50 by 40, a zone its own size.
const layOut = () => {
  const boxes = new Map()
  boxes.set(scroller(), rect(10, 100, 800, 500))
  scroller().scrollBy = vi.fn()
  const zones = listOf('Zones').querySelector('.canvas-area')
  for (const a of [area(), zones]) a.getBoundingClientRect = () => rect(10, 100, 800, 500)
  for (const el of [...area().querySelectorAll(':scope > [data-uid]'), ...zones.querySelectorAll(':scope > [data-uid]')]) {
    const w = parseFloat(el.style.width) || 50
    const h = parseFloat(el.style.height) || 40
    boxes.set(el, rect(10 + parseFloat(el.style.left), 100 + parseFloat(el.style.top), w, h))
  }
  const title = fieldOf(entryAt('Zones', 'core'), 'title')
  boxes.set(title, rect(110, 140, 300, 20))
  for (const [el, box] of boxes) el.getBoundingClientRect = () => box
  document.elementFromPoint = (x, y) => {
    let found = null
    for (const [el, box] of boxes) {
      if (x >= box.left && x < box.right && y >= box.top && y < box.bottom) {
        if (!found || found.contains(el)) found = el
      }
    }
    return found
  }
}

const pointer = (target, type, x, y, keys = {}) => {
  const event = new window.MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, ...keys })
  Object.defineProperty(event, 'pointerId', { value: 1 })
  Object.defineProperty(event, 'pointerType', { value: 'mouse' })
  target.dispatchEvent(event)
}

const dragFrom = (target, from, to, keys = {}) => {
  pointer(target, 'pointerdown', from.x, from.y, keys)
  pointer(window, 'pointermove', from.x, from.y + 10, keys)
  pointer(window, 'pointermove', to.x, to.y, keys)
  pointer(window, 'pointerup', to.x, to.y, keys)
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

describe('a canvas with sized cards and a list under them', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockClear()
  })
  afterEach(() => {
    delete document.elementFromPoint
  })

  it('draws the list under its cards, and not at its own place', () => {
    render()
    const layer = area().querySelector(':scope > .canvas-under')
    expect(layer).not.toBeNull()
    expect(layer.contains(listOf('Zones'))).toBe(true)
    expect(area().firstElementChild).toBe(layer)
    expect(document.querySelectorAll(`.overseer-list[data-path='${JSON.stringify(['t', 'Zones'])}']`)).toHaveLength(1)
  })

  it('keeps the list under its cards across the document being drawn again', () => {
    render()
    app.renderer.renderDocument(app.currentDocument)
    expect(area().querySelector(':scope > .canvas-under').contains(listOf('Zones'))).toBe(true)
  })

  it('draws a card at the size its fields hold, with a grip to resize it', () => {
    render()
    const core = entryAt('Zones', 'core')
    expect(core.style.left).toBe('100px')
    expect(core.style.width).toBe('300px')
    expect(core.style.height).toBe('200px')
    expect(core.querySelector(':scope > .canvas-resize')).not.toBeNull()
    expect(entryAt('Notes', 'inside').querySelector('.canvas-resize')).toBeNull()
  })

  it('grows the area to hold the farthest entry under it', () => {
    render()
    expect(parseFloat(area().style.width)).toBeGreaterThanOrEqual(400)
    expect(parseFloat(area().style.height)).toBeGreaterThanOrEqual(240)
  })

  it('writes both size fields as one change when the grip is let go', async () => {
    render()
    const grip = entryAt('Zones', 'core').querySelector('.canvas-resize')
    pointer(grip, 'pointerdown', 400, 340)
    pointer(window, 'pointermove', 450, 360)
    pointer(window, 'pointerup', 450, 360)
    await settle()
    expect(placings()).toEqual([expect.objectContaining({
      entry_path: ['t', 'Zones', 'core'],
      settings: [{ node_path: ['w'], value: { Float: 350 } }, { node_path: ['h'], value: { Float: 220 } }],
    })])
    expect(entryAt('Zones', 'core').style.width).toBe('350px')
  })

  it('resizes no smaller than a few pixels', async () => {
    render()
    const grip = entryAt('Zones', 'core').querySelector('.canvas-resize')
    pointer(grip, 'pointerdown', 400, 340)
    pointer(window, 'pointermove', 0, 0)
    pointer(window, 'pointerup', 0, 0)
    await settle()
    expect(placings()[0].settings.map((s) => s.value.Float)).toEqual([40, 40])
  })

  it('offers no grip where the canvas may not be changed', () => {
    render({ mutable: false })
    expect(entryAt('Zones', 'core').querySelector('.canvas-resize')).toBeNull()
  })

  it('drags an entry under the cards by its title, alone', async () => {
    render()
    layOut()
    // Held at (112, 142), 2 by 2 into the zone at 100, 40; let go 50 right and 20 down.
    dragFrom(fieldOf(entryAt('Zones', 'core'), 'title'), { x: 112, y: 142 }, { x: 162, y: 162 })
    await settle()
    const calls = placings()
    expect(calls).toHaveLength(1)
    expect(calls[0].entry_path).toEqual(['t', 'Zones', 'core'])
    expect(calls[0].settings).toEqual([
      { node_path: ['x'], value: { Float: 150 } }, { node_path: ['y'], value: { Float: 60 } }])
  })

  it('carries the cards inside it with Alt held, all in one change', async () => {
    render()
    layOut()
    dragFrom(fieldOf(entryAt('Zones', 'core'), 'title'), { x: 112, y: 142 }, { x: 162, y: 162 }, { altKey: true })
    await settle()
    const calls = placings()
    expect(calls).toHaveLength(1)
    expect(calls[0].entries).toEqual([
      { entry_path: ['t', 'Zones', 'core'], settings: [
        { node_path: ['x'], value: { Float: 150 } }, { node_path: ['y'], value: { Float: 60 } }] },
      { entry_path: ['t', 'Notes', 'inside'], settings: [
        { node_path: ['x'], value: { Float: 170 } }, { node_path: ['y'], value: { Float: 80 } }] },
    ])
    expect(entryAt('Notes', 'inside').style.left).toBe('170px')
    expect(entryAt('Notes', 'outside').style.left).toBe('500px')
  })

  it('takes a press on its body as the bare area: a band picks the cards there', async () => {
    render()
    layOut()
    const body = entryAt('Zones', 'core')
    // From (60, 100) on the area, inside the zone below its title, to (180, 120): over 'inside'.
    pointer(body, 'pointerdown', 70, 200)
    pointer(window, 'pointermove', 100, 210)
    pointer(window, 'pointermove', 190, 220)
    pointer(window, 'pointerup', 190, 220)
    await settle()
    expect(placings()).toEqual([])
    expect(picked()).toEqual(['inside'])
  })
})
