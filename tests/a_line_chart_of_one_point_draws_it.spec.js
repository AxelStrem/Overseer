import { describe, it, expect, beforeEach, vi } from 'vitest'

// Ends of an axis that meet - one point, or points sharing an x or a y - are moved apart, so the
// point is drawn inside the chart. jsdom draws nothing, so what is checked is the configuration
// Chart.js is handed.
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
    }
    destroy() {}
    update() {}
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

const DAY = 86400000
const START = Date.UTC(2026, 0, 1)

const plot = (series) =>
  Object.assign(base('a', 'plot'), {
    parameters: { label: { String: 'a' }, _computed_series: { String: JSON.stringify(series) } },
  })

const bounds = (series) => {
  const xs = series.map(p => p[0])
  const ys = series.map(p => p[1])
  return {
    _computed_x_min: { Float: Math.min(...xs) }, _computed_x_max: { Float: Math.max(...xs) },
    _computed_y_min: { Float: Math.min(...ys) }, _computed_y_max: { Float: Math.max(...ys) },
  }
}

const render = (series, parameters = {}) => {
  drawn.length = 0
  const app = new OverseerApp()
  app.currentDocument = [Object.assign(base('t', 'tab'), {
    children: [Object.assign(base('usage', 'chart'), {
      parameters: { ...bounds(series), ...parameters },
      children: [plot(series)],
    })],
  })]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return drawn[drawn.length - 1]
}

describe('a line chart of one point draws it', () => {
  beforeEach(setupDOM)

  it('puts a lone point inside both axes', () => {
    const { options } = render([[START, 2.29]])
    expect(options.scales.x.min).toBeLessThan(START)
    expect(options.scales.x.max).toBeGreaterThan(START)
    expect(START - options.scales.x.min).toBe(options.scales.x.max - START)
    expect(options.scales.y.min).toBeLessThan(2.29)
    expect(options.scales.y.max).toBeGreaterThan(2.29)
  })

  it('keeps the end of an axis the chart states', () => {
    const { options } = render([[START, 2.29]], { 'domain-y-min': { Float: 2.29 } })
    expect(options.scales.y.min).toBe(2.29)
    expect(options.scales.y.max).toBeGreaterThan(2.29)
  })

  it('reads an end of a time axis stated as a date or a timestamp as that time', () => {
    const series = [[START + 10 * DAY, 1], [START + 20 * DAY, 3]]
    const byDate = render(series, { 'domain-x-min': { Date: '2026-01-01' } })
    expect(byDate.options.scales.x.min).toBe(START)
    const byTime = render(series, { 'domain-x-max': { Timestamp: '2026-01-31T00:00:00+00:00' } })
    expect(byTime.options.scales.x.max).toBe(START + 30 * DAY)
  })

  it('widens an even axis of one x around its only rank', () => {
    const { options } = render([[START, 2.29]], { 'x-scale': { String: 'even' } })
    expect(options.scales.x.min).toBeLessThan(0)
    expect(options.scales.x.max).toBeGreaterThan(0)
  })

  it('leaves the bounds of points apart as they are', () => {
    const { options } = render([[START, 1], [START + DAY, 3]])
    expect(options.scales.x.min).toBe(START)
    expect(options.scales.x.max).toBe(START + DAY)
    expect(options.scales.y.min).toBe(1)
    expect(options.scales.y.max).toBe(3)
  })
})
