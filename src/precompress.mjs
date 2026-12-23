// The compressed copies of the built page's files, made once by the build.
//
// The server sends `<file>.br` or `<file>.gz` in place of `<file>` to a browser that takes it,
// rather than compressing the same script again for everyone who asks. Made once, they can be
// compressed as hard as it goes, which is too slow to do while someone waits.
//
// This runs in Node, from vite.config.js, never in the page.

import fs from 'node:fs'
import path from 'node:path'
import { brotliCompressSync, constants, gzipSync } from 'node:zlib'

/** Write `<file>.br` and `<file>.gz` beside a file. */
export function precompress(file) {
    const bytes = fs.readFileSync(file)
    fs.writeFileSync(`${file}.br`, brotliCompressSync(bytes, {
        params: {
            [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
            [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
        },
    }))
    fs.writeFileSync(`${file}.gz`, gzipSync(bytes, { level: 9 }))
}

/**
 * Compress what a built page is worth compressing ahead: its scripts and styles, and the list of
 * icon names. A single icon is a few hundred bytes, which the server compresses as it goes.
 */
export function precompressPage(outDir) {
    const assets = path.join(outDir, 'assets')
    const files = fs.existsSync(assets)
        ? fs.readdirSync(assets).filter((name) => /[.](js|css|svg|json)$/.test(name)).map((name) => path.join(assets, name))
        : []
    const names = path.join(outDir, 'icons', 'index.json')
    if (fs.existsSync(names)) files.push(names)
    for (const file of files) precompress(file)
    return files.length
}
