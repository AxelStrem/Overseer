// A benchmark of what a person waits for: opening a document, and the writes made in a tracker.
//
//   node scripts/bench.mjs [--items N] [--history N] [--weeks N] [--long] [--shape real]
//                          [--runs N] [--docs DIR] [--only NAME] [--out FILE] [--compare FILE] [--keep]
//
// It runs the release server (cargo build --release --features server --bin overseer-server) on a
// copy of its documents in a folder of its own, so nothing it writes reaches the originals:
//
// - generated/tracker.os, a project tracker made from the library's template, with --items open
//   items (200) and a History of --history entries (1000) kept in weekly parts, each item with a
//   conversation of a few to a dozen and more comments and a few agent runs. Its History is spread
//   over --weeks (100) weeks, newest first, so each week is a part. --long gives each item fewer
//   but longer comments - a few kilobytes each, as an agent writes them - with chips and code in
//   them. --shape real sets all four as a live project tracker has them after a few months of an
//   agent loop: 20 open items, 700 finished ones in 13 weeks with the latest the largest, long
//   comments - unless --items, --history or --weeks says otherwise. It is made the same way every
//   time, so two runs measure the same document;
// - generated/journal.os, a diary of three years of days, each with a few numbers and a
//   paragraph, read by a few totals: a large document that is not a tracker;
// - the largest example documents: the project tracker, the tasks and the weight tracker;
// - with --docs DIR, every .os document directly in DIR, with the folder around it copied too -
//   a live tracker fetched with GET /v1/source, its parts beside it, say. --only NAME keeps only
//   the documents whose name holds NAME.
//
// For each document, in milliseconds unless it says otherwise:
//
// - cold: GET /doc/<name> on a server just started with an empty disk cache, so nothing it kept
//   helps: the time to the last byte, the median of --runs (5) servers, each started afresh;
//   cold-ttfb is the time to the first byte of the same; doc-kb, the size of that answer
//   unpacked, in KB;
// - page: the same open as the page makes it, on servers of its own just started the same way:
//   the file's text read (load_overseer_file), then worked out with the tabs not shown sent as
//   stubs (parse_overseer_content), the two calls' time to their last byte together; page-kb,
//   the size of the second answer unpacked, in KB;
// - restart: the same on a server just started, with the disk cache the cold runs left - what a
//   person waits for after the server was restarted;
// - warm: the same request again on a server that has just answered it;
// - heap and rss, in MB: what the server's allocations hold after the cold open, and what the
//   process holds, as the memory line after that request says (rss only where the system says);
//   peak, the most the heap held while the open ran; cached, what the server's document cache
//   kept of it - 0 when the document is too large for the cache's budget, and every write to it
//   is worked out from its file again;
// - in a project tracker, on one warm server, each the median of --runs and each taken back by
//   another write before the next: comment, a comment appended to an item (POST /v1/append),
//   removed again; stage, an item moved a stage as the page moves it, the value written and its
//   "on change" run in one press (run_overseer_event), moved back; text, a comment's text saved
//   (POST /v1/node), its old text written back; undone, the same text saved right after an undo,
//   which works the document out again.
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
import { request } from 'node:http'
import { createServer } from 'node:net'
import { cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createGunzip } from 'node:zlib'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const SERVER = join(REPO, 'src-tauri', 'target', 'release', process.platform === 'win32' ? 'overseer-server.exe' : 'overseer-server')
const EXAMPLES = ['projects/project.os', 'tasks/tasks.os', 'weight_tracker/tracker_v2.os']
const COLUMNS = ['cold', 'cold-ttfb', 'doc-kb', 'page', 'page-kb', 'restart', 'warm', 'heap', 'peak', 'rss', 'cached', 'comment', 'stage', 'text', 'undone']

function usage() {
    const text = readFileSync(fileURLToPath(import.meta.url), 'utf-8')
    console.log(text.split('\nimport ')[0].replace(/^\/\/ ?/gm, ''))
}

