import { describe, it, expect, beforeEach, vi } from 'vitest'

// `offset-x`/`offset-y` draw a node shifted from where its turn puts it, with `translate`, so
// nothing around it moves; `on-top=true` lifts it out of the flow and lays it over its parent at
// its `anchor`, the words a backdrop icon's `position` takes.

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
import { anchorSides } from '../src/renderer.js'

const field = (name, parameters = {}) => ({
  name, node_type: 'string', children: [], is_hierarchy_transparent: false,
  parameters: Object.assign({ value: { String: name } }, parameters),
})

const div = (name, parameters, children = []) => ({
  name, node_type: 'div', children, is_hierarchy_transparent: false, parameters,
})

const render = (...nodes) => {
  const app = new OverseerApp()
  app.currentDocument = [{ name: 't', node_type: 'tab', parameters: {}, children: nodes, is_hierarchy_transparent: false }]
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const at = (...path) => document.querySelector(`[data-path='${JSON.stringify(['t', ...path])}']`)
const percent = (n) => ({ CssSize: { Percentage: n } })

describe('an anchor', () => {
  it('is the top left when it says nothing', () => {
    expect(anchorSides(undefined)).toEqual({ x: 'left', y: 'top' })
    expect(anchorSides('')).toEqual({ x: 'left', y: 'top' })
  })

  it('reads its words in either order', () => {
    expect(anchorSides('top right')).toEqual({ x: 'right', y: 'top' })
    expect(anchorSides('right top')).toEqual({ x: 'right', y: 'top' })
  })

  it('centres the axis it does not name', () => {
    expect(anchorSides('bottom')).toEqual({ x: 'center', y: 'bottom' })
    expect(anchorSides('left')).toEqual({ x: 'left', y: 'center' })
    expect(anchorSides('center')).toEqual({ x: 'center', y: 'center' })
  })
})

describe('placing a node', () => {
  beforeEach(() => setupDOM())

  it('shifts it by its offset without lifting it, a bare number in pixels', () => {
    render(div('note', { 'offset-x': { Integer: 16 }, 'offset-y': percent(-50) }))
    const note = at('note')
    expect(note.style.translate).toBe('16px -50%')
    expect(note.classList.contains('overseer-on-top')).toBe(false)
    expect(note.style.top).toBe('')
  })

  it('lays a lifted node over its parent at its anchor, the offset moving it from there', () => {
    render(div('card', {}, [
      field('count', {
        'on-top': { Boolean: true }, anchor: { String: 'top right' },
        'offset-x': percent(50), 'offset-y': percent(-50),
      }),
    ]))
    const count = at('card', 'count')
    expect(count.classList.contains('overseer-on-top')).toBe(true)
    expect(count.style.top).toBe('0px')
    expect(count.style.right).toBe('0px')
    expect(count.style.left).toBe('')
    expect(count.style.translate).toBe('50% -50%')
    expect(at('card').classList.contains('overseer-holds-on-top')).toBe(true)
  })

  it('centres a lifted node on an axis by pulling it back half its size, plus its offset', () => {
    render(div('bar', {}, [
      div('marker', { 'on-top': { Boolean: true }, anchor: { String: 'bottom' }, 'offset-x': { Integer: 10 } }),
    ]))
    const marker = at('bar', 'marker')
    expect(marker.style.left).toBe('50%')
    expect(marker.style.bottom).toBe('0px')
    expect(marker.style.translate).toBe('calc(10px + -50%) 0')
  })

  it('drops the margins it is given by default once lifted, and keeps those it states', () => {
    render(div('box', {}, [
      div('plain', { 'on-top': { Boolean: true } }),
      div('spaced', { 'on-top': { Boolean: true }, margin: { Integer: 6 } }),
    ]))
    expect(at('box', 'plain').style.margin).toBe('0px')
    expect(at('box', 'spaced').style.margin).toBe('6px')
  })

  it('follows a worked-out offset and lets go of a lift that is turned off', () => {
    const app = render(div('bar', {}, [div('marker', { 'on-top': { Boolean: true }, 'offset-x': { Integer: 0 } })]))
    const marker = at('bar', 'marker')
    app.renderer.applyPlacement(marker, div('marker', {
      'on-top': { Formula: 'x' }, '_computed_on-top': { Boolean: false },
      'offset-x': { Formula: 'x' }, '_computed_offset-x': { Integer: 120 },
    }))
    expect(marker.classList.contains('overseer-on-top')).toBe(false)
    expect(marker.style.top).toBe('')
    expect(marker.style.translate).toBe('120px 0')
    expect(marker.style.margin).not.toBe('0px')
  })

  it('still lifts a node written with the old spelling on_top', () => {
    render(div('box', {}, [div('old', { on_top: { Boolean: true } })]))
    expect(at('box', 'old').classList.contains('overseer-on-top')).toBe(true)
  })
})
