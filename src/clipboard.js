/// Puts `text` on the clipboard. The clipboard API exists only in a secure context (https or
/// localhost), so a server opened over plain http on a LAN address copies through a hidden text
/// area instead. Throws when neither way copied: the clipboard API's own reason when it gave one.
export async function copyText(text) {
    const line = text === undefined || text === null ? '' : String(text)
    const nav = typeof navigator !== 'undefined' ? navigator : null
    let refused = null
    if (nav && nav.clipboard && typeof nav.clipboard.writeText === 'function') {
        try {
            await nav.clipboard.writeText(line)
            return
        } catch (e) {
            // Denied or not allowed here: the older way may still work.
            refused = e
        }
    }
    if (typeof document === 'undefined' || !document.body) throw refused || new Error('No clipboard here')
    const area = document.createElement('textarea')
    area.value = line
    area.setAttribute('readonly', '')
    area.style.position = 'fixed'
    area.style.top = '-1000px'
    area.style.opacity = '0'
    document.body.appendChild(area)
    const before = document.activeElement
    let copied = false
    try {
        area.focus()
        area.select()
        copied = typeof document.execCommand === 'function' && document.execCommand('copy')
    } catch (_) {
        copied = false
    } finally {
        area.remove()
        if (before && typeof before.focus === 'function') { try { before.focus() } catch (_) { /* gone */ } }
    }
    if (!copied) throw refused || new Error('The browser refused to copy')
}