function parseArgs(argv) {
    const said = {}
    const args = { runs: 5 }
    for (let i = 0; i < argv.length; i++) {
        const a = argv[i]
        if (a === '--help' || a === '-h') args.help = true
        else if (a === '--keep') args.keep = true
        else if (a === '--long') args.long = true
        else if (['--items', '--history', '--weeks'].includes(a)) said[a.slice(2)] = Number(argv[++i])
        else if (a === '--runs') args.runs = Number(argv[++i])
        else if (['--docs', '--only', '--out', '--compare', '--shape'].includes(a)) args[a.slice(2)] = argv[++i]
        else throw new Error(`unknown argument ${a}; --help lists them`)
    }
    if (args.shape !== undefined && args.shape !== 'real') throw new Error('--shape takes only real')
    const shape = args.shape === 'real' ? { items: 20, history: 700, weeks: 13, long: true } : { items: 200, history: 1000, weeks: 100 }
    Object.assign(args, shape, said, args.long ? { long: true } : {})
    for (const n of ['items', 'history', 'weeks', 'runs']) {
        if (!Number.isInteger(args[n]) || args[n] < (n === 'items' || n === 'history' ? 0 : 1)) throw new Error(`--${n} takes a whole number`)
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

function generateTracker(folder, { items, history, weeks, long }) {
    const rnd = random(20261128)
    const pick = (xs) => xs[Math.floor(rnd() * xs.length)]
    const between = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1))
    const sentence = (n) => {
        const words = Array.from({ length: n }, () => pick(WORDS))
        words[0] = words[0][0].toUpperCase() + words[0].slice(1)
        return words.join(' ') + '.'
    }
    const paragraph = () => Array.from({ length: between(2, 5) }, () => sentence(between(8, 18))).join(' ')
    // What an agent writes: a few paragraphs, a list, the items it names and the code it quotes.
    const report = () => {
        const blocks = [`**${sentence(between(2, 4)).slice(0, -1)}.** ${paragraph()}`]
        for (let i = between(2, 6); i > 0; i--) {
            blocks.push(rnd() < 0.3
                ? Array.from({ length: between(2, 5) }, () => `- ${sentence(between(6, 16))} See <#item${between(1, Math.max(items, 1))}> and \`${pick(WORDS)}.rs\`.`).join('\\n')
                : paragraph())
        }
        return blocks.join('\\n\\n')
    }
    const HOUR = 3600000
    // Fixed, so the weeks and the parts they make are the same on every run.
    const NOW = Date.UTC(2026, 10, 27, 12)

    const conversation = (start, pad) => {
        const comments = []
        let at = start
        for (let i = long ? between(2, 5) : between(3, 16); i > 0; i--) {
            at += between(1, 30) * HOUR
            const body = long ? report() : Array.from({ length: between(1, 3) }, paragraph).join('\\n\\n')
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

    const parts = new Map()
    for (let i = 0; i < history; i++) {
        // Spread over --weeks weeks, newest first. With few weeks, the latest are the fullest, as
        // in a tracker whose loop has been taking on more: the n-th entry's age grows as its root.
        const age = weeks >= 100 ? i / Math.max(history, 1) : (i / Math.max(history, 1)) ** 2
        const finished = NOW - Math.floor(age * weeks * 7 * 24) * HOUR - between(0, 6) * HOUR
        const added = finished - between(1, 400) * HOUR
        const entry = `    - {\n${fields('        ', [
            ['added', iso(added)], ['finished_at', iso(finished)], ['status', rnd() < 0.1 ? 'cancelled' : undefined],
            ['handle', `done${i + 1}`], ['title', sentence(between(4, 10)).slice(0, -1)],
            ['parent', rnd() < 0.3 && handles.length ? pick(handles) : undefined],
            ['labels', rnd() < 0.8 ? pick(LABELS) : undefined], ['points', between(1, 8)],
        ])}\n${conversation(added, '        ')}\n    }`
        const week = isoWeek(finished)
        if (!parts.has(week)) parts.set(week, [])
        parts.get(week).push(entry)
    }

    const labels = LABELS.map((tag) => `        - {\n            - tag = "${tag}"\n            - name = "${tag}"\n        }`).join('\n')
    const text = `<projects/project_template.os/project> project {\n    - name = "Generated"\n    - Labels {\n${labels}\n    }\n    - Items {\n${open.join('\n')}\n    }\n    - History {\n    }\n}\n`
    mkdirSync(join(folder, 'tracker.parts', 'History'), { recursive: true })
    writeFileSync(join(folder, 'tracker.os'), text)
    for (const [week, entries] of parts) {
        writeFileSync(join(folder, 'tracker.parts', 'History', `${week}.os`), `list History {\n${entries.join('\n')}\n}\n`)
    }
}

// A diary of three years of days: a large document that is not a tracker, read by a few totals.
function generateJournal(folder) {
    const rnd = random(20261210)
    const between = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1))
    const sentence = (n) => {
        const words = Array.from({ length: n }, () => WORDS[Math.floor(rnd() * WORDS.length)])
        words[0] = words[0][0].toUpperCase() + words[0].slice(1)
        return words.join(' ') + '.'
    }
    const days = []
    const first = Date.UTC(2024, 0, 1)
    for (let d = 3 * 365 - 1; d >= 0; d--) {
        const day = new Date(first + d * 86400000).toISOString().slice(0, 10)
        days.push(`        - {\n            - day = "${day}"\n            - mood = ${between(1, 5)}\n            - sleep = ${(5 + rnd() * 4).toFixed(1)}\n            - steps = ${between(1000, 16000)}\n            - note = "${Array.from({ length: between(2, 6) }, () => sentence(between(8, 18))).join(' ')}"\n        }`)
    }
    const text = `div (hidden=true) {
    div Day (layout="horizontal") {
        date day (label="Day") = "2024-01-01"
        int mood (label="Mood") = 3
        float sleep (label="Sleep") = 0
        int steps (label="Steps") = 0
        bool good (label="Good day", mutable=false) = $(mood >= 4 && sleep >= 7)
        text note = ""
    }
}

tab journal (label="Journal", mutable=true) {
    div (layout="horizontal", mutable=false) {
        float sleep (label="Average sleep") = $(Days.sum(|x| x/sleep) / Days.count())
        int good_days (label="Good days") = $(Days.filter(|x| x/good).count())
        int steps_this_year (label="Steps this year") = $(Days.filter(|x| year(x/day) == "2026").sum(|x| x/steps))
    }

    list Days (entry=<Day>, key="day", layout="vertical") {
${days.join('\n')}
    }
}
`
    mkdirSync(folder, { recursive: true })
    writeFileSync(join(folder, 'journal.os'), text)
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
//
// By node:http rather than fetch: on Linux, fetch took some 60 ms more than the server did on
// every request, the same for a 3 ms answer as for a 700 ms one, which would have hidden a small
// change and made every write look slower than the page finds it.
function timed(url, init = {}) {
    const body = init.body === undefined ? undefined : Buffer.from(init.body)
    const headers = { 'Accept-Encoding': 'gzip', ...(init.headers || {}), ...(body ? { 'Content-Length': body.length } : {}) }
    return new Promise((done, fail) => {
        const start = performance.now()
        const req = request(url, { method: init.method || 'GET', headers }, (res) => {
            const first = performance.now()
            const chunks = []
            const stream = res.headers['content-encoding'] === 'gzip' ? res.pipe(createGunzip()) : res
            stream.on('data', (chunk) => chunks.push(chunk))
            stream.on('error', fail)
            stream.on('end', () => {
                const last = performance.now()
                const text = Buffer.concat(chunks).toString('utf-8')
                if (res.statusCode < 200 || res.statusCode >= 300) {
                    return fail(new Error(`${init.method || 'GET'} ${url.replace(/^http:\/\/[^/]+/, '')} answered ${res.statusCode}: ${text.slice(0, 300)}`))
                }
                done({ ttfb: first - start, total: last - start, body: text })
            })
        })
        req.on('error', fail)
        req.end(body)
    })
}

const openDoc = (server, name) =>
    timed(`${server.base}/doc/${name.split('/').map(encodeURIComponent).join('/')}`, { headers: { Accept: 'application/json' } })

// The open as the page makes it: the file's text, then the text worked out with no tab asked
// for whole - see `loadFile` in src/main.js and the bridge in src-tauri/src/bridge.js.
async function openAsThePage(server, name) {
    const ask = (cmd, args) => timed(`${server.base}/api/${encodeURIComponent(cmd)}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ document: name, session: 'bench', args }),
    })
    const text = await ask('load_overseer_file', { path: name })
    const opened = await ask('parse_overseer_content', { content: JSON.parse(text.body).result, path: name, whole_tabs: [], wholeTabs: [] })
    return { total: text.total + opened.total, body: opened.body }
}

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
// the tree it was sent: each step a node's name, `#n` after it for the n-th node of that name
// before it on its level, an unnamed div or tab no step and looked through, the copies of contexts
// not counted - see `addressing::name_path`.
function namePath(nodes, test) {
    const walk = (level, trail) => {
        const seen = new Map()
        const visit = (here) => {
            for (const node of here) {
                if (node.is_hierarchy_transparent) {
                    const found = visit(node.children || [])
                    if (found) return found
                    continue
                }
                const ordinal = seen.get(node.name) || 0
                if (!node.parameters?._context_copy) seen.set(node.name, ordinal + 1)
                const step = [...trail, ordinal ? `${node.name}#${ordinal}` : node.name]
                if (test(node)) return step
                const found = walk(node.children || [], step)
                if (found) return found
            }
            return null
        }
        return visit(level)
    }
    return walk(nodes, [])
}

// The nodes of a level as a path names them: the wrappers looked through.
function stepsOf(level) {
    return level.flatMap((node) => (node.is_hierarchy_transparent ? stepsOf(node.children || []) : [node]))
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
    // A stage moved, as the page moves it: the value written and its "on change" run in one press.
    const moveStage = async (to) => {
        // Found again each time: a write may hand back a tree whose places moved.
        const doc = JSON.parse((await openDoc(server, name)).body)
        const handle = item.match(/\[(.*)\]$/)?.[1]
        let inItem = false
        const path = namePath(doc.nodes, (node) => {
            if (node.name === 'handle' && valueOf(node) === handle) inItem = true
            return inItem && node.name === 'stage'
        })
        if (!path) return null
        const now = valueOf(findByPath(doc.nodes, path))
        const moved = await call(server, 'POST', '/api/run_overseer_event', undefined, {
            document: name,
            args: { node_path: path, event_name: 'change', writing: [{ node_path: path, value: { String: to ?? (now === 'planning' ? 'ready' : 'planning') } }] },
        })
        return { moved, was: now }
    }
    const setText = (value) => call(server, 'POST', '/v1/node', { document: name, address: `${comment}/body` }, { value: { String: value } })
    const original = comment
        ? JSON.parse((await call(server, 'GET', '/v1/node', { document: name, address: `${comment}/body` })).body).node?.parameters?.value?.String
        : null

    // Each write is taken back by another ordinary write rather than an undo: the first write
    // after an undo costs another working out, which `undone` measures on its own.
    const times = { comment: [], stage: [], text: [], undone: [] }
    for (let r = 0; r < runs; r++) {
        const appended = await call(server, 'POST', '/v1/append', { document: name, address: `${item}/Talk/Comments` }, {
            fields: { at: { Timestamp: '2026-11-28T12:00:00Z' }, author: { String: 'bench' }, body: { String: 'A comment the benchmark appends and takes back.' } },
        })
        times.comment.push(appended.total)
        const made = JSON.parse(appended.body).child_addresses || []
        await call(server, 'POST', '/v1/remove', { document: name, address: made[made.length - 1] }, { fields: { author: { String: 'bench' } } })

        const stage = await moveStage()
        if (stage) {
            times.stage.push(stage.moved.total)
            await moveStage(stage.was)
        }

        if (comment && typeof original === 'string') {
            times.text.push((await setText(`Edited by the benchmark, run ${r + 1}.`)).total)
            await setText(original)
            await call(server, 'POST', '/v1/undo', { document: name })
            times.undone.push((await setText(`Edited after an undo, run ${r + 1}.`)).total)
            await setText(original)
        }
    }
    for (const k of Object.keys(times)) row[k] = median(times[k])
}

function findByPath(nodes, path) {
    let level = nodes
    let node = null
    for (const step of path) {
        const [nm, n] = step.split('#')
        node = stepsOf(level).filter((s) => s.name === nm && !s.parameters?._context_copy)[Number(n || 0)]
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
    let docKb = null
    for (let r = 0; r < runs; r++) {
        rmSync(cache, { recursive: true, force: true })
        mkdirSync(cache, { recursive: true })
        const server = await startServer(root, cwd, cache)
        try {
            const t = await openDoc(server, name)
            cold.push(t.total)
            ttfb.push(t.ttfb)
            docKb = Buffer.byteLength(t.body) / 1024
            memory.push(await memoryAfter(server, docPath))
        } finally {
            await stopServer(server)
        }
    }
    const page = []
    let pageKb = null
    for (let r = 0; r < runs; r++) {
        rmSync(cache, { recursive: true, force: true })
        mkdirSync(cache, { recursive: true })
        const server = await startServer(root, cwd, cache)
        try {
            const t = await openAsThePage(server, name)
            page.push(t.total)
            pageKb = Buffer.byteLength(t.body) / 1024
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
                cold: median(cold), 'cold-ttfb': median(ttfb), 'doc-kb': docKb, page: median(page), 'page-kb': pageKb,
                restart: median(restart), warm: median(warm),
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
        generateJournal(join(documents, 'generated'))
        names.push('generated/tracker.os', 'generated/journal.os')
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
        console.log('cold, cold-ttfb, page, restart, warm, comment, stage, text, undone in ms; doc-kb, page-kb in KB; heap, peak, rss, cached in MB')
        if (compared) console.log(`compared with ${args.compare} (${compared.commit || 'unknown commit'}, ${compared.date || 'unknown date'})`)
        if (args.out) {
            const record = {
                commit: commit(),
                date: new Date().toISOString(),
                machine: { platform: platform(), release: release(), cpu: cpus()[0]?.model, cpus: cpus().length, memory_gb: Math.round(totalmem() / 2 ** 30), node: process.version },
                settings: { items: args.items, history: args.history, weeks: args.weeks, long: !!args.long, runs: args.runs, docs: args.docs ? relative(process.cwd(), resolve(args.docs)) : null },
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
