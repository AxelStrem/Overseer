import {
    listsMarked, PICKER_FINDS_FROM, PICKER_SHOWS, raiseToTopLayer, textWithoutIcons, chipPhase,
    CHIP_SHAPES, LIBRARY_ICON, NAME_MARKUP, kindOf
} from './shared.js'
import { nameAsText } from './text_surface.js'

// Between a mounted node's drawn path and a list's path in its own file, for a list of that file
// outside what the mount brought in - see `listsInOwnFile`. No address holds it.
const OUTSIDE_MOUNT = '|'

// Vocabularies, chips and the picker that offers them.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ChipMethods {
    /**
     * The tags a field may hold: display name and colour, by tag.
     *
     * Read from the list named by `vocabulary`, whose entries are ordinary document data. Empty
     * when the field names no list, or names one that is not there - a field without a
     * vocabulary is still perfectly usable, it simply has no colours to draw with.
     *
     * An entry is known by its list's `key`, `tag` when the list names none: a tag list is keyed
     * by tag, and a list of tasks by handle - which is how a task can say which others it waits
     * on, drawn in each one's colour. Its `title`, where it has one, is what its chip says on
     * hover. Several lists can be named, separated by commas: the first is what the picker
     * offers, and the rest only name and colour what is already held - the finished tasks, say,
     * which a task may still list but nobody would pick.
     *
     * The field's own `vocabulary`, or the nearest ancestor's - see `vocabularyFor`. Worked out
     * once for each vocabulary while the page draws: a project's hundreds of comments all reach
     * the same one, and its lists do not change in the middle of a drawing.
     */
    tagVocabulary(node, mark = '#') {
        const where = this.vocabularyFor(node, mark)
        if (!where) return new Map()
        if (!this._vocabularies) {
            this._vocabularies = new Map()
            setTimeout(() => { this._vocabularies = null }, 0)
        }
        if (!this._vocabularies.has(where)) this._vocabularies.set(where, this.readVocabulary(where))
        return this._vocabularies.get(where)
    }

    /**
     * Which lists a field's chips are named from: its own `vocabulary`, or else the nearest
     * `context vocabulary`. Said once on a container, it is meant for everything inside it - a
     * project names its items once, and every comment within can mention one while a field
     * naming a list of its own keeps that one.
     *
     * Each mark is looked for on its own (see `CHIP_MARKS`): `<@ap31>` reads the lists named with
     * `@`, from the nearest vocabulary that names any, so a container saying only where its people
     * are leaves the items above it as they were. A field's picks are `#`'s.
     */
    vocabularyFor(node, mark = '#') {
        const own = this.getParameterValue(node, 'vocabulary')
        const lists = own ? listsMarked(own, mark) : ''
        if (lists) return this.listsInOwnFile(node, lists)
        return this.vocabularyInContexts(node, mark) || null
    }

    /**
     * The lists a field's own `vocabulary` names, as paths in the document the page holds.
     *
     * A vocabulary's paths start from the top of the file the field is written in, as its
     * formulas' do. For a field a mount brought in that is the mounted file's top, which is
     * not the host's: `/items/Rarities` in a catalogue mounted into a tracker is found under
     * the node the mount brought in, whose place in its own file the mount says as
     * `_mount_path`. A list of that file outside what the mount brought in is not in the page
     * at all: its chips are drawn from the records the server put on the node the mount brought
     * in (`_mount_vocabularies`), and such a list is named here as that node's drawn path and
     * the list's path in its own file, `host/cat/box|cat/Kinds` - see `readVocabulary`. A field
     * of the document itself keeps its paths as they are.
     * A `context vocabulary` is the host's, and its paths are the host's too - see
     * `vocabularyInContexts`.
     */
    listsInOwnFile(node, lists) {
        let brought = node
        let mount = this.parentOf(node)
        while (mount && !((mount.node_type || mount.type) === 'mount'
            && this.getParameterValue(mount, '_mount_path') !== undefined)) {
            brought = mount
            mount = this.parentOf(mount)
        }
        if (!mount) return lists
        const own = String(this.getParameterValue(mount, '_mount_path') || brought.name || '')
            .split('/').filter(Boolean)
        if (own.length === 0) return lists
        const at = [...this.drawnPathOf(mount), brought.name]
        return lists.split(',').map(s => s.trim()).filter(Boolean)
            .map(path => path.split('/').filter(Boolean))
            .filter(steps => steps.length > 0)
            .map(steps => steps.length >= own.length && own.every((step, i) => steps[i] === step)
                ? [...at, ...steps.slice(own.length)].join('/')
                : `${at.join('/')}${OUTSIDE_MOUNT}${steps.join('/')}`)
            .join(', ')
    }

    /// A node's path as the page draws it: the one it was last drawn at, or else the names of
    /// the nodes above it, the wrappers that are no step of an address left out.
    drawnPathOf(node) {
        if (Array.isArray(node.__overseer_path)) return node.__overseer_path
        const path = []
        for (let at = node; at; at = this.parentOf(at)) {
            if (!this.isWrapperNode(at)) path.unshift(at.name)
        }
        return path
    }

    /**
     * The lists the `context vocabulary` a node sees names for a mark. Its value, the nearest that
     * names any for the mark; and the elements of its block, merged by name as the contexts were -
     * a template's `- items`, an instance's `+ people`, a container's `- people` put in place of
     * the one above. A copy holds only the elements its container changed, so they are gathered
     * from every copy up to the top, the nearer one's element in place of the one above.
     */
    vocabularyInContexts(node, mark) {
        const copies = this.contextsAt(node, 'vocabulary')
        let value = ''
        for (const copy of copies) {
            const said = this.contextSays(copy)
            value = said ? listsMarked(said, mark) : ''
            if (value) break
        }
        const elements = new Map()
        for (const copy of copies.slice().reverse()) {
            for (const element of copy.children || []) {
                if (!element || !element.name) continue
                elements.set(element.name, this.getParameterValue(element, 'value'))
            }
        }
        const lists = [value, ...[...elements.values()].map(text => listsMarked(text, mark))]
        return lists.filter(Boolean).join(', ')
    }

    /**
     * What the nearest context of this name says for a node, or undefined: the copy the resolver
     * put in front of the children of the nearest container that sees one.
     *
     * Only a container's leading children are looked at, since copies go first - all of them, as
     * they are worked out in each container that declares any - and the document's top holds the
     * environment's last. Looking through all of a list's entries for each of its cells would make
     * drawing a table cost the square of its size.
     */
    contextAt(node, name) {
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) {
            const found = this.leadingContext(at.children, name)
            if (found) return this.contextSays(found)
        }
        const doc = this.app && this.app.currentDocument
        const top = Array.isArray(doc) ? doc : []
        const found = this.leadingContext(top, name)
            || this.leadingContext(top.slice().reverse(), name)
        return found ? this.contextSays(found) : undefined
    }

    /// Every copy of a context of this name a node is inside, nearest first - see `contextAt`.
    contextsAt(node, name) {
        const copies = []
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) {
            const found = this.leadingContext(at.children, name)
            if (found) copies.push(found)
        }
        const doc = this.app && this.app.currentDocument
        const top = Array.isArray(doc) ? doc : []
        for (const found of [this.leadingContext(top, name), this.leadingContext(top.slice().reverse(), name)]) {
            if (found && !copies.includes(found)) copies.push(found)
        }
        return copies
    }

    leadingContext(children, name) {
        for (const child of children || []) {
            if ((child?.node_type || child?.type) !== 'context') return null
            if (child.name === name && this.isContextCopy(child)) return child
        }
        return null
    }

    /** A context's value as the document gave it, worked out where it has a formula. */
    contextSays(node) {
        const params = node.parameters || {}
        const raw = params._computed_value !== undefined ? params._computed_value : params.value
        if (raw && typeof raw === 'object') {
            for (const kind of ['String', 'Integer', 'Float', 'Boolean']) {
                if (raw[kind] !== undefined) return raw[kind]
            }
            return undefined
        }
        return raw === null ? undefined : raw
    }

    /**
     * The node holding this one in the document, or null.
     *
     * The document's nodes do not know their parents, so they are found all at once and kept
     * until the document is another one. A node they were found before is looked for again, once
     * at most while the page draws - a change puts new nodes in the document, and a node that is
     * in none, made up on the spot, must not have the whole document walked for each question.
     */
    parentOf(node) {
        const doc = this.app && this.app.currentDocument
        if (!doc || !node || typeof node !== 'object') return null
        const stale = !this._parents || this._parentsOf !== doc
        if (stale || (!this._parents.has(node) && !this._parentsFresh)) {
            const parents = new WeakMap()
            const stack = []
            for (const root of Array.isArray(doc) ? doc : [doc]) {
                if (root && typeof root === 'object') { parents.set(root, null); stack.push(root) }
            }
            while (stack.length) {
                const at = stack.pop()
                for (const child of at.children || []) {
                    if (child && typeof child === 'object') { parents.set(child, at); stack.push(child) }
                }
            }
            this._parents = parents
            this._parentsOf = doc
            this._parentsFresh = true
            setTimeout(() => { this._parentsFresh = false }, 0)
        }
        return this._parents.get(node) || null
    }

    /// The value of an entry's field: one of its own, or of a layout div within it that names nothing.
    entryValue(entry, name) {
        const seek = (holder) => {
            for (const child of (holder && holder.children) || []) {
                if (child && child.name === name) return child
            }
            for (const child of (holder && holder.children) || []) {
                if (child && child.is_hierarchy_transparent && (child.node_type || child.type) === 'div') {
                    const inside = seek(child)
                    if (inside) return inside
                }
            }
            return null
        }
        const child = seek(entry)
        return child ? this.getParameterValue(child, 'value') : null
    }

    /// The path `revealEntry` takes for an address as the API writes it - `project/Items/[scan]` -
    /// or null when the document holds nothing there. A `[key]` step is the entry of that list
    /// whose key field holds the key; `\` escapes a `/`, `[` or `]` within a step.
    pathOfAddress(address) {
        const doc = this.app && this.app.currentDocument
        if (!doc || typeof address !== 'string' || !address) return null
        const found = this.resolvePathStringToNode(doc, [], '/' + address.replace(/^\/+/, ''))
        return found && found.node ? found.path : null
    }

    /// The entries of the lists a vocabulary names, by key - see `tagVocabulary`.
    readVocabulary(where) {
        const found = new Map()
        const lists = String(where).split(',').map(s => s.trim()).filter(Boolean)
        lists.forEach((path, at) => {
            try {
                if (path.includes(OUTSIDE_MOUNT)) {
                    this.readOutsideMount(path, at === 0, found)
                    return
                }
                const segments = path.split('/').filter(Boolean)
                const list = this.findNodeByPath(this.app.currentDocument, segments)
                const key = String((list && this.getParameterValue(list, 'key')) || 'tag')
                const records = this.unreadVocabularyOf(list, segments)
                const recorded = new Map(records.map((r) => [String(r.key), r]))
                for (const entry of (list && list.children) || []) {
                    // An entry the window leaves out holds only what it writes: what its template
                    // gives its chip, the server says beside the parts not read.
                    const record = recorded.get(String(this.entryValue(entry, key) ?? ''))
                    const field = (name) => this.entryValue(entry, name) ?? record?.[name] ?? null
                    const tag = field(key)
                    if (tag === null || tag === undefined || tag === '' || found.has(String(tag))) continue
                    const name = field('name')
                    found.set(String(tag), {
                        name: name || String(tag),
                        // A name the entry gives is markdown; its key, standing in, is not -
                        // `__init__` names a thing, it does not ask for bold.
                        named: Boolean(name),
                        colour: field('color') || field('colour') || null,
                        icon: field('icon') || null,
                        shape: field('shape') || null,
                        hover: field('title') || null,
                        offered: at === 0,
                        at: [...segments, entry.name],
                        reach: { list: segments, key: String(tag) },
                        // Kept for a picker's find box, which can be told to look in any of its fields.
                        entry,
                    })
                }
                // A list with parts not read holds only its newest entries; the server says what
                // the rest give a chip. They are not in the page: a press on their chip reads the
                // list back as far as the entry first - see `readBackTo`.
                for (const record of records) {
                    const tag = record.key
                    if (!tag || found.has(String(tag))) continue
                    const name = record.name
                    found.set(String(tag), {
                        name: name || String(tag),
                        named: Boolean(name),
                        colour: record.color || record.colour || null,
                        icon: record.icon || null,
                        shape: record.shape || null,
                        hover: record.title || null,
                        offered: at === 0,
                        at: null,
                        reach: { list: segments, key: String(tag) },
                    })
                }
            } catch (_) { /* a field with no readable vocabulary just has no colours */ }
        })
        return found
    }

    /// The chips of a list outside what a mount brought in, `path` as `listsInOwnFile` names it:
    /// from the records the server read for it from the mounted file. None of them is in the
    /// page, and none can be read back, so a press on one goes nowhere.
    readOutsideMount(path, offered, found) {
        const [drawn, own] = path.split(OUTSIDE_MOUNT)
        const brought = this.findNodeByPath(this.app.currentDocument, drawn.split('/').filter(Boolean))
        const raw = brought?.parameters?._mount_vocabularies
        const text = (raw && typeof raw === 'object') ? raw.String : raw
        let records = []
        try {
            const said = typeof text === 'string' && text ? JSON.parse(text) : null
            if (said && Array.isArray(said[own])) records = said[own].filter(r => r && typeof r === 'object')
        } catch (_) { /* none read */ }
        for (const record of records) {
            const tag = record.key
            if (tag === undefined || tag === null || tag === '' || found.has(String(tag))) continue
            found.set(String(tag), {
                name: record.name || String(tag),
                named: Boolean(record.name),
                colour: record.color || record.colour || null,
                icon: record.icon || null,
                shape: record.shape || null,
                hover: record.title || null,
                offered,
                at: null,
                reach: null,
            })
        }
    }

    /// Draw again what holds a chip of any of these keys, whose records changed under it - see
    /// `readStubAgain`. Each is drawn from the nearest node on screen around it, once, and
    /// nothing inside what was drawn already is drawn a second time.
    redrawChipsOf(keys) {
        this._vocabularies = null
        const doc = this.app && this.app.currentDocument
        if (!doc || !keys || keys.size === 0) return
        const paths = []
        for (const chip of Array.from(this.scopedAll('.tag-chip[data-tag]'))) {
            if (!keys.has(chip.dataset.tag)) continue
            const holder = chip.closest('[data-path]')
            if (!holder) continue
            try {
                const path = JSON.parse(holder.dataset.path)
                if (Array.isArray(path) && path.length > 0) paths.push(path)
            } catch (_) { /* not a node's element */ }
        }
        const unique = [...new Map(paths.map((p) => [JSON.stringify(p), p])).values()]
            .sort((a, b) => a.length - b.length)
        const drawn = []
        for (const path of unique) {
            if (drawn.some((d) => d.length <= path.length && d.every((s, i) => s === path[i]))) continue
            try {
                if (this.rerenderSubtree(doc, path)) drawn.push(path)
            } catch (_) { /* drawn with the next change */ }
        }
    }

    /// What the server read for a vocabulary from the parts a list has not read: one record for
    /// each entry, its `key` and the fields its chip is drawn from. Empty when it said nothing.
    ///
    /// The page is sent only the records of the keys its text names; once it has asked for every
    /// one - see `wantEveryChipRecord` - those follow, for the list at `segments`.
    unreadVocabularyOf(list, segments = null) {
        const raw = list?.parameters?._parts_vocabulary
        const text = (raw && typeof raw === 'object') ? raw.String : raw
        let records = []
        if (typeof text === 'string' && text) {
            try {
                const said = JSON.parse(text)
                if (Array.isArray(said)) records = said.filter(r => r && typeof r === 'object')
            } catch (_) { /* none read */ }
        }
        const every = segments && this._everyChipRecord?.file === this.app?.currentFile
            ? this._everyChipRecord.lists.get(segments.join('/'))
            : null
        if (!Array.isArray(every) || every.length === 0) return records
        const sent = new Set(records.map(r => String(r.key)))
        return [...records, ...every.filter(r => !sent.has(String(r.key)))]
    }

    /// Ask the server, once for each list and document, for every record of a chip the lists of
    /// the vocabulary `where` give - an open sends only those of the keys its text names, which
    /// would leave a mention being typed nothing old to offer, and a chip a write just named
    /// uncoloured. Only lists the server gives records for are asked about. Once they are in, the
    /// chips drawn for keys nothing knew are drawn again. The promise of the asking, or null when
    /// there is nothing to ask.
    wantEveryChipRecord(where) {
        const app = this.app
        const file = app && app.currentFile
        if (!where || !file || typeof app.ask !== 'function') return null
        if (this._everyChipRecord?.file !== file) {
            this._everyChipRecord = { file, lists: new Map(), asking: null, unknown: new Set() }
        }
        const held = this._everyChipRecord
        if (held.asking) return held.asking
        const lists = String(where).split(',').map(s => s.trim()).filter(Boolean)
            .map(path => path.split('/').filter(Boolean))
            .filter(segments => {
                const list = this.findNodeByPath(app.currentDocument, segments)
                return list?.parameters?._parts_vocabulary !== undefined && !held.lists.has(segments.join('/'))
            })
            .map(segments => segments.join('/'))
        if (lists.length === 0) return null
        held.asking = (async () => {
            const shown = JSON.stringify(app.showing ? app.showing() : {})
            let answer = await app.ask('read_overseer_chip_records', { path: file, lists, ...(app.showing ? app.showing() : {}) })
            if (!answer && typeof app._currentText === 'string' && JSON.stringify(app.showing ? app.showing() : {}) === shown) {
                answer = await app.ask('read_overseer_chip_records', { path: file, lists, content: app._currentText })
            }
            if (this._everyChipRecord !== held || app.currentFile !== file) return
            // The server no longer has the text shown, as when the file was changed outside it:
            // left to be asked again, once the page has caught up.
            if (!answer) return
            const come = new Set()
            lists.forEach((path, at) => {
                // Asked once whatever came back: a list that could not be read is not asked
                // about again at every chip drawn.
                const records = Array.isArray(answer?.[at]) ? answer[at].filter(r => r && typeof r === 'object') : []
                held.lists.set(path, records)
                for (const record of records) if (held.unknown.has(String(record.key))) come.add(String(record.key))
            })
            this.redrawChipsOf(come)
        })().catch(() => {
            if (this._everyChipRecord === held) lists.forEach((path) => held.lists.set(path, []))
        }).finally(() => { held.asking = null })
        return held.asking
    }

    /// A chip drawn for a key its vocabulary does not know, which a list the server holds only
    /// in part may - see `wantEveryChipRecord`.
    chipNotKnown(node, key, mark = '#') {
        const where = node ? this.vocabularyFor(node, mark) : null
        if (!where) return
        const asking = this.wantEveryChipRecord(where)
        if (asking || this._everyChipRecord?.asking) this._everyChipRecord.unknown.add(String(key))
    }

    /**
     * How a field's chips are drawn: one of `CHIP_SHAPES` - `pill`, rounded at the ends, `box`, a
     * rectangle with its corners only softened, `slant`, a box leaning right, for a third kind of
     * label that sits beside both, and the rest. Asked for with `shape`; without it an enum is a
     * box and tags are pills, so a field holding one of a list and a field holding a set of labels
     * can be told apart at a glance wherever they sit side by side. An entry of the vocabulary
     * with a `shape` of its own is drawn in that one instead - see `tagChip`.
     */
    chipShape(node) {
        const asked = String((node && this.getParameterValue(node, 'shape')) || '').trim().toLowerCase()
        if (CHIP_SHAPES.includes(asked)) return asked
        const type = kindOf(node)
        return type === 'enum' ? 'box' : 'pill'
    }

    /** One chip. `remove` absent means the field cannot be edited, so it is not offered. */
    tagChip(tag, known, remove) {
        const chip = document.createElement('span')
        chip.className = 'tag-chip'
        chip.dataset.tag = tag
        chip.style.setProperty('--chip-phase', `${chipPhase(tag)}px`)
        const name = (known && known.name) || tag
        // The name is held in one span, as `setChipName` holds a marked-up one, so that a chip
        // wider than its column can cut the name short with an ellipsis: the text of a flex
        // box is never given one.
        if (known && known.named && NAME_MARKUP.test(name)) this.setChipName(chip, name)
        else if (name !== '') {
            const held = document.createElement('span')
            held.className = 'chip-name'
            this.setTextWithIcons(held, name)
            if (held.dataset.text !== undefined) {
                chip.dataset.text = held.dataset.text
                delete held.dataset.text
            }
            chip.appendChild(held)
        }
        // An entry's own icon, from the library, comes before whatever its name says.
        if (known && typeof known.icon === 'string' && LIBRARY_ICON.test(known.icon.trim())) {
            const icon = this.createIconElement(known.icon.trim())
            icon.classList.add('chip-icon')
            chip.prepend(icon)
        }
        // An entry's own shape wins over its field's, so a person's chip looks the same wherever
        // it is drawn.
        const shape = known && typeof known.shape === 'string' ? known.shape.trim().toLowerCase() : ''
        if (CHIP_SHAPES.includes(shape)) chip.classList.add(`chip-shape-${shape}`)
        if (known && known.colour) {
            chip.style.backgroundColor = known.colour
            chip.style.color = this.readableOn(known.colour)
            // The theme's `chip/label`, where it says one, is the text on every coloured chip; the
            // stylesheet falls back to this one.
            chip.style.setProperty('--chip-readable', chip.style.color)
            chip.classList.add('chip-coloured')
        }
        if (known && known.hover) {
            chip.title = String(known.hover)
            // Kept apart from the title, which other things add to and an icon chip gives up:
            // it is what marks a chip as having something of its own to say on hover, over
            // whatever its field says (see `watchForHoverText`).
            chip.dataset.ownHover = String(known.hover)
        }
        // A chip that is only an icon still says what it is, when asked.
        else if (nameAsText(name) === '') chip.title = tag
        // A name cut short is still there to read, on the pointer.
        chip.addEventListener('mouseenter', () => {
            const held = chip.querySelector('.chip-name')
            const said = nameAsText(name)
            if (!held || !said || held.scrollWidth <= held.clientWidth || chip.title.startsWith(said)) return
            chip.title = chip.title ? `${said} - ${chip.title}` : said
        })
        if (!known) {
            // A tag the vocabulary does not list. Shown rather than hidden: it is in the
            // document, and dropping it from the display would misreport what the field holds.
            chip.classList.add('tag-unknown')
            chip.title = 'not in the list this field picks from'
        }
        if (remove) {
            const cross = document.createElement('button')
            cross.className = 'tag-remove'
            cross.textContent = '\u00d7'
            cross.title = `remove ${tag}`
            cross.addEventListener('click', (event) => { event.stopPropagation(); remove() })
            chip.appendChild(cross)
        }
        return chip
    }

    /**
     * One of a field's own chips, drawn as the field's `chip` asks. `chip="icon"` keeps the
     * chip's shape and colour but draws only its entry's icon - or, for an entry with none, the
     * first letter of its name - so a column of people or kinds can be narrow, and the full chip
     * is shown in the hover popup instead (see `watchForHoverText`). A value the vocabulary does
     * not hold keeps its full chip: it is a warning, and an icon alone could not say it.
     */
    fieldChip(node, tag, known, remove) {
        if (!known) this.chipNotKnown(node, tag)
        const chip = this.tagChip(tag, known, remove)
        const asked = String((node && this.getParameterValue(node, 'chip')) || '').trim().toLowerCase()
        if (asked !== 'icon' || !known) return chip
        return this.iconOnlyChip(chip, tag, known)
    }

    /// `chip`, drawn for `tag` and the entry `known` of its vocabulary, made its icon alone - or
    /// its initial - with the full chip in the hover popup. See `fieldChip`.
    iconOnlyChip(chip, tag, known) {
        const name = chip.querySelector(':scope > .chip-name')
        if (name) name.remove()
        if (!chip.querySelector(':scope > .chip-icon')) {
            const initial = document.createElement('span')
            initial.className = 'chip-initial'
            initial.textContent = ([...nameAsText(known.name || tag)][0] || [...tag][0] || '').toUpperCase()
            chip.prepend(initial)
        }
        chip.classList.add('chip-icon-only')
        // The popup says it, with the chip itself; a native title would say it a second time.
        chip.removeAttribute('title')
        delete chip.dataset.text
        chip.dataset.fullChip = tag
        chip._fullChip = () => this.tagChip(tag, known, null)
        return chip
    }

    /// Whether a key of this vocabulary names the entry `element` is drawn inside - asked of a
    /// picker, which does not offer a task as something it waits on, or as its own parent.
    entryHolding(element, vocabulary) {
        const here = JSON.stringify(this.buildNodePath(element))
        return (key) => {
            const at = vocabulary.get(key) && vocabulary.get(key).at
            return Array.isArray(at) && here.startsWith(JSON.stringify(at).slice(0, -1) + ',')
        }
    }

    /**
     * A `<#key>` in text - or `<@key>`, or another of `CHIP_MARKS`, which `mark` says: the chip
     * the vocabulary `node` reaches for that mark draws for that key - its name,
     * its colour, its title on hover - exactly as a tags field would draw it. A key the
     * vocabulary does not hold is a plain chip of the word, not marked as a stray the way a tags
     * field marks one: text never claimed to pick from the list.
     */
    inlineChip(key, node, mark = '#') {
        const known = node ? this.tagVocabulary(node, mark).get(key) : undefined
        const chip = this.tagChip(key, known, null)
        chip.classList.add('inline-chip')
        chip.dataset.mark = mark
        if (!known) this.chipNotKnown(node, key, mark)
        if (!known) {
            chip.classList.remove('tag-unknown')
            chip.removeAttribute('title')
        }
        this.letChipReveal(chip, known)
        return chip
    }

    /// Lets a chip show the entry it stands for when pressed - see `revealEntry`. Only chips with
    /// nothing else to do on a press are given it: a narrowing box's chip or a picker's has.
    letChipReveal(chip, known) {
        if (!known || (!Array.isArray(known.at) && !known.reach)) return
        if (Array.isArray(known.at)) chip.dataset.at = JSON.stringify(known.at)
        if (known.reach) chip.dataset.reach = JSON.stringify(known.reach)
        chip.classList.add('chip-reveals')
    }

    /**
     * Show the entry at this path: open the folds and the tabs it is in, scroll it into view and
     * mark it for a moment. Nothing is shown, and what stood in the way is answered, when the
     * entry is not in the document, is in a list the page does not draw, or the filter hides it
     * - the filter is somebody's choice, and is not undone behind their back.
     */
    revealEntry(at) {
        const why = this.whyNotRevealed(at)
        if (why) return why
        const entry = this.findNodeByPath(this.app.currentDocument, at)
        // Outermost first, and asked again after each: an inner fold is not drawn, and has no
        // place to open, until the outer one is open.
        for (let folds = this.foldsAround(entry), left = 32; folds.length > 0 && left > 0; folds = this.foldsAround(entry), left--) {
            if (kindOf(folds[0]) === 'list') this.showEarlier(folds[0].__overseer_path, true)
            else this.setFolded(folds[0], folds[0].__overseer_path, false)
        }
        const drawn = this.drawnElementOf(entry)
        if (!drawn) return 'not shown on this page'
        const pages = []
        for (let el = drawn; el; el = el.parentElement) {
            if (el.dataset && el.dataset.tabId !== undefined && el.style.display === 'none') pages.unshift(el)
        }
        for (const page of pages) {
            const bar = page.classList.contains('tab-content') ? this.tabContainer : page.parentElement?.previousElementSibling
            const header = bar && Array.from(bar.children).find((h) => h.dataset && h.dataset.tabId === page.dataset.tabId)
            if (header) header.click()
        }
        if (typeof drawn.scrollIntoView === 'function') drawn.scrollIntoView({ block: 'center', behavior: 'smooth' })
        drawn.classList.remove('revealed')
        // Read once, so the mark starts again on an entry pressed twice in a row.
        void drawn.offsetWidth
        drawn.classList.add('revealed')
        setTimeout(() => drawn.classList.remove('revealed'), 1600)
        return null
    }

    /// What keeps the entry at this path from being shown, or null when it can be.
    whyNotRevealed(at) {
        const doc = this.app && this.app.currentDocument
        const entry = doc ? this.findNodeByPath(doc, at) : null
        if (!entry) return 'not in this document'
        const drawn = this.drawnElementOf(entry)
        if (drawn) return drawn.closest('.filtered-out') ? 'hidden by the filter' : null
        return this.foldsAround(entry).length > 0 ? null : 'not shown on this page'
    }

    drawnElementOf(node) {
        if (!node || !node.__uid || !this.contentDisplay) return null
        return this.contentDisplay.querySelector(`[data-uid="${String(node.__uid).replace(/["\\]/g, '\\$&')}"]`)
    }

    /// The folded divs around a node, and the lists that keep it among their earlier entries,
    /// outermost first, when they are all that hide it: each drawn, or inside one that is, and
    /// nothing around it hidden.
    foldsAround(node) {
        const holders = []
        for (let at = this.parentOf(node); at; at = this.parentOf(at)) holders.unshift(at)
        const folds = []
        for (const [i, holder] of holders.entries()) {
            const hidden = this.getParameterValue(holder, 'hidden')
            if (hidden === true || String(hidden).toLowerCase() === 'true') return []
            if (this.isFoldable(holder) && Array.isArray(holder.__overseer_path)
                && this.isFolded(holder, holder.__overseer_path)) folds.push(holder)
            else if (this.isStashed(holder, holders[i + 1] || node)) folds.push(holder)
        }
        return folds
    }

    /// Watch the document for a press on a chip that stands for an entry - see `letChipReveal`.
    /// Delegated, like the hover text, so chips drawn as markdown's HTML answer too.
    watchForChipPresses(within) {
        if (!within || within.dataset.chipPressesWatched === '1') return
        within.dataset.chipPressesWatched = '1'
        const read = (said) => { try { return said ? JSON.parse(said) : null } catch (_) { return null } }
        within.addEventListener('click', (event) => {
            const chip = event.target?.closest?.('.chip-reveals')
            if (!chip || event.target.closest('.tag-remove')) return
            const path = read(chip.dataset.at)
            const reach = read(chip.dataset.reach)
            if (!path && !reach) return
            event.stopPropagation()
            // An entry in a tab not read yet: the tab is read, and the entry looked for in it.
            const list = reach && Array.isArray(reach.list) ? this.findNodeByPath(this.app?.currentDocument, reach.list) : null
            const stub = list ? this.stubAround(list) : null
            if (stub && typeof this.app?.readTab === 'function') {
                if (chip.classList.contains('chip-reading-back')) return
                chip.classList.add('chip-reading-back')
                this.app.readTab(stub).then((read) => {
                    chip.classList.remove('chip-reading-back')
                    if (!read) {
                        this.sayWhyNotRevealed(chip, 'could not read its tab')
                        return
                    }
                    const now = this.findNodeByPath(this.app.currentDocument, reach.list)
                    const field = String((now && this.getParameterValue(now, 'key')) || 'tag')
                    const entry = (now?.children || []).find((e) => String(this.entryValue(e, field) ?? '') === reach.key)
                    if (entry) {
                        const still = this.revealEntry([...reach.list, entry.name])
                        if (still) this.sayWhyNotRevealed(chip, still)
                    } else if (this.canReadBackTo(reach)) {
                        this.readBackTo(reach).then((left) => { if (left) this.sayWhyNotRevealed(chip, left) })
                    } else {
                        this.sayWhyNotRevealed(chip, 'not found in the list')
                    }
                })
                return
            }
            const why = path ? this.whyNotRevealed(path) : 'not read'
            if (this.wantsReadingBack(why) && this.canReadBackTo(reach)) {
                // Once: a second press while the first is out would only ask the server again.
                if (chip.classList.contains('chip-reading-back')) return
                chip.classList.add('chip-reading-back')
                this.sayWhyNotRevealed(chip, 'reading back to it')
                this.app?.setStatus?.(`${reach.key}: reading back to it`, '', 'info')
                this.readBackTo(reach).then((left) => {
                    // The page was drawn again, and this chip with it, unless it was not: what
                    // stood in the way is said where the press was answered, on the status line.
                    chip.classList.remove('chip-reading-back')
                    if (left) this.app?.setStatus?.(`${reach.key}: ${left}`, '', 'warning')
                    else this.app?.setStatus?.(`${reach.key}: shown`, '', 'info')
                })
                return
            }
            const still = path ? this.revealEntry(path) : 'not in this document'
            if (still) this.sayWhyNotRevealed(chip, still)
        })
        // Said before it is pressed, where the mouse rests: the chip's own title with the reason
        // after it, worked out as it is asked for, since the filter changes under it.
        within.addEventListener('mouseover', (event) => {
            const chip = event.target?.closest?.('.chip-reveals')
            if (!chip) return
            const path = read(chip.dataset.at)
            const why = path ? this.whyNotRevealed(path) : 'not read'
            this.sayWhyNotRevealed(chip, this.wantsReadingBack(why) && this.canReadBackTo(read(chip.dataset.reach)) ? null : why)
        })
    }

    /// Whether what keeps an entry from being shown is only that the page has not drawn it: one a
    /// list leaves out of view, or has not read. The filter is somebody's choice, and stays.
    wantsReadingBack(why) {
        return why === 'not read' || why === 'not shown on this page'
    }

    /// Whether the entry a chip names can be had by reading its list further back: the list
    /// leaves entries past its window, or parts it has not read - see `drawEntriesLeftOut`.
    canReadBackTo(reach) {
        if (!reach || !Array.isArray(reach.list) || !this.app || typeof this.app.showMoreOf !== 'function') return false
        const list = this.findNodeByPath(this.app.currentDocument, reach.list)
        if (!list) return false
        const number = (name) => {
            const raw = list.parameters?.[name]
            const said = Number((raw && typeof raw === 'object') ? (raw.Integer ?? raw.Float) : raw)
            return Number.isFinite(said) ? said : 0
        }
        return number('_left_out_of_view') > 0 || number('_parts_left_unread') > 0
    }

    /// Read a list back as far as the entry with this key - one answer, however many windows
    /// that is - and show it. Answers what still kept it from being shown, or null.
    async readBackTo(reach) {
        const doc = () => this.app.currentDocument
        const list = this.findNodeByPath(doc(), reach.list)
        const listPath = Array.isArray(list?.__overseer_path) && list.__overseer_path.length ? list.__overseer_path : reach.list
        try {
            if (!await this.app.showMoreOf(listPath, reach.key)) {
                // Asked for all the same, and kept against this page: the next catch-up draws it.
                if (this.app.busyForCatchingUp?.()) return 'drawn once the edit is done'
                return 'could not read further back'
            }
        } catch (_) {
            return 'could not read further back'
        }
        const now = this.findNodeByPath(doc(), reach.list)
        const field = String((now && this.getParameterValue(now, 'key')) || 'tag')
        const entry = (now?.children || []).find((e) => String(this.entryValue(e, field) ?? '') === reach.key)
        if (!entry) return 'not found in the list'
        return this.revealEntry([...reach.list, entry.name])
    }

    sayWhyNotRevealed(chip, why) {
        if (chip.dataset.said === undefined) chip.dataset.said = chip.getAttribute('title') || ''
        const said = chip.dataset.said
        const title = why ? (said ? `${said} - ${why}` : why) : said
        if (title) chip.title = title
        else chip.removeAttribute('title')
    }

    /**
     * The tags not yet on this field, to pick from. Closes on the next click anywhere.
     *
     * More of them than can be looked over at a glance - a catalogue of foods - and the picker
     * opens with a box to find one in: what is typed narrows the chips, every word of it found in
     * the entry's key, name or title, or in the fields `by` names when it names any. The arrows
     * move between what is left, Enter picks, Escape closes. The box takes focus, so a phone's
     * keyboard comes up with it, and the chips are still pressed as ever.
     *
     * `empty`, when given, is what a first choice reads that picks nothing - `""` - for a field
     * that may be emptied again.
     */
    offerTags(beside, available, vocabulary, chosen, by = [], empty = null) {
        document.querySelectorAll('.tag-picker').forEach(picker => picker.remove())
        if (available.length === 0 && empty === null) return
        const picker = document.createElement('span')
        picker.className = 'tag-picker'
        let unfollow = null
        const dismiss = () => {
            picker.remove()
            document.removeEventListener('click', dismiss)
            if (unfollow) unfollow()
        }
        const pick = (tag) => { dismiss(); chosen(tag) }
        if (empty !== null) {
            const none = document.createElement('span')
            none.className = 'tag-chip tag-placeholder tag-option tag-option-empty'
            this.setTextWithIcons(none, empty)
            none.title = 'leave it empty'
            none.addEventListener('click', (event) => {
                event.stopPropagation()
                pick('')
            })
            picker.appendChild(none)
        }
        const option = (tag) => {
            const chip = this.tagChip(tag, vocabulary.get(tag), null)
            chip.classList.add('tag-option')
            chip.addEventListener('click', (event) => {
                event.stopPropagation()
                pick(tag)
            })
            return chip
        }
        beside.parentElement.appendChild(picker)
        if (available.length > PICKER_FINDS_FROM) {
            this.letPickerFind(picker, available, option, (tag) => this.pickerHaystack(tag, vocabulary.get(tag), by), pick, () => {
                dismiss()
                if (beside.focus) beside.focus()
            })
        } else {
            available.forEach((tag) => picker.appendChild(option(tag)))
        }
        unfollow = this.raisePicker(picker, beside.parentElement)
        setTimeout(() => document.addEventListener('click', dismiss), 0)
    }

    /**
     * Raises a picker just opened in `holder` to the top layer (see `raiseToTopLayer`), at the
     * place it opened in, and keeps it there beside `holder` as the page scrolls or the window
     * is resized - within the window, while the field is in it. Answers what stops it following,
     * or null where it stays in the row as it was drawn.
     */
    raisePicker(picker, holder) {
        const opened = picker.getBoundingClientRect()
        const from = holder.getBoundingClientRect()
        const dx = opened.left - from.left
        const dy = opened.top - from.top
        if (!raiseToTopLayer(picker)) return null
        const place = () => {
            if (!picker.isConnected) return stop()
            const field = holder.getBoundingClientRect()
            const width = picker.offsetWidth
            const height = picker.offsetHeight
            let top = field.top + dy
            // Lifted to end at the window's bottom rather than run past it - but only while the
            // field is still in sight, so that a field scrolled away takes its picker with it.
            if (top + height > window.innerHeight && field.bottom <= window.innerHeight) {
                top = Math.max(0, window.innerHeight - height - 4)
            }
            const left = Math.max(0, Math.min(field.left + dx, window.innerWidth - width - 4))
            picker.style.left = `${left}px`
            picker.style.top = `${top}px`
        }
        const stop = () => {
            window.removeEventListener('scroll', place, true)
            window.removeEventListener('resize', place)
        }
        place()
        window.addEventListener('scroll', place, true)
        window.addEventListener('resize', place)
        return stop
    }

    /// The find box at the top of a long picker, and the chips that fit what is typed in it -
    /// `PICKER_SHOWS` of them at most, each made by `option(tag)` the first time it is shown.
    /// `haystack(tag)` is the text a tag is found by.
    letPickerFind(picker, available, option, haystack, pick, close) {
        picker.classList.add('tag-picker-finds')
        const find = document.createElement('input')
        find.type = 'search'
        find.className = 'tag-picker-find'
        find.placeholder = 'find'
        find.setAttribute('aria-label', 'find')
        find.addEventListener('click', (event) => event.stopPropagation())
        picker.appendChild(find)
        const more = document.createElement('span')
        more.className = 'tag-picker-more'

        const haystacks = available.map((tag) => haystack(tag))
        const made = new Map()
        const madeFor = (tag) => {
            if (!made.has(tag)) made.set(tag, option(tag))
            return made.get(tag)
        }
        let shown = []
        let lit = -1
        const light = (at) => {
            if (shown[lit]) shown[lit].option.classList.remove('tag-option-lit')
            lit = at
            const now = shown[lit]
            if (!now) return
            now.option.classList.add('tag-option-lit')
            if (now.option.scrollIntoView) now.option.scrollIntoView({ block: 'nearest' })
        }
        const draw = (words) => {
            const fits = available.filter((_, i) => words.every((word) => haystacks[i].includes(word)))
            shown = fits.slice(0, PICKER_SHOWS).map((tag) => ({ tag, option: madeFor(tag) }))
            while (picker.lastChild !== find) picker.lastChild.remove()
            shown.forEach(({ option }) => picker.appendChild(option))
            if (fits.length > shown.length) {
                more.textContent = `${fits.length - shown.length} more - type to narrow`
                picker.appendChild(more)
            }
        }
        draw([])
        find.addEventListener('input', () => {
            const words = find.value.toLowerCase().split(/\s+/).filter(Boolean)
            light(-1)
            draw(words)
            // Something typed lights the first that fits, so Enter takes it.
            if (words.length > 0 && shown.length > 0) light(0)
        })
        find.addEventListener('keydown', (event) => {
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault()
                if (shown.length === 0) return
                const step = event.key === 'ArrowDown' ? 1 : -1
                light(lit < 0 ? (step > 0 ? 0 : shown.length - 1) : (lit + step + shown.length) % shown.length)
            } else if (event.key === 'Enter') {
                event.preventDefault()
                if (shown[lit]) pick(shown[lit].tag)
            } else if (event.key === 'Escape') {
                event.preventDefault()
                event.stopPropagation()
                close()
            }
        })
        find.focus()
    }

    /// The text a picker finds an entry of a vocabulary by, in lower case: the fields `by` names,
    /// or else its key, name and title. An entry of a part not read has only the latter.
    pickerHaystack(tag, known, by) {
        const entry = known && known.entry
        if (by.length > 0 && entry) {
            return by.map((name) => {
                const field = this.entryField(entry, name)
                return field ? textWithoutIcons(this.valuesWithin(field).join(' ')) : ''
            }).join(' ').toLowerCase()
        }
        return [tag, known ? nameAsText(known.name || '') : '', (known && known.hover) || ''].join(' ').toLowerCase()
    }
}
