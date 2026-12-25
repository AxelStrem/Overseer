#!/usr/bin/env node
// Removes old development builds once they take more than a limit. Cargo never does: a release
// changes the version, and every artifact is then built under a new name beside the old one.
//
//   npm run prune                    clean target/debug if it is over 5 GB
//   npm run prune -- --limit 8       another limit, in GB
//   npm run prune -- --dry-run       only say what would be done
//
// The release build is never touched.
import { execFileSync, spawnSync } from 'node:child_process'
import { lstatSync, readFileSync, readdirSync, readlinkSync, realpathSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const CRATE = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri')
const GB = 1024 ** 3
const LIMIT = 5

// The crate alone first: its old versions are what piles up, and the dependencies take long to build.
export const CLEANS = [
    ['clean', '-p', 'overseer', '--profile', 'dev'],
    ['clean', '--profile', 'dev'],
]

const gb = (bytes) => `${(bytes / GB).toFixed(1)} GB`

/// What a program is called, whichever system's path it is.
const nameOf = (path) => path.split(/[\\/]/).pop().replace(/\.exe$/i, '').toLowerCase()

/// The first program that a clean could break, or undefined. Cargo's own lock is not enough: a clean
/// of everything does not wait for it, and nothing holds it while tests run. Any cargo counts, since
/// which folder it builds into cannot be told from outside.
export function inTheWay(programs, folders, windows = process.platform === 'win32') {
    const plain = (path) => (windows ? path.replaceAll('/', '\\').toLowerCase() : path)
    const inside = folders.map((folder) => plain(folder) + (windows ? '\\' : '/'))
    return programs.find(
        (path) =>
            /^(cargo(-.+)?|rustc|rustdoc|clippy-driver)$/.test(nameOf(path)) ||
            inside.some((folder) => plain(path).startsWith(folder)),
    )
}

/// Clean `folders` while they are over `limit` bytes. `measure`, `programs` and `cargo` are what it
/// asks of the machine. Answers the exit code: a folder in use is no failure, the next run cleans it.
export function prune({ folders, limit, dryRun = false, measure, programs, cargo, say }) {
    const before = measure()
    if (before <= limit) {
        say(`Development builds take ${gb(before)}, within the limit of ${gb(limit)}.`)
        return 0
    }
    say(`Development builds take ${gb(before)}, over the limit of ${gb(limit)}.`)
    let size = before
    for (const args of CLEANS) {
        let busy
        try {
            busy = inTheWay(programs(), folders)
        } catch (error) {
            say(`Left alone: what is running could not be read (${error.code || error.name}).`)
            return 0
        }
        if (busy) {
            say(`Left alone: ${nameOf(busy)} is running. Run this again once it is done.`)
            return 0
        }
        if (dryRun) {
            say(`Would run: cargo ${args.join(' ')}`)
            say(`If that is not enough: cargo ${CLEANS[1].join(' ')}`)
            return 0
        }
        say(`cargo ${args.join(' ')}`)
        if (!cargo(args)) {
            say('cargo clean failed.')
            return 1
        }
        size = measure()
        if (size <= limit) break
    }
    say(`Development builds took ${gb(before)}, and take ${gb(size)} now.`)
    return 0
}

/// The bytes under a folder, a file with several names counted once: cargo links what it builds
/// to a second place. What goes away meanwhile is not counted, and a folder that is not there is 0.
export function sizeOf(folder, seen = new Set()) {
    let entries
    try {
        entries = readdirSync(folder, { withFileTypes: true })
    } catch (error) {
        if (error.code === 'ENOENT') return 0
        throw error
    }
    let bytes = 0
    for (const entry of entries) {
        const path = join(folder, entry.name)
        if (entry.isDirectory()) {
            bytes += sizeOf(path, seen)
            continue
        }
        // Exact, because a file's number on Windows does not fit a plain one.
        const stat = lstatSync(path, { bigint: true, throwIfNoEntry: false })
        if (!stat) continue
        if (stat.nlink > 1n) {
            const file = `${stat.dev}:${stat.ino}`
            if (seen.has(file)) continue
            seen.add(file)
        }
        bytes += Number(stat.size)
    }
    return bytes
}

/// The programs in PowerShell's answer: the path of each, or its name where the path is kept from us.
export function windowsPrograms(json) {
    return [JSON.parse(json)].flat().map((one) => one.ExecutablePath || one.Name).filter(Boolean)
}

function linuxPrograms() {
    const found = []
    for (const pid of readdirSync('/proc').filter((name) => /^\d+$/.test(name))) {
        // Another user's program does not say which file it runs, but does say how it was started.
        // One that ended since the listing says neither.
        try {
            found.push(readFileSync(`/proc/${pid}/cmdline`, 'utf-8').split('\0')[0])
        } catch {}
        try {
            found.push(readlinkSync(`/proc/${pid}/exe`))
        } catch {}
    }
    return found.filter(Boolean)
}

function programs() {
    const run = (file, args) => execFileSync(file, args, { encoding: 'utf-8', maxBuffer: 64 * 1024 * 1024 })
    if (process.platform === 'linux') return linuxPrograms()
    if (process.platform === 'win32') {
        const ask =
            '[Console]::OutputEncoding = [Text.Encoding]::UTF8; ' +
            'Get-CimInstance Win32_Process -ErrorAction Stop | Select-Object Name,ExecutablePath | ConvertTo-Json -Compress'
        return windowsPrograms(run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', ask]))
    }
    return run('ps', ['-axo', 'comm=']).split('\n').map((line) => line.trim()).filter(Boolean)
}

/// Where the development builds are, as cargo itself says: `CARGO_TARGET_DIR` and its settings count.
function buildFolders() {
    const said = execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps'], {
        cwd: CRATE,
        encoding: 'utf-8',
        maxBuffer: 64 * 1024 * 1024,
        stdio: ['ignore', 'pipe', 'inherit'],
    })
    const { target_directory, build_directory } = JSON.parse(said)
    const real = (path) => {
        try {
            return realpathSync(path)
        } catch {
            return path
        }
    }
    return [...new Set([target_directory, build_directory ?? target_directory].map((path) => real(join(path, 'debug'))))]
}

export function readArguments(args) {
    const options = { limit: LIMIT * GB, dryRun: false }
    for (let i = 0; i < args.length; i++) {
        if (args[i] === '--dry-run') options.dryRun = true
        else if (args[i] === '--limit' && args[i + 1]?.trim() && Number(args[i + 1]) >= 0) options.limit = Number(args[++i]) * GB
        else throw new Error(`usage: prune-builds.mjs [--limit <GB>] [--dry-run]`)
    }
    return options
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    let options
    try {
        options = readArguments(process.argv.slice(2))
    } catch (error) {
        console.error(error.message)
        process.exit(2)
    }
    const folders = buildFolders()
    process.exitCode = prune({
        ...options,
        folders,
        measure: () => {
            const seen = new Set()
            return folders.reduce((sum, folder) => sum + sizeOf(folder, seen), 0)
        },
        programs,
        cargo: (args) => spawnSync('cargo', args, { cwd: CRATE, stdio: 'inherit' }).status === 0,
        say: console.log,
    })
}
