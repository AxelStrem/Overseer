// Folding in the source editor: each `{ ... }` block - a node's children, a list entry, an action's
// body - folds to its first line. The braces are found by a scan of the text of its own rather than
// from the highlighter's tokens, since a stream language keeps no tree of blocks; the scan steps
// over strings, comments and formulas, whose braces are text. Folds are the viewer's, held in the
// editor's state and never written into the text.

import { codeFolding, foldGutter, foldKeymap, foldService } from '@codemirror/language'
import { keymap } from '@codemirror/view'

/// Each block of `text`, as `[open, close]`: the offsets of a `{` and of the `}` that closes it,
/// ordered by `open`. A brace never closed, and a `}` with nothing open, are left out, so half-typed
/// text folds what it can.
export function blockRanges(text) {
    const ranges = []
    const open = []
    const n = text.length
    let formula = 0
    let i = 0
    while (i < n) {
        const c = text[i]
        if (c === '"') {
            i++
            while (i < n && text[i] !== '"') i += text[i] === '\\' ? 2 : 1
            i++
            continue
        }
        if (c === '/' && text[i + 1] === '/') {
            const end = text.indexOf('\n', i)
            i = end < 0 ? n : end + 1
            continue
        }
        if (c === '/' && text[i + 1] === '*') {
            const end = text.indexOf('*/', i + 2)
            i = end < 0 ? n : end + 2
            continue
        }
        if (formula > 0) {
            if (c === '(') formula++
            else if (c === ')') formula--
        } else if (c === '$' && text[i + 1] === '(') {
            formula = 1
            i += 2
            continue
        } else if (c === '{') {
            open.push(i)
        } else if (c === '}' && open.length) {
            ranges.push([open.pop(), i])
        }
        i++
    }
    return ranges.sort((a, b) => a[0] - b[0])
}

// One scan for each text, however many lines the gutter asks about.
const scanned = new WeakMap()

function rangesOf(doc) {
    let ranges = scanned.get(doc)
    if (!ranges) {
        ranges = blockRanges(doc.toString())
        scanned.set(doc, ranges)
    }
    return ranges
}

/// The block a line opens: the first `{` on it that closes on a later line, folded from just after
/// it to just before its `}`.
function foldOfLine(state, lineStart, lineEnd) {
    const ranges = rangesOf(state.doc)
    let lo = 0
    let hi = ranges.length
    while (lo < hi) {
        const mid = (lo + hi) >> 1
        if (ranges[mid][0] < lineStart) lo = mid + 1
        else hi = mid
    }
    for (let k = lo; k < ranges.length && ranges[k][0] < lineEnd; k++) {
        const [from, to] = ranges[k]
        if (to > lineEnd) return { from: from + 1, to }
    }
    return null
}

// The gutter's marker, a chevron drawn by the stylesheet rather than a character, which not every
// monospace font has.
function markerDOM(open) {
    const marker = document.createElement('span')
    marker.className = `source-fold-marker ${open ? 'source-fold-open' : 'source-fold-closed'}`
    marker.title = open ? 'Fold block' : 'Unfold block'
    return marker
}

/// The editor's folding: the blocks, the gutter's markers, and Ctrl+Shift+[ / ] to fold and unfold
/// at the cursor (Ctrl+Alt+[ / ] for all).
export function overseerFolding() {
    return [
        foldService.of(foldOfLine),
        codeFolding({ placeholderText: '…' }),
        foldGutter({ markerDOM }),
        keymap.of(foldKeymap),
    ]
}
