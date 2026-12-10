import { describe, it, expect, beforeEach, vi } from 'vitest'

// An entry a list's window leaves out comes to the page cut down to the fields it holds itself:
// its key and what a chip or a picker reads, at its place among the entries, and none of its
// containers. A change never points inside one - the server sends it whole instead - and one that
// did would reach a child the page does not hold, so the page passes it by rather than reading the
// whole document again over a misfit.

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
})

const text = (name, value) => base(name, 'string', { value: { String: value } })

const shown = (handle, title) => base(`Item__${handle}`, 'div', {}, [
  text('handle', handle),
  text('title', title),
  text('colour', '#123456'),
  base('Talk', 'div', {}, [text('said', `said about ${handle}`)]),
])

// As the server sends it: its own fields, and no Talk.
const leftOut = (handle, title) => base(`Item__${handle}`, '-', {
  _out_of_view: { Boolean: true },
  _not_worked_out: { String: 't/Closed' },
}, [
  base('handle', '-', { value: { String: handle } }),
  base('title', '-', { value: { String: title } }),
  base('colour', '-', { value: { String: '#abcdef' } }),
])

const theDocument = () => [base('t', 'tab', { mutable: { Boolean: true } }, [
  base('Closed', 'list', { key: { String: 'handle' }, window: { Integer: 1 }, _left_out_of_view: { Integer: 1 } }, [
    shown('new', 'The newest'),
    leftOut('old', 'The oldest'),
  ]),
  base('mention', 'tags', { vocabulary: { String: '/t/Closed' }, value: { String: 'old' } }),
])]

let app

const open = () => {
  app = new OverseerApp()
  app.currentDocument = theDocument()
  app.currentFile = 't.os'
  app._currentText = 'TEXT'
  app.renderer.renderDocument(app.currentDocument)
  app.rereadFromDisk = vi.fn(async () => {})
}

const entry = (n) => app.currentDocument[0].children[0].children[n]

describe('an entry out of view, held cut to its fields', () => {
  beforeEach(() => {
    setupDOM()
    sessionStorage.clear()
    invoke.mockReset()
    vi.spyOn(console, 'warn').mockImplementation(() => {})
  })

  it('is not drawn, and the list says one was left out', () => {
    open()
    const drawn = document.getElementById('content-display').textContent
    expect(drawn).toContain('said about new')
    expect(drawn).not.toContain('The oldest')
    expect(drawn).toContain('1 earlier entry not shown')
  })

  it('gives a chip naming it its title and colour', () => {
    open()
    const known = app.renderer.readVocabulary('/t/Closed').get('old')
    expect(known.hover).toBe('The oldest')
    expect(known.colour).toBe('#abcdef')
  })

  it('takes no change pointing inside it, and the document is not read again', async () => {
    open()
    // Where the server holds its Talk the page holds its colour: applied, it would misfit.
    const touched = app.applyDocumentChanges(app.currentDocument, [
      { kind: 'parameters', address: 't/Closed/[old]/Talk', path: [0, 0, 1, 2], parameters: { hidden: { Boolean: true } } },
    ])
    expect(touched.misfit).toBeFalsy()
    expect(entry(1).children.length).toBe(3)
    await app._readingWholeAfterAMisfit
    expect(app.rereadFromDisk).not.toHaveBeenCalled()
  })

  it('is replaced whole when it comes into view', () => {
    open()
    app.applyDocumentChanges(app.currentDocument, [
      { kind: 'subtree', address: 't/Closed/[old]', path: [0, 0, 1], node: shown('old', 'The oldest') },
    ])
    expect(entry(1).children.find((c) => c.name === 'Talk')).toBeTruthy()
    expect(entry(1).parameters._out_of_view).toBeUndefined()
  })
})
