import { describe, it, expect } from 'vitest'
import { bootstrapMinimalDom } from './helpers/dom'

function fieldDisplayEndingWith(name) {
  for (const el of Array.from(document.querySelectorAll('[data-path]'))) {
    try {
      const p = JSON.parse(el.dataset.path || '[]')
      if (Array.isArray(p) && p[p.length - 1] === name) {
        return el.querySelector('.field-value, .overseer-list-value, .text-content') || el
      }
    } catch (_) {}
  }
  return null
}

const wrapper = (parameters, children) => ({
  name: null, node_type: 'div', parameters, is_hierarchy_transparent: true, children,
})
const tab = (name, parameters, children) => ({
  name, node_type: 'tab', parameters, is_hierarchy_transparent: false, children,
})
const field = (name, value, parameters = {}) => ({
  name, node_type: 'string', parameters: { value: { String: value }, ...parameters },
  is_hierarchy_transparent: false, children: [],
})

async function appWith(doc) {
  const window = bootstrapMinimalDom()
  const { OverseerApp } = await import('../src/main.js')
  const app = new OverseerApp()
  window.app = app
  app._adoptDocumentPreserveRoot(JSON.parse(JSON.stringify(doc)))
  app.renderer.renderDocument(app.currentDocument)
  return { window, app }
}

describe('mutable on an unnamed container', () => {
  it('a mutable wrapper at the top of the document lets its fields be edited', async () => {
    const { window } = await appWith([
      wrapper({ layout: { String: 'horizontal' }, mutable: { Boolean: true } }, [field('note', 'a')]),
    ])
    const el = fieldDisplayEndingWith('note')
    expect(el).toBeTruthy()
    el.dispatchEvent(new window.MouseEvent('dblclick', { bubbles: true }))
    expect(document.querySelector('input.field-editor, textarea.field-editor')).toBeTruthy()
  })

  it('a wrapper inside a named tab decides over the tab, being closer', async () => {
    const { app } = await appWith([
      tab('main', { mutable: { Boolean: true } }, [
        wrapper({ mutable: { String: 'guarded' } }, [field('picked', 'x')]),
      ]),
    ])
    const node = app.renderer.findNodeByPath(app.currentDocument, ['main', 'picked'])
    expect(app.renderer.getEffectiveMutableMode(node)).toBe('guarded')
    expect(app.renderer._computeEffectiveMutableAtPath(app.currentDocument, ['main', 'picked'])).toBe('guarded')
  })

  it('a wrapper that says nothing lets the tab above it decide', async () => {
    const { app } = await appWith([
      tab('main', { mutable: { Boolean: true } }, [wrapper({}, [wrapper({}, [field('note', 'a')])])]),
    ])
    const node = app.renderer.findNodeByPath(app.currentDocument, ['main', 'note'])
    expect(app.renderer.getEffectiveMutableMode(node)).toBe('true')
    expect(app.renderer._computeEffectiveMutableAtPath(app.currentDocument, ['main', 'note'])).toBe('true')
  })
})
