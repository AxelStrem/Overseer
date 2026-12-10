// Opt-in timing for a single interaction, shared by the app and the renderer.
//
// Enable from the devtools console with
//   localStorage.overseerProfile = '1'
// then reload; disable with localStorage.removeItem('overseerProfile').
//
// Note that having devtools open distorts what is measured here: it instruments the IPC, so a
// backend round trip reads several times its real cost. Read these numbers with the console
// closed and the log inspected afterwards, or treat the relative sizes rather than the
// absolute ones as the signal.

export const PROFILE = (() => {
    try {
        return typeof localStorage !== 'undefined' && localStorage.getItem('overseerProfile') === '1'
    } catch { return false }
})()

export const now = () => (typeof performance !== 'undefined' ? performance.now() : Date.now())

/** Report the time since `startedAt` and return the current time, for chaining. */
export function profileMark(label, startedAt) {
    const t = now()
    // console.warn rather than log, which the app silences outside debug mode.
    if (PROFILE) console.warn(`[profile] ${label} ${(t - startedAt).toFixed(1)} ms`)
    return t
}

/** Time a synchronous call and report it under `label`. */
export function profiled(label, fn) {
    if (!PROFILE) return fn()
    const started = now()
    try { return fn() } finally { profileMark(label, started) }
}

/**
 * Where drawing goes, by node kind: each `renderNode` call's own time, without the nodes it drew
 * inside it, added up under its kind. Kept only under the flag, on `window.__overseerDrawCost`,
 * where `scripts/preview_profile.mjs` reads it; `reset()` empties it before a measured open.
 */
export const drawCost = {
    kinds: new Map(),
    open: [],
    reset() { this.kinds.clear(); this.open.length = 0 },
    table() {
        return [...this.kinds].map(([kind, k]) => ({ kind, ...k })).sort((a, b) => b.self - a.self)
    },
}
if (PROFILE && typeof window !== 'undefined') window.__overseerDrawCost = drawCost

/** Time one node's drawing under `kind`, the time of the nodes drawn inside it taken off. */
export function drawTimed(kind, draw) {
    drawCost.open.push(0)
    const started = now()
    let drawn = false
    try {
        drawn = draw()
        return drawn
    } finally {
        const total = now() - started
        const inner = drawCost.open.pop()
        if (drawCost.open.length) drawCost.open[drawCost.open.length - 1] += total
        const key = drawn ? kind : `${kind} (not drawn)`
        const k = drawCost.kinds.get(key) || { count: 0, self: 0 }
        k.count++
        k.self += total - inner
        drawCost.kinds.set(key, k)
    }
}
