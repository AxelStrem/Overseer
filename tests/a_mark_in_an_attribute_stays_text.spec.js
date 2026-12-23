import { describe, it, expect, vi } from 'vitest'

// An image's description and a link's title are attributes, which hold text alone. A chip, an icon
// or a coloured run drawn into one ended it at the first quote: the rest of its span became
// attributes of the image, and what was left was drawn after it.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerRenderer } from '../src/renderer.js'

const draw = (text) => {
  const holder = document.createElement('div')
  holder.innerHTML = new OverseerRenderer().renderMarkdown(text)
  return holder
}
const names = (el) => el.getAttributeNames().sort()

describe('a mark in an attribute', () => {
  for (const mark of ['<#key>', '<@me>', '<icon=star>', '<color=red | hot>', '<motion=wave | hi>']) {
    it(`${mark} stays as written in an image's description`, () => {
      const holder = draw(`![a ${mark} b](https://x.y/z.png)`)
      const image = holder.querySelector('img')
      expect(image.getAttribute('alt')).toBe(`a ${mark} b`)
      expect(names(image)).toEqual(['alt', 'loading', 'referrerpolicy', 'src'])
      expect(holder.textContent.trim()).toBe('')
    })

    it(`${mark} stays as written in a link's title`, () => {
      const link = draw(`[w](https://x.y "a ${mark} b")`).querySelector('a')
      expect(link.getAttribute('title')).toBe(`a ${mark} b`)
      expect(names(link)).toEqual(['href', 'title'])
      expect(link.textContent).toBe('w')
    })
  }

  it('is still drawn in the words of a link and beside one', () => {
    const holder = draw('[see <#key> <icon=star>](https://x.y) <color=red | hot> <#other>')
    expect(holder.querySelectorAll('.inline-chip')).toHaveLength(2)
    expect(holder.querySelector('a .icon')).not.toBeNull()
    expect(holder.querySelector('.md-inline-color').textContent).toBe('hot')
  })
})
