// A benchmark of what a person waits for: opening a document, and the writes made in a tracker.
//
//   node scripts/bench.mjs [--items N] [--history N] [--runs N] [--docs DIR] [--only NAME]
//                          [--out FILE] [--compare FILE] [--keep]
//
// It runs the release server (cargo build --release --features server --bin overseer-server) on a
// copy of its documents in a folder of its own, so nothing it writes reaches the originals:
//
// - generated/tracker.os, a project tracker made from the library's template, with --items open
//   items (200) and a History of --history entries (1000) kept in weekly parts, each item with a
//   conversation of a few to a dozen and more comments and a few agent runs. It is made the same
//   way every time, so two runs measure the same document;
// - the largest example documents: the project tracker, the tasks and the weight tracker;
// - with --docs DIR, every .os document directly in DIR, with the folder around it copied too -
//   a live tracker fetched with GET /v1/source, its parts beside it, say. --only NAME keeps only
//   the documents whose name holds NAME.
//
// For each document, in milliseconds unless it says otherwise:
//
// - cold: GET /doc/<name> on a server just started with an empty disk cache, so nothing it kept
//   helps: the time to the last byte, the median of --runs (5) servers, each started afresh;
//   cold-ttfb is the time to the first byte of the same;
// - restart: the same on a server just started, with the disk cache the cold runs left - what a
//   person waits for after the server was restarted;
// - warm: the same request again on a server that has just answered it;
// - heap and rss, in MB: what the server's allocations hold after the cold open, and what the
//   process holds, as the memory line after that request says (rss only where the system says);
//   peak, the most the heap held while the open ran; cached, what the server's document cache
//   kept of it - 0 when the document is too large for the cache's budget, and every write to it
//   is worked out from its file again;
// - in a project tracker, on one warm server, each the median of --runs and each taken back
//   with an undo before the next: comment, a comment appended to an item (POST /v1/append);
//   stage, an item moved a stage as the page moves it, the value written and its "on change" run
//   in one press (run_overseer_event); text, a comment's text saved (POST /v1/node).
//
// It prints one table. --out FILE writes the results as JSON, and --compare FILE prints each
// number beside the change from the run that wrote FILE. --keep leaves the copy in place, and
// says where it is. The copy goes under AGENT_SCRATCH, or the system's temporary folder.
//
// Each server is run from its document's folder, as a mount is read relative to the working
// directory, and with OVERSEER_MEMORY_GROWTH_MB=0, so it prints its memory line after every
// request.
import { spawn, execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const SERVER = join(REPO, 'src-tauri', 'target', 'release', process.platform === 'win32' ? 'overseer-server.exe' : 'overseer-server')
const EXAMPLES = ['projects/project.os', 'tasks/tasks.os', 'weight_tracker/tracker_v2.os']
const COLUMNS = ['cold', 'cold-ttfb', 'restart', 'warm', 'heap', 'peak', 'rss', 'cached', 'comment', 'stage', 'text']

function usage() {
    const text = readFileSync(fileURLToPath(import.meta.url), 'utf-8')
    console.log(text.split('\nimport ')[0].replace(/^\/\/ ?/gm, ''))
}

function parseArgs(argv) {
    const args = { items: 200, history: 1000, runs: 5 }
    for (let i = 0; i < argv.length; i++) {
        const a = argv[i]
        if (a === '--help' || a === '-h') args.help = true
        else if (a === '--keep') args.keep = true
        else if (['--items', '--history', '--runs'].includes(a)) args[a.slice(2)] = Number(argv[++i])
        else if (['--docs', '--only', '--out', '--compare'].includes(a)) args[a.slice(2)] = argv[++i]
        else throw new Error(`unknown argument ${a}; --help lists them`)
    }
    for (const n of ['items', 'history', 'runs']) {
        if (!Number.isInteger(args[n]) || args[n] < (n === 'runs' ? 1 : 0)) throw new Error(`--${n} takes a whole number`)
    }
    return args
}

// ---- the generated tracker ----

// A small seeded generator, so the tracker is the same document on every run and every machine.
function random(seed) {
    let s = seed >>> 0
    return () => {
        s = (s + 0x6d2b79f5) >>> 0
        let t = s
        t = Math.imul(t ^ (t >>> 15), t | 1)
        t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296
    }
}

const WORDS = ('the a list entry page server open write part history week item stage comment parser resolver ' +
    'formula template field value tracker document memory cache answer press undo save button tab row ' +
    'node address key mount library graph pass change test build agent loop owner plan check measure ' +
    'faster slower large small whole each every first last again before after because when where').split(' ')
const LABELS = ['bug', 'feature', 'perf', 'ui', 'docs', 'dsl', 'infra', 'tests']
const STAGES = ['filed', 'filed', 'filed', 'planning', 'ready', 'ready', 'testing', 'later']
const KINDS = ['triage', 'build', 'review']

function iso(ms) {
    return new Date(ms).toISOString().replace('.000Z', 'Z')
}

// The ISO week a moment falls in, as `week()` names a part.
function isoWeek(ms) {
    const d = new Date(ms)
    const day = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()))
    const weekday = day.getUTCDay() || 7
    day.setUTCDate(day.getUTCDate() + 4 - weekday)
    const yearStart = Date.UTC(day.getUTCFullYear(), 0, 1)
    const week = Math.ceil(((day - yearStart) / 86400000 + 1) / 7)
    return `${day.getUTCFullYear()}-W${String(week).padStart(2, '0')}`
}

