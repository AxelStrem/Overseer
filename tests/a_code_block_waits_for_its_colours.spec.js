import { describe, expect, it, vi } from 'vitest'

// What colours code is fetched when a text first holds a block to colour. The block is drawn
// plain until then, and coloured in its place.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
const library = vi.hoisted(() => ({ asked: 0 }))
vi.mock('../src/renderer/code_colours.js', async (original) => { library.asked++; return original() })
import { OverseerRenderer } from '../src/renderer.js'
import { CODE_LANGUAGES, loadCodeColours } from '../src/renderer/shared.js'

const renderer = new OverseerRenderer()
const draw = (text) => {
  const holder = document.createElement('div')
  holder.innerHTML = renderer.renderMarkdown(text)
  renderer.wakeControls(holder, null)
  return holder
}
const coloured = (el) => el.querySelectorAll('pre code span[class^="hljs-"]').length

describe('a code block drawn before what colours it is here', () => {
  it('fetches nothing for a text with no code to colour', async () => {
    draw('words and `code`\n\n```text\nplain\n```\n\n```brainfudge\n+-\n```\n\n```\n' + 'long '.repeat(5000) + '\n```')
    await new Promise((resolve) => setTimeout(resolve))
    expect(library.asked).toBe(0)
  })

  it('is plain at first and coloured in its place, its text the same', async () => {
    const written = 'fn main() { let a = "<b> & <icon=clock>"; }\n'
    const el = draw('```rust\n' + written + '```\n\n```\nint x = 0;\nreturn x;\n```\n\n```text\nint x = 0;\n```')
    const [rust, guessed, plain] = el.querySelectorAll('pre code')
    expect(coloured(el)).toBe(0)
    expect(rust.className).toBe('hljs language-rust')
    expect(rust.textContent).toBe(written)

    await loadCodeColours()
    await Promise.resolve()
    expect(library.asked).toBe(1)
    expect(rust.querySelector('.hljs-keyword').textContent).toBe('fn')
    expect(rust.textContent).toBe(written)
    expect(rust.querySelector('b')).toBeNull()
    expect(guessed.querySelector('span')).not.toBeNull()
    expect(plain.querySelector('span')).toBeNull()
    expect(coloured(draw('```js\nconst a = 1\n```'))).toBeGreaterThan(0)
  })

  it('is fetched for every language it can colour, by every name', async () => {
    const { languageNames } = await loadCodeColours()
    const plain = ['plaintext', 'text', 'txt']
    expect([...CODE_LANGUAGES].sort()).toEqual(languageNames().filter((name) => !plain.includes(name)).sort())
  })
})
