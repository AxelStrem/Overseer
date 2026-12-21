import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'

// What the page writes goes to the server by an address, and the server finds it in the file as
// the file is then - which may not be what the page shows. While a field is open for editing the
// page does not catch up with writes made elsewhere, so a comment typed on an item while a bot
// filed a new one above it was sent as `Items/Item__2/...`, and `Item__2` was by then the item
// next to it: the text was written over that item's comment, and the one being typed stayed as
// empty as it was opened.
//
// An entry of a keyed list is named by its key on the way out, `Items/[parser]/...`, which is
// the same entry wherever it now stands - and no entry at all when it has gone, so the write is
// refused rather than landing on another. A refused text is not lost: its editor opens again.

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
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const onChange = () => ({
  name: 'change', node_type: 'on', parameters: {}, is_hierarchy_transparent: false,
  children: [{ name: 'set', node_type: 'set', parameters: {}, children: [], is_hierarchy_transparent: false }],
})

const leaf = (name, type, value, more = {}) => ({
  name, node_type: type, parameters: { value, ...more }, children: [], is_hierarchy_transparent: false,
})

/// An item: its key in a row of its own, as a template lays it out, a title, and a comment body
/// that says when it changes - as a tracker's does.
const anItem = (n, handle) => ({
  name: `Item__${n}`, node_type: 'div', parameters: {}, is_hierarchy_transparent: false,
  children: [
    { name: '', node_type: 'div', parameters: {}, is_hierarchy_transparent: true, children: [
      leaf('handle', 'string', { String: handle }),
    ] },
    leaf('title', 'string', { String: `the ${handle} item` }),
    { ...leaf('body', 'text', { String: '' }, { markdown: { Boolean: true } }), children: [onChange()] },
  ],
})

const aTracker = (...handles) => [{
  name: 'project', node_type: 'tab', parameters: { mutable: { Boolean: true } }, is_hierarchy_transparent: false,
  children: [{
    name: 'Items', node_type: 'list', is_hierarchy_transparent: false,
    parameters: { entry: { Template: 'Item' }, key: { String: 'handle' } },
    children: handles.map((h, i) => anItem(i + 1, h)),
  }],
}]

const anAppShowing = (doc) => {
  const app = new OverseerApp()
  window.app = app
  app.currentFile = '/documents/project.os'
  app._currentText = 'TEXT'
  app._originalText = 'TEXT'
  app._adoptDocumentPreserveRoot(doc)
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const drawn = (wanted) => Array.from(document.querySelectorAll('[data-path]')).find((el) => {
  try { return JSON.stringify(JSON.parse(el.dataset.path)) === JSON.stringify(wanted) } catch { return false }
})

const rewriteText = (path, to) => {
  const el = drawn(path)
  const shown = el.matches('.field-value, .text-content') ? el : el.querySelector('.field-value, .text-content')
  shown.dispatchEvent(new window.MouseEvent('dblclick', { bubbles: true }))
  const textarea = document.querySelector('textarea.markdown-editor')
  expect(textarea, 'the editor did not open').toBeTruthy()
  textarea.value = to
  document.querySelector('.markdown-editor-container .save-btn').click()
}

const retype = (path, to) => {
  const el = drawn(path)
  const shown = el.matches('.field-value') ? el : (el.querySelector('.field-value') || el)
  shown.dispatchEvent(new Event('dblclick', { bubbles: true }))
  const input = document.querySelector('input.field-editor, textarea.field-editor')
  expect(input, 'the editor did not open').toBeTruthy()
  input.value = to
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
}

const callsTo = (name) => invoke.mock.calls.filter(([cmd]) => cmd === name)

const settle = async () => {
  for (let i = 0; i < 30; i += 1) await new Promise((r) => setTimeout(r, 0))
}

describe('a write to an entry of a keyed list', () => {
  beforeEach(() => {
    setupDOM()
    invoke.mockReset()
    invoke.mockImplementation((cmd) =>
      cmd === 'write_overseer_values' || cmd === 'run_overseer_event'
        ? Promise.resolve({ text: 'TEXT', changes: [], nodes: null })
        : Promise.resolve(null))
  })
  afterEach(() => { delete window.app })

  it('names the entry by its key, with the change it goes with', async () => {
    anAppShowing(aTracker('editor', 'parser'))
    rewriteText(['project', 'Items', 'Item__2', 'body'], 'a long comment')
    await settle()

    const ran = callsTo('run_overseer_event')
    expect(ran, 'the change was not sent').toHaveLength(1)
    expect(ran[0][1].node_path).toEqual(['project', 'Items', '[parser]', 'body'])
    expect(ran[0][1].writing).toEqual([{ node_path: ['project', 'Items', '[parser]', 'body'], value: { String: 'a long comment' } }])
  })

  it('names the entry by its key in a field edit', async () => {
    anAppShowing(aTracker('editor', 'parser'))
    retype(['project', 'Items', 'Item__2', 'title'], 'a new title')
    await settle()

    const sent = callsTo('write_overseer_values')
    expect(sent, 'the edit did not go as an instruction').toHaveLength(1)
    expect(sent[0][1].values[0].node_path).toEqual(['project', 'Items', '[parser]', 'title'])
  })

  it('escapes what a key holds that an address would read as a step', async () => {
    anAppShowing(aTracker('a/b[1]'))
    rewriteText(['project', 'Items', 'Item__1', 'body'], 'text')
    await settle()

    expect(callsTo('run_overseer_event')[0][1].node_path).toEqual(['project', 'Items', '[a\\/b\\[1\\]]', 'body'])
  })

  it('keeps the place of an entry whose key is the field written', async () => {
    // The page holds the new key by the time the edit is sent, which the file does not.
    anAppShowing(aTracker('editor', 'parser'))
    retype(['project', 'Items', 'Item__2', 'handle'], 'lexer')
    await settle()

    expect(callsTo('write_overseer_values')[0][1].values[0].node_path).toEqual(['project', 'Items', 'Item__2', 'handle'])
  })

  it('keeps the place of an entry whose key another entry shares', async () => {
    anAppShowing(aTracker('parser', 'parser'))
    rewriteText(['project', 'Items', 'Item__2', 'body'], 'text')
    await settle()

    expect(callsTo('run_overseer_event')[0][1].node_path).toEqual(['project', 'Items', 'Item__2', 'body'])
  })

  it('opens the text again when the write is refused', async () => {
    // The item was finished and moved away while the comment was typed: the server finds no
    // entry of that key, and says so.
    invoke.mockImplementation((cmd) => cmd === 'run_overseer_event'
      ? Promise.reject(new Error('Owner node not found at path ["project","Items","[parser]","body"]'))
      : Promise.resolve(null))
    const app = anAppShowing(aTracker('editor', 'parser'))
    rewriteText(['project', 'Items', 'Item__2', 'body'], 'a long comment')
    await settle()

    const textarea = document.querySelector('textarea.markdown-editor')
    expect(textarea, 'the text was not opened again').toBeTruthy()
    expect(textarea.value).toBe('a long comment')
    const editor = textarea.closest('.markdown-editor-container')
    expect(editor.previousElementSibling.style.display, 'the value is shown beside the editor').toBe('none')
    expect(editor.nextElementSibling?.className, 'nothing says why').toBe('overseer-refusal')
    expect(editor.nextElementSibling.textContent).toContain('The text is kept here.')
    expect(app.renderer.getNodeValue(app.currentDocument[0].children[0].children[1].children[2]),
      'the page shows the text as written').toBe('')
  })
})
