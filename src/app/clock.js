// What a document does by itself: on being opened, and on each beat of its clock.
import { millisecondsSaid } from '../renderer.js'

// The shortest beat a document's clock keeps, however often its `tick=` asks: each beat is a
// round trip to the server, and the document worked out again.
const TICK_AT_MOST_EVERY = 50
// How often a stopped clock is looked at, to start soon after its `tick=` says so.
const TICK_STOPPED_LOOK = 250

export class ClockMethods {
    /// Whether a top-level node of the document says what to do when it is opened.
    runsOnLoad(nodes) {
        return (nodes || []).some((node) =>
            (node.children || []).some((c) => c.node_type === 'on' && c.name === 'load'))
    }

    /// Run what the document says to do when it is opened, for this viewer: it may set only what
    /// is theirs, so the file is never written and nothing is left to undo. A refusal is shown,
    /// and the document stays open as the file has it.
    async runOnLoad() {
        const file = this.currentFile
        try {
            const update = await this.ask('run_overseer_on_load', { path: file, ...this.showing() })
            if (!update || file !== this.currentFile) return
            this.showLooked(update)
        } catch (e) {
            this.setStatus('on load did not run', String(e?.message || e), 'warning')
        }
    }

    /// The names of the top-level nodes that say what to do on each tick of the document's clock.
    ticking(nodes) {
        return (nodes || [])
            .filter((node) => node.name && (node.children || []).some((c) => c.node_type === 'on' && c.name === 'tick'))
            .map((node) => node.name)
    }

    /// Start the document's clock: one for each top-level node with an `on tick`, beating as often
    /// as its `tick=` says - for as long as the document is open here, and only then.
    ///
    /// The clock is the page's, not the document's: a tick may set only what is this viewer's, so
    /// each page that has the document open steps its own state and the file is never written.
    /// Ticks never overlap - the next is counted from when the last was answered - and a beat that
    /// finds nobody using the page, or it part-way through a change, is let go.
    startTheClock() {
        this.stopTheClock()
        const owners = this.ticking(this.currentDocument)
        if (!owners.length) return
        const clock = { file: this.currentFile, timers: new Map() }
        this._clock = clock
        for (const owner of owners) this.tickSoon(clock, owner)
    }

    stopTheClock() {
        const clock = this._clock
        if (!clock) return
        this._clock = null
        for (const timer of clock.timers.values()) clearTimeout(timer)
    }

    /// How often the node's clock beats now, in milliseconds, or null while it is stopped. `tick=`
    /// is often a formula - a flag turned over by a button starts and stops it - so it is read
    /// again before every beat.
    tickIntervalOf(owner) {
        const node = (this.currentDocument || []).find((n) => n.name === owner)
        const ms = node ? millisecondsSaid(this.renderer.getParameterValue(node, 'tick')) : null
        return ms ? Math.max(ms, TICK_AT_MOST_EVERY) : null
    }

    tickSoon(clock, owner) {
        if (this._clock !== clock) return
        const interval = this.tickIntervalOf(owner)
        // A stopped clock is looked at again now and then, to start when its `tick=` says so.
        clock.timers.set(owner, setTimeout(() => this.tick(clock, owner, interval), interval ?? TICK_STOPPED_LOOK))
    }

    async tick(clock, owner, interval) {
        clock.timers.delete(owner)
        if (this._clock !== clock || this.currentFile !== clock.file) return
        if (interval == null || this.tickIntervalOf(owner) == null || this.heldBack() || this.busyForCatchingUp()) {
            this.tickSoon(clock, owner)
            return
        }
        const shown = this.showing()
        try {
            const update = await this.ask('run_overseer_tick', { path: clock.file, owners: [owner], ...shown })
            // Dropped, as a catch-up's is, when something began here meanwhile: it describes the
            // page as it was before that, and what began brings the viewer's state with it.
            if (update && this._clock === clock && this.currentFile === clock.file && !this.busyForCatchingUp()
                && JSON.stringify(this.showing()) === JSON.stringify(shown)) this.showLooked(update)
        } catch (e) {
            // Said once, and that clock stopped: a refusal comes back the same on every beat.
            if (this._clock === clock) this.setStatus('on tick did not run', String(e?.message || e), 'warning')
            return
        }
        this.tickSoon(clock, owner)
    }
}
