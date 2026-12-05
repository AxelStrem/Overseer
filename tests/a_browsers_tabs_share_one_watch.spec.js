import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// A browser's tabs share one stream of changes. Over plain HTTP a browser opens at most six
// connections to a server, and every open stream holds one: a few tabs, each with its drawer,
// left none for the next page, which waited forever. A shared worker holds the one stream and
// passes on what it hears to the tabs showing each document.

const bridge = readFileSync(resolve(__dirname, '../src-tauri/src/bridge.js'), 'utf8')
const workerScript = readFileSync(resolve(__dirname, '../src-tauri/src/watch_worker.js'), 'utf8')

// Two ends of a channel, each told what the other posts, as a MessageChannel's ports are.
function aChannel() {
  const end = () => ({
    other: null,
    closed: false,
    listeners: {},
    onmessage: null,
    postMessage(data) {
      const to = this.other
      if (this.closed || to.closed) return
      const copy = structuredClone(data)
      queueMicrotask(() => to.onmessage && to.onmessage({ data: copy }))
    },
    addEventListener(kind, listener) { (this.listeners[kind] ||= []).push(listener) },
    close() {
      this.closed = true
      for (const listener of this.other.listeners.close || []) queueMicrotask(() => listener({}))
    },
  })
  const a = end(), b = end()
  a.other = b
  b.other = a
  return [a, b]
}

function aStreamClass(streams, owner) {
  return class {
    static CLOSED = 2
    constructor(url) {
      this.url = url
      this.owner = owner
      this.readyState = 1
      this.listeners = {}
      streams.push(this)
    }
    addEventListener(kind, listener) { (this.listeners[kind] ||= []).push(listener) }
    close() { this.readyState = 2 }
    say(kind, data) { for (const listener of this.listeners[kind] || []) listener({ data: JSON.stringify(data) }) }
  }
}

// The browser: its tabs, and the one worker they share, run from the real script.
function aBrowser({ workers = true, workerCanStream = true, workerLoads = true } = {}) {
  const streams = []
  const shared = new Map()
  const bootWorker = (url) => {
    const self = { location: { href: new URL(url, 'http://tower:4747').href }, onconnect: null }
    new Function('self', 'EventSource', workerScript)(self, workerCanStream ? aStreamClass(streams, 'worker') : undefined)
    return self
  }
  class SharedWorkerFake {
    constructor(url, options) {
      const key = `${url} ${options && options.name}`
      const [tabEnd, workerEnd] = aChannel()
      this.port = tabEnd
      this.onerror = null
      if (!workerLoads) {
        queueMicrotask(() => this.onerror && this.onerror(new Event('error')))
        return
      }
      if (!shared.has(key)) shared.set(key, bootWorker(url))
      const worker = shared.get(key)
      queueMicrotask(() => worker.onconnect({ ports: [workerEnd] }))
    }
  }
  let count = 0
  return {
    streams,
    open: () => streams.filter((s) => s.readyState !== 2),
    tab(path) {
      const id = ++count
      const win = Object.assign(new EventTarget(), { location: { pathname: path, search: '', hash: '' } })
      new Function('window', 'SharedWorker', 'EventSource', bridge)(
        win, workers ? SharedWorkerFake : undefined, aStreamClass(streams, id))
      return {
        id,
        watch: (name, page) => win.__overseerWatch(name, page),
        // Closed as a browser closes a tab: it says so first.
        close() { win.dispatchEvent(new Event('pagehide')) },
      }
    },
  }
}

const aPage = () => ({ heardTheFile: vi.fn(), heardItReads: vi.fn() })
const watched = (stream) => new URL(stream.url, 'http://tower').searchParams.getAll('documents').sort()
const settle = async (ms = 200) => { await vi.advanceTimersByTimeAsync(ms) }

