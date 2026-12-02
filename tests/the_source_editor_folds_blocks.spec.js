import { describe, it, expect } from 'vitest'
import { EditorState } from '@codemirror/state'
import { EditorView } from '@codemirror/view'
import { foldable, foldCode, unfoldCode, foldedRanges } from '@codemirror/language'
import { blockRanges, overseerFolding } from '../src/source_folding.js'

// The source editor folds each `{ ... }` block - a node's children, a list entry, an action's body -
// and takes no brace inside a string, a comment or a formula for one.

const DOC = [
    'tab reading (label="Reading") {',          // 1
    '    list Books (entry=<Book>) {',          // 2
    '        - {',                              // 3
    '            - title = "Dune"',             // 4
    '        }',                                // 5
    '    }',                                    // 6
    '    button add (label="Add") {',           // 7
    '        on click {',                       // 8
    '            set (path="../n") = $(1)',     // 9
    '        }',                                // 10
    '    }',                                    // 11
    '    div row { int a = 1 }',                // 12
    '}',                                        // 13
    '',
].join('\n')

const stateOf = (doc) => EditorState.create({ doc, extensions: [overseerFolding()] })

const foldOn = (state, n) => {
    const line = state.doc.line(n)
    return foldable(state, line.from, line.to)
}

describe('the source editor folds blocks', () => {
    it('pairs each brace with the one that closes it, nested ones too', () => {
        const pairs = blockRanges(DOC).map(([a, b]) => [DOC[a], DOC[b], DOC.slice(0, a).split('\n').length, DOC.slice(0, b).split('\n').length])
        expect(pairs).toEqual([
            ['{', '}', 1, 13],
            ['{', '}', 2, 6],
            ['{', '}', 3, 5],
            ['{', '}', 7, 11],
            ['{', '}', 8, 10],
            ['{', '}', 12, 12],
        ])
    })

    it('folds a line that opens a block from after its brace to before the closing one', () => {
        const state = stateOf(DOC)
        for (const [opens, closes] of [[1, 13], [2, 6], [3, 5], [7, 11], [8, 10]]) {
            const open = state.doc.line(opens)
            const close = state.doc.line(closes)
            expect(foldOn(state, opens)).toEqual({ from: open.to - open.text.length + open.text.lastIndexOf('{') + 1, to: close.from + close.text.indexOf('}') })
        }
    })

    it('offers no fold on a line that opens nothing, or whose block closes on it', () => {
        const state = stateOf(DOC)
        for (const n of [4, 5, 9, 12, 13]) expect(foldOn(state, n)).toBeNull()
    })

    it('takes no brace inside a string, a comment or a formula', () => {
        const text = [
            'div a {',
            '    string s = "a { b \\" }"',
            '    text t = "one {',
            'two }"',
            '    // a { here',
            '    /* and {',
            '       } there */',
            '    int n = $(x.filter(|y| (y/s == "}")).count())',
            '}',
        ].join('\n')
        const pairs = blockRanges(text)
        expect(pairs).toEqual([[text.indexOf('{'), text.lastIndexOf('}')]])
        const state = stateOf(text)
        expect(foldOn(state, 1)).toEqual({ from: text.indexOf('{') + 1, to: text.lastIndexOf('}') })
        for (const n of [2, 3, 4, 5, 6, 7, 8]) expect(foldOn(state, n)).toBeNull()
    })

    it('folds what it can in half-typed text', () => {
        const text = 'div a {\n    div b {\n        int n = 1\n    }\n}\n}\ndiv c {\n'
        expect(() => blockRanges(text)).not.toThrow()
        expect(blockRanges(text).length).toBe(2)
        const state = stateOf(text)
        expect(foldOn(state, 1)).not.toBeNull()
        expect(foldOn(state, 7)).toBeNull()
        expect(() => blockRanges('"never closed { \n /* nor this {')).not.toThrow()
        expect(blockRanges('"never closed { \n /* nor this {')).toEqual([])
    })

    it('folds and unfolds at the cursor, leaving the text as it was', () => {
        const view = new EditorView({ state: stateOf(DOC), parent: document.body })
        view.dispatch({ selection: { anchor: view.state.doc.line(2).from + 4 } })
        expect(foldCode(view)).toBe(true)
        const folds = []
        foldedRanges(view.state).between(0, view.state.doc.length, (from, to) => { folds.push([from, to]) })
        expect(folds).toEqual([[foldOn(view.state, 2).from, foldOn(view.state, 2).to]])
        expect(view.state.doc.toString()).toBe(DOC)
        expect(unfoldCode(view)).toBe(true)
        expect(foldedRanges(view.state).size).toBe(0)
        view.destroy()
    })
})
