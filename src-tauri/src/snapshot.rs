//! What a node was read from: the stretches of the document's text that make it up, so that the
//! writer can give the text back as it was.
//!
//! Every node a document writes has one, so its size is paid once per written node: a catalogue of
//! 10,000 foods holds about 70,000. Each piece of it - the node's whole text, its trivia, the
//! tokens of its header, the indent it was written at - is a stretch of the document's text, so a
//! snapshot holds the one shared copy of that text and a pair of offsets for each piece. Nothing
//! of a parsed node's snapshot is allocated for it alone. What a snapshot is given rather than
//! read - the trivia of a template's copy with its comments taken out, the indent and newline of a
//! node made at run time - goes in a small text of its own.

use crate::types::{SnapshotOrigin, SyntheticSnapshotKind};
use std::sync::Arc;

/// A document this long or longer has no snapshots: its offsets would not fit a piece. The writer
/// then writes its nodes in their canonical form.
pub const LONGEST_DOCUMENT: usize = (Piece::OWN as usize) - 1;

/// Where a stretch lies: in the document's text, or - with `OWN` set on both ends - in the
/// snapshot's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Piece {
    start: u32,
    end: u32,
}

impl Piece {
    /// Not there at all, which is not the same as there and empty.
    const NONE: Piece = Piece { start: u32::MAX, end: u32::MAX };
    const OWN: u32 = 1 << 31;
    const ZERO: Piece = Piece { start: 0, end: 0 };

    fn at((start, end): (usize, usize)) -> Piece {
        let clamp = |at: usize| at.min(LONGEST_DOCUMENT) as u32;
        Piece { start: clamp(start), end: clamp(end) }
    }

    fn maybe(span: Option<(usize, usize)>) -> Piece {
        span.map_or(Piece::NONE, Piece::at)
    }

    fn get(self) -> Option<(usize, usize)> {
        (self != Piece::NONE).then_some((self.start as usize, self.end as usize))
    }
}

const TEMPLATE: usize = 0;
const TYPE_TOKEN: usize = 1;
const NAME: usize = 2;
const PARAMETERS: usize = 3;
const ASSIGNMENT: usize = 4;
const VALUE: usize = 5;
const OPEN: usize = 6;
const CLOSE: usize = 7;
const SLICES: usize = 8;

/// How many pieces a snapshot has, as `pieces` lists them for storing.
pub const PIECES: usize = 11 + SLICES;

/// One token of a node's header or body: where it lies in the document, and its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceSlice<'a> {
    pub span: (usize, usize),
    pub text: &'a str,
}

/// Where each part of a node lies in the document it was parsed from, for `NodeSourceSnapshot::parsed`.
#[derive(Default)]
pub struct ParsedLayout {
    pub span: (usize, usize),
    pub leading_span: Option<(usize, usize)>,
    pub header_span: (usize, usize),
    pub body_span: Option<(usize, usize)>,
    pub trailing_span: Option<(usize, usize)>,
    pub header_trailing: Option<(usize, usize)>,
    pub template: Option<(usize, usize)>,
    pub type_token: Option<(usize, usize)>,
    pub name: Option<(usize, usize)>,
    pub parameters: Option<(usize, usize)>,
    pub assignment_operator: Option<(usize, usize)>,
    pub value: Option<(usize, usize)>,
    pub open: Option<(usize, usize)>,
    pub close: Option<(usize, usize)>,
    pub indent: Option<(usize, usize)>,
    pub newline: Option<(usize, usize)>,
    pub fingerprint: u64,
}

#[derive(Clone)]
pub struct NodeSourceSnapshot {
    /// The document's text, which the pieces without `OWN` are stretches of.
    text: Arc<str>,
    /// What the snapshot was given rather than read.
    own: Option<Arc<str>>,
    span: Piece,
    leading_span: Piece,
    header_span: Piece,
    body_span: Piece,
    trailing_span: Piece,
    full: Piece,
    leading: Piece,
    trailing: Piece,
    header_trailing: Piece,
    slices: [Piece; SLICES],
    indent: Piece,
    newline: Piece,
    pub fingerprint: u64,
    pub origin: SnapshotOrigin,
}

