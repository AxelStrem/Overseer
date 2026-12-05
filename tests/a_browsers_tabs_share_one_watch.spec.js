import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// A browser's tabs share one stream of changes. Over plain HTTP a browser opens at most six
// connections to a server, and every open stream holds one: a few tabs, each with its drawer,
// left none for the next page, which waited forever. One tab holds a lock and the stream, and
// passes on what it hears; when it goes, the next tab takes over.

const bridge = readFileSync(resolve(__dirname, '../src-tauri/src/bridge.js'), 'utf8')

// The browser: one lock manager and one set of channels for every tab, as a browser keeps them.
function aBrowser() {
  const streams = []
  const channels = new Set()
  let held = null
  const line = []
  const grant = () => {
    if (held || !line.length) return
    const next = line.shift()
    held = next
    Promise.resolve().then(next.callback).then((value) => {
      if (held !== next) return
      held = null
      next.resolve(value)
      grant()
    })
  }
  const aborted = () => new DOMException('aborted', 'AbortError')
  const locksOf = (tab) => ({
    request(name, options, callback) {
      return new Promise((resolve, reject) => {
        const entry = { tab, callback, resolve, reject }
        if (options.signal) {
          options.signal.addEventListener('abort', () => {
            const at = line.indexOf(entry)
            if (at >= 0) { line.splice(at, 1); reject(aborted()) }
          })
        }
        if (options.steal) {
          if (held) { const old = held; held = null; old.reject(aborted()) }
          line.unshift(entry)
        } else {
          line.push(entry)
        }
        grant()
      })
    },
  })
  // A tab closed: its lock and its place in line go, as the browser lets them go with the page.
  const closeLocksOf = (tab) => {
    for (let at = line.length - 1; at >= 0; at--) if (line[at].tab === tab) line.splice(at, 1)
    if (held && held.tab === tab) { held = null; grant() }
  }
  const channelOf = (tab) => class {
    constructor(name) { this.name = name; this.tab = tab; channels.add(this) }
    postMessage(message) {
      for (const other of channels) {
        if (other === this || other.name !== this.name) continue
        const copy = structuredClone(message)
        queueMicrotask(() => other.onmessage && other.onmessage({ data: copy }))
      }
    }
    close() { channels.delete(this) }
  }
  const streamOf = (tab) => class {
    static CLOSED = 2
    constructor(url) {
      this.url = url
      this.tab = tab
      this.readyState = 1
      this.listeners = {}
      streams.push(this)
    }
    addEventListener(kind, listener) { (this.listeners[kind] ||= []).push(listener) }
    close() { this.readyState = 2 }
    say(kind, data) { for (const listener of this.listeners[kind] || []) listener({ data: JSON.stringify(data) }) }
  }
  let count = 0
  const tabs = []
  return {
    streams,
    open: () => streams.filter((s) => s.readyState !== 2),
    tab(path, { shared = true } = {}) {
      const id = ++count
      const win = Object.assign(new EventTarget(), { location: { pathname: path, search: '', hash: '' } })
      const doc = Object.assign(new EventTarget(), { visibilityState: 'visible', getElementById: () => null })
      const nav = shared ? { locks: locksOf(id) } : {}
      new Function('window', 'document', 'navigator', 'BroadcastChannel', 'EventSource', bridge)(
        win, doc, nav, shared ? channelOf(id) : undefined, streamOf(id))
      const tab = {
        id,
        watch: (name, page) => win.__overseerWatch(name, page),
        // Frozen without a word: nothing it is sent arrives.
        mute() { for (const channel of [...channels]) if (channel.tab === id) channel.close() },
        show() { doc.dispatchEvent(new Event('visibilitychange')) },
        close() {
          win.dispatchEvent(new Event('pagehide'))
          for (const channel of [...channels]) if (channel.tab === id) channel.close()
          for (const stream of streams) if (stream.tab === id) stream.close()
          closeLocksOf(id)
        },
      }
      tabs.push(tab)
      return tab
    },
  }
}

const aPage = () => ({ heardTheFile: vi.fn(), heardItReads: vi.fn() })
const watched = (stream) => new URL(stream.url, 'http://tower').searchParams.getAll('documents').sort()
const settle = async (ms = 200) => { await vi.advanceTimersByTimeAsync(ms) }

