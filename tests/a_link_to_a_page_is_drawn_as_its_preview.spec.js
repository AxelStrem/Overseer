import { describe, it, expect, beforeEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'

// A string saying `view="preview"` holds a link to a page, drawn as the page's picture and title,
// which the server reads - `link_preview`. Until it answers, and for a page it cannot read, the
// field is its plain address. Each address is asked for once.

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
import { forgetLinkPreviews } from '../src/renderer/shared.js'

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const preview = { view: { String: 'preview' } }
const MOVIE = 'https://www.imdb.com/title/tt0118799/'
const GONE = 'https://example.com/gone'

const theDocument = ({ mutable = true } = {}) => [base('p', 'tab', { mutable: { Boolean: mutable } }, [
  base('movie', 'string', { ...preview, value: { String: MOVIE } }),
  base('again', 'string', { ...preview, value: { String: MOVIE } }),
  base('gone', 'string', { ...preview, value: { String: GONE } }),
  base('words', 'string', { ...preview, value: { String: 'not a link' } }),
  base('plain', 'string', { value: { String: MOVIE } }),
])]

const answers = {
  [MOVIE]: { url: MOVIE, title: 'Life Is Beautiful (1997)', image: 'https://m.media-amazon.com/poster.jpg' },
}

const render = (options) => {
  const app = new OverseerApp()
  app.currentDocument = theDocument(options)
  app.currentFile = 'p.os'
  app.renderer.renderDocument(app.currentDocument)
  return app
}

const field = (name) => document.querySelector(`[data-path='${JSON.stringify(['p', name])}']`)
const card = (name) => field(name).querySelector('a.link-preview')
const settle = () => new Promise(r => setTimeout(r, 0))
const asked = () => invoke.mock.calls.filter(([command]) => command === 'link_preview')

describe('a link drawn as its preview', () => {
  beforeEach(() => {
    setupDOM()
    forgetLinkPreviews()
    invoke.mockReset()
    invoke.mockImplementation(async (command, args) => (command === 'link_preview' ? answers[args.url] ?? null : null))
  })

  it('is the page picture and title, opening the page', async () => {
    render()
    await settle()
    const drawn = card('movie')
    expect(drawn.hidden).toBe(false)
    expect(drawn.getAttribute('href')).toBe(MOVIE)
    expect(drawn.target).toBe('_blank')
    expect(drawn.rel).toContain('noreferrer')
    const picture = drawn.querySelector('img')
    expect(picture.getAttribute('src')).toBe('https://m.media-amazon.com/poster.jpg')
    expect(picture.referrerPolicy).toBe('no-referrer')
    expect(drawn.querySelector('.link-preview-title').textContent).toBe('Life Is Beautiful (1997)')
    expect(drawn.querySelector('.link-preview-host').textContent).toBe('imdb.com')
  })

  it('asks the server once for an address however many fields hold it', async () => {
    render()
    await settle()
    expect(asked().filter(([, args]) => args.url === MOVIE)).toHaveLength(1)
    expect(card('again').hidden).toBe(false)
  })

  it('stays the plain address for a page that cannot be read', async () => {
    render()
    await settle()
    expect(card('gone').hidden).toBe(true)
    expect(field('gone').querySelector('.field-value').textContent).toBe(GONE)
    expect(field('gone').classList.contains('link-previewed')).toBe(false)
  })

  it('asks nothing for what is not a link, nor for a string without the view', async () => {
    render()
    await settle()
    expect(asked().map(([, args]) => args.url)).not.toContain('not a link')
    expect(field('plain').querySelector('a.link-preview')).toBeNull()
  })

  it('keeps the address under the card where the field may be changed, and hides it where not', async () => {
    render({ mutable: true })
    await settle()
    expect(field('movie').classList.contains('link-previewed')).toBe(true)
    expect(field('movie').classList.contains('link-preview-fixed')).toBe(false)

    setupDOM()
    render({ mutable: false })
    await settle()
    expect(field('movie').classList.contains('link-preview-fixed')).toBe(true)
  })

  it('hides the address of a read-only field though the renderer writes its display inline', async () => {
    render({ mutable: false })
    await settle()
    expect(field('movie').classList.contains('link-preview-fixed')).toBe(true)
    expect(field('movie').querySelector('.field-value').style.display).not.toBe('')
    // jsdom lets an inline style win over `!important`, so the rule is read as written; a browser
    // gives it the last word.
    const css = readFileSync('src/styles.css', 'utf8')
    expect(css).toMatch(/\.link-previewed\.link-preview-fixed > \.field-value \{\s*display: none !important;/)
  })
})