function generateTracker(folder, { items, history }) {
    const rnd = random(20261128)
    const pick = (xs) => xs[Math.floor(rnd() * xs.length)]
    const between = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1))
    const sentence = (n) => {
        const words = Array.from({ length: n }, () => pick(WORDS))
        words[0] = words[0][0].toUpperCase() + words[0].slice(1)
        return words.join(' ') + '.'
    }
    const paragraph = () => Array.from({ length: between(2, 5) }, () => sentence(between(8, 18))).join(' ')
    const HOUR = 3600000
    // Fixed, so the weeks and the parts they make are the same on every run.
    const NOW = Date.UTC(2026, 10, 27, 12)

    const conversation = (start, pad) => {
        const comments = []
        let at = start
        for (let i = between(3, 16); i > 0; i--) {
            at += between(1, 30) * HOUR
            const body = Array.from({ length: between(1, 3) }, paragraph).join('\\n\\n')
            comments.push(`${pad}    - {\n${pad}        - at = "${iso(at)}"\n${pad}        - author = "${pick(['owner', 'agent_owner', 'zombokotuk-bot'])}"\n${pad}        - body = "${body}"\n${pad}    }`)
        }
        const runs = []
        for (let i = between(0, 4); i > 0; i--) {
            runs.push(`${pad}    - {\n${pad}        - at = "${iso(start + between(1, 200) * HOUR)}"\n${pad}        - kind = "${pick(KINDS)}"\n${pad}        - model = "claude-opus-5-5 (medium)"\n${pad}        - moved = "filed > ready"\n${pad}        - points = ${between(1, 8)}\n${pad}        - cost = ${(rnd() * 3).toFixed(2)}\n${pad}        - read = ${between(10, 900)}\n${pad}        - written = ${between(1, 60)}\n${pad}        - minutes = ${(rnd() * 40).toFixed(1)}\n${pad}    }`)
        }
        let out = `${pad}div Talk {\n${pad}    list Comments {\n${comments.join('\n')}\n${pad}    }\n${pad}}`
        if (runs.length) out += `\n${pad}div Agents {\n${pad}    list Work {\n${runs.join('\n')}\n${pad}    }\n${pad}}`
        return out
    }
    const fields = (pad, pairs) => pairs.filter(([, v]) => v !== undefined).map(([k, v]) => `${pad}- ${k} = ${typeof v === 'number' ? v : `"${v}"`}`).join('\n')

    const open = []
    const handles = []
    for (let i = 0; i < items; i++) {
        const handle = `item${i + 1}`
        const added = NOW - between(1, 90 * 24) * HOUR
        const parent = handles.length && rnd() < 0.3 ? pick(handles) : undefined
        const after = handles.length && rnd() < 0.15 ? pick(handles) : undefined
        const stage = pick(STAGES)
        open.push(`        - {\n${fields('            ', [
            ['added', iso(added)], ['handle', handle], ['title', sentence(between(4, 10)).slice(0, -1)],
            ['stage', stage === 'filed' ? undefined : stage], ['parent', parent], ['after', after],
            ['labels', rnd() < 0.8 ? pick(LABELS) : undefined], ['points', between(1, 8)],
            ['complexity', stage === 'ready' ? pick(['trivial', 'low', 'medium', 'high']) : undefined],
        ])}\n${conversation(added, '            ')}\n        }`)
        handles.push(handle)
    }

    const weeks = new Map()
    for (let i = 0; i < history; i++) {
        // Spread over about two years, newest first, so the parts are many and of a realistic size.
        const finished = NOW - Math.floor((i / Math.max(history, 1)) * 100 * 7 * 24) * HOUR - between(0, 6) * HOUR
        const added = finished - between(1, 400) * HOUR
        const entry = `    - {\n${fields('        ', [
            ['added', iso(added)], ['finished_at', iso(finished)], ['status', rnd() < 0.1 ? 'cancelled' : undefined],
            ['handle', `done${i + 1}`], ['title', sentence(between(4, 10)).slice(0, -1)],
            ['parent', rnd() < 0.3 && handles.length ? pick(handles) : undefined],
            ['labels', rnd() < 0.8 ? pick(LABELS) : undefined], ['points', between(1, 8)],
        ])}\n${conversation(added, '        ')}\n    }`
        const week = isoWeek(finished)
        if (!weeks.has(week)) weeks.set(week, [])
        weeks.get(week).push(entry)
    }

    const labels = LABELS.map((tag) => `        - {\n            - tag = "${tag}"\n            - name = "${tag}"\n        }`).join('\n')
    const text = `<projects/project_template.os/project> project {\n    - name = "Generated"\n    - Labels {\n${labels}\n    }\n    - Items {\n${open.join('\n')}\n    }\n    - History {\n    }\n}\n`
    mkdirSync(join(folder, 'tracker.parts', 'History'), { recursive: true })
    writeFileSync(join(folder, 'tracker.os'), text)
    for (const [week, entries] of weeks) {
        writeFileSync(join(folder, 'tracker.parts', 'History', `${week}.os`), `list History {\n${entries.join('\n')}\n}\n`)
    }
}

