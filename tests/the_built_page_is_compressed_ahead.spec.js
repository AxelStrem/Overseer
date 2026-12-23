// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { brotliDecompressSync, gunzipSync } from 'node:zlib'
import { precompressPage } from '../src/precompress.mjs'

describe('the built page is compressed ahead', () => {
  let dir
  const put = (name, text) => {
    fs.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true })
    fs.writeFileSync(path.join(dir, name), text)
  }
  beforeEach(() => { dir = fs.mkdtempSync(path.join(os.tmpdir(), 'overseer-page-')) })
  afterEach(() => { fs.rmSync(dir, { recursive: true, force: true }) })

  it('puts copies that unpack to the same bytes beside scripts, styles and the icon names', () => {
    const files = { 'assets/page.js': 'let a = 1\n'.repeat(50), 'assets/page.css': 'a { color: red }', 'icons/index.json': '["eye"]' }
    for (const [name, text] of Object.entries(files)) put(name, text)
    expect(precompressPage(dir)).toBe(3)
    for (const [name, text] of Object.entries(files)) {
      expect(brotliDecompressSync(fs.readFileSync(path.join(dir, `${name}.br`))).toString()).toBe(text)
      expect(gunzipSync(fs.readFileSync(path.join(dir, `${name}.gz`))).toString()).toBe(text)
    }
  })

  it('leaves single icons and files that are compressed already alone', () => {
    put('icons/eye.svg', '<svg/>')
    put('assets/font.woff2', 'packed')
    expect(precompressPage(dir)).toBe(0)
    expect(fs.readdirSync(path.join(dir, 'icons'))).toEqual(['eye.svg'])
  })

  it('does nothing for a build that wrote no page', () => {
    expect(precompressPage(dir)).toBe(0)
  })
})
