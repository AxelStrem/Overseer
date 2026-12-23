import { describe, it, expect, beforeEach, vi } from 'vitest'

// Opening a document is one request, which names the file and brings back the document worked out
// and the version of its text. The text itself is fetched when something first needs it, and a save
// is checked against the version the open named.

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
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'

const nodes = () => [{
  name: 'note', node_type: 'string', parameters: { value: { String: 'hello' } }, children: [],
  is_hierarchy_transparent: false,
}]

const asked = () => invoke.mock.calls.map(([cmd]) => cmd)
const argsOf = (name) => invoke.mock.calls.find(([cmd]) => cmd === name)?.[1]

describe('a document is opened in one call', () => {
  let app

  beforeEach(async () => {
    setupDOM()
    sessionStorage.clear()
    invoke.mockReset()
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'open_overseer_document') return { nodes: nodes(), version: 'V1' }
      if (cmd === 'load_overseer_text') return 'THE TEXT'
      return null
    })
    app = new OverseerApp()
    invoke.mockClear()
    await app.loadFile('notes.os')
  })

  it('and its text is neither asked for nor sent', () => {
    expect(asked()).toEqual(['open_overseer_document'])
    expect(argsOf('open_overseer_document')).not.toHaveProperty('content')
    expect(document.getElementById('content-display').textContent).toContain('hello')
  })

  it('and what it shows and what the file holds are known by the version', () => {
    expect(app.showing().shown_version).toBe('V1')
    expect(app.fileVersion()).toBe('V1')
    app.heardTheFile('V1')
    expect(app.behindTheFile()).toBe(false)
  })

  it('and a save fetches the text by its version, and is checked against it', async () => {
    await app.saveFile()
    expect(argsOf('load_overseer_text')).toEqual({ path: 'notes.os', version: 'V1' })
    const saved = argsOf('save_overseer_file_from_text')
    expect(saved.content).toBe('THE TEXT')
    expect(saved.original).toBeNull()
    expect(saved.original_version).toBe('V1')
  })

  it('and once more, no more, when it is read again whole', async () => {
    invoke.mockClear()
    await app.rereadFromDisk()
    expect(asked()).toEqual(['open_overseer_document'])
    expect(app.fileVersion()).toBe('V1')
  })
})
