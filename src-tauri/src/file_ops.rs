use crate::marks;
use std::collections::VecDeque;
use tokio::fs;

use crate::source_registry::SourceRegistry;
use crate::types::*;

pub struct FileOperations;

/// Where a node is being written, as the writer walks down the tree: what one call passes the
/// next.
#[derive(Clone, Copy)]
struct At<'a> {
    level: usize,
    /// Written as an entry of a list's body, `- { ... }`.
    in_list_body: bool,
    /// The indent of one level, where a node has no text of its own to take one from.
    unit: &'a str,
    /// The indent of the entries around this one in its list.
    list_indent_hint: Option<&'a str>,
    /// An entry of a list the template gave: written in full, its template's children and all.
    force_emit_template_children: bool,
}

impl<'a> At<'a> {
    fn level(level: usize, unit: &'a str) -> Self {
        At {
            level,
            in_list_body: false,
            unit,
            list_indent_hint: None,
            force_emit_template_children: false,
        }
    }

    /// A child written as any node is, one level down.
    fn child(self) -> Self {
        At::level(self.level + 1, self.unit)
    }
}

struct FormattingPreferences {
    indent_unit: String,
    newline: String,
}

impl FileOperations {
    pub async fn read_file(path: &str) -> Result<String> {
        match fs::read_to_string(path).await {
            Ok(content) => Ok(content),
            Err(e) => Err(OverseerError::IoError(format!(
                "Failed to read file '{}': {}",
                path, e
            ))),
        }
    }

    /// How the document that owns these nodes ends after its last node, identified by the first
    /// source id found among the roots (or, failing that, anywhere in the tree - a document
    /// whose roots were all rebuilt still has original descendants).
    fn document_trailing_for(nodes: &[OverseerNode]) -> Option<String> {
        fn first_id(nodes: &[OverseerNode]) -> Option<String> {
            for n in nodes {
                if let Some(id) = n.source_id() {
                    return Some(id);
                }
            }
            for n in nodes {
                if let Some(id) = first_id(&n.children) {
                    return Some(id);
                }
            }
            None
        }
        first_id(nodes).and_then(|id| SourceRegistry::document_trailing_for_id(&id))
    }

    pub fn serialize_nodes(nodes: &[OverseerNode]) -> Result<String> {
        // What is not the file's is left out before anything is written, so that no way of writing
        // a list can put it in the file.
        let own;
        let nodes = if Self::holds_what_is_not_the_files(nodes) {
            own = nodes.iter().filter(|node| !Self::is_worked_out(node)).map(Self::own_copy).collect::<Vec<_>>();
            own.as_slice()
        } else {
            nodes
        };
        let mut output = String::new();
        #[cfg(test)]
        let _registry_guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let trailing = Self::document_trailing_for(nodes);
        let prefs = Self::detect_formatting(nodes, trailing.as_deref());
        let indent_fallback = prefs.indent_unit.clone();

        for node in nodes {
            Self::serialize_node(node, &mut output, 0, indent_fallback.as_str())?;
            // Beside the document's last node they are part of how the document ends, below.
            let ends_the_document = || {
                Self::snapshot_for(node).is_some_and(|snap| {
                    let at = snap.span().0 + snap.full_text().trim_end().len();
                    snap.backing().0.get(at..).is_none_or(Self::holds_only_trivia)
                })
            };
            if let Some(comments) = Self::comments_beside_node(node).filter(|_| !ends_the_document()) {
                Self::write_beside(&mut output, &comments);
            }
        }

        // Trailing trivia belongs to the document these nodes came from. Taking it from a
        // process-wide slot appended whichever document was parsed most recently - for a
        // host with a mount, that is the mounted file, whose closing comments then landed
        // at the end of the host.
        //
        // The layout after the last node is part of it: that node's own text holds the same
        // layout when it is given back as read, and none of it when the node was rebuilt, so what
        // the output ends with is taken off first. Nodes that came from no file keep the newline
        // they were written with.
        if let Some(trailing) = &trailing {
            output.truncate(output.trim_end().len());
            output.push_str(&trailing.replace("\r\n", "\n"));
        }

        if prefs.newline == "\r\n" {
            // Strip every CR first: snapshot replay emits its source text verbatim, so parts of
            // `output` already carry CRLF. Expanding every '\n' without stripping would turn
            // those into "\r\r\n" - a stray CR injected on every replayed line, compounding on
            // each save. Collapsing only "\r\n" is not enough either, since an already-doubled
            // "\r\r\n" would survive as "\r\n" and be re-expanded. Removing all CR makes this
            // idempotent regardless of how a given line was produced.
            output = output.replace('\r', "").replace('\n', "\r\n");
        }

        Ok(output)
    }

    /// Whether a node is there only because the resolver put it there: a list entry the template
    /// gave, which is the template's text, or a context's copy, worked out from the declarations
    /// the file holds.
    fn is_worked_out(node: &OverseerNode) -> bool {
        crate::resolver::is_a_given_entry(node) || crate::contexts::is_copy(node)
    }

    /// Whether anything in the tree is no part of the document's own text - see `own_copy`.
    fn holds_what_is_not_the_files(nodes: &[OverseerNode]) -> bool {
        nodes.iter().any(|node| {
            Self::is_worked_out(node)
                || crate::parts::lives_in_a_part(node)
                || Self::holds_what_is_not_the_files(&node.children)
        })
    }

    /// A copy of a node holding only what its document's file does: without what the resolver
    /// worked out, and without the entries a list keeps in parts, which are those files' - see
    /// `parts`. Those are never copied at all, for in a long tracker they are most of the tree.
    ///
    /// A list left with nothing of the document's own is no edit of the document's. An append
    /// marks the list it went into as written here, and in an instance of another file's template
    /// that made the writer give the instance a `list History` it never said.
    fn own_copy(node: &OverseerNode) -> OverseerNode {
        let mut copy = node.without_children();
        copy.children.reserve_exact(node.children.len());
        let in_parts = crate::parts::key_of(node).is_some();
        let mut left_to_a_part = false;
        for child in node.children.iter().filter(|child| !Self::is_worked_out(child)) {
            if in_parts && crate::parts::lives_in_a_part(child) {
                left_to_a_part = true;
            } else {
                copy.children.push(Self::own_copy(child));
            }
        }
        if left_to_a_part && copy.children.is_empty() {
            for mark in [marks::EXPLICIT_CHILD_OVERRIDE, EDITED_HERE] {
                copy.parameters.remove(mark);
            }
        }
        copy
    }

    /// A list its template gave, named by an instance with a dash: `- Items (base=none)`. It
    /// resolves to a `list`, and it is still the instance's override of one, so its line keeps
    /// the dash when it is written from the node rather than from its own text.
    fn is_a_list_override(node: &OverseerNode) -> bool {
        node.node_type == "list"
            && node.authored_dash
            && matches!(
                node.parameters.get(marks::TEMPLATE_NODE),
                Some(OverseerValue::Boolean(true))
            )
    }

    /// The comments on the line `at` stands in, from there to the last of them, when nothing else
    /// follows them on it: `  // kept` after an entry's brace. They belong to what they stand
    /// beside, so they are written with it and are no part of what lies before the next node.
    fn comments_beside(source: &str, at: usize) -> &str {
        let Some(rest) = source.get(at..) else { return "" };
        let mut end = 0;
        loop {
            let next = rest[end..].trim_start_matches([' ', '\t']);
            let start = rest.len() - next.len();
            if next.starts_with("//") {
                let line = next.find('\n').unwrap_or(next.len());
                return rest[..start + line].trim_end();
            }
            if next.starts_with("/*") {
                let Some(close) = next.find("*/") else { return "" };
                end = start + close + 2;
                continue;
            }
            let ends_here = next.is_empty() || next.starts_with(['\n', '\r', '}']);
            return if ends_here { &rest[..end] } else { "" };
        }
    }

    /// The comments beside a node, or beside the last line of its block, as the file has them.
    fn comments_beside_node(node: &OverseerNode) -> Option<String> {
        let snap = Self::snapshot_for(node).filter(|snap| matches!(snap.origin, SnapshotOrigin::Parsed))?;
        let at = snap.span().0 + snap.full_text().trim_end().len();
        let beside = Self::comments_beside(snap.backing().0, at);
        (!beside.is_empty()).then(|| beside.replace("\r\n", "\n"))
    }

    /// What was read before a node, without the comments beside what stands before it.
    fn own_leading(snap: &NodeSourceSnapshot) -> &str {
        let leading = snap.leading_trivia();
        let Some((start, _)) = snap.leading_span() else { return leading };
        if !matches!(snap.origin, SnapshotOrigin::Parsed) || !leading.contains('/') {
            return leading;
        }
        let source: &str = snap.backing().0;
        // A node with no block takes the space after it into its header, so the space before the
        // comment may lie before the trivia.
        let Some(before) = source.get(..start).map(|text| text.trim_end().len()) else { return leading };
        if before == 0 {
            return leading;
        }
        let end = before + Self::comments_beside(source, before).len();
        end.checked_sub(start).and_then(|taken| leading.get(taken..)).unwrap_or(leading)
    }

    /// Put comments back beside what the output ends with.
    fn write_beside(output: &mut String, comments: &str) {
        output.truncate(output.trim_end().len());
        output.push_str(comments);
        output.push('\n');
    }

    /// What stands before a node as the file has it, from the end of what is written before the
    /// node, when text that could not be read is part of it or on the node's line, or when the
    /// node before took its layout. It goes back as it was, line ends and all, since where a line
    /// that could not be read breaks is not for the writer to say.
    fn before_as_written(node: &OverseerNode, leading: &str) -> Option<String> {
        let snap = Self::snapshot_for(node).filter(|snap| matches!(snap.origin, SnapshotOrigin::Parsed))?;
        // The node before may have taken the space after it into its own text.
        let before = match snap.leading_span() {
            Some(_) if Self::own_leading(&snap).len() < snap.leading_trivia().len() => "",
            Some((start, _)) => snap.backing().0.get(..start)?,
            None => snap.backing().0.get(..snap.span().0)?,
        };
        let space = &before[before.trim_end().len()..];
        // The indent of a comment, or the blank lines before this node, would be lost with it.
        let layout_taken = space.contains('\n')
            && (leading.is_empty() || !leading.trim().is_empty() && space.ends_with([' ', '\t']));
        if !node.parameters.contains_key(marks::PIECE_OF_A_LINE)
            && Self::holds_only_trivia(leading)
            && !layout_taken
        {
            return None;
        }
        Some(format!("{space}{leading}").replace("\r\n", "\n"))
    }

    /// What of a block's text comes after the last node in it and the comments beside that.
    fn after_the_nodes(text: &str) -> Option<&str> {
        if Self::holds_only_trivia(text) {
            return Some(text);
        }
        const OPEN: &str = "div probe {\n";
        let probe = format!("{}{}\n}}\n", OPEN, text);
        let (_, nodes) = crate::parser::parse_document(&probe).ok()?;
        // Text no node can be read in comes after them all.
        let Some(last) = nodes.first()?.children.last() else { return Some(text) };
        let snap = Self::snapshot_for(last)?;
        let end = snap.span().0 + snap.full_text().trim_end().len();
        text.get((end + Self::comments_beside(&probe, end).len()).checked_sub(OPEN.len())?..)
    }

    /// The comments and the text that could not be read between the last node of a block, as it
    /// was read, and its closing brace, with the lines before them. They come before no node, so
    /// nothing else holds them.
    fn comments_closing(node: &OverseerNode, snap: &NodeSourceSnapshot) -> Option<String> {
        if !matches!(snap.origin, SnapshotOrigin::Parsed) {
            return None;
        }
        let (open, close) = (snap.open()?.span.1, snap.close()?.span.0);
        let source = snap.backing().0;
        // Read on from the last node still here; one taken out since may have stood after it.
        let from = node
            .children
            .iter()
            .filter_map(Self::snapshot_for)
            .filter(|child| {
                matches!(child.origin, SnapshotOrigin::Parsed)
                    && std::sync::Arc::ptr_eq(child.backing().0, source)
                    && child.span().0 >= open
                    && child.span().1 <= close
            })
            .map(|child| child.span().0 + child.full_text().trim_end().len())
            .max()
            .unwrap_or(open);
        let from = from + Self::comments_beside(source, from).len();
        let between = source.get(from..close)?;
        if between.trim().is_empty() {
            return None;
        }
        let after = Self::after_the_nodes(between)?;
        let tail = after.trim_end();
        // On one line with the brace, text that could not be read keeps the space before it: it
        // may be the brace of its own `{ }` that closed the block.
        let layout = &after[tail.len()..];
        let tail = if layout.contains('\n') || Self::holds_only_trivia(tail) { tail } else { after };
        (!tail.trim().is_empty()).then(|| tail.replace("\r\n", "\n"))
    }

    /// Write what `comments_closing` finds before a block's closing brace: comments on lines of
    /// their own, text that could not be read as it stood.
    fn write_closing_comments(node: &OverseerNode, snap: Option<&NodeSourceSnapshot>, output: &mut String, indent: &str) {
        let Some(comments) = snap.and_then(|snap| Self::comments_closing(node, snap)) else { return };
        output.truncate(output.trim_end().len());
        if !comments.starts_with('\n') && Self::holds_only_trivia(&comments) {
            output.push('\n');
            output.push_str(indent);
            output.push_str(comments.trim_start_matches([' ', '\t']));
        } else {
            output.push_str(&comments);
            if comments.ends_with([' ', '\t']) {
                return;
            }
        }
        output.push('\n');
    }

    /// The comments beside a child just written, `before` being how long the output was: a child
    /// that wrote nothing has none.
    fn write_comments_beside(child: &OverseerNode, output: &mut String, before: usize) {
        if output.len() == before {
            return;
        }
        if let Some(comments) = Self::comments_beside_node(child) {
            Self::write_beside(output, &comments);
        }
    }

    fn push_trivia(output: &mut String, trivia: &str) {
        if trivia.is_empty() {
            return;
        }
        let mut normalized = trivia.replace("\r\n", "\n");
        if normalized.is_empty() {
            return;
        }

        if normalized.chars().all(|c| c == '\n') {
            let existing_blank_run = output.chars().rev().take_while(|&ch| ch == '\n').count();
            let desired_blank_run = normalized.len();
            if desired_blank_run <= existing_blank_run {
                return;
            }
            let additional = desired_blank_run - existing_blank_run;
            normalized = "\n".repeat(additional);
        } else if output.ends_with('\n')
            && normalized.starts_with('\n')
            && normalized.trim().is_empty()
        {
            normalized.remove(0);
        }

        output.push_str(&normalized);
    }

    fn emit_leading_trivia(
        output: &mut String,
        trivia: &str,
        node: &OverseerNode,
        allow: bool,
        indent_level: usize,
        in_list_body: bool,
        unit: &str,
    ) -> bool {
        if let Some(text) = Self::before_as_written(node, trivia).filter(|text| allow && !text.is_empty()) {
            output.truncate(output.trim_end().len());
            output.push_str(&text);
            return true;
        }
        if !allow || trivia.is_empty() {
            return false;
        }

        // The block before this node can leave behind an indent, a line begun and not yet written
        // on, or the whole gap up to this node. Trivia that starts a line of its own makes that
        // indent a line holding nothing but spaces, which the next parse keeps; and trivia
        // holding only whitespace is that gap, written a second time. Each save added to it.
        if trivia.starts_with(['\n', '\r']) {
            if trivia.trim().is_empty() {
                Self::drop_trailing_whitespace_line(output);
            } else {
                let kept = output.trim_end_matches([' ', '\t']).len();
                if kept < output.len() && output[..kept].ends_with('\n') {
                    output.truncate(kept);
                }
            }
        }

        let trivia_is_whitespace = trivia.trim().is_empty();
        // The count was made of all that was read before the node, the comments beside the node
        // before it and all; without those it is made again, of the lines the trivia opens with.
        let after_comments = Self::snapshot_for(node)
            .is_some_and(|snap| Self::own_leading(&snap).len() < snap.leading_trivia().len());
        let opening_newlines = trivia[..trivia.len() - trivia.trim_start().len()].matches('\n').count();
        let mut allowed_blank_lines = if after_comments {
            opening_newlines.saturating_sub(usize::from(!trivia_is_whitespace))
        } else {
            node.leading_blank_lines as usize
        };
        if in_list_body {
            // An entry carries no count of the blank lines before it, so an entry read from the
            // file is given the ones its own trivia opens with, the newline that ends the entry
            // before not among them. One the writer made up gets none.
            let read_from_the_file = Self::snapshot_for(node)
                .is_some_and(|snap| matches!(snap.origin, SnapshotOrigin::Parsed));
            allowed_blank_lines = if read_from_the_file {
                trivia
                    .chars()
                    .take_while(|ch| *ch == '\n' || *ch == '\r')
                    .filter(|ch| *ch == '\n')
                    .count()
                    .saturating_sub(1)
            } else {
                0
            };
        } else if output.is_empty() && !trivia_is_whitespace {
            // Nothing has been written yet and the trivia is the top of the file. Its own text
            // already holds whatever blank lines separate the comment blocks in it, so a count
            // of them emitted in front is that spacing a second time - and since every save
            // rewrites the file, the blank lines accumulated one per save. Three blocks were
            // enough to start it, which is why a two-paragraph header never showed it and a
            // three-paragraph one did.
            allowed_blank_lines = 0;
        } else if !output.is_empty() {
            // At the top of a document the gap between two nodes is held twice: at the end of
            // the text of the node before, and here. Counting only the first lost the blank line
            // whenever the node before was rebuilt rather than given back, since a rebuilt
            // container ends at its brace. Counted here too, the newlines already written are
            // taken off below, so a node given back as read gets nothing added.
            if indent_level == 0 && !trivia_is_whitespace && !after_comments {
                allowed_blank_lines = 0;
            } else if trivia_is_whitespace {
                allowed_blank_lines = allowed_blank_lines.saturating_sub(1);
            }
        }

        let leading = trivia.to_string();
        let existing_run = output.chars().rev().take_while(|&ch| ch == '\n').count();
        let desired_total_newlines = if output.is_empty() {
            allowed_blank_lines
        } else {
            allowed_blank_lines + 1
        };
        let mut prefix_bytes = 0;
        for ch in leading.chars() {
            match ch {
                '\n' | '\r' => {
                    prefix_bytes += ch.len_utf8();
                }
                _ => break,
            }
        }

        let mut rest = leading[prefix_bytes..].replace("\r\n", "\n");
        // A node made from a template carries the template's trivia, and the indent at its end
        // is how deep the template sits, not the node. A list in an entry happened to agree with
        // its template one level down; a list in an entry of that list was written at the
        // template's depth. Left off, the line is indented the way any node without text of its
        // own is - by how deep it actually is.
        let made_from_a_template = node.source_snapshot.as_ref().is_some_and(|snap| {
            matches!(snap.origin, SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone))
        });
        if made_from_a_template {
            let kept = rest.trim_end_matches([' ', '\t']).len();
            rest.truncate(kept);
        }

