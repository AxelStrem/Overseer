import { describe, it, expect, vi } from 'vitest'

// Wherever the page draws by a field of each entry - a board's `by`, a canvas's `x` and `y`, a
// tree's `tree`, a narrowing box's `by` - a lambda reading that one field says the same as its
// name: `by=$(|x| x/stage)` is `by="stage"`. A lambda that works something out names no field to
// write back, so the parameter is taken as unsaid, and the engine's word on it is drawn.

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

const stage = (tag) => base(`Stage__${tag}`, 'div', {}, [base('tag', 'string', { value: { String: tag } })])

const card = (title, held, parent, x, y) => base(title, 'div', {}, [
  base('title', 'string', { value: { String: title } }),
  base('stage', 'enum', { value: { String: held }, vocabulary: { String: '/s/Stages' } }),
  base('parent', 'string', { value: { String: parent } }),
  base('x', 'float', { value: { Float: x }, hidden: { Boolean: true } }),
  base('y', 'float', { value: { Float: y }, hidden: { Boolean: true } }),
])

const cards = () => [card('one', 'ready', '', 10, 20), card('two', 'filed', 'one', 40, 50), card('three', 'ready', 'two', 70, 80)]

/// The same document, each picking parameter as `pick` writes it.
const theDocument = (pick) => [base('s', 'tab', { mutable: { Boolean: true } }, [
  base('Stages', 'list', { key: { String: 'tag' }, hidden: { Boolean: true } }, [stage('filed'), stage('ready')]),
  base('Card', 'div', { hidden: { Boolean: true } }, cards()[0].children),
  base('find', 'textbox', { value: { String: 'two' }, narrows: { String: '/s/Tree' }, by: pick('title') }),
  base('Board', 'list', { entry: { Template: '<Card>' }, key: { String: 'title' }, view: { String: 'board' }, by: pick('stage') }, cards()),
  base('Canvas', 'list', { entry: { Template: '<Card>' }, key: { String: 'title' }, view: { String: 'canvas' }, x: pick('x'), y: pick('y') }, cards()),
  base('Tree', 'list', { entry: { Template: '<Card>' }, key: { String: 'title' }, tree: pick('parent') }, cards()),
])]

const named = (field) => ({ String: field })
const lambda = (field) => ({ Formula: `|x| x/${field}` })

let app
const render = (doc) => {
  setupDOM()
  app = new OverseerApp()
  app.currentDocument = doc
  app.currentFile = 'd.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  // Each render numbers its nodes afresh.
  return document.getElementById('content-display').innerHTML.replace(/uid_[a-z0-9_]+/g, 'uid')
}

const list = (name) => document.querySelector(`.overseer-list[data-path='${JSON.stringify(['s', name])}']`)

describe('a parameter that picks a field of each entry', () => {
  it('draws the same from a lambda reading the field as from its name', () => {
    const byName = render(theDocument(named))
    expect(list('Board').dataset.board).toBe('stage')
    expect(list('Canvas').dataset.canvasX).toBe('x')
    expect(app.renderer.treeOf(app.currentDocument[0].children[5])).toBe('parent')
    expect(app.renderer._narrowings.get(JSON.stringify(['s', 'find'])).by).toEqual(['title'])
    const byLambda = render(theDocument(lambda))
    expect(byLambda).toBe(byName)
  })

  it('reads the field from a lambda whatever its parameter is called, and a path below the entry', () => {
    const r = new OverseerApp().renderer
    expect(r.pickedField(base('l', 'list', { by: { Formula: '|e| e/stage' } }), 'by')).toBe('stage')
    expect(r.pickedField(base('l', 'list', { by: { Formula: '|e| e/meta/stage' } }), 'by')).toBe('meta/stage')
    expect(r.pickedField(base('l', 'list', { by: { String: ' title, handle ' } }), 'by')).toBe('title, handle')
    expect(r.pickedField(base('l', 'list', {}), 'by')).toBe('')
  })

  it('takes a lambda that works something out as unsaid, and draws why', () => {
    const worked = { Formula: '|x| x/x > 3 ? "big" : "small"' }
    expect(new OverseerApp().renderer.pickedField(base('l', 'list', { by: worked }), 'by')).toBe('')
    const doc = theDocument(named)
    const board = doc[0].children[3]
    board.parameters.by = worked
    board.parameters._picker_problem = { String: 'by=: $(|x| x/x > 3 ? "big" : "small") works something out' }
    render(doc)
    expect(list('Board').dataset.board).toBeUndefined()
    expect(list('Board').querySelector('.board-column')).toBe(null)
    const said = [...document.querySelectorAll('.inherit-error')].map((l) => l.textContent)
    expect(said).toEqual(['by=: $(|x| x/x > 3 ? "big" : "small") works something out'])
  })
})
