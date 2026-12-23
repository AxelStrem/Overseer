import { defineConfig } from 'vite'
import fs from 'node:fs'
import path from 'node:path'
import { execSync } from 'node:child_process'
import { iconIndex, resolveIcon, writeIconLibrary } from './src/icons/library.mjs'
import { precompressPage } from './src/precompress.mjs'

// The icon library goes out beside the bundle as one file per icon, so the page fetches only
// the icons it draws. The dev server answers the same addresses straight from the sources.
function iconLibrary() {
  let outDir = 'dist'
  return {
    name: 'overseer-icons',
    configResolved(config) {
      outDir = path.resolve(config.root, config.build.outDir)
    },
    configureServer(server) {
      server.middlewares.use('/icons/', (req, res, next) => {
        if (/^[/]index[.]json(?:[?#].*)?$/.test(req.url || '')) {
          res.setHeader('Content-Type', 'application/json')
          return res.end(iconIndex())
        }
        const match = /^[/]([^/?#]+)[.]svg(?:[?#].*)?$/.exec(req.url || '')
        const file = match && resolveIcon(match[1])
        if (!file) return next()
        res.setHeader('Content-Type', 'image/svg+xml')
        res.end(fs.readFileSync(file))
      })
    },
    closeBundle() {
      writeIconLibrary(outDir)
      // The desktop app carries the whole folder inside it and has no server to pick a compressed
      // copy, so there they would only be weight.
      if (!process.env.TAURI_ENV_PLATFORM) precompressPage(outDir)
    },
  }
}

// Which build this is, shown under the drawer's status line. A Docker build has no `.git` and is
// handed the commit as OVERSEER_COMMIT; a checkout asks git, and a copy without either shows the
// version alone.
const version = JSON.parse(fs.readFileSync(new URL('./package.json', import.meta.url), 'utf8')).version
function commitOf() {
  const given = (process.env.OVERSEER_COMMIT || '').trim()
  if (given) return given.slice(0, 7)
  try {
    return execSync('git rev-parse --short=7 HEAD', { stdio: ['ignore', 'pipe', 'ignore'] }).toString().trim()
  } catch (_) {
    return ''
  }
}

export default defineConfig({
  define: {
    __OVERSEER_VERSION__: JSON.stringify(version),
    __OVERSEER_COMMIT__: JSON.stringify(commitOf()),
  },
  // Vite options tailored for Tauri development
  plugins: [iconLibrary()],
  clearScreen: false,
  // Tauri expects a fixed port, fail if that port is not available
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
  },
  // To make use of `TAURI_DEBUG` and other env variables
  // https://tauri.studio/v1/api/config#buildconfig.beforedevcommand
  envPrefix: ['VITE_', 'TAURI_'],
  build: {
    // Tauri supports es2021
    target: process.env.TAURI_PLATFORM == 'windows' ? 'chrome105' : 'safari13',
    // Don't minify for debug builds
    minify: !process.env.TAURI_DEBUG ? 'esbuild' : false,
    // Produce sourcemaps for debug builds
    sourcemap: !!process.env.TAURI_DEBUG,
  },
})
