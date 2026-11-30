import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// An edit is usually answered with what changed. When the server has nothing to describe the
// change against it answers with the whole document, and when the write is refused the page
// works the document out from its text with the value in it. Either way the page takes that
// document as it is - keeping a formula where the answer left only its value, and keeping what
// marks a guarded value as the viewer's - and draws it again.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <div id="toolbar"><button id="open-file-btn"></button><button id="new-file-btn"></button>
        <button id="undo-file-btn"></button></div>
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

const node = (name, node_type, parameters) => ({
  name, node_type, parameters, children: [], is_hierarchy_transparent: false,
})

// What the page holds: `note` was changed by this viewer under `mutable="guarded"`.
const shown = () => [{
  name: 'doc', node_type: 'tab', is_hierarchy_transparent: false,
  parameters: { mutable: { Boolean: true } },
  children: [
    node('a', 'int', { value: { Integer: 1 } }),
    node('total', 'int', { value: { Formula: 'a * 2' }, _computed_value: { Integer: 2 } }),
    node('note', 'string', {
      mutable: { String: 'guarded' }, value: { String: 'mine' },
      _guarded_edit: { Boolean: true }, _guarded_original_value: { String: 'shared' },
    }),
  ],
}]

// What the server answers: the new value, the total worked out again with its formula gone to
// a null, and the guarded value as the viewer sees it, without the page's own marks.
const answered = () => [{
  name: 'doc', node_type: 'tab', is_hierarchy_transparent: false,
  parameters: { mutable: { Boolean: true } },
  children: [
    node('a', 'int', { value: { Integer: 5 } }),
    node('total', 'int', { value: { Null: null }, _computed_value: { Integer: 10 } }),
    node('note', 'string', { mutable: { String: 'guarded' }, value: { String: 'mine' } }),
  ],
}]

const textOf = (name) => {
  const el = Array.from(document.querySelectorAll('[data-path]')).find((e) => {
    try { return JSON.parse(e.dataset.path || '[]').slice(-1)[0] === name } catch { return false }
  })
  return ((el && (el.querySelector('.field-value, .text-content') || el).textContent) || '').trim()
}

function expectAdopted(app) {
  const [a, total, note] = app.currentDocument[0].children
  expect(a.parameters.value).toEqual({ Integer: 5 })
  expect(total.parameters.value, 'the total lost its formula').toEqual({ Formula: 'a * 2' })
  expect(total.parameters._computed_value).toEqual({ Integer: 10 })
  expect(note.parameters.value).toEqual({ String: 'mine' })
  expect(note.parameters._guarded_edit, 'the guarded value is no longer marked as the viewer\'s')
    .toEqual({ Boolean: true })
  expect(note.parameters._guarded_original_value).toEqual({ String: 'shared' })
  expect(textOf('a')).toBe('5')
  expect(textOf('total')).toBe('10')
  expect(textOf('note')).toBe('mine')
}

describe('an edit answered with the whole document is adopted whole', () => {
  let app

  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    app = new OverseerApp()
    app.currentFile = '/documents/doc.os'
    app.currentDocument = shown()
    app.textToWorkFrom = vi.fn().mockResolvedValue('TEXT-BEFORE')
    app._originalText = 'FILE-BEFORE'
    app.renderer.renderDocument(app.currentDocument)
    vi.spyOn(console, 'warn').mockImplementation(() => {})
  })
  afterEach(() => { vi.restoreAllMocks() })

  const edit = () => app.reevaluateDocumentSelective(
    ['doc/a'], [{ path: 'doc/a', oldValue: '1', newValue: '5' }])

  it('takes a written change answered with nodes rather than changes', async () => {
    invoke.mockImplementation(async (cmd) => (
      cmd === 'write_overseer_values' ? { nodes: answered(), changes: null, text: 'TEXT-AFTER' } : null))

    const result = await edit()

    expect(result).toEqual({ domOnly: false, success: true })
    expect(invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['write_overseer_values'])
    expectAdopted(app)
    expect(app._currentText).toBe('TEXT-AFTER')
  })

  it('works out a refused write from the text with the value in it', async () => {
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'write_overseer_values') throw new Error('refused')
      if (cmd === 'parse_overseer_content_selective_with_text') return { nodes: answered(), text: 'TEXT-AFTER' }
      return null
    })

    const result = await edit()

    expect(result).toEqual({ domOnly: false, success: true })
    const asked = invoke.mock.calls.find(([cmd]) => cmd === 'parse_overseer_content_selective_with_text')
    expect(asked, 'the document was not worked out again').toBeTruthy()
    expect(asked[1].content).toBe('TEXT-BEFORE')
    expect(asked[1].changedFieldValues).toEqual({ 'doc/a': { Integer: 5 } })
    expectAdopted(app)
    // The answer's text holds a value the file does not, so a later save is still checked
    // against what the file held.
    expect(app._originalText).toBe('FILE-BEFORE')
  })
})
