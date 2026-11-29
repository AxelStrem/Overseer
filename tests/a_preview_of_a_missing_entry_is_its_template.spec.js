import { describe, it, expect, beforeEach, vi } from 'vitest'

// A link to an entry a list does not have yet is drawn as a preview made from the list's
// template, with its key filled in. What else it shows is what the template says - the page
// knows no document's fields by name, and fills in none of them from the entries around it.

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

const base = (name, node_type, parameters = {}, children = []) => ({
  name, node_type, parameters, children, is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const day = (name, date, weight) => base(name, 'div', {}, [
  base('date', 'date', { value: { Date: date } }),
  base('weight', 'float', { value: weight === null ? { Null: null } : { Float: weight } }),
  base('intake', 'list', {}, []),
  base('total_calories', 'int', {}),
])

describe('a preview of a missing entry is its template', () => {
  let app
  let list
  let roots

  beforeEach(() => {
    setupDOM()
    app = new OverseerApp()
    list = base('History', 'list', { entry: { Template: '<Day>' }, key: { String: 'date' } }, [
      day('2026-11-20', '2026-11-20', 71.5),
    ])
    roots = [base('t', 'tab', {}, [
      base('', 'div', { hidden: { Boolean: true } }, [day('Day', '2026-01-01', null)]),
      list,
    ])]
  })

  const field = (preview, name) => preview.children.find((c) => c.name === name)

  it('takes no weight from the entry before it, nor any made-up one', () => {
    const preview = app.renderer._buildPhantomItemPreview(roots, list, 'Day', 'date', '2026-11-28')
    const weight = field(preview, 'weight')
    expect(weight.parameters._computed_value).toBeUndefined()
    expect(weight.parameters._computed_fallback).toBeUndefined()
  })

  it('works out no total for an empty list beside it', () => {
    const preview = app.renderer._buildPhantomItemPreview(roots, list, 'Day', 'date', '2026-11-28')
    expect(field(preview, 'total_calories').parameters._computed_value).toBeUndefined()
  })

  it('fills in the key it was asked for', () => {
    const preview = app.renderer._buildPhantomItemPreview(roots, list, 'Day', 'date', '2026-11-28')
    expect(Object.values(field(preview, 'date').parameters.value)).toEqual(['2026-11-28'])
  })
})
