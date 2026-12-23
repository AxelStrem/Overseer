import { it, expect, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { gunzipSync } from 'node:zlib'

// A textbox narrowing a project document holding 120 open items, resolved by the real resolver -
// the fixture's filter node put back as the box that has taken its place.
//
// This is the size it exists for. A box that is correct on four rows and slow or wrong on a
// hundred would have missed the point, so the numbers below are measured rather than assumed.

// The items are invented, and the tree is written by src-tauri/tests/it/a_project_of_120_items_for_the_page.rs.
const FIXTURE = 'tests/fixtures/project_120.json.gz'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'

const find = (nodes, name) => {
  for (const node of nodes) {
    if (node.name === name) return node
    const found = find(node.children || [], name)
    if (found) return found
  }
  return null
}

it('narrows 120 items, quickly and without touching the document', () => {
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

  const doc = JSON.parse(gunzipSync(readFileSync(FIXTURE)).toString('utf8'))
  // A fixture written from the template since it changed holds the box already.
  const filter = find(doc, 'filter')
  if (filter) Object.assign(filter, {
    name: 'find',
    node_type: 'textbox',
    parameters: {
      placeholder: { String: 'find' },
      narrows: { String: '/project/Items' },
      by: { String: 'title, handle, Comments' },
      value: { String: '' },
    },
  })
  const app = new OverseerApp()
  app.currentDocument = doc
  app._currentText = 'TEXT'
  app.renderer.renderDocument(doc)

  const items = find(doc, 'Items').children
  expect(items.length, 'the fixture is not the size this is testing').toBe(120)

  // Counted as entries, not as elements: a transparent layout div contributes no path
  // segment, so the row and the div inside it share one path and both get marked.
  const rows = () => {
    const seen = new Map()
    for (const element of document.querySelectorAll('[data-path]')) {
      let path
      try { path = JSON.parse(element.dataset.path) } catch { continue }
      if (path.length !== 3 || path[1] !== 'Items') continue
      const key = element.dataset.path
      seen.set(key, (seen.get(key) ?? true) && !element.classList.contains('filtered-out'))
    }
    return seen
  }
  const hidden = () => [...rows().values()].filter(on => !on).length
  const box = document.querySelector('.textbox-input[placeholder="find"]')
  const type = (what) => {
    box.value = what
    box.dispatchEvent(new Event('input', { bubbles: true }))
  }

  expect(hidden(), 'something was hidden before anything was typed').toBe(0)

  // What it costs to type one character over a hundred and twenty rows. The document-side
  // alternative was a parse and resolve per keystroke, measured at 289ms on a smaller document.
  // The DOM queries the keystroke makes are counted as well as timed: a count is the same on
  // every machine, where jsdom's time on a shared two-core CI runner is not.
  const queried = [Document.prototype, Element.prototype].flatMap((owner) =>
    ['querySelectorAll', 'querySelector'].map((method) => vi.spyOn(owner, method)))
  const started = performance.now()
  type('brace')
  const took = performance.now() - started
  const queries = queried.reduce((sum, spy) => sum + spy.mock.calls.length, 0)
  for (const spy of queried) spy.mockRestore()

  const showing = 120 - hidden()
  const expected = items.filter((entry) => {
    // Wherever the layout puts it, which is not among the entry's own children.
    const field = (name) => {
      const seek = (node) => {
        for (const child of node.children || []) {
          if (child && child.name === name) return child
          const found = seek(child)
          if (found) return found
        }
        return null
      }
      const child = seek(entry)
      const value = child && (child.parameters._computed_value ?? child.parameters.value)
      return value && typeof value === 'object' ? String(Object.values(value)[0]) : ''
    }
    return `${field('title')} ${field('commentary')}`.toLowerCase().includes('brace')
  }).length

  expect(showing, 'the box and the document disagree about what matches').toBe(expected)
  expect(showing).toBeGreaterThan(0)
  expect(showing).toBeLessThan(120)
  // 338ms before the element lookup was gathered once instead of per row, which is what the
  // document-side filter would have cost. What is guarded is that cause, not the time: a
  // return to querying the page for each row makes at least one query per row, however fast
  // the machine. The time is shown, not bounded, because jsdom's speed varies too much between
  // machines for a bound loose enough for CI to still catch anything.
  console.warn(`  one keystroke over 120 rows: ${took.toFixed(0)}ms, ${queries} DOM queries`)
  expect(queries, `a keystroke made ${queries} DOM queries over 120 rows`).toBeLessThan(20)

  // And clearing it brings everything back rather than leaving rows stranded.
  type('')
  expect(hidden()).toBe(0)
// A hundred and twenty rows are slow to draw under jsdom.
}, 60000)
