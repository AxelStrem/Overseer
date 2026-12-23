// Vitest global setup: install the Tauri v2 IPC bridge on the jsdom window so
// `@tauri-apps/api` has something to call. See helpers/tauri-bridge.js.
import { installTauriBridge } from './helpers/tauri-bridge.js';
import { compareAddressesExactly } from './helpers/exact-addresses.js';

if (typeof window !== 'undefined') {
  installTauriBridge(window);
  compareAddressesExactly(window);
}

// The text editor opens in the view last used, formatted the first time. The specs of the source
// editor - its textarea, the drop-down, drafts, files - work it in the source; the formatted
// view's own spec opens that.
if (typeof localStorage !== 'undefined') {
  localStorage.setItem('overseer.textEditor.view', 'source');
}
