import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// `format="elapsed"` or `"remaining"` draws a timestamp as a running duration, in the clock style
// `clock=` names. The old spelling, `mode=` with the style in `format=`, draws the same while it is
// read; so does the old `kind=` beside the `view=` that took its place on a string or a textbox.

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

const said = (params) => Object.fromEntries(Object.entries(params).map(([k, v]) => [k, { String: v }]))
const NOW = '2026-11-05T13:05:12Z'
const stamp = (name, params, at) => base(name, 'timestamp', { ...said(params), value: { Timestamp: at } })

const theDocument = () => [base('p', 'tab', {}, [
  stamp('since', { format: 'elapsed' }, '2026-11-01T10:00:00Z'),
  stamp('since_old', { mode: 'elapsed' }, '2026-11-01T10:00:00Z'),
  stamp('since_long', { format: 'elapsed', clock: 'long' }, '2026-11-01T10:00:00Z'),
  stamp('since_long_old', { mode: 'elapsed', format: 'long' }, '2026-11-01T10:00:00Z'),
  stamp('until_seconds', { format: 'remaining', clock: 'seconds' }, '2026-11-05T13:06:12Z'),
  stamp('until_seconds_old', { mode: 'remaining', format: 'seconds' }, '2026-11-05T13:06:12Z'),
  stamp('day', { format: 'date' }, '2026-11-01T10:00:00Z'),
  base('colour', 'string', { ...said({ view: 'color' }), value: { String: '#d73a4a' } }),
  base('colour_old', 'string', { ...said({ kind: 'color' }), value: { String: '#d73a4a' } }),
  base('secret', 'textbox', { ...said({ view: 'secret' }), value: { String: '' } }),
  base('secret_old', 'textbox', { ...said({ kind: 'secret' }), value: { String: '' } }),
])]

let app

const field = (name) => document.querySelector(`[data-path='${JSON.stringify(['p', name])}']`)
const shown = (name) => field(name).querySelector('.field-value').textContent

describe('a timestamp shown as a duration', () => {
  beforeEach(() => {
    setupDOM()
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(NOW))
    app = new OverseerApp()
    app.currentDocument = theDocument()
    app.currentFile = 'p.os'
    app.renderer.renderDocument(app.currentDocument)
  })

  afterEach(() => vi.useRealTimers())

  it('draws the time since it by format="elapsed", as mode="elapsed" did', () => {
    expect(shown('since')).toBe('4d 3h 05:12')
    expect(shown('since_old')).toBe(shown('since'))
  })

  it('takes its clock style from clock=, as the old mode= took it from format=', () => {
    expect(shown('since_long')).toBe('4 days 3 hours 05:12')
    expect(shown('since_long_old')).toBe(shown('since_long'))
    expect(shown('until_seconds')).toBe('60')
    expect(shown('until_seconds_old')).toBe('60')
  })

  it('draws a moment by any other format', () => {
    expect(shown('day')).toMatch(/^2026-11-0[12]$/)
  })
})

describe('a string or textbox shown by its view', () => {
  beforeEach(() => {
    setupDOM()
    app = new OverseerApp()
    app.currentDocument = theDocument()
    app.currentFile = 'p.os'
    app.renderer.renderDocument(app.currentDocument)
  })

  it('draws a colour by view="color", as kind="color" did', () => {
    expect(field('colour').querySelector('.colour-swatch')).not.toBeNull()
    expect(field('colour_old').querySelector('.colour-swatch')).not.toBeNull()
  })

  it('is a secret box by view="secret", as by kind="secret"', () => {
    const node = (name) => app.currentDocument[0].children.find((c) => c.name === name)
    expect(app.renderer.isSecretBox(node('secret'))).toBe(true)
    expect(app.renderer.isSecretBox(node('secret_old'))).toBe(true)
    expect(app.renderer.isSecretBox(node('colour'))).toBe(false)
  })
})
