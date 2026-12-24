//! Vocabularies: the lists that say how a value is named and drawn.

use crate::types::{OverseerNode, OverseerValue};
use super::summaries::Summarised;
use super::{
    ENTRY, EvaluationContext, FormulaEvaluator, FormulaExpression, MethodCall, VocabularyEntry,
    VocabularyReading,
};

impl FormulaEvaluator {
    /// The fields of an entry a vocabulary draws its chip from - see `readVocabulary` in the page.
    pub const VOCABULARY_FIELDS: [&'static str; 6] = ["name", "title", "color", "colour", "icon", "shape"];

    /// How the field `field` of an entry made from `template` can be had for an entry in a part
    /// not read, for a vocabulary: `None` when the template has no such field, `Some(None)` when
    /// it cannot be had without reading the part.
    ///
    /// A field the entry writes, with no formula about it, is summarised. One worked out by a
    /// formula is worked out again for each entry, when the formula reads nothing of the entry
    /// but the fields beside it, by `../`, which are summarised, and nothing of the document but
    /// what it names from its top, `/`, which the list itself is not: a closed task's chip in the
    /// colour of its status, `$(/project/Statuses.filter(|s| s/tag == ../status).map(|s| s/color).first())`.
    pub fn vocabulary_reading(template: &OverseerNode, list: &str, field: &str) -> Option<Option<VocabularyReading>> {
        let found = Self::accessible_child(template, field)?;
        if !Self::worked_out(found) {
            return Some(Some(VocabularyReading::Written));
        }
        let Some(OverseerValue::Formula(text)) = found.parameters.get("value") else { return Some(None) };
        let Ok(expression) = Self::parse_expression(text.trim()) else { return Some(None) };
        let mut beside = Vec::new();
        let Some(body) = Self::over_the_entry(&expression, &[], list, &mut beside) else { return Some(None) };
        beside.sort();
        beside.dedup();
        let written = beside.iter().all(|name| {
            name != field && Self::accessible_child(template, name).is_some_and(|n| !Self::worked_out(n))
        });
        if !written {
            return Some(None);
        }
        let lambda = FormulaExpression::Lambda { params: vec![ENTRY.to_string()], body: Box::new(body) };
        Some(Some(VocabularyReading::Worked { lambda, beside }))
    }

    /// A formula of an entry's field as a lambda's body over the entry - its `../` read from
    /// `ENTRY` - if it reads nothing else of the entry or around it; the fields it reads by `../`
    /// go to `beside`.
    fn over_the_entry(
        expr: &FormulaExpression,
        params: &[String],
        list: &str,
        beside: &mut Vec<String>,
    ) -> Option<FormulaExpression> {
        let path = |path: &[String], beside: &mut Vec<String>| -> Option<Vec<String>> {
            let first = path.first()?;
            if first == ".." {
                let name = path.get(1).filter(|n| *n != ".." && *n != ".")?;
                beside.push(name.clone());
                Some(std::iter::once(ENTRY.to_string()).chain(path[1..].iter().cloned()).collect())
            } else if (first == "/" && !path.iter().any(|s| s == list || s == ".."))
                || (params.contains(first) && !path.iter().any(|s| s == ".."))
            {
                Some(path.to_vec())
            } else {
                None
            }
        };
        let each = |e: &FormulaExpression, beside: &mut Vec<String>| Self::over_the_entry(e, params, list, beside);
        Some(match expr {
            FormulaExpression::Number(_) | FormulaExpression::StringLiteral(_) | FormulaExpression::BooleanLiteral(_) => expr.clone(),
            FormulaExpression::FieldReference(name) if params.contains(name) => expr.clone(),
            FormulaExpression::FieldReference(_) => return None,
            FormulaExpression::PathReference(p) => FormulaExpression::PathReference(path(p, beside)?),
            FormulaExpression::PathParam { path: p, param } => {
                FormulaExpression::PathParam { path: path(p, beside)?, param: param.clone() }
            }
            FormulaExpression::Lambda { params: inner, body } => {
                let all: Vec<String> = params.iter().chain(inner.iter()).cloned().collect();
                FormulaExpression::Lambda {
                    params: inner.clone(),
                    body: Box::new(Self::over_the_entry(body, &all, list, beside)?),
                }
            }
            FormulaExpression::MethodChain { base, calls } => {
                let base = Box::new(each(base, beside)?);
                let mut made = Vec::new();
                for call in calls {
                    let mut args = Vec::new();
                    for arg in &call.args {
                        args.push(each(arg, beside)?);
                    }
                    made.push(MethodCall { name: call.name.clone(), args });
                }
                FormulaExpression::MethodChain { base, calls: made }
            }
            FormulaExpression::UnaryOp { operator, expr } => {
                FormulaExpression::UnaryOp { operator: operator.clone(), expr: Box::new(each(expr, beside)?) }
            }
            FormulaExpression::BinaryOp { left, operator, right } => FormulaExpression::BinaryOp {
                left: Box::new(each(left, beside)?),
                operator: operator.clone(),
                right: Box::new(each(right, beside)?),
            },
            FormulaExpression::FunctionCall { name, args } => {
                let mut made = Vec::new();
                for arg in args {
                    made.push(each(arg, beside)?);
                }
                FormulaExpression::FunctionCall { name: name.clone(), args: made }
            }
            FormulaExpression::Conditional { condition, then_branch, else_branch } => FormulaExpression::Conditional {
                condition: Box::new(each(condition, beside)?),
                then_branch: match then_branch {
                    Some(then) => Some(Box::new(each(then, beside)?)),
                    None => None,
                },
                else_branch: Box::new(each(else_branch, beside)?),
            },
            FormulaExpression::PathFollow { base, segments } if !segments.iter().any(|s| s == "..") => {
                FormulaExpression::PathFollow { base: Box::new(each(base, beside)?), segments: segments.clone() }
            }
            FormulaExpression::PathFollow { .. } => return None,
        })
    }

    /// What a vocabulary takes of an entry the window leaves out, which holds only what it writes
    /// and is not worked out: those of `VOCABULARY_FIELDS` that `template` holds, as text - each
    /// as the entry writes it or the template has it, or worked out from those by the reading a
    /// part not read gets (see `vocabulary_reading`) - so its chip draws as it would with the
    /// entry in view. A field that cannot be had that way is left out, and an entry without a key
    /// is `None`.
    pub fn chip_fields_of(
        entry: &OverseerNode,
        template: &OverseerNode,
        list: &str,
        key: &str,
        context: &EvaluationContext,
    ) -> Option<(String, Vec<(String, String)>)> {
        let written = |name: &str| -> OverseerValue {
            [entry, template]
                .into_iter()
                .filter_map(|from| Self::accessible_child(from, name)?.parameters.get("value").cloned())
                .find(|value| !matches!(value, OverseerValue::Formula(_)))
                .unwrap_or(OverseerValue::Null)
        };
        let text = |value: &OverseerValue| match value {
            OverseerValue::Null => None,
            value => Some(Self::value_to_string(value)).filter(|s| !s.is_empty()),
        };
        let keyed = text(&written(key))?;
        let mut said = Vec::new();
        for field in Self::VOCABULARY_FIELDS {
            if field == key {
                continue;
            }
            let value = match Self::vocabulary_reading(template, list, field) {
                Some(Some(VocabularyReading::Written)) => written(field),
                Some(Some(VocabularyReading::Worked { lambda, beside })) => {
                    let mut held = OverseerNode::new(ENTRY.to_string());
                    for name in &beside {
                        let mut copy = OverseerNode::new(name.clone());
                        copy.parameters.insert("value".to_string(), written(name));
                        held.children.push(copy);
                    }
                    Self::eval_lambda(&lambda, None, Some(&held), None, context).unwrap_or(OverseerValue::Null)
                }
                _ => continue,
            };
            if let Some(value) = text(&value) {
                said.push((field.to_string(), value));
            }
        }
        Some((keyed, said))
    }

    /// What a vocabulary takes of each entry in a list's parts not read: its key, and those of
    /// `VOCABULARY_FIELDS` its template holds, as text - see `vocabulary_reading`. A field is read
    /// by one chain of its own, so each is summarised and kept on its own; none of them filters,
    /// so within a part they give one value for each entry, in the same order. An entry without a
    /// key is left out.
    pub fn unread_vocabulary(
        list: &OverseerNode,
        key: &str,
        context: &EvaluationContext,
    ) -> Result<Vec<VocabularyEntry>, String> {
        let (_, template) =
            crate::partsums::template_of(list).ok_or_else(|| "its entries' template is not known".to_string())?;
        let mut kept: std::collections::HashMap<String, Vec<OverseerValue>> = std::collections::HashMap::new();
        let mut written = |field: &str| -> Result<Vec<OverseerValue>, String> {
            if let Some(values) = kept.get(field) {
                return Ok(values.clone());
            }
            let x = "x".to_string();
            let chain = Summarised {
                keyed: None,
                steps: vec![MethodCall {
                    name: "map".to_string(),
                    args: vec![FormulaExpression::Lambda {
                        params: vec![x.clone()],
                        body: Box::new(FormulaExpression::PathReference(vec![x, field.to_string()])),
                    }],
                }],
                projection: None,
                fields: vec![field.to_string()],
                name: format!("vocabulary | {}", field),
                plot: None,
            };
            let values = Self::unread_values(list, &[], &chain, context)?;
            kept.insert(field.to_string(), values.clone());
            Ok(values)
        };
        let keys = written(key)?;
        let mut fields = Vec::new();
        for field in Self::VOCABULARY_FIELDS {
            if field == key {
                continue;
            }
            let values = match Self::vocabulary_reading(&template, &list.name, field) {
                None => continue,
                Some(None) => return Err(format!("its entries' field '{}' cannot be had from summaries", field)),
                Some(Some(VocabularyReading::Written)) => written(field)?,
                Some(Some(VocabularyReading::Worked { lambda, beside })) => {
                    let mut read = Vec::new();
                    for name in &beside {
                        let values = written(name)?;
                        if values.len() != keys.len() {
                            return Err(format!("its entries' field '{}' did not give one value each", name));
                        }
                        read.push(values);
                    }
                    (0..keys.len())
                        .map(|at| {
                            let mut entry = OverseerNode::new(ENTRY.to_string());
                            for (name, values) in beside.iter().zip(&read) {
                                let mut held = OverseerNode::new(name.clone());
                                held.parameters.insert("value".to_string(), values[at].clone());
                                entry.children.push(held);
                            }
                            Self::eval_lambda(&lambda, None, Some(&entry), None, context).unwrap_or(OverseerValue::Null)
                        })
                        .collect()
                }
            };
            if values.len() != keys.len() {
                return Err(format!("its entries' field '{}' did not give one value each", field));
            }
            fields.push((field, values));
        }
        let text = |value: &OverseerValue| match value {
            OverseerValue::Null => None,
            value => Some(Self::value_to_string(value)).filter(|s| !s.is_empty()),
        };
        Ok(keys
            .iter()
            .enumerate()
            .filter_map(|(at, key)| {
                let key = text(key)?;
                let said = fields
                    .iter()
                    .filter_map(|(field, values)| Some((field.to_string(), text(&values[at])?)))
                    .collect();
                Some((key, said))
            })
            .collect())
    }
}
