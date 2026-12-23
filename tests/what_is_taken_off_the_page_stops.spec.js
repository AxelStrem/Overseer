import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A field that counts the seconds, and a chart, run for as long as they are on the page. Drawn
// again in place, the old ones went on running for nobody, one more for every repaint, until the
// whole document was drawn again.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { OverseerRenderer } from '../src/renderer.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})
const since = (name) => base(name, 'timestamp', {
  value: { Timestamp: '2026-01-01T00:00:00Z' }, mode: { String: 'elapsed' },
})

let renderer, root
const open = (doc) => {
  document.body.innerHTML = '<div id="pane"><div id="tabs"></div><div id="content"></div></div>'
  root = document.getElementById('pane')
  renderer = new OverseerRenderer({
    app: { currentDocument: doc, currentFile: 't.os', ask: async () => null },
    root, tabs: document.getElementById('tabs'), content: document.getElementById('content'),
  })
  renderer.renderDocument(doc)
}

describe('what is taken off the page', () => {
  beforeEach(() => { vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

  it('leaves one timer for a field drawn again twenty times', () => {
    const doc = [base('t', 'tab', {}, [base('d', 'div', {}, [since('at')])])]
    open(doc)
    const before = vi.getTimerCount()
    expect(renderer._liveIntervals.size).toBe(1)
    for (let i = 0; i < 20; i++) expect(renderer.rerenderSubtree(doc, ['t', 'd'])).toBe(true)
    expect(renderer._liveIntervals.size).toBe(1)
    expect(vi.getTimerCount()).toBe(before)
  })

  it('goes on counting in the field that was drawn last', () => {
    const doc = [base('t', 'tab', {}, [base('d', 'div', {}, [since('at')])])]
    open(doc)
    renderer.rerenderSubtree(doc, ['t', 'd'])
    const shown = () => root.querySelector('[data-path=\'["t","d","at"]\']').textContent
    const was = shown()
    vi.advanceTimersByTime(3000)
    expect(shown()).not.toBe(was)
  })

  it('lets go of a chart and of what watches a size, however deep', () => {
    const doc = [base('t', 'tab', {}, [base('d', 'div', {}, [since('at')])])]
    open(doc)
    const inner = root.querySelector('[data-path=\'["t","d","at"]\']')
    const destroy = vi.fn(), disconnect = vi.fn(), lines = vi.fn()
    inner._chartInstance = { destroy }
    inner._resizeObserver = { disconnect }
    inner._linesObserver = { disconnect: lines }
    renderer.rerenderSubtree(doc, ['t', 'd'])
    for (const gone of [destroy, disconnect, lines]) expect(gone).toHaveBeenCalledTimes(1)
  })

  it('leaves the page no listener of a pane that was closed', () => {
    const live = new Set()
    for (const on of [document, window]) {
      const add = on.addEventListener.bind(on)
      const remove = on.removeEventListener.bind(on)
      vi.spyOn(on, 'addEventListener').mockImplementation((type, what, how) => {
        live.add(what)
        add(type, what, how)
      })
      vi.spyOn(on, 'removeEventListener').mockImplementation((type, what, how) => {
        live.delete(what)
        remove(type, what, how)
      })
    }
    open([base('t', 'tab', {}, [since('at')])])
    renderer.listenForFloats()
    renderer.setPickedCards(root, new Set(['a']))
    expect(live.size).toBeGreaterThan(4)
    renderer.close()
    // What drawing put off for a moment, once, has run.
    vi.advanceTimersByTime(100)
    expect(live.size).toBe(0)
    expect(renderer._liveIntervals.size).toBe(0)
    expect(vi.getTimerCount()).toBe(0)
  })
})