// ---- servers ----

async function freePort() {
    return new Promise((done) => {
        const probe = createServer()
        probe.listen(0, '127.0.0.1', () => {
            const { port } = probe.address()
            probe.close(() => done(port))
        })
    })
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms))
const running = new Set()

async function startServer(root, cwd, cache) {
    const port = await freePort()
    const env = { ...process.env, OVERSEER_DISK_CACHE: cache, OVERSEER_MEMORY_GROWTH_MB: '0', OVERSEER_MEMORY_LOG: '15' }
    delete env.OVERSEER_TOKEN
    delete env.OVERSEER_PROFILE
    const child = spawn(SERVER, ['--root', root, '--port', String(port)], { cwd, env, stdio: ['ignore', 'ignore', 'pipe'] })
    running.add(child)
    child.on('exit', () => running.delete(child))
    const server = { child, base: `http://127.0.0.1:${port}`, log: '' }
    child.stderr.setEncoding('utf-8')
    child.stderr.on('data', (chunk) => { server.log += chunk })
    for (let i = 0; i < 300; i++) {
        if (child.exitCode !== null) throw new Error(`the server stopped as it started:\n${server.log}`)
        try {
            await fetch(`${server.base}/documents`)
            return server
        } catch (_) {
            await wait(100)
        }
    }
    child.kill()
    throw new Error('the server did not start')
}

async function stopServer(server) {
    if (server.child.exitCode !== null) return
    const gone = new Promise((r) => server.child.once('exit', r))
    server.child.kill()
    await gone
}

// The time to the first byte and to the last, of a request as a client that unpacks gzip makes it.
async function timed(url, init = {}) {
    const start = performance.now()
    const res = await fetch(url, { ...init, headers: { 'Accept-Encoding': 'gzip', ...(init.headers || {}) } })
    const first = performance.now()
    const body = await res.text()
    const last = performance.now()
    if (!res.ok) throw new Error(`${init.method || 'GET'} ${url.replace(/^http:\/\/[^/]+/, '')} answered ${res.status}: ${body.slice(0, 300)}`)
    return { ttfb: first - start, total: last - start, body }
}

const openDoc = (server, name) =>
    timed(`${server.base}/doc/${name.split('/').map(encodeURIComponent).join('/')}`, { headers: { Accept: 'application/json' } })

function query(params) {
    return new URLSearchParams(params).toString()
}

