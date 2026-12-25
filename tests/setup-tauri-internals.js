// Vitest global setup, run before every spec file: the page as it was before any file touched it,
// with the Tauri v2 IPC bridge on its window so that `@tauri-apps/api` has something to call. See
// helpers/page_as_new.js and helpers/tauri-bridge.js.
import { pageAsNew } from './helpers/page_as_new.js'

pageAsNew()
