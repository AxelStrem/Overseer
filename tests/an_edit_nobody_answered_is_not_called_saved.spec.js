import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A value typed while the server cannot be reached is not in the file, and the page says so: the
// field shows what the file has, with why, and what was typed, beside it.
//
// The page used to go on from the document's text, which does not hold the edit. With the server
// back a moment later it saved that and said "All changes saved" over a value the file never got;
// with it still away, the error screen took the place of the whole document.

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
      <div id="welcome-screen" class="screen"></div><div id="editor-screen" class="screen active"></div>
      <div id="error-screen" class="screen"></div><div id="error-message"></div>
    </div>`
}

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const onChange = () => [base('change', 'on', {}, [base('inc', 'inc', { path: { String: '../m' } })])]
const away = () => Object.assign(new Error('the server could not be reached'), { unreached: true })

let app, online, file
const open = (...fields) => {
  setupDOM()
  app = window.app = new OverseerApp()
  app.currentDocument = [base('t', 'tab', { mutable: { Boolean: true } }, fields)]
  app.currentFile = 't.os'
  app._currentText = app._originalText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}
const field = (name) => app.currentDocument[0].children.find((c) => c.name === name)
const drawn = (name) => document.querySelector(`[data-path='${JSON.stringify(['t', name])}']`)
const said = () => [...document.querySelectorAll('.overseer-refusal')].map((n) => n.textContent)
const asked = () => invoke.mock.calls.map(([cmd]) => cmd)
const edit = (name, text) => {
  const value = drawn(name).querySelector('.field-value') || drawn(name)
  const input = document.createElement('input')
  input.value = text
  value.parentNode.insertBefore(input, value.nextSibling)
  return app.renderer.commitEdit({ element: value, node: field(name), oldValue: value.textContent, input, displayBefore: '' })
}

describe('an edit nobody answered', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    online = false
    file = 'TEXT'
    invoke.mockReset()
    invoke.mockImplementation(async (cmd, args) => {
      if (!online) throw away()
      if (cmd === 'save_overseer_file_from_text') file = args.content
      if (cmd === 'load_overseer_file') return file
      return null
    })
  })
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); delete window.app })

  for (const back of [false, true]) {
    it(`goes back to what the file has, with the server ${back ? 'back a moment later' : 'still away'}`, async () => {
      open(base('n', 'int', { value: { Integer: 5 } }))
      await edit('n', '6')
      online = back
      await vi.advanceTimersByTimeAsync(5000)
      expect(field('n').parameters.value).toEqual({ Integer: 5 })
      expect(drawn('n').textContent).toContain('5')
      expect(said()).toEqual(['Not saved: the server could not be reached. You typed: 6'])
      expect(asked(), 'it went on from a text that does not hold the edit').toEqual(['write_overseer_values'])
      expect(document.getElementById('error-screen').classList.contains('active')).toBe(false)
    })
  }

  it('goes back the same where the field has an on change', async () => {
    open(base('n', 'int', { value: { Integer: 5 } }, onChange()))
    await edit('n', '6')
    await vi.advanceTimersByTimeAsync(5000)
    expect(field('n').parameters.value).toEqual({ Integer: 5 })
    expect(said()).toEqual(['Not saved: the server could not be reached. You typed: 6'])
    expect(asked()).toEqual(['run_overseer_event'])
  })

  for (const handled of [false, true]) {
    it(`unticks a box ${handled ? 'with' : 'without'} an on change`, async () => {
      open(base('b', 'bool', { value: { Boolean: false } }, handled ? onChange() : []))
      const box = drawn('b').querySelector('input')
      box.checked = true
      box.dispatchEvent(new Event('change', { bubbles: true }))
      await vi.advanceTimersByTimeAsync(5000)
      expect(field('b').parameters.value).toEqual({ Boolean: false })
      expect(drawn('b').querySelector('input').checked).toBe(false)
      expect(said()).toEqual(['Not saved: the server could not be reached'])
    })

    it(`puts back a picked value ${handled ? 'with' : 'without'} an on change`, async () => {
      open(base('s', 'enum', { value: { String: 'one' }, values: { String: 'one, two' } }, handled ? onChange() : []))
      await app.renderer.writeEnumValue(field('s'), ['t', 's'], 'one', 'two')
      await vi.advanceTimersByTimeAsync(5000)
      expect(field('s').parameters.value).toEqual({ String: 'one' })
      expect(said()).toEqual(['Not saved: the server could not be reached'])
      expect(asked()).toHaveLength(1)
    })

    it(`opens a text again as it was typed, ${handled ? 'with' : 'without'} an on change`, async () => {
      open(base('w', 'text', { value: { String: 'was' } }, handled ? onChange() : []))
      const value = drawn('w').querySelector('.field-value') || drawn('w')
      await app.renderer.writeMarkdownText(value, field('w'), 'a long comment')
      await vi.advanceTimersByTimeAsync(5000)
      expect(field('w').parameters.value).toEqual({ String: 'was' })
      expect(document.querySelector('textarea.markdown-editor').value).toBe('a long comment')
      expect(said().join()).toContain('could not be')
      expect(said().join()).toContain('The text is kept here.')
    })
  }

  it('says when it is a session that is over, and keeps the edit for after signing in', async () => {
    open(base('n', 'int', { value: { Integer: 5 } }))
    invoke.mockImplementation(async () => { throw Object.assign(new Error('sign in'), { signedOut: true }) })
    const value = drawn('n').querySelector('.field-value')
    const { input, finish } = app.renderer.makeFieldEditable(value, field('n'))
    input.value = '6'
    input.dispatchEvent(new Event('input'))
    await finish()
    expect(said()).toEqual(['Not saved: you are signed out. You typed: 6'])
    expect(JSON.parse(sessionStorage.getItem('overseer.draft:t.os')).text).toBe('6')
    sessionStorage.clear()
  })

  it('puts a card dragged on a canvas back where the document has it', async () => {
    const card = (n, x) => base(`Card__${n}`, 'Card', {}, [
      base('x', 'float', { value: { Float: x } }), base('y', 'float', { value: { Float: 0 } })])
    open(base('Notes', 'list', { view: { String: 'canvas' }, x: { String: 'x' }, y: { String: 'y' } }, [card(1, 40)]))
    const drawnCard = drawn('Notes').querySelector('[data-path*="Card__1"]')
    expect(drawnCard.style.left).toBe('40px')
    drawnCard.style.left = '300px'
    await app.renderer.writeByInstruction(drawnCard, 'set_overseer_entry_fields', {})
    expect(drawnCard.style.left).toBe('40px')
    expect(said()).toEqual(['This could not be done: the server could not be reached'])
  })

  it('leaves the document on the page when a save fails, and tries it again', async () => {
    open(base('n', 'int', { value: { Integer: 5 } }))
    app.markDocumentModified(true)
    await vi.advanceTimersByTimeAsync(100)
    expect(document.getElementById('error-screen').classList.contains('active')).toBe(false)
    expect(document.getElementById('status-message').textContent).toBe('Failed to save file')
    online = true
    await vi.advanceTimersByTimeAsync(6000)
    expect(app.isDocumentModified).toBe(false)
  })
})

describe('an answer let go for a newer edit', () => {
  afterEach(() => { vi.useRealTimers(); delete window.app })

  it('is caught up with when the newer edit is refused', async () => {
    vi.useFakeTimers()
    open(base('n', 'int', { value: { Integer: 5 } }), base('m', 'int', { value: { Integer: 1 } }),
      base('twice', 'int', { value: { Formula: 'n * 2' }, _computed_value: { Integer: 10 } }))
    const worked = { version: 'v2', changes: [{
      kind: 'parameters', path: [0, 2], address: ['t', 'twice'],
      parameters: { value: { Formula: 'n * 2' }, _computed_value: { Integer: 12 } },
    }] }
    let first, second, writes = 0
    const caughtUpFrom = []
    invoke.mockReset()
    invoke.mockImplementation((cmd, args) => {
      if (cmd === 'write_overseer_values') {
        writes += 1
        return new Promise((yes, no) => { if (writes === 1) first = yes; else second = no })
      }
      if (cmd === 'catch_up_overseer_document') { caughtUpFrom.push(args.shown_version); return Promise.resolve(worked) }
      return Promise.resolve(null)
    })
    const shownFirst = app.showing().shown_version
    const a = edit('n', '6')
    await vi.advanceTimersByTimeAsync(5)
    const b = edit('m', '2')
    await vi.advanceTimersByTimeAsync(5)
    first({ ...worked, wrote: true })
    await vi.advanceTimersByTimeAsync(5)
    second(Object.assign(new Error('no'), { refused: 'no' }))
    await a
    await b
    await vi.advanceTimersByTimeAsync(3000)
    expect(caughtUpFrom, 'asked against a text the page never showed').toEqual([shownFirst])
    expect(field('twice').parameters._computed_value).toEqual({ Integer: 12 })
    expect(field('m').parameters.value).toEqual({ Integer: 1 })
  })

  it('is not asked for again when the newer edit brought it', async () => {
    vi.useFakeTimers()
    open(base('n', 'int', { value: { Integer: 5 } }), base('m', 'int', { value: { Integer: 1 } }))
    const answers = []
    invoke.mockReset()
    invoke.mockImplementation((cmd) => cmd === 'write_overseer_values'
      ? new Promise((yes) => answers.push(yes)) : Promise.resolve(null))
    const a = edit('n', '6')
    await vi.advanceTimersByTimeAsync(5)
    const b = edit('m', '2')
    await vi.advanceTimersByTimeAsync(5)
    answers[0]({ version: 'v2', changes: [], wrote: true })
    await vi.advanceTimersByTimeAsync(5)
    answers[1]({ version: 'v3', changes: [], wrote: true })
    await a
    await b
    await vi.advanceTimersByTimeAsync(3000)
    expect(asked()).not.toContain('catch_up_overseer_document')
  })

  it('waits while something is being dragged', () => {
    open(base('n', 'int', { value: { Integer: 5 } }))
    expect(app.busyForCatchingUp()).toBe(false)
    for (const drag of ['_entryDrag', '_timelineDrag', '_canvasDrag']) {
      app.renderer[drag] = {}
      expect(app.busyForCatchingUp(), drag).toBe(true)
      app.renderer[drag] = null
    }
  })
})
