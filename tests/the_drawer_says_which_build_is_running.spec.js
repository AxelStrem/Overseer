import { describe, it, expect, beforeEach, vi } from 'vitest'

// Under the status line, the drawer says which build of Overseer is running - its version and the
// commit it was built from - and a change of status leaves that line as it was.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { OverseerApp } from '../src/main.js'
import { buildStamp, showBuildStamp } from '../src/build_stamp.js'

function setupDOM() {
  document.body.innerHTML = `
    <nav id="drawer" class="drawer">
      <div id="status-bar" class="drawer-foot">
        <span id="status-message"></span>
        <span id="status-info"></span>
        <span id="status-version" hidden></span>
      </div>
    </nav>`
}

describe('the build stamp', () => {
  beforeEach(setupDOM)

  it('says the version and the short commit', () => {
    expect(buildStamp('0.3.3', '14de687abc').text).toBe('v0.3.3 · 14de687')
  })

  it('says the version alone when the commit is unknown', () => {
    expect(buildStamp('0.3.3', '').text).toBe('v0.3.3')
  })

  it('is drawn under the status line, with both in its hover text', () => {
    showBuildStamp(buildStamp('0.3.3', '14de687'))
    const line = document.getElementById('status-version')
    expect(line.hidden).toBe(false)
    expect(line.textContent).toBe('v0.3.3 · 14de687')
    expect(line.title).toBe('Overseer 0.3.3, commit 14de687')
  })

  it('stays hidden when the build knows neither', () => {
    showBuildStamp(buildStamp('', ''))
    expect(document.getElementById('status-version').hidden).toBe(true)
  })

  it('outlasts a change of status', () => {
    showBuildStamp(buildStamp('0.3.3', '14de687'))
    const app = new OverseerApp()
    app.setStatus('Editing: tasks.os', 'All changes saved', 'success')
    expect(document.getElementById('status-info').textContent).toBe('All changes saved')
    expect(document.getElementById('status-version').textContent).toBe('v0.3.3 · 14de687')
  })
})
