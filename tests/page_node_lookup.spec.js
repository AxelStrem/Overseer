import { describe, it, expect, vi } from 'vitest'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
import { OverseerRenderer } from '../src/renderer.js'

const field = (name, node_type, value) => ({
  name, node_type, parameters: { value }, children: [], is_hierarchy_transparent: false,
})
const div = (name, children, transparent = true) => ({
  name, node_type: 'div', parameters: {}, children, is_hierarchy_transparent: transparent,
})
const row = (...children) => div('', children)
const list = (name, key, children) => ({
  name, node_type: 'list', parameters: key ? { key: { String: key } } : {}, children, is_hierarchy_transparent: false,
})

function buildDoc() {
  return [{
    name: 't', node_type: 'tab', parameters: {}, is_hierarchy_transparent: false,
    children: [
      row(div('card', [field('title', 'string', { String: 'A' })])),
      row(div('card', [field('title', 'string', { String: 'B' })])),
      field('picked', 'string', { String: 'scan' }),
      list('Items', 'handle', [
        div('Item__1', [field('handle', 'string', { String: 'scan' }), field('points', 'int', { Integer: 1 })]),
        div('Item__2', [field('handle', 'string', { String: 'a/b' }), field('points', 'int', { Integer: 2 })]),
      ]),
      list('Log', null, [
        div('Entry__1', [field('text', 'string', { String: 'x' })]),
        div('Entry__2', [field('text', 'string', { String: 'y' })]),
      ]),
    ],
  }]
}

const valueOf = (node) => {
  const v = node && node.parameters && node.parameters.value
  return v ? Object.values(v)[0] : node ? node.name : null
}

function setUp() {
  const doc = buildDoc()
  const renderer = new OverseerRenderer()
  renderer._app = { currentDocument: doc }
  return { doc, renderer }
}

// A path the page drew, as `childPathFor` numbers it: the second of two cards each in a row of
// its own is `card#1`, and an entry is the name the server gave it.
const drawn = [
  [['t', 'card', 'title'], 'A'],
  [['t', 'card#1', 'title'], 'B'],
  [['t', 'picked'], 'scan'],
  [['t', 'Items', 'Item__2', 'points'], 2],
  [['t', 'Log', 'Entry__2', 'text'], 'y'],
]

describe('a drawn path finds the node it was drawn from', () => {
  it.each(drawn)('%j', (path, expected) => {
    const { doc, renderer } = setUp()
    expect(valueOf(renderer.findNodeByPath(doc, path))).toBe(expected)
  })

  it('and nothing where the document has nothing', () => {
    const { doc, renderer } = setUp()
    expect(renderer.findNodeByPath(doc, ['t', 'card#2'])).toBe(null)
    expect(renderer.findNodeByPath(doc, ['t', 'title'])).toBe(null)
    expect(renderer.findNodeByPath(doc, ['t', 'Items', 'Item__3'])).toBe(null)
  })

  it('and a value written by it lands on that node', () => {
    const { doc, renderer } = setUp()
    expect(renderer.updateNodeValueByPath(doc, 't/card#1/title', 'C')).toBe(true)
    expect(valueOf(doc[0].children[1].children[0].children[0])).toBe('C')
    expect(valueOf(doc[0].children[0].children[0].children[0])).toBe('A')
    expect(renderer.updateNodeValueByPath(doc, 't/card#2/title', 'D')).toBe(false)
  })
})

// An address as the API writes it: an entry of a keyed list by its key, `\` escaping a `/`.
describe('an address finds the drawn path of its node', () => {
  it.each([
    ['t/card#1/title', ['t', 'card#1', 'title']],
    ['t/Items/[scan]/points', ['t', 'Items', 'Item__1', 'points']],
    ['t/Items/[a\\/b]', ['t', 'Items', 'Item__2']],
    ['t/Log/Entry__2/text', ['t', 'Log', 'Entry__2', 'text']],
  ])('%s', (address, expected) => {
    const { renderer } = setUp()
    expect(renderer.pathOfAddress(address)).toEqual(expected)
  })

  it('and none where the document has nothing', () => {
    const { renderer } = setUp()
    expect(renderer.pathOfAddress('t/Items/[nothing]')).toBe(null)
    expect(renderer.pathOfAddress('t/Log/[x]')).toBe(null)
    expect(renderer.pathOfAddress('t/card#2')).toBe(null)
  })
})

// A link's address, read from the level the link sits at: a bare step is the link's sibling, and
// `..` goes up one level from there.
describe("a link's address finds its node", () => {
  const from = ['t', 'shown']
  it.each([
    ['/t/card#1/title', 'B', ['t', 'card#1', 'title']],
    ['card#1/title', 'B', ['t', 'card#1', 'title']],
    ['Items[1]/points', 2, ['t', 'Items', 'Item__2', 'points']],
    ['Items[key=scan]/points', 1, ['t', 'Items', 'Item__1', 'points']],
    ['Items[handle=scan]', 'Item__1', ['t', 'Items', 'Item__1']],
    ['Items/[scan]/points', 1, ['t', 'Items', 'Item__1', 'points']],
    ['/t/Items/[a\\/b]/points', 2, ['t', 'Items', 'Item__2', 'points']],
    ['Log/Entry__2/text', 'y', ['t', 'Log', 'Entry__2', 'text']],
  ])('%s', (address, expected, path) => {
    const { doc, renderer } = setUp()
    const found = renderer.resolvePathStringToNode(doc, from, address)
    expect(valueOf(found.node)).toBe(expected)
    expect(found.path).toEqual(path)
  })

  it('and `..` goes up one level', () => {
    const { doc, renderer } = setUp()
    const found = renderer.resolvePathStringToNode(doc, ['t', 'Log', 'shown'], '../card#1/title')
    expect(valueOf(found.node)).toBe('B')
  })

  it('and nothing where the document has nothing', () => {
    const { doc, renderer } = setUp()
    expect(renderer.resolvePathStringToNode(doc, from, 'card#2').node).toBe(null)
    expect(renderer.resolvePathStringToNode(doc, from, 'Items[2]').node).toBe(null)
    expect(renderer.resolvePathStringToNode(doc, from, 'Log/[x]').node).toBe(null)
    expect(renderer.resolvePathStringToNode(doc, from, 'Items/[nothing]').node).toBe(null)
  })
})
