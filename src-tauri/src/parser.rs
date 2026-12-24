use crate::numbers;
use crate::source_registry::SourceRegistry;
use crate::types::{
    BorderStyle, Color, CssSize, NodeSourceSnapshot, OverseerNode, OverseerValue,
};
use crate::snapshot::ParsedLayout;
use nom::{
    branch::alt,
    bytes::complete::{tag, take_until, take_while1},
    character::complete::{alpha1, alphanumeric1, char, multispace0, multispace1},
    combinator::{map, map_opt, opt, recognize},
    multi::{many0, separated_list0},
    sequence::{delimited, pair, preceded, tuple},
    IResult,
};

// Debug logging macro for parser
macro_rules! debug_parser {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug-parser")]
        println!($($arg)*);
    };
}
use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::Hasher;
use twox_hash::XxHash64;

#[derive(Clone, Copy, Debug)]
struct ParserInputContext {
    base_ptr: usize,
    len: usize,
}

thread_local! {
    static PARSER_CONTEXT_STACK: RefCell<Vec<ParserInputContext>> = const { RefCell::new(Vec::new()) };
    /// The text being parsed, shared by every snapshot taken from it - see `snapshot`.
    static PARSER_SOURCE_STACK: RefCell<Vec<std::sync::Arc<str>>> = const { RefCell::new(Vec::new()) };
}

/// What one parse has learnt of its text that would otherwise be found out again at every place it
/// matters: a text with much in it that never closes took time that doubled with each `{`.
#[derive(Default)]
struct Learnt {
    /// Where each `{` stands that no `}` closes. The node it follows is read again without it, and
    /// then the text after it, which holds the rest of them.
    open_blocks: HashSet<usize>,
    /// The same of each `(` that no `)` closes, of those looked at as part of a formula.
    open_brackets: HashSet<usize>,
    /// From where on there is no `*/`.
    no_comment_closes: Option<usize>,
    /// A block was met that nothing closes, so nothing closes those around it either: read without
    /// it, the text goes on as it did in it, up to the end.
    ran_out: bool,
    /// How many blocks the text being read stands in.
    blocks: usize,
    /// Where text was last said to be passed over, and the number of its line.
    counted: (usize, usize),
}

thread_local! {
    static LEARNT: RefCell<Vec<Learnt>> = const { RefCell::new(Vec::new()) };
}

/// Ask or tell what the parse under way has learnt; None outside one.
fn learnt<R>(with: impl FnOnce(&mut Learnt) -> R) -> Option<R> {
    LEARNT.with(|stack| stack.borrow_mut().last_mut().map(with))
}

#[derive(Debug)]
struct ParsedNode {
    node: OverseerNode,
    snapshot: ParsedNodeSnapshotData,
}

#[derive(Debug)]
struct ParsedNodeSnapshotData {
    template_span: Option<(usize, usize)>,
    type_span: Option<(usize, usize)>,
    name_span: Option<(usize, usize)>,
    params_span: Option<(usize, usize)>,
    header_gap_span: Option<(usize, usize)>,
    value_span: Option<(usize, usize)>,
    assignment_span: Option<(usize, usize)>,
    block_open_span: Option<(usize, usize)>,
    block_close_span: Option<(usize, usize)>,
    header_end_ptr: usize,
    body_start_ptr: usize,
    body_end_ptr: usize,
    trailing_start_ptr: usize,
    trailing_end_ptr: usize,
    trailing_whitespace_bytes: usize,
}

fn count_blank_lines_in_trivia(trivia: &str) -> u8 {
    let mut count: u8 = 0;
    let ends_with_newline = trivia.ends_with('\n');
    let mut iter = trivia.split_terminator('\n').peekable();
    while let Some(segment) = iter.next() {
        let is_last_segment_without_newline = !ends_with_newline && iter.peek().is_none();
        if is_last_segment_without_newline {
            break;
        }
        if segment.trim().is_empty() {
            count = count.saturating_add(1);
        }
    }
    count
}

#[derive(Debug)]
struct ValueAssignmentCapture {
    value: OverseerValue,
    raw_literal: Option<String>,
    assignment_span: (usize, usize),
    value_span: (usize, usize),
}

#[derive(Debug)]
struct DirectValueCapture {
    value: OverseerValue,
    span: (usize, usize),
}

#[derive(Debug)]
struct BlockCapture {
    children: Vec<OverseerNode>,
    open_span: (usize, usize),
    close_span: (usize, usize),
    /// What was passed over with nothing read after it, said on the node the block is the body of.
    unread: Vec<String>,
    /// It stands inside too many others, and nothing in it was read.
    too_deep: bool,
}

enum BodyKind {
    None,
    ValueAssignment(ValueAssignmentCapture),
    DirectValue(DirectValueCapture),
    Block(BlockCapture),
    /// A value and then a body: `int done (...) = 0 { on change { ... } }`.
    ///
    /// These were exclusive, so a body written after a value was not read as this node's at
    /// all - it became the next sibling, and the brace that closed it closed the enclosing
    /// block early. Which meant a field could have a handler or a value and not both, and so
    /// no field could react to being edited: `tracker_v2.os` records that as the reason it
    /// cannot clear the counterpart of an amount, and a project item could not stamp when its
    /// progress last moved.
    ValueThenBlock(ValueAssignmentCapture, BlockCapture),
}

struct ParserContextGuard;

impl ParserContextGuard {
    fn push(input: &str) -> Self {
        let ctx = ParserInputContext {
            base_ptr: input.as_ptr() as usize,
            len: input.len(),
        };
        PARSER_CONTEXT_STACK.with(|stack| stack.borrow_mut().push(ctx));
        PARSER_SOURCE_STACK.with(|stack| stack.borrow_mut().push(std::sync::Arc::from(input)));
        LEARNT.with(|stack| stack.borrow_mut().push(Learnt::default()));
        ParserContextGuard
    }
}

