import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// The document's source, under it: opened and closed by the `source` call and by Ctrl+U, only for
// whoever may read the document's text, read-only for whoever may not write it, and saved onto the
// version it was read at - after which the document above is drawn again from what was written.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <main id="main">
        <div id="tab-container"></div>
        <div id="content-area">
          <div id="welcome-screen" class="screen"></div>
          <div id="editor-screen" class="screen"><div id="content-display"></div></div>
          <div id="error-screen" class="screen"></div><div id="error-message"></div>
        </div>
      </main>
      <div id="status-bar"><span id="status-message"></span><span id="status-info"></span></div>
    </div>`
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'
import { runCall } from '../src/calls.js'

const TEXT = 'tab day (label="Day", mutable=true) {\n    int n = 1\n}\n'

let answers
const answering = (more = {}) => {
  answers = {
    read_overseer_source: { text: TEXT, version: 'v1' },
    write_overseer_source: { version: 'v2' },
    ...more,
  }
  invoke.mockImplementation(async (cmd) => {
    const answer = answers[cmd]
    if (answer instanceof Error) throw answer
    return answer === undefined ? null : answer
  })
}

/** An app with a document open; `source` is what a browser's server says of its text, and
 *  leaving it out is the desktop. */
const anApp = (source) => {
  const app = new OverseerApp()
  app.currentFile = 'day.os'
  app.currentDocument = []
  if (source !== undefined) app.account = { inBrowser: true, source }
  app.loadFile = vi.fn(async () => {})
  return app
}

const panel = () => document.getElementById('source-editor')
const typeInto = (app, text) => {
  const view = app._sourceEditor.view
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } })
}
const press = (key, options = {}) => {
  const target = options.target || document.body
  target.dispatchEvent(new KeyboardEvent('keydown', { key, ctrlKey: true, bubbles: true, cancelable: true, ...options }))
}

describe('the source editor', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    answering()
  })
  afterEach(() => {
    document.body.classList.remove('source-open')
    vi.restoreAllMocks()
  })

  // First: every app made in this file listens on the document, and those after it would open it.
  it('opens with Ctrl+U where the text may be read, and not where it may not', async () => {
    const app = anApp(null)
    press('u')
    await new Promise((r) => setTimeout(r, 0))
    expect(panel()).toBeNull()
    expect(invoke).not.toHaveBeenCalledWith('read_overseer_source', expect.anything())

    app.account.source = 'read'
    await app.toggleSource()
    expect(panel()).not.toBeNull()
  })

  it('is opened under the document by the call, and closed by it again', async () => {
    const app = anApp()
    expect(await runCall({ name: 'source', args: {} }, app)).toEqual({ answer: null, failed: false })
    expect(panel()).not.toBeNull()
    expect(panel().parentElement.id).toBe('main')
    expect(document.body.classList.contains('source-open')).toBe(true)
    expect(app._sourceEditor.text()).toBe(TEXT)
    expect(invoke).toHaveBeenCalledWith('read_overseer_source', { path: 'day.os' })

    await runCall({ name: 'source', args: {} }, app)
    expect(panel()).toBeNull()
    expect(document.body.classList.contains('source-open')).toBe(false)

    await runCall({ name: 'source', args: { open: true } }, app)
    await runCall({ name: 'source', args: { open: true } }, app)
    expect(panel()).not.toBeNull()
  })

  it('is read-only for whoever may read the text and not write it', async () => {
    const app = anApp('read')
    await app.toggleSource(true)
    const editor = app._sourceEditor
    expect(editor.view.state.readOnly).toBe(true)
    expect(editor.saveButton.hidden).toBe(true)
    await editor.save()
    expect(invoke).not.toHaveBeenCalledWith('write_overseer_source', expect.anything())
  })

  it('saves onto the version it read, and draws the document again from what was written', async () => {
    const app = anApp('edit')
    await app.toggleSource(true)
    const changed = TEXT.replace('= 1', '= 2')
    typeInto(app, changed)
    expect(app._sourceEditor.unsaved()).toBe(true)

    press('s', { target: app._sourceEditor.view.contentDOM })
    await vi.waitFor(() => expect(app.loadFile).toHaveBeenCalledWith('day.os'))
    expect(invoke).toHaveBeenCalledWith('write_overseer_source', { path: 'day.os', text: changed, version: 'v1' })
    expect(app._sourceEditor.version).toBe('v2')
    expect(app._sourceEditor.unsaved()).toBe(false)
  })

  it('keeps the text and writes nothing over a document that changed since it was read', async () => {
    const app = anApp('edit')
    await app.toggleSource(true)
    answering({ write_overseer_source: new Error("'day.os' has changed since that version; read it again and write onto what it says now") })
    typeInto(app, 'int n = 3\n')
    await app._sourceEditor.save()
    expect(app.loadFile).not.toHaveBeenCalled()
    expect(app._sourceEditor.text()).toBe('int n = 3\n')
    expect(app._sourceEditor.stale).toBe(true)
    expect(app._sourceEditor.note.textContent).toMatch(/nothing was written/)
  })

  it('says the lines the parser could not read, and keeps the text', async () => {
    const app = anApp('edit')
    await app.toggleSource(true)
    answering({ write_overseer_source: new Error('nothing was written: line 2: could not read `int n = = 1`') })
    typeInto(app, 'tab day {\n    int n = = 1\n}\n')
    await app._sourceEditor.save()
    expect(app._sourceEditor.note.textContent).toContain('line 2')
    expect(app._sourceEditor.unsaved()).toBe(true)
  })

  it('takes in a change to the file quietly, unless it holds text not saved', async () => {
    const app = anApp('edit')
    await app.toggleSource(true)
    answering({ read_overseer_source: { text: 'int n = 5\n', version: 'v3' } })
    app.fileMovedForTheSource('v3')
    await vi.waitFor(() => expect(app._sourceEditor.text()).toBe('int n = 5\n'))

    typeInto(app, 'int n = 6\n')
    answering({ read_overseer_source: { text: 'int n = 7\n', version: 'v4' } })
    app.fileMovedForTheSource('v4')
    await new Promise((r) => setTimeout(r, 0))
    expect(app._sourceEditor.text()).toBe('int n = 6\n')
    expect(app._sourceEditor.note.textContent).toMatch(/reload/i)
  })

  it('asks before closing over text not saved', async () => {
    const app = anApp('edit')
    await app.toggleSource(true)
    typeInto(app, 'int n = 9\n')
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false)
    await app.toggleSource(false)
    expect(confirm).toHaveBeenCalled()
    expect(panel()).not.toBeNull()
    confirm.mockReturnValue(true)
    await app.toggleSource(false)
    expect(panel()).toBeNull()
  })

  it('keeps Ctrl+Z inside it for its own history', async () => {
    const app = anApp('read')
    await app.toggleSource(true)
    const undo = vi.spyOn(app, 'undoLastChange').mockResolvedValue()
    app._sourceEditor.view.contentDOM.focus()
    press('z', { target: app._sourceEditor.view.contentDOM })
    expect(undo).not.toHaveBeenCalled()
  })
})
