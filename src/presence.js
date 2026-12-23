/**
 * Whether anybody is using the page: one answer for the whole page, shared by the document open
 * and the drawer's pane.
 *
 * A page left open and forgotten - put away in a tab, or in sight on a second monitor - would
 * otherwise have the server work its document out again for every write it hears, and keep it in
 * memory for nobody. So what a page asks for by itself waits while it is hidden, and while nobody
 * has touched it for `AWAY_AFTER`; whoever held something back is told when somebody is there
 * again.
 */

/// How long a page may go untouched before it stops following its document. Generous, since a
/// tracker may be watched without a hand on the mouse.
export const AWAY_AFTER = 15 * 60 * 1000

let touchedAt = Date.now()
let pointerAt = null
let mark = null
const returning = new Set()

function isHidden() {
    return typeof document !== 'undefined' && document.visibilityState === 'hidden'
}

function isAway() {
    return Date.now() - touchedAt >= AWAY_AFTER
}

/// Whether nobody is there to see what the page would ask for.
export function isUnattended() {
    return isHidden() || isAway()
}

/// Be told when somebody is there again, with whether they came back by touching the page rather
/// than by its being shown. Answers what stops it.
export function onReturn(told) {
    // Whoever begins to listen was just opened, by somebody.
    touchedAt = Date.now()
    returning.add(told)
    return () => returning.delete(told)
}

/// Say, quietly and out of the way, that what is shown is no longer kept up to date. Gone as soon
/// as somebody is there.
export function sayPaused() {
    if (mark || isHidden()) return
    const byTouch = typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)')?.matches
    mark = document.createElement('div')
    mark.className = 'page-paused'
    mark.setAttribute('role', 'status')
    mark.textContent = byTouch ? 'Paused - tap to update' : 'Paused - move the pointer or press a key to update'
    document.body.appendChild(mark)
}

function returned(byTouch) {
    touchedAt = Date.now()
    if (mark) mark.remove()
    mark = null
    for (const told of [...returning]) told(byTouch)
}

function touched() {
    if (isAway()) returned(true)
    else touchedAt = Date.now()
}

if (typeof window !== 'undefined') {
    // Not `scroll`: the page scrolls itself when it is drawn again.
    for (const kind of ['pointerdown', 'wheel', 'touchstart', 'keydown']) {
        window.addEventListener(kind, touched, { capture: true, passive: true })
    }
    // A browser may say the pointer moved when it was the page that moved under it.
    window.addEventListener('pointermove', (event) => {
        const at = `${event.screenX},${event.screenY}`
        if (at === pointerAt) return
        pointerAt = at
        touched()
    }, { capture: true, passive: true })
    window.addEventListener('focus', touched)
    document.addEventListener('visibilitychange', () => { if (!isHidden()) returned(false) })
}