impl Drop for ParserContextGuard {
    fn drop(&mut self) {
        PARSER_CONTEXT_STACK.with(|stack| {
            let mut stack = stack.borrow_mut();
            stack.pop();
        });
        PARSER_SOURCE_STACK.with(|stack| {
            stack.borrow_mut().pop();
        });
        LEARNT.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

fn current_parser_context() -> Option<ParserInputContext> {
    PARSER_CONTEXT_STACK.with(|stack| stack.borrow().last().copied())
}

pub use crate::marks::PARSE_ERROR;

/// What to say about text the parser could not read and passed over, starting at `ptr`.
///
/// The parser recovers rather than failing, so that one stray line does not lose the rest of a
/// document, and the text it passes over stays in the file. It used to pass over it without a
/// word: a document with an unterminated string and an unclosed brace opened as a few empty
/// fields, and nothing said why. What this says is left in `PARSE_ERROR` on the node nearest
/// the text, where the page draws it.
fn unread_at(ptr: usize) -> Option<(usize, String)> {
    let ctx = current_parser_context()?;
    let source = PARSER_SOURCE_STACK.with(|stack| stack.borrow().last().cloned())?;
    if source.len() != ctx.len || ptr < ctx.base_ptr || ptr >= ctx.base_ptr + ctx.len {
        return None;
    }
    let offset = ptr - ctx.base_ptr;
    if !source.is_char_boundary(offset) {
        return None;
    }
    let line_start = source[..offset].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = source[offset..].find('\n').map(|i| offset + i).unwrap_or(source.len());
    // Counted on from the last place asked about, or a text with much to say is counted through
    // from its start for each line of it.
    let number = learnt(|l| {
        let (at, number) = if l.counted.0 <= offset { l.counted } else { (0, 0) };
        l.counted = (offset, number + source[at..offset].matches('\n').count());
        l.counted.1
    })
    .unwrap_or_else(|| source[..offset].matches('\n').count())
        + 1;
    let line = source[line_start..line_end].trim();
    let shown: String = if line.chars().count() > 80 {
        line.chars().take(80).chain("...".chars()).collect()
    } else {
        line.to_string()
    };
    let why = if source[offset..].starts_with('{') {
        format!("The {{ on line {number} is never closed")
    } else if line.matches('"').count() % 2 == 1 {
        format!("The text on line {number} has no closing quote: {shown}")
    } else {
        format!("Could not read line {number}: {shown}")
    };
    Some((number, why))
}

/// Whether nothing but spaces stands between `from` and `to` on one line.
fn on_one_line(from: usize, to: usize) -> bool {
    let Some(ctx) = current_parser_context() else { return false };
    if from > to || from < ctx.base_ptr || to > ctx.base_ptr + ctx.len {
        return false;
    }
    let Some(source) = current_source(ctx) else { return false };
    source.get(from - ctx.base_ptr..to - ctx.base_ptr).is_some_and(|between| !between.contains('\n'))
}

fn say_unread(node: &mut OverseerNode, why: String) {
    let said = match node.parameters.get(PARSE_ERROR) {
        Some(OverseerValue::String(before)) => format!("{before}\n{why}"),
        _ => why,
    };
    node.parameters.insert(PARSE_ERROR.to_string(), OverseerValue::String(said));
}

/// Passages passed over among one run of siblings, said on the nearest of them: the one each
/// follows on its own line, else the next one, else - with no next - whoever holds them.
#[derive(Default)]
struct Unread {
    /// Where the last sibling's own text ended, and that it is the last in `nodes`.
    last_end: Option<usize>,
    waiting: Vec<String>,
    /// Lines already said: a line can be passed over in two places, on either side of a block.
    said: HashSet<usize>,
    /// Where each line with text passed over starts in the document.
    lines: HashSet<usize>,
    /// Where text was last passed over, so that a long line is not searched back through for its
    /// start at every place on it.
    noted: usize,
}

/// Where the line `offset` stands on starts.
fn line_start(source: &str, offset: usize) -> usize {
    source.get(..offset).and_then(|before| before.rfind('\n')).map_or(0, |i| i + 1)
}

impl Unread {
    fn passed_over(&mut self, nodes: &mut [OverseerNode], ptr: usize, with_a_block: bool) {
        let Some((line, mut why)) = unread_at(ptr) else { return };
        if !self.said.insert(line) {
            return;
        }
        if with_a_block {
            why.push_str(" - and nothing in the block it opens is read");
        }
        match (self.last_end, nodes.last_mut()) {
            (Some(end), Some(last)) if on_one_line(end, ptr) => say_unread(last, why),
            _ => self.waiting.push(why),
        }
    }

    fn read(&mut self, node: &mut OverseerNode, end: usize) {
        if !self.waiting.is_empty() {
            say_unread(node, std::mem::take(&mut self.waiting).join("\n"));
        }
        self.last_end = Some(end);
    }

    /// Note the line `ptr` stands on as one with text passed over.
    fn note_line(&mut self, ptr: usize) {
        let Some(ctx) = current_parser_context() else { return };
        let (Some(offset), Some(source)) = (ptr.checked_sub(ctx.base_ptr), current_source(ctx)) else { return };
        let same_line = !self.lines.is_empty()
            && source.get(self.noted..offset).is_some_and(|between| !between.contains('\n'));
        self.noted = offset;
        if same_line {
            return;
        }
        self.lines.insert(line_start(&source, offset));
    }

    /// Mark the nodes that begin on a line with text passed over. `int broken (from=2026-12-01)`
    /// reads as `int broken` with the rest passed over, and a writer that gives each node a line of
    /// its own would break the line up.
    fn mark_pieces(&self, nodes: &mut [OverseerNode]) {
        if self.lines.is_empty() {
            return;
        }
        // One after another in the text, so what starts a line is looked for back to the one before.
        let (mut at, mut start) = (0, 0);
        for node in nodes {
            let on_such_a_line = node.source_snapshot.as_ref().is_some_and(|snap| {
                let (source, here) = (snap.backing().0, snap.span().0);
                match source.get(at..here).map(|between| between.rfind('\n')) {
                    Some(None) => {}
                    Some(Some(newline)) => start = at + newline + 1,
                    None => start = line_start(source, here),
                }
                at = here;
                self.lines.contains(&start)
            });
            if on_such_a_line {
                node.parameters
                    .insert(crate::marks::PIECE_OF_A_LINE.to_string(), OverseerValue::Boolean(true));
            }
        }
    }
}

/// The text being parsed, if it is the one `ctx` was taken from.
fn current_source(ctx: ParserInputContext) -> Option<std::sync::Arc<str>> {
    PARSER_SOURCE_STACK
        .with(|stack| stack.borrow().last().cloned())
        .filter(|source| source.len() == ctx.len)
}

fn byte_at(ctx: ParserInputContext, at: usize) -> Option<u8> {
    current_source(ctx)?.as_bytes().get(at).copied()
}

fn assign_snapshot(
    node: &mut OverseerNode,
    leading_ptr: usize,
    start_ptr: usize,
    meta: &ParsedNodeSnapshotData,
) {
    let end_ptr = meta.trailing_end_ptr;
    if end_ptr < start_ptr {
        return;
    }
    let Some(ctx) = current_parser_context() else {
        return;
    };
    if ctx.len > crate::snapshot::LONGEST_DOCUMENT {
        return;
    }
    if start_ptr < ctx.base_ptr || end_ptr > ctx.base_ptr + ctx.len {
        return;
    }
    let span_start = start_ptr - ctx.base_ptr;
    let span_end = end_ptr - ctx.base_ptr;
    let leading_start = if leading_ptr < start_ptr {
        leading_ptr - ctx.base_ptr
    } else {
        span_start
    };
    let leading_end = span_start;
    let leading_span = if leading_start < leading_end {
        Some((leading_start, leading_end))
    } else {
        None
    };

    let to_offset = |ptr: usize| -> usize {
        if ptr <= ctx.base_ptr {
            0
        } else {
            (ptr - ctx.base_ptr).min(ctx.len)
        }
    };

    let header_start = span_start;
    let mut header_end = to_offset(meta.header_end_ptr);
    if header_end < header_start {
        header_end = header_start;
    }
    if header_end > span_end {
        header_end = span_end;
    }

    let body_span = if meta.body_end_ptr > meta.body_start_ptr {
        let mut start = to_offset(meta.body_start_ptr);
        let mut end = to_offset(meta.body_end_ptr);
        if start < span_start {
            start = span_start;
        }
        if end > span_end {
            end = span_end;
        }
        if end > start {
            Some((start, end))
        } else {
            None
        }
    } else {
        None
    };

    let trailing_span = if end_ptr > meta.trailing_start_ptr {
        let mut start = to_offset(meta.trailing_start_ptr);
        if start < span_start {
            start = span_start;
        }
        let end = span_end;
        if end > start {
            Some((start, end))
        } else {
            None
        }
    } else {
        None
    };

    let source = current_source(ctx).unwrap_or_else(|| std::sync::Arc::from(""));
    let text_at = |span: Option<(usize, usize)>| -> &str {
        span.and_then(|(start, end)| source.get(start..end)).unwrap_or("")
    };
    let full_text = text_at(Some((span_start, span_end)));
    let leading_trivia = text_at(leading_span);
    // The newline a node is written with, found where it first appears: in its own text, or else
    // in the trivia before it.
    let newline = [(span_start, full_text), (leading_start, leading_trivia)]
        .into_iter()
        .find_map(|(at, text)| {
            text.find("\r\n")
                .map(|i| (at + i, at + i + 2))
                .or_else(|| text.find('\n').map(|i| (at + i, at + i + 1)))
        });
    let indent_at = |at: usize, line: &str| -> Option<(usize, usize)> {
        let length = line.len() - line.trim_start_matches([' ', '\t']).len();
        (length > 0).then_some((at, at + length))
    };
    let indent_from_full_text = full_text.lines().next().and_then(|line| indent_at(span_start, line));
    // A node read in the middle of a line - after `{ ` or after a sibling's `} ` - has no indent
    // of its own: the space before it is not one, and taken for one it set the indent the node,
    // its entries and the whole document were written at to that one space.
    let trivia_start = leading_span.map(|(ls, _)| ls).unwrap_or(span_start);
    let begins_its_line = trivia_start == 0 || byte_at(ctx, trivia_start - 1) == Some(b'\n');
    let indent_from_leading = match leading_trivia.rfind('\n') {
        Some(i) => indent_at(leading_start + i + 1, &leading_trivia[i + 1..]),
        None if begins_its_line => indent_at(leading_start, leading_trivia),
        None => None,
    };
    let indent = indent_from_full_text.or(indent_from_leading);

    let mut hasher = XxHash64::with_seed(0);
    hasher.write(leading_trivia.as_bytes());
    hasher.write(full_text.as_bytes());
    let fingerprint = hasher.finish();

    let span_of = |span: Option<(usize, usize)>| -> Option<(usize, usize)> {
        let (s_ptr, e_ptr) = span?;
        if e_ptr <= s_ptr {
            return None;
        }
        let start = to_offset(s_ptr);
        let end = to_offset(e_ptr);
        (end > start).then_some((start, end))
    };

    let snapshot = NodeSourceSnapshot::parsed(
        source.clone(),
        ParsedLayout {
            span: (span_start, span_end),
            leading_span,
            header_span: (header_start, header_end),
            body_span,
            trailing_span,
            header_trailing: span_of(meta.header_gap_span),
            template: span_of(meta.template_span),
            type_token: span_of(meta.type_span),
            name: span_of(meta.name_span),
            parameters: span_of(meta.params_span),
            assignment_operator: span_of(meta.assignment_span),
            value: span_of(meta.value_span),
            open: span_of(meta.block_open_span),
            close: span_of(meta.block_close_span),
            indent,
            newline,
            fingerprint,
        },
    );
    // One copy, held by the node and the registry alike - see `OverseerNode::source_snapshot`.
    let (id, snapshot) = SourceRegistry::register(std::sync::Arc::new(snapshot));
    node.set_source_id(Some(id));
    node.source_snapshot = Some(snapshot);
    node.set_source_fingerprint(Some(fingerprint));
}

fn finalize_parsed_node(
    mut parsed: ParsedNode,
    leading_ptr: usize,
    start_ptr: usize,
) -> OverseerNode {
    assign_snapshot(&mut parsed.node, leading_ptr, start_ptr, &parsed.snapshot);
    parsed.node
}

/// Parse the entire document (top-level nodes)
pub fn parse_document(input: &str) -> IResult<&str, Vec<OverseerNode>> {
    let _ctx_guard = ParserContextGuard::push(input);
    #[cfg(test)]
    let _registry_guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
    // Snapshots from this parse belong to this document alone. Previously this cleared the
    // whole registry, which destroyed the snapshots of any other document still live - most
    // visibly the host document whose mount triggered this very parse.
    let _scope_guard = SourceRegistry::begin_document(input);
    // Loop similar to previous many0(parse_node) but augmented to capture the count of
    // contiguous blank (whitespace-only) lines immediately preceding each parsed node.
    // We continue to ignore comment lines for blank-line counting so that stylistic
    // vertical spacing authored purely with empty lines is preserved while comments are
    // replayed directly from stored trivia during serialization.
    let mut nodes: Vec<OverseerNode> = Vec::new();
    let mut cur = input;
    // Where the last node's own text ended. All from there to the next node is what is written in
    // front of that one, and all after the last node is how the document ends: blank lines,
    // comments, and lines that could not be read.
    let mut last_node_end = input.as_ptr() as usize;
    let mut unread = Unread::default();
    loop {
        // Skip EOF / pure whitespace remainder
        if cur.trim().is_empty() {
            break;
        }

        let (after_comments, _) = match skip_comments_and_whitespace(cur) {
            Ok(t) => t,
            Err(_) => (cur, ()),
        };
        // Nothing but comments left. Going on by a line would read what is inside them.
        if after_comments.is_empty() {
            cur = after_comments;
            break;
        }
        // Attempt parse at after_comments
        let node = parse_node_with_meta(after_comments);
        learnt(|l| l.ran_out = false);
        match node {
            Ok((rest, parsed)) => {
                let own_end = parsed.snapshot.trailing_start_ptr;
                let node_start_ptr = after_comments.as_ptr() as usize;
                let mut node = finalize_parsed_node(parsed, last_node_end, node_start_ptr);
                unread.read(&mut node, own_end);
                last_node_end = own_end;
                let mut leading_trivia_blanks = node
                    .source_snapshot
                    .as_ref()
                    .map(|snap| count_blank_lines_in_trivia(snap.leading_trivia()))
                    .unwrap_or(0);
                if let Some(snap) = node.source_snapshot.as_ref() {
                    let trimmed_start = snap
                        .leading_trivia()
                        .trim_start_matches(['\r', '\n']);
                    if trimmed_start.trim_start().starts_with("//") && leading_trivia_blanks > 0 {
                        leading_trivia_blanks = leading_trivia_blanks.saturating_sub(1);
                    }
                }
                node.leading_blank_lines = leading_trivia_blanks;
                nodes.push(node);
                cur = rest;
            }
            Err(_) => {
                let at = after_comments.as_ptr() as usize;
                if !after_comments.trim().is_empty() {
                    unread.passed_over(&mut nodes, at, false);
                    unread.note_line(at);
                }
                // On by a line, from after the comments: a line on from before them may be inside one,
                // whose words would be read as nodes.
                if let Some(pos) = after_comments.find('\n') {
                    cur = &after_comments[pos + 1..];
                } else {
                    break;
                }
            }
        }
    }
    SourceRegistry::set_document_trailing(&input[last_node_end - input.as_ptr() as usize..]);
    unread.mark_pieces(&mut nodes);
    // Nothing read after it: said on what came before. A document of which nothing at all could
    // be read has nowhere to say it, and opens empty.
    if let Some(last) = nodes.last_mut() {
        if !unread.waiting.is_empty() {
            say_unread(last, unread.waiting.join("\n"));
        }
    }
    // Post-parse enhancement: heuristic pass to improve authored_dash detection for nested dash override lines.
    // Rationale: The original source may contain blocks like:
    //   div per_item {\n        - calories = 410\n        - weight = 300\n   }
    // Parser already marks nodes whose explicit type token was '-' (list items / anonymous blocks) as authored_dash.
    // However, value override lines inside template/list instance override sections that were authored with dash syntax
    // but later resolved/serialized differently (e.g., due to template inference) might lose dash provenance if their
    // node_type was inferred rather than a raw '-'. To preserve round-trip textual fidelity we attempt to detect
    // additional candidates: nodes that (a) have only a 'value' parameter (plus internal markers), (b) no children,
    // (c) siblings in the same block include at least one already dash-authored node, and (d) the parent itself is
    // not a plain list body (where '-' would denote list items instead). We then mark them authored_dash=true so the
    // serializer can consider concise emission when other gates pass.
    fn enhance_authored_dash(nodes: &mut [OverseerNode]) {
        for n in nodes.iter_mut() {
            // Recurse first so child context is available
            if !n.children.is_empty() {
                enhance_authored_dash(&mut n.children);
            }
            // Nothing special at this node level beyond recursion; heuristic operates at each block among siblings
            if !n.children.is_empty() {
                continue;
            }
        }
        // Second pass per sibling group: we need sibling context, so operate on the slice passed in.
        let mut any_dash = false;
        for c in nodes.iter() {
            if c.authored_dash {
                any_dash = true;
                break;
            }
        }
        if any_dash {
            for c in nodes.iter_mut() {
                // A `+` element keeps its own token: it was not written with a dash.
                if c.authored_dash || c.authored_plus {
                    continue;
                }
                if !c.children.is_empty() {
                    continue;
                }
                // Count non-internal, non-value params
                let mut extra_params = 0usize;
                for (k, _v) in c.parameters.iter() {
                    let ks = k.as_str();
                    if ks == "value" {
                        continue;
                    }
                    if ks.starts_with('_') {
                        continue;
                    }
                    extra_params += 1;
                    if extra_params > 0 {
                        break;
                    }
                }
                if extra_params == 0 && c.parameters.contains_key("value") {
                    // Candidate simple value override lacking explicit dash token; mark it to allow concise emission later
                    c.authored_dash = true;
                }
            }
        }
    }
    enhance_authored_dash(&mut nodes);
    Ok((cur, nodes))
}

/// Skip comments and whitespace
fn skip_comments_and_whitespace(input: &str) -> IResult<&str, ()> {
    map(
        many0(alt((
            skip_single_line_comment,
            skip_multi_line_comment,
            skip_whitespace,
        ))),
        |_| (),
    )(input)
}

/// Skip single line comment // comment
fn skip_single_line_comment(input: &str) -> IResult<&str, ()> {
    use nom::bytes::complete::take_till;
    // `take_till` rather than `is_not`, because `is_not` demands at least one character and
    // so rejects a bare `//` used as a separator line. Rejecting it did not merely skip the
    // line: the failure propagated out of `skip_comments_and_whitespace`, nom backtracked,
    // and the surrounding comment text was handed to the node parser, which turned it into
    // one node per word. Those nodes are invisible in the source but real in the document.
    map(preceded(tag("//"), take_till(|c| c == '\r' || c == '\n')), |_| ())(input)
}

/// Skip multi-line comment /* comment */
fn skip_multi_line_comment(input: &str) -> IResult<&str, ()> {
    let (inside, _) = tag("/*")(input)?;
    let at = inside.as_ptr() as usize;
    if learnt(|l| l.no_comment_closes.is_some_and(|from| from <= at)) != Some(true) {
        if let Some(end) = inside.find("*/") {
            return Ok((&inside[end + 2..], ()));
        }
        learnt(|l| l.no_comment_closes = Some(at));
    }
    Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::TakeUntil)))
}

