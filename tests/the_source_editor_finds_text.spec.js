import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { foldable, foldEffect, foldedRanges } from '@codemirror/language'

// The source editor's own search: the page holds only the lines in view, so the browser's search
// cannot reach the rest of the text.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { SourceEditor } from '../src/source_editor.js'

const TEXT = 'tab day (label="Day") {\n    div inner {\n        int apples = 1\n    }\n    int pears = 2\n    int apples_left = 3\n}\n'

let editor
const opened = async (access) => {
  document.body.innerHTML = '<main id="main"></main>'
  editor = new SourceEditor({ currentFile: 'day.os', ask: async () => ({ text: TEXT, version: 'v1' }) }, access)
  await editor.open()
  return editor
}
const press = (target, key, keyCode, options = {}) => {
  const event = new KeyboardEvent('keydown', { key, keyCode, bubbles: true, cancelable: true, ...options })
  target.dispatchEvent(event)
  return event
}
const ctrlF = () => press(editor.view.contentDOM, 'f', 70, { ctrlKey: true })
const searchBar = () => editor.panel.querySelector('.cm-search')
const field = () => searchBar().querySelector('[name=search]')
const look = (text) => {
  field().value = text
  field().dispatchEvent(new Event('input', { bubbles: true }))
}
const selected = () => {
  const { from, to } = editor.view.state.selection.main
  return { from, text: editor.view.state.sliceDoc(from, to) }
}

describe('the search of the source editor', () => {
  // jsdom lays nothing out, and the view measures its text, in a frame that may come after a test.
  beforeEach(() => { Range.prototype.getClientRects = () => [] })
  afterEach(() => {
    editor.close({ force: true })
    vi.restoreAllMocks()
  })

  it("opens with Ctrl+F in place of the browser's, and by the Find button", async () => {
    await opened('edit')
    expect(searchBar()).toBeNull()
    expect(ctrlF().defaultPrevented).toBe(true)
    expect(searchBar()).not.toBeNull()

    press(field(), 'Escape', 27)
    expect(searchBar()).toBeNull()
    editor.findButton.click()
    expect(searchBar()).not.toBeNull()
  })

  it('goes from match to match and round again', async () => {
    await opened('edit')
    ctrlF()
    look('apples')
    const first = TEXT.indexOf('apples')
    const second = TEXT.indexOf('apples_left')
    for (const from of [first, second, first]) {
      press(field(), 'Enter', 13)
      expect(selected()).toEqual({ from, text: 'apples' })
    }
    press(field(), 'Enter', 13, { shiftKey: true })
    expect(selected().from).toBe(second)
  })

  it('unfolds the block a match is in', async () => {
    await opened('edit')
    const { view } = editor
    const line = view.state.doc.line(2)
    view.dispatch({ effects: foldEffect.of(foldable(view.state, line.from, line.to)) })
    expect(foldedRanges(view.state).size).toBe(1)
    ctrlF()
    look('apples')
    press(field(), 'Enter', 13)
    expect(selected().from).toBe(TEXT.indexOf('apples'))
    expect(foldedRanges(view.state).size).toBe(0)
  })

  it('is closed by Escape before the editor is', async () => {
    await opened('edit')
    ctrlF()
    press(editor.view.contentDOM, 'Escape', 27)
    expect(searchBar()).toBeNull()
    expect(editor.isOpen()).toBe(true)
    press(editor.view.contentDOM, 'Escape', 27)
    expect(editor.isOpen()).toBe(false)
  })

  it('searches a text that may only be read, and offers no replacing', async () => {
    await opened('read')
    expect(document.activeElement).toBe(editor.view.contentDOM)
    ctrlF()
    expect(searchBar().querySelector('[name=replace]')).toBeNull()
    look('pears')
    press(field(), 'Enter', 13)
    expect(selected()).toEqual({ from: TEXT.indexOf('pears'), text: 'pears' })
  })

  it('offers replacing where the text may be edited', async () => {
    await opened('edit')
    ctrlF()
    expect(searchBar().querySelector('[name=replace]')).not.toBeNull()
  })
})
