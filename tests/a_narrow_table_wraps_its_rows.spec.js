import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'

// A table with less room than its columns need wraps each row into lines. jsdom lays nothing out,
// so the width is given here, and what is checked is what the stylesheet is given to work with.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const string = (name, value) => base(name, 'string', { value: { String: value }, label: { String: name } })
const int = (name, value) => base(name, 'int', { value: { Integer: value }, label: { String: name } })

const column = (name, width, more = {}) => ({ name, label: name, width, span: false, ...more })
const MANY = [
  column('handle', '14%'), column('mark#0', '0px', { separator: true, label: '' }), column('title', '42%'),
  column('tags', '8%'), column('points', '3%', { label: 'pts' }), column('status', '32px'),
  column('rated', '96px'), column('note', '', { span: true }),
]
const FEW = [column('handle', '14%'), column('title', '80%'), column('points', '6%', { label: 'pts' })]

let width
let watchers
let app

beforeEach(() => {
  document.body.innerHTML = `<div id="app"><div id="toolbar"></div><div id="tab-container"></div>
    <div id="content-display"></div><div id="status-bar"><span id="status-message"></span>
      <span id="status-info"></span><span id="file-path"></span></div>
    <div id="welcome-screen" class="screen"></div><div id="editor-screen" class="screen"></div>
    <div id="error-screen" class="screen"></div><div id="error-message"></div></div>`
  watchers = []
  vi.stubGlobal('ResizeObserver', class {
    constructor(told) { this.told = told; this.on = new Set(); watchers.push(this) }
    observe(element) { this.on.add(element) }
    unobserve(element) { this.on.delete(element) }
    disconnect() { this.on.clear() }
  })
  vi.stubGlobal('requestAnimationFrame', (run) => { run(); return 0 })
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => width)
})
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

const resize = (to) => {
  width = to
  for (const watcher of [...watchers]) if (watcher.on.size) watcher.told()
}

const open = (columns, params = {}) => {
  const row = (n) => base(`Row__${n}`, 'div', { _effective_layout: { String: 'horizontal' } }, [
    string('handle', `h${n}`), base('', 'mark', { type: { String: 'separator' } }),
    string('title', `title ${n}`), string('tags', 'bug'), int('points', 3),
  ])
  app = new OverseerApp()
  app.currentDocument = [base('t', 'tab', {}, [base('Rows', 'list', {
    view: { String: 'table' }, header: { Boolean: true }, _effective_layout: { String: 'vertical' },
    _columns: { String: JSON.stringify(columns) }, ...params,
  }, [row(1), row(2)])])]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}
const table = () => document.querySelector('.view-table')
const narrow = () => table().classList.contains('table-narrow')
const field = (name, n = 0) => Array.from(table().querySelectorAll('.table-row')[n].children)
  .find((cell) => cell.dataset.path && JSON.parse(cell.dataset.path).slice(-1)[0] === name)

describe('a table with less room than its columns need', () => {
  it('wraps its rows, with the title on a line of its own', () => {
    open(MANY)
    resize(300)
    expect(narrow()).toBe(true)
    expect(field('title').classList.contains('table-wide-cell')).toBe(true)
    expect(field('handle').classList.contains('table-wide-cell')).toBe(false)
  })

  it('names a figure, as no heading stands over it', () => {
    open(MANY)
    resize(300)
    expect(field('points').querySelector('.table-cell-name').textContent).toBe('pts')
    expect(field('tags').querySelector('.table-cell-name')).toBeNull()
  })

  it('stays in columns where there is room', () => {
    open(MANY)
    resize(1200)
    expect(narrow()).toBe(false)
  })

  it('stays in columns on a phone when it has few', () => {
    open(FEW)
    resize(370)
    expect(narrow()).toBe(false)
  })

  it('is left alone while it has no width, on a tab not shown', () => {
    open(MANY)
    resize(0)
    expect(narrow()).toBe(false)
    resize(300)
    resize(0)
    expect(narrow()).toBe(true)
  })

  it('is what it was once there is room again', () => {
    open(MANY)
    resize(1200)
    const before = table().outerHTML
    resize(300)
    expect(table().outerHTML).not.toBe(before)
    resize(1200)
    expect(table().outerHTML).toBe(before)
  })

  it('stays wrapped when columns would only make it too narrow again', () => {
    open(MANY)
    resize(300)
    HTMLElement.prototype.__lookupGetter__('clientWidth')
      .mockImplementation(() => (narrow() ? 800 : 200))
    for (const watcher of [...watchers]) if (watcher.on.size) watcher.told()
    expect(narrow()).toBe(true)
  })

  it('stays wrapped through a repaint', () => {
    open(MANY)
    resize(300)
    app.renderer.rerenderSubtree(app.currentDocument, ['t', 'Rows', 'Row__1', 'points'])
    expect(field('points').querySelectorAll('.table-cell-name')).toHaveLength(1)
    app.renderer.rerenderSubtree(app.currentDocument, ['t', 'Rows'])
    expect(narrow(), 'before its width is measured again').toBe(true)
    expect(field('points').querySelectorAll('.table-cell-name')).toHaveLength(1)
  })

  it('keeps the headings that sort it, which can still be pressed', () => {
    open(MANY, { sortable: { String: 'points' } })
    resize(300)
    const heading = () => table().querySelector('.table-heading.sortable')
    expect(table().querySelector('.table-header').classList.contains('nothing-to-sort')).toBe(false)
    heading().click()
    expect(heading().dataset.sort).not.toBe('none')
  })

  it('has no heading when nothing sorts it', () => {
    open(MANY)
    resize(300)
    expect(table().querySelector('.table-header').classList.contains('nothing-to-sort')).toBe(true)
    const styles = readFileSync('src/styles.css', 'utf8')
    expect(styles).toMatch(/\.table-narrow > \.table-header\.nothing-to-sort \{\s*display: none/)
  })
})
