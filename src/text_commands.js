// The formatting commands of the text editor's toolbar, as edits of the text alone: each is given
// the text and the selection, `from` to `to`, and answers which stretch of the text to replace -
// `from` to `to` again - with what, `insert`, and where the selection is to be afterwards,
// `selFrom` to `selTo`, counted in the text as it is after the edit. Nothing here touches the
// page, so that the source editor and the formatted view apply the same commands.

const edit = (from, to, insert, selFrom, selTo = selFrom) => ({ from, to, insert, selFrom, selTo })

/// How many times `ch` repeats from `at` going forward, or going back with `step` -1.
const runOf = (text, at, ch, step) => {
    let n = 0
    for (let i = step > 0 ? at : at - 1; i >= 0 && i < text.length && text[i] === ch; i += step) n += 1
    return n
}

/// Whether a run of `run` asterisks holds the mark of `n` of them: italic is an odd run (`*`, or
/// `***` around a bold italic), bold any run of two or more - so a bold text is not taken for an
/// italic one.
const runHolds = (mark, run) => {
    if (mark[0] !== '*') return run >= mark.length
    return mark.length === 1 ? run % 2 === 1 : run >= 2
}

/// Wraps the selection in `mark` - `**` for bold - or, when it is wrapped in it already, inside or
/// just outside the selection, takes the mark off. With nothing selected it writes the pair and
/// puts the caret between them. Spaces at the selection's ends stay outside the marks, where
/// markdown wants them.
export function wrapIn(mark) {
    const n = mark.length
    const ch = mark[0]
    return (text, from, to) => {
        while (from < to && /\s/.test(text[from])) from += 1
        while (to > from && /\s/.test(text[to - 1])) to -= 1
        if (runHolds(mark, runOf(text, from, ch, -1)) && runHolds(mark, runOf(text, to, ch, 1))) {
            return edit(from - n, to + n, text.slice(from, to), from - n, to - n)
        }
        const inner = text.slice(from, to)
        if (inner.length >= 2 * n && runHolds(mark, runOf(inner, 0, ch, 1)) && runHolds(mark, runOf(inner, inner.length, ch, -1))) {
            return edit(from, to, inner.slice(n, inner.length - n), from, to - 2 * n)
        }
        return edit(from, to, mark + inner + mark, from + n, to + n)
    }
}

/// A link around the selection, `[selection](url)`, with `url` selected for the address to be
/// typed over it. A selection that is an address already becomes the address, with the caret
/// where the link's text goes.
export function link(text, from, to) {
    const inner = text.slice(from, to)
    if (/^(?:https?:\/\/|mailto:)\S+$/i.test(inner)) return edit(from, to, `[](${inner})`, from + 1)
    const at = from + inner.length + 3
    return edit(from, to, `[${inner}](url)`, at, at + 3)
}

/// The whole lines the selection touches: where they start and end, and the lines. A selection
/// that ends at the start of a line leaves that line out.
const linesOf = (text, from, to) => {
    const start = text.lastIndexOf('\n', from - 1) + 1
    const last = to > from && text[to - 1] === '\n' ? to - 1 : to
    let end = text.indexOf('\n', last)
    if (end === -1) end = text.length
    return { start, end, lines: text.slice(start, end).split('\n') }
}

/// Rewrites each line the selection touches from its old prefix to a new one - `rewrite` is given
/// a line and its index and answers `[oldPrefixLength, newPrefix]` - and keeps the selection on
/// the same letters: a point inside an old prefix lands after the new one.
const rewriteLines = (text, from, to, rewrite) => {
    const { start, end, lines } = linesOf(text, from, to)
    const out = []
    const starts = []
    let oldAt = start
    let newAt = start
    lines.forEach((line, i) => {
        const [had, prefix] = rewrite(line, i)
        const now = prefix + line.slice(had)
        starts.push([oldAt, newAt, had, prefix.length, line.length])
        out.push(now)
        oldAt += line.length + 1
        newAt += now.length + 1
    })
    const map = (p) => {
        for (const [o, nw, had, got, len] of starts) {
            if (p <= o + len) return nw + Math.max(got, p - o - had + got)
        }
        return p + (newAt - oldAt)
    }
    return edit(start, end, out.join('\n'), map(from), map(to))
}

// The prefixes a line can start with, after its indentation: each kind of list item, the text's
// own controls among them, and a quote. A control is told from a plain item before the item is.
const LINE_KINDS = [
    ['checklist', /^[-*+] \[[ xX]\](?: |$)/],
    ['selector', /^[-*+] \([ xX]\)(?: |$)/],
    ['vote', /^[-*+] \(\+\d*\)(?: |$)/],
    ['bullet', /^[-*+](?: |$)/],
    ['numbered', /^\d{1,9}[.)](?: |$)/],
    ['quote', /^>(?: |$)/],
]

const PREFIX_OF = {
    checklist: '- [ ] ',
    selector: '- ( ) ',
    vote: '- (+) ',
    bullet: '- ',
    quote: '> ',
}

