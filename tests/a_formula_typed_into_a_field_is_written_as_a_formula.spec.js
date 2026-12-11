import { describe, it, expect, beforeEach, vi } from 'vitest'

// Typing `$(...)` into a field makes it a formula. The page applied it that way on screen, but
// the value it sent to be written was coerced by the field's type alone: an int that would not
// parse fell through to a string, and the file got `- doubled = "$(price * 5)"`.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <div id="toolbar"><button id="open-file-btn"></button><button id="new-file-btn"></button></div>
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
import { OverseerApp } from '../src/main.js'

const field = (name, node_type, value) => ({
  name, node_type,
  parameters: { mutable: { Boolean: true }, value },
  is_hierarchy_transparent: false, children: [],
  source_id: `s1n_${name}`, source_fingerprint: 1, param_order: [], authored_dash: false,
})

const buildDoc = () => ([{
  name: 'doc', node_type: 'tab',
  parameters: { mutable: { Boolean: true } },
  is_hierarchy_transparent: false,
  source_id: 's1n1', source_fingerprint: 1, param_order: [], authored_dash: false,
  children: [
    field('price', 'int', { Integer: 3 }),
    Object.assign(field('doubled', 'int', { Formula: 'price * 2' }), { _computed_value: { Integer: 6 } }),
    field('note', 'string', { String: 'plain' }),
  ],
}])

function editField(name, text) {
  const el = Array.from(document.querySelectorAll('[data-path]')).find(e => {
    try { return JSON.parse(e.dataset.path || '[]').slice(-1)[0] === name } catch { return false }
  })
  const holder = el.querySelector('.field-value, .text-content') || el
  holder.dispatchEvent(new Event('dblclick', { bubbles: true }))
  const input = document.querySelector('input.field-editor, textarea.field-editor')
  input.value = text
  input.dispatchEvent(new Event('blur'))
}

/** Edits a field and gives back the values the write asked the backend to put in the file. */
async function written(name, text) {
  const writes = []
  const { invoke } = await import('@tauri-apps/api/core')
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd === 'write_overseer_values') writes.push(...(args?.values || []))
    return null
  })
  const app = new OverseerApp()
  app.currentDocument = buildDoc()
  app.currentFile = 'doc.os'
  app._currentText = 'DOC-TEXT'
  app.renderer.renderDocument(app.currentDocument)

  editField(name, text)
  await new Promise(r => setTimeout(r, 50))
  return writes.filter(w => w.node_path[w.node_path.length - 1] === name).map(w => w.value)
}

describe('a formula typed into a field', () => {
  beforeEach(() => setupDOM())

  it('is written as a formula in an int field', async () => {
    expect(await written('doubled', '$(price * 5)')).toEqual([{ Formula: 'price * 5' }])
  })

  it('is written as a formula in a string field', async () => {
    expect(await written('note', '$(price + 1)')).toEqual([{ Formula: 'price + 1' }])
  })

  it('leaves a number typed into an int field a number', async () => {
    expect(await written('price', '7')).toEqual([{ Integer: 7 }])
  })
})