async function call(server, method, path, params, body) {
    return timed(`${server.base}${path}?${query(params)}`, {
        method,
        headers: { 'Content-Type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body),
    })
}

// What the memory line printed after the request for `path` says: the heap and the process, in MB.
async function memoryAfter(server, path) {
    const marker = `memory after ${path} took`
    for (let i = 0; i < 100; i++) {
        const line = server.log.split('\n').reverse().find((l) => l.startsWith(marker))
        if (line) {
            const number = (re) => (line.match(re) ? Number(line.match(re)[1]) : null)
            return {
                heap: number(/\| heap (\d+) MB/),
                peak: number(/\(heap \d+ -> (\d+)/),
                rss: number(/rss (\d+) MB/),
                cached: number(/\| documents (\d+)\/\d+ MB in/),
            }
        }
        await wait(50)
    }
    return { heap: null, peak: null, rss: null, cached: null }
}

// ---- measuring ----

const median = (xs) => {
    const s = xs.filter((x) => x !== null && x !== undefined).sort((a, b) => a - b)
    if (!s.length) return null
    return s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2
}

// The path of names `run_overseer_event` takes for the node at `address`, as the page finds it in
// the tree it was sent: each step a node's name, `#n` after it for the n-th sibling of that name
// before it, the copies of contexts not counted - see `addressing::name_path`.
function namePath(nodes, test) {
    const walk = (level, trail) => {
        for (let i = 0; i < level.length; i++) {
            const node = level[i]
            const ordinal = level.slice(0, i).filter((s) => s.name === node.name && !s.parameters?._context_copy).length
            const here = [...trail, ordinal ? `${node.name}#${ordinal}` : node.name]
            if (test(node)) return here
            const found = walk(node.children || [], here)
            if (found) return found
        }
        return null
    }
    return walk(nodes, [])
}

function valueOf(node) {
    const v = node?.parameters?._computed_value ?? node?.parameters?.value
    return v && typeof v === 'object' ? Object.values(v)[0] : v
}

async function measureWrites(server, name, runs, row) {
    const items = await call(server, 'GET', '/v1/node', { document: name, address: 'project/Items' }).catch(() => null)
    if (!items) return
    const entries = JSON.parse(items.body).child_addresses || []
    if (!entries.length) return
    // An item from the middle of the list that has something said on it.
    let item = null
    let comment = null
    for (let i = Math.floor(entries.length / 2); i < entries.length && !comment; i++) {
        const read = await call(server, 'GET', '/v1/node', { document: name, address: `${entries[i]}/Talk/Comments` }).catch(() => null)
        const said = read ? JSON.parse(read.body).child_addresses || [] : []
        if (said.length) [item, comment] = [entries[i], said[0]]
    }
    item = item || entries[Math.floor(entries.length / 2)]
    const undo = () => call(server, 'POST', '/v1/undo', { document: name })

    const times = { comment: [], stage: [], text: [] }
    for (let r = 0; r < runs; r++) {
        const appended = await call(server, 'POST', '/v1/append', { document: name, address: `${item}/Talk/Comments` }, {
            fields: { at: { Timestamp: '2026-11-28T12:00:00Z' }, author: { String: 'bench' }, body: { String: 'A comment the benchmark appends and takes back.' } },
        })
        times.comment.push(appended.total)
        await undo()

        // Found again each time: an undo may hand back a tree whose places moved.
        const doc = JSON.parse((await openDoc(server, name)).body)
        const handle = item.match(/\[(.*)\]$/)?.[1]
        let inItem = false
        const path = namePath(doc.nodes, (node) => {
            if (node.name === 'handle' && valueOf(node) === handle) inItem = true
            return inItem && node.name === 'stage'
        })
        if (path) {
            const now = valueOf(findByPath(doc.nodes, path))
            const moved = await call(server, 'POST', '/api/run_overseer_event', undefined, {
                document: name,
                args: { node_path: path, event_name: 'change', writing: [{ node_path: path, value: { String: now === 'planning' ? 'ready' : 'planning' } }] },
            })
            times.stage.push(moved.total)
            await undo()
        }

        if (comment) {
            const saved = await call(server, 'POST', '/v1/node', { document: name, address: `${comment}/body` }, { value: { String: `Edited by the benchmark, run ${r + 1}.` } })
            times.text.push(saved.total)
            await undo()
        }
    }
    for (const k of Object.keys(times)) row[k] = median(times[k])
}

function findByPath(nodes, path) {
    let level = nodes
    let node = null
    for (const step of path) {
        const [nm, n] = step.split('#')
        node = level.filter((s) => s.name === nm && !s.parameters?._context_copy)[Number(n || 0)]
        level = node?.children || []
    }
    return node
}

async function measure(work, name, runs) {
    const cwd = dirname(join(work, 'documents', name))
    const root = join(work, 'documents')
    const cache = join(work, 'cache', name.replace(/[\\/]/g, '_'))
    const docPath = `/doc/${name}`
    const cold = []
    const ttfb = []
    const memory = []
    for (let r = 0; r < runs; r++) {
        rmSync(cache, { recursive: true, force: true })
        mkdirSync(cache, { recursive: true })
        const server = await startServer(root, cwd, cache)
        try {
            const t = await openDoc(server, name)
            cold.push(t.total)
            ttfb.push(t.ttfb)
            memory.push(await memoryAfter(server, docPath))
        } finally {
            await stopServer(server)
        }
    }
    const restart = []
    let row
    for (let r = 0; r < runs; r++) {
        const server = await startServer(root, cwd, cache)
        try {
            restart.push((await openDoc(server, name)).total)
            if (r < runs - 1) continue
            const warm = []
            for (let w = 0; w < runs; w++) warm.push((await openDoc(server, name)).total)
            row = {
                cold: median(cold), 'cold-ttfb': median(ttfb), restart: median(restart), warm: median(warm),
                heap: median(memory.map((m) => m.heap)), peak: median(memory.map((m) => m.peak)), rss: median(memory.map((m) => m.rss)), cached: median(memory.map((m) => m.cached)),
            }
            await measureWrites(server, name, runs, row)
        } finally {
            await stopServer(server)
        }
    }
    return row
}

// ---- the table ----

function cell(value, before) {
    if (value === null || value === undefined) return '-'
    const text = value >= 100 ? value.toFixed(0) : value.toFixed(1).replace(/\.0$/, '')
    if (before === null || before === undefined || before === 0) return text
    const change = ((value - before) / before) * 100
    return `${text} (${change >= 0 ? '+' : ''}${change.toFixed(0)}%)`
}

function table(results, compared) {
    const header = ['document', ...COLUMNS]
    const rows = Object.entries(results).map(([name, row]) => [name, ...COLUMNS.map((c) => cell(row[c], compared?.results?.[name]?.[c]))])
    const widths = header.map((h, i) => Math.max(h.length, ...rows.map((r) => r[i].length)))
    const line = (r) => r.map((c, i) => (i === 0 ? c.padEnd(widths[i]) : c.padStart(widths[i]))).join('  ')
    return [line(header), widths.map((w) => '-'.repeat(w)).join('  '), ...rows.map(line)].join('\n')
}

function commit() {
    try {
        const hash = execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: REPO, encoding: 'utf-8' }).trim()
        const dirty = execFileSync('git', ['status', '--porcelain'], { cwd: REPO, encoding: 'utf-8' }).trim()
        return dirty ? `${hash}+changes` : hash
    } catch (_) {
        return null
    }
}