/// What a line starts with: its indentation, and the kind and length of its prefix, or none.
const prefixOf = (line) => {
    const indent = /^[ \t]*/.exec(line)[0]
    const rest = line.slice(indent.length)
    for (const [kind, pattern] of LINE_KINDS) {
        const m = pattern.exec(rest)
        if (m) return { indent, kind, length: m[0].length }
    }
    return { indent, kind: null, length: 0 }
}

/// Puts the prefix of `kind` - one of LINE_KINDS - on every line the selection touches, in place
/// of the one it has; or, when every one has it already, takes it off them all. Blank lines among
/// several are left as they are. A numbered list counts up from 1, or on from a numbered line
/// just above it.
export function linePrefix(kind) {
    return (text, from, to) => {
        const { start, lines } = linesOf(text, from, to)
        const touched = lines.length > 1 ? lines.map((l) => l.trim() !== '') : lines.map(() => true)
        const all = lines.every((l, i) => !touched[i] || prefixOf(l).kind === kind)
        let number = 1
        if (kind === 'numbered' && start > 0) {
            const above = text.slice(text.lastIndexOf('\n', start - 2) + 1, start - 1)
            const m = /^[ \t]*(\d{1,9})[.)] /.exec(above)
            if (m) number = Number(m[1]) + 1
        }
        return rewriteLines(text, from, to, (line, i) => {
            const { indent, length } = prefixOf(line)
            if (!touched[i]) return [0, '']
            const had = indent.length + length
            if (all) return [had, indent]
            const prefix = kind === 'numbered' ? `${number++}. ` : PREFIX_OF[kind]
            return [had, indent + prefix]
        })
    }
}

/// Cycles the heading of the lines the selection touches: none, `#`, `##`, `###`, and none again,
/// stepping from what the first of them is.
export function heading(text, from, to) {
    const { lines } = linesOf(text, from, to)
    const level = (line) => (/^(#{1,6})(?: |$)/.exec(line) || ['', ''])[1].length
    const next = (level(lines[0]) + 1) % 4
    return rewriteLines(text, from, to, (line) => {
        const m = /^#{1,6}(?: |$)/.exec(line)
        return [m ? m[0].length : 0, next ? '#'.repeat(next) + ' ' : '']
    })
}

/// Fences the lines the selection touches as a code block, or, when they are fenced already -
/// the fences just around them, or the first and last of them - takes the fences off.
export function codeBlock(text, from, to) {
    const { start, end, lines } = linesOf(text, from, to)
    const fence = (line) => /^[ \t]*(```|~~~)/.test(line ?? '')
    if (lines.length >= 2 && fence(lines[0]) && fence(lines[lines.length - 1])) {
        const inner = lines.slice(1, -1).join('\n')
        return edit(start, end, inner, start, start + inner.length)
    }
    const before = start > 0 ? text.slice(text.lastIndexOf('\n', start - 2) + 1, start - 1) : null
    const afterEnd = end < text.length ? text.indexOf('\n', end + 1) : -1
    const after = end < text.length ? text.slice(end + 1, afterEnd === -1 ? text.length : afterEnd) : null
    if (fence(before) && fence(after)) {
        const outerStart = start - before.length - 1
        const outerEnd = end + 1 + after.length
        const inner = text.slice(start, end)
        return edit(outerStart, outerEnd, inner, outerStart + (from - start), outerStart + (to - start))
    }
    const inner = text.slice(start, end)
    return edit(start, end, '```\n' + inner + '\n```', from + 4, to + 4)
}

/// The toolbar's buttons, in order: each with its command, the library icon it is drawn with,
/// the title it says on hover, and the letter it answers with Ctrl or Cmd held, if any. A
/// `group` starts a new group of buttons.
export const TEXT_COMMANDS = [
    { name: 'bold', icon: 'bold', title: 'Bold', key: 'b', run: wrapIn('**') },
    { name: 'italic', icon: 'italic', title: 'Italic', key: 'i', run: wrapIn('*') },
    { name: 'strikethrough', icon: 'strikethrough', title: 'Strikethrough', run: wrapIn('~~') },
    { name: 'code', icon: 'code', title: 'Code', run: wrapIn('`') },
    { name: 'link', icon: 'link', title: 'Link', run: link },
    { name: 'heading', icon: 'heading', title: 'Heading', group: true, run: heading },
    { name: 'bullet', icon: 'list', title: 'Bulleted list', run: linePrefix('bullet') },
    { name: 'numbered', icon: 'list-ordered', title: 'Numbered list', run: linePrefix('numbered') },
    { name: 'quote', icon: 'quote', title: 'Quote', run: linePrefix('quote') },
    { name: 'codeblock', icon: 'square-code', title: 'Code block', run: codeBlock },
    { name: 'checklist', icon: 'list-todo', title: 'Checklist', group: true, run: linePrefix('checklist') },
    { name: 'selector', icon: 'circle-dot', title: 'Selector', run: linePrefix('selector') },
    { name: 'vote', icon: 'vote', title: 'Vote', run: linePrefix('vote') },
]

/// Applies an edit a command answered to `text`: the text it leaves.
export const applyTextEdit = (text, e) => text.slice(0, e.from) + e.insert + text.slice(e.to)