describe("a browser's tabs share one watch", () => {
  beforeEach(() => { vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  it("watches every tab's documents and drawers through one stream", async () => {
    const browser = aBrowser()
    for (const name of ['a.os', 'b.os', 'c.os']) {
      const tab = browser.tab(`/doc/${name}`)
      tab.watch(name, aPage())
      tab.watch('jen/drawer.os', aPage())
    }
    await settle()
    expect(browser.open()).toHaveLength(1)
    expect(browser.open()[0].owner).toBe('worker')
    expect(watched(browser.open()[0])).toEqual(['a.os', 'b.os', 'c.os', 'jen/drawer.os'])
  })

  it('tells only the pages showing the document what was heard of it', async () => {
    const browser = aBrowser()
    const a = aPage(), b = aPage(), drawerOfA = aPage(), drawerOfB = aPage()
    const first = browser.tab('/doc/a.os')
    first.watch('a.os', a)
    first.watch('drawer.os', drawerOfA)
    const second = browser.tab('/doc/b.os')
    second.watch('b.os', b)
    second.watch('drawer.os', drawerOfB)
    await settle()

    browser.open()[0].say('heard', { document: 'b.os', version: 'b-2', read_from: 'foods.os@1' })
    browser.open()[0].say('heard', { document: 'drawer.os', version: 'd-5', read_from: '' })
    await settle()
    expect(b.heardItReads).toHaveBeenCalledWith('foods.os@1')
    expect(b.heardTheFile).toHaveBeenCalledWith('b-2')
    expect(a.heardTheFile).not.toHaveBeenCalled()
    expect(drawerOfA.heardTheFile).toHaveBeenCalledWith('d-5')
    expect(drawerOfB.heardTheFile).toHaveBeenCalledWith('d-5')
    expect(drawerOfB.heardItReads).not.toHaveBeenCalled()
  })

  it('tells a page coming to a document already watched its version at once, without a new stream', async () => {
    const browser = aBrowser()
    const tab = browser.tab('/doc/a.os')
    tab.watch('a.os', aPage())
    await settle()
    const stream = browser.open()[0]
    stream.say('heard', { document: 'a.os', version: 'a-3', read_from: '' })
    await settle()

    const elsewhere = aPage()
    browser.tab('/doc/a.os').watch('a.os', elsewhere)
    const beside = aPage()
    tab.watch('a.os', beside)
    await settle()
    expect(elsewhere.heardTheFile).toHaveBeenCalledWith('a-3')
    expect(beside.heardTheFile).toHaveBeenCalledWith('a-3')
    expect(browser.open()).toEqual([stream])
  })

  it('stops watching the documents of a tab that closes', async () => {
    const browser = aBrowser()
    browser.tab('/doc/a.os').watch('a.os', aPage())
    const other = browser.tab('/doc/b.os')
    other.watch('b.os', aPage())
    await settle()
    other.close()
    await settle()
    expect(browser.open()).toHaveLength(1)
    expect(watched(browser.open()[0])).toEqual(['a.os'])
  })

  it('stops watching a document no page shows any more', async () => {
    const browser = aBrowser()
    const tab = browser.tab('/doc/a.os')
    tab.watch('a.os', aPage())
    const stop = tab.watch('drawer.os', aPage())
    await settle()
    stop()
    await settle()
    expect(watched(browser.open()[0])).toEqual(['a.os'])
  })

  it('opens the stream again a little later when the server ends it', async () => {
    const browser = aBrowser()
    browser.tab('/doc/a.os').watch('a.os', aPage())
    await settle()
    const ended = browser.open()[0]
    ended.readyState = 2
    ended.onerror()
    await settle(10100)
    expect(browser.open()).toHaveLength(1)
    expect(browser.open()[0]).not.toBe(ended)
    expect(watched(browser.open()[0])).toEqual(['a.os'])
  })

  it('watches a document per tab, as before, where the worker cannot be had', async () => {
    for (const browser of [aBrowser({ workers: false }), aBrowser({ workerLoads: false }), aBrowser({ workerCanStream: false })]) {
      const page = aPage()
      const tab = browser.tab('/doc/a.os')
      tab.watch('a.os', page)
      browser.tab('/doc/b.os').watch('b.os', aPage())
      await settle()
      expect(browser.open().map((s) => s.url).sort()).toEqual(['/v1/watch?document=a.os', '/v1/watch?document=b.os'])
      expect(browser.open().every((s) => s.owner !== 'worker')).toBe(true)
    }
  })
})
