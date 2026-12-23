import { beforeEach, describe, expect, it, vi } from 'vitest'

// What draws charts is fetched when a document first draws one. Until it is here the chart's box
// stands empty, and one taken off the page meanwhile is never drawn.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
const library = vi.hoisted(() => {
  const it = { asked: 0, drawn: [], destroyed: 0 }
  it.coming = new Promise((resolve) => { it.come = resolve })
  return it
})
vi.mock('../src/renderer/chart_library.js', async () => {
  library.asked++
  await library.coming
  class Chart {
    constructor(canvas, config) { library.drawn.push({ canvas, config, within: canvas.parentNode }) }
    destroy() { library.destroyed++ }
    resize() {}
    update() {}
  }
  return { Chart }
})
import { OverseerRenderer } from '../src/renderer.js'
import { loadCharts } from '../src/renderer/charts.js'

const node = (name, node_type, parameters = {}, children = []) => ({ name, node_type, parameters, children })
const pie = (name, more = {}) => node(name, 'chart', { kind: { String: 'pie' }, ...more },
  [node('one', 'plot', { _computed_amount: { Float: 3 } })])

describe('a chart drawn before what draws it is here', () => {
  beforeEach(() => { globalThis.ResizeObserver = class { observe() {} disconnect() {} } })

  it('is asked for by the first chart, and is drawn once when it comes', async () => {
    const renderer = new OverseerRenderer()
    expect(library.asked).toBe(0)

    const box = renderer.createChartElement(pie('kept', { 'aspect-ratio': { String: '4:1' } }))
    const dropped = renderer.createChartElement(pie('dropped'))
    const canvas = box.querySelector('canvas')
    expect(library.drawn).toEqual([])
    // Empty, it holds the place in the shape the chart will have.
    expect(Number(canvas.style.aspectRatio)).toBe(4)

    // As the page's cleanup does with whatever chart a box holds.
    dropped._chartInstance.destroy()
    library.come()
    await loadCharts()
    await Promise.resolve()

    expect(library.asked).toBe(1)
    expect(library.drawn.map((d) => d.canvas)).toEqual([canvas])
    // Made off the page, as a chart drawn at once is, and back in its box.
    expect(library.drawn[0].within).not.toBe(box)
    expect(canvas.parentNode).toBe(box)
    box._chartInstance.destroy()
    expect(library.destroyed).toBe(1)

    renderer.createChartElement(pie('later'))
    expect(library.drawn.length).toBe(2)
  })
})
