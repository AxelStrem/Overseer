import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

// The server answers a body over its limit by dropping the connection, which a browser reports
// only as a failed fetch. The server writes its limit into the bridge it serves, so the bridge
// measures a request and says its size and the limit instead.

const MOST = 2 * 1024 * 1024
const source = readFileSync(resolve(__dirname, '../src-tauri/src/bridge.js'), 'utf8')

let internals
let fetched

const load = (bridge) => new Function(bridge)()

describe('a request through the bridge of a server with a limit', () => {
  beforeEach(() => {
    internals = window.__TAURI_INTERNALS__
    window.history.replaceState(null, '', '/?doc=tasks.os')
    fetched = vi.fn(async () => ({ ok: true, status: 200, json: async () => ({ result: 'answered' }) }))
    vi.stubGlobal('fetch', fetched)
    load(source.replace('__API_MOST_BYTES__', String(MOST)))
  })

  afterEach(() => {
    window.__TAURI_INTERNALS__ = internals
    delete window.__OVERSEER_HOST__
    delete window.__overseerWatch
    vi.unstubAllGlobals()
    window.history.replaceState(null, '', '/')
  })

  it('is refused with its size and the limit, and never sent, when its body is over the limit', async () => {
    const text = 'x'.repeat(3 * 1024 * 1024)
    await expect(window.__TAURI_INTERNALS__.invoke('parse_overseer_content', { content: text }))
      .rejects.toThrow('it is 4 MB, and this server takes at most 2 MB at once')
    expect(fetched).not.toHaveBeenCalled()
  })

  it('is sent when its body is under the limit', async () => {
    const text = 'x'.repeat(1024 * 1024)
    expect(await window.__TAURI_INTERNALS__.invoke('parse_overseer_content', { content: text })).toBe('answered')
    expect(fetched).toHaveBeenCalledTimes(1)
  })

  it('counts bytes, not characters', async () => {
    // A mebi-character text of two-byte letters is 2 MB, and over the limit with its JSON.
    const text = 'ж'.repeat(1024 * 1024)
    await expect(window.__TAURI_INTERNALS__.invoke('parse_overseer_content', { content: text }))
      .rejects.toThrow('this server takes at most 2 MB at once')
    expect(fetched).not.toHaveBeenCalled()
  })

  it('is sent whatever its size when the bridge was served with no limit written in', async () => {
    load(source)
    const text = 'x'.repeat(3 * 1024 * 1024)
    expect(await window.__TAURI_INTERNALS__.invoke('parse_overseer_content', { content: text })).toBe('answered')
  })
})