/// Skip whitespace
fn skip_whitespace(input: &str) -> IResult<&str, ()> {
    map(multispace1, |_| ())(input)
}

/// Parse a single node
fn parse_node_with_meta(input: &str) -> IResult<&str, ParsedNode> {
    // Only skip lines that start with '=' and are not part of a value assignment after a type or identifier
    let trimmed = input.trim_start();
    if trimmed.starts_with('=') {
        debug_parser!(
            "[PARSER] Skipping invalid node start: {}",
            trimmed.chars().take(40).collect::<String>()
        );
        return Err(nom::Err::Failure(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Tag,
        )));
    }
    // Debug: print the input being parsed (disabled by default)
    debug_parser!(
        "[PARSER] input: {}",
        input.chars().take(80).collect::<String>()
    );

    let mut cur = input;
    let mut template_span = None;
    let mut type_span = None;
    let mut name_span = None;
    let mut params_span = None;
    let mut header_gap_span = None;
    let mut value_span = None;
    let mut assignment_span = None;
    let mut block_open_span = None;
    let mut block_close_span = None;

    // Parse template or type token
    let token_start_ptr = cur.as_ptr() as usize;
    // A `+` in the type's place marks an element new to its template instance, put in where it is
    // written rather than matched onto an inherited one: `+ name = 1`, `+int name`, `+div { }`.
    // Alone it infers its type as `-` does; it never combines with `-`, which would ask for a type
    // from a template field that a new element does not have.
    let authored_plus = cur.starts_with('+');
    let plus_inferred = authored_plus && cur[1..].starts_with(|c: char| c.is_whitespace());
    if authored_plus && cur[1..].starts_with('-') {
        return Err(nom::Err::Failure(nom::error::Error::new(
            cur,
            nom::error::ErrorKind::Tag,
        )));
    }
    let typed = if authored_plus { &cur[1..] } else { cur };
    let (next, (template_val_opt, node_type_opt)) = match if plus_inferred {
        Ok((typed, (None, Some("-".to_string()))))
    } else {
        alt((
            map(parse_template_value, |p| (Some(p), None)),
            map(parse_node_type, |t| (None, Some(t.to_string()))),
        ))(typed)
    } {
        Ok(res) => res,
        Err(e) => {
            if !cur.trim().is_empty() {
                debug_parser!("[PARSER] Failed to parse node type: {:?}", e);
            }
            return Err(e);
        }
    };
    let mut next = next;
    // `- <Other> { ... }` in a list: the dash is the list's own template, and what follows it in
    // brackets is stacked on that before the entry's block. Only before a block or parameters -
    // a dash with a bracketed name and nothing after it is an entry whose value is that name.
    let mut stacked_on_the_dash: Option<String> = None;
    if node_type_opt.as_deref() == Some("-") && !authored_plus {
        if let Ok((after_gap, _)) = nom::character::complete::space0::<&str, nom::error::Error<&str>>(next) {
            if let Ok((after_stack, OverseerValue::Template(stack))) = parse_template_value(after_gap) {
                let then = after_stack.trim_start();
                if then.starts_with('{') || then.starts_with('(') {
                    stacked_on_the_dash = Some(stack);
                    next = after_stack;
                }
            }
        }
    }
    let token_end_ptr = next.as_ptr() as usize;
    let mut template_value: Option<OverseerValue> = None;
    let mut node_type_value: Option<String> = None;
    if let Some(template_val) = template_val_opt {
        template_span = Some((token_start_ptr, token_end_ptr));
        template_value = Some(template_val);
    }
    if let Some(node_type_str) = node_type_opt {
        type_span = Some((token_start_ptr, token_end_ptr));
        node_type_value = Some(node_type_str);
    }
    cur = next;
    let (next, _) = multispace0(cur)?;
    // A name stands on the line of its type. Looked for past the end of the line, it was the type
    // of the node below that a word alone took, and a stray word spoilt what came after it.
    let another_node_below = cur[..cur.len() - next.len()].contains('\n')
        && alt((parse_date_name, parse_identifier))(next).is_ok();
    if !another_node_below {
        cur = next;
    }

    // A dash followed by a plain value is a list entry that is that value - see
    // `parse_dash_value_capture`. Looked for before a name, which would otherwise take a number.
    let dash_value = if node_type_value.as_deref() == Some("-") && !another_node_below {
        parse_dash_value_capture(cur).ok()
    } else {
        None
    };

    // Parse optional name
    let name_start_ptr = cur.as_ptr() as usize;
    let (after_name, name_opt) = if dash_value.is_some() || another_node_below {
        (cur, None)
    } else {
        opt(alt((parse_date_name, parse_identifier)))(cur)?
    };
    let mut node_name_value: Option<String> = None;
    cur = after_name;
    if let Some(name_token) = name_opt {
        node_name_value = Some(name_token.to_string());
        let name_end_ptr = cur.as_ptr() as usize;
        name_span = Some((name_start_ptr, name_end_ptr));
    }
    if !another_node_below {
        let (next, _) = multispace0(cur)?;
        cur = next;
    }

    debug_parser!(
        "[PARSER] Before parsing parameters, input: {}",
        cur.chars().take(50).collect::<String>()
    );
    let params_start_ptr = cur.as_ptr() as usize;
    let (after_params, parameters_with_order) = if dash_value.is_some() {
        (cur, None)
    } else {
        opt(parse_parameters)(cur)?
    };
    cur = after_params;
    if parameters_with_order.is_some() {
        let params_end_ptr = cur.as_ptr() as usize;
        params_span = Some((params_start_ptr, params_end_ptr));
    }
    debug_parser!(
        "[PARSER] After parsing parameters, input: {}",
        cur.chars().take(50).collect::<String>()
    );

    let header_end_ptr = cur.as_ptr() as usize;
    let straight_after_the_header = cur;
    let (next, _) = multispace0(cur)?;
    let header_gap_end_ptr = next.as_ptr() as usize;
    if header_gap_end_ptr > header_end_ptr {
        header_gap_span = Some((header_end_ptr, header_gap_end_ptr));
    }
    cur = next;

    // Parse body
    debug_parser!(
        "[PARSER] Before parsing body, input: {}",
        cur.chars().take(50).collect::<String>()
    );
    let body_start_ptr = cur.as_ptr() as usize;
    let body_kind = if another_node_below {
        BodyKind::None
    } else if let Some((after_value, capture)) = dash_value {
        cur = after_value;
        BodyKind::DirectValue(capture)
    } else if let Ok((after_assign, capture)) = parse_value_assignment_capture(cur) {
        cur = after_assign;
        // A body may follow the value. Looked for here rather than left to the caller, which
        // read it as the next sibling and let its closing brace close the block this node is
        // in - the failure that made a field with a handler impossible.
        if let Ok((after_block, block)) = parse_block_capture(cur) {
            cur = after_block;
            BodyKind::ValueThenBlock(capture, block)
        } else {
            BodyKind::ValueAssignment(capture)
        }
    } else if let Ok((after_block, capture)) = parse_block_capture(cur) {
        cur = after_block;
        BodyKind::Block(capture)
    } else if let Ok((after_value, capture)) = parse_direct_value_capture(cur) {
        cur = after_value;
        BodyKind::DirectValue(capture)
    } else {
        BodyKind::None
    };
    // A declaration with no body never had a gap after its header.
    //
    // The whitespace was read as one on the way to looking for a `{`, which is right for
    // `list intake (...) {` - and wrong for `list intake (...)` and nothing, where that
    // whitespace is what separates this declaration from whatever comes next. Kept here it
    // belonged to nobody: not to this node's trailing trivia, and not to the next node's
    // leading trivia, which then began at the first thing it found - so a comment after a
    // bodiless list arrived with no blank lines and no indentation, and was written out hard
    // against the left margin. Only visible when something else in the block stopped it being
    // replayed from the source verbatim, which is why it went unnoticed.
    if matches!(body_kind, BodyKind::None) {
        header_gap_span = None;
        cur = straight_after_the_header;
    }
    let body_end_ptr = cur.as_ptr() as usize;
    let trailing_start_ptr = body_end_ptr;
    debug_parser!(
        "[PARSER] After parsing body, input: {}",
        cur.chars().take(50).collect::<String>()
    );
    let (next, _) = multispace0(cur)?;
    let trailing_end_ptr = next.as_ptr() as usize;
    let consumed_len = cur.len() - next.len();
    let trailing_whitespace_bytes = consumed_len;
    cur = next;

    let mut children: Vec<OverseerNode> = Vec::new();
    let mut raw_value_literal: Option<String> = None;
    let mut value_parameter: Option<OverseerValue> = None;
    let mut unread_in_body: Vec<String> = Vec::new();
    let mut too_deep = false;

    match body_kind {
        BodyKind::ValueAssignment(capture) => {
            assignment_span = Some(capture.assignment_span);
            value_span = Some(capture.value_span);
            raw_value_literal = capture.raw_literal;
            value_parameter = Some(capture.value);
        }
        BodyKind::DirectValue(capture) => {
            value_span = Some(capture.span);
            value_parameter = Some(capture.value);
        }
        BodyKind::Block(capture) => {
            block_open_span = Some(capture.open_span);
            block_close_span = Some(capture.close_span);
            children = capture.children;
            unread_in_body = capture.unread;
            too_deep = capture.too_deep;
        }
        BodyKind::ValueThenBlock(value, block) => {
            assignment_span = Some(value.assignment_span);
            value_span = Some(value.value_span);
            raw_value_literal = value.raw_literal;
            value_parameter = Some(value.value);
            block_open_span = Some(block.open_span);
            block_close_span = Some(block.close_span);
            children = block.children;
            unread_in_body = block.unread;
            too_deep = block.too_deep;
        }
        BodyKind::None => {}
    }

    let template_path = template_value.as_ref().and_then(|val| {
        if let OverseerValue::Template(t) = val {
            Some(t.clone())
        } else {
            None
        }
    });

    let final_node_type = if let Some(nt) = node_type_value.clone() {
        nt
    } else if let Some(t) = &template_path {
        // A template named after a field type is refused by the resolver; until then, and after,
        // its instance is not to be taken for that field, so it stands as a div.
        // Of several, `<Card, Fancy>`, the first is what the node is made from.
        let name = crate::bases::reference(t).name;
        if crate::bases::is_type(&name) {
            "div".to_string()
        } else {
            name
        }
    } else {
        "".to_string()
    };

    // An instance written without a name is a wrapper, as an unnamed div is: it adds no step to
    // any address, and what it holds is named as though it sat in its parent.
    let unnamed_instance = template_path.is_some() && node_name_value.is_none();
    let mut node = OverseerNode::new_with_type(final_node_type.clone(), node_name_value);
    if unnamed_instance {
        node.is_hierarchy_transparent = true;
    }
    node.set_template(template_path);
    if let Some((param_map, order)) = parameters_with_order {
        node.param_order = order.into();
        node.parameters = param_map;
    }
    if let Some(stack) = stacked_on_the_dash {
        node.parameters
            .insert(crate::bases::STACKED.to_string(), OverseerValue::Template(stack));
    }
    node.children = children;
    if !unread_in_body.is_empty() {
        say_unread(&mut node, unread_in_body.join("\n"));
    }
    if too_deep {
        node.parameters.insert(crate::marks::TOO_DEEP.to_string(), OverseerValue::Boolean(true));
    }

    if authored_plus {
        node.authored_plus = true;
    } else if final_node_type == "-" {
        node.authored_dash = true;
    }

    if let Some(val) = value_parameter {
        node.parameters.insert("value".to_string(), val);
    }
    if let Some(raw) = raw_value_literal {
        node.set_raw_value_literal(Some(raw));
    }

    debug_parser!(
        "[PARSER] Parsed node: type='{}', name='{}'",
        node.node_type,
        node.name
    );
    if !node.parameters.is_empty() {
        debug_parser!("[PARSER]   Parameters: {:?}", node.parameters);
    }

    Ok((
        cur,
        ParsedNode {
            node,
            snapshot: ParsedNodeSnapshotData {
                template_span,
                type_span,
                name_span,
                params_span,
                header_gap_span,
                value_span,
                assignment_span,
                block_open_span,
                block_close_span,
                header_end_ptr,
                body_start_ptr,
                body_end_ptr,
                trailing_start_ptr,
                trailing_end_ptr,
                trailing_whitespace_bytes,
            },
        },
    ))
}

