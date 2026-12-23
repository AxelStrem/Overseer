import { describe, it, expect, beforeEach, vi } from 'vitest'

// The text editor's formatted view: CodeMirror over the text's own markdown, its marks hidden
// off the lines the selection touches and shown on them. It opens the first time and whenever it
// was the view used last, edits only the string - a text saved untouched is the text it was,
// byte for byte - and everything the source editor does works in it: the toolbar, the drop-down
// of a chip mark, the draft.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'
import { withTextControlPressed } from '../src/renderer.js'
import { undo } from '@codemirror/commands'
import { forceParsing } from '@codemirror/language'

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

const base = (name, node_type) => ({
  name, node_type, parameters: {}, children: [], is_hierarchy_transparent: false,
  source_id: '', source_fingerprint: 1, param_order: [], authored_dash: false,
})

const valued = (name, type, value, more = {}) => Object.assign(base(name, type), {
  parameters: { value: { String: value }, ...more },
})

const item = (handle, title) => Object.assign(base(`Item__${handle}`, 'div'), {
  children: [valued('handle', 'string', handle), valued('title', 'string', title)],
})

const aDocument = (text) => [Object.assign(base('p', 'tab'), {
  parameters: { mutable: { Boolean: true } },
  children: [
    Object.assign(base('vocabulary', 'context'), {
      parameters: { value: { String: '/p/Items' }, _context_copy: { Boolean: true } },
    }),
    Object.assign(base('Items', 'list'), {
      parameters: { key: { String: 'handle' }, hidden: { Boolean: true } },
      children: [item('markdown-editor', 'Markdown Editor for text nodes')],
    }),
    valued('note', 'text', text, { markdown: { Boolean: true } }),
  ],
})]

