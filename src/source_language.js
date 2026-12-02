/// Overseer's own text, coloured in the source editor (source_editor.js).
///
/// A stream tokenizer rather than a grammar: it colours what it can tell from a line and the little
/// it carries across lines - a `/* */` comment, a string, a formula and a parameter list may each
/// run over several - and never refuses text, so a half-typed document still colours. The words it
/// knows are the specification's node types, actions and events.

import { StreamLanguage, HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { tags as t } from '@lezer/highlight'

const TYPES = new Set([
    'tab', 'div', 'list', 'grid', 'array', 'calendar', 'string', 'textbox', 'text', 'tags', 'enum',
    'int', 'float', 'date', 'timestamp', 'bool', 'button', 'chart', 'image', 'audio', 'mark', 'mount',
    'context', 'plot',
])

const ACTIONS = new Set([
    'set', 'inc', 'dec', 'toggle', 'clear', 'append', 'prepend', 'ensure_in_list', 'set_in_list',
    'remove', 'move', 'sort', 'clear_list', 'if', 'each', 'press', 'refuse', 'start_editing', 'fold',
    'unfold', 'toggle_fold', 'narrow', 'call', 'load_mount', 'unload_mount',
])

const BOOLS = new Set(['true', 'false'])
const ATOMS = new Set(['null', 'none'])

const WORD = /^[A-Za-z_][\w-]*/
// A number outside a formula may carry a unit, `120px`, `20%`.
const NUMBER = /^-?\d+(\.\d+)?(%|[a-z]+)?/
const FORMULA_NUMBER = /^\d+(\.\d+)?/

function startState() {
    return {
        comment: false,  // inside `/* */`
        string: false,   // inside a string that has not closed yet
        formula: 0,      // parentheses open inside `$( )`, the formula's own counted
        params: 0,       // parentheses open around a node's parameters
        head: true,      // nothing but a dash yet on this line
        name: false,     // the next word is a node's name: a type or a template came before it
        field: false,    // the next word is an entry's field: a dash came before it
        event: false,    // the next word is an event: `on` came before it
    }
}

function readString(stream, state) {
    let escaped = false
    while (!stream.eol()) {
        const c = stream.next()
        if (escaped) escaped = false
        else if (c === '\\') escaped = true
        else if (c === '"') { state.string = false; return 'string' }
    }
    state.string = true
    return 'string'
}

function readComment(stream, state) {
    if (stream.skipTo('*/')) { stream.pos += 2; state.comment = false }
    else { stream.skipToEnd(); state.comment = true }
    return 'comment'
}

function formulaToken(stream, state) {
    if (stream.match(FORMULA_NUMBER)) return 'number'
    const word = stream.match(WORD)
    if (word) {
        if (BOOLS.has(word[0])) return 'bool'
        if (ATOMS.has(word[0])) return 'atom'
        return 'variableName'
    }
    const c = stream.next()
    if (c === '(') { state.formula++; return 'paren' }
    if (c === ')') {
        state.formula--
        return state.formula === 0 ? 'formula' : 'paren'
    }
    if ('+-*/%<>=!&|?:'.includes(c)) return 'operator'
    return 'punctuation'
}

function token(stream, state) {
    if (stream.sol()) state.head = true
    if (state.comment) return readComment(stream, state)
    if (state.string) return readString(stream, state)
    if (stream.eatSpace()) return null
    if (stream.match('//')) { stream.skipToEnd(); return 'comment' }
    if (stream.match('/*')) return readComment(stream, state)
    if (stream.peek() === '"') { stream.next(); state.head = false; return readString(stream, state) }
    if (state.formula > 0) return formulaToken(stream, state)

    const head = state.head
    state.head = false
    if (stream.match('$(')) { state.formula = 1; state.name = state.field = false; return 'formula' }

    // An entry's dash stands where a type would, `-` for one the template gives.
    if (head && stream.match(/^-(?=\s|\{|$)/)) { state.head = true; state.field = true; return 'dash' }

    if (stream.peek() === '<') {
        // `<Card, Fancy>`, `<Catalog/[apple]>`: to the `>` that closes it, read as one name.
        let depth = 0
        while (!stream.eol()) {
            const c = stream.next()
            if (c === '<') depth++
            else if (c === '>' && --depth === 0) break
        }
        if (head && state.params === 0) state.name = true
        state.field = false
        return 'template'
    }

    if (stream.match(/^#[0-9a-fA-F]{3,8}\b/)) return 'atom'
    if (stream.match(NUMBER)) return 'number'

    const word = stream.match(WORD)
    if (word) {
        const w = word[0]
        if (state.params > 0) {
            if (stream.match(/^\s*=/, false)) return 'parameter'
            if (BOOLS.has(w)) return 'bool'
            return 'atom'
        }
        if (state.event) { state.event = false; return 'keyword' }
        if (state.field) { state.field = false; return 'field' }
        if (state.name) { state.name = false; return 'name' }
        if (BOOLS.has(w)) return 'bool'
        if (ATOMS.has(w)) return 'atom'
        if (head && w === 'on') { state.event = true; return 'keyword' }
        if (head && TYPES.has(w)) { state.name = true; return 'type' }
        if (head && ACTIONS.has(w)) return 'keyword'
        return 'variableName'
    }

    const c = stream.next()
    state.name = state.field = false
    if (c === '(') { state.params++; return 'paren' }
    if (c === ')') { if (state.params > 0) state.params--; return 'paren' }
    if (c === '{' || c === '}') return 'brace'
    if (c === '=') return 'operator'
    return 'punctuation'
}

export const overseerLanguage = StreamLanguage.define({
    name: 'overseer',
    startState,
    token,
    languageData: {
        commentTokens: { line: '//', block: { open: '/*', close: '*/' } },
    },
    tokenTable: {
        comment: t.comment,
        string: t.string,
        number: t.number,
        bool: t.bool,
        atom: t.atom,
        type: t.typeName,
        dash: t.typeName,
        template: t.className,
        keyword: t.keyword,
        name: t.definition(t.variableName),
        field: t.propertyName,
        parameter: t.attributeName,
        formula: t.meta,
        variableName: t.variableName,
        operator: t.operator,
        paren: t.paren,
        brace: t.brace,
        punctuation: t.punctuation,
    },
})

// The theme's own colours, so the source follows the page into dark and back.
const overseerHighlightStyle = HighlightStyle.define([
    { tag: t.comment, color: 'var(--ov-muted)', fontStyle: 'italic' },
    { tag: [t.typeName, t.keyword], color: 'var(--ov-accent)', fontWeight: '600' },
    { tag: t.className, color: 'var(--ov-accent)' },
    { tag: t.string, color: 'var(--ov-success)' },
    { tag: [t.number, t.bool, t.atom], color: 'var(--ov-warning)' },
    { tag: t.attributeName, color: 'var(--ov-muted)' },
    { tag: t.meta, color: 'var(--ov-danger)', fontWeight: '600' },
    { tag: t.definition(t.variableName), fontWeight: '600' },
])

export const overseerHighlight = syntaxHighlighting(overseerHighlightStyle)
