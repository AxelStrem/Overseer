import { describe, it, expect, beforeEach, vi } from 'vitest'

// Hovering a line chart highlights, by default, each plot's point nearest the cursor's x - the
// slice of the chart under it - and with `hover="point"` the one point nearest the cursor. jsdom
// draws nothing, so the mode the configuration names is asked for its points on a chart made
// of the plots' points, one unit of x ten pixels.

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
import { Interaction } from 'chart.js'
import { OverseerApp } from '../src/main.js'
import { loadCharts } from '../src/renderer/charts.js'

beforeAll(() => loadCharts())

const base = (name, node_type) => ({
  name, node_type, parameters: {}, children: [], is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const plot = (name, series, parameters = {}) =>
  Object.assign(base(name, 'plot'), {
    parameters: { label: { String: name }, _computed_series: { String: JSON.stringify(series) }, ...parameters },
  })

const render = (plots, parameters = {}) => {
  drawn.length = 0
  const app = new OverseerApp()
  app.currentDocument = [Object.assign(base('t', 'tab'), {
    children: [Object.assign(base('c', 'chart'), { parameters, children: plots })],
  })]
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  return drawn[drawn.length - 1]
}

// The chart Chart.js would make of a config, as far as an interaction mode reads it.
const chartOf = (config, hidden = []) => {
  const metas = config.data.datasets.map((dataset, index) => ({
    index,
    hidden: hidden.includes(index),
    data: dataset.data.map(p => ({ x: p.x * 10, y: 500 - p.y * 10, skip: false })),
  }))
  return {
    data: config.data,
    getSortedVisibleDatasetMetas: () => metas.filter(m => !m.hidden),
    isPointInArea: () => true,
  }
}

const hover = (config, x, y, hidden) => {
  const { mode, ...options } = config.options.interaction
  const find = Interaction.modes[mode]
  expect(typeof find).toBe('function')
  return find(chartOf(config, hidden), { type: 'mousemove', x: x * 10, y: 500 - y * 10 }, options, false)
    .map(({ datasetIndex, index }) => [datasetIndex, config.data.datasets[datasetIndex].data[index].x])
}

// Two plots of points at their own xs: the 3rd point of one is far from the 3rd of the other.
const often = [[0, 1], [1, 2], [2, 3], [3, 4], [4, 5], [5, 6], [6, 7], [7, 8], [8, 9], [9, 10]]
const seldom = [[0, 20], [9, 21], [18, 22], [27, 23]]

describe('a chart highlights the points under the cursor', () => {
  beforeEach(setupDOM)

  it("takes each plot's point nearest the cursor's x, not the one at the same place in its list", () => {
    const config = render([plot('often', often), plot('seldom', seldom)])
    expect(hover(config, 8.2, 9)).toEqual([[0, 8], [1, 9]])
  })

  it('leaves out a plot whose points do not reach the cursor', () => {
    const config = render([plot('often', often), plot('seldom', seldom)])
    expect(hover(config, 20, 22)).toEqual([[1, 18]])
  })

  it('leaves out a hidden plot and the line fitted to a trend', () => {
    const config = render([plot('often', often), plot('seldom', seldom)], { curve: { String: 'trend' } })
    expect(config.data.datasets).toHaveLength(4)
    expect(hover(config, 8.6, 9)).toEqual([[0, 9], [2, 9]])
    expect(hover(config, 8.6, 9, [0, 1])).toEqual([[2, 9]])
  })

  it('titles a slice by its x when its points share one, and else gives each line its own', () => {
    const config = render([plot('often', often), plot('seldom', seldom)])
    const { title, label } = config.options.plugins.tooltip.callbacks
    const item = (datasetIndex, x, y) =>
      ({ dataset: config.data.datasets[datasetIndex], raw: { x, y }, parsed: { x, y }, formattedValue: String(y) })
    const same = [item(0, 9, 10), item(1, 9, 21)]
    expect(title(same)).toBe('9')
    expect(label.call({ dataPoints: same }, same[1])).toBe('seldom: 21')
    const apart = [item(0, 8, 9), item(1, 9, 21)]
    expect(title(apart)).toBe('')
    expect(label.call({ dataPoints: apart }, apart[0])).toBe('often: 9 (8)')
  })

  it('takes the one nearest point when the chart says hover="point"', () => {
    const config = render([plot('often', often), plot('seldom', seldom)], { hover: { String: 'point' } })
    expect(config.options.interaction).toMatchObject({ mode: 'nearest', axis: 'xy', intersect: false })
  })
})
