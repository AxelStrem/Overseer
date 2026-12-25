// @vitest-environment node
import { linkSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { CLEANS, inTheWay, prune, readArguments, sizeOf, windowsPrograms } from '../scripts/prune-builds.mjs'

const [CRATE_ONLY, EVERYTHING] = CLEANS
const FOLDER = '/work/target/debug'

// A folder that is `sizes[n]` large after n cleans, and `running` as the programs at each look.
function run({ sizes, running = [], ...options }) {
    const ran = []
    const said = []
    let looks = 0
    const code = prune({
        folders: [FOLDER],
        limit: 50,
        measure: () => sizes[ran.length],
        programs: () => running[looks++] ?? [],
        cargo: (args) => ran.push(args) > 0,
        say: (line) => said.push(line),
        ...options,
    })
    return { code, ran, said: said.join('\n') }
}

describe('pruning the development builds', () => {
    it('removes nothing at the limit or under it', () => {
        expect(run({ sizes: [50] })).toMatchObject({ code: 0, ran: [] })
    })

    it('cleans the crate alone where that is enough', () => {
        expect(run({ sizes: [90, 10] })).toMatchObject({ code: 0, ran: [CRATE_ONLY] })
    })

    it('cleans everything where the dependencies are still over the limit', () => {
        expect(run({ sizes: [90, 60, 0] })).toMatchObject({ code: 0, ran: [CRATE_ONLY, EVERYTHING] })
    })

    it('leaves a folder in use alone, and that is no failure', () => {
        const { code, ran, said } = run({ sizes: [90], running: [['/usr/bin/cargo']] })
        expect({ code, ran }).toEqual({ code: 0, ran: [] })
        expect(said).toContain('cargo is running')
    })

    it('looks again before it cleans everything', () => {
        const late = run({ sizes: [90, 60], running: [[], [`${FOLDER}/build/it`]] })
        expect(late).toMatchObject({ code: 0, ran: [CRATE_ONLY] })
    })

    it('cleans nothing when it cannot tell what is running', () => {
        const programs = () => {
            throw new Error('no')
        }
        expect(run({ sizes: [90], programs })).toMatchObject({ code: 0, ran: [] })
    })

    it('only says what it would do in a dry run', () => {
        const { code, ran, said } = run({ sizes: [90], dryRun: true })
        expect({ code, ran }).toEqual({ code: 0, ran: [] })
        expect(said).toContain('Would run: cargo clean -p overseer --profile dev')
    })

    it('fails when cargo does', () => {
        expect(run({ sizes: [90], cargo: () => false }).code).toBe(1)
    })
})

describe('what is in the way of a clean', () => {
    it.each(['/x/bin/cargo', '/x/cargo-nextest', 'rustc', '/x/rustdoc', '/x/clippy-driver', `${FOLDER}/deps/it-1`])(
        '%s is',
        (path) => expect(inTheWay(['/bin/sh', path], [FOLDER], false)).toBe(path),
    )

    it.each(['/x/rust-analyzer', '/work/target/release/overseer-server', '/work/target/debugger', '/x/cargoship'])(
        '%s is not',
        (path) => expect(inTheWay([path], [FOLDER], false)).toBeUndefined(),
    )

    it('is found in what Windows says, whatever the case of a path', () => {
        const programs = windowsPrograms(
            '[{"Name":"System","ExecutablePath":null},{"Name":"it-1.exe","ExecutablePath":"E:\\\\Repo\\\\target\\\\debug\\\\deps\\\\it-1.exe"}]',
        )
        expect(inTheWay(programs, ['e:/repo/target/debug'], true)).toContain('it-1.exe')
        expect(inTheWay(windowsPrograms('{"Name":"cargo.exe","ExecutablePath":null}'), [], true)).toBe('cargo.exe')
    })
})

describe('the size of a folder', () => {
    it('counts a file with two names once, and a missing folder as nothing', () => {
        const folder = mkdtempSync(join(tmpdir(), 'prune-'))
        try {
            mkdirSync(join(folder, 'deps'))
            writeFileSync(join(folder, 'deps', 'a'), 'x'.repeat(1000))
            linkSync(join(folder, 'deps', 'a'), join(folder, 'a'))
            writeFileSync(join(folder, 'b'), 'x'.repeat(10))
            expect(sizeOf(folder)).toBe(1010)
            expect(sizeOf(join(folder, 'none'))).toBe(0)
        } finally {
            rmSync(folder, { recursive: true })
        }
    })
})

describe('the arguments', () => {
    it('are a limit in GB and a dry run', () => {
        expect(readArguments([])).toEqual({ limit: 5 * 1024 ** 3, dryRun: false })
        expect(readArguments(['--limit', '0.5', '--dry-run'])).toEqual({ limit: 512 * 1024 ** 2, dryRun: true })
    })

    it.each([[['--limit']], [['--limit', 'much']], [['--limit', '-1']], [['--dryrun']]])('%j is refused', (args) => {
        expect(() => readArguments(args)).toThrow('usage')
    })
})
