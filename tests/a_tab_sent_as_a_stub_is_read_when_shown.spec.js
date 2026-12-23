import { describe, it, expect, beforeEach, vi } from 'vitest'

// An open sends the tabs a page is not showing as stubs: the tab with its parameters, and without
// what it holds. Shown, a stub is read whole from the text the page holds and drawn in its place.
// Changes inside a stub are let go - it is read as it then stands - and a list in one that a
// vocabulary names comes as its chips' records.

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

const node = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: node_type === 'tab' && name === '',
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const text = (name, value) => node(name, 'string', { value: { String: value } })
const tab = (label, children = [], extra = {}) => node('', 'tab', { label: { String: label }, ...extra }, children)
const stub = (label, children = []) => tab(label, children, { _stub: { Boolean: true } })
const records = JSON.stringify([{ key: 'done-one', title: 'Done long ago', color: '#abcdef' }])

const theDocument = () => [node('project', 'tab', { label: { String: 'P' } }, [
  tab('Open', [text('first', 'still to do')]),
  stub('Closed', [node('History', 'list', { key: { String: 'handle' }, _parts_vocabulary: { String: records } })]),
])]

const closedWhole = () => tab('Closed', [
  node('History', 'list', { key: { String: 'handle' } }, [
    node('History__1', 'div', {}, [text('handle', 'done-one'), text('title', 'Done long ago')]),
  ]),
  text('note', 'only in Closed'),
])

let app
const press = (label) => Array.from(document.querySelectorAll('.tab-button'))
  .find((b) => b.textContent === label).dispatchEvent(new Event('click', { bubbles: true }))
const settle = () => new Promise((resolve) => setTimeout(resolve, 0))
const values = () => Array.from(document.querySelectorAll('.field-value')).map((e) => e.textContent)

describe('a tab sent as a stub is read when shown', () => {
  beforeEach(async () => {
    // What a test before left waiting - a stub read again after a change - lands before this one.
    await new Promise((resolve) => setTimeout(resolve, 5))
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

  it('draws a stub as its header and a page waiting to be read', () => {
    const headers = Array.from(document.querySelectorAll('.tab-button')).map((b) => b.textContent)
    expect(headers).toContain('Closed')
    expect(document.querySelector('.tab-reading')).not.toBeNull()
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'read_overseer_tab')).toHaveLength(0)
  })

  it('reads a stub whole when it is shown, from the text the page holds, and draws it', async () => {
    invoke.mockImplementation(async (cmd) => cmd === 'read_overseer_tab' ? closedWhole() : null)
    press('Closed')
    await settle()
    await settle()
    const asked = invoke.mock.calls.filter(([cmd]) => cmd === 'read_overseer_tab')
    expect(asked).toHaveLength(1)
    expect(asked[0][1].tab).toEqual([0, 1])
    expect(asked[0][1].shown_version).toBeTruthy()
    expect(app.currentDocument[0].children[1].parameters._stub).toBeUndefined()
    expect(values()).toContain('only in Closed')
    expect(document.querySelector('.tab-reading')).toBeNull()
    // Remembered, for the next open to ask for it whole.
    const kept = JSON.parse(sessionStorage.getItem('overseer.tabs-whole|p.os'))
    expect(Object.values(kept)).toContainEqual([0, 1])
  })

  it('sends the text it holds when the server no longer knows its version', async () => {
    invoke.mockImplementation(async (cmd, args) => cmd === 'read_overseer_tab' && args.content === 'TEXT' ? closedWhole() : null)
    press('Closed')
    await settle()
    await settle()
    expect(values()).toContain('only in Closed')
  })

  it('lets go of a change inside a stub, and keeps a stub one when its own parameters change', () => {
    const touched = app.applyDocumentChanges(app.currentDocument, [
      { kind: 'subtree', path: [0, 1, 0], address: 'project/History', node: closedWhole().children[0] },
      { kind: 'parameters', path: [0, 1], address: 'project', parameters: { label: { String: 'Done' } } },
    ])
    expect(touched.misfit).toBeUndefined()
    const closed = app.currentDocument[0].children[1]
    expect(closed.children[0].children).toHaveLength(0)
    expect(closed.parameters.label).toEqual({ String: 'Done' })
    expect(closed.parameters._stub).toEqual({ Boolean: true })
  })

  it('reads a stub holding chips\' records again after a change it let go of, and draws their chips again', async () => {
    const fresh = JSON.stringify([
      { key: 'done-one', title: 'Done long ago', color: '#abcdef' },
      { key: 'just-done', title: 'Done now', color: '#15803d' },
    ])
    invoke.mockImplementation(async (cmd, args) => (cmd === 'read_overseer_tab' && args.as_stub)
      ? stub('Closed', [node('History', 'list', { key: { String: 'handle' }, _parts_vocabulary: { String: fresh } })])
      : null)
    const redrawn = vi.spyOn(app.renderer, 'redrawChipsOf')
    app.applyDocumentChanges(app.currentDocument, [
      { kind: 'subtree', path: [0, 1, 0], address: 'project/History', node: closedWhole().children[0] },
    ])
    await new Promise((resolve) => setTimeout(resolve, 5))
    const asked = invoke.mock.calls.filter(([cmd]) => cmd === 'read_overseer_tab')
    expect(asked).toHaveLength(1)
    expect(asked[0][1]).toMatchObject({ tab: [0, 1], as_stub: true })
    const closed = app.currentDocument[0].children[1]
    expect(closed.parameters._stub).toEqual({ Boolean: true })
    expect(app.renderer.readVocabulary('project/History').get('just-done')).toMatchObject({ colour: '#15803d' })
    expect(redrawn).toHaveBeenCalledTimes(1)
    expect([...redrawn.mock.calls[0][0]]).toEqual(['just-done'])
  })

  it('asks nothing again for a change let go of under a stub holding no chips\' records', async () => {
    app.currentDocument = [node('project', 'tab', { label: { String: 'P' } }, [
      tab('Open', [text('first', 'still to do')]),
      stub('Notes', []),
    ])]
    app.renderer.renderDocument(app.currentDocument)
    app.applyDocumentChanges(app.currentDocument, [
      { kind: 'subtree', path: [0, 1, 0], address: 'project/note', node: text('note', 'changed') },
    ])
    await new Promise((resolve) => setTimeout(resolve, 5))
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'read_overseer_tab')).toHaveLength(0)
  })

  it('gives the chips of a list in a stub from its records', () => {
    const chips = app.renderer.readVocabulary('project/History')
    expect(chips.get('done-one')).toMatchObject({ name: 'done-one', colour: '#abcdef', hover: 'Done long ago' })
  })

  it('asks an open for the tabs it last showed whole, and a show-more for those it holds', async () => {
    sessionStorage.setItem('overseer.tabs-whole|q.os', JSON.stringify({ '[0]': [0, 1] }))
    invoke.mockImplementation(async (cmd) => (cmd === 'open_overseer_document' ? { nodes: [], version: 'V' } : null))
    await app.loadFile('q.os')
    const opened = invoke.mock.calls.find(([cmd]) => cmd === 'open_overseer_document')
    expect(opened[1].whole_tabs).toEqual([[0, 1]])

    app.currentFile = 'p.os'
    app.currentDocument = theDocument()
    await app.showMoreOf(['project', 'History'])
    const more = invoke.mock.calls.find(([cmd]) => cmd === 'show_more_of_overseer_list')
    expect(more[1].whole_tabs).toEqual([[0], [0, 0]])
  })
})
