// Lets the Overseer frontend run in a browser, unchanged.
//
// The frontend talks to the desktop app through exactly one call - invoke(cmd, args) - and
// @tauri-apps/api implements that by calling window.__TAURI_INTERNALS__.invoke. Defining that
// here is enough for the whole application to work against an HTTP server instead: the
// renderer, the DSL and the layout are none the wiser, and there is no second copy of the
// frontend to keep in step with the first.
(function () {
    // Said for the page, which opens a document by going to its address here and by loading its
    // file in the desktop app - see the drawer.
    window.__OVERSEER_HOST__ = 'browser'

    // Which document this tab is looking at. The server has several and, unlike the desktop
    // app, cannot assume - a mount is written relative to the document that declares it.
    //
    // Named either by following a link to the document itself, which is what someone pasting
    // an address will do, or by ?doc= for a page opened at the root.
    //
    // An example, under /examples/, is one of the examples the server shows anyone, and is asked
    // of them rather than of anyone's documents: every call goes under the same prefix.
    //
    // A document opened from the drawer is shown in this same page, at its own address - see
    // `__overseerSwitch` - so the name changes as the page runs, but the prefix never does.
    const path = decodeURIComponent(window.location.pathname || '')
    const base = path.startsWith('/examples/') ? '/examples' : ''
    function nameInTheAddress() {
        const here = decodeURIComponent(window.location.pathname || '')
        if (base) return here.slice('/examples/'.length)
        if (here.startsWith('/doc/')) return here.slice('/doc/'.length)
        return new URLSearchParams(window.location.search).get('doc')
    }
    let documentName = nameInTheAddress()

    // Who is asking, for as long as this tab is open.
    //
    // The server keeps what each viewer is looking at - which day, what is folded - apart from
    // the documents, so two tabs can look at different days without writing over each other.
    // It cannot do that without being told them apart. Kept in sessionStorage so a reload keeps
    // the day it was on, and so a second tab is genuinely a second viewer.
    const session = (() => {
        const minted = () => (crypto.randomUUID ? crypto.randomUUID()
            : `${Date.now()}-${Math.random().toString(36).slice(2)}`)
        try {
            const held = sessionStorage.getItem('overseer.session')
            if (held) return held
            const fresh = minted()
            sessionStorage.setItem('overseer.session', fresh)
            return fresh
        } catch (_) {
            // Private windows and blocked storage: a session that lasts as long as the page is
            // still better than everyone sharing one.
            return minted()
        }
    })()

    // Whether the browser is light or dark, which a document whose settings say `mode = "system"`
    // is worked out in. Asked on every call rather than kept, so a switch of the computer's own
    // setting is in the next request.
    const scheme = () => {
        try {
            return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
        } catch (_) {
            return 'light'
        }
    }

    // The first day of the week in the browser's locale, which a document whose settings say
    // `week_start = "system"` counts weeks from. A browser that cannot say starts them on Monday.
    const DAYS = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday']
    const weekStart = () => {
        try {
            const locale = new Intl.Locale(navigator.language || 'en')
            const info = typeof locale.getWeekInfo === 'function' ? locale.getWeekInfo() : locale.weekInfo
            return DAYS[((info && info.firstDay) || 1) - 1] || DAYS[0]
        } catch (_) {
            return DAYS[0]
        }
    }

    // A request is about this tab's document, unless it names another: the drawer draws a document
    // of its own beside the one open, and says which it is, and which is open beside it - which
    // the server tells the drawer's document as `host/open`. Named in the invoke's options, never
    // in its arguments, which are the command's own.
    const OF = 'Overseer-Document'
    const BESIDE = 'Overseer-Open'
    const said = (options, name) => {
        const headers = options && options.headers
        if (!headers) return undefined
        const value = typeof headers.get === 'function' ? headers.get(name) : headers[name]
        // Encoded by the pane, for the desktop's sake - see `DocumentPane.ask`.
        return value == null ? undefined : decodeURIComponent(value)
    }

    // The most a request's body may weigh, which the server puts in place of the mark when it
    // serves this file. A body over it is refused by the server with a dropped connection, which
    // a browser reports as no more than a failure to fetch, so it is measured here and said.
    // Served any other way the mark stays, and no limit is known.
    const MOST_BYTES = Number('__API_MOST_BYTES__') || Infinity
    const megabytes = (bytes) => `${Math.ceil(bytes / (1024 * 1024))} MB`

    // Nobody answered: what was asked never reached a document, or its answer was lost. Marked so
    // that the page does not go on to ask in another way, which would only fail again - or, with
    // the server just back, go on without what was typed.
    const notReached = () => Object.assign(new Error('the server could not be reached'), { unreached: true })

    async function call(cmd, args, options) {
        const asked = { document: said(options, OF) ?? documentName, session, scheme: scheme(), week_start: weekStart(), args: args || {} }
        const open = said(options, BESIDE)
        if (open) asked.open = open
        const json = JSON.stringify(asked)
        // Only a body that could be over is encoded to be counted: a character weighs three bytes at most.
        if (MOST_BYTES !== Infinity && json.length * 3 > MOST_BYTES) {
            const size = new TextEncoder().encode(json).length
            if (size > MOST_BYTES) {
                throw new Error(`it is ${megabytes(size)}, and this server takes at most ${megabytes(MOST_BYTES)} at once`)
            }
        }
        let response
        try {
            response = await fetch(`${base}/api/${encodeURIComponent(cmd)}`, {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: json,
            })
        } catch (_) {
            throw notReached()
        }
        const body = await response.json().catch(() => null)
        // A session that ran out while the page was open: the way back in, and back here after,
        // rather than a page whose every call now fails - at the node it was showing, too.
        if (response.status === 401) {
            const here = window.location.pathname + window.location.search + window.location.hash
            window.location.assign('/signin?next=' + encodeURIComponent(here))
        }
        if (!response.ok) {
            // A proxy answering for a server that is away, as during a deploy.
            if ([502, 503, 504].includes(response.status) && !(body && body.error)) throw notReached()
            // A body refused before it was read - by the server's own limit or a proxy's in front
            // of it - answers with no sentence of its own; the person is told what was wrong.
            const said = (body && body.error) ||
                (response.status === 413 ? 'it is too large for the server to take' : `${cmd} failed (${response.status})`)
            const error = new Error(said)
            // A press the document refused, with its sentence for whoever pressed.
            if (body && typeof body.refused === 'string') error.refused = body.refused
            if (response.status === 401) error.signedOut = true
            throw error
        }
        return body === null ? null : body.result
    }

    window.__TAURI_INTERNALS__ = {
        invoke: (cmd, args, options) => {
            // Raw byte payloads exist to avoid the desktop IPC's cost for a large document.
            // That cost is not this transport's, and a body of bytes would only have to be
            // decoded again, so it travels as JSON here.
            if (args instanceof Uint8Array || args instanceof ArrayBuffer) {
                const text = new TextDecoder().decode(args)
                return call(cmd, JSON.parse(text), options)
            }
            return call(cmd, args, options)
        },
        // Present so nothing that probes for it has to special-case its absence.
        transformCallback: (callback) => callback,
        convertFileSrc: (path) => path,
    }

    // A pane's document is watched as this tab's is, and told what is heard: answers how to stop.
    window.__overseerWatch = (name, app) => listen(name, () => app)

    // How to stop watching the document this tab shows.
    let stopWatching = null

    // Show another document in this page, in place of a whole new one: what is asked from now on
    // is about `name`, and the stream follows it once `load` - the page's - has drawn it, so that
    // nothing heard of it arrives before the page holds it. Answers whether it was shown; a
    // document opened meanwhile wins. Only under /doc/, which is where the page goes for any
    // document: an example is asked under a prefix of its own, which a switch would have to change.
    if (!base) {
        window.__overseerSwitch = async (name, load) => {
            if (stopWatching) stopWatching()
            stopWatching = null
            documentName = name
            await load()
            if (documentName !== name) return false
            stopWatching = listen(name, () => window.app)
            revealFromLink()
            return true
        }
        // Back and forward between documents shown in place. The address says which; a move
        // within one document - the node after `#` - is `revealFromLink`'s. One listener for the
        // page, whichever bridge ran last, as each has a document of its own to compare with.
        if (window.__overseerBackAndForth) window.removeEventListener('popstate', window.__overseerBackAndForth)
        window.__overseerBackAndForth = () => {
            const name = nameInTheAddress()
            const app = window.app
            // The page names the document in full once the server has said it - see
            // `Account.showFullName` - where it was opened at its short name.
            const full = app && app.account && app.account.document
            if (name === documentName || (name && name === full)) return
            if (!name || !app || typeof app.showInPlace !== 'function') return window.location.reload()
            app.showInPlace(name).then((shown) => { if (!shown) window.location.reload() }, () => window.location.reload())
        }
        window.addEventListener('popstate', window.__overseerBackAndForth)
    }

    if (!documentName) {
        window.addEventListener('DOMContentLoaded', () => {
            const target = document.getElementById('status-message')
            if (target) {
                target.textContent = 'Choose a document from the menu, or open one by its address, for example /doc/tasks.os'
            }
        })
    } else {
        // The desktop app opens a document through a file dialog, which a browser has no
        // business showing for files on the server. The name in the URL takes its place.
        window.addEventListener('DOMContentLoaded', openFromTheAddress)
    }

    // Not returned from early for a page with no document: the drawer's pane is watched there
    // too, and a document can still be switched to, and both need what is declared below.
    function openFromTheAddress() {
        const open = () => {
            if (!window.app || typeof window.app.loadFile !== 'function') {
                return setTimeout(open, 20)
            }
            const name = documentName
            window.app.loadFile(name).then(() => {
                if (name !== documentName) return
                stopWatching = listen(name, () => window.app)
                revealFromLink()
            }).catch((e) => {
                console.error('could not open', name, e)
            })
        }
        open()
    }

    // A link may name a node after `#`, by its address as the API writes it -
    // /doc/ap31/projects/overseer.os#project/Items/[scan] - to show it as a press on its chip does.
    // The part after `#` never reaches the server, so the server has nothing to do for it.
    const revealFromLink = () => {
        let address = ''
        try { address = decodeURIComponent((window.location.hash || '').slice(1)) } catch (_) { return }
        if (address && window.app && typeof window.app.revealAddress === 'function') window.app.revealAddress(address)
    }
    window.addEventListener('hashchange', revealFromLink)

    // Told each time the document's file changes - the bot writing to it, most of the day - so
    // the page catches up without a reload: see `heardTheFile`. The browser reconnects by itself
    // after a dropped connection, and the server then says the version as it is, so a write made
    // in between is caught up with too. A refused or failed answer - a deploy, say - ends the
    // stream, and it is opened again a little later.
    //
    // Every tab shares one stream where the browser lets them - see `sharedWatch`.
    function listen(name, app) {
        if (typeof EventSource !== 'function') return () => {}
        const shared = sharedWatch()
        return shared ? shared.listen(name, app) : listenAlone(name, app)
    }

    // What the server said of a document, told to the page showing it: what its mounts read
    // first, then the version - see `heardItReads`.
    function tell(app, version, readFrom) {
        const heard = app()
        try {
            if (readFrom && heard && heard.heardItReads) heard.heardItReads(readFrom)
            if (heard && heard.heardTheFile) heard.heardTheFile(version)
        } catch (e) {
            console.warn('could not take a change made elsewhere', e)
        }
    }

    // One stream for every tab of this browser on this server, held by a shared worker - see
    // `watch_worker.js`. Over plain HTTP a browser opens at most six connections to a server and a
    // stream holds one for good, so a few tabs - each with its drawer - left none for anything
    // else, and the next page waited forever. A worker rather than a lock between tabs, because
    // a browser offers locks only to pages served over HTTPS.
    //
    // A browser without shared workers, or a worker that cannot load or cannot open a stream,
    // leaves each tab its own stream, as before.
    let shared
    function sharedWatch() {
        if (shared !== undefined) return shared
        if (typeof SharedWorker !== 'function') return (shared = null)
        let worker
        try {
            worker = new SharedWorker(`/__overseer/watch-worker.js?base=${encodeURIComponent(base)}`, { name: 'overseer-watch' })
        } catch (_) {
            return (shared = null)
        }
        const port = worker.port
        // Each page listening, with the document it shows.
        const subscribed = new Set()
        const names = () => [...new Set([...subscribed].map((s) => s.name))]
        // The last heard of each document, for a page that comes to one this tab already shows.
        const heardOf = new Map()
        let alone = false
        const announce = () => { if (!alone) port.postMessage({ kind: 'want', names: names() }) }
        const fallBack = () => {
            if (alone) return
            alone = true
            for (const s of subscribed) s.stopAlone = listenAlone(s.name, s.app)
        }
        port.onmessage = ({ data }) => {
            if (!data) return
            if (data.kind === 'unable') return fallBack()
            if (data.kind !== 'heard') return
            heardOf.set(data.document, data)
            for (const s of subscribed) if (s.name === data.document) tell(s.app, data.version, data.read_from)
        }
        worker.onerror = fallBack
        window.addEventListener('pagehide', () => { if (!alone) port.postMessage({ kind: 'gone' }) })
        window.addEventListener('pageshow', (event) => { if (event.persisted) announce() })

        return (shared = {
            listen(name, app) {
                const one = { name, app, stopAlone: null }
                const fresh = !names().includes(name)
                subscribed.add(one)
                if (alone) one.stopAlone = listenAlone(name, app)
                else if (fresh) announce()
                else if (heardOf.has(name)) tell(app, heardOf.get(name).version, heardOf.get(name).read_from)
                return () => {
                    if (!subscribed.delete(one)) return
                    if (one.stopAlone) one.stopAlone()
                    if (names().includes(name)) return
                    heardOf.delete(name)
                    announce()
                }
            },
        })
    }

    // The tab's own stream, for a browser that cannot share one.
    function listenAlone(name, app) {
        let source = null
        let stopped = false
        const open = () => {
            if (stopped) return
            source = new EventSource(`${base}/v1/watch?document=${encodeURIComponent(name)}`)
            // What the files the document mounts say, just before each version - see `heardItReads`.
            source.addEventListener('read', (event) => {
                const heard = app()
                try { heard && heard.heardItReads && heard.heardItReads(event.data) } catch (e) {
                    console.warn('could not take a change made elsewhere', e)
                }
            })
            source.addEventListener('changed', (event) => {
                const heard = app()
                try { heard && heard.heardTheFile && heard.heardTheFile(event.data) } catch (e) {
                    console.warn('could not take a change made elsewhere', e)
                }
            })
            source.onerror = () => {
                if (source.readyState !== EventSource.CLOSED) return
                setTimeout(open, 10000)
            }
        }
        open()
        return () => {
            stopped = true
            if (source) source.close()
        }
    }
})()