fn no_text() -> Arc<str> {
    static EMPTY: std::sync::OnceLock<Arc<str>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Arc::from("")).clone()
}

impl Default for NodeSourceSnapshot {
    fn default() -> Self {
        NodeSourceSnapshot {
            text: no_text(),
            own: None,
            span: Piece::ZERO,
            leading_span: Piece::NONE,
            header_span: Piece::ZERO,
            body_span: Piece::NONE,
            trailing_span: Piece::NONE,
            full: Piece::NONE,
            leading: Piece::NONE,
            trailing: Piece::NONE,
            header_trailing: Piece::NONE,
            slices: [Piece::NONE; SLICES],
            indent: Piece::NONE,
            newline: Piece::NONE,
            fingerprint: 0,
            origin: SnapshotOrigin::Parsed,
        }
    }
}

/// Trivia with its comment lines removed, and everything else left exactly as it was.
///
/// Only whole comment lines go. The rest is layout: the newline and indent that put a node
/// where it belongs, and - on the trailing side - the indent before a closing brace. A line
/// of pure whitespace looks blank and is not: dropping it as one unindents the brace.
fn without_comments(trivia: &str) -> String {
    trivia
        .split('\n')
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

impl NodeSourceSnapshot {
    /// The snapshot of a node parsed from `text`, with its parts where `layout` says. Its trivia
    /// and its whole text are the stretches its spans name.
    pub fn parsed(text: Arc<str>, layout: ParsedLayout) -> Self {
        let mut slices = [Piece::NONE; SLICES];
        slices[TEMPLATE] = Piece::maybe(layout.template);
        slices[TYPE_TOKEN] = Piece::maybe(layout.type_token);
        slices[NAME] = Piece::maybe(layout.name);
        slices[PARAMETERS] = Piece::maybe(layout.parameters);
        slices[ASSIGNMENT] = Piece::maybe(layout.assignment_operator);
        slices[VALUE] = Piece::maybe(layout.value);
        slices[OPEN] = Piece::maybe(layout.open);
        slices[CLOSE] = Piece::maybe(layout.close);
        NodeSourceSnapshot {
            text,
            own: None,
            span: Piece::at(layout.span),
            leading_span: Piece::maybe(layout.leading_span),
            header_span: Piece::at(layout.header_span),
            body_span: Piece::maybe(layout.body_span),
            trailing_span: Piece::maybe(layout.trailing_span),
            full: Piece::at(layout.span),
            leading: Piece::maybe(layout.leading_span),
            trailing: Piece::maybe(layout.trailing_span),
            header_trailing: Piece::maybe(layout.header_trailing),
            slices,
            indent: Piece::maybe(layout.indent),
            newline: Piece::maybe(layout.newline),
            fingerprint: layout.fingerprint,
            origin: SnapshotOrigin::Parsed,
        }
    }

    /// The text a piece names. One the text does not reach - a node parsed with no source to
    /// view - reads as empty, as its copy of the text used to.
    fn text_of(&self, piece: Piece) -> Option<&str> {
        let (start, end) = piece.get()?;
        let own = Piece::OWN as usize;
        let (text, start, end) = if start & own != 0 {
            (self.own.as_deref().unwrap_or(""), start & !own, end & !own)
        } else {
            (&*self.text, start, end)
        };
        Some(text.get(start..end).unwrap_or(""))
    }

    /// A piece for `text`, added to the snapshot's own.
    fn own_piece(&mut self, text: &str) -> Piece {
        let mut own = self.own.as_deref().unwrap_or("").to_string();
        let start = own.len();
        own.push_str(text);
        let end = own.len();
        self.own = Some(Arc::from(own));
        Piece { start: start as u32 | Piece::OWN, end: end as u32 | Piece::OWN }
    }

    fn slice(&self, at: usize) -> Option<SourceSlice<'_>> {
        let piece = self.slices[at];
        Some(SourceSlice { span: piece.get()?, text: self.text_of(piece)? })
    }

    pub fn span(&self) -> (usize, usize) {
        self.span.get().unwrap_or((0, 0))
    }
    pub fn leading_span(&self) -> Option<(usize, usize)> {
        self.leading_span.get()
    }
    pub fn header_span(&self) -> (usize, usize) {
        self.header_span.get().unwrap_or((0, 0))
    }
    pub fn body_span(&self) -> Option<(usize, usize)> {
        self.body_span.get()
    }
    pub fn trailing_span(&self) -> Option<(usize, usize)> {
        self.trailing_span.get()
    }

    /// The node's whole text, from its first token to the end of its trailing trivia.
    pub fn full_text(&self) -> &str {
        self.text_of(self.full).unwrap_or("")
    }
    pub fn leading_trivia(&self) -> &str {
        self.text_of(self.leading).unwrap_or("")
    }
    pub fn trailing_trivia(&self) -> &str {
        self.text_of(self.trailing).unwrap_or("")
    }
    /// What lies between the header and the body: the space before `=` or `{`.
    pub fn header_trailing(&self) -> &str {
        self.text_of(self.header_trailing).unwrap_or("")
    }

    pub fn template(&self) -> Option<SourceSlice<'_>> {
        self.slice(TEMPLATE)
    }
    pub fn type_token(&self) -> Option<SourceSlice<'_>> {
        self.slice(TYPE_TOKEN)
    }
    pub fn name(&self) -> Option<SourceSlice<'_>> {
        self.slice(NAME)
    }
    pub fn parameters(&self) -> Option<SourceSlice<'_>> {
        self.slice(PARAMETERS)
    }
    pub fn assignment_operator(&self) -> Option<SourceSlice<'_>> {
        self.slice(ASSIGNMENT)
    }
    pub fn value(&self) -> Option<SourceSlice<'_>> {
        self.slice(VALUE)
    }
    /// The `{` of the node's block.
    pub fn open(&self) -> Option<SourceSlice<'_>> {
        self.slice(OPEN)
    }
    /// The `}` of the node's block.
    pub fn close(&self) -> Option<SourceSlice<'_>> {
        self.slice(CLOSE)
    }

    /// The snapshot of a line read as a dash and a plain value, `- intake`, were it read as a dash
    /// and a name. None for any other node, and for a value in quotes, which is only ever a value.
    pub fn with_its_value_for_a_name(&self) -> Option<Self> {
        let value = self.value()?;
        let reads_as_a_value = self.type_token().is_some_and(|slice| slice.text == "-")
            && self.name().is_none()
            && self.assignment_operator().is_none()
            && self.open().is_none();
        if !reads_as_a_value || value.text.starts_with('"') {
            return None;
        }
        let mut named = self.clone();
        named.slices[NAME] = self.slices[VALUE];
        named.slices[VALUE] = Piece::NONE;
        named.header_span.end = self.slices[VALUE].end;
        named.body_span = Piece::NONE;
        named.header_trailing = Piece::NONE;
        Some(named)
    }

    pub fn indent_unit(&self) -> Option<&str> {
        self.text_of(self.indent)
    }
    pub fn newline(&self) -> Option<&str> {
        self.text_of(self.newline)
    }

    pub fn set_indent_unit(&mut self, indent: Option<&str>) {
        self.indent = match indent {
            Some(indent) => self.own_piece(indent),
            None => Piece::NONE,
        };
    }
    pub fn set_newline(&mut self, newline: Option<&str>) {
        self.newline = match newline {
            Some(newline) => self.own_piece(newline),
            None => Piece::NONE,
        };
    }

    /// The texts the snapshot is a view into: the document's, and its own if it has one - for
    /// counting and storing what many snapshots share once.
    pub fn backing(&self) -> (&Arc<str>, Option<&Arc<str>>) {
        (&self.text, self.own.as_ref())
    }

    /// The snapshot's pieces as offsets, for storing beside its texts and `from_pieces`.
    pub(crate) fn pieces(&self) -> [(u32, u32); PIECES] {
        let mut all = [(0, 0); PIECES];
        let every = [
            self.span,
            self.leading_span,
            self.header_span,
            self.body_span,
            self.trailing_span,
            self.full,
            self.leading,
            self.trailing,
            self.header_trailing,
            self.indent,
            self.newline,
        ];
        for (slot, piece) in all.iter_mut().zip(every.iter().chain(self.slices.iter())) {
            *slot = (piece.start, piece.end);
        }
        all
    }

    pub(crate) fn from_pieces(
        text: Arc<str>,
        own: Option<Arc<str>>,
        pieces: [(u32, u32); PIECES],
        fingerprint: u64,
        origin: SnapshotOrigin,
    ) -> Self {
        let p = |at: usize| Piece { start: pieces[at].0, end: pieces[at].1 };
        let mut slices = [Piece::NONE; SLICES];
        for (at, slice) in slices.iter_mut().enumerate() {
            *slice = p(11 + at);
        }
        NodeSourceSnapshot {
            text,
            own,
            span: p(0),
            leading_span: p(1),
            header_span: p(2),
            body_span: p(3),
            trailing_span: p(4),
            full: p(5),
            leading: p(6),
            trailing: p(7),
            header_trailing: p(8),
            indent: p(9),
            slices,
            newline: p(10),
            fingerprint,
            origin,
        }
    }

    pub fn synthetic_from_template(template: &NodeSourceSnapshot) -> Self {
        let mut snapshot = template.clone();
        snapshot.span = Piece::ZERO;
        snapshot.leading_span = Piece::NONE;
        snapshot.header_span = Piece::ZERO;
        if snapshot.body_span != Piece::NONE {
            snapshot.body_span = Piece::ZERO;
        }
        snapshot.trailing_span = Piece::NONE;
        snapshot.indent = Piece::NONE;
        // A comment above a template explains the template. It is not part of what the
        // template makes: carried along, every entry added to a list arrived with a
        // copy, so a catalogue of forty foods held forty copies of the same remark
        // about where the defaults live.
        //
        // Only the comments go. The rest of the trivia is layout - the newline and
        // indent that put the node where it belongs, and on the trailing side the
        // indent before a closing brace - and dropping that reflows the document.
        // Nor does text above it that could not be read, of which the last line's indent is kept.
        let mut leading = without_comments(snapshot.leading_trivia());
        if !leading.trim().is_empty() {
            let layout = leading.len() - leading.trim_end().len();
            leading = leading[leading.len() - layout..].to_string();
        }
        if leading != snapshot.leading_trivia() {
            snapshot.leading = snapshot.own_piece(&leading);
        }
        let trailing = without_comments(snapshot.trailing_trivia());
        if trailing != snapshot.trailing_trivia() {
            snapshot.trailing = snapshot.own_piece(&trailing);
        }
        snapshot.origin = SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone);
        snapshot
    }

    /// What a node made from a template carries: the template's snapshot as `synthetic_from_template`
    /// makes it, one copy shared by every node made from the same one.
    ///
    /// Each of a list's entries used to get a copy of its own, text and all, so a template with
    /// forty entries held its text forty-one times. The copy is a function of the template's
    /// snapshot alone, so it is made once per snapshot and handed out after - remembered by the
    /// snapshot it came from, weakly, so a template that has gone cannot be mistaken for a new one
    /// that happens to sit where it did. A copy of a copy is the copy: making one again changes
    /// nothing.
    pub fn template_clone_of(template: &Arc<Self>) -> Arc<Self> {
        if matches!(template.origin, SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone)) {
            return template.clone();
        }
        type Made = (std::sync::Weak<NodeSourceSnapshot>, Arc<NodeSourceSnapshot>);
        thread_local! {
            static MADE: std::cell::RefCell<std::collections::HashMap<usize, Made>> =
                std::cell::RefCell::new(std::collections::HashMap::new());
        }
        let key = Arc::as_ptr(template) as usize;
        MADE.with(|made| {
            let mut made = made.borrow_mut();
            if let Some((source, copy)) = made.get(&key) {
                if source.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, template)) {
                    return copy.clone();
                }
            }
            // Kept from growing without bound: what was made from templates since dropped goes.
            if made.len() > 4096 {
                made.retain(|_, (source, _)| source.strong_count() > 0);
            }
            let copy = Arc::new(Self::synthetic_from_template(template));
            made.insert(key, (Arc::downgrade(template), copy.clone()));
            copy
        })
    }

    pub fn synthetic_with_style(indent_unit: Option<&str>, newline: Option<&str>) -> Self {
        let mut snapshot = NodeSourceSnapshot::default();
        snapshot.set_indent_unit(indent_unit);
        snapshot.set_newline(newline);
        snapshot.origin = SnapshotOrigin::Synthetic(SyntheticSnapshotKind::RuntimeConstructed);
        snapshot
    }

    /// A style-only snapshot, one shared by every node made with the same indent and newline.
    ///
    /// Everything a list makes at run time carries one, and they differ only by those two, of
    /// which a document has one or two of each. Whoever changes one takes a copy of its own first.
    pub fn shared_with_style(indent_unit: Option<&str>, newline: Option<&str>) -> Arc<Self> {
        type Style = (Option<String>, Option<String>);
        thread_local! {
            static MADE: std::cell::RefCell<std::collections::HashMap<Style, Arc<NodeSourceSnapshot>>> =
                std::cell::RefCell::new(std::collections::HashMap::new());
        }
        MADE.with(|made| {
            let mut made = made.borrow_mut();
            let key = (indent_unit.map(str::to_string), newline.map(str::to_string));
            if let Some(shared) = made.get(&key) {
                return shared.clone();
            }
            if made.len() > 64 {
                made.clear();
            }
            let shared = Arc::new(Self::synthetic_with_style(indent_unit, newline));
            made.insert(key, shared.clone());
            shared
        })
    }
}

