import { describe, it, expect, beforeEach, vi } from 'vitest'

// `spacing` on a container is the gap between its children: a number is pixels, a size is as
// written, and `spacing=0` still packs the container tight.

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

const row = (name, spacing) => base(name, 'div', { layout: { String: 'horizontal' }, spacing }, [
  base('a', 'string', { value: { String: 'one' } }),
  base('b', 'string', { value: { String: 'two' } }),
])

const drawn = (name) => document.querySelector(`[data-path='${JSON.stringify(['t', name])}']`)

describe('a container spaces its children as it says', () => {
  beforeEach(() => {
    setupDOM()
    const app = new OverseerApp()
    app.currentDocument = [base('t', 'tab', {}, [
      row('number', { Integer: 10 }),
      row('size', { CssSize: { Pixels: 6 } }),
      row('em', { CssSize: { Em: 1.5 } }),
      row('zero', { Integer: 0 }),
      row('word', { String: 'md' }),
    ])]
    app._currentText = 'TEXT'
    app.renderer.renderDocument(app.currentDocument)
  })

  it('takes a number for a gap in pixels', () => {
    expect(drawn('number').style.gap).toBe('10px')
  })

  it('takes a size as it is written', () => {
    expect(drawn('size').style.gap).toBe('6px')
    expect(drawn('em').style.gap).toBe('1.5em')
  })

  it('packs a container with no spacing tight', () => {
    expect(drawn('zero').style.gap).toBe('0px')
    expect(drawn('zero').dataset.tight).toBe('1')
  })

  it('sets no gap for a word it does not know', () => {
    expect(drawn('word').style.gap).toBe('')
  })
})
