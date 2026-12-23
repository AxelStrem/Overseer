import { describe, it, expect, beforeEach, vi } from 'vitest'

// A list with parts not read is sent the chips' records of only the old entries the document's
// text names. A chip naming one it was not sent - written just now, or by someone else - and a
// mention being typed ask the server once for every record, and are drawn and offered from them.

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

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'

const base = (name, node_type) => ({
  name, node_type, parameters: {}, children: [], is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const valued = (name, type, value, more = {}) => Object.assign(base(name, type), {
  parameters: { value: { String: value }, ...more },
})

const finished = (handle, title) => Object.assign(base(`[${handle}]`, 'div'), {
  children: [valued('handle', 'string', handle), valued('title', 'string', title)],
})

const SENT = [{ key: 'old', title: 'An old one', colour: '#1d4ed8' }]
const EVERY = [...SENT, { key: 'gone', title: 'Sent only when asked', colour: '#9f1239' }]

const doc = (note, records = true) => ([
  Object.assign(base('project', 'tab'), {
    parameters: { mutable: { Boolean: true } },
    children: [
      Object.assign(base('vocabulary', 'context'), {
        parameters: { value: { String: '/project/History' }, _context_copy: { Boolean: true } },
      }),
      valued('note', 'text', note, { markdown: { Boolean: true } }),
      Object.assign(base('History', 'list'), {
        parameters: {
          key: { String: 'handle' },
          ...(records ? {
            _parts_left_unread: { Integer: 1 },
            _parts_vocabulary: { String: JSON.stringify(SENT) },
          } : {}),
        },
        children: [finished('new', 'Drawn this week')],
      }),
    ],
  }),
])

const chipOf = (key) => document.querySelector(`.text-field .tag-chip[data-tag="${key}"]`)

describe('a chip record the open did not send', () => {
  const render = (note, records = true) => {
    const app = new OverseerApp()
    app.currentFile = 'p.os'
    app.currentDocument = doc(note, records)
    app._currentText = 'TEXT'
    app.ask = vi.fn(async (command) => command === 'read_overseer_chip_records' ? [EVERY] : null)
    app.renderer.renderDocument(app.currentDocument)
    return app
  }

  beforeEach(() => setupDOM())

  it('is asked for once, and the chip naming it is drawn from it', async () => {
    const app = render('after <#old> and <#gone> and <#gone>')
    expect(chipOf('old').title).toBe('An old one')
    await vi.waitFor(() => expect(chipOf('gone').title).toBe('Sent only when asked'))
    expect(chipOf('gone').style.backgroundColor).toBe('rgb(159, 18, 57)')
    const asked = app.ask.mock.calls.filter(([command]) => command === 'read_overseer_chip_records')
    expect(asked).toHaveLength(1)
    expect(asked[0][1].lists).toEqual(['project/History'])
  })

  it('is asked for again after the server had lost the text shown', async () => {
    const app = render('after <#old>')
    app._currentText = null
    app._textVersion = 'V1'
    let known = false
    app.ask = vi.fn(async (command) => command === 'read_overseer_chip_records' && known ? [EVERY] : null)
    app.currentDocument = doc('after <#gone>')
    app.renderer.renderDocument(app.currentDocument)
    await vi.waitFor(() => expect(app.renderer._everyChipRecord.asking).toBeNull())
    expect(app.ask).toHaveBeenCalledTimes(1)
    // Caught up, and drawn again.
    known = true
    app._textVersion = 'V2'
    app.renderer.renderDocument(app.currentDocument)
    await vi.waitFor(() => expect(chipOf('gone').title).toBe('Sent only when asked'))
  })

  it('is not asked for while every chip is known', async () => {
    const app = render('after <#old> and <#new>')
    await Promise.resolve()
    expect(app.ask).not.toHaveBeenCalled()
  })

  it('is not asked for of a list the server gives no records for', async () => {
    const app = render('after <#nothing>', false)
    await Promise.resolve()
    expect(app.ask).not.toHaveBeenCalled()
  })

  it('is offered to a mention being typed once it is in', async () => {
    const app = render('after <#old>')
    document.querySelector('.text-content').dispatchEvent(new window.MouseEvent('dblclick', { bubbles: true }))
    const textarea = document.querySelector('textarea.markdown-editor')
    textarea.value = 'see #go'
    textarea.setSelectionRange(7, 7)
    textarea.dispatchEvent(new Event('input', { bubbles: true }))
    await vi.waitFor(() => {
      const offered = Array.from(document.querySelectorAll('.mark-complete .mark-option')).map(o => o.dataset.key)
      expect(offered).toEqual(['gone'])
    })
    expect(app.ask).toHaveBeenCalledWith('read_overseer_chip_records', expect.objectContaining({ lists: ['project/History'] }))
  })
})
