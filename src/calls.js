import { invoke } from '@tauri-apps/api/core'
import { docAddress, fullName, accessOf } from './account.js'
import { copyText } from './clipboard.js'

/**
 * What a document's `call` asks of the page: one operation of a fixed set, run once the press is
 * answered.
 *
 * Opening a document, changing a password, signing out are the host's to do, never the
 * document's - so a press only names them, with its arguments worked out, and this runs them.
 * Each does what the drawer's own buttons do, through the same commands and the same account
 * routes, and the server checks each request as it checks one made by hand: a document can ask
 * for nothing its viewer could not already do.
 *
 * An operation answers with a sentence, a key or a link, or with nothing. A failure answers with
 * its sentence. Either goes into the call's guarded `into` field when it has one; a failure with
 * nowhere to go is said on the status line.
 */

/// The account routes, which are no command of the page's: refused with the server's sentence.
export async function request(method, url, body) {
    const options = { method, headers: {} }
    if (body !== undefined) {
        options.headers['Content-Type'] = 'application/json'
        options.body = JSON.stringify(body)
    }
    const response = await fetch(url, options)
    const answer = await response.json().catch(() => null)
    if (!response.ok) throw new Error((answer && answer.error) || `failed (${response.status})`)
    return answer
}

/// An operation this host does not have: the desktop keeps no accounts, a browser opens no file
/// from the disk.
export class NotHere extends Error {
    constructor(name) {
        super(`"${name}" is not available here`)
    }
}

const text = (value) => (value === undefined || value === null ? '' : String(value))

