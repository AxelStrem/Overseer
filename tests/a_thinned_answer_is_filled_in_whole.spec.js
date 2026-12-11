import { describe, it, expect } from 'vitest'
import { fillThinned } from '../src/renderer/shared.js'

// The server sends an entry made from a template, after one of the same type, with only what
// differs from that one (`thin`), and the children under it against that one's children. The
// page fills every answer in as it reads it, so nothing that draws a node sees one thinned.

const day = (n, date, mood, note) => ({
  name: `Day__${n}`, node_type: 'Day',
  parameters: { layout: 'horizontal', _from_template: true, _original_type: 'div' },
  children: [
    { name: 'day', node_type: 'date', parameters: { label: 'Day', value: date } },
    { name: 'mood', node_type: 'int', parameters: { label: 'Mood', value: mood } },
    { name: 'note', node_type: 'text', parameters: { value: note } },
    { name: 'div', node_type: 'div', parameters: { layout: 'horizontal' }, is_hierarchy_transparent: true, children: [
      { name: 'good', node_type: 'bool', parameters: { label: 'Good day', mutable: false, value: { Formula: true }, _computed_value: mood > 2 } },
    ] },
  ],
})

const whole = () => [{
  name: 'journal', node_type: 'tab', parameters: { mutable: true },
  children: [{ name: 'Days', node_type: 'list', parameters: { key: 'day' }, children: [
    day(1, '2026-01-01', 3, 'first'),
    day(2, '2026-01-02', 2, 'second'),
    {
      ...day(3, '2026-01-03', 2, 'third'),
      children: [
        { name: 'day', node_type: 'date', parameters: { label: 'Day', value: '2026-01-03' } },
        { name: 'mood', node_type: 'int', parameters: { label: 'Mood', value: 2, hidden: true } },
        { name: 'note', node_type: 'text', parameters: {} },
        { name: 'extra', node_type: 'string', parameters: { value: 'only here' } },
      ],
    },
  ] }],
}]

// The same, as the server writes it for the page.
const thinned = () => [{
  name: 'journal', node_type: 'tab', parameters: { mutable: true },
  children: [{ name: 'Days', node_type: 'list', parameters: { key: 'day' }, children: [
    day(1, '2026-01-01', 3, 'first'),
    {
      name: 'Day__2', node_type: 'Day', parameters: {}, thin: true,
      children: [
        { name: 'day', node_type: 'date', parameters: { value: '2026-01-02' } },
        { name: 'mood', node_type: 'int', parameters: { value: 2 } },
        { name: 'note', node_type: 'text', parameters: { value: 'second' } },
        { name: 'div', node_type: 'div', parameters: {}, children: [
          { name: 'good', node_type: 'bool', parameters: { _computed_value: false } },
        ] },
      ],
    },
    {
      name: 'Day__3', node_type: 'Day', parameters: {}, thin: true,
      children: [
        { name: 'day', node_type: 'date', parameters: { value: '2026-01-03' } },
        { name: 'mood', node_type: 'int', parameters: { hidden: true } },
        { name: 'note', node_type: 'text', parameters: { value: null } },
        { name: 'extra', node_type: 'string', parameters: { value: 'only here' } },
      ],
    },
  ] }],
}]

describe('a thinned answer', () => {
  it('is filled in to the whole it stands for', () => {
    expect(fillThinned(thinned())).toEqual(whole())
  })

  it('is filled in wherever it sits in an answer', () => {
    const answer = { text: 'TEXT', changes: [{ node: thinned()[0] }] }
    expect(fillThinned(answer)).toEqual({ text: 'TEXT', changes: [{ node: whole()[0] }] })
  })

  it('gives each entry values of its own', () => {
    const filled = fillThinned(thinned())
    const [first, second] = filled[0].children[0].children
    second.parameters.layout = 'vertical'
    second.children[3].children[0].parameters.value.Formula = 'changed'
    expect(first.parameters.layout).toBe('horizontal')
    expect(first.children[3].children[0].parameters.value).toEqual({ Formula: true })
  })

  it('leaves an answer with nothing thinned as it was', () => {
    expect(fillThinned(whole())).toEqual(whole())
    expect(fillThinned(null)).toBe(null)
    expect(fillThinned({ text: 'TEXT' })).toEqual({ text: 'TEXT' })
  })
})