#[cfg(test)]
fn parse_node(input: &str) -> IResult<&str, OverseerNode> {
    map(parse_node_with_meta, |parsed| parsed.node)(input)
}

/// Parse a node type, which is an identifier or a hyphen for inference
fn parse_node_type(input: &str) -> IResult<&str, &str> {
    alt((parse_identifier, tag("-")))(input)
}

/// Parse a template path like <../Task>
fn parse_template_value(input: &str) -> IResult<&str, OverseerValue> {
    map(
        delimited(char('<'), take_until(">"), char('>')),
        |s: &str| OverseerValue::Template(s.to_string()),
    )(input)
}

/// Parse node parameters like (param=value, param2=value2) returning (map, order)
fn parse_parameters(input: &str) -> IResult<&str, (crate::types::Params, Vec<crate::types::Name>)> {
    map(
        delimited(
            char('('),
            separated_list0(
                preceded(multispace0, char(',')),
                preceded(multispace0, parse_parameter),
            ),
            preceded(multispace0, char(')')),
        ),
        |params: Vec<(crate::types::Name, OverseerValue)>| {
            let mut map = crate::types::Params::with_capacity(params.len());
            let mut order = Vec::new();
            for (k, v) in params {
                order.push(k.clone());
                map.insert(k, v);
            }
            (map, order)
        },
    )(input)
}

/// Parse a single parameter (key=value)
fn parse_parameter(input: &str) -> IResult<&str, (crate::types::Name, OverseerValue)> {
    map(
        pair(
            parse_identifier,
            preceded(
                pair(multispace0, char('=')),
                preceded(multispace0, parse_value),
            ),
        ),
        |(key, value)| (crate::types::Name::new(key), value),
    )(input)
}

/// Parse value assignment (= value) capturing source spans
fn parse_value_assignment_capture(input: &str) -> IResult<&str, ValueAssignmentCapture> {
    let (after_ws, _) = multispace0(input)?;
    let equals_token_start = after_ws.as_ptr() as usize;
    let (after_eq, _) = char('=')(after_ws)?;
    let (after_gap, _) = multispace0(after_eq)?;
    let value_start_ptr = after_gap.as_ptr() as usize;

    if let Ok((after_value, (value, raw_literal))) = parse_number_value_with_raw(after_gap) {
        let value_end_ptr = after_value.as_ptr() as usize;
        return Ok((
            after_value,
            ValueAssignmentCapture {
                value,
                raw_literal,
                assignment_span: (equals_token_start, value_start_ptr),
                value_span: (value_start_ptr, value_end_ptr),
            },
        ));
    }

    let (after_value, value) = parse_value(after_gap)?;
    let value_end_ptr = after_value.as_ptr() as usize;
    Ok((
        after_value,
        ValueAssignmentCapture {
            value,
            raw_literal: None,
            assignment_span: (equals_token_start, value_start_ptr),
            value_span: (value_start_ptr, value_end_ptr),
        },
    ))
}

