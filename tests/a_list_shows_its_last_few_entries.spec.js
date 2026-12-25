import { describe, it, expect, beforeEach, vi } from 'vitest'

// A list that says `show-last=2` shows its last two entries, and a line over them that shows the
// earlier ones and puts them away. Whether they are shown is the viewer's, kept as a fold is.
// Nothing but the page leaves them out, so whatever leads to an earlier entry has to show it.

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

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const base = (name, node_type, parameters = {}, children = [], transparent = false) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: transparent,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

// t / box, Items / [ key, Talk / Comments / [ body ] ]
const comment = (n) => base(`Comment__${n}`, 'div', {}, [
  base('body', 'string', { value: { String: `said ${n}` } }),
])
const item = (n, key, count, params) => base(`Item__${n}`, 'div', {}, [
  base('key', 'string', { value: { String: key }, hidden: { Boolean: true } }),
  base('Comments', 'list', { 'show-last': { Integer: 2 }, ...params },
    Array.from({ length: count }, (_, i) => comment(i + 1))),
])

let app
const open = (count = 4, params = {}, top = []) => {
  app = new OverseerApp()
  app.currentDocument = [base('t', 'tab', { mutable: { Boolean: true } }, [
    ...top,
    base('Items', 'list', { key: { String: 'key' } }, [item(1, 'a', count, params), item(2, 'b', 3, params)]),
  ])]
  app.currentFile = 't.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
}

const items = () => app.currentDocument[0].children.find((c) => c.name === 'Items')
const comments = (n = 0) => items().children[n].children[1]
const element = (n = 1) => document.querySelector(`[data-path='["t","Items","Item__${n}","Comments"]']`)
const shown = (n) => Array.from(element(n).querySelectorAll('.field-value')).map((e) => e.textContent)
const line = (n) => element(n).querySelector(':scope > .overseer-entries-earlier')
const press = (n) => line(n).querySelector('button').click()
const append = (n) => {
  const list = comments()
  const added = comment(n)
  list.children.push(added)
  return app.renderer.repaintEntries(list, { added: [added], dropped: [] })
}

beforeEach(() => {
  sessionStorage.clear()
  setupDOM()
})

describe('a list that shows its last few entries', () => {
  it('shows the last ones in their order, under a line counting the earlier', () => {
    open()
    expect(shown()).toEqual(['said 3', 'said 4'])
    expect(line().textContent).toContain('2 earlier entries')
    expect(element().firstElementChild).toBe(line())
    expect(line(2).textContent).toContain('1 earlier entry')
  })

  it('says nothing when there are no more than that', () => {
    open(2)
    expect(shown()).toEqual(['said 1', 'said 2'])
    expect(line()).toBeNull()
  })

  it('shows them all when asked, that list alone, and puts them away again', () => {
    open()
    press()
    expect(shown()).toEqual(['said 1', 'said 2', 'said 3', 'said 4'])
    expect(shown(2)).toEqual(['said 2', 'said 3'])
    expect(line().querySelector('button').textContent).toBe('hide earlier')
    press()
    expect(shown()).toEqual(['said 3', 'said 4'])
  })

  it('keeps them shown across a reload, with the item when the list is sorted', () => {
    open()
    press()
    setupDOM()
    open()
    expect(shown()).toHaveLength(4)
    items().children.reverse()
    items().children.forEach((entry, i) => { entry.name = `Item__${i + 1}` })
    app.renderer.renderDocument(app.currentDocument)
    expect(shown(2)).toHaveLength(4)
    expect(shown(1)).toHaveLength(2)
  })

  it('keeps what is on the page as an entry is added, until it is drawn again', () => {
    open()
    const before = Array.from(element().children).slice(1)
    expect(append(5)).toBe(true)
    expect(shown()).toEqual(['said 3', 'said 4', 'said 5'])
    expect(Array.from(element().children).slice(1, 3)).toEqual(before)
    expect(line().textContent).toContain('2 earlier entries')
    app.renderer.renderDocument(app.currentDocument)
    expect(shown()).toEqual(['said 4', 'said 5'])
    expect(line().textContent).toContain('3 earlier entries')
  })

  it('brings an earlier one back when one of the last is removed', () => {
    open()
    const [gone] = comments().children.splice(3, 1)
    comments().__entries_changed = { added: [], dropped: [gone] }
    app.renderer.repaintNodes([comments()], app.currentDocument)
    expect(shown()).toEqual(['said 2', 'said 3'])
    expect(line().textContent).toContain('1 earlier entry')
  })

  it('draws nothing again for a change to an entry it keeps out of sight', () => {
    open()
    const whole = vi.spyOn(app.renderer, 'renderDocument')
    const was = element()
    const body = comments().children[0].children[0]
    body.parameters.value = { String: 'said otherwise' }
    app.renderer.repaintNodes([body], app.currentDocument)
    expect(whole).not.toHaveBeenCalled()
    expect(element()).toBe(was)
    press()
    expect(shown()[0]).toBe('said otherwise')
  })

  it('shows an earlier entry something leads to', () => {
    open()
    const at = ['t', 'Items', 'Item__1', 'Comments', 'Comment__1']
    expect(app.renderer.whyNotRevealed(at)).toBeNull()
    expect(app.renderer.revealEntry(at)).toBeNull()
    expect(shown()).toHaveLength(4)
  })

  it('shows an earlier entry whose field is opened for editing', () => {
    open()
    expect(app.renderer.openFieldForEditing({ path: [0, 0, 0, 1, 0, 0] })).toBeTruthy()
    expect(element().querySelectorAll('[data-path$=\'"body"]\']').length).toBeGreaterThanOrEqual(4)
  })

  it('is searched whole while a box narrows it', () => {
    const target = ['t', 'Items', 'Item__1', 'Comments']
    open()
    const box = { target, by: ['body'], text: 'said 1' }
    app.renderer._narrowings.set('box', box)
    app.renderer.applyFilters()
    const visible = () => Array.from(element().children).filter((e) => !e.classList.contains('filtered-out')).map((e) => e.textContent)
    expect(visible()).toEqual(['said 1'])
    box.text = ''
    app.renderer.applyFilters()
    expect(shown()).toEqual(['said 3', 'said 4'])
    expect(line()).not.toBeNull()
  })

  it('leaves a table whole', () => {
    open(4, { view: { String: 'table' } })
    expect(shown()).toHaveLength(4)
    expect(line()).toBeNull()
  })
})