describe('the formatted view of the text editor', () => {
  let app
  let opened = null

  // CodeMirror parses for a few milliseconds at a time and leaves the rest for later, so on a busy
  // machine the view can be read before its last lines are formatted. The source view has no parse.
  const parseAll = () => {
    const view = opened?.view
    if (view) expect(forceParsing(view, view.state.doc.length, 5000)).toBe(true)
  }

  const open = async (text) => {
    setupDOM()
    app = new OverseerApp()
    window.app = app
    app.currentDocument = aDocument(text)
    app._currentText = 'TEXT'
    app.currentFile = 'notes.os'
    app.renderer.renderDocument(app.currentDocument)
    document.querySelector('.text-content').dispatchEvent(new window.MouseEvent('dblclick', { bubbles: true }))
    const editor = document.querySelector('textarea.markdown-editor').textSurface
    await editor.ready
    opened = editor
    parseAll()
    return editor
  }
  const shown = () => document.querySelector('.markdown-formatted .cm-content').textContent
  const lineOf = (n) => {
    parseAll()
    return document.querySelectorAll('.markdown-formatted .cm-line')[n]
  }

  beforeEach(() => {
    // jsdom lays nothing out; CodeMirror measures the text through ranges.
    const none = () => ({ left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0 })
    Range.prototype.getClientRects = () => []
    Range.prototype.getBoundingClientRect = none
    localStorage.removeItem('overseer.textEditor.view')
    sessionStorage.clear()
  })

  it('opens the first time, in place of the textarea', async () => {
    const editor = await open('plain')
    expect(editor.formatted).toBe(true)
    expect(document.querySelector('textarea.markdown-editor').style.display).toBe('none')
    expect(document.querySelector('.view-toggle-btn').textContent).toBe('Source')
    expect(shown()).toBe('plain')
  })

  it('hides the marks off the lines the selection touches and shows them on them', async () => {
    const editor = await open('**bold** and *it* ~~gone~~ `code`\n# Heading\n> said\n[docs](https://x.org)\nend')
    editor.setSelectionRange(editor.value.length, editor.value.length)
    expect(lineOf(0).textContent).toBe('bold and it gone code')
    expect(lineOf(0).querySelector('.cm-ov-strong').textContent).toBe('bold')
    expect(lineOf(0).querySelector('.cm-ov-em').textContent).toBe('it')
    expect(lineOf(0).querySelector('.cm-ov-strike').textContent).toBe('gone')
    expect(lineOf(0).querySelector('.cm-ov-code').textContent).toBe('code')
    expect(lineOf(1).textContent).toBe('Heading')
    expect(lineOf(1).classList.contains('cm-ov-h1')).toBe(true)
    expect(lineOf(2).textContent).toBe('said')
    expect(lineOf(2).classList.contains('cm-ov-quote')).toBe(true)
    expect(lineOf(3).textContent).toBe('docs')
    editor.setSelectionRange(3, 3)
    expect(lineOf(0).textContent).toBe('**bold** and *it* ~~gone~~ `code`')
    expect(lineOf(1).textContent).toBe('Heading')
  })

  it('gives back the text it was given, byte for byte, untouched or with one letter added', async () => {
    const text = 'a  *b*  \r\n\r\n- [ ] task <#markdown-editor>\r\n<icon=star> end\r'
    let editor = await open(text)
    expect(editor.text).toBe(text)
    editor.view.dispatch({ changes: { from: 1, insert: 'x' } })
    expect(editor.text).toBe('ax' + text.slice(1))

    editor = await open('one\ntwo')
    editor.view.dispatch({ changes: { from: 3, insert: '!' } })
    expect(editor.value).toBe('one!\ntwo')
  })

  it('applies a toolbar press as one change, which one undo takes back', async () => {
    const editor = await open('buy milk')
    editor.setSelectionRange(4, 8)
    document.querySelector('.markdown-format-bar [data-command="bold"]').click()
    expect(editor.value).toBe('buy **milk**')
    expect([editor.selectionStart, editor.selectionEnd]).toEqual([6, 10])
    const key = new KeyboardEvent('keydown', { key: 'i', ctrlKey: true, bubbles: true, cancelable: true })
    editor.view.contentDOM.dispatchEvent(key)
    expect(key.defaultPrevented).toBe(true)
    expect(editor.value).toBe('buy ***milk***')
    undo(editor.view)
    undo(editor.view)
    expect(editor.value).toBe('buy milk')
  })

  it('offers the vocabulary of a chip mark typed, and Enter picks into the view', async () => {
    const editor = await open('')
    editor.view.dispatch({ changes: { from: 0, insert: 'see #ma' }, selection: { anchor: 7 } })
    expect(Array.from(document.querySelectorAll('.mark-option')).map((o) => o.dataset.key)).toEqual(['markdown-editor'])
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })
    editor.view.contentDOM.dispatchEvent(enter)
    expect(enter.defaultPrevented).toBe(true)
    expect(editor.value).toBe('see <#markdown-editor>')
  })

  it('keeps the draft of what is typed in it', async () => {
    const editor = await open('draft')
    editor.view.dispatch({ changes: { from: 5, insert: 's' } })
    const kept = JSON.parse(sessionStorage.getItem('overseer.draft:notes.os'))
    expect(kept.text).toBe('drafts')
  })

  it('switches to the source with the text and selection, and opens next time in the view used last', async () => {
    let editor = await open('one two')
    editor.setSelectionRange(4, 7)
    document.querySelector('.view-toggle-btn').click()
    const textarea = document.querySelector('textarea.markdown-editor')
    expect(editor.formatted).toBe(false)
    expect(document.querySelector('.markdown-formatted')).toBeNull()
    expect(textarea.style.display).toBe('')
    expect([textarea.selectionStart, textarea.selectionEnd]).toEqual([4, 7])
    expect(localStorage.getItem('overseer.textEditor.view')).toBe('source')
    expect(document.querySelector('.view-toggle-btn').textContent).toBe('Formatted')

    editor = await open('again')
    expect(editor.formatted).toBe(false)
    document.querySelector('.view-toggle-btn').click()
    await Promise.resolve()
    await new Promise((r) => setTimeout(r, 0))
    expect(editor.formatted).toBe(true)
    expect(localStorage.getItem('overseer.textEditor.view')).toBe('formatted')
  })

  it('saves what the view holds, and Escape closes it unsaved', async () => {
    let editor = await open('kept')
    editor.view.dispatch({ changes: { from: 4, insert: '!' } })
    const save = new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true, cancelable: true })
    editor.view.contentDOM.dispatchEvent(save)
    expect(save.defaultPrevented).toBe(true)
    expect(editor.view).toBeNull()
    expect(document.querySelector('.text-content').textContent.trim()).toBe('kept!')

    editor = await open('kept')
    editor.view.dispatch({ changes: { from: 4, insert: '?' } })
    editor.view.contentDOM.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }))
    expect(document.querySelector('.markdown-editor-container')).toBeNull()
    expect(document.querySelector('.text-content').textContent.trim()).toBe('kept')
  })

  it('hides with Preview and comes back with Edit', async () => {
    const editor = await open('*a*')
    document.querySelector('.mode-toggle-btn').click()
    expect(document.querySelector('.markdown-formatted').style.display).toBe('none')
    expect(document.querySelector('.view-toggle-btn').style.display).toBe('none')
    document.querySelector('.mode-toggle-btn').click()
    expect(document.querySelector('.markdown-formatted').style.display).toBe('')
    expect(editor.formatted).toBe(true)
  })

  it('draws chips, icons and coloured spans off the lines the selection touches, and their source on them', async () => {
    const editor = await open('see <#markdown-editor> and <icon=star>\n<color=red | warm> words\nend')
    editor.setSelectionRange(editor.value.length, editor.value.length)
    const chip = lineOf(0).querySelector('.cm-ov-mark .inline-chip')
    expect(chip).not.toBeNull()
    expect(chip.dataset.tag).toBe('markdown-editor')
    expect(lineOf(0).querySelector('.cm-ov-mark .icon')).not.toBeNull()
    expect(lineOf(0).textContent).not.toContain('<#')
    const span = lineOf(1).querySelector('.cm-ov-mark .md-inline-color')
    expect(span.textContent).toBe('warm')
    expect(lineOf(1).textContent).toBe('warm words')

    editor.setSelectionRange(1, 1)
    expect(lineOf(0).textContent).toBe('see <#markdown-editor> and <icon=star>')
    expect(lineOf(0).querySelector('.cm-ov-mark')).toBeNull()
    expect(lineOf(1).querySelector('.md-inline-color')).not.toBeNull()
  })

  it('leaves as text a mark that draws nothing, and any mark written in code', async () => {
    const editor = await open('<color=no such colour | x> `<#markdown-editor>`\nend')
    editor.setSelectionRange(editor.value.length, editor.value.length)
    expect(lineOf(0).querySelector('.cm-ov-mark')).toBeNull()
    expect(lineOf(0).textContent).toBe('<color=no such colour | x> <#markdown-editor>')
  })

  it('draws a task, a selector and a vote as controls, and a click rewrites the line as one change', async () => {
    const editor = await open('- [ ] milk\n\n- ( ) tea\n- (x) coffee\n\n- (+) cake\nend')
    editor.setSelectionRange(editor.value.length, editor.value.length)
    const box = lineOf(0).querySelector('input.ov-task')
    expect(box.checked).toBe(false)
    expect(lineOf(0).textContent).toBe('milk')
    box.click()
    expect(editor.value).toBe('- [x] milk\n\n- ( ) tea\n- (x) coffee\n\n- (+) cake\nend')
    expect(lineOf(0).querySelector('input.ov-task').checked).toBe(true)
    undo(editor.view)
    expect(editor.value).toBe('- [ ] milk\n\n- ( ) tea\n- (x) coffee\n\n- (+) cake\nend')

    lineOf(2).querySelector('input.ov-choice').click()
    expect(editor.value).toBe('- [ ] milk\n\n- (x) tea\n- ( ) coffee\n\n- (+) cake\nend')
    lineOf(5).querySelector('button.ov-vote').click()
    expect(editor.value).toBe('- [ ] milk\n\n- (x) tea\n- ( ) coffee\n\n- (+1) cake\nend')
    expect(lineOf(5).querySelector('.ov-vote-count').textContent).toBe('1')
    undo(editor.view)
    undo(editor.view)
    expect(editor.value).toBe('- [ ] milk\n\n- ( ) tea\n- (x) coffee\n\n- (+) cake\nend')
    // Nothing reaches the document before Save.
    expect(document.querySelector('.text-content').textContent).toContain('milk')
    expect(app.currentDocument[0].children[2].parameters.value.String).toBe('- [ ] milk\n\n- ( ) tea\n- (x) coffee\n\n- (+) cake\nend')
  })

  it('marks the numbers of a numbered list, on every line, and no bullet', async () => {
    const editor = await open('1. one\n2. two\n\n- bullet\nend')
    editor.setSelectionRange(0, 0)
    const numbers = [...document.querySelectorAll('.markdown-formatted .cm-ov-number')].map((n) => n.textContent)
    expect(numbers).toEqual(['1.', '2.'])
    expect(lineOf(3).querySelector('.cm-ov-number')).toBeNull()
  })

  it('goes on to the next number with Enter, and Backspace after a fresh number leaves plain text', async () => {
    const editor = await open('1. one')
    editor.setSelectionRange(6, 6)
    const key = (k) => editor.view.contentDOM.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }))
    key('Enter')
    expect(editor.value).toBe('1. one\n2. ')
    key('Backspace')
    expect(editor.value).toBe('1. one\n')
    expect(document.querySelectorAll('.markdown-formatted .cm-ov-number').length).toBe(1)
  })

  it('shows a control as its source on the line the selection touches', async () => {
    const editor = await open('- [ ] milk\nend')
    editor.setSelectionRange(3, 3)
    expect(lineOf(0).querySelector('.ov-task')).toBeNull()
    expect(lineOf(0).textContent).toBe('- [ ] milk')
  })

  it('gives back every kind of mark byte for byte, untouched or with a box ticked', async () => {
    const text = '> - [x] done <@ap31>\r\n- ( ) one <#markdown-editor>\r\n- (+2) two\r\n\r\n<color=red motion=wave | hi> <icon=star> ![a](https://x.org/pic.png)\r\n'
    const editor = await open(text)
    editor.setSelectionRange(editor.value.length, editor.value.length)
    expect(document.querySelectorAll('.markdown-formatted .cm-ov-mark').length).toBeGreaterThan(2)
    expect(editor.text).toBe(text)
    lineOf(0).querySelector('input.ov-task').click()
    expect(editor.text).toBe(text.replace('[x]', '[ ]'))
  })
})

describe('a control pressed by its line', () => {
  it('ticks a task, makes a choice and gives a vote on the line named, signed when a signer is given', () => {
    const text = '- [ ] a\n- [ ] b\n\n- ( ) x\n- (x) y\n\n- (+1) v <@bob>'
    expect(withTextControlPressed(text, 'task', 1)).toBe('- [ ] a\n- [x] b\n\n- ( ) x\n- (x) y\n\n- (+1) v <@bob>')
    expect(withTextControlPressed(text, 'choice', 3, 'ap31')).toBe('- [ ] a\n- [ ] b\n\n- (x) x <@ap31>\n- ( ) y\n\n- (+1) v <@bob>')
    expect(withTextControlPressed(text, 'vote', 6, 'ap31')).toBe('- [ ] a\n- [ ] b\n\n- ( ) x\n- (x) y\n\n- (+2) v <@bob> <@ap31>')
    expect(withTextControlPressed(text, 'task', 3)).toBeNull()
    expect(withTextControlPressed(text, 'vote', 0)).toBeNull()
  })
})
