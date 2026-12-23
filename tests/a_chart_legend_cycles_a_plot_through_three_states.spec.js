import { describe, it, expect, beforeEach, vi } from 'vitest'

// A click on a plot's entry in a line chart's legend shows its curve without the points, then
// hides it, then shows it all again. jsdom draws nothing, so what is checked is the
// configuration Chart.js is handed and the calls the legend makes on the chart.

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
    static defaults = {
      plugins: { legend: { labels: {
        generateLabels: (chart) => chart.data.datasets.map((d, datasetIndex) => ({ text: d.label, datasetIndex })),
      } } },
    }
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

const plot = (name, series, parameters = {}) =>
  Object.assign(base(name, 'plot'), {
    parameters: {
      label: { String: name },
      _computed_series: { String: JSON.stringify(series) },
      ...parameters,
    },
  })

const climb = [[0, 0], [1, 1], [2, 2], [3, 3], [4, 40], [5, 5], [6, 6], [7, 7], [8, 8]]
const trend = { curve: { String: 'trend' } }

let app
const render = (plots, parameters = {}) => {
  drawn.length = 0
  app.currentDocument = [Object.assign(base('t', 'tab'), {
    children: [Object.assign(base('lines', 'chart'), { parameters, children: plots })],
  })]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return drawn[drawn.length - 1]
}

/** What a legend click does to a chart made of `config`, as Chart.js would take it. */
const chartOf = (config) => {
  const hidden = config.data.datasets.map(d => !!d.hidden)
  const chart = {
    data: config.data,
    isDatasetVisible: (i) => !hidden[i],
    setDatasetVisibility: (i, shown) => { hidden[i] = !shown },
    update: () => {},
  }
  const click = (datasetIndex) => config.options.plugins.legend.onClick(null, { datasetIndex }, { chart })
  return { chart, hidden, click }
}

describe('a chart legend cycles a plot through three states', () => {
  beforeEach(() => {
    setupDOM()
    app = new OverseerApp()
  })

  it('shows the curve without its points, then nothing, then all again', () => {
    const config = render([plot('a', climb), plot('b', climb)], { curve: { String: 'smooth' } })
    const { hidden, click } = chartOf(config)
    const [a, b] = config.data.datasets
    click(1)
    expect([a.pointRadius, b.pointRadius]).toEqual([3, 0])
    expect(b.pointHoverRadius).toBe(0)
    expect(hidden).toEqual([false, false])
    click(1)
    expect(hidden).toEqual([false, true])
    click(1)
    expect(hidden).toEqual([false, false])
    expect([a.pointRadius, b.pointRadius]).toEqual([3, 3])
    expect(b.pointHoverRadius).toBe(5)
  })

  it('hides the dots of a trend and keeps its fitted line in the middle state', () => {
    const config = render([plot('a', climb)], trend)
    const { hidden, click } = chartOf(config)
    const [dots, line] = config.data.datasets
    click(0)
    expect(dots.pointRadius).toBe(0)
    expect(hidden).toEqual([false, false])
    expect(line.data.length).toBeGreaterThan(0)
    click(0)
    expect(hidden).toEqual([true, true])
    click(0)
    expect(hidden).toEqual([false, false])
    expect(dots.pointRadius).toBe(3)
  })

  it('lists a plot shown by its curve alone with a line where its dot was', () => {
    const config = render([plot('a', climb), plot('b', climb)])
    const { chart, click } = chartOf(config)
    const labels = () => config.options.plugins.legend.labels.generateLabels(chart)
    expect(labels().map(l => l.pointStyle)).toEqual([undefined, undefined])
    click(0)
    expect(labels().map(l => l.pointStyle)).toEqual(['line', undefined])
    click(0)
    expect(labels().map(l => l.pointStyle)).toEqual([undefined, undefined])
  })

  it('skips the middle state of a plot that draws no line', () => {
    const config = render([plot('a', [[0, 5]]), plot('b', climb)])
    const { hidden, click } = chartOf(config)
    click(0)
    expect(hidden).toEqual([true, false])
    expect(config.data.datasets[0].pointRadius).toBe(3)
    click(0)
    expect(hidden).toEqual([false, false])
  })

  it('has a plot as it was left when the chart is drawn anew', () => {
    const first = render([plot('a', climb), plot('b', climb)], trend)
    const { click } = chartOf(first)
    click(0)
    click(2)
    click(2)
    const again = render([plot('a', climb), plot('b', climb)], trend).data.datasets
    expect(again.map(d => !!d.hidden)).toEqual([false, false, true, true])
    expect(again[0].pointRadius).toBe(0)
    expect(again[0].legendState).toBe('curve')
    expect(again[2].legendState).toBe('hidden')
  })
})
