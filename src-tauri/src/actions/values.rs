//! A field's value: converted to its type, set, counted up, toggled, cleared, and recorded as
//! written.

use crate::marks;
use crate::formula_evaluator::FormulaEvaluator;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::entries::refuse_writing_into_a_given_entry;
use super::pressing::Written;
use super::report::{note_parameter_written, note_read_again, note_write};

/// A `textbox (view="secret")`: a password, say, which the page keeps to itself.
pub fn is_secret_box(node: &OverseerNode) -> bool {
    node.kind() == "textbox"
        && matches!(
            crate::spellings::param(&node.parameters, "view", &["kind"]),
            Some(OverseerValue::String(view)) if view == "secret"
        )
}

/// Whether the node at these indices, or anything above it, is `mutable="guarded"`.
pub(super) fn is_the_viewers(nodes: &[OverseerNode], indices: &[usize]) -> bool {
    crate::mutability::along(nodes, indices).is_guarded()
}

/// A value as text, for a field that holds text or for a conversion that starts from it.
pub(crate) fn as_text(value: &OverseerValue) -> Option<String> {
    match value {
        OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => Some(s.clone()),
        OverseerValue::Integer(n) => Some(n.to_string()),
        OverseerValue::Float(f) => Some(if f.fract() == 0.0 && f.abs() < 1e15 {
            format!("{}", *f as i64)
        } else {
            format!("{}", f)
        }),
        OverseerValue::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A value as a field of this type holds it, when it can be said that way.
///
/// What lets a form of textboxes fill an entry: everything typed is text, and the entry wants a
/// number here and a date there. `None` when it cannot be converted - and for nothing at all, so an
/// empty box leaves the template's own default standing rather than writing an empty one over it.
pub(crate) fn converted(value: &OverseerValue, to: &str) -> Option<OverseerValue> {
    let text = as_text(value)?;
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    // A decimal comma, as a phone keyboard in half of Europe types it.
    let number = || t.replace(',', ".");
    match to {
        "string" | "text" | "textbox" | "tags" | "enum" => Some(OverseerValue::String(text.clone())),
        "int" => match value {
            OverseerValue::Integer(n) => Some(OverseerValue::Integer(*n)),
            _ => number()
                .parse::<i64>()
                .ok()
                .or_else(|| number().parse::<f64>().ok().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64))
                .map(OverseerValue::Integer),
        },
        "float" => match value {
            OverseerValue::Float(f) => Some(OverseerValue::Float(*f)),
            OverseerValue::Integer(n) => Some(OverseerValue::Float(*n as f64)),
            _ => number().parse::<f64>().ok().filter(|f| f.is_finite()).map(OverseerValue::Float),
        },
        "bool" | "checkbox" => match t.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Some(OverseerValue::Boolean(true)),
            "false" | "no" | "0" | "off" => Some(OverseerValue::Boolean(false)),
            _ => None,
        },
        "date" => {
            let day = t.get(..10).unwrap_or(t);
            chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                .ok()
                .filter(|_| t.len() == 10 || chrono::DateTime::parse_from_rfc3339(t).is_ok())
                .map(|_| OverseerValue::Date(day.to_string()))
        }
        "timestamp" => {
            if chrono::DateTime::parse_from_rfc3339(t).is_ok() {
                Some(OverseerValue::Timestamp(t.to_string()))
            } else {
                chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d")
                    .ok()
                    .map(|_| OverseerValue::Timestamp(format!("{}T00:00:00Z", t)))
            }
        }
        _ => None,
    }
}

/// Whether a node is a field, holding a value of its own, going by the type its document declared.
pub(super) fn is_a_field(node: &OverseerNode) -> bool {
    crate::file_ops::FileOperations::is_a_field_type(node.kind())
}

/// What a node shows: the value it was worked out to, or the one it was written with.
pub(super) fn shown_value(node: &OverseerNode) -> Option<&OverseerValue> {
    node.parameters.get(marks::COMPUTED_VALUE).or_else(|| node.parameters.get("value"))
}

