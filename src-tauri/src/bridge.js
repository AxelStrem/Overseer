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
    const path = decodeURIComponent(window.location.pathname || '')
    const base = path.startsWith('/examples/') ? '/examples' : ''
    const documentName = (() => {
        if (base) return path.slice('/examples/'.length)
        if (path.startsWith('/doc/')) return path.slice('/doc/'.length)
        return new URLSearchParams(window.location.search).get('doc')
    })()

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
            throw new Error('the server could not be reached')
        }
        const body = await response.json().catch(() => null)
        // A session that ran out while the page was open: the way back in, and back here after,
        // rather than a page whose every call now fails - at the node it was showing, too.
        if (response.status === 401) {
            const here = window.location.pathname + window.location.search + window.location.hash
            window.location.assign('/signin?next=' + encodeURIComponent(here))
        }
        if (!response.ok) {
            // A body refused before it was read - by the server's own limit or a proxy's in front
            // of it - answers with no sentence of its own; the person is told what was wrong.
            const said = (body && body.error) ||
                (response.status === 413 ? 'it is too large for the server to take' : `${cmd} failed (${response.status})`)
            const error = new Error(said)
            // A press the document refused, with its sentence for whoever pressed.
            if (body && typeof body.refused === 'string') error.refused = body.refused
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

    if (!documentName) {
        window.addEventListener('DOMContentLoaded', () => {
            const target = document.getElementById('status-message')
            if (target) {
                target.textContent = 'Choose a document from the menu, or open one by its address, for example /doc/tasks.os'
            }
        })
        return
    }

    // The desktop app opens a document through a file dialog, which a browser has no business
    // showing for files on the server. The name in the URL takes its place.
    window.addEventListener('DOMContentLoaded', () => {
        const open = () => {
            if (!window.app || typeof window.app.loadFile !== 'function') {
                return setTimeout(open, 20)
            }
            window.app.loadFile(documentName).then(() => {
                listen(documentName, () => window.app)
                revealFromLink()
            }).catch((e) => {
                console.error('could not open', documentName, e)
            })
        }
        open()
    })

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
    // Every tab shares one stream where the browser can tell tabs apart - see `sharedWatch`.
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

    // One stream for every tab of this browser on this server, held by whichever tab holds the
    // lock, and what it hears passed on to the others. Over plain HTTP a browser opens at most six
    // connections to a server and a stream holds one for good, so a few tabs - each with its
    // drawer - left none for anything else, and the next page waited forever.
    //
    // A tab says which documents it wants; the holder watches all of them, and opens the stream
    // again when that changes. When the holder goes, the lock passes to the next tab, which asks
    // the others what they want. A tab shown again checks the holder still answers, and takes the
    // lock from one that does not - a tab the browser froze.
    let shared
    function sharedWatch() {
        if (shared !== undefined) return shared
        const locks = typeof navigator !== 'undefined' && navigator.locks
        if (typeof BroadcastChannel !== 'function' || !locks || typeof locks.request !== 'function') {
            return (shared = null)
        }
        const LOCK = `overseer-watch:${base}`
        const tab = crypto.randomUUID ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`
        const channel = new BroadcastChannel(LOCK)
        const post = (message) => channel.postMessage(message)
        // What this tab shows, by document: the pages to tell.
        const mine = new Map()
        // While this tab holds the lock: what each tab wants, and the last heard of each document.
        const wanted = new Map()
        const last = new Map()
        let holding = false
        let letGo = null
        let frozen = false
        let source = null
        let watching = ''
        let reopening = null
        let answered = false

        const heard = (said) => {
            for (const app of mine.get(said.document) || []) tell(app, said.version, said.read_from)
        }
        const announce = () => {
            const names = [...mine.keys()]
            if (holding) want(tab, names)
            else post({ kind: 'want', tab, names })
        }
        // A tab's wants, taken by the holder: what is already heard is told at once, since the
        // stream says a document's version only when it opens and when it moves.
        const want = (from, names) => {
            if (names.length) wanted.set(from, names)
            else wanted.delete(from)
            for (const name of names) {
                const said = last.get(name)
                if (!said) continue
                if (from === tab) heard(said)
                else post({ kind: 'heard', ...said })
            }
            reopenSoon()
        }
        const reopenSoon = () => {
            clearTimeout(reopening)
            reopening = setTimeout(reopen, 50)
        }
        const reopen = () => {
            if (!holding) return
            const names = [...new Set([...wanted.values()].flat())].sort()
            const key = names.join('\n')
            if (source && key === watching) return
            if (source) source.close()
            source = null
            watching = key
            last.clear()
            if (!names.length) return
            const opened = new EventSource(`${base}/v1/watch?${names.map((n) => `documents=${encodeURIComponent(n)}`).join('&')}`)
            source = opened
            opened.addEventListener('heard', (event) => {
                let said
                try { said = JSON.parse(event.data) } catch (_) { return }
                last.set(said.document, said)
                heard(said)
                post({ kind: 'heard', ...said })
            })
            opened.addEventListener('refused', (event) => console.warn('not watched:', event.data))
            opened.onerror = () => {
                if (opened !== source || opened.readyState !== EventSource.CLOSED) return
                source = null
                clearTimeout(reopening)
                reopening = setTimeout(reopen, 10000)
            }
        }
        const stopHolding = () => {
            holding = false
            letGo = null
            clearTimeout(reopening)
            if (source) source.close()
            source = null
            watching = ''
            wanted.clear()
            last.clear()
        }
        // One request in line at a time: a later one - a steal, a return from freezing - replaces it.
        let turn = 0
        let waiting = null
        const queue = (steal) => {
            const ours = ++turn
            if (waiting) waiting.abort()
            waiting = steal ? null : new AbortController()
            const options = steal ? { steal: true } : { signal: waiting.signal }
            locks.request(LOCK, options, () => new Promise((release) => {
                waiting = null
                holding = true
                letGo = release
                wanted.clear()
                want(tab, [...mine.keys()])
                post({ kind: 'roll' })
            })).catch(() => {}).finally(() => {
                if (ours !== turn) return
                stopHolding()
                // Taken by another tab: back in line, to hold it after that one.
                if (!frozen) queue(false)
            })
        }

        channel.onmessage = ({ data }) => {
            if (!data) return
            if (data.kind === 'heard' && !holding) heard(data)
            else if (data.kind === 'want' && holding) want(data.tab, data.names || [])
            else if (data.kind === 'gone' && holding) want(data.tab, [])
            else if (data.kind === 'roll' && !holding) announce()
            else if (data.kind === 'ping' && holding) post({ kind: 'pong' })
            else if (data.kind === 'pong') answered = true
        }
        window.addEventListener('pagehide', () => post({ kind: 'gone', tab }))
        window.addEventListener('pageshow', (event) => { if (event.persisted) announce() })
        document.addEventListener('visibilitychange', () => {
            if (document.visibilityState !== 'visible' || holding || !mine.size) return
            answered = false
            post({ kind: 'ping' })
            setTimeout(() => { if (!answered && !holding) queue(true) }, 2000)
        })
        // A frozen tab runs nothing, so it hands the lock on rather than sit on it.
        document.addEventListener('freeze', () => {
            frozen = true
            if (letGo) letGo()
        })
        document.addEventListener('resume', () => {
            if (!frozen) return
            frozen = false
            queue(false)
            announce()
        })
        queue(false)

        return (shared = {
            listen(name, app) {
                const apps = mine.get(name) || new Set()
                const fresh = apps.size === 0
                apps.add(app)
                mine.set(name, apps)
                if (fresh) announce()
                else if (holding && last.has(name)) tell(app, last.get(name).version, last.get(name).read_from)
                else if (!holding) post({ kind: 'want', tab, names: [...mine.keys()] })
                return () => {
                    apps.delete(app)
                    if (apps.size) return
                    mine.delete(name)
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
