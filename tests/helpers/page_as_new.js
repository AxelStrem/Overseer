// Puts the page back as a worker first had it, before each spec file.
//
// The files share their workers, and with them one jsdom window and one registry of modules:
// starting both anew for every file took most of the suite's time. So what a file leaves behind -
// a mock, a property on the window or on a prototype, a listener, a timer, a stored value - is
// taken away here, and no file has to know which ran before it.
import { vi } from 'vitest'
import { installTauriBridge } from './tauri-bridge.js'
import { compareAddressesExactly } from './exact-addresses.js'

// The record is kept on the global object, since this module is itself loaded anew for each file.
const RECORD = '__overseerPageAsNew'

const PROTOTYPES = ['Range', 'Node', 'Element', 'HTMLElement', 'HTMLInputElement',
  'HTMLCanvasElement', 'HTMLMediaElement', 'HTMLImageElement', 'Document', 'Event', 'EventTarget',
  'Storage']

// The test runner keeps state of its own on the global object, which has to live on.
const isTheRunners = (name) => name.includes('vitest')

export function pageAsNew() {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  // A module of the page stays bound to the mocks of the file that loaded it, so each file loads
  // its own.
  vi.resetModules()
  if (typeof window === 'undefined') return

  if (globalThis[RECORD]) putBack(globalThis[RECORD])
  else remember()

  // The text editor opens in the view last used, formatted the first time. The specs of the source
  // editor - its textarea, the drop-down, drafts, files - work it in the source; the formatted
  // view's own spec opens that.
  localStorage.setItem('overseer.textEditor.view', 'source')
}

function remember() {
  installTauriBridge(window)
  compareAddressesExactly(window)

  const listeners = []
  for (const target of [window, document]) {
    const add = target.addEventListener
    target.addEventListener = function (...args) {
      listeners.push([target, args])
      return add.apply(target, args)
    }
  }
  const timers = new Set()
  for (const name of ['setTimeout', 'setInterval']) {
    const start = globalThis[name]
    globalThis[name] = function (...args) {
      const id = start.apply(this, args)
      timers.add(id)
      return id
    }
  }

  const record = { listeners, timers }
  Object.defineProperty(globalThis, RECORD, { value: record })
  // Last, so that what is put back is the page with all of the above in place.
  record.properties = [globalThis, document, navigator, ...PROTOTYPES.map((name) => window[name].prototype)]
    .map((target) => [target, Object.getOwnPropertyDescriptors(target)])
}

function putBack({ listeners, timers, properties }) {
  // The properties go first: a file may have put another document in the place of this one.
  for (const [target, before] of properties) {
    for (const name of Object.getOwnPropertyNames(target)) {
      if (Object.hasOwn(before, name) || isTheRunners(name)) continue
      if (!Reflect.deleteProperty(target, name)) cannotPutBack(name)
    }
    for (const name of Object.getOwnPropertyNames(before)) {
      if (isTheRunners(name) || isSame(Object.getOwnPropertyDescriptor(target, name), before[name])) continue
      if (!Reflect.defineProperty(target, name, before[name])) cannotPutBack(name)
    }
  }

  for (const [target, args] of listeners.splice(0)) target.removeEventListener(...args)
  for (const id of timers) clearTimeout(id)
  timers.clear()

  localStorage.clear()
  sessionStorage.clear()
  window.history.replaceState(null, '', '/')
  document.head.innerHTML = ''
  document.body.innerHTML = ''
  for (const element of [document.documentElement, document.body]) {
    for (const { name } of [...element.attributes]) element.removeAttribute(name)
  }
}

const isSame = (now, before) =>
  !!now && Object.is(now.value, before.value) && now.get === before.get && now.set === before.set

function cannotPutBack(name) {
  throw new Error(`an earlier spec file changed \`${name}\` for good: define it with \`configurable: true\``)
}
