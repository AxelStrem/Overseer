import { describe, it, expect, vi, beforeEach } from 'vitest'

// The server works out each `$(...)` of a link as a formula and sends the text as `_computed_link`.
// The page read the `$(...)` itself, as a path only, up to the first `)`: `$(date_add_days(../picked, 1))`
// came out empty, and the div previewed a day with no key.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerRenderer } from '../src/renderer.js'

const field = (name, node_type, value) => ({
  name, node_type, parameters: { value: { String: value } }, children: [], is_hierarchy_transparent: false,
})
const named = (name, node_type, children, parameters = {}) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
})
const day = (n, date) => named(`Day__${n}`, 'Day', [field('date', 'timestamp', date)])

const LINK = '/t/History[key=$(date_add_days(../picked, 1))]'

function documentWith(workedOut, days) {
  const shown = named('Shown', 'div', [], { link: { String: LINK } })
  if (workedOut !== undefined) shown.parameters._computed_link = { String: workedOut }
  return [named('t', 'tab', [
    named('Day', 'div', [field('date', 'timestamp', '')]),
    named('Selected', 'div', [field('picked', 'timestamp', '2026-10-27'), shown]),
    named('History', 'list', days, { entry: { Template: 'Day' }, key: { String: 'date' } }),
  ])]
}

describe('a link the server worked out', () => {
  const renderer = new OverseerRenderer()
  const follow = (doc) => {
    window.app = { currentDocument: doc }
    const shown = doc[0].children[1].children[1]
    return renderer.resolveLinkTarget(shown.parameters.link, ['t', 'Selected', 'Shown'], renderer.workedOutLink(shown))
  }

  beforeEach(() => { delete window.app })

  it('is followed as the server sent it', () => {
    const doc = documentWith('/t/History[key=2026-10-28]', [day(1, '2026-10-27'), day(2, '2026-10-28')])
    const { targetPath, computedLink } = follow(doc)
    expect(targetPath).toEqual(['t', 'History', 'Day__2'])
    expect(computedLink).toBe('/t/History[key=2026-10-28]')
  })

  it('previews a day no entry holds under the key the server worked out', () => {
    const doc = documentWith('/t/History[key=2026-10-30]', [day(1, '2026-10-27')])
    const { targetNode, phantomMeta } = follow(doc)
    expect(targetNode).toBeNull()
    expect(phantomMeta.keyValue).toBe('2026-10-30')
  })

  it('not sent is read by the page, a formula with brackets inside it whole', () => {
    const doc = documentWith(undefined, [day(1, '2026-10-27')])
    const { computedLink } = follow(doc)
    // The page cannot work out a call, so the key is empty - but the link is not cut at the
    // call's own `)`, leaving `, 1))]` behind as part of the path.
    expect(computedLink).toBe('/t/History[key=]')
  })
})
