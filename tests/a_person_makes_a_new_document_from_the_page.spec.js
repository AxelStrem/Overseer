import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'

// `new_document`: the drawer's "+ New…" in a browser. The document is made through
// `PUT /v1/source`, under whatever the server lets the viewer write there, and never over one
// already there.

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
import { makeDocument, newDocumentName, newDocumentText, runCall } from '../src/calls.js'

let sent

const answering = (status, body) => {
  sent = []
  globalThis.fetch = vi.fn(async (url, options) => {
    sent.push({ url, options })
    return { ok: status >= 200 && status < 300, status, json: async () => body }
  })
}

describe('a new document', () => {
  const realFetch = globalThis.fetch
  afterEach(() => {
    globalThis.fetch = realFetch
    delete window.__OVERSEER_HOST__
  })

  it('is named with .os when its name gives no extension', () => {
    expect(newDocumentName(' projects/notes ')).toBe('projects/notes.os')
    expect(newDocumentName('projects/notes.os')).toBe('projects/notes.os')
    expect(newDocumentName('/notes')).toBe('notes.os')
  })

  it('cannot be made without a name', () => {
    expect(() => newDocumentName('  ')).toThrow('Name the new document.')
    expect(() => newDocumentName('projects/')).toThrow('Name the new document.')
  })

  it('starts as one empty tab labelled with its file name', () => {
    expect(newDocumentText('projects/notes.os')).toBe('tab main (label="notes", mutable=true) {\n}\n')
    expect(newDocumentText('say "hi".os')).toBe('tab main (label="say hi", mutable=true) {\n}\n')
  })

  it('is written through PUT /v1/source, only if no document is there, and answers its full name', async () => {
    answering(201, { document: 'ap31/projects/notes.os', version: 'v1', created: true })
    expect(await makeDocument('projects/notes')).toBe('ap31/projects/notes.os')
    expect(sent).toHaveLength(1)
    expect(sent[0].url).toBe('/v1/source?document=projects%2Fnotes.os')
    expect(sent[0].options.method).toBe('PUT')
    expect(sent[0].options.headers['If-None-Match']).toBe('*')
    expect(sent[0].options.body).toBe('tab main (label="notes", mutable=true) {\n}\n')
  })

  it('says so when a document of that name is there already', async () => {
    answering(412, { error: 'the document is there already' })
    await expect(makeDocument('notes')).rejects.toThrow('There is a document of that name already.')
  })

  it('says the server\'s own sentence when the server refuses it', async () => {
    answering(403, { error: 'you may not write the text of this document' })
    await expect(makeDocument('bob/notes')).rejects.toThrow('you may not write the text of this document')
  })

  it('answers the sentence into the call when it fails, and sends nothing for an empty name', async () => {
    window.__OVERSEER_HOST__ = 'browser'
    answering(201, {})
    const done = await runCall({ name: 'new_document', args: { path: '' } }, {})
    expect(done).toEqual({ answer: 'Name the new document.', failed: true })
    expect(sent).toHaveLength(0)
  })

  it('starts as the text the call gives it', async () => {
    window.__OVERSEER_HOST__ = 'browser'
    answering(201, { document: 'ap31/plans.os' })
    const assign = vi.fn()
    const location = window.location
    delete window.location
    window.location = { ...location, assign }
    try {
      await runCall({ name: 'new_document', args: { path: 'plans', text: 'tab plans (label="Plans") {\n}\n' } }, {})
      expect(sent[0].options.body).toBe('tab plans (label="Plans") {\n}\n')
      expect(assign).toHaveBeenCalledTimes(1)
    } finally {
      window.location = location
    }
  })

  it('is a copy of the document it is made from', async () => {
    sent = []
    globalThis.fetch = vi.fn(async (url, options) => {
      sent.push({ url, options })
      const reading = !options || !options.method
      return reading
        ? { ok: true, status: 200, json: async () => ({ document: 'library:examples/games/life.os', text: 'tab life {\n}\n' }) }
        : { ok: true, status: 201, json: async () => ({ document: 'ap31/life.os' }) }
    })
    expect(await makeDocument('life', { from: 'library:examples/games/life.os' })).toBe('ap31/life.os')
    expect(sent[0].url).toBe('/v1/source?document=library%3Aexamples%2Fgames%2Flife.os')
    expect(sent[1].options.method).toBe('PUT')
    expect(sent[1].options.headers['If-None-Match']).toBe('*')
    expect(sent[1].options.body).toBe('tab life {\n}\n')
  })

  it('is not made when the document to copy cannot be read', async () => {
    answering(404, { error: 'no such document' })
    await expect(makeDocument('life', { from: 'library:missing.os' })).rejects.toThrow('no such document')
    expect(sent).toHaveLength(1)
  })

  it('takes a text or a source, not both', async () => {
    answering(201, {})
    await expect(makeDocument('life', { text: 'tab t {\n}\n', from: 'library:x.os' })).rejects.toThrow('not both')
    expect(sent).toHaveLength(0)
  })

  it('stays closed with open=false and answers its full name', async () => {
    window.__OVERSEER_HOST__ = 'browser'
    answering(201, { document: 'ap31/projects/game.os' })
    const assign = vi.fn()
    const location = window.location
    delete window.location
    window.location = { ...location, assign }
    try {
      const done = await runCall({ name: 'new_document', args: { path: 'projects/game', open: false } }, {})
      expect(done).toEqual({ answer: 'ap31/projects/game.os', failed: false })
      expect(assign).not.toHaveBeenCalled()
    } finally {
      window.location = location
    }
  })

  it('is not available on the desktop', async () => {
    const done = await runCall({ name: 'new_document', args: { path: 'notes' } }, {})
    expect(done).toEqual({ answer: '"new_document" is not available here', failed: true })
  })
})
