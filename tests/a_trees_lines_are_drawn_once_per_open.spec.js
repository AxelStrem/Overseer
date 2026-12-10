import { describe, it, expect, beforeEach, vi } from 'vitest'

// Drawing a tree's lines measures the page, and measuring the page while it is being drawn makes
// the browser work out the style of all of it there and then. So an open draws each tree's lines
// once, after the whole document and its filters - and its narrowing boxes, however many, apply
// the filters once between them. A fold or a filter typed afterwards still draws them again.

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
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const text = (name, value) => base(name, 'string', { value: { String: value } })

const task = ([handle, parent], n) => base(`Task__${n + 1}`, 'div', {}, [
  text('handle', handle), text('title', `Title of ${handle}`), text('parent', parent),
])
const TASKS = [['site', ''], ['pages', 'site'], ['about', 'pages'], ['deploy', 'site']]
const box = (name, by) => base(name, 'textbox', { value: { String: '' }, narrows: { String: '/t/Tasks' }, by: { String: by } })
const doc = (boxes) => [base('t', 'tab', { mutable: { Boolean: true } }, [
  ...boxes,
  base('Tasks', 'list', { key: { String: 'handle' }, tree: { String: 'parent' } }, TASKS.map(task)),
  base('Others', 'list', { key: { String: 'handle' }, tree: { String: 'parent' } }, TASKS.map(task)),
])]

let app
let lined
let filtered
const open = (d) => {
  app = new OverseerApp()
  app.currentDocument = d
  app.currentFile = 't.os'
  app._currentText = 'TEXT'
  lined = vi.spyOn(app.renderer, 'paintTreeLines')
  filtered = vi.spyOn(app.renderer, 'applyFilters')
  app.renderer.renderDocument(app.currentDocument)
}
const trees = () => Array.from(document.querySelectorAll('.overseer-list.view-tree'))
const linesOf = (tree) => tree.querySelectorAll(':scope > .tree-row > .tree-lines').length

describe("a tree's lines", () => {
  beforeEach(() => {
    vi.useFakeTimers()
    setupDOM()
    sessionStorage.clear()
    invoke.mockReset()
  })

  it('are drawn once for each tree in an open with no filters', () => {
    open(doc([]))
    expect(lined).toHaveBeenCalledTimes(2)
    for (const tree of trees()) expect(linesOf(tree)).toBe(TASKS.length)
  })

  it('are drawn once for each tree in an open with narrowing boxes, which apply the filters once', () => {
    open(doc([box('find', 'title'), box('id', 'handle'), box('more', 'title')]))
    vi.runAllTimers()
    expect(filtered).toHaveBeenCalledTimes(1)
    expect(lined).toHaveBeenCalledTimes(2)
    for (const tree of trees()) expect(linesOf(tree)).toBe(TASKS.length)
  })

  it('are drawn again when a branch is folded, and when a filter is typed', () => {
    open(doc([box('find', 'title')]))
    lined.mockClear()
    const pages = trees()[0].querySelectorAll(':scope > .tree-row')[1]
    pages.querySelector('.tree-chevron').dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(lined).toHaveBeenCalledTimes(1)

    lined.mockClear()
    const input = document.querySelector('.textbox-input')
    input.value = 'deploy'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    expect(lined).toHaveBeenCalledTimes(2)
  })

  it('are left to a narrowing box drawn after the open, which applies the filters itself', () => {
    open(doc([box('find', 'title')]))
    filtered.mockClear()
    app.renderer.applyFiltersSoon()
    app.renderer.applyFiltersSoon()
    vi.runAllTimers()
    expect(filtered).toHaveBeenCalledTimes(1)
  })
})
