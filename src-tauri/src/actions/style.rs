//! How the entries of a list are written in the file, so that a new one is written alike.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue, SnapshotOrigin};
use super::ActionExecutor;

#[derive(Clone, Debug, Default)]
pub(super) struct ListEntryStyleGuide {
    leading_blank_lines: u8,
    newline: Option<String>,
    indent_unit: Option<String>,
}

impl ActionExecutor {
    pub(super) fn derive_list_entry_style(
        list_node: &OverseerNode,
        inserting_at_front: bool,
    ) -> ListEntryStyleGuide {
        // Deliberately not seeded from the list's own indentation. That is where the list
        // sits, and an entry sits one level inside it - so seeding from there wrote every new
        // entry at its list's depth. An entry lines up with the entries around it, and when
        // there are none it is left unsaid, so the serializer works it out from how deep the
        // node actually is.
        //
        // It went unnoticed for as long as it did because a list with entries already in it
        // supplies the right answer from the loop below, and because a second mechanism in the
        // serializer lines entries up with their neighbours after the fact. Neither helps the
        // first entry of a list nested inside a template entry - a day's notes, a reading - and
        // those came out at their parent list's depth, four levels wrong.
        let mut guide = ListEntryStyleGuide {
            leading_blank_lines: 1,
            newline: list_node
                .source_snapshot
                .as_ref()
                .and_then(|snap| snap.newline().map(str::to_string)),
            indent_unit: None,
        };

        let iter: Box<dyn Iterator<Item = &OverseerNode>> = if inserting_at_front {
            Box::new(list_node.children.iter())
        } else {
            Box::new(list_node.children.iter().rev())
        };

        let mut fallback_blank_lines: Option<u8> = None;

        for child in iter {
            if guide.newline.is_none() {
                if let Some(snap) = child.source_snapshot.as_ref() {
                    if let Some(nl) = snap.newline().map(str::to_string) {
                        guide.newline = Some(nl);
                    }
                }
            }
            if guide.indent_unit.is_none() {
                if let Some(snap) = child.source_snapshot.as_ref() {
                    if let Some(ind) = snap.indent_unit().map(str::to_string) {
                        if !ind.is_empty() {
                            guide.indent_unit = Some(ind);
                        }
                    }
                }
            }
            if let Some(snapshot) = child.source_snapshot.as_ref() {
                if matches!(snapshot.origin, SnapshotOrigin::Parsed) {
                    guide.leading_blank_lines = child.leading_blank_lines.max(1);
                    return guide;
                }
            }
            if fallback_blank_lines.is_none() {
                fallback_blank_lines = Some(child.leading_blank_lines.max(1));
            }
        }

        if guide.leading_blank_lines == 1 {
            if let Some(lines) = fallback_blank_lines {
                guide.leading_blank_lines = lines;
            }
        }

        // No default here either. One indent unit is not an indentation, and stamping it on
        // the entry hid the depth the serializer would otherwise have computed correctly.
        guide
    }

    /// Say that this entry has just been created.
    ///
    /// A field can fall back to a figure kept elsewhere - a day's calorie target to the standing
    /// one - and then it reads that figure for ever, which is wrong for anything past: the
    /// history ends up claiming every day was aiming at whatever the standing figure is today.
    /// What such a day wants is the figure as it stood when the day began, and no formula can
    /// say that, because a formula is re-read every time it is looked at.
    ///
    /// `freeze=true` on a field says to write the value in instead, once, when the entry is
    /// created. Only the creating knows when that is, so it says so here and the resolver acts
    /// on it - which has to be that way round, because at this moment the entry holds only what
    /// it was given. Everything the template supplies, the field in question included, is
    /// materialised later while the document is worked out.
    ///
    /// Left on rather than taken off. It is an internal marker, so it is never written to the
    /// file and is gone the next time the document is read; and within this process it cannot
    /// fire twice, because a field that has been frozen states a value and a field that states
    /// a value is not frozen again.
    pub(super) fn mark_the_entry_as_new(node: &mut OverseerNode) {
        node.parameters
            .insert(marks::FREEZE_PENDING.to_string(), OverseerValue::Boolean(true));
    }

    pub(super) fn apply_list_entry_style(node: &mut OverseerNode, style: &ListEntryStyleGuide) {
        node.leading_blank_lines = style.leading_blank_lines;
        // The node's own copy from here on, since the one it has may be shared.
        match node.source_snapshot.as_mut().map(std::sync::Arc::make_mut) {
            Some(snapshot) => {
                if let Some(indent) = style.indent_unit.as_deref() {
                    snapshot.set_indent_unit(Some(indent));
                }
                if snapshot.newline().is_none() {
                    snapshot.set_newline(style.newline.as_deref());
                }
            }
            None => {
                if style.indent_unit.is_some() || style.newline.is_some() {
                    node.synthesize_snapshot_with_style(
                        style.indent_unit.clone(),
                        style.newline.clone(),
                    );
                }
            }
        }
    }

    pub(super) fn harmonize_list_entry_spacing(list_node: &mut OverseerNode, style: &ListEntryStyleGuide) {
        if list_node.children.len() <= 1 {
            return;
        }
        let desired = style.leading_blank_lines.max(1);
        if desired <= 1 {
            return;
        }
        for child in list_node.children.iter_mut().skip(1) {
            if child.leading_blank_lines < desired {
                child.leading_blank_lines = desired;
            }
        }
    }
}
