// The document's text as this page has it, and what it knows the file holds, each in hand or
// named by its version.
import { versionOf } from '../text_version.js'

export class TextMethods {
    /// The change has been written where it was made, so nothing is waiting to be saved.
    ///
    /// An edit sent as an instruction is written by the backend as part of applying it. The save
    /// that would otherwise follow would send the whole document up to say the same thing, which
    /// is the cost and the danger this removes - so the one that was scheduled is called off.
    alreadyWritten(update) {
        clearTimeout(this._saveSoonTimer)
        this.isDocumentModified = false
        this.updateTitle()
        // And take note of what the file says now.
        //
        // The baseline is what the file held when this page last heard, and it is what lets a
        // save built on a document something else has written since be refused instead of
        // overwriting it. A write made by naming a change moves the file without this page
        // sending anything, so unless it is told, the baseline is stale from the first change
        // onwards and every save that still sends text is refused - which is exactly what
        // happened: a third edit in a row, or a second tag, and the page insisted the document
        // had changed since it was opened.
        //
        // Nothing was written means the baseline still stands.
        if (!update || update.wrote !== true) return
        this.tookTheFile(update)
    }

    /// Take on what an answer says the file holds, as the baseline a later save is checked
    /// against. `file_text` appears only when the file differs from what is being shown, which is
    /// when a guarded field is in play.
    tookTheFile(update) {
        if (typeof update.file_text === 'string') {
            this._originalText = update.file_text
            this._originalVersion = null
        } else if (typeof update.file_version === 'string') {
            // Named rather than sent - see `tookTheText`. A save says it by version instead.
            this._originalText = null
            this._originalVersion = update.file_version
        } else if (typeof update.text === 'string') {
            this._originalText = update.text
            this._originalVersion = null
        } else if (typeof update.version === 'string') {
            this._originalText = null
            this._originalVersion = update.version
        }
        this.fileMovedForTheSource(this.fileVersion())
    }

    /// Take on the text an answer describes the document by: in hand, or named by its version.
    ///
    /// An answer to a change sent as an instruction names the text rather than carrying it. The
    /// text was nearly all of every such answer - 31 KB of the 36 a press on tasks.os came back
    /// with, compressed - and it is read only when something goes the long way: a write refused
    /// and worked out from the text instead, or a save. `textInHand` fetches it then.
    tookTheText(update) {
        this._passedOver = false
        this._currentText = typeof update?.text === 'string' ? update.text : null
        this._textVersion = typeof update?.version === 'string' && this._currentText === null
            ? update.version
            : null
        // What the files the document mounts said when this was worked out - see `heardItReads`.
        if (typeof update?.read_from === 'string' && update.read_from) this._readFromShown = update.read_from
    }

    /// The version of what the file held when this page last heard, worked out from the text when
    /// it was given that - see `tookTheFile`. Null when it has neither.
    fileVersion() {
        if (this._originalVersion) return this._originalVersion
        if (typeof this._originalText !== 'string') return null
        if (this._versionOfFile?.text !== this._originalText) {
            this._versionOfFile = { text: this._originalText, version: versionOf(this._originalText) }
        }
        return this._versionOfFile.version
    }

    /// The text of the document as this page has it, fetched by its version if an answer only
    /// named it. Null when there is neither, or the backend no longer has that version - and
    /// then whoever asked builds it from the document, as it did before answers named it.
    async textInHand() {
        if (typeof this._currentText === 'string') return this._currentText
        const version = this._textVersion
        if (!version || !this.currentFile) return null
        try {
            const text = await this.ask('load_overseer_text', { path: this.currentFile, version })
            // Kept only if nothing newer was taken on while this was being fetched.
            if (typeof text === 'string' && this._textVersion === version) {
                this._currentText = text
                this._textVersion = null
                return text
            }
        } catch (_) { /* built from the document instead */ }
        return null
    }

    /// The text to work from, read from the file when none is in hand.
    ///
    /// Every change reaches the file as it is made - as an instruction, or as text worked out
    /// from text - so the file says what the document does, short of what the person looking
    /// has set, which it never holds. The page used to send the document it holds to be
    /// serialized instead, and every node had to carry where it came from in the text for
    /// that, which was most of what every open answered. Null only without a file.
    async textToWorkFrom() {
        const held = await this.textInHand()
        if (typeof held === 'string') return held
        if (!this.currentFile) return null
        const text = await this.ask('load_overseer_file', { path: this.currentFile })
        if (typeof text !== 'string') return null
        this._currentText = text
        this._textVersion = null
        return text
    }

    /// Whether the parser passed over text of the open document it could not read - see
    /// `drawInheritError`. Said in the status line too, which would otherwise call such a
    /// document saved and well.
    hasUnreadText() {
        const walk = (nodes) => Array.isArray(nodes) && nodes.some((node) =>
            (node.parameters && node.parameters._parse_error !== undefined) || walk(node.children))
        return walk(this.currentDocument)
    }
}
