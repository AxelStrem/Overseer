import { describe, expect, it, vi } from 'vitest'

// What draws charts may not come - offline, or gone from a server newer than the page. The box
// says so, and the next to ask for it tries again.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
vi.mock('../src/renderer/chart_library.js', () => { throw new Error('not there') })
import { OverseerRenderer } from '../src/renderer.js'
import { loadCharts } from '../src/renderer/charts.js'
import { partOnDemand } from '../src/renderer/parts.js'

describe('a part of the page that does not come', () => {
  it('is said in the box of the chart that needed it', async () => {
    const said = []
    const context = vi.spyOn(HTMLCanvasElement.prototype, 'getContext')
      .mockReturnValue({ fillText: (line) => said.push(line) })
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    new OverseerRenderer().createChartElement({
      name: 'c', node_type: 'chart', parameters: { kind: { String: 'pie' } },
      children: [{ name: 'one', node_type: 'plot', parameters: { _computed_amount: { Float: 3 } }, children: [] }],
    })
    await loadCharts().catch(() => {})
    await vi.waitFor(() => expect(said).toEqual(['The chart could not be loaded.', 'Reload the page to see it.']))
    context.mockRestore()
    error.mockRestore()
  })

  it('is asked for once by many, and again after it failed', async () => {
    let asked = 0
    const part = partOnDemand(async () => { if (++asked === 1) throw new Error('offline'); return 'here' })
    await expect(Promise.all([part.load(), part.load()])).rejects.toThrow('offline')
    expect([asked, part.now]).toEqual([1, null])
    expect(await part.load()).toBe('here')
    expect(await part.load()).toBe('here')
    expect([asked, part.now]).toEqual([2, 'here'])
  })
})
