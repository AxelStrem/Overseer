import { describe, it, expect, beforeEach, vi } from 'vitest'

// A value typed into a field and refused - a key another entry holds, a word in a number - is
// taken off the page, and why is said beside the field.
//
// The page used to swallow the refusal and go on from the document's text with the same value put
// into it, and the save after that wrote what had just been refused.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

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

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const theDocument = (parameters, children = []) => [base('t', 'tab', { mutable: { Boolean: true } }, [
  base('n', 'int', parameters, children),
])]

const SAID = 'n takes a whole number, not "abc"; nothing was changed'
const refusals = {
  'the desktop app': () => ({ Refused: SAID }),
  'the browser': () => Object.assign(new Error(SAID), { refused: SAID }),
}

let app
const render = (parameters, children) => {
  app = new OverseerApp()
  app.currentDocument = theDocument(parameters, children)
  app.currentFile = 't.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}
const field = () => app.currentDocument[0].children[0]
const drawn = () => document.querySelector(`[data-path='${JSON.stringify(['t', 'n'])}']`)
const shown = () => (drawn().querySelector('.field-value') || drawn()).textContent
const said = () => [...document.querySelectorAll('.overseer-refusal')].map((n) => n.textContent)
const asked = () => invoke.mock.calls.map(([cmd]) => cmd)

const edit = async (text) => {
  const value = drawn().querySelector('.field-value') || drawn()
  const input = document.createElement('input')
  input.value = text
  value.parentNode.insertBefore(input, value.nextSibling)
  await app.renderer.commitEdit({ element: value, node: field(), oldValue: value.textContent, input, displayBefore: '' })
}

const throwing = (command, refusal) => {
  invoke.mockReset()
  invoke.mockImplementation(async (cmd) => {
    if (cmd === command) throw refusal()
    return null
  })
}

for (const [door, refusal] of Object.entries(refusals)) {
  describe(`a refused edit, through ${door}`, () => {
    beforeEach(() => {
      vi.useFakeTimers()
      setupDOM()
      throwing('write_overseer_values', refusal)
      return () => vi.useRealTimers()
    })

    it('puts back what the field held and says why beside it', async () => {
      render({ value: { Integer: 5 }, suffix: { String: ' kg' } })
      await edit('abc')
      expect(field().parameters.value).toEqual({ Integer: 5 })
      expect(shown()).toContain('5')
      expect(shown()).not.toContain('abc')
      expect(said()).toEqual([SAID])
      expect(drawn().nextElementSibling.classList.contains('overseer-refusal')).toBe(true)
    })

    it('is neither sent again as text nor saved', async () => {
      render({ value: { Integer: 5 } })
      await edit('abc')
      await vi.advanceTimersByTimeAsync(5000)
      expect(asked()).toEqual(['write_overseer_values'])
      expect(app.isDocumentModified).toBe(false)
      expect(app._pendingUserEdits.size).toBe(0)
    })

    it('puts a formula back as the formula it was', async () => {
      render({ value: { Formula: '2 + 3' }, _computed_value: { Integer: 5 } })
      await edit('abc')
      expect(field().parameters.value).toEqual({ Formula: '2 + 3' })
      expect(field().parameters._computed_value).toEqual({ Integer: 5 })
    })

    it('stops saying why once another edit is made', async () => {
      render({ value: { Integer: 5 } })
      await edit('abc')
      invoke.mockImplementation(async (cmd) => (cmd === 'write_overseer_values' ? { changes: [], wrote: true, text: 'TEXT 6' } : null))
      await edit('6')
      expect(said()).toEqual([])
      expect(field().parameters.value).toEqual({ Integer: 6 })
    })

    it('is taken back the same where the field has an on change', async () => {
      throwing('run_overseer_event', refusal)
      render({ value: { Integer: 5 } }, [base('change', 'on', {}, [base('inc', 'inc', { path: { String: '../m' } })])])
      await edit('abc')
      await vi.advanceTimersByTimeAsync(5000)
      expect(asked()).toEqual(['run_overseer_event'])
      expect(field().parameters.value).toEqual({ Integer: 5 })
      expect(shown()).not.toContain('abc')
      expect(said()).toEqual([SAID])
    })
  })
}

describe('an edit refused after the field was given something else', () => {
  it('leaves what it was given since', () => {
    setupDOM()
    render({ value: { Integer: 9 } })
    app.takeBackRefused([{ path: 't/n', newValue: 'abc', held: { value: { Integer: 5 } } }], SAID)
    expect(field().parameters.value).toEqual({ Integer: 9 })
  })
})

describe('an edit that failed for another reason', () => {
  it('still goes on from the text', async () => {
    setupDOM()
    throwing('write_overseer_values', () => new Error('the server could not be reached'))
    render({ value: { Integer: 5 } })
    await edit('6')
    expect(asked()).toContain('parse_overseer_content_selective_with_text')
  })
})