fn parse_number_value_with_raw(input: &str) -> IResult<&str, (OverseerValue, Option<String>)> {
    let start_len = input.len();
    let (remaining, val) = parse_number_value(input)?; // reuse existing logic
    let consumed = &input[..start_len - remaining.len()];
    // Kept when the float would be written back differently - `1.50`, `1.`, `2e3`.
    let raw = match &val {
        OverseerValue::Float(f) if numbers::write_float(*f) != consumed => Some(consumed.to_string()),
        _ => None,
    };
    Ok((remaining, (val, raw)))
}

/// Parse a value directly (without =) - only for quoted strings, numbers, booleans, etc.
fn parse_direct_value_capture(input: &str) -> IResult<&str, DirectValueCapture> {
    let start_ptr = input.as_ptr() as usize;
    let (remaining, value) = parse_value(input)?;
    let trimmed_remaining = remaining.trim_start();
    if let Some(next) = trimmed_remaining.chars().next() {
        let is_comment = next == '/'
            && (trimmed_remaining.starts_with("//") || trimmed_remaining.starts_with("/*"));
        if !is_comment {
            return Err(nom::Err::Error(nom::error::Error::new(
                input,
                nom::error::ErrorKind::Tag,
            )));
        }
    }
    let end_ptr = remaining.as_ptr() as usize;
    Ok((
        remaining,
        DirectValueCapture {
            value,
            span: (start_ptr, end_ptr),
        },
    ))
}

/// A plain value after a dash - `- "milk"`, `- 3`, `- true` - which is the entry itself, where a
/// dash followed by a name is a field of one: `- priority = 5`.
///
/// Told apart by what follows on the line: a value is an entry when nothing does, or a comment, a
/// closing brace or the dash of the next entry - `- "a" - "b"`. With anything else after it, it is
/// the start of something else, and the dash reads as before. A dash is the next entry's only with
/// a space after it: `- 1 -3` is not two entries. The
/// value used to be looked for only when nothing at all came after it, so inside a list - where
/// the next line is the next entry - it never was: `- "a"` came out as a bare dash and a node named
/// `a`, and `- 1` as a dash *named* 1 with no value, so a list of two counted four, or two of
/// nothing. The file came back unchanged only because saving replays the source text.
///
/// Literals only. A named colour or a border style is a parameter's business, not a list's.
fn parse_dash_value_capture(input: &str) -> IResult<&str, DirectValueCapture> {
    let start_ptr = input.as_ptr() as usize;
    let (remaining, value) = alt((
        parse_null_value,
        parse_formula_value,
        parse_boolean_value,
        parse_number_value,
        parse_quoted_string_value,
        parse_unquoted_string_value,
    ))(input)?;
    let rest_of_line = remaining.split('\n').next().unwrap_or("").trim();
    let next_entry = rest_of_line
        .strip_prefix('-')
        .is_some_and(|after| after.is_empty() || after.starts_with(char::is_whitespace));
    let ends_here = next_entry
        || rest_of_line.is_empty()
        || rest_of_line.starts_with("//")
        || rest_of_line.starts_with("/*")
        || rest_of_line.starts_with('}');
    if !ends_here {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Tag,
        )));
    }
    let end_ptr = remaining.as_ptr() as usize;
    Ok((
        remaining,
        DirectValueCapture {
            value,
            span: (start_ptr, end_ptr),
        },
    ))
}

/// Parse a block { ... } capturing brace spans
fn parse_block_capture(input: &str) -> IResult<&str, BlockCapture> {
    let (after_ws, _) = multispace0(input)?;
    let (inside, _) = char('{')(after_ws)?;
    let at = after_ws.as_ptr() as usize;
    let deep = learnt(|l| {
        if l.open_blocks.contains(&at) {
            return None;
        }
        l.blocks += 1;
        Some(l.blocks)
    });
    let captured = match deep {
        Some(None) => None,
        Some(Some(deep)) if deep > crate::deep::BLOCKS_DEEP => block_not_read(after_ws, inside),
        _ => crate::deep::with_room(|| read_block(after_ws, inside)),
    };
    learnt(|l| {
        if deep != Some(None) {
            l.blocks -= 1;
        }
        if captured.is_none() {
            l.open_blocks.insert(at);
            l.ran_out = true;
        }
    });
    captured.ok_or_else(|| nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Char)))
}

/// The text from the `}` that closes a block on, given what stands after its `{`: past those in
/// strings, comments and blocks of its own. None when nothing closes it.
fn closing_brace(inside: &str) -> Option<&str> {
    let mut open = 1;
    let mut cursor = inside;
    loop {
        cursor = &cursor[cursor.find(['{', '}', '"', '/'])?..];
        let rest = &cursor[1..];
        cursor = match cursor.as_bytes()[0] {
            b'"' => parse_quoted_string_value(cursor).map_or(rest, |(after, _)| after),
            b'/' => alt((skip_single_line_comment, skip_multi_line_comment))(cursor).map_or(rest, |(after, _)| after),
            b'{' => {
                open += 1;
                rest
            }
            _ => {
                open -= 1;
                if open == 0 {
                    return Some(cursor);
                }
                rest
            }
        };
    }
}

/// What follows the rest of a line in a block that cannot be read, and whether a block it opens
/// was passed over with it.
///
/// Its words are not looked at as nodes: read in pairs, as a type and a name, they would stand
/// among the real ones. It ends early at the `}` of the block it is in and at a `//` comment, and
/// goes on to the `}` of a block it opens, which would else close the one it is in.
fn past_the_line(line: &str) -> (&str, bool) {
    let mut cursor = line;
    let mut with_a_block = false;
    loop {
        let Some(at) = cursor.find(['\n', '{', '}', '"', '/']) else {
            return (&cursor[cursor.len()..], with_a_block);
        };
        cursor = &cursor[at..];
        let rest = &cursor[1..];
        cursor = match cursor.as_bytes()[0] {
            b'"' => {
                // Closed on this line or not a string at all: a stray quote would take what is
                // below it up to the next one.
                let on_the_line = cursor.split('\n').next().unwrap_or(cursor);
                parse_quoted_string_value(on_the_line)
                    .map_or(rest, |(after, _)| &cursor[on_the_line.len() - after.len()..])
            }
            b'/' if rest.starts_with('*') => match skip_multi_line_comment(cursor) {
                Ok((after, _)) if cursor[..cursor.len() - after.len()].contains('\n') => return (after, with_a_block),
                Ok((after, _)) => after,
                Err(_) => rest,
            },
            b'/' if !rest.starts_with('/') => rest,
            b'{' => {
                let brace = cursor.as_ptr() as usize;
                let known_open = learnt(|l| l.open_blocks.contains(&brace)) == Some(true);
                match if known_open { None } else { closing_brace(rest) } {
                    Some(close) => {
                        with_a_block = true;
                        &close[1..]
                    }
                    None => {
                        learnt(|l| l.open_blocks.insert(brace));
                        rest
                    }
                }
            }
            _ => return (cursor, with_a_block),
        };
    }
}

/// How much of `text`, which follows something on its line, is the rest of a line that cannot be
/// read: 0 when it begins a node, or when a block or a comment in it goes on to another line.
pub(crate) fn unread_beside(text: &str) -> usize {
    let begins_a_node = match text.strip_prefix('+') {
        Some(rest) if rest.starts_with('-') => false,
        Some(rest) if rest.starts_with(char::is_whitespace) => true,
        rest => alt((map(parse_template_value, |_| ()), map(parse_node_type, |_| ())))(rest.unwrap_or(text)).is_ok(),
    };
    if begins_a_node {
        return 0;
    }
    let passed = &text[..text.len() - past_the_line(text).0.len()];
    if passed.contains('\n') { 0 } else { passed.trim_end().len() }
}

/// A block inside too many others, passed over whole.
fn block_not_read<'a>(whole: &'a str, inside: &'a str) -> Option<(&'a str, BlockCapture)> {
    let close = closing_brace(inside)?;
    let (open_ptr, close_ptr) = (whole.as_ptr() as usize, close.as_ptr() as usize);
    let line = unread_at(open_ptr).map_or(0, |(line, _)| line);
    let why = format!(
        "The {{ on line {line} stands inside {} others, and nothing in it is read",
        crate::deep::BLOCKS_DEEP
    );
    Some((
        &close[1..],
        BlockCapture {
            children: Vec::new(),
            open_span: (open_ptr, open_ptr + 1),
            close_span: (close_ptr, close_ptr + 1),
            unread: vec![why],
            too_deep: true,
        },
    ))
}

/// What a block holds, up to its `}`; None when nothing closes it. `whole` begins with its `{`,
/// and `inside` after it.
fn read_block<'a>(whole: &'a str, inside: &'a str) -> Option<(&'a str, BlockCapture)> {
    let open_start_ptr = whole.as_ptr() as usize;
    let mut cursor = inside;
    let open_end_ptr = cursor.as_ptr() as usize;
    let mut children: Vec<OverseerNode> = Vec::new();
    let mut pending_whitespace_bytes: usize = 0;
    let mut unread = Unread::default();
    // Where what stands before the next node begins, once text has been passed over: the text is
    // part of it, as a comment is, or the writer would have nowhere to give it back from.
    let mut passed_from: Option<usize> = None;

    loop {
        let (after_comments, _) = match skip_comments_and_whitespace(cursor) {
            Ok(t) => t,
            Err(_) => (cursor, ()),
        };
        let cursor_ptr = cursor.as_ptr() as usize;
        let leading_ptr = passed_from.unwrap_or(cursor_ptr.saturating_sub(pending_whitespace_bytes));
        pending_whitespace_bytes = 0;
        let node_start_ptr = after_comments.as_ptr() as usize;

        if let Some(rest) = after_comments.strip_prefix('}') {
            unread.mark_pieces(&mut children);
            for (idx, ch) in children.iter_mut().enumerate() {
                ch.set_child_original_index(Some(idx));
            }
            let close_start_ptr = after_comments.as_ptr() as usize;
            let close_end_ptr = rest.as_ptr() as usize;
            return Some((
                rest,
                BlockCapture {
                    children,
                    open_span: (open_start_ptr, open_end_ptr),
                    close_span: (close_start_ptr, close_end_ptr),
                    unread: unread.waiting,
                    too_deep: false,
                },
            ));
        }

        let node = parse_node_with_meta(after_comments);
        if learnt(|l| l.ran_out) == Some(true) {
            return None;
        }
        match node {
            Ok((rest, parsed)) => {
                let trailing_whitespace_bytes = parsed.snapshot.trailing_whitespace_bytes;
                let own_end = parsed.snapshot.trailing_start_ptr;
                passed_from = None;
                let mut node = finalize_parsed_node(parsed, leading_ptr, node_start_ptr);
                unread.read(&mut node, own_end);
                let mut leading_trivia_blanks = node
                    .source_snapshot
                    .as_ref()
                    .map(|snap| count_blank_lines_in_trivia(snap.leading_trivia()))
                    .unwrap_or(0);
                if let Some(snap) = node.source_snapshot.as_ref() {
                    let trimmed_start = snap
                        .leading_trivia()
                        .trim_start_matches(['\r', '\n']);
                    if trimmed_start.trim_start().starts_with("//") && leading_trivia_blanks > 0 {
                        leading_trivia_blanks = leading_trivia_blanks.saturating_sub(1);
                    }
                }
                node.leading_blank_lines = leading_trivia_blanks;
                cursor = rest;
                children.push(node);
                pending_whitespace_bytes = trailing_whitespace_bytes;
            }
            Err(_) => {
                if cursor.is_empty() {
                    break;
                }
                passed_from = Some(leading_ptr);
                // On from after the comments, whose words would else be read as nodes.
                let (after_line, with_a_block) = past_the_line(after_comments);
                if !after_comments.is_empty() {
                    unread.passed_over(&mut children, node_start_ptr, with_a_block);
                    unread.note_line(node_start_ptr);
                }
                cursor = after_line;
            }
        }
    }

    None
}

