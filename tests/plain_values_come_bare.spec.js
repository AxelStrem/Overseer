import { describe, it, expect } from 'vitest'
import { bootstrapMinimalDom } from './helpers/dom'
import { plainOf, isNullValue } from '../src/renderer/shared.js'

// The server sends the page a string, an integer, a float or a boolean bare - the node's type
// says which - and Null as `{Null: null}`. The page tags what it makes itself, and the tests write
// both, so whatever reads a value takes either; what goes back to the server goes in its tag.

describe('a plain value', () => {
  it('reads the same bare as tagged', () => {
    expect(plainOf('milk')).toBe('milk')
    expect(plainOf({ String: 'milk' })).toBe('milk')
    expect(plainOf(0)).toBe(0)
    expect(plainOf({ Integer: 0 })).toBe(0)
    expect(plainOf(2.5)).toBe(2.5)
    expect(plainOf({ Float: 2.5 })).toBe(2.5)
    expect(plainOf(false)).toBe(false)
    expect(plainOf({ Boolean: false })).toBe(false)
    expect(plainOf('')).toBe('')
  })

  it('is none of Null, a date or a formula', () => {
    expect(plainOf({ Null: null })).toBeUndefined()
    expect(plainOf(null)).toBeUndefined()
    expect(plainOf({ Date: '2026-12-10' })).toBeUndefined()
    expect(plainOf({ Formula: 'a + 1' })).toBeUndefined()
    expect(isNullValue({ Null: null })).toBe(true)
    expect(isNullValue(null)).toBe(true)
    expect(isNullValue('Null')).toBe(false)
    expect(isNullValue(undefined)).toBe(false)
  })
})

const doc = (original) => [{
  name: 't', node_type: 'tab', parameters: { mutable: true }, is_hierarchy_transparent: false,
  children: [
    { name: 'count', node_type: 'int', children: [], parameters: { value: 7, mutable: 'guarded', _guarded_edit: true, _guarded_original_value: original } },
    { name: 'note', node_type: 'string', children: [], parameters: { value: 'b', mutable: 'guarded', _guarded_edit: true, _guarded_original_value: 'a' } },
    { name: 'on', node_type: 'bool', children: [], parameters: { value: true, mutable: 'guarded', _guarded_edit: true, _guarded_original_value: false } },
  ],
}]

describe('a guarded value the server sent bare', () => {
  it('goes back to the server in its tag', async () => {
    bootstrapMinimalDom()
    const { OverseerApp } = await import('../src/main.js')
    const app = new OverseerApp()
    app._adoptDocumentPreserveRoot(doc(0))
    expect(app.collectGuardedReverts(app.currentDocument)).toEqual([
      { path: 't/count', value: { Integer: 0 } },
      { path: 't/note', value: { String: 'a' } },
      { path: 't/on', value: { Boolean: false } },
    ])
  })

  it('is the same value as the one the page tagged itself', async () => {
    bootstrapMinimalDom()
    const { OverseerApp } = await import('../src/main.js')
    const app = new OverseerApp()
    expect(app.valuesEqual(5, { Integer: 5 })).toBe(true)
    expect(app.valuesEqual('a', { String: 'a' })).toBe(true)
    expect(app.valuesEqual(false, { Boolean: false })).toBe(true)
    expect(app.valuesEqual(5, { Integer: 6 })).toBe(false)
    expect(app.valuesEqual({ Null: null }, '')).toBe(false)
  })
})
