// Tabs the server sent without what they hold, because the page was not showing them - see the
// server's `tab_stubs`. A stub has its parameters, for its header, and is asked for whole the
// first time it is shown.

/// Whether a node is a tab sent as a stub.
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

/// The index path of every tab a document holds whole, for a whole answer to keep them so. The
/// entries of a list are not looked into: the server never stubs them.
export function wholeTabsIn(doc) {
    const found = []
    const walk = (nodes, trail, inList) => {
        (nodes || []).forEach((node, i) => {
            if (!node || typeof node !== 'object' || isStubTab(node)) return
            const at = [...trail, i]
            if (!inList && String(node.node_type || '').toLowerCase() === 'tab') found.push(at)
            walk(node.children, at, String(node.node_type || '').toLowerCase() === 'list')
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
