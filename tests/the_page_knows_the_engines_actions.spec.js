import { describe, it, expect, beforeEach, vi } from 'vitest'
import { readFileSync } from 'node:fs'

// The page keeps its own list of action names, to know an action statement from something to
// draw. It had drifted from the engine's: names the engine never had, and none of `prepend`,
// `set_in_list`, `if`, `each` and the rest. And a button whose `toggle_fold` sat inside an `if`
// or an `each` was not drawn pressed while its div was open, because only the direct children of
// its `on click` were looked at.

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

// Every name `execute_action` and the leaf dispatch under it match on, read from actions.rs.
function enginesActionNames() {
  const source = readFileSync('src-tauri/src/actions.rs', 'utf8')
  const start = source.indexOf('match action.node_type.as_str() {')
  const end = source.indexOf('no action called', start)
  const names = new Set()
  for (const line of source.slice(start, end).split(/\r?\n/)) {
    const arm = line.match(/^ {12}("[a-z_]+"(?:\s*\|\s*"[a-z_]+")*)\s*=>/)
    if (!arm) continue
    for (const name of arm[1].matchAll(/"([a-z_]+)"/g)) names.add(name[1])
  }
  return [...names].sort()
}

let app

describe('the page and the engine', () => {
  beforeEach(() => {
    setupDOM()
    app = new OverseerApp()
  })

  it('know the same action names', () => {
    const engine = enginesActionNames()
    expect(engine).toContain('set')
    expect(engine).toContain('if')
    expect(engine).toContain('unload_mount')
    for (const name of engine) expect(app.renderer.isActionName(name), name).toBe(true)
    for (const gone of ['ensure', 'activate', 'deactivate']) expect(app.renderer.isActionName(gone), gone).toBe(false)
  })

  it('find the div a button opens inside an if or an each', () => {
    const button = (...actions) => {
      const node = base('open', 'button', {}, [base('click', 'on', {}, actions)])
      node.__overseer_path = ['t', 'row', 'open']
      return node
    }
    const fold = base('', 'toggle_fold', { path: { String: '../Talk' } })
    const inIf = button(base('', 'set', { path: { String: '../x' } }), base('', 'if', { cond: { Boolean: true } }, [fold]))
    expect(app.renderer.foldTargetOf(inIf)).toEqual(['t', 'row', 'Talk'])
    const inEach = button(base('', 'each', {}, [base('', 'if', {}, [fold])]))
    expect(app.renderer.foldTargetOf(inEach)).toEqual(['t', 'row', 'Talk'])
    expect(app.renderer.foldTargetOf(button(base('', 'set', { path: { String: '../x' } })))).toBe(null)
  })
})
