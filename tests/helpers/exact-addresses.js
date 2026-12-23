// jsdom's selectors take some attribute values that differ only in case for the same, so that
// `[data-path='["t","Talk"]']` finds the node `talk` as well. A browser compares them exactly, and
// the page finds its nodes by that, so here every `data-path` selector is given the `s` flag, which
// says so. The page cannot say it itself: not every browser it runs in reads the flag.
const ADDRESS = /(\[data-path[\^$*]?=(?:'[^']*'|"(?:[^"\\]|\\.)*"))\]/g

export function compareAddressesExactly(window) {
  const { Document, Element, DocumentFragment } = window
  for (const { prototype } of [Document, Element, DocumentFragment]) {
    for (const name of ['querySelector', 'querySelectorAll', 'matches', 'closest']) {
      const asked = Object.hasOwn(prototype, name) && prototype[name]
      if (!asked) continue
      prototype[name] = function (selector) {
        return asked.call(this, String(selector).replace(ADDRESS, '$1 s]'))
      }
    }
  }
}
