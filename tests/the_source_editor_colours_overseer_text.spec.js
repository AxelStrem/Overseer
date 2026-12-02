import { describe, it, expect } from 'vitest'
import { highlightTree, classHighlighter, tagHighlighter, tags } from '@lezer/highlight'
import { overseerLanguage } from '../src/source_language.js'

// The source editor's colours: each piece of a document's text is read as what the specification
// says it is, and what runs over several lines - a comment, a formula, a string - is carried on.

// The stock classes call a parameter's name a property's; it is told apart by a class of its own.
const HIGHLIGHTERS = [classHighlighter, tagHighlighter([{ tag: tags.attributeName, class: 'tok-attributeName' }])]

function colours(text) {
    const tree = overseerLanguage.parser.parse(text)
    const spans = []
    highlightTree(tree, HIGHLIGHTERS, (from, to, classes) => {
        spans.push({ text: text.slice(from, to), classes })
    })
    return spans
}

function kindOf(text, piece, nth = 0) {
    const found = colours(text).filter((span) => span.text === piece)
    expect(found.length, `"${piece}" is one token`).toBeGreaterThan(nth)
    return found[nth].classes
}

describe('the source editor colours Overseer text', () => {
    const FIELD = 'string title (label="Title", width=20%, mutable=true) = ""\n'

    it('reads a field as its type, its name, its parameters and its value', () => {
        expect(kindOf(FIELD, 'string')).toBe('tok-typeName')
        expect(kindOf(FIELD, 'title')).toBe('tok-variableName tok-definition')
        expect(kindOf(FIELD, 'label')).toBe('tok-propertyName tok-attributeName')
        expect(kindOf(FIELD, '"Title"')).toBe('tok-string')
        expect(kindOf(FIELD, '20%')).toBe('tok-number')
        expect(kindOf(FIELD, 'true')).toBe('tok-bool')
    })

    it('reads a template reference as one name, and the node after it as named', () => {
        const text = 'list Books (entry=<Book>, key="title") { }\n<Card, Fancy> c { }\n'
        expect(kindOf(text, 'list')).toBe('tok-typeName')
        expect(kindOf(text, 'Books')).toBe('tok-variableName tok-definition')
        expect(kindOf(text, '<Book>')).toBe('tok-className')
        expect(kindOf(text, '<Card, Fancy>')).toBe('tok-className')
        expect(kindOf(text, 'c')).toBe('tok-variableName tok-definition')
    })

    it('reads an entry dash in a type\'s place, and the word after it as a field', () => {
        const text = '    - {\n        - title = "Dune"\n        - pages = 412\n    }\n'
        expect(kindOf(text, '-', 0)).toBe('tok-typeName')
        expect(kindOf(text, '-', 1)).toBe('tok-typeName')
        expect(kindOf(text, 'title')).toBe('tok-propertyName')
        expect(kindOf(text, '412')).toBe('tok-number')
    })

    it('reads a formula to the parenthesis that closes it, nested ones and strings included', () => {
        const text = 'int n = $(Books.filter(|x| (x/left > 0)).count() + 1)\nint m = 2\n'
        const spans = colours(text)
        const metas = spans.filter((span) => span.classes === 'tok-meta').map((span) => span.text)
        expect(metas).toEqual(['$(', ')'])
        expect(kindOf(text, 'Books')).toBe('tok-variableName')
        expect(kindOf(text, '>')).toBe('tok-operator')
        expect(kindOf(text, 'int', 1)).toBe('tok-typeName')
        expect(kindOf(text, 'm')).toBe('tok-variableName tok-definition')
    })

    it('carries a formula, a string and a block comment over the lines they span', () => {
        const text = 'int n = $(\n    a + 1\n)\n/* one\nint not = 1\n*/\nstring s = "first\nstring still"\nint after = 3\n'
        expect(kindOf(text, 'a')).toBe('tok-variableName')
        expect(kindOf(text, 'int not = 1')).toBe('tok-comment')
        expect(kindOf(text, 'string still"')).toBe('tok-string')
        expect(kindOf(text, 'after')).toBe('tok-variableName tok-definition')
    })

    it('reads actions and events as keywords, and line comments as comments', () => {
        const text = 'button b {\n    on click {\n        set (path="../read") = $(../pages) // why\n    }\n}\n'
        expect(kindOf(text, 'button')).toBe('tok-typeName')
        expect(kindOf(text, 'on')).toBe('tok-keyword')
        expect(kindOf(text, 'click')).toBe('tok-keyword')
        expect(kindOf(text, 'set')).toBe('tok-keyword')
        expect(kindOf(text, 'path')).toBe('tok-propertyName tok-attributeName')
        expect(kindOf(text, '// why')).toBe('tok-comment')
    })
})
