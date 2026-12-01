import { describe, it, expect, beforeEach, vi } from 'vitest'

// A link proxy that says a background hands it to everything it draws of its target, real or
// phantom: the colours the target's children carry are dropped, and every descendant is
// painted through the proxy's CSS variable. A colour a formula gives is kept under a real
// target, where it was worked out, and its worked-out value dropped under a phantom, whose
// preview worked it out somewhere else.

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

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

// The target: a root with a colour of its own, a child painted outright, and one whose colour
// a formula gives.
const target = () => base('Day', 'div', { 'background-color': { String: '#112233' }, label: { String: 'A day' } }, [
  base('plain', 'div', { 'background-color': { String: '#445566' } }, [
    base('note', 'string', { value: { String: 'hello' } }),
  ]),
  base('worked', 'div', {
    'background-color': { Formula: 'x' },
    '_computed_background-color': { String: '#778899' },
  }),
])

let app, seen
const render = (proxyParameters, resolved) => {
  app = new OverseerApp()
  seen = []
  const proxy = base('View', 'div', { link: { String: '/Root/Day' }, ...proxyParameters })
  app.currentDocument = [base('Root', 'tab', {}, [proxy])]
  app._currentText = 'TEXT'
  const renderer = app.renderer
  const realRender = renderer.renderNode.bind(renderer)
  renderer.renderNode = (node, container, inherited, path) => {
    seen.push({ name: node && node.name, path, parameters: node && node.parameters })
    return realRender(node, container, inherited, path)
  }
  renderer.resolveLinkTarget = () => resolved
  renderer.renderDocument(app.currentDocument)
  return { proxy, element: document.querySelector('[data-link-proxy]') }
}
const real = () => ({ targetNode: target(), targetPath: ['Root', 'Day'], phantomPreviewNode: null, phantomMeta: null, computedLink: '/Root/Day' })
const phantom = () => ({
  targetNode: null, targetPath: null, phantomPreviewNode: target(),
  phantomMeta: { listPath: ['Root', 'Days'], keyField: 'date', keyValue: 'x', templateName: 'Day', tailSegments: [] },
  computedLink: '/Root/Day',
})
const drawn = (name) => seen.find(s => s.name === name)

describe('a link proxy hands its background to the target', () => {
  beforeEach(setupDOM)

  it('takes the target root\'s parameters it does not say itself, and lists them', () => {
    const { proxy } = render({ 'background-color': { String: '#ff0000' } }, real())
    expect(proxy.parameters.label).toEqual({ String: 'A day' })
    expect(proxy.parameters['background-color']).toEqual({ String: '#ff0000' })
    expect(proxy.parameters._injected_link_params).toContain('label')
    expect(proxy.parameters._injected_link_params).not.toContain('background-color')
  })

  it('draws a real target\'s children at their own addresses, without the colours they carry', () => {
    const { element } = render({ 'background-color': { String: '#ff0000' } }, real())
    expect(drawn('plain').path).toEqual(['Root', 'Day', 'plain'])
    expect(drawn('plain').parameters['background-color']).toBeUndefined()
    expect(drawn('worked').parameters['background-color']).toEqual({ Formula: 'x' })
    expect(drawn('worked').parameters['_computed_background-color']).toEqual({ String: '#778899' })
    expect(element.getAttribute('data-proxy-bg')).toBe('1')
    expect(element.style.getPropertyValue('--overseer-link-proxy-bg')).toBe('#ff0000')
    expect(element.getAttribute('data-link-target-path')).toBe('["Root","Day"]')
    const inside = [...element.querySelectorAll('[data-path]')]
    expect(inside.length).toBeGreaterThan(0)
    expect(inside.every(d => d.style.backgroundColor === 'var(--overseer-link-proxy-bg)')).toBe(true)
  })

  it('leaves a real target\'s colours alone when the proxy and the root say none', () => {
    const resolved = real()
    delete resolved.targetNode.parameters['background-color']
    const { element } = render({}, resolved)
    expect(drawn('plain').parameters['background-color']).toEqual({ String: '#445566' })
    expect(element.hasAttribute('data-proxy-bg')).toBe(false)
  })

  it('takes the root\'s colour as its own when it says none, and hands that on', () => {
    const { element } = render({}, real())
    expect(drawn('plain').parameters['background-color']).toBeUndefined()
    expect(element.style.getPropertyValue('--overseer-link-proxy-bg')).toBe('#112233')
  })

  it('draws a phantom under a stand-in address, on the proxy\'s colour', () => {
    const { element } = render({ 'background-color': { String: '#ff0000' } }, phantom())
    expect(drawn('plain').path.slice(0, 2)).toEqual(['Root', 'View'])
    expect(drawn('plain').path).toContain('<phantom>')
    expect(drawn('plain').parameters['background-color']).toBeUndefined()
    expect(drawn('worked').parameters['background-color']).toEqual({ Formula: 'x' })
    expect(drawn('worked').parameters['_computed_background-color']).toBeUndefined()
    expect(element.style.backgroundColor).toBe('rgb(255, 0, 0)')
    expect(element.getAttribute('data-proxy-bg')).toBe('1')
    expect(element.hasAttribute('data-link-phantom')).toBe(true)
    expect(element.hasAttribute('data-link-target-path')).toBe(false)
  })

  it('hands a phantom\'s descendants the proxy\'s colour as a colour', () => {
    const { element } = render({ 'background-color': { String: '#ff0000' } }, phantom())
    expect(element.style.getPropertyValue('--overseer-link-proxy-bg')).toBe('#ff0000')
    const inside = [...element.querySelectorAll('[data-path]')]
    expect(inside.length).toBeGreaterThan(0)
    expect(inside.every(d => d.style.backgroundColor === 'var(--overseer-link-proxy-bg)')).toBe(true)
  })

  it('hands a phantom\'s descendants the preview root\'s colour when the proxy says none', () => {
    const { element } = render({}, phantom())
    expect(element.style.getPropertyValue('--overseer-link-proxy-bg')).toBe('#112233')
  })

  it('draws a phantom that is a single field as that field', () => {
    const resolved = phantom()
    resolved.phantomPreviewNode = base('weight', 'float', { value: { Float: 70 }, link: { String: '/x' } })
    render({}, resolved)
    expect(drawn('weight')).toBeDefined()
    expect(drawn('weight').parameters.link).toBeUndefined()
  })

  it('says a link that leads nowhere instead of drawing its own children', () => {
    app = null
    const { element } = render({}, { targetNode: null, targetPath: null, phantomPreviewNode: null, phantomMeta: null })
    expect(element).toBeNull()
    expect(document.querySelector('.overseer-link-placeholder').textContent).toBe('⚠ broken link: /Root/Day')
  })
})