/// A value as this field is to hold it, or a refusal when it does not read as the field's type.
///
/// Every value written to a field comes through here or through `copied_into`, which leaves out
/// what it cannot convert: a form offers whatever it holds, but a `set` or a line of a block names
/// one value for one field, and dropping it would answer a press with less than it said.
///
/// Only a number, a flag and a day or a moment are held to: anything can be said as text. A value
/// that reads as the type already is given back as it is, so that writing what a field holds stays
/// no change. So is a formula, whose value is not known yet, and nothing, which empties the field;
/// and a number that is not whole in an `int`, as `resolver::hold_numbers_as_declared` keeps it.
pub(super) fn as_the_field_holds(field: &OverseerNode, value: OverseerValue) -> Result<OverseerValue, OverseerError> {
    use OverseerValue::{Boolean, Date, Float, Formula, Integer, Null, String as Text, Template, Timestamp};
    let declared = field.kind();
    match &value {
        Null | Formula(_) | Template(_) => return Ok(value),
        Text(s) | Date(s) | Timestamp(s) if s.trim().is_empty() => return Ok(value),
        _ => {}
    }
    let (takes, held) = match declared {
        "int" | "float" => {
            let held = match &value {
                Integer(_) | Float(_) => Some(value.clone()),
                Text(_) => converted(&value, declared),
                _ => None,
            };
            (if declared == "int" { "a whole number" } else { "a number" }, held)
        }
        "bool" | "checkbox" => {
            ("true or false", if matches!(value, Boolean(_)) { Some(value.clone()) } else { converted(&value, declared) })
        }
        "date" => {
            let held = match &value {
                Text(s) | Date(s) | Timestamp(s)
                    if chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").is_ok() =>
                {
                    Some(value.clone())
                }
                // A moment is the day it falls on here, as every formula reading one as a date
                // takes it.
                _ => FormulaEvaluator::to_local_date(&value).map(|day| Date(day.to_string())),
            };
            ("a date such as 2026-01-31", held)
        }
        "timestamp" => (
            "a moment such as 2026-01-31T09:30:00Z",
            FormulaEvaluator::to_utc(&value).is_some().then(|| value.clone()),
        ),
        _ => return Ok(value),
    };
    held.ok_or_else(|| {
        let given = as_text(&value).unwrap_or_else(|| format!("{:?}", value));
        let mut said: String = given.chars().take(60).collect();
        if said.len() < given.len() {
            said.push_str("...");
        }
        OverseerError::Refused(format!("{} takes {}, not \"{}\"; nothing was changed", field.name, takes, said))
    })
}

impl ActionExecutor {
    pub(super) fn set_value(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        target: &str,
        value: OverseerValue,
    ) -> Result<(), OverseerError> {
        let (indices, explicit_param) = Self::found_to_write(nodes, owner_path, target)?;
        Self::set_value_at(nodes, &indices, target, explicit_param, value)
    }