/// Parse different types of values
fn parse_value(input: &str) -> IResult<&str, OverseerValue> {
    alt((
        parse_template_value,
        parse_null_value,
        parse_formula_value,
        parse_boolean_value,
        parse_border_style_value, // Parse border styles
        parse_color_value,
        parse_css_size_value, // Must come before number parsing to handle "10px" correctly
        parse_number_value,
        parse_quoted_string_value,
        parse_unquoted_string_value, // Must be last as it's a fallback
    ))(input)
}

/// A keyword is only a keyword as a whole word: `nullable`, `author` or `redish` is an unquoted
/// word, read by `parse_unquoted_string_value`. A bare `tag` would match their first letters and
/// leave the rest where the parameter list expects a `,` or `)`, losing every parameter of the
/// node. The characters that continue a word are the ones `parse_identifier` runs on.
fn whole_word<'a, O>(
    mut parser: impl FnMut(&'a str) -> IResult<&'a str, O>,
) -> impl FnMut(&'a str) -> IResult<&'a str, O> {
    move |input: &'a str| {
        let (rest, out) = parser(input)?;
        match rest.chars().next() {
            Some(c) if c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '-') => Err(
                nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Tag)),
            ),
            _ => Ok((rest, out)),
        }
    }
}

/// Parse null literal
fn parse_null_value(input: &str) -> IResult<&str, OverseerValue> {
    map(whole_word(tag("null")), |_| OverseerValue::Null)(input)
}

/// Parse formula like $(expression) with support for nested parentheses
fn parse_formula_value(input: &str) -> IResult<&str, OverseerValue> {
    // Expect the opening '$( '
    let (after_open, _) = tag("$(")(input)?;

    let at = after_open.as_ptr() as usize;
    if learnt(|l| l.open_brackets.contains(&at)) != Some(true) {
        if let Some(end) = crate::formula_evaluator::formula_end(after_open) {
            let content = &after_open[..end];
            let remaining = &after_open[end + 1..];
            return Ok((remaining, OverseerValue::Formula(content.into())));
        }
        let open = crate::formula_evaluator::never_closed(after_open);
        learnt(|l| l.open_brackets.extend(open.into_iter().map(|i| at + i)));
    }

    // If we reach here, no matching ')'
    Err(nom::Err::Error(nom::error::Error::new(
        input,
        nom::error::ErrorKind::Char,
    )))
}

/// Parse quoted strings, undoing the escaping the serializer applies.
///
/// The other half of `FileOperations::escape_string`. Read with `take_until("\"")`, a
/// value containing a quotation mark ended at the first one and left the remainder of the
/// sentence as tokens in the middle of a list - which is a corrupt document, discovered later
/// and nowhere near the prose that caused it.
///
/// An escape nobody defined keeps both of its characters, so a path someone typed by hand as
/// "C:\Users\me" still says that. It comes back out written "C:\\Users\\me", which reads as
/// the same string: the file changes once, the value never does. A formula's strings are read
/// by this same function, so the two take the same escapes.
pub(crate) fn parse_quoted_string_value(input: &str) -> IResult<&str, OverseerValue> {
    let mut chars = input.char_indices();
    if !matches!(chars.next(), Some((_, '"'))) {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Char,
        )));
    }
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((&input[i + c.len_utf8()..], OverseerValue::String(out))),
            '\\' => match chars.next() {
                Some((_, 'n')) => out.push('\n'),
                Some((_, 'r')) => out.push('\r'),
                Some((_, 't')) => out.push('\t'),
                Some((_, '"')) => out.push('"'),
                Some((_, '\\')) => out.push('\\'),
                Some((_, other)) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            },
            // A line break written inside the quotes is a line break, whichever the file is
            // saved with: the writer writes `\n` back as the document's own break, so reading
            // `\r\n` as anything else made the value depend on the file's line endings.
            '\r' if input[i + 1..].starts_with('\n') => {}
            _ => out.push(c),
        }
    }
    // Ran off the end without a closing quote.
    Err(nom::Err::Error(nom::error::Error::new(
        input,
        nom::error::ErrorKind::Char,
    )))
}

/// Parse numbers (int or float), in the shapes `numbers::number_at_start` knows: a point, an
/// exponent, `inf` or `nan` make a float.
fn parse_number_value(input: &str) -> IResult<&str, OverseerValue> {
    let fail = |kind| nom::Err::Error(nom::error::Error::new(input, kind));
    let (len, is_float) = numbers::number_at_start(input).ok_or_else(|| fail(nom::error::ErrorKind::Digit))?;
    let (number_str, remaining) = input.split_at(len);
    // A value's unquoted words run on through `.`, `/` and `-`, so `inf-norm` is a word here.
    let is_word = number_str.ends_with(|c: char| c.is_ascii_alphabetic());
    if is_word && remaining.starts_with(['.', '/', '-']) {
        return Err(fail(nom::error::ErrorKind::Digit));
    }
    if is_float {
        match numbers::float_of(number_str) {
            Some(f) => Ok((remaining, OverseerValue::Float(f))),
            None => Err(nom::Err::Failure(nom::error::Error::new(
                input,
                nom::error::ErrorKind::Float,
            ))),
        }
    } else {
        match number_str.parse::<i64>() {
            Ok(i) => Ok((remaining, OverseerValue::Integer(i))),
            Err(_) => Err(nom::Err::Failure(nom::error::Error::new(
                input,
                nom::error::ErrorKind::Digit,
            ))),
        }
    }
}

/// Parse boolean values
fn parse_boolean_value(input: &str) -> IResult<&str, OverseerValue> {
    alt((
        map(whole_word(tag("true")), |_| OverseerValue::Boolean(true)),
        map(whole_word(tag("false")), |_| OverseerValue::Boolean(false)),
    ))(input)
}

/// Parse unquoted strings (identifiers, paths, etc.)
fn parse_unquoted_string_value(input: &str) -> IResult<&str, OverseerValue> {
    map(parse_identifier, |s| OverseerValue::String(s.to_string()))(input)
}

/// Parse color values in various formats
fn parse_color_value(input: &str) -> IResult<&str, OverseerValue> {
    alt((parse_hex_color, parse_rgb_color, parse_named_color))(input)
}

/// Parse hex color like #FF0000 or #ff0000
fn parse_hex_color(input: &str) -> IResult<&str, OverseerValue> {
    use nom::character::complete::hex_digit1;
    map(preceded(char('#'), recognize(hex_digit1)), |hex: &str| {
        if hex.len() == 3 || hex.len() == 6 {
            OverseerValue::Color(Box::new(Color::Hex(format!("#{}", hex))))
        } else {
            // Invalid hex color, treat as string
            OverseerValue::String(format!("#{}", hex))
        }
    })(input)
}

/// Parse RGB color like rgb(0.2, 0.8, 0.5)
fn parse_rgb_color(input: &str) -> IResult<&str, OverseerValue> {
    use nom::number::complete::float;
    map(
        delimited(
            tag("rgb("),
            tuple((
                preceded(multispace0, float),
                preceded(
                    preceded(multispace0, char(',')),
                    preceded(multispace0, float),
                ),
                preceded(
                    preceded(multispace0, char(',')),
                    preceded(multispace0, float),
                ),
            )),
            preceded(multispace0, char(')')),
        ),
        |(r, g, b)| OverseerValue::Color(Box::new(Color::Rgb(r, g, b))),
    )(input)
}

/// Parse named colors like red, blue, green
fn parse_named_color(input: &str) -> IResult<&str, OverseerValue> {
    // No colour's name begins with another's, so checking the boundary once, after the
    // alternatives, never rules out a longer name.
    map(
        whole_word(alt((
            // Primary colors
            alt((
                tag("red"),
                tag("green"),
                tag("blue"),
                tag("yellow"),
                tag("orange"),
            )),
            // Secondary colors
            alt((
                tag("purple"),
                tag("pink"),
                tag("brown"),
                tag("black"),
                tag("white"),
            )),
            // Tertiary colors
            alt((
                tag("gray"),
                tag("grey"),
                tag("cyan"),
                tag("magenta"),
                tag("lime"),
            )),
            // Additional colors
            alt((
                tag("maroon"),
                tag("navy"),
                tag("olive"),
                tag("teal"),
                tag("silver"),
            )),
            // Final colors
            alt((tag("aqua"), tag("fuchsia"), tag("transparent"))),
        ))),
        |color: &str| OverseerValue::Color(Box::new(Color::Named(color.to_string()))),
    )(input)
}