describe("a browser's tabs share one watch", () => {
  let browser
  beforeEach(() => {
    vi.useFakeTimers()
    browser = aBrowser()
  })
  afterEach(() => { vi.useRealTimers() })

  it('watches every tab\'s documents and drawers through one stream', async () => {
    for (const name of ['a.os', 'b.os', 'c.os']) {
      const tab = browser.tab(`/doc/${name}`)
      tab.watch(name, aPage())
      tab.watch('jen/drawer.os', aPage())
    }
    await settle()
    expect(browser.open()).toHaveLength(1)
    expect(watched(browser.open()[0])).toEqual(['a.os', 'b.os', 'c.os', 'jen/drawer.os'])
  })

  it('tells only the tabs showing the document what was heard of it', async () => {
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

  it('tells a tab opening a document already watched its version at once, without a new stream', async () => {
    browser.tab('/doc/a.os').watch('a.os', aPage())
    await settle()
    const stream = browser.open()[0]
    stream.say('heard', { document: 'a.os', version: 'a-3', read_from: '' })

    const later = aPage()
    browser.tab('/doc/a.os').watch('a.os', later)
    await settle()
    expect(later.heardTheFile).toHaveBeenCalledWith('a-3')
    expect(browser.open()).toEqual([stream])
  })

  it('passes the stream to another tab when the one holding it closes', async () => {
    const holder = browser.tab('/doc/a.os')
    holder.watch('a.os', aPage())
    const b = aPage()
    const other = browser.tab('/doc/b.os')
    other.watch('b.os', b)
    await settle()
    expect(browser.open()[0].tab).toBe(holder.id)

    holder.close()
    await settle()
    expect(browser.open()).toHaveLength(1)
    expect(browser.open()[0].tab).toBe(other.id)
    expect(watched(browser.open()[0])).toEqual(['b.os'])
    browser.open()[0].say('heard', { document: 'b.os', version: 'b-9', read_from: '' })
    expect(b.heardTheFile).toHaveBeenCalledWith('b-9')
  })

  it('stops watching a document no tab shows any more', async () => {
    browser.tab('/doc/a.os').watch('a.os', aPage())
    const other = browser.tab('/doc/b.os')
    other.watch('b.os', aPage())
    await settle()
    other.close()
    await settle()
    expect(browser.open()).toHaveLength(1)
    expect(watched(browser.open()[0])).toEqual(['a.os'])
  })

  it('takes the stream from a holder that no longer answers, when its tab is shown', async () => {
    const holder = browser.tab('/doc/a.os')
    holder.watch('a.os', aPage())
    await settle()
    const b = aPage()
    const shown = browser.tab('/doc/b.os')
    shown.watch('b.os', b)
    await settle()
    expect(browser.open()[0].tab).toBe(holder.id)

    // The holder froze without a word: it hears nothing more, and keeps the lock.
    holder.mute()
    shown.show()
    await settle(2500)
    const now = browser.open().filter((s) => s.tab === shown.id)
    expect(now).toHaveLength(1)
    expect(watched(now[0])).toEqual(['b.os'])
    now[0].say('heard', { document: 'b.os', version: 'b-4', read_from: '' })
    expect(b.heardTheFile).toHaveBeenCalledWith('b-4')
  })

  it('leaves the stream where it is when its holder answers', async () => {
    const holder = browser.tab('/doc/a.os')
    holder.watch('a.os', aPage())
    const shown = browser.tab('/doc/b.os')
    shown.watch('b.os', aPage())
    await settle()
    const stream = browser.open()[0]
    shown.show()
    await settle(2500)
    expect(browser.open()).toEqual([stream])
    expect(stream.tab).toBe(holder.id)
  })

  it('watches a document per tab, as before, in a browser that cannot share', async () => {
    browser.tab('/doc/a.os', { shared: false }).watch('a.os', aPage())
    browser.tab('/doc/b.os', { shared: false }).watch('b.os', aPage())
    await settle()
    expect(browser.open().map((s) => s.url)).toEqual(['/v1/watch?document=a.os', '/v1/watch?document=b.os'])
  })
})
