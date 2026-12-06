import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// What opens a document - an entry of the drawer, "Sharing", a template - opens it in a new tab
// on a middle click or a Ctrl+click, as a link would; nothing else answers the wheel.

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
import { runCall } from '../src/calls.js'

const base = (name, node_type, parameters = {}, children = [], transparent = false) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: transparent,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const opens = (path) => base('call', 'call', { name: { String: 'open' } }, [
  base('path', 'string', { value: { String: path } }),
])

// t / [ place (a div that opens notes.os, inside an if), sharing, undo ]
const theDocument = () => [base('t', 'tab', { mutable: { Boolean: true } }, [
  base('place', 'div', {}, [
    base('shown', 'string', { value: { String: 'Notes' }, mutable: { Boolean: false } }),
    base('click', 'on', {}, [base('if', 'if', { cond: { Boolean: true } }, [opens('notes.os')])]),
  ]),
  base('sharing', 'button', { label: { String: 'Sharing' } }, [
    base('click', 'on', {}, [base('call', 'call', { name: { String: 'sharing' } })]),
  ]),
  base('undo', 'button', { label: { String: 'Undo' } }, [
    base('click', 'on', {}, [base('call', 'call', { name: { String: 'undo' } })]),
  ]),
])]

let app
let opened
let assigned

const render = () => {
  app = new OverseerApp()
  app.currentDocument = theDocument()
  app.currentFile = 't.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}

const at = (...path) => document.querySelector(`[data-path='${JSON.stringify(['t', ...path])}']`)

const answering = (calls) => invoke.mockImplementation(async (cmd) =>
  cmd === 'run_overseer_event'
    ? { text: 'TEXT', changes: [], nodes: null, wrote: false, calls }
    : cmd === 'access'
      ? { document: 'ann/notes.os' }
      : null)

const settled = () => new Promise((resolve) => setTimeout(resolve, 0))
const presses = () => invoke.mock.calls.filter(([cmd]) => cmd === 'run_overseer_event')

const wheel = (element) => {
  const down = new MouseEvent('mousedown', { button: 1, bubbles: true, cancelable: true })
  element.dispatchEvent(down)
  element.dispatchEvent(new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true }))
  return down
}

describe('opening in a new tab', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    window.__OVERSEER_HOST__ = 'browser'
    opened = vi.fn(() => ({ opener: window }))
    assigned = vi.fn()
    vi.spyOn(window, 'open').mockImplementation(opened)
    Object.defineProperty(window, 'location', {
      value: { ...window.location, assign: assigned, origin: 'http://here', pathname: '/doc/t.os', search: '', hash: '' },
      configurable: true,
      writable: true,
    })
    global.fetch = vi.fn(async () => ({ ok: true, json: async () => ({ document: 'ann/sharing.os' }) }))
  })

  afterEach(() => {
    delete window.__OVERSEER_HOST__
    vi.restoreAllMocks()
  })

  it('a middle click on an entry that opens a document opens it in a new tab', async () => {
    answering([{ name: 'open', args: { path: 'notes.os' } }])
    render()
    const down = wheel(at('place'))
    await settled()
    await settled()
    expect(down.defaultPrevented, 'the wheel would start scrolling').toBe(true)
    expect(opened).toHaveBeenCalledWith('/doc/ann/notes.os', '_blank')
    expect(assigned).not.toHaveBeenCalled()
  })

  it('a middle click opens even the document already open, in a second tab', async () => {
    answering([{ name: 'open', args: { path: 't.os' } }])
    render()
    wheel(at('place'))
    await settled()
    await settled()
    expect(opened).toHaveBeenCalledTimes(1)
  })

  it('a Ctrl+click on Sharing opens the sharing document in a new tab', async () => {
    answering([{ name: 'sharing', args: {} }])
    render()
    at('sharing').dispatchEvent(new MouseEvent('click', { ctrlKey: true, bubbles: true, cancelable: true }))
    await settled()
    await settled()
    expect(opened).toHaveBeenCalledWith('/doc/ann/sharing.os', '_blank')
    expect(assigned).not.toHaveBeenCalled()
  })

  it('a plain click still opens the document in place', async () => {
    answering([{ name: 'open', args: { path: 'notes.os' } }])
    render()
    at('place').click()
    await settled()
    await settled()
    expect(assigned).toHaveBeenCalledWith('/doc/ann/notes.os')
    expect(opened).not.toHaveBeenCalled()
  })

  it('a middle click on a button that opens nothing presses nothing', async () => {
    answering([{ name: 'undo', args: {} }])
    render()
    const down = wheel(at('undo'))
    await settled()
    expect(presses().length).toBe(0)
    expect(down.defaultPrevented).toBe(false)
  })

  it('in the desktop app, which has no tabs, the wheel presses nothing', async () => {
    delete window.__OVERSEER_HOST__
    answering([{ name: 'open', args: { path: 'notes.os' } }])
    render()
    wheel(at('place'))
    await settled()
    expect(presses().length).toBe(0)
  })

  it('a new tab the browser blocks is said, and the page stays where it is', async () => {
    window.open.mockImplementation(() => null)
    const { answer, failed } = await runCall({ name: 'open', args: { path: 'notes.os' } }, {}, undefined, { newTab: true })
    expect(failed).toBe(true)
    expect(answer).toBe('The browser blocked the new tab.')
    expect(assigned).not.toHaveBeenCalled()
  })
})
