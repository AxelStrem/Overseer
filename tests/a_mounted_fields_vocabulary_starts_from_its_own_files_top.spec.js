import { describe, it, expect, beforeEach, vi } from 'vitest'

// A vocabulary's paths start from the top of the file the field is written in, as its formulas'
// do. A catalogue mounted into a tracker says `vocabulary="/cat/Kinds"`, and in the tracker that
// list is under the node the mount brought in, which the mount says is `cat` of its own file.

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

const kind = (tag, name, color) => Object.assign(base(tag, 'div'), {
  children: [valued('tag', 'string', tag), valued('name', 'string', name), valued('color', 'string', color)],
})

const kinds = (name, ...entries) => Object.assign(base(name, 'list'), {
  parameters: { key: { String: 'tag' } },
  children: entries,
})

const pick = (vocabulary) => valued('pick', 'enum', 'A', { vocabulary: { String: vocabulary } })

/// `tab cat` of cat.os, holding its kinds and a field picking one.
const catalogue = (vocabulary = '/cat/Kinds') => Object.assign(base('cat', 'tab'), {
  parameters: { mutable: { Boolean: true } },
  children: [kinds('Kinds', kind('A', 'Alpha', '#22c55e')), pick(vocabulary)],
})

/// host.os, which mounts `cat.os/cat` - and has a list at its own top named as the catalogue's is,
/// which the mounted field must not read.
const host = (brought, path = 'cat') => [
  Object.assign(base('host', 'tab'), {
    parameters: { mutable: { Boolean: true } },
    children: [
      Object.assign(base('cat', 'mount'), {
        parameters: { source: { String: 'cat.os/cat' }, _mount_path: { String: path }, _mount_status: { String: 'loaded' } },
        children: [brought],
      }),
    ],
  }),
  Object.assign(base('cat', 'tab'), { children: [kinds('Kinds', kind('A', 'Not this one', '#000000'))] }),
]

describe('a mounted field\'s vocabulary', () => {
  let app

  const render = (doc) => {
    app = new OverseerApp()
    app.currentDocument = doc
    app._currentText = 'TEXT'
    app.renderer.renderDocument(app.currentDocument)
    return app.renderer
  }

  const named = (renderer, field) => [...renderer.tagVocabulary(field).entries()]
    .map(([tag, known]) => [tag, known.name, known.colour])

  beforeEach(() => setupDOM())

  it('is read from the file it is written in when that file is opened itself', () => {
    const cat = catalogue()
    const renderer = render([cat])
    expect(named(renderer, cat.children[1])).toEqual([['A', 'Alpha', '#22c55e']])
  })

  it('starts from the mounted file\'s top, under the node the mount brought in', () => {
    const cat = catalogue()
    const renderer = render(host(cat))
    expect(renderer.vocabularyFor(cat.children[1])).toBe('host/cat/cat/Kinds')
    expect(named(renderer, cat.children[1])).toEqual([['A', 'Alpha', '#22c55e']])
  })

  it('reads a list of its own file by where the mount brought in a node from deeper in it', () => {
    const box = Object.assign(base('box', 'div'), { children: [kinds('Kinds', kind('A', 'Alpha', '#22c55e')), pick('/cat/box/Kinds')] })
    const renderer = render(host(box, 'cat/box'))
    expect(named(renderer, box.children[1])).toEqual([['A', 'Alpha', '#22c55e']])
  })

  it('reads a list of its own file the mount did not bring in from the records on what it brought in', () => {
    const box = Object.assign(base('box', 'div'), {
      parameters: {
        _mount_vocabularies: { String: JSON.stringify({ 'cat/Kinds': [{ key: 'A', name: 'Alpha', color: '#22c55e', icon: 'star' }] }) },
      },
      children: [pick('/cat/Kinds')],
    })
    const renderer = render(host(box, 'cat/box'))
    expect(named(renderer, box.children[0])).toEqual([['A', 'Alpha', '#22c55e']])
    const known = renderer.tagVocabulary(box.children[0]).get('A')
    expect(known.icon).toBe('star')
    expect(known.offered).toBe(true)
    expect(known.reach).toBe(null)
  })

  it('names nothing for a list of its own file the mount did not bring in and the server said nothing of', () => {
    const box = Object.assign(base('box', 'div'), { children: [pick('/cat/Kinds')] })
    const renderer = render(host(box, 'cat/box'))
    expect(named(renderer, box.children[0])).toEqual([])
  })
})
