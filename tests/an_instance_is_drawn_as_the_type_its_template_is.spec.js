import { describe, it, expect, vi, beforeEach } from 'vitest'

// The server names an instance's type after its template and says in `_original_type` what the
// template is. A field or a button is drawn by the second: by the first alone it was a div with
// nothing in it.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const instance = (name, template, type, parameters = {}, children = []) =>
  base(name, template, { ...parameters, _original_type: { String: type } }, children)

let app
const draw = (nodes) => {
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
  app = new OverseerApp()
  app.currentDocument = [base('t', 'tab', { mutable: { Boolean: true } }, nodes)]
  app.currentFile = 't.os'
  app.renderer.renderDocument(app.currentDocument)
}
const at = (...path) => document.querySelector(`[data-path='${JSON.stringify(['t', ...path])}']`)

// What is drawn, without what only tells one node from another.
const drawn = (el) => el.outerHTML
  .replace(/ data-(path|uid|node-uid|node-name|name|node-type|type|field-path|source-id)="[^"]*"/g, '')
  .replace(/(plain|made)_/g, '').replace(/ovs?-uid-\w+/g, '')

const FIELDS = [
  ['int', { value: { Integer: 7 }, label: { String: 'L' } }],
  ['float', { value: { Float: 1.5 }, view: { String: 'progress' }, limit: { Integer: 3 } }],
  ['string', { value: { String: 'hello' }, label: { String: 'L' } }],
  ['text', { value: { String: '**bold**' } }],
  ['textbox', { value: { String: 'typed' } }],
  ['enum', { value: { String: 'a' }, vocabulary: { String: 'a,b' } }],
  ['tags', { value: { String: 'a,b' }, vocabulary: { String: 'a,b,c' } }],
  ['bool', { value: { Boolean: true }, label: { String: 'L' } }],
  ['date', { value: { Date: '2026-12-23' } }],
  ['timestamp', { value: { Timestamp: '2026-12-23T10:00:00Z' } }],
  ['checkbox', { value: { Boolean: true } }],
  ['button', { label: { String: 'Go' }, icon: { String: 'star' } }],
]

describe('an instance is drawn as the type its template is', () => {
  beforeEach(() => { document.body.innerHTML = '' })

  for (const [type, parameters] of FIELDS) {
    it(`a template that is a ${type} gives what a plain ${type} is drawn as`, () => {
      draw([base('plain_x', type, parameters), instance('made_x', 'Mine', type, parameters)])
      expect(at('plain_x')).toBeTruthy()
      expect(drawn(at('made_x'))).toBe(drawn(at('plain_x')))
    })
  }

  it('a button template named like an action is still a button', () => {
    draw([instance('go', 'Move', 'button', { label: { String: 'Go' } })])
    expect(document.querySelector('#content-display button').textContent).toContain('Go')
  })

  it('an instance of a div is a div still', () => {
    draw([instance('card', 'Card', 'div', {}, [base('n', 'int', { value: { Integer: 3 } })])])
    expect(at('card').classList.contains('overseer-div')).toBe(true)
    expect(at('card', 'n').textContent).toContain('3')
  })

  it('what is typed in one is written as its type', () => {
    draw([instance('n', 'Num', 'int', { value: { Integer: 7 } })])
    const node = app.currentDocument[0].children[0]
    expect(app.coerceToOverseerValue(node, '12')).toEqual({ Integer: 12 })
    expect(app.coerceToOverseerValue(instance('s', 'Str', 'string'), '')).toEqual({ String: '' })
  })
})
