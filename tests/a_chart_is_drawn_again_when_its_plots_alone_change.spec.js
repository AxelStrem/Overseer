import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A chart is drawn from its plots, which are never drawn themselves: when a change moves only a
// plot's figures - a pie's amounts after an entry was added, a line's points within the bounds
// already drawn - the chart is drawn again with them. jsdom draws nothing, so what is handed to
// Chart.js is what is checked.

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

/** Chart.js needs a canvas context jsdom does not provide, so the config is captured instead. */
const drawn = []
vi.mock('chart.js', () => {
  class Chart {
    constructor(canvas, config) {
      drawn.push(config)
      this.config = config
      this.options = config.options
    }
    destroy() {}
    update() {}
    resize() {}
    static register() {}
  }
  const stub = {}
  return {
    Chart,
    CategoryScale: stub, LinearScale: stub, PointElement: stub, LineElement: stub,
    LineController: stub, ArcElement: stub, PieController: stub, DoughnutController: stub,
    BarElement: stub, BarController: stub, Title: stub, Tooltip: stub, Legend: stub,
    Interaction: { modes: {} },
  }
})
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'
import { loadCharts } from '../src/renderer/charts.js'

beforeAll(() => loadCharts())

const base = (name, node_type) => ({
  name, node_type, parameters: {}, children: [], is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const figure = (name, amount) =>
  Object.assign(base(name, 'plot'), {
    parameters: { label: { String: name }, _computed_amount: { Integer: amount } },
  })

const series = (name, points) =>
  Object.assign(base(name, 'plot'), {
    parameters: { label: { String: name }, _computed_series: { String: JSON.stringify(points) } },
  })

let app
const render = (plots, parameters = {}) => {
  drawn.length = 0
  app = new OverseerApp()
  app.currentDocument = [Object.assign(base('t', 'tab'), {
    children: [Object.assign(base('c', 'chart'), { parameters, children: plots })],
  })]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}
const change = (plot, parameters) => {
  const touched = app.applyDocumentChanges(app.currentDocument, [
    { kind: 'parameters', path: [0, 0, plot], address: `t/c/${app.currentDocument[0].children[0].children[plot].name}`, parameters },
  ])
  expect(touched.misfit).toBeUndefined()
  app.renderer.repaintNodes(touched, app.currentDocument)
}
const last = () => drawn[drawn.length - 1]

describe('a chart is drawn again when its plots alone change', () => {
  beforeEach(() => {
    setupDOM()
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('draws a pie again with a slice whose amount moved', () => {
    render([figure('a', 1), figure('b', 1)], { kind: { String: 'pie' } })
    expect(last().data.datasets[0].data).toEqual([1, 1])
    change(0, { label: { String: 'a' }, _computed_amount: { Integer: 2 } })
    expect(last().data.datasets[0].data).toEqual([2, 1])
    expect(document.querySelectorAll('.overseer-chart')).toHaveLength(1)
  })

  it('draws a line again with a point that moved within its bounds', () => {
    render([series('kg', [[1, 80], [2, 81], [3, 79]])])
    const before = drawn.length
    change(0, { label: { String: 'kg' }, _computed_series: { String: JSON.stringify([[1, 80], [2, 80.5], [3, 79]]) } })
    expect(drawn.length).toBeGreaterThan(before)
    const points = last().data.datasets[0].data.map((p) => (typeof p === 'object' ? p.y : p))
    expect(points).toContain(80.5)
  })
})
