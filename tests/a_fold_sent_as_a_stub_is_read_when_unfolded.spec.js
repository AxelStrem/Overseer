import { describe, it, expect, beforeEach, vi } from 'vitest'

// An open sends a div folded away as a stub: the div with its parameters, and without what it
// holds. Folded, it is drawn as any fold, and nothing is asked. Unfolded, it is read whole from the
// text the page holds and drawn where it stands. A box narrowing a list by a field folded away asks
// once what the stubs hold, and narrows by that.

function setupDOM() {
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
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'
import { wholeTabsIn } from '../src/tab_stubs.js'

const node = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: name === '',
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const text = (name, value) => node(name, 'string', { value: { String: value } })
const fold = { foldable: { Boolean: true }, folded: { Boolean: true }, label: { String: 'Talk' } }
// As the server sends one: a node with nothing under it says nothing of its children.
const stubbedTalk = () => {
  const stub = node('Talk', 'div', { ...fold, _stub: { Boolean: true } })
  delete stub.children
  return stub
}
const wholeTalk = (said) => node('Talk', 'div', { ...fold }, [
  node('Comments', 'list', {}, said.map((body, i) => node(`Comment__${i + 1}`, 'div', {}, [text('body', body)]))),
])
const item = (n, handle) => node(`Item__${n}`, 'div', {}, [text('handle', handle), stubbedTalk()])

const theDocument = () => [node('project', 'tab', { mutable: { Boolean: true } }, [
  node('find', 'textbox', {
    value: { String: '' }, narrows: { String: '/project/Items' }, by: { String: 'handle, Comments' },
  }),
  node('Items', 'list', { key: { String: 'handle' } }, [item(1, 'one'), item(2, 'two')]),
])]

let app
const settle = () => new Promise((resolve) => setTimeout(resolve, 0))
const values = () => Array.from(document.querySelectorAll('.field-value')).map((e) => e.textContent)
const asked = (command) => invoke.mock.calls.filter(([cmd]) => cmd === command)
const talkOf = (n) => app.currentDocument[0].children[1].children[n].children[1]
const entries = () => Array.from(document.querySelectorAll('[data-path]'))
  .filter((e) => { try { return JSON.parse(e.dataset.path).length === 3 } catch { return false } })
const shown = () => [...new Set(entries().filter((e) => !e.classList.contains('filtered-out')).map((e) => JSON.parse(e.dataset.path)[2]))]
const type = (what) => {
  const input = document.querySelector(`[data-path='${JSON.stringify(['project', 'find'])}'] input`)
  input.value = what
  input.dispatchEvent(new Event('input', { bubbles: true }))
}

describe('a fold sent as a stub is read when unfolded', () => {
  beforeEach(() => {
    setupDOM()
    try { sessionStorage.clear() } catch (_) { /* nothing kept */ }
    invoke.mockReset()
    invoke.mockImplementation(async () => null)
    app = new OverseerApp()
    app.currentFile = 'p.os'
    app._currentText = 'TEXT'
    app.currentDocument = theDocument()
    app.renderer.renderDocument(app.currentDocument)
  })

  it('draws a folded stub as a fold, and asks nothing for it', async () => {
    await settle()
    expect(document.querySelector('.tab-reading')).toBeNull()
    expect(asked('read_overseer_tab')).toHaveLength(0)
  })

  it('reads a stub whole when it is unfolded, and draws it in the same node', async () => {
    invoke.mockImplementation(async (cmd, args) =>
      cmd === 'read_overseer_tab' && JSON.stringify(args.tab) === '[0,1,0,1]' ? wholeTalk(['a comment folded away']) : null)
    const stub = talkOf(0)
    app.renderer.setFolded(stub, stub.__overseer_path, false)
    await settle()
    await settle()
    expect(asked('read_overseer_tab')).toHaveLength(1)
    expect(asked('read_overseer_tab')[0][1].shown_version).toBeTruthy()
    expect(talkOf(0)).toBe(stub)
    expect(stub.parameters._stub).toBeUndefined()
    expect(values()).toContain('a comment folded away')
    expect(document.querySelector('.tab-reading')).toBeNull()
    // Held whole now, so a whole answer is asked to keep it so; the other is still a stub.
    expect(wholeTabsIn(app.currentDocument)).toContainEqual([0, 1, 0, 1])
    expect(wholeTabsIn(app.currentDocument)).not.toContainEqual([0, 1, 1, 1])
  })

  it('narrows by a field folded away with what the server says the stubs hold, asked once', async () => {
    invoke.mockImplementation(async (cmd) => cmd === 'read_overseer_stub_texts'
      ? [{ Comments: ['the parser drops a quote'] }, { Comments: ['fixed in the writer'] }]
      : null)
    type('parser')
    // Shown until the server has said.
    expect(shown()).toHaveLength(2)
    await settle()
    await settle()
    const texts = asked('read_overseer_stub_texts')
    expect(texts).toHaveLength(1)
    expect(texts[0][1].stubs).toEqual([[0, 1, 0, 1], [0, 1, 1, 1]])
    expect(texts[0][1].names).toEqual(['Comments'])
    expect(shown()).toHaveLength(1)
    const first = shown()[0]

    // Typed again, it narrows from what it was told, without asking.
    type('writer')
    await settle()
    expect(asked('read_overseer_stub_texts')).toHaveLength(1)
    expect(shown()).toHaveLength(1)
    expect(shown()[0]).not.toBe(first)
  })
})
