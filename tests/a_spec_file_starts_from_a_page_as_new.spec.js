import { describe, it, expect, vi } from 'vitest'
import { pageAsNew } from './helpers/page_as_new.js'
import { bootstrapMinimalDom } from './helpers/dom.js'

// The spec files share a window, so each is given it as the first had it. Calling the helper is
// what the setup does between two files.

const nextTurn = () => new Promise((done) => setTimeout(done, 20))

describe('a spec file starts from a page as new', () => {
  it('without the properties an earlier file put on it', () => {
    const { getClientRects } = Range.prototype
    const { fetch } = globalThis
    window.app = {}
    window.fetch = () => {}
    Range.prototype.getClientRects = () => []
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' })
    const { location } = window
    Object.defineProperty(window, 'location', { configurable: true, value: { href: 'elsewhere' } })

    pageAsNew()

    expect('app' in window).toBe(false)
    expect(globalThis.fetch).toBe(fetch)
    expect(Range.prototype.getClientRects).toBe(getClientRects)
    expect(Object.hasOwn(document, 'visibilityState')).toBe(false)
    expect(window.location).toBe(location)
  })

  it('without its listeners and timers', async () => {
    const heard = vi.fn()
    window.addEventListener('focus', heard)
    document.addEventListener('keydown', heard, true)
    setTimeout(heard, 1)
    setInterval(heard, 1)

    pageAsNew()
    window.dispatchEvent(new Event('focus'))
    document.dispatchEvent(new Event('keydown'))
    await nextTurn()

    expect(heard).not.toHaveBeenCalled()
  })

  it('without its fake timers and spies', async () => {
    const { warn } = console
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    vi.useFakeTimers()

    pageAsNew()

    expect(console.warn).toBe(warn)
    await nextTurn()
  })

  it('without what it stored, drew or went to', () => {
    localStorage.setItem('kept', '1')
    sessionStorage.setItem('kept', '1')
    window.history.replaceState(null, '', '/doc/t.os?x=1')
    document.body.innerHTML = '<p>drawn</p>'
    document.body.className = 'dark'
    document.documentElement.dataset.theme = 'dark'

    pageAsNew()

    expect(localStorage.getItem('kept')).toBe(null)
    expect(localStorage.getItem('overseer.textEditor.view')).toBe('source')
    expect(sessionStorage.length).toBe(0)
    expect(window.location.pathname + window.location.search).toBe('/')
    expect(document.documentElement.outerHTML).toBe('<html><head></head><body></body></html>')
  })

  it('with its own window and document, after a file that swapped them', () => {
    const [ownWindow, ownDocument] = [window, document]
    bootstrapMinimalDom()
    expect(document).not.toBe(ownDocument)

    pageAsNew()

    expect(window).toBe(ownWindow)
    expect(document).toBe(ownDocument)
  })

  it('with the page\'s modules loaded anew', async () => {
    const before = await import('../src/presence.js')

    pageAsNew()

    expect(await import('../src/presence.js')).not.toBe(before)
  })
})
