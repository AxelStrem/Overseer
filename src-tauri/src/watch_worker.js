// One stream of changes for every tab of a browser on this server - see `sharedWatch` in the
// bridge. The browser keeps one of these for all tabs, for as long as any is open, so nothing has
// to choose which tab holds the stream or hand it on when that tab goes.
//
// Each tab says which documents it shows; the stream watches all of them, and is opened again when
// that changes. A tab is sent only what is heard of its own documents.
const base = new URL(self.location.href).searchParams.get('base') || ''
// What each tab wants, by its port, and the last heard of each document.
const wanted = new Map()
const last = new Map()
let source = null
let watching = ''
let reopening = null

const reopenSoon = () => {
    clearTimeout(reopening)
    reopening = setTimeout(reopen, 50)
}

function reopen() {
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
        for (const [port, names] of wanted) {
            if (names.includes(said.document)) port.postMessage({ kind: 'heard', ...said })
        }
    })
    opened.addEventListener('refused', (event) => console.warn('not watched:', event.data))
    // A refused or failed answer - a deploy, say - ends the stream: opened again a little later.
    opened.onerror = () => {
        if (opened !== source || opened.readyState !== EventSource.CLOSED) return
        source = null
        watching = ''
        clearTimeout(reopening)
        reopening = setTimeout(reopen, 10000)
    }
}

const forget = (port) => {
    if (wanted.delete(port)) reopenSoon()
}

self.onconnect = (event) => {
    const port = event.ports[0]
    if (typeof EventSource !== 'function') {
        port.postMessage({ kind: 'unable' })
        return
    }
    port.onmessage = ({ data }) => {
        if (!data) return
        if (data.kind === 'gone') return forget(port)
        if (data.kind !== 'want') return
        const names = data.names || []
        const before = wanted.get(port) || []
        if (names.length) wanted.set(port, names)
        else wanted.delete(port)
        // The stream says a document's version only when it opens and when it moves: a tab that
        // comes to one already watched is told what was last heard of it.
        for (const name of names) {
            if (!before.includes(name) && last.has(name)) port.postMessage({ kind: 'heard', ...last.get(name) })
        }
        reopenSoon()
    }
    // A tab that went without saying so - one that crashed - where the browser tells of it.
    port.addEventListener('close', () => forget(port))
}