impl PartialEq for NodeSourceSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.span() == other.span()
            && self.leading_span() == other.leading_span()
            && self.header_span() == other.header_span()
            && self.body_span() == other.body_span()
            && self.trailing_span() == other.trailing_span()
            && self.full_text() == other.full_text()
            && self.leading_trivia() == other.leading_trivia()
            && self.trailing_trivia() == other.trailing_trivia()
            && self.header_trailing() == other.header_trailing()
            && (0..SLICES).all(|at| self.slice(at) == other.slice(at))
            && self.indent_unit() == other.indent_unit()
            && self.newline() == other.newline()
            && self.fingerprint == other.fingerprint
            && self.origin == other.origin
    }
}

impl std::fmt::Debug for NodeSourceSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeSourceSnapshot")
            .field("span", &self.span())
            .field("leading_span", &self.leading_span())
            .field("header_span", &self.header_span())
            .field("body_span", &self.body_span())
            .field("trailing_span", &self.trailing_span())
            .field("full_text", &self.full_text())
            .field("leading_trivia", &self.leading_trivia())
            .field("header_trailing", &self.header_trailing())
            .field("parameters", &self.parameters())
            .field("value", &self.value())
            .field("trailing_trivia", &self.trailing_trivia())
            .field("indent_unit", &self.indent_unit())
            .field("newline", &self.newline())
            .field("fingerprint", &self.fingerprint)
            .field("origin", &self.origin)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every node a document writes has one, so this is paid once per written node.
    #[test]
    fn a_snapshot_is_at_most_200_bytes() {
        assert!(std::mem::size_of::<NodeSourceSnapshot>() <= 200, "{}", std::mem::size_of::<NodeSourceSnapshot>());
    }

    #[test]
    fn a_parsed_snapshot_reads_its_pieces_from_the_documents_text() {
        let text: Arc<str> = Arc::from("\n    - calories = 123\n");
        let snapshot = NodeSourceSnapshot::parsed(
            text.clone(),
            ParsedLayout {
                span: (5, 21),
                leading_span: Some((0, 5)),
                header_span: (5, 15),
                type_token: Some((5, 6)),
                name: Some((7, 15)),
                assignment_operator: Some((16, 17)),
                value: Some((18, 21)),
                indent: Some((1, 5)),
                newline: Some((0, 1)),
                ..Default::default()
            },
        );
        assert_eq!(snapshot.full_text(), "- calories = 123");
        assert_eq!(snapshot.leading_trivia(), "\n    ");
        assert_eq!(snapshot.value(), Some(SourceSlice { span: (18, 21), text: "123" }));
        assert_eq!(snapshot.indent_unit(), Some("    "));
        assert_eq!(snapshot.newline(), Some("\n"));
        assert_eq!(snapshot.parameters(), None);
        assert!(snapshot.backing().1.is_none());
        assert!(Arc::ptr_eq(snapshot.backing().0, &text));
    }

    #[test]
    fn what_a_snapshot_is_given_is_its_own_and_an_empty_indent_is_still_one() {
        let mut snapshot = NodeSourceSnapshot::synthetic_with_style(Some(""), Some("\r\n"));
        assert_eq!(snapshot.indent_unit(), Some(""));
        assert_eq!(snapshot.newline(), Some("\r\n"));
        snapshot.set_indent_unit(Some("\t"));
        assert_eq!(snapshot.indent_unit(), Some("\t"));
        assert_eq!(snapshot.newline(), Some("\r\n"));
        snapshot.set_newline(None);
        assert_eq!(snapshot.newline(), None);
        assert_eq!(snapshot.full_text(), "");
        assert_eq!(snapshot.span(), (0, 0));
    }

    #[test]
    fn a_templates_copy_drops_only_the_comment_lines_of_its_trivia() {
        let text: Arc<str> = Arc::from("\n    // about it\n    int a = 1\n");
        let template = NodeSourceSnapshot::parsed(
            text,
            ParsedLayout {
                span: (21, 30),
                leading_span: Some((0, 21)),
                header_span: (21, 26),
                body_span: Some((27, 30)),
                ..Default::default()
            },
        );
        let copy = NodeSourceSnapshot::synthetic_from_template(&template);
        assert_eq!(copy.leading_trivia(), "\n    ");
        assert_eq!(copy.full_text(), "int a = 1");
        assert_eq!(copy.span(), (0, 0));
        assert_eq!(copy.body_span(), Some((0, 0)));
        assert_eq!(copy.leading_span(), None);
    }

    #[test]
    fn a_snapshot_stored_as_pieces_comes_back_the_same() {
        let mut snapshot = NodeSourceSnapshot::parsed(
            Arc::from("  a {\n  }\n"),
            ParsedLayout {
                span: (2, 9),
                leading_span: Some((0, 2)),
                header_span: (2, 3),
                body_span: Some((4, 9)),
                trailing_span: Some((9, 10)),
                name: Some((2, 3)),
                open: Some((4, 5)),
                close: Some((8, 9)),
                header_trailing: Some((3, 4)),
                fingerprint: 7,
                ..Default::default()
            },
        );
        snapshot.set_indent_unit(Some("  "));
        let (text, own) = snapshot.backing();
        let back = NodeSourceSnapshot::from_pieces(
            text.clone(),
            own.cloned(),
            snapshot.pieces(),
            snapshot.fingerprint,
            snapshot.origin.clone(),
        );
        assert_eq!(back, snapshot);
        assert_eq!(back.close().map(|s| s.text), Some("}"));
    }
}
