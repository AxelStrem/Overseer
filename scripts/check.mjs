#!/usr/bin/env node
// Runs the tests a change needs: the Rust suite, the page's, both, or neither, by the files changed.
//
//   npm run check                       the quick set: the Rust tests over 2 s are left out
//   npm run check:full                  every test of each side that changed
//   npm run check -- --since master     what changed since the branch left another commit
//   npm run check -- --rust --page      these suites, whatever changed
//
// What changed is the uncommitted work, new files included; with none, the last commit.
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const CRATE = join(REPO, 'src-tauri')

// What each suite reads, a folder ending in a slash. A path neither names, such as another .md, needs
// no test. A spec checks these against what the tests' own sources read.
const RUST_READS = [
    'src-tauri/', 'library/', 'examples/', '.claude/skills/',
    'overseer_syntax_specification.md', 'API.md', 'AGENTS.md',
]
const PAGE_READS = [
    'src/', 'tests/', 'scripts/', 'index.html', 'package.json', 'package-lock.json', 'vite.config.js',
    '.claude/skills/', 'overseer_syntax_specification.md', 'API.md',
    'src-tauri/src/bridge.js', 'src-tauri/src/watch_worker.js', 'src-tauri/src/actions.rs',
    'library/themes/default.os',
]

// The Rust tests that read the page's sources. A change to `src/` alone needs these and no others.
export const RUST_TESTS_OF_THE_PAGE = [
    'both_hosts_answer_what_the_page_asks',
    'every_shipped_document_is_written_in_the_current_syntax',
    'the_built_in_pages_are_bundled_resolved',
]

// The spec that checks the Rust tests named here and in the quick set are there, and what may rename
// one. A change to those alone needs this spec and no other.
const NAMES_SPEC = 'tests/a_change_picks_the_tests_it_needs.spec.js'
const NAMES_READ = ['src-tauri/tests/it/', 'src-tauri/.config/nextest.toml']

const anyIn = (list, paths) =>
    paths.some((path) => list.some((one) => (one.endsWith('/') ? path.startsWith(one) : path === one)))

/// Which tests the changed `paths` need. Of the page: `'all'`, `'names'` for the spec that checks the
/// names of Rust tests, or false. Of Rust: `'all'`, `'page'` for those that read the page, or false.
export function testsFor(paths) {
    return {
        page: anyIn(PAGE_READS, paths) ? 'all' : anyIn(NAMES_READ, paths) && 'names',
        rust: anyIn(RUST_READS, paths) ? 'all' : anyIn(['src/'], paths) && 'page',
    }
}

