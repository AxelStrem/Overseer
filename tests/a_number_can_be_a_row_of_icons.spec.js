import { describe, it, expect, beforeEach, vi } from 'vitest'

// `view="icons"` draws an int as a row of icons filled up to its value, and pressing the nth
// writes n. How it is written is an enum's way; what differs is the drawing and the type.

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

const rating = (value, extra = {}, children = []) => ({
  name: 'rating', node_type: 'int', children, is_hierarchy_transparent: false,
  parameters: { value: { Integer: value }, view: { String: 'icons' }, ...extra },
})

const onChange = () => ({
  name: 'change', node_type: 'on', parameters: {}, is_hierarchy_transparent: false,
  children: [{ name: 'set', node_type: 'set', parameters: {}, children: [], is_hierarchy_transparent: false }],
})

const field = () => document.querySelector(`[data-path='${JSON.stringify(['t', 'rating'])}']`)
const icons = () => Array.from(field().querySelectorAll('.number-icon'))
const filled = () => icons().filter((i) => i.classList.contains('filled')).length
const press = (n) => icons()[n - 1].dispatchEvent(new MouseEvent('click', { bubbles: true }))
const held = (app) => app.currentDocument[0].children[0].parameters.value

function render(node, { mutable = true } = {}) {
  const app = new OverseerApp()
  app.currentDocument = [{
    name: 't', node_type: 'tab', parameters: { mutable: { Boolean: mutable } },
    is_hierarchy_transparent: false, children: [node],
  }]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return app
}

describe('a number drawn as icons', () => {
  beforeEach(() => { setupDOM(); invoke.mockReset(); invoke.mockImplementation(async () => null) })

  it('fills five stars up to its value where it says nothing else', () => {
    render(rating(4))
    expect(icons()).toHaveLength(5)
    expect(filled()).toBe(4)
    expect(icons()[0].querySelector('.icon').dataset.icon).toBe('star-filled')
    expect(field().querySelector('.field-value').classList.contains('icons-figure')).toBe(true)
  })

  it('takes its icon, how many there are and their colour from the field', () => {
    render(rating(2, { icon: { String: 'heart' }, limit: { Integer: 3 }, color: { String: '#ff0000' } }))
    expect(icons()).toHaveLength(3)
    expect(icons()[0].querySelector('.icon').dataset.icon).toBe('heart')
    expect(field().querySelector('.number-icons').style.getPropertyValue('--icons-filled')).toBe('#ff0000')
  })

  it('fills all for a value past the limit, and none for one below the first', () => {
    render(rating(9))
    expect(filled()).toBe(5)
    setupDOM()
    render(rating(0))
    expect(filled()).toBe(0)
  })

  it('writes the number of the icon pressed, as a number', async () => {
    const app = render(rating(4))
    const writes = []
    app.reevaluateDocumentSelective = vi.fn(async (paths, changes) => { writes.push(changes) })
    press(5)
    await vi.waitFor(() => expect(writes).toHaveLength(1))
    expect(writes[0]).toEqual([{ path: 't/rating', oldValue: 4, newValue: 5 }])
    expect(held(app)).toEqual({ Integer: 5 })
    expect(filled()).toBe(5)
  })

  it('writes nothing when the pressed one is what it holds', () => {
    const app = render(rating(4))
    app.reevaluateDocumentSelective = vi.fn(async () => {})
    press(4)
    expect(app.reevaluateDocumentSelective).not.toHaveBeenCalled()
  })

  it('sends the number with its change handler, as one instruction, when there is a file', async () => {
    const app = render(rating(4, {}, [onChange()]))
    app.currentFile = 'p.os'
    app.reevaluateDocumentSelective = vi.fn(async () => {})
    press(2)
    await vi.waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'run_overseer_event')).toBe(true))
    const [, args] = invoke.mock.calls.find(([cmd]) => cmd === 'run_overseer_event')
    expect(args.writing).toEqual([{ node_path: ['t', 'rating'], value: { Integer: 2 } }])
    expect(app.reevaluateDocumentSelective).not.toHaveBeenCalled()
  })

  it('goes back to what it held when its change handler refuses', async () => {
    const app = render(rating(4, {}, [onChange()]))
    app.currentFile = 'p.os'
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'run_overseer_event') throw { Refused: 'Not now.' }
      return null
    })
    press(2)
    expect(filled()).toBe(2)
    await vi.waitFor(() => expect(filled()).toBe(4))
    expect(held(app)).toEqual({ Integer: 4 })
  })

  it('keeps its presses from the entry it stands in', () => {
    const app = render(rating(4))
    app.reevaluateDocumentSelective = vi.fn(async () => {})
    const heard = vi.fn()
    field().parentElement.addEventListener('click', heard)
    field().parentElement.addEventListener('dblclick', heard)
    press(3)
    icons()[2].dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    expect(heard).not.toHaveBeenCalled()
  })

  it('is drawn with nothing to press where it may not be changed, or is worked out', () => {
    render(rating(4), { mutable: false })
    expect(filled()).toBe(4)
    expect(field().querySelectorAll('button')).toHaveLength(0)
    setupDOM()
    render(rating(0, { value: { Formula: '1 + 2' }, _computed_value: { Integer: 3 } }))
    expect(filled()).toBe(3)
    expect(field().querySelectorAll('button')).toHaveLength(0)
  })

  it('is drawn again when the value changes from elsewhere', () => {
    const app = render(rating(4))
    app.currentDocument[0].children[0] = rating(1)
    app.renderer.rerenderSubtree(app.currentDocument, ['t', 'rating'])
    expect(filled()).toBe(1)
  })
})