        // Whitespace trivia keeps the lines it holds past its first newline, and those are blank
        // lines already counted among the node's. Padding the full count in front of them as well
        // wrote each of them twice, and the next parse counted them all again.
        let held_in_rest = if trivia_is_whitespace {
            rest.matches('\n').count()
        } else {
            0
        };
        let allowed_prefix =
            desired_total_newlines.saturating_sub(existing_run + held_in_rest);

        for _ in 0..allowed_prefix {
            output.push('\n');
        }
        // The space before a node read in the middle of a line - after `{ ` or a sibling's `} ` -
        // is no indent. Put on a line of its own, the node stands as deep as it is; given that
        // space instead, it and everything in it were written one space in.
        if trivia_is_whitespace && !trivia.contains('\n') && output.ends_with('\n') {
            rest = unit.repeat(indent_level);
        }

        Self::push_trivia(output, &rest);
        true
    }

    /// The value a node carries because something wrote it, rather than because its template
    /// said so.
    ///
    /// Only an explicit override counts. "Differs from what the template said" would also catch
    /// a formula whose worked-out value naturally differs from the formula it was written as,
    /// and writing that into an entry would freeze a computed number into the document.
    fn value_written_into(node: &OverseerNode) -> Option<&OverseerValue> {
        if !Self::is_explicit_override(node) {
            return None;
        }
        let value = node.parameters.get("value")?;
        // A node carrying parameters of its own needs more than `- name = value` to describe it,
        // and that is a shape this does not attempt.
        if Self::has_parameters_of_its_own(node) || !node.children.is_empty() {
            return None;
        }
        Some(value)
    }

    fn is_explicit_override(node: &OverseerNode) -> bool {
        matches!(
            node.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
            Some(OverseerValue::Boolean(true))
        )
    }

    /// Whether a node has a parameter beside its value that its template did not give it.
    fn has_parameters_of_its_own(node: &OverseerNode) -> bool {
        node.parameters.iter().any(|(k, _)| {
            let key = k.as_str();
            !key.starts_with('_')
                && key != "value"
                && !node.parameters.contains_key(&marks::template_of(key))
        })
    }

    /// The value a child of an instance is written with as `- name = value`, if that says all
    /// there is to say of it: it has a value, nothing else of its own, no body but its template's,
    /// and the value was written over the template's or differs from it.
    fn value_override(node: &OverseerNode) -> Option<&OverseerValue> {
        let value = node.parameters.get("value")?;
        if Self::has_parameters_of_its_own(node) || !Self::has_only_the_templates_body(node) {
            return None;
        }
        let differs_from_template = node
            .parameters
            .get(marks::TEMPLATE_VALUE)
            .is_some_and(|given| given != value);
        (Self::is_explicit_override(node) || differs_from_template).then_some(value)
    }

    /// The value overrides inside a wrapper the template gave, which the instance writes as its
    /// own `- name = value` lines, since an address does not name the wrapper either.
    ///
    /// Down through wrappers and into leaves, and no further: what is hoisted is only true of
    /// something that is effectively the instance's own child, so a node standing for itself
    /// ends the search, whatever is inside it. Without that, a template instance used inside a
    /// wrapper had its own overrides copied into every record: `- input = $(../../amount)` on
    /// each of them, saying something the entry never said and could not have meant.
    fn hoisted_overrides<'a>(node: &'a OverseerNode, out: &mut Vec<(&'a OverseerNode, &'a OverseerValue)>) {
        if let Some(value) = Self::value_override(node) {
            out.push((node, value));
        }
        for child in &node.children {
            let only_a_value_with_the_templates_body = child.parameters.contains_key("value")
                && Self::has_only_the_templates_body(child);
            let stands_for_itself = !child.children.is_empty()
                && !child.is_hierarchy_transparent
                && !only_a_value_with_the_templates_body;
            if !stands_for_itself {
                Self::hoisted_overrides(child, out);
            }
        }
    }

    /// Whether a node writes only what differs from its template: an instance, a list entry
    /// made from one, or something a template gave.
    fn writes_only_overrides(node: &OverseerNode) -> bool {
        node.template().is_some()
            || matches!(
                node.parameters.get(marks::FROM_TEMPLATE),
                Some(OverseerValue::Boolean(true))
            )
            || Self::is_template_derived(node)
    }

    /// Write one child of a node that writes only what differs from its template, and say
    /// whether that took care of it; a child it did not is written in full, as any node is.
    ///
    /// The same rules for a list entry's body and an instance's block. They were once two passes
    /// that had drifted apart, and the block's still dropped what the entry's had learnt to
    /// keep: a value edited in a wrapper of an instance written without a block of its own.
    ///
    /// `level` is the depth of the node; `template_list_entry` says the child is an entry of a
    /// list the template gave, made from the list's own template, which is written in full.
    fn write_instance_child(
        child: &OverseerNode,
        output: &mut String,
        child_indent: &str,
        level: usize,
        unit: &str,
        template_list_entry: bool,
    ) -> Result<bool> {
        if template_list_entry {
            return Ok(false);
        }
        let is_template_child = Self::is_template_derived(child);
        let explicit = Self::is_explicit_override(child);

        if is_template_child && child.is_hierarchy_transparent && !Self::wrapper_holds_a_written_list(child)
        {
            // Values only: a list in the wrapper that the entry wrote into is no
            // `- name = value`, and hoisting the values beside it would skip it. Such a wrapper
            // is written through below, list and values both.
            let mut hoisted = Vec::new();
            Self::hoisted_overrides(child, &mut hoisted);
            if !hoisted.is_empty() {
                Self::start_line(output);
                for (leaf, value) in hoisted {
                    output.push_str(&format!(
                        "{}- {} = {}\n",
                        child_indent,
                        leaf.name,
                        Self::serialize_value_with_node(leaf, value)
                    ));
                }
                return Ok(true);
            }
        }

        // A template child carries no override of its own when a field within it is set, since
        // the mark goes on the field; skipped whole, everything written into it went with it - a
        // write reporting success and changing nothing, as setting a day's target in tracker_v2,
        // two containers below the entry, once did. What is inside is said the way a nested
        // list is: the container named, the overrides inside. A wrapper stands for nothing and
        // is not named, so what is inside it is written as the instance's own, which is what its
        // address says too.
        if is_template_child && !explicit {
            if !child.children.is_empty() && child.node_type == "div" {
                let names_itself = !crate::addressing::is_wrapper(child);
                let (body_indent, body_level) = if names_itself {
                    (format!("{}{}", child_indent, unit), level + 2)
                } else {
                    (child_indent.to_string(), level + 1)
                };
                let mut inside = String::new();
                if Self::write_overrides_inside(child, &mut inside, &body_indent, body_level, unit)? {
                    Self::start_line(output);
                    if names_itself {
                        output.push_str(&format!(
                            "{}{} {} {{\n",
                            child_indent, child.node_type, child.name
                        ));
                    }
                    output.push_str(&inside);
                    if names_itself {
                        output.push_str(&format!("{}}}\n", child_indent));
                    }
                }
            }
            return Ok(true);
        }

        // An instance of another template that the template gave, with something set inside it:
        // the override an edit writes, `- per_100g { - calories = 45 }`, holding only what was
        // set here. Written whole, it repeated the template's reference in every such entry,
        // with the template's own overrides beside it.
        if is_template_child
            && Self::is_a_nested_instance(child)
            && crate::resolver::written_mark(child).is_none()
            && Self::holds_a_marked_edit(child)
        {
            Self::start_line(output);
            Self::write_added(child, output, child_indent, unit, false)?;
            return Ok(true);
        }

        if let Some(value) = Self::value_override(child) {
            Self::start_line(output);
            output.push_str(&format!(
                "{}- {} = {}\n",
                child_indent,
                child.name,
                Self::serialize_value_with_node(child, value)
            ));
            return Ok(true);
        }
        Ok(false)
    }

    /// Leave the output at the start of a line of its own, with no blank or half-written line
    /// before it.
    fn start_line(output: &mut String) {
        Self::drop_trailing_whitespace_line(output);
        Self::trim_trailing_blank_lines(output);
        if !output.ends_with('\n') {
            output.push('\n');
        }
    }

    /// Write what was written inside `node` as the body of an entry override, and say whether
    /// there was anything at all.
    ///
    /// Leaves come out as `- name = value`. A container that stands for itself comes out as a
    /// block naming it, holding the same again - the form an entry already uses for a nested
    /// list. Transparent wrappers are looked straight through, because an address does not name
    /// them and the entry writes their contents as its own. A list something was written into
    /// comes out whole, at `level`, the depth `indent` stands for.
    fn write_overrides_inside(
        node: &OverseerNode,
        output: &mut String,
        indent: &str,
        level: usize,
        unit: &str,
    ) -> Result<bool> {
        let mut wrote = false;
        for child in &node.children {
            if crate::addressing::is_wrapper(child) {
                if Self::write_overrides_inside(child, output, indent, level, unit)? {
                    wrote = true;
                }
                continue;
            }
            if Self::is_a_written_list(child) {
                // Written after a line of its own, as it will stand: into an empty buffer, the
                // spacing rules take it for the top of a file and give it blank lines of its own.
                let mut list = String::from("\n");
                Self::serialize_node_context(child, &mut list, At::level(level, unit))?;
                // Only the line put there: the list's own leading trivia may have taken it already,
                // and cutting a character regardless cut a space off the list's indent.
                output.push_str(list.strip_prefix('\n').unwrap_or(&list));
                wrote = true;
                continue;
            }
            if child.children.is_empty() {
                if let Some(value) = Self::value_written_into(child) {
                    output.push_str(&format!(
                        "{}- {} = {}\n",
                        indent,
                        child.name,
                        Self::serialize_value_with_node(child, value)
                    ));
                    wrote = true;
                }
                continue;
            }
            // Only into a plain container. A node standing for an instance of some other
            // template - `NutriScore quality` inside a meal record - holds its template's own
            // body, and what is in there belongs to that template rather than to this entry.
            // Walking into one copies its formulas into every record that uses it, which says
            // something the entry never said and could not have meant.
            if child.node_type != "div" {
                continue;
            }
            let mut inside = String::new();
            let deeper = format!("{}{}", indent, unit);
            if Self::write_overrides_inside(child, &mut inside, &deeper, level + 1, unit)? {
                output.push_str(&format!("{}{} {} {{\n", indent, child.node_type, child.name));
                output.push_str(&inside);
                output.push_str(&format!("{}}}\n", indent));
                wrote = true;
            }
        }
        Ok(wrote)
    }

    /// A list an entry has written into: it holds records of the entry's own, which no template
    /// supplies, so it is written whole wherever it sits.
    fn is_a_written_list(node: &OverseerNode) -> bool {
        node.node_type == "list"
            && Self::is_explicit_override(node)
    }

    /// Whether a wrapper holds such a list, looking through the wrappers inside it.
    fn wrapper_holds_a_written_list(node: &OverseerNode) -> bool {
        node.children.iter().any(|c| {
            Self::is_a_written_list(c)
                || (crate::addressing::is_wrapper(c) && Self::wrapper_holds_a_written_list(c))
        })
    }

    fn drop_trailing_whitespace_line(buffer: &mut String) {
        loop {
            if buffer.is_empty() {
                return;
            }

            let mut end = buffer.len();
            while end > 0 && buffer.as_bytes()[end - 1] == b'\n' {
                end -= 1;
            }

            if end == 0 {
                buffer.clear();
                return;
            }

            let line_start = buffer[..end]
                .rfind('\n')
                .map(|pos| pos + 1)
                .unwrap_or(0);
            let line = &buffer[line_start..end];

            if line.trim().is_empty() {
                buffer.truncate(line_start);
                continue;
            }

            break;
        }
    }

    /// Take the spaces and tabs off the end of the output.
    fn trim_end_spaces(buffer: &mut String) {
        let kept = buffer.trim_end_matches([' ', '\t']).len();
        buffer.truncate(kept);
    }

    /// Take the blank lines, and the spaces ending the last line, off the end of the output,
    /// keeping the newline that ends it if there was one.
    fn trim_trailing_blank_lines(buffer: &mut String) {
        Self::trim_end_spaces(buffer);
        if buffer.ends_with('\n') {
            buffer.pop();
            Self::trim_end_spaces(buffer);
            buffer.push('\n');
        }
        loop {
            if !buffer.ends_with('\n') || buffer.len() < 2 {
                break;
            }
            let idx = buffer.len() - 1;
            let mut scan = idx;
            let mut only_ws = true;
            while scan > 0 {
                scan -= 1;
                let ch = buffer.as_bytes()[scan] as char;
                if ch == '\n' {
                    break;
                }
                if !ch.is_whitespace() {
                    only_ws = false;
                    break;
                }
            }
            if only_ws {
                buffer.truncate(scan + 1);
            } else {
                break;
            }
        }
    }

    /// Give a node back as its text says, after the trivia read before it.
    ///
    /// A node with no trivia of its own before it, at the start of a line, is given its indent:
    /// the gap before it was read as part of the node before, and that node, given a block it
    /// did not have, wrote the gap after its block, where trimming took it.
    fn replay(output: &mut String, node: &OverseerNode, leading: &str, text: &str, allow: bool, at: At) {
        let emitted = Self::emit_leading_trivia(
            output,
            leading,
            node,
            allow,
            at.level,
            at.in_list_body,
            at.unit,
        );
        if !emitted && !at.in_list_body && output.ends_with('\n') {
            output.push_str(&at.unit.repeat(at.level));
        }
        output.push_str(&text.replace("\r\n", "\n"));
    }

    fn emit_trailing_trivia(snapshot: &Option<std::sync::Arc<NodeSourceSnapshot>>, output: &mut String) {
        if let Some(snap) = snapshot {
            if snap.trailing_trivia().trim().is_empty() {
                return;
            }
            Self::push_trivia(output, snap.trailing_trivia());
        }
    }

    fn should_skip_trailing_trivia(node: &OverseerNode) -> bool {
        let from_template = node.parameters.get(marks::FROM_TEMPLATE);
        matches!(from_template, Some(OverseerValue::Boolean(true)))
    }

    fn emit_trailing_trivia_if_allowed(
        node: &OverseerNode,
        snapshot: &Option<std::sync::Arc<NodeSourceSnapshot>>,
        output: &mut String,
    ) {
        if Self::should_skip_trailing_trivia(node) {
            return;
        }
        Self::emit_trailing_trivia(snapshot, output);
    }

    /// The node's block exactly as authored, braces included.
    ///
    /// `snapshot_block_inner` deliberately returns the text *between* the braces, and gives up
    /// when there is nothing between them - which is every empty block, `{ }` and `{\n}` alike.
    /// The childless branch of the emitter then had nothing to write and produced a bodiless
    /// declaration, quietly dropping the braces from any empty block it reformatted.
    fn snapshot_block_verbatim(snapshot: &NodeSourceSnapshot) -> Option<String> {
        let open = snapshot.open()?;
        let close = snapshot.close()?;
        let span_start = snapshot.span().0;
        let rel_start = open.span.0.checked_sub(span_start)?;
        let rel_end = close.span.1.checked_sub(span_start)?;
        if rel_start >= rel_end || rel_end > snapshot.full_text().len() {
            return None;
        }
        if !snapshot.full_text().is_char_boundary(rel_start)
            || !snapshot.full_text().is_char_boundary(rel_end)
        {
            return None;
        }
        Some(snapshot.full_text()[rel_start..rel_end].replace("\r\n", "\n"))
    }

    /// Whether a block, braces and all, holds nothing but whitespace and comments.
    fn holds_only_trivia(block: &str) -> bool {
        let inner = block.trim();
        let inner = inner.strip_prefix('{').unwrap_or(inner);
        let inner = inner.strip_suffix('}').unwrap_or(inner);
        let mut rest = inner.to_string();
        while let Some(open) = rest.find("/*") {
            match rest[open..].find("*/") {
                Some(close) => rest.replace_range(open..open + close + 2, " "),
                None => rest.truncate(open),
            }
        }
        rest.lines().all(|line| {
            let line = match line.find("//") {
                Some(at) => &line[..at],
                None => line,
            };
            line.trim().is_empty()
        })
    }

    fn snapshot_block_inner(snapshot: &NodeSourceSnapshot) -> Option<String> {
        let (body_start, body_end) = snapshot.body_span()?;
        if body_end <= body_start {
            return None;
        }
        let span_start = snapshot.span().0;
        let rel_start = body_start.saturating_sub(span_start);
        let rel_end = body_end.saturating_sub(span_start);
        if rel_start >= snapshot.full_text().len()
            || rel_end > snapshot.full_text().len()
            || rel_start >= rel_end
        {
            return None;
        }
        let slice = &snapshot.full_text()[rel_start..rel_end];
        let first_newline = slice.find('\n')?;
        let last_newline = slice.rfind('\n')?;
        if last_newline <= first_newline {
            return None;
        }
        let inner = &slice[first_newline + 1..last_newline + 1];
        if inner.trim().is_empty() {
            return None;
        }
        Some(inner.replace("\r\n", "\n"))
    }

    fn is_auto_generated_entry_name(name: &str) -> bool {
        let trimmed = name.trim();
        if let Some((prefix, suffix)) = trimmed.rsplit_once("__") {
            if prefix.is_empty() {
                return false;
            }
            return suffix.chars().all(|c| c.is_ascii_digit());
        }
        false
    }

    fn snapshot_for(node: &OverseerNode) -> Option<std::sync::Arc<NodeSourceSnapshot>> {
        if let Some(snapshot) = node.source_snapshot.clone() {
            return Some(snapshot);
        }
        let found = node.source_id().and_then(|id| SourceRegistry::get(&id));

        // A node that carries an id but whose snapshot has gone is about to be reformatted:
        // it loses its braces, comments, indentation and parameter order. That is invisible
        // in the output - the document simply comes back slightly different - so make it
        // observable on demand. Set OVERSEER_DEBUG_SNAPSHOTS=1 to report each miss.
        if found.is_none() {
            if let Some(id) = node.source_id() {
                if std::env::var("OVERSEER_DEBUG_SNAPSHOTS").is_ok() {
                    eprintln!(
                        "[SNAPSHOT MISS] id={} node={} type={} children={} - will be reformatted",
                        id,
                        if node.name.is_empty() { "(unnamed)" } else { &node.name },
                        node.node_type,
                        node.children.len()
                    );
                }
            }
        }
        found
    }

    fn detect_formatting(nodes: &[OverseerNode], trailing: Option<&str>) -> FormattingPreferences {
        fn visit(
            nodes: &[OverseerNode],
            indent: &mut Option<String>,
            newline: &mut Option<String>,
        ) {
            for node in nodes {
                if indent.is_some() && newline.is_some() {
                    return;
                }
                if let Some(snapshot) = FileOperations::snapshot_for(node) {
                    if indent.is_none() {
                        if let Some(ind) = snapshot.indent_unit().map(str::to_string) {
                            if !ind.is_empty() {
                                *indent = Some(ind);
                            }
                        }
                    }
                    if newline.is_none() {
                        if let Some(nl) = snapshot.newline().map(str::to_string) {
                            if !nl.is_empty() {
                                *newline = Some(nl);
                            }
                        }
                    }
                }
                if indent.is_some() && newline.is_some() {
                    return;
                }
                if !node.children.is_empty() {
                    visit(&node.children, indent, newline);
                }
            }
        }

        let mut indent = None;
        let mut newline = None;
        visit(nodes, &mut indent, &mut newline);
        // A document whose first newline comes after a comment beside its last node.
        if newline.is_none() && trailing.is_some_and(|text| text.contains("\r\n")) {
            newline = Some("\r\n".to_string());
        }

        FormattingPreferences {
            indent_unit: indent.unwrap_or_else(|| "    ".to_string()),
            newline: newline.unwrap_or_else(|| "\n".to_string()),
        }
    }

    fn serialize_node(
        node: &OverseerNode,
        output: &mut String,
        indent_level: usize,
        indent_unit: &str,
    ) -> Result<()> {
        Self::serialize_node_context(node, output, At::level(indent_level, indent_unit))
    }

    fn serialize_node_context(node: &OverseerNode, output: &mut String, at: At) -> Result<()> {
        // A mount's children belong to another file. Loading one fills them in, which changes
        // the node's fingerprint, so the snapshot fast path stops replaying the authored
        // `{ }` and the fallback formatter writes the whole mounted document into the host.
        // Serializing the declaration with an empty body states the invariant directly:
        // whatever a mount is currently holding, none of it is this document's text.
        if node.node_type == "mount" && !node.children.is_empty() {
            return Self::serialize_node_context(&node.without_children(), output, at);
        }

        let at = At {
            unit: if at.unit.is_empty() { "    " } else { at.unit },
            ..at
        };
        let At {
            level: indent_level,
            in_list_body,
            unit: fallback_indent_unit,
            list_indent_hint,
            force_emit_template_children,
        } = at;
        let snapshot = Self::snapshot_for(node);

        let inline_patched = if let Some(snap) = snapshot.as_ref() {
            if matches!(snap.origin, SnapshotOrigin::Parsed) {
                Self::try_inline_patch_snapshot(node, snap)
            } else {
                None
            }
        } else {
            None
        };

        let leading_whitespace_only = snapshot
            .as_ref()
            .map(|snap| !Self::own_leading(snap).is_empty() && Self::own_leading(snap).trim().is_empty())
            .unwrap_or(false);
        // What lies before an entry that was read from the file - a comment, a blank line - is
        // the document's text, and is given back with it. Only an entry the writer made up has
        // trivia that is not its own, and from those only the gap is taken.
        let read_from_the_file = snapshot
            .as_ref()
            .is_some_and(|snap| matches!(snap.origin, SnapshotOrigin::Parsed));
        let allow_snapshot_trivia = !in_list_body || leading_whitespace_only || read_from_the_file;

        // An instance someone has written into is given back as the instance wrote it, with what
        // changed since spliced in: the merged node holds the whole template around what it wrote,
        // and rebuilding the block from that lost every unnamed step, `+` and nested override in it.
        if Self::is_a_written_instance(node) {
            if let Some(snap) = snapshot.as_ref() {
                let unchanged = node.source_fingerprint() == Some(snap.fingerprint)
                    && Self::children_match_snapshots(node);
                let indent = fallback_indent_unit.repeat(indent_level);
                let rewritten = if unchanged {
                    Some(None)
                } else {
                    Self::rewrite_written(node, &indent, fallback_indent_unit, in_list_body)?
                };
                if let Some(rewritten) = rewritten {
                    // An entry dragged here from another depth of a tree is given back at the
                    // depth of the entries around it.
                    let moved = Self::moved_from(snap, in_list_body, list_indent_hint);
                    let leading = match &moved {
                        Some((was, now)) => Self::shift_lines(Self::own_leading(snap), was, now),
                        None => Self::own_leading(snap).to_string(),
                    };
                    let emitted = !leading.is_empty()
                        && Self::emit_leading_trivia(
                            output,
                            &leading,
                            node,
                            allow_snapshot_trivia,
                            indent_level,
                            in_list_body,
                            fallback_indent_unit,
                        );
                    if !emitted {
                        // Its own line, at the indent it was read at, as the trivia would
                        // have put it.
                        let line_start = output.rfind('\n').map(|at| at + 1).unwrap_or(0);
                        if !output[line_start..].trim().is_empty() {
                            Self::trim_end_spaces(output);
                            output.push('\n');
                        } else {
                            output.truncate(line_start);
                        }
                        let own = Self::own_leading(snap)
                            .rsplit('\n')
                            .next()
                            .filter(|last| Self::own_leading(snap).contains('\n') && last.trim().is_empty())
                            .map(|last| last.trim_end_matches('\r').to_string());
                        output.push_str(
                            &own.unwrap_or_else(|| fallback_indent_unit.repeat(indent_level)),
                        );
                    }
                    let text = rewritten
                        .unwrap_or_else(|| snap.full_text().replace("\r\n", "\n"));
                    match moved {
                        Some((_, now)) => output.push_str(&Self::at_indent(&text, now)),
                        None => output.push_str(&text),
                    }
                    return Ok(());
                }
            }
        }

        if force_emit_template_children {
            if let Some(snap) = snapshot.as_ref() {
                // Written to since, it has no fingerprint, and its text says what it held before.
                if matches!(snap.origin, SnapshotOrigin::Parsed)
                    && node.source_fingerprint().is_some()
                    && Self::children_match_snapshots(node)
                {
                    Self::replay(output, node, Self::own_leading(snap), snap.full_text(), allow_snapshot_trivia, at);
                    return Ok(());
                }
            }
        }

        if let (Some(snap), Some(patched_text)) = (snapshot.as_ref(), inline_patched.as_ref()) {
            Self::replay(output, node, Self::own_leading(snap), patched_text, allow_snapshot_trivia, at);
            return Ok(());
        }

        if let (Some(snap), Some(fingerprint)) = (snapshot.as_ref(), node.source_fingerprint()) {
            if matches!(snap.origin, SnapshotOrigin::Parsed)
                && fingerprint == snap.fingerprint
                && Self::children_match_snapshots(node)
            {
                // An entry dragged here from another depth of a tree reads the same, and
                // is given back at the depth of the entries around it.
                if let Some((was, now)) = Self::moved_from(snap, in_list_body, list_indent_hint) {
                    let text = Self::at_indent(&snap.full_text().replace("\r\n", "\n"), now);
                    let leading = Self::shift_lines(Self::own_leading(snap), &was, now);
                    Self::replay(output, node, &leading, &text, allow_snapshot_trivia, at);
                    return Ok(());
                }
                Self::replay(output, node, Self::own_leading(snap), snap.full_text(), allow_snapshot_trivia, at);
                return Ok(());
            }
        }

        let mut emitted_leading_trivia = false;
        if let Some(snap) = snapshot.as_ref() {
            if Self::emit_leading_trivia(
                output,
                Self::own_leading(snap),
                node,
                allow_snapshot_trivia,
                indent_level,
                in_list_body,
                fallback_indent_unit,
            )
            {
                emitted_leading_trivia = true;
            }
        }

        if !emitted_leading_trivia {
            let mut blank_lines_to_emit = node.leading_blank_lines;
            if in_list_body {
                blank_lines_to_emit = 0;
            }
            if !output.is_empty() {
                if indent_level == 0 {
                    blank_lines_to_emit = 0;
                } else {
                    blank_lines_to_emit = blank_lines_to_emit.saturating_sub(1);
                }
            }
            for _ in 0..blank_lines_to_emit {
                output.push('\n');
            }
            if !output.is_empty() && !output.ends_with('\n') {
                    Self::trim_end_spaces(output);
                output.push('\n');
            }
        }

        let snapshot_indent = snapshot
            .as_ref()
            .and_then(|snap| snap.indent_unit().map(str::to_string))
            .filter(|ind| !ind.is_empty());
        let indent = snapshot_indent
            .clone()
            .unwrap_or_else(|| fallback_indent_unit.repeat(indent_level));
        let needs_indent = !emitted_leading_trivia || output.ends_with('\n') || output.is_empty();
        if needs_indent {
            output.push_str(&indent);
        }

        // Handle list-style items which start with '-'
    if in_list_body
            || (indent_level > 0 && node.node_type == "-" && !node.authored_plus)
        {
            // Special handling for real list bodies vs non-list contexts
            // Where the opening of this entry actually lands, which is not always the
            // indent computed above: inside a list body it is lined up with the entries
            // around it. The closing brace has to follow, or an entry opens at one depth
            // and closes at another - which is what a newly added entry did, and why the
            // next save reflowed it and differed from the one before.
            if in_list_body {
                let mut required_indent = snapshot.as_ref().and_then(|snap| {
                    let text = snap.full_text().replace("\r\n", "\n");
                    for line in text.lines() {
                        if line.trim().is_empty() {
                            continue;
                        }
                        if let Some(dash_idx) = line.find('-') {
                            let prefix = &line[..dash_idx];
                            if prefix.chars().all(|c| c == ' ' || c == '\t') {
                                return Some(prefix.to_string());
                            }
                        }
                        break;
                    }
                    None
                });
                if let Some(hint) = list_indent_hint {
                    required_indent = Some(match required_indent {
                        Some(own) if own.len() >= hint.len() => own,
                        _ => hint.to_string(),
                    });
                }
                // Nothing to copy from: no neighbour to line up with, and no text of its own to
                // read one out of. That is the first entry appended to a list, and the honest
                // answer for it is how deep the node actually is - which `indent` already says.
                //
                // Saying it here rather than leaving it unset matters because the entry's line
                // has usually been opened already, at whatever depth the enclosing block left
                // the cursor at. Unset, the correction below had nothing to correct to and the
                // entry stayed where the cursor happened to be: for a list nested inside a
                // template entry, its parent list's depth, two levels short.
                //
                // An indent is kept as the text it is, not as a width: a neighbour's may hold tabs,
                // and counting those as spaces wrote each new entry twice as deep as the last.
                let required_indent = required_indent.unwrap_or_else(|| indent.clone());
                let line_start = output.rfind('\n').map(|idx| idx + 1).unwrap_or(0);
                if output[line_start..].trim().is_empty() {
                    output.truncate(line_start);
                    output.push_str(&required_indent);
                }
                // Determine if this is a simple primitive list item (only when not template-derived)
                let is_template_instance = node.template().is_some()
                    || matches!(
                        node.parameters.get(marks::FROM_TEMPLATE),
                        Some(OverseerValue::Boolean(true))
                    );
                if let Some(value) = node.parameters.get("value") {
                    // Only emit as simple value when NOT a template instance (true primitive lists)
                    if !is_template_instance {
                        output.push_str("- ");
                        output.push_str(&Self::serialize_value_with_node(node, value));
                        output.push('\n');
                        Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                        return Ok(());
                    }
                }
                // Complex/template-based item: emit as "- name { ... }" (name optional) and use the standard child emission (with concise override rules)
                output.push_str("- ");
                // What was stacked on the list's template for this entry, as it was written:
                // `- <Catalog/[apple]> {`.
                if let Some(OverseerValue::Template(stack)) | Some(OverseerValue::String(stack)) =
                    node.parameters.get(crate::bases::STACKED)
                {
                    output.push_str(&format!("<{}> ", stack));
                }
                let entry_name = node.name.trim();
                let has_displayable_name = !entry_name.is_empty()
                    && entry_name != "-"
                    && !Self::is_auto_generated_entry_name(entry_name);
                if has_displayable_name {
                    output.push_str(entry_name);
                    output.push_str(" {\n");
                } else {
                    output.push_str("{\n");
                }
                let body_start = output.len();
                let suppress_template_children = Self::writes_only_overrides(node);
                for child in &node.children {
                    let child_indent = Self::snapshot_for(child)
                        .and_then(|snap| snap.indent_unit().map(str::to_string))
                        .unwrap_or_else(|| fallback_indent_unit.repeat(indent_level + 1));
                    let before = output.len();
                    if suppress_template_children
                        && Self::write_instance_child(
                            child,
                            output,
                            &child_indent,
                            indent_level,
                            fallback_indent_unit,
                            false,
                        )?
                    {
                        Self::write_comments_beside(child, output, before);
                        continue;
                    }
                    // Fallback: serialize child normally inside the block (not as list body)
                    // so field lines and nested blocks render correctly.
                    Self::serialize_node_context(child, output, at.child())?;
                    Self::write_comments_beside(child, output, before);
                }
                if !node.children.is_empty() {
                    let inner = format!("{}{}", required_indent, fallback_indent_unit);
                    Self::write_closing_comments(node, snapshot.as_deref(), output, &inner);
                }
                if node.children.is_empty() {
                    if let Some(body_text) = snapshot
                        .as_ref()
                        .and_then(|snap| Self::snapshot_block_inner(snap))
                    {
                        Self::push_trivia(output, &body_text);
                    }
                }
                // An entry that says nothing of its own - every field the template's - is `- { }`,
                // as an empty list is, rather than a brace on a line of its own.
                if output[body_start..].trim().is_empty() {
                    output.truncate(body_start - 1);
                    output.push_str(" }\n");
                    Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                    return Ok(());
                }
                Self::trim_end_spaces(output);
                if !output.ends_with('\n') {
                    output.push('\n');
                }
                output.push_str(&required_indent);
                output.push_str("}\n");
                Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                return Ok(());
            } else {
                // Non-list context override: allow "- name = value" syntax
                if let Some(value) = node.parameters.get("value") {
                    if !node.name.is_empty() && node.children.is_empty() {
                        output.push_str("- ");
                        output.push_str(&node.name);
                        output.push_str(" = ");
                        output.push_str(&Self::serialize_value_with_node(node, value));
                        output.push('\n');
                        Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                        return Ok(());
                    }
                }
                // Non-list context override: named nested block "- name { ... }"
                if !node.name.is_empty() && !node.children.is_empty() {
                    output.push_str("- ");
                    output.push_str(&node.name);
                    output.push_str(" {\n");
                    for child in &node.children {
                        let before = output.len();
                        Self::serialize_node_context(child, output, at.child())?;
                        Self::write_comments_beside(child, output, before);
                    }
                    let inner = format!("{}{}", indent, fallback_indent_unit);
                    Self::write_closing_comments(node, snapshot.as_deref(), output, &inner);
                    output.push_str(&format!("{}}}\n", indent));
                    Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                    return Ok(());
                }
                // Else: fall through to normal serialization
            }
        } else {
            // For children that belong to a list entry object (parent emitted as "- {")
            // we want each field line to start as a list-style override "- name = value" when possible.
            if in_list_body {
                // In list bodies, if this is a simple value field or a parameter-only node with value,
                // write as an inline override: "- name = value" and return.
                if let Some(val) = node.parameters.get("value") {
                    if !node.name.is_empty() && node.children.is_empty() {
                        output.push_str("- ");
                        output.push_str(&node.name);
                        output.push_str(" = ");
                        output.push_str(&Self::serialize_value_with_node(node, val));
                        output.push('\n');
                        Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                        return Ok(());
                    }
                }
                // Otherwise, for structural children, use '-' as the node type marker
                output.push('-');
            } else {
                // Handle node type or template path
                if let Some(template_path) = node.template() {
                    output.push_str(&format!("<{}>", template_path));
                } else if let Some(OverseerValue::Template(tpl)) =
                    node.parameters.get(marks::TEMPLATE_ORIGIN)
                {
                    output.push_str(&format!("<{}>", tpl));
                } else if Self::is_a_list_override(node) {
                    output.push('-');
                } else if node.authored_plus {
                    // `+` stands where the type does, and alone when the type is inferred.
                    output.push('+');
                    let inferred = node.node_type == "-"
                        || matches!(
                            node.parameters.get(marks::ORIGINAL_TYPE),
                            Some(OverseerValue::String(t)) if t == "-"
                        );
                    if !inferred {
                        output.push_str(&node.node_type);
                    }
                } else {
                    // Check if this node had its type resolved and restore original
                    if let Some(OverseerValue::String(original_type)) =
                        node.parameters.get(marks::ORIGINAL_TYPE)
                    {
                        if original_type == "-" {
                            output.push('-');
                        } else {
                            output.push_str(original_type);
                        }
                    } else {
                        // Use "-" for type-inferred nodes, otherwise use the actual type
                        if node.node_type == "-"
                            || node.name == "-"
                        {
                            output.push('-');
                        } else {
                            output.push_str(&node.node_type);
                        }
                    }
                }
            }

            // Handle node name - skip if it's "-" (unnamed node marker) or if it's auto-defaulted (name == type)
            if !node.name.is_empty() && node.name != "-" {
                // If the name is exactly the same as the type, treat it as auto-defaulted and omit it.
                let auto_defaulted = node.name == node.node_type;
                if !auto_defaulted {
                    output.push(' ');
                    output.push_str(&node.name);
                }
            }
        }

        // Handle parameters (excluding the special 'value' parameter for fields)
        //
        // Parameters that still say what the header said keep its text - line breaks, spacing
        // and all - since a change to the node's entries is no reason to reformat its header.
        let kept_params = snapshot
            .as_ref()
            .and_then(|snap| snap.parameters())
            .filter(|slice| Self::params_said(slice.text) == Self::params_now(node))
            .map(|slice| slice.text.replace("\r\n", "\n"));
        if let Some(params) = kept_params.or_else(|| Self::render_params(node)) {
            output.push(' ');
            output.push_str(&params);
        }

        // Handle body (value assignment, block, both, or nothing)
        //
        // A node may carry a value *and* a body: `int done (...) = 0 { on change { ... } }`.
        // This used to take the value branch and drop the children on the floor, silently -
        // the serializer half of why a field could not have a handler. The value is written
        // here and, when there are children, the block arm below writes them.
        let assigned = node
            .parameters
            .get("value")
            .map(|value| Self::serialize_value_with_node(node, value));
        if let Some(text) = &assigned {
            output.push_str(&format!(" = {}", text));
        }
        if assigned.is_some() && node.children.is_empty() {
            output.push('\n');
        } else if node.children.is_empty() {
            // Replay the authored block, braces and all. A node that had no block at all
            // still gets none - the absence of an envelope in the snapshot is what says so,
            // and inventing braces would be just as much of a change as dropping them.
            //
            // Only a block that held nothing to begin with, though - whitespace, comments. One
            // that held entries and has lost them all is not the block that was authored, and
            // replaying it put back exactly what had been taken out: removing the last entry of
            // a list answered Ok and left the file as it was.
            let authored = snapshot
                .as_ref()
                .and_then(|snap| Self::snapshot_block_verbatim(snap));
            if authored.as_deref().is_some_and(|block| !Self::holds_only_trivia(block)) {
                output.push_str(" {\n");
                let inner = format!("{}{}", indent, fallback_indent_unit);
                Self::write_closing_comments(node, snapshot.as_deref(), output, &inner);
                output.push_str(&indent);
                output.push('}');
            } else if let Some(block) = authored {
                let spacer = snapshot
                    .as_ref()
                    .map(|snap| snap.header_trailing())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(" ")
                    .replace("\r\n", "\n");
                output.push_str(&spacer);
                output.push_str(&block);
            } else if let Some(body_text) = snapshot
                .as_ref()
                .and_then(|snap| Self::snapshot_block_inner(snap))
            {
                Self::push_trivia(output, &body_text);
            }
            output.push('\n');
        } else {
            let mut header_trailing = if let Some(snap) = snapshot.as_ref() {
                let trailing = if !snap.header_trailing().is_empty() {
                    snap.header_trailing().replace("\r\n", "\n")
                } else {
                    let header_start = snap.header_span().0.saturating_sub(snap.span().0);
                    let header_end = snap.header_span().1.saturating_sub(snap.span().0);
                    if header_end <= snap.full_text().len() && header_start < header_end {
                        let header_text = &snap.full_text()[header_start..header_end];
                        let mut whitespace_start = header_text.len();
                        for (idx, ch) in header_text.char_indices().rev() {
                            if ch.is_whitespace() {
                                whitespace_start = idx;
                            } else {
                                break;
                            }
                        }
                        if whitespace_start < header_text.len() {
                            let whitespace = &header_text[whitespace_start..];
                            whitespace.replace("\r\n", "\n")
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    }
                };
                if trailing.is_empty() {
                    " ".to_string()
                } else {
                    trailing
                }
            } else {
                " ".to_string()
            };
            if !node.children.is_empty() {
                let trimmed = header_trailing.trim_start();
                if trimmed.starts_with('}') {
                    header_trailing = " ".to_string();
                }
            }
            // A node read without a block - `<Card> c` - is given one when something is written
            // into it, and what followed its header is the gap to the next node, up to its indent,
            // not the space before a brace. Written there, the brace went on a line of its own; it
            // goes after the block instead.
            let mut gap_after_block = None;
            if assigned.is_none()
                && snapshot
                    .as_ref()
                    .is_some_and(|snap| snap.open().is_none())
            {
                // Short of a newline it is the space before a comment, which is written with it.
                gap_after_block = Some(std::mem::replace(&mut header_trailing, " ".to_string()))
                    .filter(|gap| gap.contains('\n'));
            }
            // With a value already written, the snapshot's header trailing is the whitespace
            // that sat before the `=` - replaying it here would put it after the value instead.
            if assigned.is_some() {
                header_trailing = " ".to_string();
            }
            let before_block = output.len();
            output.push_str(&header_trailing);

            let open_fragment = snapshot
                .as_ref()
                .and_then(|snap| snap.open())
                .map(|slice| {
                    slice.text.replace("\r\n", "\n")
                })
                .unwrap_or_else(|| "{".to_string());
            let open_fragment_text = open_fragment;
            let open_fragment_start = output.len();
            output.push_str(&open_fragment_text);
            let mut open_fragment_adjusted = false;
            let mut ensure_open_fragment_multiline = |output: &mut String| {
                if !open_fragment_adjusted {
                    output.truncate(open_fragment_start);
                    let mut adjusted = open_fragment_text.replace("\r\n", "\n");
                    if let Some(pos) = adjusted.rfind('{') {
                        adjusted.truncate(pos + 1);
                    } else {
                        adjusted.clear();
                        adjusted.push('{');
                    }
                    if let Some((snap, open)) = snapshot.as_ref().and_then(|snap| Some((snap, snap.open()?))) {
                        let beside = Self::comments_beside(snap.backing().0, open.span.1);
                        adjusted.push_str(&beside.replace("\r\n", "\n"));
                    }
                    adjusted.push('\n');
                    output.push_str(&adjusted);
                    open_fragment_adjusted = true;
                } else if !output.ends_with('\n') {
                    output.push('\n');
                }
            };
            let mut inline_consumed_children: usize = 0;
            let mut open_fragment_needs_multiline = false;
            // The line after `{` copied as it was read holds the node's own `}` when the block
            // closes on that line, and the closing brace is then not written a second time.
            let mut close_written_inline = false;
            if let Some(snap) = snapshot.as_ref() {
                if let Some(open_slice) = snap.open() {
                    let open_end = open_slice.span.1.saturating_sub(snap.span().0);
                    if open_end < snap.full_text().len() {
                        let remainder = &snap.full_text()[open_end..];
                        if let Some(newline_idx) = remainder.find('\n') {
                            if newline_idx > 0 {
                                let inline_segment = &remainder[..newline_idx];
                                if inline_segment.chars().any(|c| !c.is_whitespace()) {
                                    let inline_start_abs = snap.span().0 + open_end;
                                    let inline_end_abs = (inline_start_abs + newline_idx + 1)
                                        .min(snap.span().0 + snap.full_text().len());
                                    let close_on_line = snap.close().is_some_and(
                                        |close| close.span.0 >= inline_start_abs && close.span.0 < inline_end_abs,
                                    );

                                    let mut inline_child_records: Vec<(usize, std::sync::Arc<NodeSourceSnapshot>)> = Vec::new();
                                    for (idx, child) in node.children.iter().enumerate() {
                                        if let Some(child_snap) = Self::snapshot_for(child) {
                                            let start = child_snap.span().0;
                                            if start >= inline_end_abs {
                                                break;
                                            }
                                            let end = child_snap.span().1;
                                            if start >= inline_start_abs && end <= inline_end_abs {
                                                inline_child_records.push((idx, child_snap));
                                            } else {
                                                break;
                                            }
                                        } else {
                                            inline_child_records.clear();
                                            break;
                                        }
                                    }

                                    if inline_child_records.is_empty() {
                                        let trimmed_inline = inline_segment.trim();
                                        let has_structural_children = !node.children.is_empty();
                                        let should_skip_inline = has_structural_children
                                            && trimmed_inline.starts_with('}')
                                            && trimmed_inline
                                                .chars()
                                                .all(|c| c == '}' || c.is_whitespace());
                                        if has_structural_children {
                                            open_fragment_needs_multiline = true;
                                        } else if !should_skip_inline {
                                            let normalized = inline_segment.replace("\r\n", "\n");
                                            output.push_str(&normalized);
                                            if !output.ends_with('\n') {
                                                output.push('\n');
                                            }
                                            close_written_inline = close_on_line;
                                        } else {
                                            open_fragment_needs_multiline = true;
                                        }
                                    } else {
                                        // A child counts as changed when anything under it did: a
                                        // list given an entry keeps its own fingerprint, and copying
                                        // the line as it was read lost the entry.
                                        let any_changed = inline_child_records.iter().any(|(idx, child_snap)| {
                                            let child = &node.children[*idx];
                                            match child.source_fingerprint() {
                                                Some(fp) => {
                                                    fp != child_snap.fingerprint
                                                        || !Self::children_match_snapshots(child)
                                                }
                                                None => true,
                                            }
                                        });

                                        let mut consumed_inline_children = false;
                                        if any_changed {
                                            if let Some(patched) = Self::reconstruct_inline_segment(
                                                node,
                                                snap,
                                                inline_start_abs,
                                                inline_end_abs,
                                                &inline_child_records,
                                            ) {
                                                output.push_str(&patched);
                                                consumed_inline_children = true;
                                            } else {
                                                open_fragment_needs_multiline = true;
                                            }
                                        } else {
                                            let normalized = inline_segment.replace("\r\n", "\n");
                                            output.push_str(&normalized);
                                            consumed_inline_children = true;
                                        }

                                        if consumed_inline_children {
                                            if !output.ends_with('\n') {
                                                output.push('\n');
                                            }
                                            inline_consumed_children = inline_child_records.len();
                                            close_written_inline = close_on_line;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Children under a list node are list-body items (render as '-')
            let children_in_list_body = node.node_type == "list";
            let mut list_indent_hints: VecDeque<String> = VecDeque::new();
            let mut last_list_indent_hint: Option<String> = None;
            if children_in_list_body {
                if let Some(snap) = snapshot.as_ref() {
                    if let Some(body_text) = Self::snapshot_block_inner(snap) {
                        let mut depth: i32 = 0;
                        for line in body_text.lines() {
                            if line.trim().is_empty() {
                                continue;
                            }
                            let content = line.trim_start_matches([' ', '\t']);
                            if depth == 0 && content.starts_with("- {") {
                                list_indent_hints
                                    .push_back(line[..line.len() - content.len()].to_string());
                            }
                            let open_count = content.chars().filter(|c| *c == '{').count() as i32;
                            let close_count = content.chars().filter(|c| *c == '}').count() as i32;
                            depth += open_count;
                            depth -= close_count;
                            if depth < 0 {
                                depth = 0;
                            }
                        }
                    }
                    // An empty list has no entry to line up with, and an entry dragged into it
                    // from another depth was otherwise left at its old one. Its entries belong
                    // one step in from the list's own line: the indent it was read at, or, for a
                    // list read in the middle of a line, the one it is written at now.
                    if list_indent_hints.is_empty() && matches!(snap.origin, SnapshotOrigin::Parsed) {
                        last_list_indent_hint = Some(format!("{}{}", indent, fallback_indent_unit));
                    }
                }
                // Nor has a list with no text of its own - one an entry left to its template
                // until now - and its entries stand one step in from the line it is written on.
                if list_indent_hints.is_empty() && last_list_indent_hint.is_none() {
                    let line = Self::line_indent_at(output, open_fragment_start);
                    last_list_indent_hint = Some(format!("{}{}", line, fallback_indent_unit));
                }
            }
            let suppress_template_children = Self::writes_only_overrides(node);
            let mut inline_consumed = inline_consumed_children;
            for child in &node.children {
                if inline_consumed > 0 {
                    inline_consumed -= 1;
                    continue;
                }
                if open_fragment_needs_multiline {
                    ensure_open_fragment_multiline(output);
                    open_fragment_needs_multiline = false;
                    Self::trim_trailing_blank_lines(output);
                }
                let child_indent = Self::snapshot_for(child)
                    .and_then(|snap| snap.indent_unit().map(str::to_string))
                    .unwrap_or_else(|| fallback_indent_unit.repeat(indent_level + 1));
                let is_template_list_entry = node.node_type == "list"
                    && matches!(
                        node.parameters.get("entry"),
                        Some(OverseerValue::Template(entry_type))
                            if crate::bases::reference(entry_type).name == child.node_type
                    );
                let before = output.len();
                if suppress_template_children
                    && Self::write_instance_child(
                        child,
                        output,
                        &child_indent,
                        indent_level,
                        fallback_indent_unit,
                        is_template_list_entry,
                    )?
                {
                    Self::write_comments_beside(child, output, before);
                    continue;
                }
                let current_list_hint = if children_in_list_body {
                    if let Some(hint) = list_indent_hints.pop_front() {
                        last_list_indent_hint = Some(hint);
                    }
                    last_list_indent_hint.as_deref()
                } else {
                    None
                };
                Self::serialize_node_context(
                    child,
                    output,
                    At {
                        in_list_body: children_in_list_body,
                        list_indent_hint: current_list_hint,
                        force_emit_template_children: is_template_list_entry,
                        ..at.child()
                    },
                )?;
                Self::trim_trailing_blank_lines(output);
                Self::write_comments_beside(child, output, before);
            }
            if !close_written_inline {
                let inner = format!("{}{}", indent, fallback_indent_unit);
                Self::write_closing_comments(node, snapshot.as_deref(), output, &inner);
            }

            // Read without a block, `<Kind> kind`, and with nothing to write in one: what it holds
            // is its template's, and only its own line changed.
            let nothing_written = output[open_fragment_start..].trim() == "{"
                && snapshot
                    .as_ref()
                    .is_some_and(|snap| snap.open().is_none() && matches!(snap.origin, SnapshotOrigin::Parsed));
            if nothing_written {
                output.truncate(before_block);
                output.push('\n');
                if let Some(gap) = gap_after_block {
                    Self::push_trivia(output, &gap);
                }
                Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);
                return Ok(());
            }

            let close_fragment = snapshot
                .as_ref()
                .and_then(|snap| snap.close())
                .map(|slice| {
                    slice.text.replace("\r\n", "\n")
                })
                .unwrap_or_else(|| format!("{}}}", indent));
            let close_needs_indent = close_fragment
                .chars()
                .next()
                .map(|c| !c.is_whitespace())
                .unwrap_or(false);
            if !close_written_inline {
                if output.ends_with('\n') && close_needs_indent {
                    output.push_str(&indent);
                }
                output.push_str(&close_fragment);
            }
            if !output.ends_with('\n') {
                output.push('\n');
            }
            if let Some(gap) = gap_after_block {
                Self::push_trivia(output, &gap);
            }
        }

        Self::emit_trailing_trivia_if_allowed(node, &snapshot, output);

        Ok(())
    }

    /// A node's own parameters as written in its header, `(k=v, ...)`, or nothing when it has none.
    fn render_params(node: &OverseerNode) -> Option<String> {
        let regular_params = Self::collect_serializable_params(node);
        if regular_params.is_empty() {
            return None;
        }
        let params_str: Vec<String> = regular_params
            .iter()
            .map(|(k, v)| {
                let value_str = if k.as_str() == "entry" {
                    match v {
                        OverseerValue::String(s) => s.clone(),
                        OverseerValue::Template(t) => format!("<{}>", t),
                        other => Self::serialize_value_with_node(node, other),
                    }
                } else {
                    Self::serialize_value_with_node(node, v)
                };
                format!("{}={}", k, value_str)
            })
            .collect();
        Some(format!("({})", params_str.join(", ")))
    }

    /// A template instance, or a list entry made from one, whose block can be given back as it
    /// was written: it was parsed from this document and has a block of its own to splice into.
    /// A calendar or a grid needs none: its cells are told from its template's only here, and the
    /// first one written is what gives it a block - see `rewrite_written`.
    fn is_a_written_instance(node: &OverseerNode) -> bool {
        matches!(
            node.parameters.get(marks::FROM_TEMPLATE),
            Some(OverseerValue::Boolean(true))
        ) && Self::snapshot_for(node).is_some_and(|snap| {
            let without_a_block = snap.open().is_none() && snap.close().is_none() && snap.value().is_none();
            matches!(snap.origin, SnapshotOrigin::Parsed)
                && ((snap.open().is_some() && snap.close().is_some())
                    || (without_a_block && matches!(node.node_type.as_str(), "calendar" | "grid" | "array")))
        })
    }

    /// Whether a node came from a template: it carries a `_template_*` marker.
    ///
    /// Every `_template_*` marker is left by a template, on what it made - a parameter it gave
    /// (`_template_label`), or the node itself (`_template_node`). Styles used to be copied from a
    /// container onto everything inside it with the same marker, and a group inside a coloured
    /// template read as wholly the template's: the meal card's twenty-three lines were written
    /// back as `div (layout="horizontal", margin=0) {}`. Nothing is copied that way now, so the
    /// marker means what it says again.
    fn is_template_derived(node: &OverseerNode) -> bool {
        node.parameters.keys().any(|k| marks::is_template_key(k))
    }

    /// Whether the walk goes through a node: an unnamed one, or one the address does not name.
    /// The resolver's `walk_paths` answers the same question.
    ///
    /// Never a field: it holds a value, not nodes to walk to. A field named after its type - a
    /// request's `text text` - looks unnamed, and walked through, a value set on it was not
    /// written at all.
    fn walked_through(node: &OverseerNode) -> bool {
        node.node_type != "list"
            && !Self::holds_a_value(node)
            && (node.is_hierarchy_transparent || node.name.is_empty() || node.name == node.node_type)
    }

    fn holds_a_value(node: &OverseerNode) -> bool {
        Self::is_a_field_type(node.kind())
    }

    /// Whether a node of this type is a field, holding a value of its own.
    pub(crate) fn is_a_field_type(node_type: &str) -> bool {
        const FIELDS: [&str; 13] = [
            "string", "text", "textbox", "int", "float", "bool", "checkbox", "date", "timestamp", "tags",
            "enum", "image", "audio",
        ];
        FIELDS.contains(&node_type)
    }

    /// What was set on a node the template gave, rather than inherited with it: a value written
    /// as an override, or a parameter that no longer carries its template's marker.
    fn holds_an_edit_of_its_own(node: &OverseerNode) -> bool {
        // Whatever writes to a node clears the fingerprint it was read with. One that still
        // matches holds what it was given, override flags and all: a template's own instances
        // set those too, and a copy of the template resolved after it was copied keeps them.
        let untouched = Self::snapshot_for(node)
            .is_some_and(|snap| node.source_fingerprint() == Some(snap.fingerprint));
        if untouched {
            return false;
        }
        Self::value_set_since(node) || !Self::collect_serializable_params(node).is_empty()
    }

    /// Whether a node the template gave holds a value set on it since. The override flag alone
    /// does not say so: a template's own overrides carry it too, into every copy of the template
    /// below the copy's first level. A value set since also no longer is the template's - its
    /// marker taken off by the action that set it, or differing from it when the page set it.
    fn value_set_since(node: &OverseerNode) -> bool {
        if !Self::is_explicit_override(node) {
            return false;
        }
        let Some(value) = node.parameters.get("value") else {
            return false;
        };
        match node.parameters.get(marks::TEMPLATE_VALUE) {
            Some(given) => given != value,
            None => true,
        }
    }

    /// The pieces of a block: what it wrote itself, found wherever the walk put it, and what has
    /// been set since on what the template gave, placed after the written element before it.
    ///
    /// `up` counts the unnamed nodes passed on the way down, so a written element is taken only by
    /// the block that wrote it - a `- notes` written on the instance stays the instance's even
    /// when the walk also matched the unnamed `div` it sits in. Edits are taken only by the
    /// nearest written node above them (`take_edits`), so that none is written twice.
    ///
    /// Below a node no block of this document wrote, what the walk marked was written by the
    /// template's own instances, and is the template's: `marks` is then false, and such a node is
    /// read as any other the template gave.
    fn gather_block<'a>(
        children: &'a [OverseerNode],
        up: usize,
        take_edits: bool,
        marks: bool,
        anchor: &mut Option<usize>,
        pieces: &mut Vec<BlockPiece<'a>>,
    ) {
        for child in children {
            // A mark on a copy of a template's node was put there by the template's own block -
            // the `- fibre = 1` of a `<Nutrients> per_100g { ... }` an entry's template holds,
            // merged with the entry's `- per_100g { ... }` before the two were resolved as one.
            // It has no place in this block's text, and is read as anything else the template gave.
            let mark = crate::resolver::written_mark(child).filter(|_| !Self::is_a_templates_copy(child));
            if let (true, Some((at, child_up))) = (marks, mark) {
                if child_up == up {
                    pieces.push(BlockPiece::Written(at, child));
                    *anchor = Some(at);
                }
                // Written by a block nearer to it, or by this one: either way what it holds is
                // that block's, except what this block put through it on its way down.
                if Self::walked_through(child) {
                    Self::gather_block(&child.children, up + 1, false, marks, anchor, pieces);
                }
                continue;
            }
            // What a mount brought in is the mounted file's. When that file is made from a base
            // it holds overrides of its own, which read here as edits, and the whole of it was
            // written into the document as `- FOODS { ... }`. A mount this block wrote is taken
            // above, by its mark, and its declaration alone is written.
            if child.node_type == "mount" {
                continue;
            }
            let given = Self::is_template_derived(child) || mark.is_some();
            // An instance of another template is its own block, written from what was set in it -
            // unless it has no name: then it is layout only, as an unnamed div is, no step of any
            // address, and what the block wrote through it is this block's. Written as a block of
            // its own, it came out as `- Section { ... }`, a step the file never had, beside the
            // override the document had written through it.
            if Self::walked_through(child)
                && given
                && (crate::addressing::is_wrapper(child)
                    || !matches!(
                        child.parameters.get(marks::FROM_TEMPLATE),
                        Some(OverseerValue::Boolean(true))
                    ))
            {
                Self::gather_block(&child.children, up + 1, take_edits, marks, anchor, pieces);
                continue;
            }
            if take_edits && Self::was_set_since(child, given) {
                pieces.push(BlockPiece::Added(*anchor, child));
            }
        }
    }

    /// Whether a node's text is a template's, copied with it, rather than this document's own.
    fn is_a_templates_copy(node: &OverseerNode) -> bool {
        Self::snapshot_for(node).is_some_and(|snap| {
            matches!(
                snap.origin,
                SnapshotOrigin::Synthetic(SyntheticSnapshotKind::TemplateClone)
            )
        })
    }

    /// Whether a node no block wrote holds something that has to be written now: an edit of its
    /// own or one inside it, a list given records, or a node made at runtime.
    fn was_set_since(node: &OverseerNode, given: bool) -> bool {
        if !given || Self::is_a_written_list(node) {
            return true;
        }
        if node.node_type == "list" {
            return false;
        }
        if Self::holds_an_edit_of_its_own(node) {
            return true;
        }
        if Self::is_a_nested_instance(node) {
            return Self::holds_a_marked_edit(node);
        }
        let mut anchor = None;
        let mut inner = Vec::new();
        Self::gather_block(&node.children, 0, true, false, &mut anchor, &mut inner);
        !inner.is_empty()
    }

    /// An instance of another template, inside what a template gave. What is inside it is that
    /// template's and its instance's own overrides, which carry every mark an edit would; walked
    /// into, they were copied into every record that used it - `- input = $(../../amount)` on
    /// each, saying something the entry never said.
    fn is_a_nested_instance(node: &OverseerNode) -> bool {
        matches!(
            node.parameters.get(marks::FROM_TEMPLATE),
            Some(OverseerValue::Boolean(true))
        )
    }

    /// Whether a node, or one inside it, was written to here rather than given by a template.
    fn holds_a_marked_edit(node: &OverseerNode) -> bool {
        matches!(
            node.parameters.get(EDITED_HERE),
            Some(OverseerValue::Boolean(true))
        ) || node.children.iter().any(Self::holds_a_marked_edit)
    }

    /// The pieces inside a nested instance: only what holds an edit marked as made here, found
    /// through the nodes the address does not name.
    fn gather_marked<'a>(children: &'a [OverseerNode], pieces: &mut Vec<BlockPiece<'a>>) {
        for child in children {
            if !Self::holds_a_marked_edit(child) || child.node_type == "mount" {
                continue;
            }
            if Self::walked_through(child) {
                Self::gather_marked(&child.children, pieces);
            } else {
                pieces.push(BlockPiece::Added(None, child));
            }
        }
    }

    /// An entry's text, its first line already placed, with the lines after it moved in or out
    /// to stand under `indent`. Its closing brace says where it was written: an entry dragged to
    /// another depth of a tree keeps its old lines, and would otherwise land with only its first
    /// line at the new depth. A line that begins inside a string is part of the string's value
    /// and stays as it is, as does any line not as deep as the entry was.
    fn at_indent(text: &str, indent: &str) -> String {
        // What follows the closing brace - the layout up to the next node - stays as it is.
        let (text, tail) = text.split_at(text.trim_end().len());
        let Some((_, last)) = text.rsplit_once('\n') else {
            return format!("{}{}", text, tail);
        };
        let was = &last[..last.len() - last.trim_start().len()];
        if !last[was.len()..].starts_with('}') || was == indent {
            return format!("{}{}", text, tail);
        }
        let mut out = String::with_capacity(text.len() + tail.len());
        let mut in_string = false;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            match line.strip_prefix(was) {
                Some(rest) if i > 0 && !in_string => {
                    out.push_str(indent);
                    out.push_str(rest);
                }
                _ => out.push_str(line),
            }
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if in_string => {
                        chars.next();
                    }
                    '"' => in_string = !in_string,
                    '/' if !in_string && chars.peek() == Some(&'/') => break,
                    _ => {}
                }
            }
        }
        out.push_str(tail);
        out
    }

    /// The indent an entry was read at and the one the entries of the list it now stands in
    /// have, when the two differ: an entry dragged to another depth of a tree.
    fn moved_from<'a>(
        snap: &NodeSourceSnapshot,
        in_list_body: bool,
        list_indent_hint: Option<&'a str>,
    ) -> Option<(String, &'a str)> {
        let now = list_indent_hint.filter(|_| in_list_body)?;
        let (_, was) = snap.leading_trivia().rsplit_once('\n')?;
        let was = was.trim_end_matches('\r');
        (was.trim().is_empty() && was != now).then(|| (was.to_string(), now))
    }

    /// Every line after the first that starts with `was` starting with `now` instead.
    fn shift_lines(text: &str, was: &str, now: &str) -> String {
        text.split('\n')
            .enumerate()
            .map(|(i, line)| match line.strip_prefix(was) {
                Some(rest) if i > 0 => format!("{}{}", now, rest),
                _ => line.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The indent of the line a node begins, or nothing for one in the middle of a line, or on
    /// the first line of a text that begins in the middle of one.
    fn own_line_indent(text: &str, at: usize) -> Option<String> {
        let line_start = text[..at].rfind('\n')? + 1;
        text[line_start..at]
            .trim_matches([' ', '\t'])
            .is_empty()
            .then(|| text[line_start..at].to_string())
    }

    /// Open up a body written on one line, `{ - a = 1 - b = 2 }`, that has been given something
    /// taking lines of its own: each of `kept`, the places where what it still holds begins, on a
    /// line, and the brace on the line its node began. As `{ }` is opened by its first entry.
    fn open_up(
        full: &str,
        (open_end, close): (usize, usize),
        kept: &[usize],
        (inner, indent): (&str, &str),
        replacements: &mut Vec<(usize, usize, String)>,
    ) {
        let grows = replacements
            .iter()
            .any(|(s, e, with)| *s >= open_end && *e <= close && with.contains('\n'));
        if full[open_end..close].contains('\n') || !grows {
            return;
        }
        let mut gap = |at: usize, indent: &str| {
            let from = full[..at].trim_end().len().max(open_end);
            replacements.push((from, at, format!("\n{}", indent)));
        };
        for at in kept {
            gap(*at, inner);
        }
        gap(close, indent);
    }

    fn line_indent_at(text: &str, at: usize) -> String {
        let line_start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
        text[line_start..]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }

    /// The text of a node a block wrote, with what changed in it since written in, or nothing
    /// when it reads the same. `None` from the outer option means it cannot be said by splicing.
    ///
    /// `entry` says the node is an entry of the list whose body is being rebuilt, and is rebuilt
    /// as one, `- { ... }`. An entry the list's window left out of view is held as it was read -
    /// typed `-`, with no template behind it, under the name its place gives it - and rebuilt as
    /// any other node, it came out as `- Day__2 { ... }`: an override of an entry of that name,
    /// which no list has, in place of the entry it was.
    fn rewrite_written(
        node: &OverseerNode,
        indent: &str,
        unit: &str,
        entry: bool,
    ) -> Result<Option<Option<String>>> {
        let Some(snap) = Self::snapshot_for(node) else {
            return Ok(None);
        };
        if !matches!(snap.origin, SnapshotOrigin::Parsed) {
            return Ok(None);
        }
        let unchanged_self = node.source_fingerprint() == Some(snap.fingerprint);
        // What a mount holds is the mounted file's, never this block's text: a mount the block
        // wrote is as it was read while its header says what it said. Its children read as
        // pieces added to a block the mount never wrote, `- FOOD (source=...)` with no braces, so
        // the block could not be spliced, and neither could any block around it: the document
        // was written again from what it resolved to, and lost its root's name and the mount.
        if node.node_type == "mount" {
            if let Some(header) = snap.parameters() {
                if Self::params_said(header.text) == Self::params_now(node) {
                    return Ok(Some(None));
                }
            }
        }
        // An override whose value has been taken back - a viewer's day, kept out of the file -
        // says nothing any more, and goes.
        if !unchanged_self
            && snap.value().is_some()
            && snap.open().is_none()
            && !node.parameters.contains_key("value")
        {
            return Ok(Some(Some(String::new())));
        }
        // What is not the template's - a `+` element, one that matched nothing, a list and its
        // records, another instance - is written as any other node is.
        let own_kind = !Self::is_a_written_instance(node)
            && (!Self::is_template_derived(node)
                || node.node_type == "list"
                || matches!(
                    node.parameters.get(marks::FROM_TEMPLATE),
                    Some(OverseerValue::Boolean(true))
                ));
        if own_kind {
            if unchanged_self && Self::children_match_snapshots(node) {
                return Ok(Some(None));
            }
            if node.node_type == "list" {
                if let Some(text) = Self::rewrite_list(node, &snap, indent, unit)? {
                    return Ok(Some(text));
                }
            }
            if node.children.is_empty() {
                if let Some(text) = Self::rebuild_child_with_updated_value(node, &snap) {
                    return Ok(Some(Some(text.replace("\r\n", "\n"))));
                }
            }
            let mut text = String::from("\n");
            let level = indent.len() / unit.len().max(1);
            let at = if entry {
                At {
                    in_list_body: true,
                    list_indent_hint: Some(indent),
                    ..At::level(level, unit)
                }
            } else {
                At::level(level, unit)
            };
            Self::serialize_node_context(node, &mut text, at)?;
            // The trivia around the node stays where it is in the block's text; only the node's
            // own text is replaced.
            let mut text = text.trim().to_string();
            let leading = Self::own_leading(&snap).trim();
            if !leading.is_empty() && text.starts_with(leading) {
                text = text[leading.len()..].trim_start().to_string();
            }
            let trailing = snap.trailing_trivia().trim();
            if !trailing.is_empty() && text.ends_with(trailing) {
                text = text[..text.len() - trailing.len()].trim_end().to_string();
            }
            return Ok(Some(Some(text)));
        }

        // Spliced in the text as it was read, whose spans these are; line ends are evened out
        // once the text is whole.
        let full = snap.full_text().to_string();
        let base = snap.span().0;
        let rel = |abs: usize| abs.checked_sub(base).filter(|r| *r <= full.len());
        let mut replacements: Vec<(usize, usize, String)> = Vec::new();

        if !unchanged_self {
            match Self::own_line_changes(node, &snap, full.len()) {
                Some(changes) => replacements.extend(changes),
                None => return Ok(None),
            }
        }

        // The block.
        let mut anchor = None;
        let mut pieces = Vec::new();
        Self::gather_block(&node.children, 0, true, true, &mut anchor, &mut pieces);
        let inner_indent = pieces
            .iter()
            .find_map(|piece| match piece {
                BlockPiece::Written(_, child) => Self::snapshot_for(child)
                    .and_then(|s| rel(s.span().0))
                    .and_then(|at| Self::own_line_indent(&full, at)),
                BlockPiece::Added(..) => None,
            })
            .unwrap_or_else(|| format!("{}{}", indent, unit));
        let mut ends: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        let mut kept: Vec<usize> = Vec::new();
        for piece in &pieces {
            let BlockPiece::Written(at, child) = piece else { continue };
            let Some(child_snap) = Self::snapshot_for(child) else {
                return Ok(None);
            };
            let (Some(s), Some(e)) = (rel(child_snap.span().0), rel(child_snap.span().1)) else {
                return Ok(None);
            };
            if s >= e || e > full.len() {
                return Ok(None);
            }
            // A node's text runs on to where the next one starts; the layout after it is the
            // block's, and stays where it is whatever replaces the node.
            let e = s + full[s..e].trim_end().len();
            // What is added after it goes after the comments beside it too.
            ends.insert(*at, e + Self::comments_beside(&full, e).len());
            match Self::rewrite_written(child, &inner_indent, unit, false)? {
                None => return Ok(None),
                Some(None) => kept.push(s),
                Some(Some(text)) => {
                    if !text.trim().is_empty() {
                        kept.push(s);
                    }
                    replacements.push(Self::replacing(&full, s, e, &text));
                }
            }
        }
        let added: Vec<(Option<usize>, &OverseerNode)> = pieces
            .iter()
            .filter_map(|piece| match piece {
                BlockPiece::Added(anchor, child) => Some((*anchor, *child)),
                BlockPiece::Written(..) => None,
            })
            .collect();
        if !added.is_empty() && snap.open().is_none() && snap.value().is_none() {
            // Written without a block, `calendar Days (...)`, and given one by the first thing
            // written into it: the first note on any day of such a calendar was written as `{ }`,
            // the note gone.
            let Some(header_end) = rel(snap.header_span().1) else {
                return Ok(None);
            };
            let mut block = String::from(" {\n");
            for (_, child) in &added {
                Self::write_added(child, &mut block, &inner_indent, unit, false)?;
            }
            block.push_str(indent);
            block.push('}');
            let at = full[..header_end].trim_end().len();
            replacements.push((at, at, block));
        } else if !added.is_empty() {
            let (Some(open), Some(close)) = (
                snap.open(),
                snap.close(),
            ) else {
                return Ok(None);
            };
            let (Some(open_end), Some(close_start)) = (rel(open.span.1), rel(close.span.0)) else {
                return Ok(None);
            };
            let mut by_place: Vec<(usize, String)> = Vec::new();
            for (anchor, child) in &added {
                let mut text = String::new();
                Self::write_added(child, &mut text, &inner_indent, unit, false)?;
                let at = match anchor {
                    Some(a) => match ends.get(a) {
                        Some(e) => *e,
                        None => return Ok(None),
                    },
                    None => open_end + Self::comments_beside(&full, open_end).len(),
                };
                by_place.push((at, text));
            }
            let body_is_empty = full[open_end..close_start].trim().is_empty();
            if body_is_empty {
                // `{ }` opened up: the additions on lines of their own, and the brace closed on the
                // line its node began.
                let mut body = String::from("{\n");
                for (_, text) in &by_place {
                    body.push_str(text);
                }
                body.push_str(indent);
                body.push('}');
                let Some(open_start) = rel(open.span.0) else {
                    return Ok(None);
                };
                let Some(close_end) = rel(close.span.1) else {
                    return Ok(None);
                };
                replacements.push((open_start, close_end, body.trim_end_matches('\n').to_string()));
                // `}` ends the block's text; what follows in a close slice is not ours to keep.
                let close_tail = &full[close_start..close_end];
                if let Some(brace) = close_tail.find('}') {
                    if brace + 1 < close_tail.len() {
                        let last = replacements.last_mut().unwrap();
                        last.2.push_str(&close_tail[brace + 1..]);
                    }
                }
            } else {
                for (at, text) in by_place {
                    // Each on a line of its own, after the line of what it follows.
                    let line = format!("\n{}", text.trim_end_matches('\n'));
                    replacements.push((at, at, line));
                }
            }
        }

        if let (Some(open), Some(close)) = (snap.open(), snap.close()) {
            if let (Some(open_end), Some(close)) = (rel(open.span.1), rel(close.span.0)) {
                if !full[open_end..close].trim().is_empty() {
                    Self::open_up(&full, (open_end, close), &kept, (&inner_indent, indent), &mut replacements);
                }
            }
        }
        if replacements.is_empty() {
            return Ok(Some(None));
        }
        // Applied from the end, so the spans before each one stay where they were; insertions at
        // one place keep the order they were made in.
        let mut order: Vec<usize> = (0..replacements.len()).collect();
        order.sort_by(|a, b| {
            replacements[*b]
                .0
                .cmp(&replacements[*a].0)
                .then_with(|| b.cmp(a))
        });
        let mut text = full.clone();
        for i in order {
            let (s, e, ref with) = replacements[i];
            text.replace_range(s..e, with);
        }
        if let Some((open_end, close_start)) = Self::body_emptied(&full, &text, &snap, &replacements) {
            // A cell's `- A1 { ... }` whose every override was taken back - a viewer's value,
            // kept out of the file - says nothing any more, and goes as an override's value
            // does. What it sat in, emptied by that, closes up to `{ }` as it was written.
            if Self::is_an_override_block(node) {
                return Ok(Some(Some(String::new())));
            }
            text.replace_range(open_end..close_start, " ");
        }
        Ok(Some(Some(text.replace("\r\n", "\n"))))
    }

    /// Where a block's body now lies in its rewritten text, when the replacements took everything
    /// out of a body that held something as it was read.
    fn body_emptied(
        full: &str,
        text: &str,
        snap: &NodeSourceSnapshot,
        replacements: &[(usize, usize, String)],
    ) -> Option<(usize, usize)> {
        let base = snap.span().0;
        let rel = |abs: usize| abs.checked_sub(base).filter(|r| *r <= full.len());
        let open_end = rel(snap.open()?.span.1)?;
        let close_start = rel(snap.close()?.span.0)?;
        if open_end > close_start || full[open_end..close_start].trim().is_empty() {
            return None;
        }
        // Each replacement moves what comes after it by how much it grew; one inside the body
        // moves only its close.
        let mut new_open_end = open_end as isize;
        let mut new_close_start = close_start as isize;
        for (s, e, with) in replacements {
            let grew = with.len() as isize - (*e as isize - *s as isize);
            if *e <= open_end {
                new_open_end += grew;
                new_close_start += grew;
            } else if *s >= open_end && *e <= close_start {
                new_close_start += grew;
            } else if *s < close_start {
                // A replacement across a brace: the body cannot be told apart any more.
                return None;
            }
        }
        let open_end = usize::try_from(new_open_end).ok()?;
        let close_start = usize::try_from(new_close_start).ok()?;
        let body = text.get(open_end..close_start)?;
        body.trim().is_empty().then_some((open_end, close_start))
    }

    /// A block an instance wrote into something its template gave - a grid's cell, a named div
    /// of an entry - rather than a node standing for itself or an entry of a list.
    fn is_an_override_block(node: &OverseerNode) -> bool {
        matches!(
            node.parameters.get(marks::TEMPLATE_NODE),
            Some(OverseerValue::Boolean(true))
        ) && !matches!(
            node.parameters.get(marks::FROM_TEMPLATE),
            Some(OverseerValue::Boolean(true))
        ) && node.node_type != "list"
    }

    /// What changed in a node's own line since it was written - its header's parameters and its
    /// value - as replacements in its text. `None` when the text cannot say where.
    fn own_line_changes(
        node: &OverseerNode,
        snap: &NodeSourceSnapshot,
        len: usize,
    ) -> Option<Vec<(usize, usize, String)>> {
        let base = snap.span().0;
        let rel = |abs: usize| abs.checked_sub(base).filter(|r| *r <= len);
        let mut replacements = Vec::new();
        // The header's parameters, when what they say has changed.
        let now = Self::render_params(node);
        let was = snap.parameters();
        let said = was.map(|slice| Self::params_said(slice.text));
        let current = Self::params_now(node);
        if said.as_ref() != Some(&current) && !(said.is_none() && current.is_empty()) {
            match (was, now) {
                (Some(slice), now) => {
                    let (Some(s), Some(e)) = (rel(slice.span.0), rel(slice.span.1)) else {
                        return None;
                    };
                    replacements.push((s, e, now.unwrap_or_default()));
                }
                (None, Some(now)) => {
                    let after = snap
                        .name()
                        .or(snap.type_token())
                        .or(snap.template());
                    let at = after.and_then(|slice| rel(slice.span.1))?;
                    replacements.push((at, at, format!(" {}", now)));
                }
                (None, None) => {}
            }
        }
        // The value, when it was written here and is no longer what was written.
        if let (Some(slice), Some(value)) = (snap.value(), node.parameters.get("value")) {
            if !node.parameters.contains_key(marks::TEMPLATE_VALUE) {
                let text = Self::serialize_value_with_node(node, value);
                if text != slice.text {
                    let (Some(s), Some(e)) = (rel(slice.span.0), rel(slice.span.1)) else {
                        return None;
                    };
                    replacements.push((s, e, text));
                }
            }
        }
        Some(replacements)
    }

    /// A list an instance wrote, with its entries given back from their own text: each one that
    /// changed spliced in where it stands, and one added since put after the entry before it.
    /// `None` when the entries no longer stand in the order they were written, or one was taken
    /// out - the list is then written as any list is.
    fn rewrite_list(
        node: &OverseerNode,
        snap: &NodeSourceSnapshot,
        indent: &str,
        unit: &str,
    ) -> Result<Option<Option<String>>> {
        // Spliced in the text as it was read, whose spans these are; line ends are evened out
        // once the text is whole.
        let full = snap.full_text().to_string();
        let base = snap.span().0;
        let rel = |abs: usize| abs.checked_sub(base).filter(|r| *r <= full.len());
        let (Some(open), Some(close)) = (
            snap.open(),
            snap.close(),
        ) else {
            return Ok(None);
        };
        let (Some(open_end), Some(close_start)) = (rel(open.span.1), rel(close.span.0)) else {
            return Ok(None);
        };
        let Some(mut replacements) = Self::own_line_changes(node, snap, full.len()) else {
            return Ok(None);
        };
        let written_from = |child: &OverseerNode| {
            Self::snapshot_for(child)
                .filter(|s| matches!(s.origin, SnapshotOrigin::Parsed))
                .and_then(|s| Some((rel(s.span().0)?, rel(s.span().1)?)))
        };
        let entry_indent = node
            .children
            .iter()
            .filter_map(&written_from)
            .find_map(|(s, _)| Self::own_line_indent(&full, s))
            .unwrap_or_else(|| format!("{}{}", indent, unit));
        let Some(close_brace) = full[close_start..].find('}').map(|at| close_start + at) else {
            return Ok(None);
        };
        // The text an entry has now: its own, with what changed spliced in, or one added since
        // written as any entry is.
        let entry_text = |child: &OverseerNode, span: Option<(usize, usize)>| -> Result<Option<String>> {
            match span {
                Some((s, e)) => Ok(match Self::rewrite_written(child, &entry_indent, unit, true)? {
                    None => None,
                    Some(None) => Some(Self::at_indent(full[s..e].trim_end(), &entry_indent)),
                    Some(Some(text)) => Some(Self::at_indent(text.trim_end(), &entry_indent)),
                }),
                None => {
                    let mut text = String::from("\n");
                    let tabs = entry_indent.matches('\t').count();
                    let level = tabs + (entry_indent.len() - tabs) / unit.len().max(1);
                    Self::serialize_node_context(
                        child,
                        &mut text,
                        At {
                            in_list_body: true,
                            list_indent_hint: Some(&entry_indent),
                            ..At::level(level, unit)
                        },
                    )?;
                    Ok(Some(Self::at_indent(text.trim(), &entry_indent)))
                }
            }
        };
        let spans: Vec<Option<(usize, usize)>> = node.children.iter().map(written_from).collect();
        let written: Vec<(usize, usize)> = spans.iter().flatten().copied().collect();
        let in_order = written.windows(2).all(|pair| pair[0].1 <= pair[1].0);
        if !in_order {
            // Moved or sorted: the entries in their new order, each as its own text.
            let mut body = String::new();
            for (child, span) in node.children.iter().zip(spans.iter()) {
                let Some(text) = entry_text(child, *span)? else {
                    return Ok(None);
                };
                // Each with what stands above it and beside it.
                let above = Self::snapshot_for(child)
                    .filter(|_| span.is_some())
                    .map(|s| Self::own_leading(&s).to_string())
                    .unwrap_or_default();
                match Self::before_as_written(child, &above) {
                    Some(above) => body.push_str(&format!("{}{}", above, text)),
                    None => body.push_str(&format!("{}\n{}{}", above.trim_end(), entry_indent, text)),
                }
                body.push_str(&span.and_then(|_| Self::comments_beside_node(child)).unwrap_or_default());
            }
            body.push_str(&Self::comments_closing(node, snap).unwrap_or_default());
            body.push_str(&format!("\n{}", indent));
            replacements.push((open_end, close_brace, body));
            let mut text = full.clone();
            replacements.sort_by_key(|replacement| std::cmp::Reverse(replacement.0));
            for (s, e, with) in replacements {
                text.replace_range(s..e, &with);
            }
            return Ok(Some(Some(text.replace("\r\n", "\n"))));
        }
        // What lies between two entries is layout or a comment, unless an entry that stood there
        // has been taken out: then what came after that entry stays, and with no comment there
        // only the layout before the next one.
        let closing_gap = |from: usize, to: usize| -> Option<(usize, usize, String)> {
            let gap = &full[from..to];
            if Self::holds_only_trivia(gap) {
                return None;
            }
            let after = Self::after_the_nodes(gap).filter(|after| !after.trim().is_empty());
            let kept = after
                .or_else(|| gap.rfind('\n').map(|at| &gap[at..]))
                .unwrap_or(" ")
                .to_string();
            Some((from, to, kept))
        };
        let mut kept: Vec<usize> = Vec::new();
        let mut previous_end = open_end + Self::comments_beside(&full, open_end).len();
        for (child, span) in node.children.iter().zip(spans.iter()) {
            match span {
                Some((s, e)) => {
                    let (s, e) = (*s, s + full[*s..*e].trim_end().len());
                    if let Some(removed) = closing_gap(previous_end, s) {
                        replacements.push(removed);
                    }
                    kept.push(s);
                    match Self::rewrite_written(child, &entry_indent, unit, true)? {
                        None => return Ok(None),
                        Some(None) => {}
                        Some(Some(text)) => replacements.push(Self::replacing(&full, s, e, &text)),
                    }
                    previous_end = e + Self::comments_beside(&full, e).len();
                }
                None => {
                    let Some(text) = entry_text(child, None)? else {
                        return Ok(None);
                    };
                    replacements.push((previous_end, previous_end, format!("\n{}{}", entry_indent, text)));
                }
            }
        }
        if let Some(removed) = closing_gap(previous_end, close_brace) {
            replacements.push(removed);
        }
        if previous_end == open_end && full[open_end..close_start].trim().is_empty() {
            // `{ }` given its first entries: opened up, and closed on the line the list began.
            let added: Vec<String> = replacements
                .iter()
                .filter(|(s, e, _)| *s == open_end && *e == open_end)
                .map(|(_, _, line)| line.clone())
                .collect();
            if !added.is_empty() {
                replacements.retain(|(s, e, _)| !(*s == open_end && *e == open_end));
                let (Some(open_start), Some(close_end)) = (rel(open.span.0), rel(close.span.1)) else {
                    return Ok(None);
                };
                let tail = full[close_start..close_end]
                    .find('}')
                    .map(|brace| full[close_start + brace + 1..close_end].to_string())
                    .unwrap_or_default();
                replacements.push((
                    open_start,
                    close_end,
                    format!("{{{}\n{}}}{}", added.concat(), indent, tail),
                ));
            }
        }
        if !full[open_end..close_brace].trim().is_empty() {
            Self::open_up(&full, (open_end, close_brace), &kept, (&entry_indent, indent), &mut replacements);
        }
        if replacements.is_empty() {
            return Ok(Some(None));
        }
        let mut order: Vec<usize> = (0..replacements.len()).collect();
        order.sort_by(|a, b| {
            replacements[*b]
                .0
                .cmp(&replacements[*a].0)
                .then_with(|| b.cmp(a))
        });
        let mut text = full.clone();
        for i in order {
            let (s, e, ref with) = replacements[i];
            text.replace_range(s..e, with);
        }
        Ok(Some(Some(text.replace("\r\n", "\n"))))
    }

    /// `text` in place of what lies between `s` and `e`; nothing, with the line it stood on, when
    /// the node has gone.
    fn replacing(full: &str, s: usize, e: usize, text: &str) -> (usize, usize, String) {
        let text = text.trim_end();
        if !text.is_empty() {
            return (s, e, text.to_string());
        }
        // A comment beside it keeps the line.
        if !Self::comments_beside(full, e).is_empty() {
            let comment = full.len() - full[e..].trim_start_matches([' ', '\t']).len();
            return (s, comment, String::new());
        }
        let line_start = full[..s].rfind('\n').map(|at| at + 1).unwrap_or(0);
        if line_start > 0 && full[line_start..s].trim().is_empty() {
            let from = if full[..line_start - 1].ends_with('\r') {
                line_start - 2
            } else {
                line_start - 1
            };
            return (from, e, String::new());
        }
        // In the middle of a line it goes with the space before it.
        let before = full[..s].trim_end_matches([' ', '\t']).len();
        (if full[e..].starts_with([' ', '\t']) { before } else { s }, e, String::new())
    }

    /// A node no block wrote, as the override that says what was set on it since: `- name = value`
    /// for a field, the container named with the same again inside for one that holds edits, and
    /// a node made at runtime or a list given records written whole.
    ///
    /// Inside an instance a template holds, only what was marked as edited here is written
    /// (`only_marked`): the rest carries the template's own overrides.
    fn write_added(
        node: &OverseerNode,
        output: &mut String,
        indent: &str,
        unit: &str,
        only_marked: bool,
    ) -> Result<()> {
        let given = Self::is_template_derived(node) || crate::resolver::written_mark(node).is_some();
        if !given || node.node_type == "list" {
            let mut text = String::from("\n");
            Self::serialize_node_context(node, &mut text, At::level(indent.len() / unit.len().max(1), unit))?;
            output.push_str(indent);
            output.push_str(text.trim_start());
            if !output.ends_with('\n') {
                output.push('\n');
            }
            return Ok(());
        }
        let mut anchor = None;
        let mut inner = Vec::new();
        let only_marked = only_marked || Self::is_a_nested_instance(node);
        if only_marked {
            Self::gather_marked(&node.children, &mut inner);
        } else {
            Self::gather_block(&node.children, 0, true, false, &mut anchor, &mut inner);
        }
        output.push_str(indent);
        // A div says what it is, as an entry already writes one; anything else is matched by name.
        if node.node_type == "div" && !inner.is_empty() {
            output.push_str(&format!("div {}", node.name));
        } else {
            output.push_str(&format!("- {}", node.name));
        }
        if let Some(params) = Self::render_params(node) {
            output.push(' ');
            output.push_str(&params);
        }
        if let (true, Some(value)) = (Self::value_set_since(node), node.parameters.get("value")) {
            output.push_str(&format!(" = {}", Self::serialize_value_with_node(node, value)));
        }
        if inner.is_empty() {
            output.push('\n');
            return Ok(());
        }
        output.push_str(" {\n");
        let deeper = format!("{}{}", indent, unit);
        for piece in inner {
            if let BlockPiece::Added(_, child) = piece {
                Self::write_added(child, output, &deeper, unit, only_marked)?;
            }
        }
        output.push_str(indent);
        output.push_str("}\n");
        Ok(())
    }

    /// The parameters a header's text says, by name, as the parser reads them.
    fn params_said(text: &str) -> Vec<(crate::types::Name, OverseerValue)> {
        let probe = format!("div probe {} {{\n}}\n", text);
        let Ok((_, nodes)) = crate::parser::parse_document(&probe) else {
            return Vec::new();
        };
        let Some(node) = nodes.first() else {
            return Vec::new();
        };
        let mut said: Vec<(crate::types::Name, OverseerValue)> = node
            .parameters
            .iter()
            .filter(|(k, _)| !k.starts_with('_'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        said.sort_by(|a, b| a.0.cmp(&b.0));
        said
    }

    fn params_now(node: &OverseerNode) -> Vec<(crate::types::Name, OverseerValue)> {
        let mut now: Vec<(crate::types::Name, OverseerValue)> = Self::collect_serializable_params(node)
            .into_iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        now.sort_by(|a, b| a.0.cmp(&b.0));
        now
    }

    fn try_inline_patch_snapshot(
        node: &OverseerNode,
        snapshot: &NodeSourceSnapshot,
    ) -> Option<String> {
        // A list's entries keep the text they were read from, and a list that has lost one since
        // still holds it in its own: patched, the entry taken out came back. Its entries are
        // written one by one instead, each from its own text.
        if node.node_type == "list" && node.children.iter().any(Self::is_a_written_instance) {
            return None;
        }
        for (idx, child) in node.children.iter().enumerate() {
            if let Some(original_idx) = child.child_original_index() {
                if original_idx != idx {
                    return None;
                }
            } else if child.source_fingerprint().is_none() {
                return None;
            }
        }

        let mut replacements: Vec<(usize, usize, String)> = Vec::new();
        let mut any_changed = false;
        let mut text_search_offset: usize = 0;

        for (idx, child) in node.children.iter().enumerate() {
            let child_snap = match Self::snapshot_for(child) {
                Some(s) => s,
                None => {
                    return None;
                }
            };
            let child_changed = match child.source_fingerprint() {
                Some(fp) => {
                    if fp != child_snap.fingerprint {
                        true
                    } else {
                        !Self::children_match_snapshots(child)
                    }
                }
                None => true,
            };
            if !child_changed {
                continue;
            }

            let (rel_start, rel_end) = if child_snap.span().0 == 0 && child_snap.span().1 == 0 {
                match Self::locate_child_span_by_text(snapshot, child_snap.full_text(), text_search_offset) {
                    Some((start, end)) => (start, end),
                    None => {
                        if matches!(child_snap.origin, SnapshotOrigin::Synthetic(_)) {
                            return None;
                        }
                        return None;
                    }
                }
            } else {
                let start = match child_snap.span().0.checked_sub(snapshot.span().0) {
                    Some(val) => val,
                    None => {
                        return None;
                    }
                };
                let end = match child_snap.span().1.checked_sub(snapshot.span().0) {
                    Some(val) => val,
                    None => {
                        return None;
                    }
                };
                (start, end)
            };
            if rel_start >= rel_end || rel_end > snapshot.full_text().len() {
                return None;
            }

            if let Some(replacement_text) =
                Self::rebuild_child_with_updated_value(&node.children[idx], &child_snap)
            {
                replacements.push((rel_start, rel_end, replacement_text));
                text_search_offset = rel_end.max(text_search_offset);
                any_changed = true;
                continue;
            }

            let rendered = if let Some(simple) = Self::serialize_inline_simple_field(&node.children[idx]) {
                simple
            } else {
                Self::try_inline_patch_snapshot(&node.children[idx], &child_snap)?
            };
            let original_segment = &snapshot.full_text()[rel_start..rel_end];
            let mut leading_end = 0;
            for (byte_idx, ch) in original_segment.char_indices() {
                if ch.is_whitespace() {
                    leading_end = byte_idx + ch.len_utf8();
                    continue;
                }
                break;
            }
            let leading = &original_segment[..leading_end];

            let mut tail_start = original_segment.len();
            for (byte_idx, ch) in original_segment.char_indices().rev() {
                if !ch.is_whitespace() {
                    tail_start = byte_idx + ch.len_utf8();
                    break;
                }
            }
            let trailing = &original_segment[tail_start..];

            let mut replacement = rendered;
            let mut replacement_leading_trim = 0;
            for (byte_idx, ch) in replacement.char_indices() {
                if ch.is_whitespace() {
                    replacement_leading_trim = byte_idx + ch.len_utf8();
                    continue;
                }
                break;
            }
            if replacement_leading_trim > 0 {
                replacement.drain(..replacement_leading_trim);
            }

            let trimmed_len = replacement
                .trim_end_matches(|c: char| c.is_whitespace())
                .len();
            replacement.truncate(trimmed_len);

            if !leading.is_empty() {
                replacement.insert_str(0, leading);
            }
            if !trailing.is_empty() {
                replacement.push_str(trailing);
            }
            replacements.push((rel_start, rel_end, replacement));
            text_search_offset = rel_end.max(text_search_offset);
            any_changed = true;
        }

        if !any_changed || replacements.is_empty() {
            return None;
        }

        replacements.sort_by_key(|replacement| std::cmp::Reverse(replacement.0));
        let mut patched_text = snapshot.full_text().to_string();
        for (start, end, replacement) in replacements {
            if replacement.contains('\n') && snapshot.full_text()[start..end].contains("\r\n") {
                let normalized = replacement.replace('\n', "\r\n");
                patched_text.replace_range(start..end, &normalized);
            } else {
                patched_text.replace_range(start..end, &replacement);
            }
        }
        Some(patched_text)
    }

    fn locate_child_span_by_text(
        snapshot: &NodeSourceSnapshot,
        child_text: &str,
        search_start: usize,
    ) -> Option<(usize, usize)> {
        if child_text.is_empty() {
            return None;
        }
        if search_start > snapshot.full_text().len() {
            return None;
        }
        let haystack = &snapshot.full_text()[search_start..];
        match haystack.find(child_text) {
            Some(pos) => {
                let abs_start = search_start + pos;
                let abs_end = abs_start + child_text.len();
                Some((abs_start, abs_end))
            }
            None => None,
        }
    }

    fn children_match_snapshots(node: &OverseerNode) -> bool {
        node.children.iter().all(|child| {
            if let Some(child_snap) = Self::snapshot_for(child) {
                match child.source_fingerprint() {
                    Some(fp) if fp == child_snap.fingerprint => Self::children_match_snapshots(child),
                    _ => false,
                }
            } else {
                false
            }
        })
    }

    fn collect_serializable_params(node: &OverseerNode) -> Vec<(&crate::types::Name, &OverseerValue)> {
        let mut params: Vec<(&crate::types::Name, &OverseerValue)> = Vec::new();
        for (key, value) in &node.parameters {
            let key_str = key.as_str();
            if key_str == "value" || key_str.starts_with('_') {
                continue;
            }

            let template_marker = marks::template_of(key_str);
            if node.parameters.contains_key(&template_marker) {
                continue;
            }

            params.push((key, value))
        }
        // Parameters live in a HashMap, so their iteration order is meaningless. Sorting by
        // name at least makes output deterministic, but it also rewrites every declaration
        // the moment a node is reformatted - `(source=..., lazy=false)` comes back as
        // `(lazy=false, source=...)`. The parser records the authored order for exactly this
        // reason; anything it did not record keeps the alphabetical fallback.
        params.sort_by(|a, b| {
            let rank = |key: &crate::types::Name| {
                node.param_order
                    .iter()
                    .position(|k| k == key)
                    .unwrap_or(usize::MAX)
            };
            rank(a.0).cmp(&rank(b.0)).then_with(|| a.0.cmp(b.0))
        });
        params
    }

    /// Whether everything under this node came with it from the template, so that writing it as
    /// a value alone loses nothing.
    ///
    /// A value written to a field the template gives a body - `enum stage = "filed" { on change
    /// {...} }` - is still only a value. The body is the template's to say, and every entry has it
    /// without stating it. Asking only whether there were children wrote the override out as
    /// `enum stage = "ready" {}`, a declaration of its own, as soon as a stage was picked on an
    /// entry that had not stated one.
    fn has_only_the_templates_body(node: &OverseerNode) -> bool {
        node.children.iter().all(|c| {
            Self::is_template_derived(c) && !Self::is_explicit_override(c)
        })
    }

    fn serialize_inline_simple_field(node: &OverseerNode) -> Option<String> {
        // An instance the document declared, `<Num> n`, is no override of its parent's: written as
        // `- n = 5` it would lose the template it is made from. One a template holds has the
        // template's mark as well, and is overridden as any field of it is.
        if node.parameters.contains_key(marks::TEMPLATE_ORIGIN) && !node.parameters.contains_key(marks::TEMPLATE_NODE) {
            return None;
        }

        // See `has_only_the_templates_body`. Only for an override: a node that is no override
        // and has children is a declaration, whoever supplied them.
        if !node.children.is_empty() {
            let overridden = Self::is_explicit_override(node);
            if !overridden || !Self::has_only_the_templates_body(node) {
                return None;
            }
            if let Some(value) = node.parameters.get("value") {
                if !node.name.is_empty() && node.name != "-" {
                    let rendered_value = Self::serialize_value_with_node(node, value);
                    return Some(format!("- {} = {}", node.name, rendered_value));
                }
            }
            return None;
        }

        if let Some(snapshot) = Self::snapshot_for(node) {
            if let Some(body_text) = Self::snapshot_block_inner(&snapshot) {
                if !body_text.trim().is_empty() {
                    return None;
                }
            }
        }

        if let Some(value) = node.parameters.get("value") {
            let is_template_override = matches!(
                node.parameters.get(marks::TEMPLATE_NODE),
                Some(OverseerValue::Boolean(true))
            ) || Self::is_explicit_override(node) || node.parameters.contains_key(marks::TEMPLATE_VALUE);

            if is_template_override && !node.name.is_empty() && node.name != "-" {
                let rendered_value = Self::serialize_value_with_node(node, value);
                return Some(format!("- {} = {}", node.name, rendered_value));
            }
        }

        let mut out = String::new();
        if let Some(template_path) = node.template() {
            out.push_str(&format!("<{}>", template_path));
        } else if let Some(OverseerValue::Template(tpl)) = node.parameters.get(marks::TEMPLATE_ORIGIN)
        {
            out.push_str(&format!("<{}>", tpl));
        } else if Self::is_a_list_override(node) {
            out.push('-');
        } else if let Some(OverseerValue::String(original_type)) =
            node.parameters.get(marks::ORIGINAL_TYPE)
        {
            if original_type == "-" {
                out.push('-');
            } else {
                out.push_str(original_type);
            }
        } else if node.node_type == "-"
            || node.name == "-"
        {
            out.push('-');
        } else {
            out.push_str(&node.node_type);
        }

        if !node.name.is_empty() && node.name != "-" {
            let auto_defaulted = node.name == node.node_type;
            if !auto_defaulted {
                out.push(' ');
                out.push_str(&node.name);
            }
        }

        let regular_params = Self::collect_serializable_params(node);
        if !regular_params.is_empty() {
            out.push_str(" (");
            let params_str: Vec<String> = regular_params
                .iter()
                .map(|(k, v)| {
                    let value_str = if k.as_str() == "entry" {
                        match v {
                            OverseerValue::String(s) => s.clone(),
                            OverseerValue::Template(t) => format!("<{}>", t),
                            other => Self::serialize_value_with_node(node, other),
                        }
                    } else {
                        Self::serialize_value_with_node(node, v)
                    };
                    format!("{}={}", k, value_str)
                })
                .collect();
            out.push_str(&params_str.join(", "));
            out.push(')');
        }

        if let Some(val) = node.parameters.get("value") {
            out.push_str(" = ");
            out.push_str(&Self::serialize_value_with_node(node, val));
        }

        // A childless node may still have been authored with an empty block - `div x { }`,
        // or a mount whose body is empty by definition. Nothing above emits braces, so
        // without this the node comes back as a bare declaration and the braces are gone.
        // It still parses, which is why the loss went unnoticed and compounded over saves.
        if let Some(snapshot) = Self::snapshot_for(node) {
            if let Some(block) = Self::snapshot_block_verbatim(&snapshot) {
                let spacer = if snapshot.header_trailing().is_empty() {
                    " ".to_string()
                } else {
                    snapshot.header_trailing().replace("\r\n", "\n")
                };
                out.push_str(&spacer);
                out.push_str(&block);
            }
        }

        Some(out)
    }

    fn rebuild_child_with_updated_value(
        node: &OverseerNode,
        snapshot: &NodeSourceSnapshot,
    ) -> Option<String> {
        let value_slice = snapshot.value()?;
        let value_param = node.parameters.get("value")?;

        let rel_start = value_slice.span.0.checked_sub(snapshot.span().0)?;
        let rel_end = value_slice.span.1.checked_sub(snapshot.span().0)?;
        if rel_start >= rel_end {
            return None;
        }

        if rel_end > snapshot.full_text().len() {
            return None;
        }

        let mut updated_text = snapshot.full_text().to_string();
        if rel_end > updated_text.len() {
            return None;
        }

        let new_value = Self::serialize_value_with_node(node, value_param);
        updated_text.replace_range(rel_start..rel_end, &new_value);

        Some(updated_text)
    }

    fn reconstruct_inline_segment(
        node: &OverseerNode,
        snapshot: &NodeSourceSnapshot,
        inline_start_abs: usize,
        inline_end_abs: usize,
        inline_child_records: &[(usize, std::sync::Arc<NodeSourceSnapshot>)],
    ) -> Option<String> {
        if inline_child_records.is_empty() {
            return None;
        }

        let doc_start = snapshot.span().0;
        if inline_start_abs < doc_start || inline_end_abs > doc_start + snapshot.full_text().len() {
            return None;
        }
        let mut cursor = inline_start_abs - doc_start;
        let inline_end_rel = inline_end_abs - doc_start;
        let mut result = String::new();

        for (idx, child_snapshot) in inline_child_records {
            let child_rel_start = child_snapshot.span().0.checked_sub(doc_start)?;
            let child_rel_end = child_snapshot.span().1.checked_sub(doc_start)?;
            if child_rel_end > inline_end_rel || child_rel_start < cursor {
                return None;
            }

            if child_rel_start > snapshot.full_text().len() || child_rel_end > snapshot.full_text().len()
            {
                return None;
            }

            let prefix = &snapshot.full_text()[cursor..child_rel_start];
            result.push_str(&prefix.replace("\r\n", "\n"));

            let child_render = Self::serialize_inline_simple_field(&node.children[*idx])?;
            result.push_str(&child_render);

            cursor = child_rel_end;
        }

        if cursor <= inline_end_rel && inline_end_rel <= snapshot.full_text().len() {
            let suffix = &snapshot.full_text()[cursor..inline_end_rel];
            result.push_str(&suffix.replace("\r\n", "\n"));
        }

        Some(result)
    }

    /// A string as a document may hold it: on one line, and readable back as itself.
    ///
    /// Without this, prose destroys the document it is written into. A recap containing a
    /// quotation mark ended the value early and left the rest of the sentence as stray tokens;
    /// one containing a newline spread a value across lines that the next field then landed
    /// inside. Both cost the whole entry, and the failure appears as a document that no longer
    /// parses rather than as anything to do with the text that was written.
    ///
    /// Escaped rather than rejected: a diary is prose, and prose has quotation marks in it.
    pub(crate) fn escape_string(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
        }
        out
    }

    /// A string as `escape_string` writes it, but for its line breaks, which stay line breaks.
    ///
    /// For a value the document already held over several lines: the one-line form is there so
    /// that text nobody wrote by hand cannot spill over the lines around it, and a person who
    /// wrote a note over several lines wrote it to be read that way. The parser reads a line
    /// break inside quotes as itself, so only what would end the string or read as an escape -
    /// `"`, `\\`, and the invisible `\r` and `\t` - is escaped. A `\r\n` in the value is a line
    /// break too: escaping its `\r` would put a carriage return before the document's own break,
    /// and the next read would hold one more of them each time.
    fn escape_string_keeping_lines(s: &str) -> String {
        s.replace("\r\n", "\n").split('\n').map(Self::escape_string).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn serialize_value(value: &OverseerValue) -> String {
        match value {
            OverseerValue::Null => "null".to_string(),
            OverseerValue::String(s) => format!("\"{}\"", Self::escape_string(s)),
            OverseerValue::Integer(i) => i.to_string(),
            OverseerValue::Float(f) => crate::numbers::write_float(*f),
            OverseerValue::Boolean(b) => b.to_string(),
            OverseerValue::Date(d) => format!("\"{}\"", d),
            OverseerValue::Timestamp(ts) => format!("\"{}\"", ts),
            OverseerValue::Formula(f) => format!("$({})", f),
            OverseerValue::Template(t) => format!("<{}>", t),
            OverseerValue::Color(color) => color.to_string(),
            OverseerValue::CssSize(size) => size.to_string(),
            OverseerValue::BorderStyle(style) => style.to_string(),
        }
    }

    // Variant of serialize_value that can look at the node's parameters to apply
    // precision-aware persistence for dates/timestamps (e.g., precision="day").
    fn serialize_value_with_node(node: &OverseerNode, value: &OverseerValue) -> String {
        // If this node indicates day precision, collapse Timestamp values to date-only.
        // We check both the node's own precision param and the common convention of field name 'date'.
        let day_precision = match node.parameters.get("precision") {
            Some(OverseerValue::String(s)) => {
                s.eq_ignore_ascii_case("day") || s.eq_ignore_ascii_case("days")
            }
            _ => false,
        };

        if day_precision {
            match value {
                OverseerValue::Timestamp(ts) => {
                    // Best-effort: extract YYYY-MM-DD from RFC3339; fall back to ts
                    let date_only = ts.split('T').next().unwrap_or(ts);
                    return format!("\"{}\"", date_only);
                }
                OverseerValue::Date(d) => {
                    // Already date-only; emit as-is quoted
                    return format!("\"{}\"", d);
                }
                _ => { /* fall through */ }
            }
        }
        // A string written over several lines is written back over several lines.
        if let OverseerValue::String(s) = value {
            let written_multi_line = node
                .source_snapshot
                .as_ref()
                .and_then(|snap| snap.value())
                .is_some_and(|slice| slice.text.starts_with('"') && slice.text.contains('\n'));
            if written_multi_line {
                return format!("\"{}\"", Self::escape_string_keeping_lines(s));
            }
        }
        // Default behavior
        Self::serialize_value(value)
    }
}

pub use crate::marks::EDITED_HERE;

/// One piece of an instance's block, as the writer gives the block back: an element the block
/// wrote, at its place in the block, or a node set since, after the written element before it.
enum BlockPiece<'a> {
    Written(usize, &'a OverseerNode),
    Added(Option<usize>, &'a OverseerNode),
}

#[cfg(test)]
mod tests_serializer_comment_trivia {
    use super::*;

    fn parse_and_resolve(src: &str) -> Vec<OverseerNode> {
        let (_rem, mut nodes) = crate::parser::parse_document(src).expect("parse");
        crate::resolver::resolve_document(&mut nodes);
        nodes
    }

    #[test]
    fn field_update_preserves_comments() {
        let _guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let original = r#"// Header line 1
// Header line 2

div T {
    // comment before field A
    int A = 1 // inline A

    // group comment
    int B = 2
}

// Standalone comment before instance
<T> I {
    - A = 3 // override inline
}

// Trailing file comment
"#;

        let mut nodes = parse_and_resolve(original);
        let div_t = nodes
            .iter_mut()
            .find(|n| n.node_type == "div" && n.name == "T")
            .expect("div T not found");
        let field_b = div_t
            .children
            .iter_mut()
            .find(|child| child.name == "B")
            .expect("field B not found");
        field_b
            .parameters
            .insert("value".to_string(), OverseerValue::Integer(42));
        field_b.set_source_fingerprint(None);

        let output = FileOperations::serialize_nodes(&nodes).expect("serialize");
        assert!(output.contains("// Header line 1"));
        assert!(output.contains("// comment before field A"));
        assert!(output.contains("// inline A"));
        assert!(output.contains("// Standalone comment before instance"));
        assert!(output.trim_end().ends_with("// Trailing file comment"));
        assert!(output.contains("int B = 42"));
    }

    #[test]
    fn list_comment_survives_entry_change() {
        let _guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let original = r#"div T {
    int A = 1
    int B = 2
    int C = 3
}
<T> I {
    - A = 3
    - B = 2
}

// List as an example of correct behavior:
list L(entry=<T>) {
    - {
        - A = 3
        - B = 2
    }
}
"#;

        let mut nodes = parse_and_resolve(original);
        let list_l = nodes
            .iter_mut()
            .find(|n| n.node_type == "list" && n.name == "L")
            .expect("list L not found");
        list_l.set_source_fingerprint(None);
        let entry = list_l.children.first_mut().expect("entry not found");
        entry.set_source_fingerprint(None);
        if let Some(field_b) = entry.children.iter_mut().find(|child| child.name == "B") {
            field_b
                .parameters
                .insert("value".to_string(), OverseerValue::Integer(5));
            field_b.set_source_fingerprint(None);
        }

    let output = FileOperations::serialize_nodes(&nodes).expect("serialize");
        assert!(output.contains("// List as an example of correct behavior:"));
        assert!(output.contains("list L (entry=<T>)"));
        assert!(output.contains("- B = 5"));
    }

    #[test]
    fn empty_block_comment_preserved_after_rename() {
        let _guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let original = r#"list FinalTemplate (entry=<ExtendedTemplate>) {
    - {
        // Should inherit BaseTemplate parameters through ExtendedTemplate
    }
}
"#;

        let mut nodes = parse_and_resolve(original);
        let list = nodes
            .iter_mut()
            .find(|n| n.node_type == "list" && n.name == "FinalTemplate")
            .expect("list not found");
        list.set_source_fingerprint(None);
        let entry = list.children.first_mut().expect("entry not found");
        entry.name = "Entry1".into();
        entry.set_source_fingerprint(None);

        let output = FileOperations::serialize_nodes(&nodes).expect("serialize");
        assert!(
            output.contains("// Should inherit BaseTemplate parameters through ExtendedTemplate")
        );
        assert!(output.contains("Entry1"));
    }

    #[test]
    fn chart_comment_survives_plot_update() {
        let _guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let original = r##"chart C {
    plot P1 (color="#ff0000", label="A", source=$(foo), x=$(bar), y=$(baz))
    // P3: cumulative average over all exercises per day for each point's day
    plot P3 (color="#b42c22ff", label="Exercises", source=$(/drum_tracker/History.filter(|x| x/eid == 98) ), x=$(|t| t/time), y=$(|t| /drum_tracker/History.filter(|x| same_day(x/time, t/time)&&(x/eid!=33 && x/eid!=31 )).average(|x| x/avg_points)))
    plot P3 (color="#792eabff", label="Syncopated", source=$(/drum_tracker/History.filter(|x| x/eid == 80) ), x=$(|t| t/time), y=$(|t| /drum_tracker/History.filter(|x| same_day(x/time, t/time)&&(x/eid==80||x/eid==84)).average(|x| x/avg_points)))
}
"##;

        let mut nodes = parse_and_resolve(original);
        let chart = nodes
            .iter_mut()
            .find(|n| n.node_type == "chart" && n.name == "C")
            .expect("chart not found");
        chart.set_source_fingerprint(None);
        if let Some(plot) = chart.children.iter_mut().find(|child| child.name == "P1") {
            plot.parameters.insert(
                "color".to_string(),
                OverseerValue::String("#00ff00".to_string()),
            );
            plot.set_source_fingerprint(None);
        }

        let output = FileOperations::serialize_nodes(&nodes).expect("serialize");
        assert!(output
            .contains("// P3: cumulative average over all exercises per day for each point's day"));
        assert!(output.contains("color=\"#00ff00\""));
    }
}

#[cfg(test)]
mod tests_serialization_preserve_transparent_overrides {
    use super::*;

    #[test]
    fn preserve_field_overrides_inside_transparent_wrapper_in_list_entry() {
        let original = r#"div A {
    int field_a = 0
    div {
        int field_b = 0
    }
}

list L(entry=<A>) {
    - {
        - field_a = 10
        - field_b = 20
    }
}
"#;

        // Parse and resolve to simulate runtime processing (template clone + markers)
        let (_rem, mut nodes) = crate::parser::parse_document(original).expect("parse");
        crate::resolver::resolve_document(&mut nodes);

        // Serialize back
        let serialized = FileOperations::serialize_nodes(&nodes).expect("serialize");

        // Must keep concise override for field_b (no loss through unnamed wrapper)
        assert!(
            serialized.contains("- field_b = 20"),
            r#"Expected serialized content to contain "- field_b = 20" but got:
{}"#,
            serialized
        );
        // Round-trip: parse serialized and resolve; verify the first list entry sees field_b=20 via transparency
        let (_rem2, mut nodes2) = crate::parser::parse_document(&serialized).expect("parse2");
        crate::resolver::resolve_document(&mut nodes2);

        // Find list L, then its first entry, then accessible child 'field_b'
        let list = nodes2
            .iter()
            .find(|n| n.node_type == "list" && n.name == "L")
            .expect("list L not found");
        assert!(
            !list.children.is_empty(),
            "list L has no children after roundtrip: {}",
            serialized
        );
        let entry = &list.children[0];
        // After resolution, list entries are template-instantiated using the template name as node_type (A) and auto name like A__1
        let children = entry.get_accessible_children();
        let field_b = children
            .into_iter()
            .find(|c| c.name == "field_b")
            .expect("field_b not accessible in entry after roundtrip");
        let val = field_b
            .parameters
            .get("value")
            .cloned()
            .expect("field_b has no value after roundtrip");
        assert_eq!(
            val,
            OverseerValue::Integer(20),
            "field_b value mismatch: {:?}",
            val
        );
    }
}

#[cfg(test)]
mod tests_serialization_formatting {
    use super::*;

    fn strip_snapshots(nodes: &mut [OverseerNode]) {
        for node in nodes {
            node.source_snapshot = None;
            if !node.children.is_empty() {
                strip_snapshots(&mut node.children);
            }
        }
    }

    #[test]
    fn serializer_preserves_indent_and_newlines_via_registry() {
        let _registry_guard = crate::source_registry::REGISTRY_TEST_MUTEX.lock();
        let original = "tab Root {\r\n  string title = \"Hi\"\r\n\r\n  div Group {\r\n    int value = 1\r\n  }\r\n}\r\n";

        let (_rem, mut nodes) = crate::parser::parse_document(original).expect("parse");
        crate::resolver::resolve_document(&mut nodes);

        let root = nodes.first().expect("root node");
        assert_eq!(root.children.len(), 2, "expected two children under root");
        assert_eq!(
            root.children[0].leading_blank_lines, 1,
            "parser encodes one newline before first child"
        );
        assert_eq!(
            root.children[1].leading_blank_lines, 2,
            "parser encodes newline plus blank spacer before second child"
        );
        let group = &root.children[1];
        assert_eq!(group.children.len(), 1, "group should have one child");
        assert_eq!(
            group.children[0].leading_blank_lines, 1,
            "nested child records only the structural newline"
        );

        strip_snapshots(&mut nodes);

        let serialized = FileOperations::serialize_nodes(&nodes).expect("serialize");

        assert_eq!(
            serialized,
            original,
            "Serializer should retain CRLF newlines and two-space indentation fetched from SourceRegistry"
        );

        crate::source_registry::SourceRegistry::reset();
    }
}
