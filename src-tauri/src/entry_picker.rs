//! A parameter that picks a value from each entry of a list: a list's `sort-by` and `parts`, a
//! plot's `x` and `y`, the `sort` action's `by`, and - read by the page - a board's `by`, a
//! canvas's `x` and `y`, a tree's `tree` and a narrowing box's `by`.
//!
//! Each takes a field name or a lambda, and the two say the same: `by="stage"` is
//! `by=$(|x| x/stage)`. The parameters the page draws from also write the field back - a drop
//! into a lane, a drag on the canvas, a move in the tree - so there a lambda must read one field
//! of the entry, and means exactly that field. Anything else is said on the node, and the
//! parameter is taken as unsaid.

use crate::types::{OverseerNode, OverseerValue};
use std::borrow::Cow;

pub use crate::marks::PICKER_PROBLEM as PROBLEM;

/// Whether `name` can name a field of an entry, or one further down: `title`, `meta/date`.
fn is_field_path(name: &str) -> bool {
    !name.is_empty()
        && name.split('/').all(|step| {
            !step.is_empty() && step.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        })
}

/// The `$(...)` a parameter written as text holds: the `sort` action's old `by="$(x/title)"`.
fn quoted_formula(text: &str) -> Option<&str> {
    text.strip_prefix("$(").and_then(|s| s.strip_suffix(')')).map(str::trim)
}

/// The formula a picking parameter stands for, to be worked out on each entry: a lambda as
/// written, or a field name as the lambda that reads it. `None` when it says nothing usable.
///
/// A formula that is not a lambda is passed on as it is, and is worked out with the entry bound
/// to `x`, as it always was.
pub fn lambda_of(value: &OverseerValue) -> Option<Cow<'_, str>> {
    match value {
        OverseerValue::Formula(s) => {
            let s = s.trim();
            (!s.is_empty()).then_some(Cow::Borrowed(s))
        }
        OverseerValue::String(s) => {
            let s = s.trim();
            if let Some(inner) = quoted_formula(s) {
                return (!inner.is_empty()).then(|| Cow::Owned(inner.to_string()));
            }
            is_field_path(s).then(|| Cow::Owned(format!("|x| x/{}", s)))
        }
        _ => None,
    }
}

/// The field a lambda reads, when reading one field of its entry is all it does:
/// `|x| x/stage` is `stage`.
fn field_read_by(lambda: &str) -> Option<&str> {
    let rest = lambda.trim().strip_prefix('|')?;
    let (param, body) = rest.split_once('|')?;
    let param = param.trim();
    if param.is_empty() || !param.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let field = body.trim().strip_prefix(param)?.strip_prefix('/')?;
    is_field_path(field).then_some(field)
}

/// The field a parameter the page draws from names - a field name, or a lambda reading one
/// field - or why it names none. `Ok(None)` when it is not said.
pub fn field_of(value: Option<&OverseerValue>) -> Result<Option<String>, String> {
    match value {
        Some(OverseerValue::String(s)) if !s.trim().is_empty() => Ok(Some(s.trim().to_string())),
        Some(OverseerValue::Formula(f)) if f.trim_start().starts_with('|') => match field_read_by(f) {
            Some(field) => Ok(Some(field.to_string())),
            None => Err(format!(
                "$({}) works something out, and this can only name one field of each entry, as $(|x| x/stage)",
                f.trim()
            )),
        },
        _ => Ok(None),
    }
}

/// The parameters of `node` the page draws from and writes back, which name one field of each
/// entry.
fn field_params(node: &OverseerNode) -> &'static [&'static str] {
    if node.node_type == "list" {
        &["by", "x", "y", "tree"]
    } else if node.parameters.contains_key("narrows") || node.parameters.contains_key("vocabulary") {
        &["by"]
    } else {
        &[]
    }
}

/// Puts on each node a picking parameter it cannot use, and takes it off one that no longer has
/// one.
pub fn report(nodes: &mut [OverseerNode]) {
    for node in nodes.iter_mut() {
        let found: Vec<String> = field_params(node)
            .iter()
            .filter_map(|name| field_of(node.parameters.get(*name)).err().map(|why| format!("{}=: {}", name, why)))
            .collect();
        if found.is_empty() {
            node.parameters.remove(PROBLEM);
        } else {
            node.parameters.insert(PROBLEM.to_string(), OverseerValue::String(found.join("; ")));
        }
        report(&mut node.children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_name_stands_for_the_lambda_that_reads_it() {
        let named = OverseerValue::String("title".into());
        assert_eq!(lambda_of(&named).as_deref(), Some("|x| x/title"));
        let lambda = OverseerValue::Formula("|x| x/title".into());
        assert_eq!(lambda_of(&lambda).as_deref(), Some("|x| x/title"));
    }

    #[test]
    fn the_old_quoted_formula_is_still_read() {
        let old = OverseerValue::String("$(x/title)".into());
        assert_eq!(lambda_of(&old).as_deref(), Some("x/title"));
    }

    #[test]
    fn text_that_names_no_field_picks_nothing() {
        assert_eq!(lambda_of(&OverseerValue::String("points > 3".into())), None);
        assert_eq!(lambda_of(&OverseerValue::String("".into())), None);
    }

    #[test]
    fn a_lambda_reading_one_field_names_that_field() {
        let one = OverseerValue::Formula("|e| e/stage".into());
        assert_eq!(field_of(Some(&one)), Ok(Some("stage".to_string())));
        let named = OverseerValue::String("stage".into());
        assert_eq!(field_of(Some(&named)), Ok(Some("stage".to_string())));
        assert_eq!(field_of(None), Ok(None));
    }

    #[test]
    fn a_lambda_working_something_out_names_no_field() {
        let worked = OverseerValue::Formula("|x| x/points > 3 ? \"big\" : \"small\"".into());
        assert!(field_of(Some(&worked)).is_err());
        let other = OverseerValue::Formula("|x| y/stage".into());
        assert!(field_of(Some(&other)).is_err());
    }
}
