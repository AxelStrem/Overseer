import { describe, it, expect } from 'vitest'
import { readFileSync } from 'node:fs'

// A link drawn from markdown - `[text](url)` or a bare URL - is coloured by the theme rather than
// left to the browser's blue, both in a text field's value and in the editor's preview.

const styles = readFileSync('src/styles.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')

// The body of the rule whose selector list names `selector`.
const ruleFor = (selector) => {
  for (const [, selectors, body] of styles.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (selectors.split(',').map((s) => s.trim()).includes(selector)) return body
  }
  return null
}

describe('a link in markdown', () => {
  for (const where of ['.markdown-enabled', '.markdown-preview']) {
    it(`takes the theme's accent in ${where}`, () => {
      for (const selector of [`${where} a`, `${where} a:visited`]) {
        const rule = ruleFor(selector)
        expect(rule, `no rule for ${selector}`).not.toBeNull()
        expect(rule).toMatch(/color:\s*var\(--ov-accent\)/)
      }
    })
  }
})
