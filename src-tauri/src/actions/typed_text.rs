//! Text typed in the page and not written yet, put in its fields while a press reads them.

use crate::addressing::node_at_indices_mut;
use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::report::EMPTIED;
use super::values::is_secret_box;

/// Text typed into textboxes, held on the document for the length of one press.
///
/// What a textbox holds while someone types belongs to the page, never to the file: the file says
/// what the box starts with, and that is all it ever says. But a press has to be able to read what
/// was typed - copying a form into a new entry is the reason textboxes exist - so the page sends
/// the text along with the press, and it is put on the boxes here, where actions and the formulas
/// in them read it like any other value. `let_go_of_typed_text` puts back what the file said
/// before anything is worked out, cached or written, so the text never gets further than the press.
///
/// Only onto textboxes. Anything else named here is left alone: this is a way to say what was
/// typed, not a way to write a field without it being written.
pub struct TypedText {
    held: std::collections::HashMap<String, (Option<OverseerValue>, Option<OverseerValue>)>,
}

pub fn hold_typed_text(nodes: &mut [OverseerNode], typed: &[(Vec<String>, OverseerValue)]) -> TypedText {
    EMPTIED.with(|e| e.borrow_mut().clear());
    put_typed_text(nodes, typed)
}

/// The same, without starting a new press's list of what it emptied: for a press put back where
/// it started, to be run again - see `restart_from`.
pub fn put_typed_text(nodes: &mut [OverseerNode], typed: &[(Vec<String>, OverseerValue)]) -> TypedText {
    let mut held = std::collections::HashMap::new();
    for (path, value) in typed {
        let Some(indices) = ActionExecutor::owner_indices_by_path(nodes, path) else { continue };
        let Some(node) = node_at_indices_mut(nodes, &indices) else { continue };
        // What is typed into a secret box is never put on the document, even for one press: a
        // page sends it only to the operation a `call` names it for.
        if node.kind() != "textbox" || is_secret_box(node) {
            continue;
        }
        let text = match value {
            OverseerValue::String(s) => s.clone(),
            other => match crate::actions::as_text(other) {
                Some(s) => s,
                None => continue,
            },
        };
        let key = serde_json::to_string(path).unwrap_or_default();
        held.insert(
            key.clone(),
            (node.parameters.get("value").cloned(), node.parameters.get(marks::COMPUTED_VALUE).cloned()),
        );
        node.parameters.insert("value".to_string(), OverseerValue::String(text));
        node.parameters.remove(marks::COMPUTED_VALUE);
        node.parameters.insert(marks::TYPED_FROM.to_string(), OverseerValue::String(key));
    }
    TypedText { held }
}

/// What a `press` runs: where the node it names is, by indices and by names, and its `on click`.
pub(super) type ToPress = (Vec<usize>, Vec<String>, Box<OverseerNode>);

/// Put back what the file says the textboxes start with - anywhere a held one ended up, since a
/// whole-node copy can have taken one somewhere else.
pub fn let_go_of_typed_text(nodes: &mut [OverseerNode], typed: TypedText) {
    if typed.held.is_empty() {
        return;
    }
    fn walk(nodes: &mut [OverseerNode], held: &std::collections::HashMap<String, (Option<OverseerValue>, Option<OverseerValue>)>) {
        for node in nodes.iter_mut() {
            if let Some(OverseerValue::String(key)) = node.parameters.remove(marks::TYPED_FROM) {
                if let Some((value, computed)) = held.get(&key) {
                    match value {
                        Some(v) => node.parameters.insert("value".to_string(), v.clone()),
                        None => node.parameters.remove("value"),
                    };
                    match computed {
                        Some(v) => node.parameters.insert(marks::COMPUTED_VALUE.to_string(), v.clone()),
                        None => node.parameters.remove(marks::COMPUTED_VALUE),
                    };
                }
            }
            walk(&mut node.children, held);
        }
    }
    walk(nodes, &typed.held);
}