async function main() {
    const args = parseArgs(process.argv.slice(2))
    if (args.help) return usage()
    if (!existsSync(SERVER)) throw new Error('no release server: cargo build --release --features server --bin overseer-server, in src-tauri')
    const compared = args.compare ? JSON.parse(readFileSync(args.compare, 'utf-8')) : null

    const scratch = process.env.AGENT_SCRATCH || tmpdir()
    const work = mkdtempSync(join(scratch, 'bench_'))
    const documents = join(work, 'documents')
    try {
        const names = []
        generateTracker(join(documents, 'generated'), args)
        names.push('generated/tracker.os')
        for (const example of EXAMPLES) {
            cpSync(join(REPO, 'examples', dirname(example)), join(documents, dirname(example)), { recursive: true })
            names.push(example)
        }
        if (args.docs) {
            const from = resolve(args.docs)
            cpSync(from, join(documents, 'docs'), { recursive: true })
            for (const file of readdirSync(from)) {
                if (file.endsWith('.os') && statSync(join(from, file)).isFile()) names.push(`docs/${file}`)
            }
        }
        const chosen = names.filter((n) => !args.only || n.includes(args.only))
        if (!chosen.length) throw new Error(`no document's name holds '${args.only}'`)

        const results = {}
        for (const name of chosen) {
            process.stderr.write(`${name} ...\n`)
            results[name] = await measure(work, name, args.runs)
        }

        console.log(`\n${table(results, compared)}\n`)
        console.log('cold, cold-ttfb, restart, warm, comment, stage, text in ms; heap, peak, rss, cached in MB')
        if (compared) console.log(`compared with ${args.compare} (${compared.commit || 'unknown commit'}, ${compared.date || 'unknown date'})`)
        if (args.out) {
            const record = {
                commit: commit(),
                date: new Date().toISOString(),
                machine: { platform: platform(), release: release(), cpu: cpus()[0]?.model, cpus: cpus().length, memory_gb: Math.round(totalmem() / 2 ** 30), node: process.version },
                settings: { items: args.items, history: args.history, runs: args.runs, docs: args.docs ? relative(process.cwd(), resolve(args.docs)) : null },
                results,
            }
            writeFileSync(args.out, JSON.stringify(record, null, 2) + '\n')
            console.log(`written to ${args.out}`)
        }
    } finally {
        for (const child of running) child.kill()
        if (args.keep) console.log(`the copy is kept in ${work}`)
        else rmSync(work, { recursive: true, force: true })
    }
}

main().catch((e) => {
    for (const child of running) child.kill()
    console.error(e.message || e)
    process.exit(1)
})