/// Parse CSS size values with units
fn parse_css_size_value(input: &str) -> IResult<&str, OverseerValue> {
    alt((parse_css_size_with_unit, parse_css_size_keywords))(input)
}

/// Parse CSS size with unit like 16px, 1.2em, 50%
fn parse_css_size_with_unit(input: &str) -> IResult<&str, OverseerValue> {
    // Use our own number parsing that matches the existing behavior
    map(
        pair(
            recognize(pair(
                opt(char('-')),
                pair(
                    nom::character::complete::digit1,
                    opt(preceded(char('.'), nom::character::complete::digit1)),
                ),
            )),
            parse_css_unit,
        ),
        |(number_str, unit)| {
            let value = number_str.parse::<f32>().unwrap_or(0.0);
            let size = match unit {
                "px" => CssSize::Pixels(value),
                "%" => CssSize::Percentage(value),
                "em" => CssSize::Em(value),
                "rem" => CssSize::Rem(value),
                "vw" => CssSize::ViewportWidth(value),
                "vh" => CssSize::ViewportHeight(value),
                "fr" => CssSize::Fraction(value),
                _ => return OverseerValue::String(format!("{}{}", value, unit)), // Invalid unit, treat as string
            };
            OverseerValue::CssSize(size)
        },
    )(input)
}

/// Parse CSS unit suffixes
fn parse_css_unit(input: &str) -> IResult<&str, &str> {
    alt((
        tag("px"),
        tag("em"),
        tag("rem"),
        tag("vh"),
        tag("vw"),
        tag("fr"),
        tag("%"),
    ))(input)
}

/// Parse CSS size keywords like auto, fit-content
fn parse_css_size_keywords(input: &str) -> IResult<&str, OverseerValue> {
    map(whole_word(alt((tag("auto"), tag("fit-content")))), |keyword: &str| {
        let size = match keyword {
            "auto" => CssSize::Auto,
            "fit-content" => CssSize::FitContent,
            _ => return OverseerValue::String(keyword.to_string()),
        };
        OverseerValue::CssSize(size)
    })(input)
}

/// Parse border style values
fn parse_border_style_value(input: &str) -> IResult<&str, OverseerValue> {
    alt((
        // Parse "none"
        map(whole_word(tag("none")), |_| {
            OverseerValue::BorderStyle(Box::new(BorderStyle::None))
        }),
        // Parse "default"
        map(whole_word(tag("default")), |_| {
            OverseerValue::BorderStyle(Box::new(BorderStyle::Default))
        }),
        // "solid 1px red": a style, a thickness and a colour.
        map_opt(
            tuple((
                alt((tag("solid"), tag("dashed"), tag("dotted"))),
                preceded(multispace1, parse_css_size_value),
                preceded(multispace1, parse_color_value),
            )),
            |(style, thickness, color)| match (thickness, color) {
                (OverseerValue::CssSize(size), OverseerValue::Color(color)) => {
                    Some(OverseerValue::BorderStyle(Box::new(match style {
                        "solid" => BorderStyle::Solid(size, *color),
                        "dashed" => BorderStyle::Dashed(size, *color),
                        _ => BorderStyle::Dotted(size, *color),
                    })))
                }
                _ => None,
            },
        ),
        // The same shape with a colour that is not a `Color` - `#abcd`, say - is kept as the text
        // it was written, which the page hands to CSS as it is.
        map(
            recognize(tuple((
                alt((tag("solid"), tag("dashed"), tag("dotted"))),
                preceded(multispace1, parse_css_size_value),
                preceded(multispace1, take_while1(|c: char| !c.is_whitespace() && !matches!(c, ',' | ')' | '}'))),
            ))),
            |text: &str| OverseerValue::String(text.to_string()),
        ),
    ))(input)
}

/// A name that is a date, `2026-11-04`: what a calendar's cells are named by. Only as a node's
/// name - a type or a parameter is never a date.
fn parse_date_name(input: &str) -> IResult<&str, &str> {
    let continues = input
        .as_bytes()
        .get(10)
        .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'));
    match input.get(..10) {
        Some(name) if !continues && crate::addressing::date_of(name).is_some() => Ok((&input[10..], name)),
        _ => Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Tag))),
    }
}

/// Parse identifiers (variable names, node types, etc.)
fn parse_identifier(input: &str) -> IResult<&str, &str> {
    recognize(pair(
        alt((alpha1, tag("_"))),
        many0(alt((alphanumeric1, tag("_"), tag("."), tag("/"), tag("-")))),
    ))(input)
}

#[cfg(test)]
mod tests {
    use super::SourceRegistry;
    use super::*;

