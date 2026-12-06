import { readFileSync, readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'

// A heredoc or an editor can turn `\b` in a regular expression into a literal backspace, which
// then matches nothing: preview.mjs's watch filter once did, and no preview ever settled.
const SCRIPTS = resolve(__dirname, '..', 'scripts')
const files = readdirSync(SCRIPTS).filter((name) => /\.(mjs|js)$/.test(name))

describe('the scripts', () => {
    it.each(files)('%s holds no control byte but tab and line ends', (name) => {
        const text = readFileSync(join(SCRIPTS, name), 'utf-8')
        const found = []
        text.split('\n').forEach((line, i) => {
            for (const ch of line) {
                const code = ch.charCodeAt(0)
                if ((code < 0x20 && ch !== '\t' && ch !== '\r') || code === 0x7f) {
                    found.push(`line ${i + 1}: 0x${code.toString(16).padStart(2, '0')}`)
                }
            }
        })
        expect(found).toEqual([])
    })
})
