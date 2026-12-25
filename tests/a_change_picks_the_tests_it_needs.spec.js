// @vitest-environment node
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join, posix } from 'node:path'
import { RUST_TESTS_OF_THE_PAGE, cargoArguments, outOfDate, readArguments, testsFor } from '../scripts/check.mjs'

const RUST_TESTS = 'src-tauri/tests/it'
const text = (path) => readFileSync(path, 'utf-8')

describe('a change picks the tests it needs', () => {
    it.each([
        ['src-tauri/src/parser.rs', { page: false, rust: 'all' }],
        ['src-tauri/Cargo.lock', { page: false, rust: 'all' }],
        ['src-tauri/tests/it/server_events.rs', { page: 'names', rust: 'all' }],
        ['examples/tasks/tasks.os', { page: false, rust: 'all' }],
        ['library/tasks/tasks_template.os', { page: false, rust: 'all' }],
        ['AGENTS.md', { page: false, rust: 'all' }],
        ['src/renderer.js', { page: 'all', rust: 'page' }],
        ['src/pages/error.os', { page: 'all', rust: 'page' }],
        ['tests/day_add_buttons_render.spec.js', { page: 'all', rust: false }],
        ['scripts/bench.mjs', { page: 'all', rust: false }],
        ['package-lock.json', { page: 'all', rust: false }],
        ['src-tauri/src/bridge.js', { page: 'all', rust: 'all' }],
        ['library/themes/default.os', { page: 'all', rust: 'all' }],
        ['overseer_syntax_specification.md', { page: 'all', rust: 'all' }],
        ['README.md', { page: false, rust: false }],
        ['docker/compose.yaml', { page: false, rust: false }],
        ['srcs/other.js', { page: false, rust: false }],
    ])('%s', (path, needed) => {
        expect(testsFor([path])).toEqual(needed)
    })

    it('takes together what each path needs', () => {
        expect(testsFor([])).toEqual({ page: false, rust: false })
        expect(testsFor(['README.md', 'src/renderer.js'])).toEqual({ page: 'all', rust: 'page' })
        expect(testsFor(['src-tauri/tests/it/main.rs', 'src/renderer.js'])).toEqual({ page: 'all', rust: 'all' })
    })

    it('knows every file outside the page that a spec reads', () => {
        const read = new Set()
        for (const name of readdirSync('tests').filter((name) => name.endsWith('.spec.js'))) {
            const reads = text(join('tests', name)).matchAll(/readFileSync\((?:resolve\(__dirname, )?'([^']+)'/g)
            for (const [, path] of reads) read.add(path.startsWith('../') ? posix.join('tests', path) : path)
        }
        expect(read).toContain('src-tauri/src/bridge.js')
        expect(read).toContain('library/themes/default.os')
        read.delete('src-tauri/.config/nextest.toml')
        expect([...read].filter((path) => testsFor([path]).page !== 'all')).toEqual([])
    })

    it('knows every Rust test that reads the page', () => {
        const reading = readdirSync(RUST_TESTS)
            .filter((name) => name.endsWith('.rs'))
            .filter((name) => /"(\.\.\/)?src\/(pages|app|renderer|[\w-]+\.(js|css))\b/.test(text(join(RUST_TESTS, name))))
            .map((name) => name.replace(/\.rs$/, ''))
        expect(reading.sort()).toEqual([...RUST_TESTS_OF_THE_PAGE].sort())
    })
})

describe('the quick set of Rust tests', () => {
    it('leaves out only files and tests that are there', () => {
        const filter = text('src-tauri/.config/nextest.toml').split("'''")[1]
        const named = [...filter.matchAll(/test\((?:=([\w:]+)|\/\^(\w+)::\/)\)/g)].map(([, test, file]) => test ?? file)
        expect(named.length).toBeGreaterThan(0)
        expect(named.length).toBe(filter.split('test(').length - 1)
        const gone = named.filter((name) => {
            const [file, ...within] = name.split('::')
            const path = join(RUST_TESTS, `${file}.rs`)
            // A macro may write the `fn`, so the name alone is looked for.
            return !existsSync(path) || within.some((part) => !new RegExp(`\\b${part}\\b`).test(text(path)))
        })
        expect(gone).toEqual([])
    })

    it('is what runs unless all are asked for', () => {
        const run = ['nextest', 'run', '--features', 'server', '--no-fail-fast']
        expect(cargoArguments({ rust: 'all', full: false, nextest: true })).toEqual([...run, '--profile', 'quick'])
        expect(cargoArguments({ rust: 'all', full: true, nextest: true })).toEqual(run)
    })

    it('gives way to every test without nextest', () => {
        const run = ['test', '--features', 'server', '--no-fail-fast']
        expect(cargoArguments({ rust: 'all', full: false, nextest: false })).toEqual(run)
    })
})

describe('the packages installed', () => {
    const a = { 'node_modules/a': { version: '1.0.0' } }
    const lock = { packages: { '': {}, ...a, 'node_modules/b': { version: '2.0.0', optional: true } } }

    it('are as the lock says, an optional one missing or not', () => {
        expect(outOfDate(lock, { packages: a })).toEqual([])
        expect(outOfDate(lock, lock)).toEqual([])
    })

    it('differ when one is missing or of another version', () => {
        expect(outOfDate(lock, {})).toEqual(['a'])
        const others = { 'node_modules/a': { version: '1.0.1' }, 'node_modules/b': { version: '1.0.0' } }
        expect(outOfDate(lock, { packages: others })).toEqual(['a', 'b'])
    })
})

describe('what the command is asked', () => {
    it('is read from its arguments', () => {
        expect(readArguments([])).toEqual({ full: false, rust: false, page: false, since: null })
        expect(readArguments(['--full', '--since', 'master'])).toMatchObject({ full: true, since: 'master' })
        expect(readArguments(['--rust', '--page'])).toMatchObject({ rust: true, page: true })
    })

    it('is refused when it is not understood', () => {
        for (const args of [['--ful'], ['--since'], ['--since', '--full'], ['src']]) {
            expect(() => readArguments(args)).toThrow('usage')
        }
    })
})
