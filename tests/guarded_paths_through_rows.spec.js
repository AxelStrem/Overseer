import { describe, it, expect } from 'vitest'
import { bootstrapMinimalDom } from './helpers/dom'

// Two cards of the same name, each in a row of its own, each with a guarded count. The page names
// a viewer's value by a path the server reads back on save, to put the authored value in its
// place. A row is an unnamed wrapper, which no path names, so the second card is `card#1` across
// the tab - as the engine and the page's own drawing name it. Numbered inside each row, both were
// `card`, behind an empty step for the row, and the server found nothing there: the viewer's value
// reached the file.

const guarded = (count, edited) => ({
  name: 'count', node_type: 'int', is_hierarchy_transparent: false, children: [],
  parameters: Object.assign(
    { value: { Integer: count }, mutable: { String: 'guarded' } },
    edited ? { value: { Integer: edited }, _guarded_edit: { Boolean: true }, _guarded_original_value: { Integer: count } } : {}
  ),
})

const card = (count, edited) => ({
  name: 'card', node_type: 'div', parameters: {}, is_hierarchy_transparent: true, children: [guarded(count, edited)],
})

const row = (...children) => ({
  name: '', node_type: 'div', parameters: { layout: { String: 'horizontal' } }, is_hierarchy_transparent: true, children,
})

const doc = () => [{
  name: 't', node_type: 'tab', parameters: { mutable: { Boolean: true } }, is_hierarchy_transparent: false,
  children: [row(card(1)), row(card(10, 42))],
}]

const open = async () => {
  const window = bootstrapMinimalDom()
  const { OverseerApp } = await import('../src/main.js')
  const app = new OverseerApp()
  window.app = app
  app._adoptDocumentPreserveRoot(doc())
  return app
}

describe('a guarded value in the second of two same-named nodes, each in a row of its own', () => {
  it('is named for the save as the engine names it', async () => {
    const app = await open()
    expect(app.collectGuardedReverts(app.currentDocument)).toEqual([
      { path: 't/card#1/count', value: { Integer: 10 } },
    ])
  })

  it('is carried across a reload under the same name, and put back on the second one', async () => {
    const app = await open()
    const kept = app.collectViewerValues(app.currentDocument)
    expect(Array.from(kept.keys())).toEqual(['t/card#1/count'])

    const reread = doc()
    reread[0].children[1].children[0].children[0] = guarded(10)
    expect(app.restoreViewerValues(reread, kept)).toBe(1)
    expect(reread[0].children[0].children[0].children[0].parameters.value).toEqual({ Integer: 1 })
    expect(reread[0].children[1].children[0].children[0].parameters.value).toEqual({ Integer: 42 })
  })
})
