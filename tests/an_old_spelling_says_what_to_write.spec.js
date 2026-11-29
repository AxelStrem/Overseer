import { describe, it, expect, vi } from 'vitest'

// A spelling the engine still reads for a while is said on the node that writes it, with the one
// to write instead: the resolver leaves it in `_spelling_problem`, on the button or field that
// holds an action written so, and the page draws it as it draws a template that cannot be had.
// The old spelling still does what it did meanwhile.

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

const problem = (text) => ({ _spelling_problem: { String: text } })

function open(doc) {
  setupDOM()
  const app = new OverseerApp()
  app.currentDocument = doc
  app.currentFile = 'page.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return app
}

describe('an old spelling', () => {
  it('is said on the button whose action writes it, and on the field that writes it', () => {
    open([base('t', 'tab', {}, [
      base('stamp', 'button', { label: { String: 'Stamp' },
        ...problem('offsetSeconds= is an old spelling, read for now: write offset') },
        [base('click', 'on', {}, [base('', 'set_now_ts', { path: { String: '../later' } })])]),
      base('wide', 'string', { value: { String: '' }, 'horizontal-size': { String: '10em' },
        ...problem('horizontal-size= is an old spelling, read for now: write width') }),
      base('kept', 'string', { value: { String: '' }, width: { String: '10em' } }),
    ])])
    const lines = [...document.querySelectorAll('.inherit-error')].map((l) => l.textContent)
    // Beside the button, not inside it.
    const stamp = document.querySelector('.inherit-error')
    expect(stamp.closest('button')).toBe(null)
    expect(lines).toEqual([
      'offsetSeconds= is an old spelling, read for now: write offset',
      'horizontal-size= is an old spelling, read for now: write width',
    ])
  })
})
