import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'
import { drawCost, drawTimed } from '../src/profile.js'

// The drawing profile behind `localStorage.overseerProfile` adds up each node's own time under
// its kind, the time of the nodes drawn inside it taken off, so that a list holding a hundred
// fields is not charged for them.

describe('the drawing profile', () => {
  let clock = 0
  beforeEach(() => {
    clock = 0
    drawCost.reset()
    vi.spyOn(performance, 'now').mockImplementation(() => clock)
  })
  afterEach(() => vi.restoreAllMocks())

  it('charges a node only its own time, and its children theirs', () => {
    drawTimed('list', () => {
      clock += 2
      drawTimed('enum', () => { clock += 5; return true })
      drawTimed('enum', () => { clock += 3; return true })
      clock += 1
      return true
    })
    const table = drawCost.table()
    expect(table).toEqual([
      { kind: 'enum', count: 2, self: 8 },
      { kind: 'list', count: 1, self: 3 },
    ])
  })

  it('keeps a node that was not drawn apart from those that were', () => {
    drawTimed('context theme', () => { clock += 1; return false })
    expect(drawCost.table()).toEqual([{ kind: 'context theme (not drawn)', count: 1, self: 1 }])
  })

  it('counts a node whose drawing threw', () => {
    expect(() => drawTimed('div', () => { clock += 4; throw new Error('broken') })).toThrow('broken')
    expect(drawCost.table()).toEqual([{ kind: 'div (not drawn)', count: 1, self: 4 }])
    expect(drawCost.open).toEqual([])
  })
})
