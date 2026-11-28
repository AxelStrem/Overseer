import { describe, it, expect, beforeEach, vi } from 'vitest'

// The text editor's formatting buttons: each is an edit of the text alone - the selection
// wrapped or unwrapped, a prefix put on its lines or taken off, a heading stepped, a block
// fenced - and a press applies it to the editor's selection, as typing would, so the draft keeps
// it and one undo takes it back.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerApp } from '../src/main.js'
import { TEXT_COMMANDS, applyTextEdit } from '../src/text_commands.js'

const command = (name) => TEXT_COMMANDS.find((c) => c.name === name).run

// A text with the selection marked by `[` and `]`, or the caret by `|`; the answer is written
// the same way.
const marked = (s) => {
  if (s.includes('|')) { const at = s.indexOf('|'); return [s.replace('|', ''), at, at] }
  const from = s.indexOf('[[')
  const to = s.indexOf(']]') - 2
  return [s.replace('[[', '').replace(']]', ''), from, to]
}
const press = (name, s) => {
  const [text, from, to] = marked(s)
  const e = command(name)(text, from, to)
  const out = applyTextEdit(text, e)
  if (e.selFrom === e.selTo) return out.slice(0, e.selFrom) + '|' + out.slice(e.selFrom)
  return out.slice(0, e.selFrom) + '[[' + out.slice(e.selFrom, e.selTo) + ']]' + out.slice(e.selTo)
}

describe('the formatting commands', () => {
  it('wrap the selection in its marks, and unwrap it when it is wrapped already', () => {
    expect(press('bold', 'a [[word]] b')).toBe('a **[[word]]** b')
    expect(press('bold', 'a **[[word]]** b')).toBe('a [[word]] b')
    expect(press('bold', 'a [[**word**]] b')).toBe('a [[word]] b')
    expect(press('strikethrough', 'a [[word]]')).toBe('a ~~[[word]]~~')
    expect(press('code', '[[x + 1]]')).toBe('`[[x + 1]]`')
  })

  it('keep spaces at the ends of the selection outside the marks', () => {
    expect(press('italic', 'a[[ word ]]b')).toBe('a *[[word]]* b')
  })

  it('tell italic from bold', () => {
    expect(press('italic', '**[[word]]**')).toBe('***[[word]]***')
    expect(press('italic', '***[[word]]***')).toBe('**[[word]]**')
    expect(press('bold', '*[[word]]*')).toBe('***[[word]]***')
  })

  it('write the pair with the caret between when nothing is selected, and take it off again', () => {
    expect(press('bold', 'a |b')).toBe('a **|**b')
    expect(press('bold', 'a **|**b')).toBe('a |b')
  })

  it('make a link with its address selected', () => {
    expect(press('link', 'see [[the docs]]')).toBe('see [the docs]([[url]])')
    expect(press('link', 'see |')).toBe('see []([[url]])')
    expect(press('link', '[[https://example.org]]')).toBe('[|](https://example.org)')
  })

  it('step the heading of a line from none to three and back to none', () => {
    expect(press('heading', 'Ti|tle')).toBe('# Ti|tle')
    expect(press('heading', '# Ti|tle')).toBe('## Ti|tle')
    expect(press('heading', '## Ti|tle')).toBe('### Ti|tle')
    expect(press('heading', '### Ti|tle')).toBe('Ti|tle')
  })

  it('put a prefix on every line selected, after which the selection starts, leaving blank lines among them as they are', () => {
    expect(press('bullet', '[[one\ntwo\n\nthree]]')).toBe('- [[one\n- two\n\n- three]]')
    expect(press('quote', 'x\n[[one\ntw]]o\ny')).toBe('x\n> [[one\n> tw]]o\ny')
    expect(press('checklist', '[[milk\nbread]]')).toBe('- [ ] [[milk\n- [ ] bread]]')
    expect(press('selector', '[[Pizza\nSushi]]')).toBe('- ( ) [[Pizza\n- ( ) Sushi]]')
    expect(press('vote', '[[Cinema]]')).toBe('- (+) [[Cinema]]')
  })

  it('take the prefix off when every line has it', () => {
    expect(press('bullet', '[[- one\n- two]]')).toBe('[[one\ntwo]]')
    expect(press('checklist', '- [x] do|ne')).toBe('do|ne')
    expect(press('vote', '- (+2) Cine|ma <@ap31>')).toBe('Cine|ma <@ap31>')
  })

  it('swap one prefix for another, keeping the indentation', () => {
    expect(press('checklist', '- milk|')).toBe('- [ ] milk|')
    expect(press('bullet', '  - [x] milk|')).toBe('  - milk|')
    expect(press('selector', '[[- one\n1. two\n> three]]')).toBe('- ( ) [[one\n- ( ) two\n- ( ) three]]')
  })

  it('count a numbered list up, on from a numbered line above it', () => {
    expect(press('numbered', '[[one\ntwo\nthree]]')).toBe('1. [[one\n2. two\n3. three]]')
    expect(press('numbered', '1. one\n2. two\nthr|ee')).toBe('1. one\n2. two\n3. thr|ee')
    expect(press('numbered', '[[1. one\n2. two]]')).toBe('[[one\ntwo]]')
  })

  it('leave out a line the selection only reaches the start of', () => {
    expect(press('bullet', '[[one\n]]two')).toBe('- [[one\n]]two')
  })

  it('fence a code block, and take the fences off again', () => {
    expect(press('codeblock', 'a\n[[x = 1\ny = 2]]\nb')).toBe('a\n```\n[[x = 1\ny = 2]]\n```\nb')
    expect(press('codeblock', 'a\n```\n[[x = 1\ny = 2]]\n```\nb')).toBe('a\n[[x = 1\ny = 2]]\nb')
    expect(press('codeblock', '|')).toBe('```\n|\n```')
  })
})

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

