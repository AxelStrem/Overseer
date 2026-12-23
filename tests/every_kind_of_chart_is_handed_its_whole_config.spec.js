import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'

// What each kind of chart hands Chart.js - a pie, a doughnut, bars with and without limits, and
// lines - and how the box around it is sized. jsdom draws nothing, so the configuration and the
// chart's element are what is checked.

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

const figure = (name, amount, { colour, limit, suffix } = {}) =>
  Object.assign(base(name, 'plot'), {
    parameters: {
      label: { String: name[0].toUpperCase() + name.slice(1) },
      _computed_amount: { Float: amount },
      ...(colour ? { color: { String: colour } } : {}),
      ...(limit === undefined ? {} : { _computed_limit: { Float: limit } }),
      ...(suffix ? { suffix: { String: suffix } } : {}),
    },
  })

const series = (name, points, colour) =>
  Object.assign(base(name, 'plot'), {
    parameters: {
      label: { String: name },
      _computed_series: { String: JSON.stringify(points) },
      ...(colour ? { color: { String: colour } } : {}),
    },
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
  return drawn[drawn.length - 1]
}
const box = () => document.querySelector('.overseer-chart')

const three = () => [
  figure('rent', 900, { colour: '#aa0000' }),
  figure('food', 300, { colour: '#00aa00' }),
  figure('fun', 100),
]

describe('every kind of chart is handed its whole config', () => {
  beforeEach(() => {
    setupDOM()
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('draws a pie of its plots: amounts, labels and colours, the default for a plot with none', () => {
    const config = render(three(), { kind: { String: 'pie' } })
    expect(config.type).toBe('pie')
    expect(config.data.labels).toEqual(['Rent', 'Food', 'Fun'])
    expect(config.data.datasets).toHaveLength(1)
    expect(config.data.datasets[0].data).toEqual([900, 300, 100])
    expect(config.data.datasets[0].backgroundColor).toEqual(['#aa0000', '#00aa00', '#4A90E2'])
    expect(config.options.plugins.legend.position).toBe('right')
  })

  it('says a slice as its figure and its share of the whole', () => {
    const config = render(three(), { kind: { String: 'pie' } })
    const label = config.options.plugins.tooltip.callbacks.label({ label: 'Rent', parsed: 900 })
    expect(label).toBe('Rent: 900 (69%)')
  })

  it('draws a doughnut the same way, leaving out a slice of nothing', () => {
    const config = render([...three(), figure('none', 0)], { kind: { String: 'doughnut' } })
    expect(config.type).toBe('doughnut')
    expect(config.data.datasets[0].data).toEqual([900, 300, 100])
  })

  it('draws nothing for a pie with no slices', () => {
    expect(render([figure('none', 0)], { kind: { String: 'pie' } })).toBeUndefined()
    expect(box()).not.toBeNull()
  })

  it('keeps a pie and a bar chart on their canvas and box', () => {
    render(three(), { kind: { String: 'bar' } })
    const canvas = box().querySelector('canvas')
    expect(box()._chartInstance).toBeDefined()
    expect(canvas._chartInstance).toBe(box()._chartInstance)
    expect(box()._resizeObserver).toBeUndefined()
  })

  const plotsOf = (kind) => (kind === 'line' ? [series('a', [[1, 2], [2, 5]])] : three())

  it.each(['pie', 'doughnut', 'bar', 'line'])('gives the box of a %s chart its width in percent', (kind) => {
    render(plotsOf(kind), { kind: { String: kind }, width: { CssSize: { Percentage: 50 } } })
    expect(box().style.width).toBe('50%')
    expect(box().classList.contains('sized')).toBe(false)
  })

  it.each(['pie', 'doughnut', 'bar', 'line'])('gives the box of a %s chart that states no width none', (kind) => {
    render(plotsOf(kind), { kind: { String: kind } })
    expect(box().style.width).toBe('')
  })

  // Only a size in pixels is one the box keeps against its row. Any other is the page's to work
  // out, and read as pixels - `1fr` as 1 - it drew the chart at the floor of 50.
  it.each(['pie', 'bar', 'line'])('leaves a width of a %s chart that is not in pixels to the page', (kind) => {
    const sized = (width) => {
      render(plotsOf(kind), { kind: { String: kind }, width })
      expect(box().classList.contains('sized')).toBe(false)
      expect(box().style.flex).toBe('')
      return box()
    }
    const parts = sized({ CssSize: { Fraction: 2 } })
    expect(parts.classList.contains('takes-parts')).toBe(true)
    expect(parts.style.getPropertyValue('--ov-parts')).toBe('2')
    expect(parts.style.width).toBe('')
    expect(sized({ CssSize: { Em: 20 } }).style.width).toBe('20em')
    expect(sized({ String: 'calc(50% - 8px)' }).style.width).toBe('calc(50% - 8px)')
    expect(sized({ CssSize: 'Auto' }).classList.contains('takes-rest')).toBe(true)
    expect(sized({ CssSize: 'FitContent' }).classList.contains('fits-content')).toBe(true)
  })

  it.each(['pie', 'bar', 'line'])('keeps a width of a %s chart in pixels against its row', (kind) => {
    for (const width of [{ CssSize: { Pixels: 260 } }, { Integer: 260 }]) {
      render(plotsOf(kind), { kind: { String: kind }, width })
      expect(box().classList.contains('sized')).toBe(true)
      expect(box().style.width).toBe('260px')
      expect(box().style.flex).toBe('0 0 auto')
    }
  })

  it.each(['pie', 'bar', 'line'])('lets a height of a %s chart in parts fill its share of the column', (kind) => {
    render(plotsOf(kind), { kind: { String: kind }, height: { CssSize: { Fraction: 2 } } })
    expect(box().classList.contains('fills')).toBe(true)
    expect(box().classList.contains('sized')).toBe(false)
    expect(box().classList.contains('takes-height-parts')).toBe(true)
    expect(box().style.getPropertyValue('--ov-height-parts')).toBe('2')
    expect(box().style.height).toBe('')
  })

  it.each(['pie', 'bar', 'line'])('gives a %s chart a height in em as it is written', (kind) => {
    render(plotsOf(kind), { kind: { String: kind }, height: { CssSize: { Em: 10 } } })
    expect(box().classList.contains('sized')).toBe(true)
    expect(box().style.height).toBe('10em')
    expect(box().style.flex).toBe('')
  })

  // Its canvas follows its box, so in a row a chart that says no width has nothing to be as wide as.
  it.each(['pie', 'bar', 'line'])('marks a %s chart that states no width, whatever its height', (kind) => {
    const marked = (sizes) => {
      render(plotsOf(kind), { kind: { String: kind }, ...sizes })
      return box().classList.contains('states-no-width')
    }
    expect(marked({})).toBe(true)
    expect(marked({ height: { CssSize: { Pixels: 150 } } })).toBe(true)
    expect(marked({ height: { CssSize: { Percentage: 100 } } })).toBe(true)
    for (const width of [{ Pixels: 260 }, { Percentage: 50 }, { Fraction: 1 }, 'Auto']) {
      expect(marked({ width: { CssSize: width } })).toBe(false)
    }
  })

  // jsdom lays nothing out, so what the browser is given is what is read here.
  it('has the stylesheet share a row and a column among charts', () => {
    const styles = readFileSync('src/styles.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
    expect(styles).toMatch(/\.overseer-chart\.fills\.takes-height-parts \{\s*min-height: 200px;/)
    expect(styles).toMatch(/\.overseer-chart\.fits-content \{\s*width: auto !important;/)
    expect(styles).toMatch(/\.layout-horizontal > \.overseer-chart\.fits-content \{\s*flex: 1 1 0;/)
    expect(styles).toMatch(/\.layout-horizontal > \.overseer-chart\.takes-rest,/)
    expect(styles).toMatch(/\.layout-horizontal > \.overseer-chart\.states-no-width,/)
  })

  it('draws bars without limits as the figures themselves, on an axis in their unit', () => {
    const config = render(
      [figure('mon', 3, { suffix: ' d' }), figure('tue', 5, { suffix: ' d', colour: '#123456' })],
      { kind: { String: 'bar' } })
    expect(config.type).toBe('bar')
    expect(config.data.labels).toEqual(['Mon', 'Tue'])
    expect(config.data.datasets).toHaveLength(1)
    expect(config.data.datasets[0].data).toEqual([3, 5])
    expect(config.data.datasets[0].backgroundColor).toEqual(['#4A90E2', '#123456'])
    expect(config.options.scales.y.max).toBeUndefined()
    expect(config.options.scales.y.ticks.precision).toBe(0)
    expect(config.options.scales.y.ticks.callback(4)).toBe('4 d')
  })

  it('draws bars with limits as shares, with the limit line and the axis ceiling', () => {
    const config = render([
      figure('salt', 4, { limit: 5, suffix: ' g' }),
      figure('sugar', 60, { limit: 25, suffix: ' g', colour: '#00aa00' }),
    ], { kind: { String: 'bar' } })
    const [bars, line] = config.data.datasets
    expect(bars.data).toEqual([0.8, 2.4])
    expect(bars.backgroundColor).toEqual(['#4A90E2', '#e63e11'])
    expect(line.type).toBe('line')
    expect(line.data).toEqual([1, 1])
    expect(config.options.scales.y.max).toBeCloseTo(2.64)
    expect(config.options.scales.y.ticks.callback(0.5)).toBe('50%')
    const label = config.options.plugins.tooltip.callbacks.label({ label: 'Sugar', dataIndex: 1, parsed: { y: 2.4 } })
    expect(label).toBe('Sugar: 60 g of 25 g (240%)')
  })

  it('draws lines of two plots inside an explicit domain', () => {
    const config = render([
      series('a', [[1, 10], [2, 20]], '#aa0000'),
      series('b', [[1, 5], [3, 15]]),
    ], {
      'domain-x-min': { Float: 0 }, 'domain-x-max': { Float: 4 },
      'domain-y-min': { Float: -5 }, 'domain-y-max': { Float: 30 },
    })
    expect(config.type).toBe('line')
    expect(config.data.datasets.map(d => d.label)).toEqual(['a', 'b'])
    expect(config.data.datasets[0].data).toEqual([{ x: 1, y: 10 }, { x: 2, y: 20 }])
    expect(config.data.datasets[1].data).toEqual([{ x: 1, y: 5 }, { x: 3, y: 15 }])
    expect(config.data.datasets[0].borderColor).toBe('#aa0000')
    expect(config.data.datasets[0].backgroundColor).toBe('#aa000020')
    expect(config.data.datasets[1].borderColor).toBe('#4A90E2')
    const { x, y } = config.options.scales
    expect([x.min, x.max, y.min, y.max]).toEqual([0, 4, -5, 30])
    expect(x.ticks.callback(2)).toBe(2)
  })

  it('takes the bounds the resolver worked out where the chart gives none', () => {
    const config = render([series('a', [[1, 10], [2, 20]])], {
      _computed_x_min: { Float: 1 }, _computed_x_max: { Float: 2 },
      _computed_y_min: { Float: 0 }, _computed_y_max: { Float: 25 },
    })
    const { x, y } = config.options.scales
    expect([x.min, x.max, y.min, y.max]).toEqual([1, 2, 0, 25])
  })

  it('leaves an axis to fit itself when only one of its bounds is known', () => {
    const config = render([series('a', [[1, 10], [2, 20]])], { _computed_y_max: { Float: 25 } })
    expect(config.options.scales.y.min).toBeUndefined()
    expect(config.options.scales.y.max).toBeUndefined()
  })

  it('says on its canvas that a line chart has no points yet', () => {
    const said = []
    const context = { fillText: (text) => said.push(text) }
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context)
    try {
      expect(render([series('a', [])])).toBeUndefined()
    } finally {
      vi.restoreAllMocks()
    }
    expect(box()).not.toBeNull()
    expect(said[0]).toBe('Chart: c')
  })

  it('animates a line chart the first time it is drawn, and not again', () => {
    render([series('a', [[1, 10], [2, 20]])])
    expect(drawn[0].options.animation).toBeUndefined()
    drawn.length = 0
    app.renderer.renderDocument(app.currentDocument)
    expect(drawn[0].options.animation).toBe(false)
  })

  it('keeps a line chart and the watcher that themes it on its box', () => {
    render([series('a', [[1, 10], [2, 20]])], { 'background-color': { String: '#101010' } })
    expect(box()._chartInstance.config).toBe(drawn[0])
    expect(box()._resizeObserver).toBeDefined()
    expect(box().style.backgroundColor).toBe('rgb(16, 16, 16)')
  })

  // Chart.js sizes a chart with its box. A second hand on the size, from inside a watcher's own
  // callback, moves the box being watched, and the browser reports a loop.
  it('takes the theme once a line chart is in the page, and leaves its size to Chart.js', () => {
    const watchers = []
    vi.stubGlobal('ResizeObserver', class {
      constructor(callback) { this.callback = callback; watchers.push(this) }
      observe(element) { this.watched = element }
      disconnect() { this.watched = null }
    })
    render([series('a', [[1, 10], [2, 20]])], { width: { CssSize: { Pixels: 300 } } })
    const watcher = watchers.find((w) => w.watched === box())
    const chart = box()._chartInstance
    const resize = vi.spyOn(chart, 'resize')
    const canvas = box().querySelector('canvas')
    canvas.style.width = '290px'
    canvas.style.height = '145px'
    box().style.setProperty('--ov-muted', '#123456')

    watcher.callback()

    expect(chart.options.scales.x.ticks.color).toBe('#123456')
    expect(resize).not.toHaveBeenCalled()
    expect([canvas.style.width, canvas.style.height]).toEqual(['290px', '145px'])
    expect(watcher.watched).toBeNull()
  })

  it('keeps a width given in pixels', () => {
    render([series('a', [[1, 10], [2, 20]])], { width: { CssSize: { Pixels: 260 } } })
    expect(box().classList.contains('sized')).toBe(true)
    expect(box().style.width).toBe('260px')
    expect(box().querySelector('canvas').style.width).toBe('260px')
  })

  it('lets a height in percent fill what the chart stands in', () => {
    render(three(), { kind: { String: 'pie' }, height: { CssSize: { Percentage: 50 } } })
    expect(box().classList.contains('fills')).toBe(true)
    expect(box().classList.contains('sized')).toBe(false)
  })

  it('makes a chart sized by nothing as tall as half its width, and an aspect ratio say otherwise', () => {
    render(three(), { kind: { String: 'pie' } })
    const plain = box().querySelector('canvas')
    expect(parseInt(plain.style.height)).toBe(Math.max(200, Math.round(parseInt(plain.style.width) * 0.5)))
    render(three(), { kind: { String: 'pie' }, width: { CssSize: { Pixels: 300 } }, 'aspect-ratio': { String: '3:1' } })
    expect(box().querySelector('canvas').style.height).toBe('100px')
  })

  // The stylesheet and Chart.js each size the canvas after the box is made, so both are told.
  const kinds = {
    pie: () => [three(), { kind: { String: 'pie' } }],
    bar: () => [three(), { kind: { String: 'bar' } }],
    line: () => [[series('a', [[1, 10], [2, 20]])], {}],
  }
  for (const [kind, chart] of Object.entries(kinds)) {
    it(`gives a ${kind} chart's aspect ratio to the page and to Chart.js, unless it states a height`, () => {
      const [plots, parameters] = chart()
      const drawnWith = (more) => {
        drawn.length = 0
        render(plots, { ...parameters, ...more })
        const { maintainAspectRatio, aspectRatio } = drawn[0].options
        return [box().querySelector('canvas').style.aspectRatio, maintainAspectRatio, aspectRatio]
      }
      const ratio = { 'aspect-ratio': { String: '4:1' } }
      expect(drawnWith(ratio)).toEqual(['4 / 1', true, 4])
      expect(drawnWith({ ...ratio, width: { CssSize: { Pixels: 300 } } })).toEqual(['4 / 1', true, 4])
      expect(drawnWith({})).toEqual(['', false, undefined])
      expect(drawnWith({ ...ratio, height: { CssSize: { Pixels: 200 } } })).toEqual(['', false, undefined])
      expect(drawnWith({ ...ratio, height: { CssSize: { Percentage: 50 } } })).toEqual(['', false, undefined])
    })
  }
})
