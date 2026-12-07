import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// A document opened from the drawer, in a browser, is shown in the page already running, at its own
// address, rather than by starting the page again: the drawer, the settings and the scripts are
// already here. Back and forward move between the documents shown so. A page that cannot switch -
// an example's, or one whose last write has not landed - goes to the address as before.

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
      <div id="loading-screen" class="screen"><div id="loading-display"></div></div>
      <div id="error-screen" class="screen"></div><div id="error-message"></div>
    </div>`
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'
import { Account } from '../src/account.js'
import { runCall } from '../src/calls.js'
import { DocumentPane } from '../src/pane.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const documentNamed = (name) => [base(name, 'tab', { mutable: { Boolean: true } }, [
  base('said', 'string', { value: { String: name } }),
])]

const ANN = { username: 'ann', name: 'Ann' }
const REAL_LOCATION = window.location

describe('a document opened in a browser', () => {
  let app
  let switched
  let assigned

  const answering = (access) => invoke.mockImplementation(async (cmd, args) => {
    if (cmd === 'access') return access
    if (cmd === 'load_overseer_file') return `TEXT OF ${args.path}`
    if (cmd === 'parse_overseer_content') return documentNamed(args.path.replace(/\W/g, '_'))
    return null
  })
  const asked = (cmd) => invoke.mock.calls.filter(([c]) => c === cmd)

  beforeEach(async () => {
    setupDOM()
    invoke.mockReset()
    window.__OVERSEER_HOST__ = 'browser'
    window.scrollTo = () => {}
    window.history.replaceState(null, '', '/doc/ann/t.os')
    assigned = vi.fn()
    vi.spyOn(window.history, 'pushState')
    // The bridge's switch, as it behaves: the name first, then the page's load.
    switched = []
    window.__overseerSwitch = vi.fn(async (name, load) => {
      switched.push(name)
      await load()
      return true
    })
    app = new OverseerApp()
    app.account = new Account(app)
    app.currentFile = 'ann/t.os'
    app.currentDocument = documentNamed('t')
    app.account.take({ asker: 'person', person: ANN, can: 'edit', document: 'ann/t.os' })
    app.renderer.renderDocument(app.currentDocument)
  })

  afterEach(() => {
    Object.defineProperty(window, 'location', { value: REAL_LOCATION, configurable: true, writable: true })
    delete window.__OVERSEER_HOST__
    delete window.__overseerSwitch
    vi.restoreAllMocks()
    window.history.replaceState(null, '', '/')
  })

  const open = (path, operations) => runCall({ name: 'open', args: { path } }, app, operations)

  it('is shown in the same page, at its own address, without asking whose it is twice', async () => {
    answering({ asker: 'person', person: ANN, can: 'edit', document: 'ann/notes.os' })
    const { failed } = await open('notes.os')
    expect(failed).toBe(false)
    expect(window.location.pathname).toBe('/doc/ann/notes.os')
    expect(window.history.pushState).toHaveBeenCalledTimes(1)
    expect(switched).toEqual(['ann/notes.os'])
    expect(app.currentFile).toBe('ann/notes.os')
    expect(app.account.document).toBe('ann/notes.os')
    expect(asked('access').length).toBe(1)
    expect(asked('load_overseer_file').map(([, a]) => a.path)).toEqual(['ann/notes.os'])
    expect(document.querySelector('#editor-screen').classList.contains('active')).toBe(true)
    expect(app.switching).toBe(false)
  })

  it('is drawn read-only when it is shared to be read, after one that was the viewer\'s own', async () => {
    answering({ asker: 'person', person: ANN, can: 'read', document: 'bob/plans.os' })
    await open('bob/plans.os')
    expect(app.renderer.readOnly).toBe(true)
    expect(document.body.classList.contains('document-read-only')).toBe(true)
  })

  it('the one already open is not opened again', async () => {
    answering({ asker: 'person', person: ANN, can: 'edit', document: 'ann/t.os' })
    await open('t.os')
    expect(switched).toEqual([])
    expect(window.history.pushState).not.toHaveBeenCalled()
  })

  it('goes to the address as before where the page cannot switch', async () => {
    delete window.__overseerSwitch
    Object.defineProperty(window, 'location', {
      value: { ...window.location, assign: assigned, pathname: '/examples/a.os', search: '', hash: '' },
      configurable: true,
      writable: true,
    })
    answering({ asker: 'anyone', document: 'notes.os' })
    await open('notes.os')
    expect(assigned).toHaveBeenCalledWith('/doc/notes.os')
    expect(window.history.pushState).not.toHaveBeenCalled()
  })

  it('goes to the address, and puts the old one back first, when a write here has not landed', async () => {
    answering({ asker: 'person', person: ANN, can: 'edit', document: 'ann/notes.os' })
    vi.spyOn(app, 'settledForLeaving').mockResolvedValue(false)
    window.history.pushState.mockImplementation(() => {})
    const replaced = vi.spyOn(window.history, 'replaceState').mockImplementation(() => {})
    Object.defineProperty(window, 'location', {
      value: { ...window.location, assign: assigned, pathname: '/doc/ann/t.os', search: '', hash: '' },
      configurable: true,
      writable: true,
    })
    await open('notes.os')
    expect(switched).toEqual([])
    expect(window.history.pushState).toHaveBeenCalledWith({ doc: 'ann/notes.os' }, '', '/doc/ann/notes.os')
    expect(replaced).toHaveBeenCalledWith(null, '', '/doc/ann/t.os')
    expect(assigned).toHaveBeenCalledWith('/doc/ann/notes.os')
    expect(app.currentFile).toBe('ann/t.os')
  })

  it('waits for a change on its way to the file before it leaves', async () => {
    answering({ asker: 'person', person: ANN, can: 'edit', document: 'ann/notes.os' })
    app._writingByInstruction = 1
    const opening = open('notes.os')
    await new Promise((r) => setTimeout(r, 60))
    expect(switched).toEqual([])
    app._writingByInstruction = 0
    await opening
    expect(switched).toEqual(['ann/notes.os'])
  })
})

describe('the drawer beside a page switching documents', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('catches up once, after the switch, rather than with the document being left', () => {
    const pane = {
      currentFile: 'drawer.os',
      host: { switching: true, currentFile: null },
      busyForCatchingUp: () => false,
      catchUp: vi.fn(async () => {}),
      besideChanged() { return DocumentPane.prototype.besideChanged.call(this) },
    }
    pane.besideChanged()
    vi.advanceTimersByTime(500)
    expect(pane.catchUp).not.toHaveBeenCalled()
    pane.host.switching = false
    pane.host.currentFile = 'notes.os'
    vi.advanceTimersByTime(100)
    expect(pane.catchUp).toHaveBeenCalledTimes(1)
    expect(pane._beside).toBe('notes.os')
  })
})

describe('the bridge, switching documents', () => {
  const bridge = readFileSync(resolve(__dirname, '../src-tauri/src/bridge.js'), 'utf8')
  let internals
  let fetched
  const documents = () => fetched.mock.calls.map(([, init]) => JSON.parse(init.body).document)

  beforeEach(() => {
    internals = window.__TAURI_INTERNALS__
    window.history.replaceState(null, '', '/doc/t.os')
    fetched = vi.fn(async () => ({ ok: true, status: 200, json: async () => ({ result: null }) }))
    vi.stubGlobal('fetch', fetched)
    vi.stubGlobal('EventSource', undefined)
    window.app = { showInPlace: vi.fn(async () => true) }
    new Function(bridge)()
  })

  afterEach(() => {
    window.__TAURI_INTERNALS__ = internals
    delete window.__OVERSEER_HOST__
    delete window.__overseerWatch
    delete window.__overseerSwitch
    window.removeEventListener('popstate', window.__overseerBackAndForth)
    delete window.__overseerBackAndForth
    delete window.app
    vi.unstubAllGlobals()
    window.history.replaceState(null, '', '/')
  })

  it('asks about the new document from the switch on, the page\'s load included', async () => {
    await window.__TAURI_INTERNALS__.invoke('access', {})
    const shown = await window.__overseerSwitch('notes.os', () => window.__TAURI_INTERNALS__.invoke('load_overseer_file', { path: 'notes.os' }))
    await window.__TAURI_INTERNALS__.invoke('access', {})
    expect(shown).toBe(true)
    expect(documents()).toEqual(['t.os', 'notes.os', 'notes.os'])
  })

  it('a switch overtaken by another answers that it was not the one shown', async () => {
    let release
    const first = window.__overseerSwitch('a.os', () => new Promise((r) => { release = r }))
    const second = window.__overseerSwitch('b.os', async () => {})
    release()
    expect(await first).toBe(false)
    expect(await second).toBe(true)
    await window.__TAURI_INTERNALS__.invoke('access', {})
    expect(documents()).toEqual(['b.os'])
  })

  it('back to another document shows it in place; a move within the document is left to the link', async () => {
    window.history.pushState(null, '', '/doc/t.os#t/said')
    window.dispatchEvent(new PopStateEvent('popstate'))
    expect(window.app.showInPlace).not.toHaveBeenCalled()
    window.history.replaceState(null, '', '/doc/ann/notes.os')
    window.dispatchEvent(new PopStateEvent('popstate'))
    expect(window.app.showInPlace).toHaveBeenCalledWith('ann/notes.os')
  })

  it('a page opened at a document\'s short name, and named in full since, is not shown again', () => {
    window.app.account = { document: 'ann/t.os' }
    window.history.pushState(null, '', '/doc/ann/t.os')
    window.dispatchEvent(new PopStateEvent('popstate'))
    expect(window.app.showInPlace).not.toHaveBeenCalled()
  })

  it('an example\'s page offers no switch', () => {
    delete window.__overseerSwitch
    window.history.replaceState(null, '', '/examples/basic/calls.os')
    new Function(bridge)()
    expect(window.__overseerSwitch).toBeUndefined()
  })
})
