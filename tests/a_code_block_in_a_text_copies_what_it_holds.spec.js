import { describe, it, expect, vi, afterEach } from 'vitest'

// A fenced code block in a drawn markdown text has a copy button in its corner: a click puts the
// block's text on the clipboard and says so, and neither it nor a double-click on it edits the
// text. Inline code has none.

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
import { copyText } from '../src/clipboard.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

let statuses
const draw = (body) => {
  setupDOM()
  const app = new OverseerApp()
  window.app = app
  statuses = []
  app.setStatus = (message, _, kind) => statuses.push([message, kind])
  app.markDocumentModified = () => {}
  app.reevaluateDocumentSelective = () => {}
  const params = { value: { String: body }, mutable: { Boolean: true } }
  app.currentDocument = [base('t', 'tab', {}, [base('body', 'text', params)])]
  app.currentFile = 'notes/t.os'
  app.renderer.renderDocument(app.currentDocument)
  return app
}
const settle = () => new Promise((r) => setTimeout(r, 20))
const fire = (el, type) => el.dispatchEvent(new window.MouseEvent(type, { bubbles: true, cancelable: true }))
const withClipboard = () => {
  const written = []
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true, value: { writeText: vi.fn(async (t) => { written.push(t) }) },
  })
  return written
}

afterEach(() => {
  delete navigator.clipboard
  delete document.execCommand
})

const TEXT = 'Run this:\n\n```bash\ncd /code/overseer && cargo test\n```\n\nThen `inline` code.'

describe('a code block in a text', () => {
  it('has one copy button, and inline code has none', () => {
    draw(TEXT)
    const buttons = document.querySelectorAll('.text-content .ov-copy')
    expect(buttons.length).toBe(1)
    expect(buttons[0].parentElement.querySelector('pre code').textContent).toContain('cargo test')
    expect(document.querySelector('.text-content p code').parentElement.querySelector('.ov-copy')).toBeNull()
  })

  it('copies what the block holds on a click, says so, and does not start editing', async () => {
    const written = withClipboard()
    draw(TEXT)
    fire(document.querySelector('.ov-copy'), 'click')
    await settle()
    expect(written).toEqual(['cd /code/overseer && cargo test'])
    expect(statuses).toContainEqual(['Copied.', 'info'])
    expect(document.querySelector('.text-content textarea')).toBeNull()
  })

  it('does not open the editor on a double-click on its button', async () => {
    withClipboard()
    draw(TEXT)
    fire(document.querySelector('.ov-copy'), 'dblclick')
    await settle()
    expect(document.querySelector('.text-content .ov-copy')).not.toBeNull()
    expect(document.querySelector('textarea')).toBeNull()
  })

  it('gets one button again when the text is drawn again', () => {
    const app = draw(TEXT)
    const value = document.querySelector('.text-content')
    app.renderer.wakeControls(value, app.currentDocument[0].children[0])
    expect(value.querySelectorAll('.ov-copy').length).toBe(1)
  })
})

describe('copying text', () => {
  it('goes through a hidden text area where the clipboard API is missing', async () => {
    delete navigator.clipboard
    let selected = null
    document.execCommand = vi.fn((command) => {
      selected = document.activeElement && document.activeElement.value
      return command === 'copy'
    })
    await copyText('ls -la')
    expect(document.execCommand).toHaveBeenCalledWith('copy')
    expect(selected).toBe('ls -la')
    expect(document.querySelector('textarea')).toBeNull()
  })

  it('fails when neither way copies', async () => {
    delete navigator.clipboard
    document.execCommand = vi.fn(() => false)
    await expect(copyText('x')).rejects.toThrow()
  })
})
