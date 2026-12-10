// Where the page's drawing goes in a document, by node kind and by function: a preview.mjs script.
//
//   node scripts/preview.mjs <document.os> --script scripts/preview_profile.mjs
//
// It turns the page's profile flag on (`localStorage.overseerProfile`, see src/profile.js) and
// reloads, then opens the document again RUNS times as the page opens it (`loadFile`). Each open
// is recorded twice: by the flag's own table of `renderNode` calls, each one's time without the
// nodes drawn inside it added up under its kind; and by a CPU profile taken over the DevTools
// protocol, its samples added up by the page's source file and by function. What prints is the
// median over the runs.
//
// The two are taken in separate opens, as the profiler's sampling slows what the flag times. The
// flag's table counts only what runs inside renderNode; the profile counts everything - the
// request, applying the answer, style and layout, and what the page does after drawing.
const RUNS = 5
const TOP = 25

await evaluate(() => { localStorage.overseerProfile = '1'; location.reload() })
await wait(1500)
for (let i = 0; i < 100 && !(await evaluate('!!(window.app && window.app.currentFile && window.__overseerDrawCost)')); i++) await wait(200)
await settle()

const median = (xs) => {
    const s = [...xs].sort((a, b) => a - b)
    return s.length ? s[Math.floor(s.length / 2)] : 0
}
const ms = (x) => x.toFixed(1).padStart(8)

// What the page's console says under the flag, `[profile] <label> <n> ms`, for each open.
await evaluate(() => {
    window.__profileSaid = []
    const warn = console.warn
    console.warn = (...args) => {
        if (typeof args[0] === 'string' && args[0].startsWith('[profile] ')) window.__profileSaid.push(args[0])
        return warn.apply(console, args)
    }
})

const kinds = new Map()
const phases = new Map()
for (let run = 0; run < RUNS; run++) {
    await evaluate(() => { window.__overseerDrawCost.reset(); window.__profileSaid.length = 0 })
    await evaluate('window.app.loadFile(window.app.currentFile)')
    await settle()
    const table = await evaluate(() => window.__overseerDrawCost.table())
    for (const k of table) {
        const known = kinds.get(k.kind) || { count: [], self: [] }
        known.count.push(k.count)
        known.self.push(k.self)
        kinds.set(k.kind, known)
    }
    for (const line of await evaluate('window.__profileSaid')) {
        const m = /^\[profile\]\s+(.*?)\s+([\d.]+) ms$/.exec(line)
        if (!m) continue
        if (!phases.has(m[1])) phases.set(m[1], [])
        phases.get(m[1]).push(Number(m[2]))
    }
}

log(`phases the page names, median of ${RUNS} opens:`)
for (const [label, xs] of phases) log(`${ms(median(xs))} ms  ${label.trim()} (x${xs.length / RUNS})`)

const rows = [...kinds].map(([kind, k]) => ({ kind, count: median(k.count), self: median(k.self) }))
    .sort((a, b) => b.self - a.self)
const drawTotal = rows.reduce((a, r) => a + r.self, 0)
log(`\nrenderNode by node kind, own time, median of ${RUNS} opens (sum ${drawTotal.toFixed(1)} ms):`)
log('      ms   share   nodes  us/node  kind')
for (const r of rows.slice(0, TOP)) {
    log(`${ms(r.self)} ${(100 * r.self / (drawTotal || 1)).toFixed(1).padStart(6)}% ${String(r.count).padStart(7)} ${(1000 * r.self / (r.count || 1)).toFixed(1).padStart(8)}  ${r.kind}`)
}

// The CPU profile: each sample's time goes to the function on top of the stack (its own time),
// and to every distinct file and function below it (their total).
//
// The page is one bundle, so a function's file is found by its name: each method and function
// the files under src/ define, by the name the bundle keeps for it. A name defined in more than
// one file, and the bundle's own shortened helpers, stay under the bundle's name. A call into the
// browser - getPropertyValue, appendChild - is its own row, as `(browser)`.
const { readdirSync, readFileSync } = await import('node:fs')
const { join } = await import('node:path')
const definedIn = new Map()
const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
        const at = join(dir, e.name)
        if (e.isDirectory()) walk(at)
        else if (e.name.endsWith('.js')) {
            const file = at.slice(at.indexOf('src')).replace(/\\/g, '/')
            const named = /^\s*(?:export\s+)?(?:static\s+)?(?:async\s+)?(?:function\s*)?\*?\s*([A-Za-z_$][\w$]*)\s*\(.*\)\s*\{\s*$/
            for (const line of readFileSync(at, 'utf8').split('\n')) {
                const m = named.exec(line)
                const name = m && m[1]
                if (!name || ['if', 'for', 'while', 'switch', 'catch', 'return', 'function'].includes(name)) continue
                const known = definedIn.get(name)
                definedIn.set(name, known && known !== file ? null : file)
            }
        }
    }
}
try { walk(join(process.cwd(), 'src')) } catch (_) { /* by the bundle's names alone */ }