/// What each entry of a person's sharing comes to, as `GET /account/sharing` answers it: one
/// markdown line an entry, naming the documents it covers and the accounts it is with.
export function describeReach(answer) {
    const shares = (answer && answer.shares) || []
    if (!shares.length) return 'Nothing is shared.'
    const plain = (s) => text(s).replace(/[\\`*_[\]<>]/g, (c) => '\\' + c)
    return shares.map((share) => {
        const documents = share.documents.length
            ? share.documents.map((d) => plain(d.split('/').slice(1).join('/'))).join(', ')
            : 'no document'
        const people = share.people.length ? share.people.map(plain).join(', ') : 'no one'
        return `- **${plain(share.document)}** - ${plain(share.can)} - ${documents}, with ${people}`
    }).join('\n')
}

/// The operations, by name, each given the call's arguments and the app. Where one needs a host,
/// `browser` or `desktop` says which.
///
/// Each is given a third argument, how it was pressed: `{ newTab: true }` for a middle click or a
/// Ctrl+click, which the operations in `OPENING_CALLS` answer by going there in a tab of its own.
export const OPERATIONS = {
    async open({ path }, app, how = {}) {
        const place = text(path)
        const newTab = !!how.newTab && inBrowser()
        // With nothing named, a browser goes to every document there is to open.
        if (!place && inBrowser()) return void navigate('/', newTab)
        if (!place) throw new Error('Nothing to open.')
        if (newTab) {
            // The page stays as it is, drawer and all, and a second tab of the document already
            // open is what a middle click on it asks for.
            const full = await fullName(place)
            return void navigate(docAddress(full || place), true)
        }
        // Lying over the page, the drawer makes way for what was opened from it.
        if (app.drawer && app.drawer.overlaid()) app.drawer.fold(true)
        if (place === (app.currentFile ? String(app.currentFile) : null)) return
        if (!inBrowser()) {
            await app.loadFile(place)
            return
        }
        // Shown in this page where it can be, at its own address, so back comes here again:
        // starting the page over would ask again for everything the drawer already holds. Said
        // from here on, so the drawer does not catch up with a document about to be left.
        const inPlace = typeof app.canShowInPlace === 'function' && app.canShowInPlace()
        if (inPlace) app.switching = true
        try {
            // A drawer names a person's own documents short; the address names them in full, so
            // the two are compared as the server resolves them - see `fullName`.
            const access = await accessOf(place)
            const full = access && access.document
            const open = app.account && app.account.document
            if (full && open && full === open) return
            if (!full || !inPlace) return void navigate(docAddress(full || place))
            const was = window.location.pathname + window.location.search + window.location.hash
            const address = docAddress(full)
            let pushed = false
            try {
                window.history.pushState({ doc: full }, '', address)
                pushed = true
                if (await app.showInPlace(full, access)) return
            } catch (e) {
                console.warn('[Overseer] could not show the document in place', e)
            }
            // Anything that stopped it goes there as before.
            if (pushed) {
                try { window.history.replaceState(null, '', was) } catch (_) { /* going anyway */ }
            }
            navigate(address)
        } finally {
            if (inPlace) app.switching = false
        }
    },
    async undo(_, app) {
        await app.undoLastChange()
    },
    async look({ theme, mode, week_start }, app) {
        const choice = {}
        if (text(theme)) choice.theme = text(theme)
        if (text(mode)) choice.mode = text(mode)
        if (text(week_start)) choice.weekStart = text(week_start)
        const settings = await invoke('settings_choose', choice)
        if (app.drawer) {
            app.drawer.settings = settings
            await app.drawer.redraw()
        } else if (app.currentFile && typeof app.loadFile === 'function') {
            await app.loadFile(app.currentFile)
        }
    },
    // `colour` is the old spelling of `color`, taken for a while from a drawer not yet changed.
    save_profile: browser(async ({ name, color, colour, icon, shape, bot }, app) => {
        if (!text(name).trim()) throw new Error('A name cannot be empty.')
        const person = await request('POST', '/account/me', {
            name: text(name).trim(), color: text(color ?? colour), icon: text(icon), shape: text(shape),
            bot: text(bot) === 'true'
        })
        if (app.account) app.account.person = person
        return 'Saved.'
    }),
    change_password: browser(async ({ current, password }) => {
        await request('POST', '/account/me', { password: text(password), current: text(current) })
        return 'Changed.'
    }),
    make_key: browser(async ({ name }) => {
        if (!text(name).trim()) throw new Error('A key needs a name.')
        const made = await request('POST', '/account/keys', { name: text(name).trim() })
        return made.key
    }),
    drop_key: browser(async ({ name }) => {
        await request('DELETE', '/account/keys/' + encodeURIComponent(text(name)))
        return `Revoked "${text(name)}".`
    }),
    invite: browser(async () => {
        const made = await request('POST', '/account/invite', {})
        return window.location.origin + made.link
    }),
    reset_password: browser(async ({ person }) => {
        if (!text(person)) throw new Error('Whose password?')
        const made = await request('POST', '/account/invite', { reset: text(person) })
        return window.location.origin + made.link
    }),
    sharing: browser(async (_, app, how = {}) => {
        const made = await request('POST', '/account/sharing', {})
        navigate(docAddress(made.document), !!how.newTab)
    }),
    sharing_reach: browser(async () => describeReach(await request('GET', '/account/sharing'))),
    sign_out: browser(async () => {
        try {
            await fetch('/signout', { method: 'POST' })
        } catch (_) { /* the sign-in page is where this goes either way */ }
        navigate('/signin')
    }),
    async copy({ text: what, link }, app) {
        const line = link === undefined || link === null ? text(what) : linkTo(text(link), app)
        await copyText(line)
        return 'Copied.'
    },
    async fold_drawer({ folded }, app) {
        if (!app.drawer) return
        app.drawer.fold(folded === undefined || folded === null ? !app.drawer.isFolded() : !!folded)
    },
    // The source editor under the document, opened or closed - see `OverseerApp.toggleSource`.
    async source({ open }, app) {
        if (typeof app.toggleSource !== 'function') throw new NotHere('source')
        await app.toggleSource(open === undefined || open === null ? null : !!open)
    },
    // What a document calls itself, its first tab's label: nothing for one the viewer may not
    // read, or that names none, so a drawer can fall back to what it has.
    async describe({ path }) {
        const place = text(path).trim()
        if (!place) return ''
        return text(await invoke('document_label', { path: place }))
    },
    // A new document wherever the viewer may write a document's text - their own folder, or one
    // shared with them with `edit_source` - and then opened. Left closed with `open=false`, it
    // answers its full name instead, so that one press can make a second document naming it.
    new_document: browser(async ({ path, text: start, from, open }, app, how = {}) => {
        const made = await makeDocument(path, { text: start, from })
        if (open === false || open === 'false') return made
        navigate(docAddress(made), !!how.newTab)
    }),
    open_file: desktop(async (_, app) => { await app.openFile() }),
    new_file: desktop(async (_, app) => { await app.newFile() }),
}

/// The operations that go to a document, which a middle click or a Ctrl+click on what calls them
/// opens in a new tab instead - see `OverseerRenderer.opensADocument`.
export const OPENING_CALLS = new Set(['open', 'sharing', 'new_document'])

/// The name a new document is made under: as written, with `.os` added when it names no
/// extension of its own.
export function newDocumentName(path) {
    const name = text(path).trim().replace(/^\/+/, '')
    if (!name || name.endsWith('/')) throw new Error('Name the new document.')
    const file = name.split('/').pop()
    return file.includes('.') ? name : name + '.os'
}

/// What a new document starts as: one empty tab, labelled with its file's name, that its owner
/// may change in the page.
export function newDocumentText(name) {
    // A quote or a backslash would have to be escaped in the label; a label goes without them.
    const label = name.split('/').pop().replace(/\.[^.]*$/, '').replace(/["\\]/g, '')
    return `tab main (label="${label}", mutable=true) {\n}\n`
}

/// The text of a document the viewer may read, as `GET /v1/source` gives it - a library's
/// (`library:examples/games/life.os`) as well as a person's.
async function sourceOf(document) {
    const response = await fetch('/v1/source?document=' + encodeURIComponent(document))
    const answer = await response.json().catch(() => null)
    if (!response.ok || !answer || typeof answer.text !== 'string') {
        throw new Error((answer && answer.error) || `Could not read "${document}".`)
    }
    return answer.text
}

/// Make a document through `PUT /v1/source`, never over one already there, and answer its full
/// name as the server gives it. The server decides whether the viewer may write there, as it
/// does for a program with a key, and refuses a text it cannot read. It starts as `text` when
/// given, as a copy of the document `from` names when that is, and otherwise as one empty tab.
export async function makeDocument(path, { text: start, from } = {}) {
    const name = newDocumentName(path)
    const given = text(start)
    const source = text(from).trim()
    if (given && source) throw new Error('Give the new document a text or a source, not both.')
    const body = given || (source ? await sourceOf(source) : newDocumentText(name))
    const response = await fetch('/v1/source?document=' + encodeURIComponent(name), {
        method: 'PUT',
        headers: { 'Content-Type': 'text/plain; charset=utf-8', 'If-None-Match': '*' },
        body,
    })
    const answer = await response.json().catch(() => null)
    if (response.status === 412) throw new Error('There is a document of that name already.')
    if (!response.ok) throw new Error((answer && answer.error) || `failed (${response.status})`)
    return (answer && answer.document) || name
}

/// A link to the document being shown, at a node of it when `address` names one: its address as
/// the API writes it, after `#`, which the page follows to that node. The document is named in
/// full, as the server named it, so that whoever the link reaches opens the same one. Only the
/// page knows where it was opened from - the server may sit behind a proxy - and the desktop app
/// has no address to give.
export function linkTo(address, app) {
    if (!inBrowser()) throw new NotHere('link')
    const account = app && app.account
    const name = (account && (account.document || account.documentName())) || null
    if (!name) throw new Error('This document has no link.')
    const node = String(address || '').replace(/^\/+/, '')
    // Brackets kept as the API writes them: a link to `[scan]` reads as one.
    const fragment = encodeURI(node).replace(/#/g, '%23').replace(/%5B/g, '[').replace(/%5D/g, ']')
    return window.location.origin + docAddress(name) + (node ? '#' + fragment : '')
}

function inBrowser() {
    return typeof window !== 'undefined' && window.__OVERSEER_HOST__ === 'browser'
}

/// Go to `url`, here or in a tab of its own. The new tab is cut off from this page once it is
/// open; asking for that in `window.open` itself would leave no way to tell that a pop-up
/// blocker stopped it, and a press that seemingly did nothing is worse than one that says why.
function navigate(url, newTab = false) {
    if (!newTab) return void window.location.assign(url)
    const tab = window.open(url, '_blank')
    if (!tab) throw new Error('The browser blocked the new tab.')
    try { tab.opener = null } catch (_) { /* cut off or not, it is open */ }
}

function browser(operation) {
    operation.host = 'browser'
    return operation
}

function desktop(operation) {
    operation.host = 'desktop'
    return operation
}

/**
 * Run one operation. Answers what it gave - text, or null for nothing - and whether it failed.
 * Never throws: a call that fails is said, and the calls after it still run.
 */
export async function runCall(call, app, operations = OPERATIONS, how = {}) {
    const name = call && call.name
    const operation = Object.prototype.hasOwnProperty.call(operations, name) ? operations[name] : null
    try {
        if (!operation) throw new NotHere(name)
        if (operation.host && operation.host !== (inBrowser() ? 'browser' : 'desktop')) throw new NotHere(name)
        const answer = await operation((call && call.args) || {}, app, how || {})
        return { answer: answer === undefined || answer === null ? null : String(answer), failed: false }
    } catch (e) {
        if (!(e instanceof NotHere)) console.warn(`[Overseer] the call "${name}" failed`, e)
        return { answer: (e && e.message) || `"${name}" failed`, failed: true }
    }
}
