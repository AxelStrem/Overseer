import { describe, it, expect } from 'vitest'
import { OverseerRenderer } from '../src/renderer.js'

// The markdown library hands over a text's words as they were written, and the page escapes them:
// each once, so that nothing in them is markup and no entity shows as its letters.

const drawn = (text) => {
  const box = document.createElement('div')
  box.innerHTML = new OverseerRenderer().renderMarkdown(text)
  return box
}

describe('a text drawn as markdown', () => {
  it('shows an ampersand and quotes in an image, a link and code as they were written', () => {
    const image = drawn('![salt & "pepper"](https://e.com/a.png "a & b")').querySelector('img')
    expect(image.getAttribute('alt')).toBe('salt & "pepper"')
    expect(image.getAttribute('title')).toBe('a & b')
    const link = drawn('[salt & pepper](https://e.com/?a=1&b=2 "a & b")').querySelector('a')
    expect(link.textContent).toBe('salt & pepper')
    expect(link.getAttribute('title')).toBe('a & b')
    expect(link.getAttribute('href')).toBe('https://e.com/?a=1&b=2')
    expect(drawn('`a & <b>`').querySelector('code').textContent).toBe('a & <b>')
  })

  it('shows an address written as it stands, and links to it', () => {
    const link = drawn('<https://e.com/?a=1&b=2>').querySelector('a')
    expect(link.textContent).toBe('https://e.com/?a=1&b=2')
    expect(link.getAttribute('href')).toBe('https://e.com/?a=1&b=2')
  })

  it('draws the markdown inside a link and inside a list item', () => {
    expect(drawn('[a **b**](https://e.com)').querySelector('a strong').textContent).toBe('b')
    expect(drawn('- [ ] a **b**\n  - c').querySelector('.ov-task-text strong').textContent).toBe('b')
  })

  it('leaves two approximate numbers as they are, not struck through', () => {
    const text = drawn('`one` (~710), `two` (~690)')
    expect(text.querySelector('del')).toBeNull()
    expect(text.textContent.trim()).toBe('one (~710), two (~690)')
  })
})
