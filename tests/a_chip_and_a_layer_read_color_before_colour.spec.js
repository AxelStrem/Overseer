import { describe, it, expect, beforeEach, vi } from 'vitest'

// `color` is the one spelling of a chip's and a backdrop layer's colour. `colour`, the old one, is
// still read where an entry or a layer writes nothing else, and `color` wins where both are there.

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
import { OverseerApp } from '../src/main.js'

const base = (name, node_type) => ({
  name, node_type, parameters: {}, children: [], is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const valued = (name, value) => Object.assign(base(name, 'string'), {
  parameters: { value: { String: value } },
})

const label = (tag, colours) => Object.assign(base(`Label__${tag}`, 'div'), {
  children: [valued('tag', tag), ...Object.entries(colours).map(([name, value]) => valued(name, value))],
})

const key = (name, value) => Object.assign(base(name, '-'), { parameters: { value: { String: value } } })

const block = (name, children) => Object.assign(base(name, '-'), { children })

const svgOf = (css) => decodeURIComponent(/data:image\/svg\+xml,([^"]*)/.exec(css)[1])

describe('a chip and a backdrop layer', () => {
  beforeEach(setupDOM)

  it('take a vocabulary entry\'s color, its colour where it has no color, and color over colour', () => {
    const app = new OverseerApp()
    app.currentDocument = [Object.assign(base('p', 'tab'), {
      children: [Object.assign(base('Labels', 'list'), {
        parameters: { key: { String: 'tag' } },
        children: [
          label('new', { color: '#1d4ed8' }),
          label('old', { colour: '#be123c' }),
          label('both', { color: '#15803d', colour: '#be123c' }),
        ],
      })],
    })]
    const found = app.renderer.readVocabulary('/p/Labels')
    expect(found.get('new').colour).toBe('#1d4ed8')
    expect(found.get('old').colour).toBe('#be123c')
    expect(found.get('both').colour).toBe('#15803d')
  })

  it('paint a layer\'s words in its color, and in its colour where it has no color', () => {
    const { renderer } = new OverseerApp()
    const fill = (keys) => {
      const got = renderer.backdropLayers(block('backdrop', [block('mark', [key('kind', 'text'), key('text', 'x'), ...keys])]))
      return new DOMParser().parseFromString(svgOf(got.image), 'image/svg+xml').documentElement
        .querySelector('text').getAttribute('fill')
    }
    expect(fill([key('color', '#22c55e')])).toBe('#22c55e')
    expect(fill([key('colour', '#be123c')])).toBe('#be123c')
    expect(fill([key('color', '#22c55e'), key('colour', '#be123c')])).toBe('#22c55e')
  })
})
