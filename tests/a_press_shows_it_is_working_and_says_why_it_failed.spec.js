import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A press that takes a while shows it is under way, and one that fails says why, beside what was
// pressed.
//
// A remove on a calorie tracker with months of meals took six to seven seconds, and in all that
// time the button looked exactly as it did before it was pressed. And a press the server could not
// run - an action it did not know yet, say - ended in the console alone: the person saw nothing
// happen at all, however long they waited.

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

const theDocument = () => [base('p', 'tab', { mutable: { Boolean: true } }, [
  base('Meals', 'div', { layout: { String: 'horizontal' } }, [
    base('remove_record', 'button', { label: { String: 'remove' } }, [
      base('click', 'on', {}, [base('remove', 'remove', { path: { String: '..' } })]),
    ]),
  ]),
])]

let app

const render = () => {
  app = new OverseerApp()
  app.currentDocument = theDocument()
  app.currentFile = 'p.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}

const button = () => document.querySelector(`[data-path='${JSON.stringify(['p', 'Meals', 'remove_record'])}']`)
const said = () => [...document.querySelectorAll('.overseer-refusal')].map((n) => n.textContent)
const press = () => app.renderer.emitEvent(app.currentDocument[0].children[0].children[0], button(), 'click')
const written = { text: 'TEXT-2', changes: [], nodes: null, wrote: true, emptied: [] }

// The desktop app hands the error over as serde writes it; the browser's bridge as an Error with
// the server's sentence as its message.
const failures = {
  'the desktop app': () => ({ ValidationError: 'remove.list required' }),
  'the browser': () => new Error('Validation error: remove.list required'),
}

for (const [door, failure] of Object.entries(failures)) {
  describe(`a press that fails, through ${door}`, () => {
    beforeEach(() => {
      setupDOM()
      invoke.mockReset()
      invoke.mockImplementation(async (cmd) => {
        if (cmd === 'run_overseer_event' || cmd === 'execute_overseer_event_with_text') throw failure()
        return null
      })
    })

    it('says why beside what was pressed', async () => {
      render()
      await press().catch(() => {})
      expect(said()).toHaveLength(1)
      expect(said()[0]).toMatch(/could not be done/i)
      expect(said()[0]).toContain('remove.list required')
      expect(button().nextElementSibling.classList.contains('overseer-refusal')).toBe(true)
    })

    it('stops saying it once a press goes through', async () => {
      render()
      await press().catch(() => {})
      invoke.mockImplementation(async (cmd) => (cmd === 'run_overseer_event' ? written : null))
      await press()
      expect(said()).toEqual([])
    })
  })
}

describe('a press that fails with something no person should read', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
  })

  it('says only that it could not be done, without the address or the path', async () => {
    render()
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'run_overseer_event' || cmd === 'execute_overseer_event_with_text') {
        throw new Error('IO error: could not write C:/Users/someone/documents/p.os')
      }
      return null
    })
    await press().catch(() => {})
    expect(said()).toHaveLength(1)
    expect(said()[0]).toMatch(/could not be done/i)
    expect(said()[0]).not.toContain('C:/Users')
  })
})

describe('a press under way', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    vi.useFakeTimers()
  })
  afterEach(() => vi.useRealTimers())

  it('marks what was pressed as working until it has been answered', async () => {
    render()
    let answer
    invoke.mockImplementation((cmd) => cmd === 'run_overseer_event'
      ? new Promise((resolve) => { answer = resolve })
      : Promise.resolve(null))
    const pressed = button()
    const running = press()
    await vi.advanceTimersByTimeAsync(1000)
    expect(pressed.classList.contains('is-working')).toBe(true)
    expect(pressed.getAttribute('aria-busy')).toBe('true')
    answer(written)
    await running
    expect(pressed.classList.contains('is-working')).toBe(false)
    expect(pressed.hasAttribute('aria-busy')).toBe(false)
  })

  it('does not mark a press answered at once, so a quick one does not flicker', async () => {
    render()
    invoke.mockImplementation(async (cmd) => (cmd === 'run_overseer_event' ? written : null))
    const pressed = button()
    await press()
    await vi.advanceTimersByTimeAsync(1000)
    expect(pressed.classList.contains('is-working')).toBe(false)
  })

  it('marks a press waiting behind another as working too', async () => {
    render()
    const answers = []
    invoke.mockImplementation((cmd) => cmd === 'run_overseer_event'
      ? new Promise((resolve) => { answers.push(resolve) })
      : Promise.resolve(null))
    const pressed = button()
    const first = press()
    const second = press()
    await vi.advanceTimersByTimeAsync(1000)
    expect(pressed.classList.contains('is-working')).toBe(true)
    answers[0](written)
    await first
    await vi.advanceTimersByTimeAsync(0)
    expect(pressed.classList.contains('is-working')).toBe(true)
    answers[1](written)
    await second
    expect(pressed.classList.contains('is-working')).toBe(false)
  })
})
