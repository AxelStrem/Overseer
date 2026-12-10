// Where the page's time goes in a document: a preview.mjs script.
//
//   node scripts/preview.mjs <document.os> --script scripts/preview_timing.mjs
//
// It opens the document again three times as the page opens it (`loadFile`), then shows each of
// its tabs in turn, and for each says how long the main thread stayed busy - the end of the last
// frame that took more than 50 ms to come, within a few seconds - the longest such frame, how many
// elements the page holds, and each request the page made: its command, how long it took and how
// large its answer was. The server's share is the request's time; the rest is the page's.
//
// Run against the release server preview.mjs starts, with the browser it finds. The preview's own
// settle() is not used to time anything: a page with something animated never goes quiet, and
// settle() then waits out its limit.
await evaluate(() => {
    window.__calls = []
    const original = window.fetch
    window.fetch = async (url, init) => {
        const started = performance.now()
        const res = await original(url, init)
        const text = await res.clone().text()
        let asked = {}
        try { asked = JSON.parse(init?.body || '{}') } catch (_) {}
        window.__calls.push({
            command: String(url).split('/api/')[1] || String(url),
            document: asked.document,
            ms: Math.round(performance.now() - started),
            kb: Math.round(text.length / 1024),
        })
        return res
    }
    window.__frames = []
    const tick = (t) => { window.__frames.push(t); requestAnimationFrame(tick) }
    requestAnimationFrame(tick)
})

const busy = (since, span) => evaluate(([since, span]) => {
    const frames = window.__frames.filter((t) => t >= since && t <= since + span)
    let end = since
    let longest = 0
    for (let i = 1; i < frames.length; i++) {
        const gap = frames[i] - frames[i - 1]
        if (gap > 50) { end = frames[i]; longest = Math.max(longest, gap) }
    }
    return `busy ${Math.round(end - since)} ms, longest frame ${Math.round(longest)} ms`
}, [since, span])

const measured = async (what, act, span = 4000) => {
    const before = (await evaluate('window.__calls')).length
    const since = await evaluate('performance.now()')
    await evaluate(act)
    await wait(span)
    const calls = (await evaluate('window.__calls')).slice(before)
        .map((c) => `${c.command} ${c.ms} ms ${c.kb} KB${c.document ? ` (${c.document})` : ''}`)
    log(`${what}: ${await busy(since, span)}, ${await evaluate('document.querySelectorAll("*").length')} elements; ${calls.join('; ') || 'no requests'}`)
}

for (let run = 1; run <= 3; run++) {
    await measured(`open ${run}`, 'window.app.loadFile(window.app.currentFile)')
}
const labels = await evaluate(() => [...document.querySelectorAll('.tab-button')].map((b) => b.textContent.trim()))
for (const label of labels) {
    await measured(`tab ${label}`, `[...document.querySelectorAll('.tab-button')].find((b) => b.textContent.trim() === ${JSON.stringify(label)}).click()`)
}
