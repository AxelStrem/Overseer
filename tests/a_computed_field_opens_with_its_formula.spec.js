import { describe, it, expect, beforeEach, vi } from 'vitest'

// The page is sent a computed value without its formula's text, `{Formula: true}` beside its
// `_computed_value`. Opened to edit, the field asks the server for the text and shows it, once;
// left before the text comes, it writes nothing, so the formula is never written over with an
// empty editor.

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
import { OverseerApp } from '../src/main.js'

const field = (name, type, parameters) => ({
  name, node_type: type, parameters: { mutable: { Boolean: true }, ...parameters },
  is_hierarchy_transparent: false, children: [],
})

const aShop = () => [{
  name: 'shop', node_type: 'tab', parameters: { mutable: { Boolean: true } }, is_hierarchy_transparent: false,
  children: [
    field('price', 'int', { value: 3 }),
    field('total', 'int', { value: { Formula: true }, _computed_value: 6 }),
  ],
}]

const settle = async () => {
  for (let i = 0; i < 20; i += 1) await new Promise((r) => setTimeout(r, 0))
}

const open = (name) => {
  const el = Array.from(document.querySelectorAll('[data-path]')).find((e) => {
    try { return JSON.parse(e.dataset.path || '[]').slice(-1)[0] === name } catch { return false }
  })
  const holder = el.querySelector('.field-value, .text-content') || el
  holder.dispatchEvent(new Event('dblclick', { bubbles: true }))
  const input = document.querySelector('input.field-editor, textarea.field-editor')
  expect(input, 'the editor did not open').toBeTruthy()
  return input
}

const showing = (answer) => {
  const app = new OverseerApp()
  window.app = app
  app.currentFile = '/documents/shop.os'
  app._currentText = 'TEXT'
  app._originalText = 'TEXT'
  app.ask = vi.fn(async (command) => command === 'read_overseer_formula' ? answer : null)
  app._adoptDocumentPreserveRoot(aShop())
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const asked = (app, command) => app.ask.mock.calls.filter(([c]) => c === command)

describe('a computed field sent without its formula', () => {
  beforeEach(() => setupDOM())

  it('draws its computed value', () => {
    showing('price * 2')
    const total = Array.from(document.querySelectorAll('.field-value')).map((e) => e.textContent)
    expect(total).toContain('6')
  })

  it('opens its editor with the formula the server gives, asked for once', async () => {
    const app = showing('price * 2')
    const input = open('total')
    expect(input.readOnly).toBe(true)
    await settle()
    expect(input.value).toBe('$(price * 2)')
    expect(input.readOnly).toBe(false)
    const [[, args]] = asked(app, 'read_overseer_formula')
    expect(args.node_path).toEqual(['shop', 'total'])
    expect(args.path).toBe('/documents/shop.os')

    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    const again = open('total')
    expect(again.value).toBe('$(price * 2)')
    expect(asked(app, 'read_overseer_formula')).toHaveLength(1)
  })

  it('writes nothing when left before the formula comes', async () => {
    let give
    const app = showing(null)
    app.ask = vi.fn((command) => command === 'read_overseer_formula'
      ? new Promise((resolve) => { give = resolve })
      : Promise.resolve(null))
    const input = open('total')
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    input.dispatchEvent(new Event('blur'))
    give('price * 2')
    await settle()
    expect(app.ask.mock.calls.filter(([c]) => c !== 'read_overseer_formula')).toEqual([])
    expect(app.currentDocument[0].children[1].parameters.value).toEqual({ Formula: true })
    expect(document.querySelector('input.field-editor, textarea.field-editor')).toBeNull()
  })

  it('closes its editor when the formula cannot be had', async () => {
    const app = showing(null)
    open('total')
    await settle()
    expect(document.querySelector('input.field-editor, textarea.field-editor')).toBeNull()
    expect(app.ask.mock.calls.filter(([c]) => c !== 'read_overseer_formula')).toEqual([])
  })
})
