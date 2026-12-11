import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// The server sends an `on` block with its actions only when the page reads them - a fold, a
// narrowing, a call - and any other as its event alone, with no children. Such a node is still
// drawn as what it is and still pressed, and what the page works out itself still is.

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

// As the server writes a node for the page: no `children` when it has none.
const node = (name, node_type, parameters = {}, children) => children
  ? { name, node_type, parameters, children }
  : { name, node_type, parameters }

// board / [ count, note (on change, bare), add (on click, bare), show (folds More),
//           notes (opens notes.os), More ]
const theDocument = () => [node('board', 'tab', { mutable: { Boolean: true } }, [
  node('count', 'int', { value: { Integer: 0 } }),
  node('note', 'string', { value: { String: 'as it was' } }, [node('change', 'on')]),
  node('add', 'button', { label: { String: 'Add' } }, [node('click', 'on')]),
  node('show', 'button', { label: { String: 'Show' } }, [
    node('click', 'on', {}, [node('toggle_fold', 'toggle_fold', { path: { String: '../More' } })]),
  ]),
  node('notes', 'button', { label: { String: 'Notes' } }, [
    node('click', 'on', {}, [node('call', 'call', { name: { String: 'open' } }, [
      node('path', 'string', { value: { String: 'notes.os' } }),
    ])]),
  ]),
  node('More', 'div', { foldable: { Boolean: true }, folded: { Boolean: true } }, [
    node('said', 'string', { value: { String: 'more' } }),
  ]),
])]

let app

const open = () => {
  app = new OverseerApp()
  window.app = app
  app.currentFile = 'board.os'
  app._currentText = 'TEXT'
  app._originalText = 'TEXT'
  app._adoptDocumentPreserveRoot(theDocument())
  app.renderer.renderDocument(app.currentDocument)
}

const at = (...path) => document.querySelector(`[data-path='${JSON.stringify(['board', ...path])}']`)
const button = (name) => {
  const el = at(name)
  return el && (el.matches('button') ? el : el.querySelector('button'))
}
const callsTo = (name) => invoke.mock.calls.filter(([cmd]) => cmd === name)
const settle = async () => {
  for (let i = 0; i < 20; i += 1) await new Promise((r) => setTimeout(r, 0))
}

describe('an on block sent without its actions', () => {
  beforeEach(() => {
    setupDOM()
    sessionStorage.clear()
    invoke.mockReset()
    invoke.mockImplementation(async (cmd) =>
      cmd === 'run_overseer_event'
        ? { text: 'TEXT', changes: [], nodes: null, wrote: false }
        : null)
  })
  afterEach(() => { delete window.app })

  it('is a button the server is asked to press', async () => {
    open()
    expect(button('add'), 'the button was not drawn').toBeTruthy()
    button('add').click()
    await settle()
    const ran = callsTo('run_overseer_event')
    expect(ran).toHaveLength(1)
    expect(ran[0][1].node_path).toEqual(['board', 'add'])
    expect(ran[0][1].event_name).toBe('click')
  })

  it('is a change handler a field edit goes with', async () => {
    open()
    const holder = at('note').querySelector('.field-value, .text-content') || at('note')
    holder.dispatchEvent(new Event('dblclick', { bubbles: true }))
    const input = document.querySelector('input.field-editor, textarea.field-editor')
    expect(input, 'the editor did not open').toBeTruthy()
    input.value = 'as it is now'
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    await settle()
    const ran = callsTo('run_overseer_event')
    expect(ran, 'the handler was not asked for').toHaveLength(1)
    expect(ran[0][1].event_name).toBe('change')
    expect(callsTo('write_overseer_values'), 'the value went separately').toHaveLength(0)
  })

  it('leaves a fold sent whole to be folded in the page', async () => {
    open()
    const shown = () => !!at('More') && !at('More').classList.contains('folded')
    expect(shown(), 'More starts open').toBe(false)
    button('show').click()
    await settle()
    expect(shown(), 'More did not open').toBe(true)
    expect(invoke).not.toHaveBeenCalled()
  })

  it('leaves a call sent whole to open a document, and a bare press to open none', () => {
    open()
    const found = (name) => app.renderer.findNodeByPath(app.currentDocument, ['board', name])
    expect(app.renderer.opensADocument(found('notes'))).toBe(true)
    expect(app.renderer.opensADocument(found('add'))).toBe(false)
  })
})
