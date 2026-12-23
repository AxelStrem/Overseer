import { installParts } from './install_parts.js'
import { PANE_CLASS, panesOpen, drawingFor, setDrawingFor, askFor } from './renderer/shared.js'
import { MutabilityMethods } from './renderer/mutability.js'
import { PhantomMethods } from './renderer/phantoms.js'
import { RenderMethods } from './renderer/render.js'
import { RepaintMethods } from './renderer/repaint.js'
import { ColumnSortMethods } from './renderer/column_sorts.js'
import { TabMethods } from './renderer/tabs.js'
import { ContainerMethods } from './renderer/containers.js'
import { ListMethods } from './renderer/lists.js'
import { CanvasMethods } from './renderer/canvas.js'
import { TimelineMethods } from './renderer/timeline.js'
import { CalendarEventsMethods } from './renderer/calendar_events.js'
import { TreeMethods } from './renderer/trees.js'
import { PressMethods } from './renderer/presses.js'
import { EntryDragMethods } from './renderer/entry_drag.js'
import { FilterMethods } from './renderer/filter.js'
import { TagEnumMethods } from './renderer/tags_enums.js'
import { ChipMethods } from './renderer/chips.js'
import { FieldMethods } from './renderer/fields.js'
import { ButtonEffectMethods } from './renderer/button_effects.js'
import { ChartMethods } from './renderer/charts.js'
import { StyleMethods } from './renderer/styles.js'
import { ThemeMethods } from './renderer/themes.js'
import { BackdropMethods } from './renderer/backdrops.js'
import { MotionMethods } from './renderer/motion.js'
import { ValueMethods } from './renderer/values.js'
import { FoldMethods } from './renderer/folds.js'
import { EditingMethods } from './renderer/editing.js'
import { MarkdownMethods } from './renderer/markdown.js'
import { EventMethods } from './renderer/events.js'
import { UpdateMethods } from './renderer/updates.js'

export {
    CHIP_MARKS, listsMarked, localeWeekStart, iconTurnOrigin, anchorSides, millisecondsSaid,
    isWrapperNode, plainOf, isNullValue, fillThinned, textWithoutIcons, chipPhase, CHIP_SHAPES, PANE_CLASS, paneOpened, paneClosed,
    imageBeside, audioBeside, nodeFitsAddress, audioTime, withSoundAlt, listItemLines,
    withTaskTicked, withChoiceMade, withVoteAdded, withVoteToggled, withTextControlPressed
} from './renderer/shared.js'
export {
    nameAsText, chipMarkAtCaret, vocabularyMatches, replaceInTextarea, TEXT_VIEW_MEMORY,
    textViewWanted, TextSurface, textEditorIn
} from './renderer/text_surface.js'

export class OverseerRenderer {
    /** What a field is given when the document asks for nothing. */
    static FIELD_PADDING = '4px 6px'
    static VALUE_MIN_HEIGHT = '20px'

    /**
     * The page's own document by default: drawn into `#content-display` and `#tab-container`, for
     * `window.app`, with its theme on the page's root. A pane - the drawer's document - gives its
     * own: the app that holds its document, the element it is drawn in, which is also where its
     * theme goes, and the two inside it. See `pane.js`.
     */
    constructor(pane = null) {
        this._app = pane ? pane.app : null
        this.paneRoot = pane ? pane.root : null
        this.contentDisplay = pane ? pane.content : document.getElementById('content-display')
        this.tabContainer = pane ? pane.tabs : document.getElementById('tab-container')
        // Track live intervals so we can clear them on each full re-render
        this._liveIntervals = new Set()
        // Track newly materialized targets so updates apply to the exact node, not a loosely-resolved path
    // Default top-level mutability: disabled by default (can be enabled per-node via mutable=true or inherited)
    this._defaultTopLevelMutable = false
    // Set for a document shared with whoever is looking only to read - see `getEffectiveMutableMode`.
    this.readOnly = false
    // The username of whoever is signed in, which a signed click writes - see `pressTextControl`.
    this.viewer = ''
        // What is typed into textboxes, by path - see `createTextboxElement`.
        this._typed = new Map()
        // Which of those keys are secret boxes, which no press sends - see `typedText`.
        this._secret = new Set()
        // What the textboxes that narrow a list hold, by the box's path - see `createNarrowingBox`.
        this._narrowings = new Map()
    }

    /// Listens on the page or the window until this renderer is closed: a pane is made anew each
    /// time the drawer opens a document, and what it listened for would otherwise stay.
    listenWhileOpen(target, type, heard, options) {
        target.addEventListener(type, heard, options)
        if (!this._listening) this._listening = []
        this._listening.push(() => target.removeEventListener(type, heard, options))
    }

    /// Nothing more is drawn by this renderer: what it left running, on the page and off it, stops.
    close() {
        for (const stop of (this._listening || []).splice(0)) stop()
        this._clearAllIntervals()
        this.letGoOfDrawn(this.contentDisplay)
        if (this._hoverTimer) clearTimeout(this._hoverTimer)
        if (this._hoverPopup) this._hoverPopup.remove()
        this._hoverPopup = null
    }

    /// The app whose document this draws: its pane's, else the page's.
    get app() {
        return this._app || (typeof window !== 'undefined' ? window.app : null)
    }

    /// A command about this document, through its app's channel - see `OverseerApp.ask`.
    ask(...command) {
        return askFor(this.app, ...command)
    }

    /// The elements this document drew that match a selector: inside its pane, or - for the page's
    /// own document - anywhere on the page but inside a pane. Two documents can have nodes at the
    /// same path, and the same uids; neither may find the other's.
    scopedAll(selector) {
        if (this.paneRoot) return this.paneRoot.querySelectorAll(selector)
        const all = document.querySelectorAll(selector)
        if (panesOpen === 0) return all
        return Array.from(all).filter((el) => !el.closest(`.${PANE_CLASS}`))
    }

    scopedOne(selector) {
        if (this.paneRoot) return this.paneRoot.querySelector(selector)
        if (panesOpen === 0) return document.querySelector(selector)
        return this.scopedAll(selector)[0] || null
    }

    /// Where the document's own top writes its theme: the pane, or the page's root.
    styleTop() {
        if (this.paneRoot) return this.paneRoot
        return typeof document !== 'undefined' ? document.documentElement : null
    }

    /// Something drawn with what it reads of its document's file - icons and images beside it -
    /// read from this one's, and asked for through its channel.
    drawingHere(draw) {
        const was = drawingFor
        setDrawingFor(this.app)
        try { return draw() } finally { setDrawingFor(was) }
    }
}

// Each part of the renderer is written as a class of its own in src/renderer/, and its methods
// are copied onto OverseerRenderer here, descriptors and all, so `this` in any of them is the
// renderer and they call each other as before.
installParts(OverseerRenderer, [
    MutabilityMethods,
    PhantomMethods,
    RenderMethods,
    RepaintMethods,
    ColumnSortMethods,
    TabMethods,
    ContainerMethods,
    ListMethods,
    CanvasMethods,
    TimelineMethods,
    CalendarEventsMethods,
    TreeMethods,
    PressMethods,
    EntryDragMethods,
    FilterMethods,
    TagEnumMethods,
    ChipMethods,
    FieldMethods,
    ButtonEffectMethods,
    ChartMethods,
    StyleMethods,
    ThemeMethods,
    BackdropMethods,
    MotionMethods,
    ValueMethods,
    FoldMethods,
    EditingMethods,
    MarkdownMethods,
    EventMethods,
    UpdateMethods,
], 'the renderer')
