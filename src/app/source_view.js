// The source editor under the document.

export class SourceViewMethods {
    /// What the viewer may do with the open document's text: `"edit"`, `"read"`, or null. A
    /// browser is told by the server - the text accesses, not editing in the page; on the desktop
    /// the person owns the disk, and any file they opened is theirs.
    sourceAccess() {
        if (!this.currentFile) return null
        const account = this.account
        if (account && account.inBrowser) return account.source || null
        return 'edit'
    }

    /// Open the source editor under the document, or close it; `open` says which, else it turns.
    /// See `source_editor.js`, loaded the first time it opens.
    async toggleSource(open) {
        const editor = this._sourceEditor
        const shown = !!(editor && editor.isOpen())
        const want = open === undefined || open === null ? !shown : !!open
        if (!want) {
            if (editor) editor.close()
            return
        }
        const access = this.sourceAccess()
        if (!access) {
            this.setStatus('The source of this document is not yours to read', '', 'warning')
            return
        }
        if (!this._sourceEditor) {
            const { SourceEditor } = await import('../source_editor.js')
            this._sourceEditor = this._sourceEditor || new SourceEditor(this, access)
        }
        this._sourceEditor.allow(access)
        await this._sourceEditor.open()
    }

    /// The file is now `version`: the source editor, if open, reads it again or says it moved on.
    fileMovedForTheSource(version) {
        const editor = this._sourceEditor
        if (editor && editor.isOpen()) editor.fileIs(version)
    }
}
