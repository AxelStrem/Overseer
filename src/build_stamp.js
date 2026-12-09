/**
 * Which build of the page this is: its version and the commit it was built from, stamped by
 * `vite.config.js` when the page is built. The server serves the page it was released with, and
 * the desktop app wraps it, so this is the version of whatever is running.
 *
 * Read through `typeof`, since the tests do not build the page and nothing stamps it there.
 */
export function buildStamp(
    version = typeof __OVERSEER_VERSION__ !== 'undefined' ? __OVERSEER_VERSION__ : '',
    commit = typeof __OVERSEER_COMMIT__ !== 'undefined' ? __OVERSEER_COMMIT__ : '',
) {
    const parts = []
    if (version) parts.push(`v${version}`)
    if (commit) parts.push(commit.slice(0, 7))
    return { text: parts.join(' · '), version, commit }
}

/// Write the stamp into the line under the status, if the page has one; a build that knows
/// neither its version nor its commit leaves the line out.
export function showBuildStamp(stamp = buildStamp()) {
    const el = typeof document !== 'undefined' && document.getElementById('status-version')
    if (!el) return
    el.textContent = stamp.text
    el.title = [stamp.version && `Overseer ${stamp.version}`, stamp.commit && `commit ${stamp.commit}`]
        .filter(Boolean).join(', ')
    el.hidden = !stamp.text
}
