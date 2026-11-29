import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// `on toggle`, `on check` and `on uncheck` are old spellings of `on change`, read for a while: a
// box drawn from the old type `checkbox`, the one that ever sent them, still runs one it declares
// when ticked, with the value, while the resolver tells the document's author to write
// `on change`. A `bool` sends `change` alone.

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

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const handler = (event) => ({
  name: event, node_type: 'on', parameters: {}, is_hierarchy_transparent: false,
  children: [{ name: 'set', node_type: 'set', parameters: {}, children: [], is_hierarchy_transparent: false }],
})

const aBox = (event) => [{
  name: 'day', node_type: 'tab', parameters: { mutable: { Boolean: true } }, is_hierarchy_transparent: false,
  children: [{
    name: 'done', node_type: 'checkbox',
    parameters: { mutable: { Boolean: true }, value: { Boolean: false } },
    is_hierarchy_transparent: false,
    children: [handler(event)],
  }],
}]

const tick = (event) => {
  const app = new OverseerApp()
  window.app = app
  app.currentFile = '/documents/day.os'
  app._currentText = 'TEXT'
  app._originalText = 'TEXT'
  app._adoptDocumentPreserveRoot(aBox(event))
  app.renderer.renderDocument(app.currentDocument)
  const box = document.querySelector('input[type="checkbox"]')
  expect(box, 'no box was drawn').toBeTruthy()
  box.checked = true
  box.dispatchEvent(new Event('change', { bubbles: true }))
}

const settle = async () => {
  for (let i = 0; i < 20; i += 1) await new Promise((r) => setTimeout(r, 0))
}

const ran = () => invoke.mock.calls.filter(([cmd]) => cmd === 'run_overseer_event').map(([, a]) => a)

describe('a box with an old event', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    invoke.mockImplementation(() => Promise.resolve(null))
  })
  afterEach(() => { delete window.app })

  for (const event of ['check', 'toggle']) {
    it(`still runs on ${event} when ticked, with the value`, async () => {
      tick(event)
      await settle()
      expect(ran().map((a) => a.event_name)).toEqual([event])
      expect(ran()[0].writing).toEqual([{ node_path: ['day', 'done'], value: { Boolean: true } }])
    })
  }

  it('runs no on uncheck when ticked', async () => {
    tick('uncheck')
    await settle()
    expect(ran()).toHaveLength(0)
  })
})