    #[test]
    fn test_parse_simple_node() {
        let input = r#"string Name = "TestValue""#;
        let result = parse_node(input);
        assert!(result.is_ok());

        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "string");
        assert_eq!(node.name, "Name");
        assert_eq!(
            node.parameters.get("value"),
            Some(&OverseerValue::String("TestValue".to_string()))
        );
    }

    #[test]
    fn test_parse_node_with_block() {
        let input = r#"div Task { string name = "My Task" }"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "div");
        assert_eq!(node.name, "Task");
        assert_eq!(node.children.len(), 1);
        assert_eq!(node.children[0].node_type, "string");
        assert_eq!(node.children[0].name, "name");
    }

    #[test]
    fn test_parse_list_with_complex_items() {
        let input = r#"list Steps { - { - name = "Step 1" } }"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "list");
        assert_eq!(node.children.len(), 1);
        let list_item = &node.children[0];
        assert_eq!(list_item.node_type, "-"); // Changed: now uses "-" instead of "list_item"
        assert_eq!(list_item.children.len(), 1);
        let item_field = &list_item.children[0];
        assert_eq!(item_field.node_type, "-"); // Inferred type
        assert_eq!(item_field.name, "name");
        assert_eq!(
            item_field.parameters.get("value"),
            Some(&OverseerValue::String("Step 1".to_string()))
        );
    }

    #[test]
    fn test_parse_templated_node() {
        let input = r#"<../TaskTemplate> my_task (priority=5) {}"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (_, node) = result.unwrap();
        assert_eq!(node.node_type, "TaskTemplate");
        assert_eq!(node.name, "my_task");
        assert_eq!(node.template(), Some("../TaskTemplate"));
        assert_eq!(
            node.parameters.get("priority"),
            Some(&OverseerValue::Integer(5))
        );
    }

    #[test]
    fn test_parse_node_with_hyphenated_parameters() {
        let input = r#"string title (margin-top=10, margin-left=5) = "Test Value""#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "string");
        assert_eq!(node.name, "title");
        assert_eq!(
            node.parameters.get("margin-top"),
            Some(&OverseerValue::Integer(10))
        );
        assert_eq!(
            node.parameters.get("margin-left"),
            Some(&OverseerValue::Integer(5))
        );
        assert_eq!(
            node.parameters.get("value"),
            Some(&OverseerValue::String("Test Value".to_string()))
        );
    }

    #[test]
    fn test_parse_layout_parameters() {
        let input = r#"div Container (layout=horizontal, spacing=15) { string field = "test" }"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "div");
        assert_eq!(node.name, "Container");
        assert_eq!(
            node.parameters.get("layout"),
            Some(&OverseerValue::String("horizontal".to_string()))
        );
        assert_eq!(
            node.parameters.get("spacing"),
            Some(&OverseerValue::Integer(15))
        );
        assert_eq!(node.children.len(), 1);
        assert_eq!(node.children[0].node_type, "string");
        assert_eq!(node.children[0].name, "field");
    }

    #[test]
    fn test_parse_complex_parameters() {
        let input = r#"div Card (layout=vertical, spacing=8, margin-bottom=12) {
            string title (margin-top=4) = "Card Title"
        }"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(node.node_type, "div");
        assert_eq!(node.name, "Card");
        assert_eq!(
            node.parameters.get("layout"),
            Some(&OverseerValue::String("vertical".to_string()))
        );
        assert_eq!(
            node.parameters.get("spacing"),
            Some(&OverseerValue::Integer(8))
        );
        assert_eq!(
            node.parameters.get("margin-bottom"),
            Some(&OverseerValue::Integer(12))
        );
        assert_eq!(node.children.len(), 1);
        let child = &node.children[0];
        assert_eq!(child.node_type, "string");
        assert_eq!(child.name, "title");
        assert_eq!(
            child.parameters.get("margin-top"),
            Some(&OverseerValue::Integer(4))
        );
        assert_eq!(
            child.parameters.get("value"),
            Some(&OverseerValue::String("Card Title".to_string()))
        );
    }

    #[test]
    fn a_node_read_in_the_middle_of_a_line_has_no_indent_of_its_own() {
        let _registry_guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let src = "div a {\n    div b { string c = \"\" } string d = \"\"\n    string e = \"\"\n}\n";
        let (_, nodes) = parse_document(src).expect("document should parse");
        let indent_of = |node: &OverseerNode| {
            node.source_snapshot
                .as_ref()
                .expect("a snapshot")
                .indent_unit()
                .map(str::to_string)
        };
        let a = &nodes[0];
        let b = &a.children[0];
        assert_eq!(indent_of(b).as_deref(), Some("    "));
        assert_eq!(indent_of(&b.children[0]), None, "c follows `{{ ` on the line b opens");
        assert_eq!(indent_of(&a.children[1]), None, "d follows the `}} ` b closes with");
        assert_eq!(indent_of(&a.children[2]).as_deref(), Some("    "));
    }

    #[test]
    fn parse_document_captures_source_snapshots() {
        let _registry_guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let src = concat!(
            "div Root {\n",
            "    string child = \"Value\"\n",
            "}\n",
            "\n",
            "// comment about next\n",
            "\n",
            "string next = \"Other\"\n",
        );
        let (remaining, mut nodes) = parse_document(src).expect("document should parse");
        assert!(
            remaining.trim().is_empty(),
            "expected all input consumed, got '{remaining}'"
        );
        assert_eq!(nodes.len(), 2, "expected two top-level nodes");

        let root = nodes.remove(0);
        let root_snapshot = root
            .source_snapshot
            .as_ref()
            .expect("root should have snapshot");
        assert_eq!(
            root_snapshot.span().0, 0,
            "root span should begin at start of document"
        );
        assert!(root_snapshot.full_text().starts_with("div Root {"));
        assert!(root_snapshot.full_text().contains("string child = \"Value\""));
        assert!(root_snapshot.leading_trivia().is_empty());
        assert!(root_snapshot.indent_unit().is_none());
        assert!(root_snapshot.leading_span().is_none());
        assert_eq!(root_snapshot.header_span().0, root_snapshot.span().0);
        assert!(root_snapshot.header_span().1 <= root_snapshot.span().1);
        assert!(root_snapshot.body_span().is_some());
        assert!(root_snapshot.trailing_span().is_some());
        assert!(root_snapshot.trailing_trivia().contains('\n'));
        let root_id = root.source_id().expect("root should have source id");
        let fetched_root =
            SourceRegistry::get(&root_id).expect("root id should resolve in registry");
        assert_eq!(fetched_root.full_text(), root_snapshot.full_text());

        let child = root.children.first().expect("root should have child");
        let child_snapshot = child
            .source_snapshot
            .as_ref()
            .expect("child should have snapshot");
        assert_eq!(child_snapshot.leading_trivia(), "\n    ");
        assert_eq!(child_snapshot.indent_unit(), Some("    "));
        assert_eq!(
            child_snapshot.full_text().trim_end(),
            "string child = \"Value\""
        );
        assert_eq!(
            child_snapshot.span().0,
            src.find("string child").expect("child text present")
        );
        let child_leading_span = child_snapshot
            .leading_span()
            .expect("child should record leading span");
        assert_eq!(
            child_leading_span.1 - child_leading_span.0,
            child_snapshot.leading_trivia().len()
        );
        let child_body_span = child_snapshot
            .body_span()
            .expect("child should have body span recorded");
        assert!(child_body_span.1 > child_body_span.0);
        assert!(child_snapshot.trailing_span().is_some());
        let child_id = child
            .source_id()
            .expect("child should have source id");
        assert_ne!(child_id, root_id, "child and root should have distinct ids");
        let fetched_child =
            SourceRegistry::get(&child_id).expect("child id should resolve in registry");
        assert_eq!(fetched_child.full_text(), child_snapshot.full_text());

        let next = nodes.into_iter().next().expect("expected second node");
        assert_eq!(
            next.leading_blank_lines, 2,
            "blank lines between nodes should be recorded"
        );
        let next_snapshot = next
            .source_snapshot
            .as_ref()
            .expect("second node should have snapshot");
        assert!(next_snapshot
            .full_text()
            .starts_with("string next = \"Other\""));
        assert!(next_snapshot.leading_trivia().starts_with("\n"));
        assert!(next_snapshot
            .leading_trivia()
            .contains("// comment about next"));
        assert!(next_snapshot.indent_unit().is_none());
        assert_eq!(
            next_snapshot.span().0,
            src.find("string next").expect("second node text present")
        );
        let next_leading_span = next_snapshot
            .leading_span()
            .expect("second node should record leading span");
        assert_eq!(
            next_leading_span.1 - next_leading_span.0,
            next_snapshot.leading_trivia().len()
        );
        assert_eq!(next_snapshot.header_span().0, next_snapshot.span().0);
        assert!(next_snapshot.body_span().is_some());
        assert!(next_snapshot.trailing_trivia().ends_with('\n'));
        let next_id = next
            .source_id()
            .expect("second node should have source id");
        let fetched_next =
            SourceRegistry::get(&next_id).expect("second node id should resolve in registry");
        assert_eq!(fetched_next.full_text(), next_snapshot.full_text());

        assert_eq!(
            SourceRegistry::len_for_document(&next_id),
            3,
            "this document's scope should track all of its parsed nodes"
        );

        SourceRegistry::reset();
    }

    #[test]
    fn test_parse_boolean_and_float_values() {
        let input = r#"div Settings (visible=true, opacity=0.8, count=42) {}"#;
        let result = parse_node(input);
        assert!(result.is_ok());
        let (remaining, node) = result.unwrap();
        assert_eq!(remaining, "");
        assert_eq!(
            node.parameters.get("visible"),
            Some(&OverseerValue::Boolean(true))
        );
        assert_eq!(
            node.parameters.get("opacity"),
            Some(&OverseerValue::Float(0.8))
        );
        assert_eq!(
            node.parameters.get("count"),
            Some(&OverseerValue::Integer(42))
        );
    }

    #[test]
    fn test_parse_color_values() {
        // Test hex colors
        let result = parse_value("#FF0000");
        assert_eq!(
            result,
            Ok(("", OverseerValue::Color(Box::new(Color::Hex("#FF0000".to_string())))))
        );

        let result = parse_value("#abc");
        assert_eq!(
            result,
            Ok(("", OverseerValue::Color(Box::new(Color::Hex("#abc".to_string())))))
        );

        // Test named colors
        let result = parse_value("red");
        assert_eq!(
            result,
            Ok(("", OverseerValue::Color(Box::new(Color::Named("red".to_string())))))
        );

        let result = parse_value("transparent");
        assert_eq!(
            result,
            Ok((
                "",
                OverseerValue::Color(Box::new(Color::Named("transparent".to_string())))
            ))
        );

        // Test RGB colors
        let result = parse_value("rgb(0.2, 0.8, 0.5)");
        assert_eq!(
            result,
            Ok(("", OverseerValue::Color(Box::new(Color::Rgb(0.2, 0.8, 0.5)))))
        );

        let result = parse_value("rgb(1.0, 0.0, 0.5)");
        assert_eq!(
            result,
            Ok(("", OverseerValue::Color(Box::new(Color::Rgb(1.0, 0.0, 0.5)))))
        );
    }

    #[test]
    fn test_parse_css_size_values() {
        // Test pixels
        let result = parse_value("16px");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::Pixels(16.0))))
        );

        let result = parse_value("10.5px");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::Pixels(10.5))))
        );

        // Test percentages
        let result = parse_value("120%");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::Percentage(120.0))))
        );

        // Test em/rem
        let result = parse_value("1.2em");
        assert_eq!(result, Ok(("", OverseerValue::CssSize(CssSize::Em(1.2)))));

        let result = parse_value("2rem");
        assert_eq!(result, Ok(("", OverseerValue::CssSize(CssSize::Rem(2.0)))));

        // Test viewport units
        let result = parse_value("50vw");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::ViewportWidth(50.0))))
        );

        let result = parse_value("100vh");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::ViewportHeight(100.0))))
        );

        // Test parts of what is left
        let result = parse_value("2fr");
        assert_eq!(result, Ok(("", OverseerValue::CssSize(CssSize::Fraction(2.0)))));

        let result = parse_value("1.5fr");
        assert_eq!(result, Ok(("", OverseerValue::CssSize(CssSize::Fraction(1.5)))));

        // Test keywords
        let result = parse_value("auto");
        assert_eq!(result, Ok(("", OverseerValue::CssSize(CssSize::Auto))));

        let result = parse_value("fit-content");
        assert_eq!(
            result,
            Ok(("", OverseerValue::CssSize(CssSize::FitContent)))
        );
    }

    #[test]
    fn a_word_that_begins_with_a_keyword_is_a_word() {
        for word in [
            "defaultish", "author", "redish", "nonexistent", "truethy", "falsely", "nullable",
            "auto-fill", "red/x", "teal.x", "fit-contents", "default_x",
        ] {
            assert_eq!(
                parse_value(word),
                Ok(("", OverseerValue::String(word.to_string()))),
                "{word}"
            );
        }
    }

    #[test]
    fn keywords_followed_by_a_separator_are_still_keywords() {
        assert_eq!(parse_value("null)"), Ok((")", OverseerValue::Null)));
        assert_eq!(parse_value("true, x"), Ok((", x", OverseerValue::Boolean(true))));
        assert_eq!(
            parse_value("red "),
            Ok((" ", OverseerValue::Color(Box::new(Color::Named("red".to_string())))))
        );
        assert_eq!(
            parse_value("none\n"),
            Ok(("\n", OverseerValue::BorderStyle(Box::new(BorderStyle::None))))
        );
    }

    #[test]
    fn parameters_that_begin_with_a_keyword_keep_their_node_parameters() {
        let input = r#"string s (label=defaultish, key=author, color=redish) = "x""#;
        let (remaining, node) = parse_node(input).expect("parses");
        assert_eq!(remaining, "");
        for (param, word) in [("label", "defaultish"), ("key", "author"), ("color", "redish")] {
            assert_eq!(
                node.parameters.get(param),
                Some(&OverseerValue::String(word.to_string())),
                "{param}"
            );
        }
        assert_eq!(
            node.parameters.get("value"),
            Some(&OverseerValue::String("x".to_string()))
        );
    }

    #[test]
    fn test_parse_styling_parameters() {
        let input = r#"div Container (background-color=#FF0000, font-color=blue, font-size=16px, width=50%) {
            string field = "Value"
        }"#;
        let result = parse_node(input);
        assert!(result.is_ok());

        let (_, node) = result.unwrap();
        assert_eq!(node.node_type, "div");
        assert_eq!(node.name, "Container");
        assert_eq!(
            node.parameters.get("background-color"),
            Some(&OverseerValue::Color(Box::new(Color::Hex("#FF0000".to_string()))))
        );
        assert_eq!(
            node.parameters.get("font-color"),
            Some(&OverseerValue::Color(Box::new(Color::Named("blue".to_string()))))
        );
        assert_eq!(
            node.parameters.get("font-size"),
            Some(&OverseerValue::CssSize(CssSize::Pixels(16.0)))
        );
        assert_eq!(
            node.parameters.get("width"),
            Some(&OverseerValue::CssSize(CssSize::Percentage(50.0)))
        );
    }

    #[test]
    fn test_markdown_parameter() {
        // Test with parameter syntax matching existing working tests
        let input = r#"div Container (markdown=true, font-size=18px) {
        }"#;

        let result = parse_node(input);
        assert!(
            result.is_ok(),
            "Failed to parse node with markdown parameter: {:?}",
            result.err()
        );

        let (_, node) = result.unwrap();
        assert_eq!(node.node_type, "div");
        assert_eq!(node.name, "Container");
        assert_eq!(
            node.parameters.get("markdown"),
            Some(&OverseerValue::Boolean(true))
        );
        assert_eq!(
            node.parameters.get("font-size"),
            Some(&OverseerValue::CssSize(CssSize::Pixels(18.0)))
        );
    }
}