    /// `set_value`, once it is known where the value goes. `target` is how the action named it.
    pub(super) fn set_value_at(
        nodes: &mut [OverseerNode],
        indices: &[usize],
        target: &str,
        explicit_param: Option<String>,
        value: OverseerValue,
    ) -> Result<(), OverseerError> {
        refuse_writing_into_a_given_entry(nodes, indices)?;
        // Named before the borrow, in the form the dependency graph uses, so whatever reads
        // this value can be found without working the document out again.
        let address = Self::build_disambiguated_path(nodes, indices).join("/");
        // A field the document says is the viewer's is not written down. The value is carried
        // out in the report instead, and the caller decides where a viewer's state lives - which
        // is nowhere near the file. Doing this here rather than at the caller is what keeps the
        // document untouched: there is nothing to undo afterwards, and nothing to serialize.
        let viewers = is_the_viewers(nodes, indices);
        let key = explicit_param.unwrap_or_else(|| "value".to_string());
        let value = if key == "value" {
            let field = Self::get_node_ref_by_indices(nodes, indices).ok_or_else(|| Self::not_found("Target", target))?;
            let value = as_the_field_holds(field, value)?;
            Self::refuse_a_key_another_entry_holds(nodes, indices, &value)?;
            value
        } else {
            value
        };
        let node = Self::get_node_mut_by_indices(nodes, indices).ok_or_else(|| Self::not_found("Target", target))?;
        // Equality-aware override: don't mark as override if value is unchanged
        let same = node.parameters.get(&key) == Some(&value);
        if !same {
            if key != "value" {
                note_parameter_written();
            }
            let named = if key == "value" { address } else { format!("{}/{}", address, key) };
            // Only when it moved: a set that writes what was already there reaches nothing. A
            // guarded value is still written, because whoever asked for this is looking at the
            // result and the day has to move; it is named as the viewer's, and the caller takes
            // it back out before writing and keeps it against the session.
            note_write(viewers, named, value.clone());
        }
        node.parameters.insert(key.clone(), value.clone());
        if !same {
            // The serializer replays a node from its source snapshot while the fingerprint it
            // was parsed with still matches. Left, a day-navigation button that writes
            // date_add_days(selected_date, -1) would be replayed as its authored $(today()), so
            // every click would move one day from today and no further.
            Self::record_written(node, &key, Written::Value);
        }
        if key == "value" {
            // Whatever it was worked out as before is stale now, even when nothing moved.
            node.parameters.remove(marks::COMPUTED_VALUE);
            Self::name_on_the_instance_above(nodes, indices);
        }
        Ok(())
    }