/// The packages installed otherwise than package-lock.json says. An optional one may be missing: most
/// of those are for other systems.
export function outOfDate(lock, installed) {
    return Object.entries(lock.packages)
        .filter(([path, wanted]) => {
            if (!path || wanted.link) return false
            const found = installed.packages?.[path]
            return found ? found.version !== wanted.version : !wanted.optional
        })
        .map(([path]) => path.replace(/^node_modules\//, ''))
}

/// The arguments cargo is given. Without nextest there is no quick set, and `cargo test` runs it all.
export function cargoArguments({ rust, full, nextest }) {
    const args = [...(nextest ? ['nextest', 'run'] : ['test']), '--features', 'server', '--no-fail-fast']
    if (rust === 'page') {
        const files = RUST_TESTS_OF_THE_PAGE.map((file) => `${file}::`)
        return [...args, '--test', 'it', ...(nextest ? files : ['--', ...files])]
    }
    return nextest && !full ? [...args, '--profile', 'quick'] : args
}

export function readArguments(args) {
    const options = { full: false, rust: false, page: false, since: null }
    for (let i = 0; i < args.length; i++) {
        if (['--full', '--rust', '--page'].includes(args[i])) options[args[i].slice(2)] = true
        else if (args[i] === '--since' && args[i + 1] && !args[i + 1].startsWith('-')) options.since = args[++i]
        else throw new Error('usage: check.mjs [--full] [--since <commit>] [--rust] [--page]')
    }
    return options
}

function git(...args) {
    const { status, stdout, stderr, error } = spawnSync('git', args, {
        cwd: REPO,
        encoding: 'utf-8',
        maxBuffer: 64 * 1024 * 1024,
    })
    if (status !== 0) throw new Error(`git ${args[0]} failed: ${(stderr || error?.message || '').trim()}`)
    return stdout.split('\0').filter(Boolean)
}

/// The paths changed, and since when. A renamed file counts under both its names.
function changed(since) {
    const differing = (...from) => git('diff', '--name-only', '--no-renames', '-z', ...from)
    const added = git('ls-files', '--others', '--exclude-standard', '-z')
    if (since) return { when: `since ${since}`, paths: [...differing('--merge-base', since), ...added] }
    const uncommitted = [...differing('HEAD'), ...added]
    if (uncommitted.length) return { when: 'not committed yet', paths: uncommitted }
    return { when: 'in the last commit', paths: differing('HEAD~1', 'HEAD') }
}

function packagesOutOfDate() {
    const read = (path) => JSON.parse(readFileSync(join(REPO, path), 'utf-8'))
    const installed = 'node_modules/.package-lock.json'
    return outOfDate(read('package-lock.json'), existsSync(join(REPO, installed)) ? read(installed) : {})
}

const passes = (command, args, cwd) => spawnSync(command, args, { cwd, stdio: 'inherit' }).status === 0
const answers = (command, args) => spawnSync(command, args, { cwd: CRATE, stdio: 'ignore' }).status === 0

function runPage(page) {
    const vitest = join(REPO, 'node_modules', 'vitest', 'vitest.mjs')
    const files = page === 'names' ? [NAMES_SPEC] : []
    return {
        name: page === 'names' ? 'Page, the spec that checks the names of Rust tests' : 'Page',
        passed: passes(process.execPath, [vitest, 'run', '-c', 'tests/vitest.config.mjs', ...files], REPO),
    }
}

function runRust(rust, full) {
    if (!answers('cargo', ['--version'])) {
        console.error('cargo does not run: is Rust installed?')
        return { name: 'Rust', passed: false }
    }
    const nextest = answers('cargo', ['nextest', '--version'])
    if (!nextest) {
        console.log('cargo-nextest is not installed, so this is `cargo test`: several times slower, with no quick set.')
        console.log('Install it with `brew install cargo-nextest` or `cargo install cargo-nextest --locked`.')
    }
    // Before the build, as it removes nothing while cargo runs. If it fails, the tests can still run.
    passes(process.execPath, [join(REPO, 'scripts', 'prune-builds.mjs')], REPO)
    const quick = rust === 'all' && nextest && !full
    return {
        name: rust === 'page' ? 'Rust, the tests that read the page' : quick ? 'Rust, the quick set' : 'Rust',
        passed: passes('cargo', cargoArguments({ rust, full, nextest }), CRATE),
        quick,
    }
}

function main({ full, since, ...asked }) {
    let needed = { page: asked.page && 'all', rust: asked.rust && 'all' }
    if (!asked.page && !asked.rust) {
        const { when, paths } = changed(since)
        needed = testsFor(paths)
        console.log(`${paths.length} file${paths.length === 1 ? '' : 's'} changed, ${when}.`)
        if (!needed.page && !needed.rust) {
            console.log('No test reads what changed: nothing to run.')
            return 0
        }
    }
    const differ = needed.page ? packagesOutOfDate() : []
    if (differ.length) {
        const some = differ.slice(0, 5).join(', ') + (differ.length > 5 ? ` and ${differ.length - 5} more` : '')
        console.error(`node_modules is not what package-lock.json says (${some}). Run \`npm ci\` first.`)
        return 1
    }

    const done = []
    const run = (suite) => {
        const start = Date.now()
        done.push({ ...suite(), seconds: Math.round((Date.now() - start) / 1000) })
    }
    // One after the other: side by side they slow each other. The page's first, as the shorter.
    if (needed.page) run(() => runPage(needed.page))
    // These may need a build of minutes for a few tests, so the quick check only says so.
    const later = needed.rust === 'page' && !full
    if (needed.rust && !later) run(() => runRust(needed.rust, full))

    console.log('\nSummary')
    for (const { name, passed, seconds } of done) console.log(`  ${passed ? 'passed ' : 'FAILED '}  ${name} (${seconds} s)`)
    const left = later ? 'the few Rust tests that read the page' : done.some(({ quick }) => quick) && 'the slow Rust tests'
    if (left) console.log(`  not run  ${left}: \`npm run check:full\` runs them too`)
    return done.every(({ passed }) => passed) ? 0 : 1
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    try {
        process.exitCode = main(readArguments(process.argv.slice(2)))
    } catch (error) {
        console.error(error.message)
        process.exitCode = 2
    }
}