await cdp('Profiler.enable')
await cdp('Profiler.setSamplingInterval', { interval: 100 })
const files = new Map()
const functions = new Map()
const sampled = []
for (let run = 0; run < RUNS; run++) {
    await cdp('Profiler.start')
    await evaluate('window.app.loadFile(window.app.currentFile)')
    await settle()
    const { profile } = await cdp('Profiler.stop')
    const byId = new Map(profile.nodes.map((n) => [n.id, n]))
    const parent = new Map()
    for (const n of profile.nodes) for (const c of n.children || []) parent.set(c, n.id)
    const fileOf = (n) => {
        const url = n.callFrame.url
        if (!url) return '(browser)'
        const source = definedIn.get(n.callFrame.functionName)
        if (source && /\/assets\//.test(url)) return source
        return url.replace(/^.*\/(assets|src)\//, '').replace(/[?#].*$/, '').replace(/-[\w-]{8}\.js$/, '.js')
    }
    const nameOf = (n) => `${n.callFrame.functionName || '(anonymous)'}  ${fileOf(n)}`
    const fileTotal = new Map()
    const fnSelf = new Map()
    const fnTotal = new Map()
    let span = 0
    const deltas = profile.timeDeltas || []
    for (let i = 0; i < profile.samples.length; i++) {
        const dt = (deltas[i + 1] ?? 0) / 1000
        span += dt
        let id = profile.samples[i]
        const top = byId.get(id)
        if (['(idle)', '(program)', '(root)'].includes(top.callFrame.functionName)) continue
        fnSelf.set(nameOf(top), (fnSelf.get(nameOf(top)) || 0) + dt)
        const seenFiles = new Set()
        const seenFns = new Set()
        while (id !== undefined) {
            const n = byId.get(id)
            if (n.callFrame.functionName === '(root)') break
            seenFiles.add(fileOf(n))
            seenFns.add(nameOf(n))
            id = parent.get(id)
        }
        for (const f of seenFiles) fileTotal.set(f, (fileTotal.get(f) || 0) + dt)
        for (const f of seenFns) fnTotal.set(f, (fnTotal.get(f) || 0) + dt)
    }
    sampled.push(span)
    for (const [f, t] of fileTotal) (files.get(f) || files.set(f, []).get(f)).push(t)
    for (const [f, t] of fnSelf) {
        const known = functions.get(f) || { self: [], total: [] }
        known.self.push(t)
        functions.set(f, known)
    }
    for (const [f, t] of fnTotal) {
        const known = functions.get(f) || { self: [], total: [] }
        known.total.push(t)
        functions.set(f, known)
    }
}
// A function absent from a run took nothing in it: pad to RUNS so the median sees the zeros.
const pad = (xs) => xs.concat(Array(Math.max(0, RUNS - xs.length)).fill(0))

log(`\nCPU profile, median of ${RUNS} opens (${median(sampled).toFixed(0)} ms sampled each):`)
log('by file, total (time with a function of the file on the stack):')
for (const [f, xs] of [...files].map(([f, xs]) => [f, median(pad(xs))]).sort((a, b) => b[1] - a[1]).slice(0, TOP)) {
    log(`${ms(xs)} ms  ${f}`)
}
const fnRows = [...functions].map(([f, k]) => ({ f, self: median(pad(k.self)), total: median(pad(k.total)) }))
log('\nby function, own time:')
for (const r of fnRows.sort((a, b) => b.self - a.self).slice(0, TOP)) log(`${ms(r.self)} ms  ${r.f}`)
log('\nby function, total:')
for (const r of fnRows.sort((a, b) => b.total - a.total).slice(0, TOP)) log(`${ms(r.total)} ms  ${r.f}`)

await evaluate(() => localStorage.removeItem('overseerProfile'))
