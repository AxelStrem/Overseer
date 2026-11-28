import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A chip picker opens inside its field's row, so that it is drawn in the row's theme. A z-index
// only counts within the nearest stacking context, though, and a row that makes one - a worked
// item's turning backdrop isolates its row - held the picker inside it: every row after it was
// drawn over the picker. It is raised to the browser's top layer instead, where nothing on the
// page can be drawn over it, and placed where it would have opened, following its field as the
// page scrolls. jsdom has no popovers, so the browser's part is stood in for.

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
const text = (name, value) => base(name, 'string', { value: { String: value } })

const KINDS = ['alpha', 'beta', 'gamma', 'delta', 'epsilon', 'zeta', 'eta', 'theta', 'iota', 'kappa',
  'lambda', 'mu', 'nu', 'xi', 'omicron']

const theDocument = (kinds) => [base('p', 'tab', { mutable: { Boolean: true } }, [
  base('Kinds', 'list', { key: { String: 'tag' } }, kinds.map((tag) => base(`Kind__${tag}`, 'div', {}, [text('tag', tag)]))),
  base('kinds', 'tags', { value: { String: '' }, vocabulary: { String: '/p/Kinds' } }),
])]

const render = (kinds = KINDS) => {
  const app = new OverseerApp()
  app.currentDocument = theDocument(kinds)
  app.currentFile = 'p.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const open = () => document.querySelector('.tag-add').click()
const picker = () => document.querySelector('.tag-picker')
const held = () => Array.from(document.querySelectorAll('.tags-field .tag-chip:not(.tag-option)')).map(c => c.dataset.tag)

let shown
let at
const rect = () => ({ left: at.left, top: at.top, right: at.left + 100, bottom: at.top + 20, width: 100, height: 20, x: at.left, y: at.top })

describe('a chip picker', () => {
  beforeEach(() => {
    setupDOM()
    shown = []
    at = { left: 40, top: 30 }
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(rect)
  })
  afterEach(() => {
    vi.restoreAllMocks()
    delete HTMLElement.prototype.showPopover
  })

  const withPopovers = () => {
    HTMLElement.prototype.showPopover = function () { shown.push(this) }
  }

  it('is raised to the top layer, where no stacking context of the page holds it', () => {
    withPopovers()
    render()
    open()
    expect(picker().getAttribute('popover')).toBe('manual')
    expect(shown).toEqual([picker()])
  })

  it('stays inside its field, so it is drawn in the field\'s theme', () => {
    withPopovers()
    render()
    open()
    expect(picker().closest('.tags-field')).not.toBeNull()
  })

  it('opens where it would have been drawn, and follows its field as the page scrolls', () => {
    withPopovers()
    render()
    open()
    expect(picker().style.left).toBe('40px')
    expect(picker().style.top).toBe('30px')
    at = { left: 40, top: 10 }
    window.dispatchEvent(new Event('scroll'))
    expect(picker().style.top).toBe('10px')
  })

  it('still picks a chip from the top layer', () => {
    withPopovers()
    render()
    open()
    document.querySelector('.tag-picker .tag-option[data-tag="gamma"]').click()
    expect(picker()).toBeNull()
    expect(held()).toEqual(['gamma'])
  })

  it('opens in the row as before where the browser has no popovers', () => {
    render(KINDS.slice(0, 3))
    open()
    expect(picker()).not.toBeNull()
    expect(picker().hasAttribute('popover')).toBe(false)
    expect(picker().style.top).toBe('')
  })
})