const aDocument = () => [Object.assign(base('p', 'tab'), {
  parameters: { mutable: { Boolean: true } },
  children: [Object.assign(base('note', 'text'), {
    parameters: { value: { String: 'buy milk' }, markdown: { Boolean: true } },
  })],
})]

describe('the toolbar of the text editor', () => {
  let textarea

  beforeEach(() => {
    setupDOM()
    const app = new OverseerApp()
    window.app = app
    app.currentDocument = aDocument()
    app._currentText = 'TEXT'
    app.renderer.renderDocument(app.currentDocument)
    document.querySelector('.text-content').dispatchEvent(new window.MouseEvent('dblclick', { bubbles: true }))
    textarea = document.querySelector('textarea.markdown-editor')
  })

  const button = (name) => document.querySelector(`.markdown-format-bar [data-command="${name}"]`)

  it('draws a button with its icon and title for every command', () => {
    const drawn = Array.from(document.querySelectorAll('.markdown-format-bar .format-btn'))
    expect(drawn.map((b) => b.dataset.command)).toEqual(TEXT_COMMANDS.map((c) => c.name))
    expect(button('bold').title).toBe('Bold (Ctrl+B)')
    expect(button('bold').type).toBe('button')
    expect(button('vote').querySelector('.icon').dataset.icon).toBe('vote')
  })

  it('applies a press to the selection, says it as typing does, and keeps the focus', () => {
    let said = 0
    textarea.addEventListener('input', () => { said += 1 })
    textarea.setSelectionRange(4, 8)
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    button('bold').dispatchEvent(down)
    expect(down.defaultPrevented).toBe(true)
    button('bold').click()
    expect(textarea.value).toBe('buy **milk**')
    expect([textarea.selectionStart, textarea.selectionEnd]).toEqual([6, 10])
    expect(said).toBe(1)
    button('checklist').click()
    expect(textarea.value).toBe('- [ ] buy **milk**')
  })

  it('answers Ctrl+B and Cmd+I', () => {
    textarea.setSelectionRange(0, 3)
    const bold = new KeyboardEvent('keydown', { key: 'b', ctrlKey: true, bubbles: true, cancelable: true })
    textarea.dispatchEvent(bold)
    expect(bold.defaultPrevented).toBe(true)
    expect(textarea.value).toBe('**buy** milk')
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'i', metaKey: true, bubbles: true, cancelable: true }))
    expect(textarea.value).toBe('***buy*** milk')
  })

  it('is hidden in Preview', () => {
    document.querySelector('.mode-toggle-btn').click()
    expect(document.querySelector('.markdown-format-bar').style.display).toBe('none')
    document.querySelector('.mode-toggle-btn').click()
    expect(document.querySelector('.markdown-format-bar').style.display).toBe('')
  })
})
