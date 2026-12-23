import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// A page in sight that nobody has touched for a while asks the server for nothing.
//
// A tab forgotten on a second monitor would otherwise keep its document worked out on the server
// with every write it hears. It says that it has paused, and catches up once when it is touched.

function setupDOM() {
  document.body.innerHTML = `
    <div id="app">
      <nav><div id="drawer-document" hidden></div></nav>
      <div id="tab-container"></div><div id="content-display"></div>
      <div id="status-bar"><span id="status-message"></span><span id="status-info"></span></div>
      <div id="welcome-screen" class="screen"></div><div id="editor-screen" class="screen"></div>
      <div id="error-screen" class="screen"></div><div id="error-message"></div>
    </div>`
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { invoke } from '@tauri-apps/api/core'
import { OverseerApp } from '../src/main.js'
import { DocumentPane } from '../src/pane.js'
import { AWAY_AFTER } from '../src/presence.js'

const TEXT = 'tab day (mutable=true) {\n    int n = 1\n}\n'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const theDocument = (tick) => [base('day', 'tab', {
  mutable: { Boolean: true }, ...(tick ? { _computed_tick: { String: tick } } : {}),
}, [
  base('n', 'int', { value: { Integer: 1 }, label: { String: 'N' } }),
  ...(tick ? [base('tick', 'on', {}, [])] : []),
])]

const opened = []

const showing = (app, tick) => {
  opened.push(app)
  app.currentFile = 'day.os'
  app._currentText = TEXT
  app._originalText = TEXT
  app.currentDocument = theDocument(tick)
  app.renderer.renderDocument(app.currentDocument)
  return app
}
const anApp = (tick) => showing(new OverseerApp(), tick)
const aPane = (host) => showing(new DocumentPane(host, document.getElementById('drawer-document')))

// The server's answer to a catch-up: the file is at the last version written.
let written
const write = (app, version) => {
  written = version
  app.heardTheFile(version)
}

const asked = (command) => invoke.mock.calls.filter(([cmd]) => cmd === command).length
const catchUps = () => asked('catch_up_overseer_document')
const mark = () => document.querySelector('.page-paused')

const settle = async (ms = 0) => { await vi.advanceTimersByTimeAsync(ms) }
const touch = (kind, at = {}) => window.dispatchEvent(Object.assign(new Event(kind), at))

const seen = (state) => {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state })
  document.dispatchEvent(new Event('visibilitychange'))
}

describe('a page nobody touches stops following its document', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    setupDOM()
    seen('visible')
    invoke.mockReset()
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'catch_up_overseer_document') return { version: written, changes: [], nodes: null, wrote: false }
      if (cmd === 'read_overseer_source') return { text: TEXT, version: written }
      return null
    })
  })
  afterEach(() => {
    for (const app of opened.splice(0)) {
      app.stopTheClock()
      app.currentFile = null
      app._stopAwaitingReturn()
    }
    vi.useRealTimers()
  })

  it('follows until it has gone untouched for long enough, and then asks nothing', async () => {
    const app = anApp()
    await settle(AWAY_AFTER - 1000)
    write(app, 'v1')
    await settle(500)
    expect(catchUps(), 'a page still in use did not follow').toBe(1)
    expect(mark()).toBeNull()

    await settle(1000)
    expect(mark(), 'it said it had paused with nothing missed').toBeNull()
    write(app, 'v2')
    write(app, 'v3')
    await settle(60000)
    expect(catchUps()).toBe(1)
    expect(mark()).not.toBeNull()
  })

  it('catches up once when it is touched, however many writes it missed', async () => {
    const app = anApp()
    await settle(AWAY_AFTER)
    write(app, 'v1')
    write(app, 'v2')
    touch('pointermove', { screenX: 10, screenY: 10 })
    expect(mark(), 'it still said it was paused').toBeNull()
    await settle(5000)
    expect(catchUps()).toBe(1)
    write(app, 'v3')
    await settle()
    expect(catchUps(), 'it did not go on following').toBe(2)
  })

  it('asks nothing when it is touched with nothing missed', async () => {
    anApp()
    await settle(AWAY_AFTER)
    touch('keydown')
    await settle(5000)
    expect(catchUps()).toBe(0)
  })

  it.each(['pointerdown', 'wheel', 'touchstart', 'keydown', 'focus'])('is touched by %s', async (kind) => {
    const app = anApp()
    await settle(AWAY_AFTER)
    write(app, 'v1')
    touch(kind)
    await settle(5000)
    expect(catchUps()).toBe(1)
  })

  it('is not touched by its own scrolling, nor by a pointer that lies still', async () => {
    const app = anApp()
    touch('pointermove', { screenX: 40, screenY: 40 })
    await settle(AWAY_AFTER)
    write(app, 'v1')
    touch('scroll')
    touch('pointermove', { screenX: 40, screenY: 40 })
    await settle(5000)
    expect(catchUps()).toBe(0)
  })

  it('lets the press that woke it go first', async () => {
    const app = anApp()
    await settle(AWAY_AFTER)
    write(app, 'v1')
    touch('pointerdown')
    await settle(100)
    expect(catchUps(), 'the page was drawn again under the press').toBe(0)
    app._writingByInstruction = 1
    await settle(2000)
    expect(catchUps(), 'it did not wait for the press to be written').toBe(0)
    app._writingByInstruction = 0
    await settle(2000)
    expect(catchUps()).toBe(1)
  })

  it('stops its clock, and goes on with it when touched', async () => {
    const app = anApp('10s')
    app.startTheClock()
    await settle(30000)
    const before = asked('run_overseer_tick')
    expect(before).toBeGreaterThan(0)
    await settle(AWAY_AFTER)
    const paused = asked('run_overseer_tick')
    expect(mark()).not.toBeNull()
    await settle(AWAY_AFTER)
    expect(asked('run_overseer_tick')).toBe(paused)
    touch('keydown')
    await settle(20000)
    expect(asked('run_overseer_tick')).toBeGreaterThan(paused)
  })

  it('reads an open source again once, when somebody is back', async () => {
    const app = anApp()
    written = 'v0'
    await app.toggleSource(true)
    const reads = asked('read_overseer_source')
    await settle(AWAY_AFTER)
    write(app, 'v1')
    write(app, 'v2')
    await settle(5000)
    expect(asked('read_overseer_source')).toBe(reads)
    touch('keydown')
    await settle(5000)
    expect(asked('read_overseer_source')).toBe(reads + 1)
    expect(app._sourceEditor.version).toBe('v2')
    app._sourceEditor.close()
  })

  it('has the drawer catch up too, whether the page is touched or shown', async () => {
    const pane = aPane(anApp())
    seen('hidden')
    write(pane, 'v1')
    await settle(5000)
    expect(catchUps()).toBe(0)
    seen('visible')
    await settle(5000)
    expect(catchUps(), 'the drawer stayed behind when the page was shown').toBe(1)

    await settle(AWAY_AFTER)
    write(pane, 'v2')
    await settle(5000)
    expect(catchUps()).toBe(1)
    touch('keydown')
    await settle(5000)
    expect(catchUps()).toBe(2)
  })

  it('tells a closed drawer nothing', async () => {
    const pane = aPane(anApp())
    const back = vi.spyOn(pane, 'somebodyIsBack')
    pane.close()
    await settle(AWAY_AFTER)
    touch('keydown')
    expect(back).not.toHaveBeenCalled()
  })
})
