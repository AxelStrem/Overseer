import { describe, it, expect, beforeEach, vi } from 'vitest'

// Two cards of the same name, each in a row of its own. A row is an unnamed wrapper, which no
// address names, so the engine numbers the cards across the tab they share: the second is
// `card#1`, whichever row it sits in. The page used to number them inside each row, so both came
// out as `card`, and pressing the second card's button ran the first card's handler.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <div id="toolbar">
        <button id="open-file-btn"></button>
        <button id="new-file-btn"></button>
      </div>
      <button id="welcome-open-btn"></button>
      <button id="welcome-new-btn"></button>
      <button id="error-back-btn"></button>
      <div id="tab-container"></div>
      <div id="content-display"></div>
      <div id="status-bar">
        <span id="status-message"></span>
        <span id="status-info"></span>
        <span id="file-path"></span>
      </div>
      <div id="welcome-screen" class="screen"></div>
      <div id="editor-screen" class="screen"></div>
      <div id="error-screen" class="screen"></div>
      <div id="error-message"></div>
    </div>
  `
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

import { OverseerApp } from '../src/main.js'

function deepClone(o) { return JSON.parse(JSON.stringify(o)) }

const card = (count) => ({
  name: 'card', node_type: 'div', parameters: {}, is_hierarchy_transparent: true, children: [
    { name: 'count', node_type: 'int', parameters: { value: { Integer: count } }, children: [], is_hierarchy_transparent: false },
    {
      name: 'b', node_type: 'button', parameters: { label: { String: 'Add' } }, is_hierarchy_transparent: false,
      children: [{
        name: 'click', node_type: 'on', parameters: {}, is_hierarchy_transparent: false,
        children: [{ name: 'inc', node_type: 'inc', parameters: { path: { String: '../count' } }, children: [], is_hierarchy_transparent: false }]
      }]
    },
  ]
})

const row = (...children) => ({
  name: '', node_type: 'div', parameters: { layout: { String: 'horizontal' } },
  is_hierarchy_transparent: true, children,
})

function buildDoc() {
  return [{
    name: 't', node_type: 'tab', parameters: { mutable: { Boolean: true } }, is_hierarchy_transparent: false,
    children: [row(card(1)), row(card(2))],
  }]
}

const buttonsNamed = (name) => Array.from(document.querySelectorAll('[data-path]')).filter((el) => {
  try { return JSON.parse(el.dataset.path || '[]').slice(-1)[0] === name } catch { return false }
})

describe('two same-named nodes, each in a row of its own', () => {
  beforeEach(() => setupDOM())

  const open = async () => {
    const { invoke } = await import('@tauri-apps/api/core')
    const events = []
    invoke.mockImplementation((cmd, args) => {
      if (cmd === 'get_next_timer_due_ms' || cmd === 'scheduler_tick') return Promise.resolve(null)
      // Whichever way the press goes - as an instruction, or from the text - it names its node.
      if (args && (args.event_name || args.eventName)) {
        events.push(args.node_path || args.nodePath)
        return Promise.resolve(null)
      }
      if (cmd === 'serialize_overseer_nodes') return Promise.resolve('DOC')
      if (cmd === 'parse_overseer_content' || cmd === 'parse_overseer_content_selective') {
        return Promise.resolve(deepClone(window.app.currentDocument))
      }
      return Promise.resolve(null)
    })
    const app = new OverseerApp()
    app.currentFile = '/documents/test.os'
    app.currentDocument = buildDoc()
    app.renderer.renderDocument(app.currentDocument)
    return { app, events }
  }

  it('the second one is numbered across the rows, as the engine numbers it', async () => {
    await open()
    const paths = buttonsNamed('b').map((el) => JSON.parse(el.dataset.path))
    const unique = Array.from(new Set(paths.map((p) => JSON.stringify(p)))).map((p) => JSON.parse(p))
    expect(unique).toEqual([['t', 'card', 'b'], ['t', 'card#1', 'b']])
  })

  it('a path numbered across the rows finds the second one', async () => {
    const { app } = await open()
    const second = app.currentDocument[0].children[1].children[0]
    expect(app.renderer.findNodeByPath(app.currentDocument, ['t', 'card#1'])).toBe(second)
    expect(app.renderer.findNodeByPath(app.currentDocument, ['t', 'card#1', 'count'])).toBe(second.children[0])
    expect(app.renderer.findNodeByPath(app.currentDocument, ['t', 'card'])).toBe(app.currentDocument[0].children[0].children[0])
  })

  it('pressing the second button names the second one', async () => {
    const { events } = await open()
    const el = buttonsNamed('b').find((e) => JSON.parse(e.dataset.path)[1] === 'card#1')
    expect(el, 'the second button is drawn with the numbered path').toBeTruthy()
    const clickable = el.matches('button') ? el : el.querySelector('button')
    clickable.dispatchEvent(new Event('click', { bubbles: true }))
    await new Promise((r) => setTimeout(r, 50))
    expect(events.length, 'the press reached the backend').toBeGreaterThan(0)
    for (const path of events) {
      const sent = Array.isArray(path) ? path : String(path).split('/')
      expect(sent).toEqual(['t', 'card#1', 'b'])
    }
  })
})
