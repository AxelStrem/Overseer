import { defineConfig } from 'vitest/config'

export default defineConfig({
  test: {
    environment: 'jsdom',
    // Worker threads start faster than forked processes. The files share them, and with them one
    // window: starting jsdom anew for each file took most of the time. The setup file puts the
    // page back as it was between two files, and loads its modules again, so that each file's
    // `vi.mock`s are its own.
    pool: 'threads',
    isolate: false,
    include: ['tests/**/*.spec.js'],
    globals: true,
    setupFiles: ['tests/setup-tauri-internals.js']
  },
  // Do not load Vite app config when running tests
  resolve: {
    conditions: []
  }
})