    pub(super) fn inc_value(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        target: &str,
        by: f64,
    ) -> Result<(), OverseerError> {
        let (indices, explicit_param) = Self::found_to_write(nodes, owner_path, target)?;
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        let address = Self::build_disambiguated_path(nodes, &indices).join("/");
        let viewers = is_the_viewers(nodes, &indices);
        let node = Self::get_node_ref_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("Target", target))?;
        let key = explicit_param.unwrap_or_else(|| "value".to_string());
        let cur_val = Self::get_effective(&node.parameters, &key)
            .or_else(|| node.parameters.get(&key))
            .ok_or_else(|| {
                OverseerError::ValidationError(format!("No current value at {}.{}", target, key))
            })?;
        let new_val = match cur_val {
            OverseerValue::Integer(i) => {
                let res = *i as f64 + by;
                if res.fract() == 0.0 {
                    OverseerValue::Integer(res as i64)
                } else {
                    OverseerValue::Float(res)
                }
            }
            OverseerValue::Float(f) => OverseerValue::Float(*f + by),
            _ => {
                return Err(OverseerError::ValidationError(
                    "inc target must be number".to_string(),
                ))
            }
        };
        if key == "value" {
            Self::refuse_a_key_another_entry_holds(nodes, &indices, &new_val)?;
        }
        let node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("Target", target))?;
        node.parameters.insert(key.clone(), new_val.clone());
        Self::record_written(node, &key, Written::Value);
        if key == "value" {
            Self::name_on_the_instance_above(nodes, &indices);
        }
        let named = if key == "value" { address } else { format!("{}/{}", address, key) };
        note_write(viewers, named, new_val);
        Ok(())
    }

    /// Say that a node was written here rather than given by a template, so that it reaches the
    /// file.
    ///
    /// An entry or an instance made from a template is written out as only what distinguishes it
    /// from that template, and the writer decides what that is by these marks. Without them a
    /// write lands in memory, is reported as a change, answers Ok - and is dropped on the way to
    /// the file. Every action that writes says so here, so that the next one added cannot quietly
    /// omit a mark: when each had its own copy, `inc` left `_explicit_overrides` alone, `toggle`
    /// left no `EDITED_HERE` and `set (from-list=)` left nothing at all.
    ///
    /// `key` is the parameter written, `value` for the node's own value. The node's own text no
    /// longer says what it holds, so its fingerprint goes too; its ancestors' are the caller's.
    pub(super) fn record_written(node: &mut OverseerNode, key: &str, how: Written) {
        node.set_source_fingerprint(None);
        if how != Written::Holds {
            node.parameters.remove(&marks::template_of(key));
        }
        // Only a value set by a press is "edited here": that is what picks the pieces written
        // inside an instance an entry's template holds, where the template's own overrides of
        // the same fields carry every other mark. A value an entry is made with, and a container
        // whose contents changed, are written by what the entry itself says.
        if how == Written::Value {
            node.parameters.insert(
                crate::file_ops::EDITED_HERE.to_string(),
                OverseerValue::Boolean(true),
            );
        }
        // A parameter other than the value is written with the node's line, not as a child
        // override of its own.
        if key != "value" && how != Written::Holds {
            return;
        }
        node.parameters.insert(
            marks::EXPLICIT_CHILD_OVERRIDE.to_string(),
            OverseerValue::Boolean(true),
        );
        if how != Written::Holds {
            node.parameters.remove(marks::TEMPLATE_VALUE);
            // A value written here is no longer one worked out from a formula.
            node.parameters.remove(marks::COMPUTED_VALUE);
        }
    }

    /// Mark as written here each value in a copied subtree that its source wrote itself, the
    /// ones it carries `_explicit_child_override` for. The copy is an instance a template
    /// gives, and of those the writer writes only what was edited here.
    pub(super) fn mark_copied_values_written(node: &mut OverseerNode) {
        for child in node.children.iter_mut() {
            if matches!(
                child.parameters.get(marks::EXPLICIT_CHILD_OVERRIDE),
                Some(OverseerValue::Boolean(true))
            ) {
                Self::record_written(child, "value", Written::Value);
            }
            Self::mark_copied_values_written(child);
        }
    }

    /// Add a child's name to the names the writer writes of an instance, `_explicit_overrides`.
    /// It takes the parameters alone so that a child of the holder can be borrowed meanwhile.
    pub(super) fn name_written(holder: &mut crate::types::Params, name: &str) {
        let entry = holder
            .entry(marks::EXPLICIT_OVERRIDES.to_string())
            .or_insert(OverseerValue::String(String::new()));
        if let OverseerValue::String(s) = entry {
            if !s.split(',').any(|n| n == name) {
                if !s.is_empty() {
                    s.push(',');
                }
                s.push_str(name);
            }
        }
    }

    /// Name the node at `indices` on the nearest template instance above it, where the writer
    /// reads which of an instance's children - or descendants, through the unnamed divs that lay
    /// it out - were written.
    pub(super) fn name_on_the_instance_above(nodes: &mut [OverseerNode], indices: &[usize]) {
        let Some(name) = Self::get_node_ref_by_indices(nodes, indices).map(|n| n.name.clone()) else {
            return;
        };
        let mut above = indices.to_vec();
        above.pop();
        while !above.is_empty() {
            if let Some(parent) = Self::get_node_mut_by_indices(nodes, &above) {
                let is_instance = matches!(
                    parent.parameters.get(marks::FROM_TEMPLATE),
                    Some(OverseerValue::Boolean(true))
                ) || parent.parameters.contains_key(marks::TEMPLATE_ORIGIN);
                if is_instance {
                    Self::name_written(&mut parent.parameters, &name);
                    return;
                }
            }
            above.pop();
        }
    }

    pub(super) fn toggle_value(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        target: &str,
    ) -> Result<(), OverseerError> {
        let (indices, explicit_param) = Self::found_to_write(nodes, owner_path, target)?;
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        Self::invalidate_source_fingerprints(nodes, &indices);
        let address = Self::build_disambiguated_path(nodes, &indices).join("/");
        let viewers = is_the_viewers(nodes, &indices);
        let node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("Target", target))?;
        let key = explicit_param.unwrap_or_else(|| "value".to_string());
        let cur_val = Self::get_effective(&node.parameters, &key)
            .or_else(|| node.parameters.get(&key))
            .ok_or_else(|| {
                OverseerError::ValidationError(format!("No current value at {}.{}", target, key))
            })?;
        let new_val = match cur_val {
            OverseerValue::Boolean(b) => OverseerValue::Boolean(!b),
            _ => {
                return Err(OverseerError::ValidationError(
                    "toggle target must be boolean".to_string(),
                ))
            }
        };
        node.parameters.insert(key.clone(), new_val.clone());
        Self::record_written(node, &key, Written::Value);
        let named = if key == "value" { address } else { format!("{}/{}", address, key) };
        note_write(viewers, named, new_val);
        if key == "value" {
            Self::name_on_the_instance_above(nodes, &indices);
        }
        Ok(())
    }

    pub(super) fn invalidate_source_fingerprints(nodes: &mut [OverseerNode], indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        let mut path = indices.to_vec();
        while !path.is_empty() {
            if let Some(node) = Self::get_node_mut_by_indices(nodes, &path) {
                node.set_source_fingerprint(None);
            }
            path.pop();
        }
    }

    pub(super) fn clear_value(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        target: &str,
    ) -> Result<(), OverseerError> {
        let (indices, explicit_param) = Self::found_to_write(nodes, owner_path, target)?;
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        let address = Self::build_disambiguated_path(nodes, &indices).join("/");
        let viewers = is_the_viewers(nodes, &indices);
        let key = explicit_param.unwrap_or_else(|| "value".to_string());
        if key == "value" {
            Self::refuse_clearing_a_key(nodes, &indices)?;
        }
        let node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("Target", target))?;
        // What the template says stands again, as it does for a field nobody wrote. Left holding
        // nothing, the field read as empty until the document was opened again, whatever its
        // template gave it.
        let stands = node.parameters.get(&marks::template_of(&key)).cloned();
        // A field an entry or an instance wrote does not hold what its template gave it: the text,
        // read again without the line, does.
        let from_the_text = stands.is_none() && node.parameters.contains_key(marks::EXPLICIT_CHILD_OVERRIDE);
        match &stands {
            Some(value) => {
                node.parameters.insert(key.clone(), value.clone());
                if key == "value" {
                    node.parameters.remove(marks::EXPLICIT_CHILD_OVERRIDE);
                }
            }
            None => {
                node.parameters.remove(&key);
            }
        }
        if key == "value" {
            node.parameters.remove(marks::COMPUTED_VALUE);
        }
        // Same fault `inc` had: without clearing the fingerprint the serializer writes the node
        // back as the text it was read from, so clearing a field changes nothing on disk.
        node.set_source_fingerprint(None);
        // A cleared value with no template has nothing to carry, so the viewer is given null to
        // hold instead.
        let named = if key == "value" { address } else { format!("{}/{}", address, key) };
        note_write(viewers, named, stands.unwrap_or(OverseerValue::Null));
        if key != "value" {
            note_parameter_written();
        }
        if from_the_text {
            note_read_again();
        }
        Ok(())
    }

    // Create a list item by cloning template definition and marking template-derived fields
    /// Cut a cloned subtree loose from the text the template was written in.
    ///
    /// The root of a new instance already does this; its children were being cloned wholesale,
    /// keeping ids that point at the template's own source. The serializer replays a node from
    /// there when it can, so every entry added to a list arrived carrying the template's
    /// comments - one more copy of "// Per 100 g - the canonical side" per food, for ever.
    ///
    /// A new entry has no source text of its own. Saying so is the whole fix: what it needs
    /// written is computed from the node instead.
    pub(super) fn forget_where_the_template_came_from(node: &mut OverseerNode) {
        node.set_source_id(None);
        node.set_source_fingerprint(None);
        node.source_snapshot = None;
        // Spacing belonged to the template's layout, not to this entry.
        node.leading_blank_lines = 0;
        for child in node.children.iter_mut() {
            Self::forget_where_the_template_came_from(child);
        }
    }
}
