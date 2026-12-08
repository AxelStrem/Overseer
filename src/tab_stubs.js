// Tabs and folds the server sent without what they hold, because the page was not showing them -
// see the server's `tab_stubs`. A stub has its parameters, for its header, and is asked for whole
// the first time it is shown: a tab when it is picked, a fold when it is unfolded.

/// Whether a node is a tab or a fold sent as a stub.
export function isStubTab(node) {
    const said = node && node.parameters && node.parameters._stub
    return said === true || (said && typeof said === 'object' && said.Boolean === true)
}

/// The stub a change at this index path falls inside, or null. The stub itself is not inside one:
/// its own parameters change as any node's do.
export function stubAbove(doc, path) {
    let level = doc
    for (let at = 0; at < path.length - 1; at++) {
        const node = level && level[path[at]]
        if (!node) return null
        if (isStubTab(node)) return node
        level = node.children || []
    }
    return null
}

/// Every stub in a document, outermost first.
export function stubsIn(doc) {
    const found = []
    const walk = (nodes) => {
        for (const node of nodes || []) {
            if (!node || typeof node !== 'object') continue
            if (isStubTab(node)) found.push(node)
            else walk(node.children)
        }
    }
    walk(doc)
    return found
}

/// Whether a node is a div that says `foldable`, as the server tells one it may stub.
function isFold(node) {
    if (String(node.node_type || '').toLowerCase() !== 'div') return false
    const params = node.parameters || {}
    const said = params._computed_foldable !== undefined ? params._computed_foldable : params.foldable
    return said === true || (said && typeof said === 'object' && said.Boolean === true)
}

/// The index path of every stub in a document, found in one walk.
export function stubPathsIn(doc) {
    const found = new Map()
    const walk = (nodes, trail) => {
        (nodes || []).forEach((node, i) => {
            if (!node || typeof node !== 'object') return
            const at = [...trail, i]
            if (isStubTab(node)) found.set(node, at)
            else walk(node.children, at)
        })
    }
    walk(doc, [])
    return found
}

/// The index path of every tab and every fold a document holds whole, for a whole answer to keep
/// them so. A tab that is an entry of a list is not named: the server never stubs one. Folds are
/// looked for inside the entries too, where a tracker keeps every item's conversation.
export function wholeTabsIn(doc) {
    const found = []
    const walk = (nodes, trail, inList) => {
        (nodes || []).forEach((node, i) => {
            if (!node || typeof node !== 'object' || isStubTab(node)) return
            const at = [...trail, i]
            const type = String(node.node_type || '').toLowerCase()
            if (!inList && (type === 'tab' || isFold(node))) found.push(at)
            walk(node.children, at, type === 'list')
        })
    }
    walk(doc, [], false)
    return found
}

/// The tabs this page last showed of a document, by index path, kept for the browser tab's
/// lifetime as the chosen tabs are - so an open can ask for them whole and the rest as stubs.
function memoryKey(file) {
    return `overseer.tabs-whole|${file || ''}`
}

export function rememberedWholeTabs(file) {
    try {
        const said = JSON.parse(sessionStorage.getItem(memoryKey(file)) || '{}')
        return Object.values(said).filter((at) => Array.isArray(at) && at.every(Number.isInteger))
    } catch (_) {
        return []
    }
}

/// Remember that the tab at `at` is the one shown of its system.
export function rememberWholeTab(file, at) {
    if (!Array.isArray(at) || at.length === 0) return
    try {
        const said = JSON.parse(sessionStorage.getItem(memoryKey(file)) || '{}')
        said[JSON.stringify(at.slice(0, -1))] = at
        sessionStorage.setItem(memoryKey(file), JSON.stringify(said))
    } catch (_) { /* opened with the first tab whole instead */ }
}
