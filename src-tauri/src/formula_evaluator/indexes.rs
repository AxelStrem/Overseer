//! Filters answered from an index of the entries, and conditions worked out once for a list.

use crate::types::{OverseerNode, OverseerValue};
use super::pass::INDEX_ANSWERS;
use super::{BinaryOperator, EvaluationContext, FormulaEvaluator, FormulaExpression, ListItem};

/// What an entry is grouped under in an `EqualityIndex`: a value in the form in which two values
/// `compare_values` calls equal are the same key.
///
/// - Strings are equal exactly when the texts they are compared by match - see `text_compared`.
/// - Numbers, integer or not, are compared as `f64`, so they are keyed by the bits of that
///   `f64`, with `-0.0` folded into `0.0`. NaN compares equal to every number, and an integer past
///   2^53 is not exactly an `f64`, so neither has a key.
/// - Booleans are equal exactly when they are the same.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum IndexKey {
    Text(String),
    Number(u64),
    Truth(bool),
}

impl IndexKey {
    fn of(value: &OverseerValue) -> Option<IndexKey> {
        const EXACT: i64 = 1 << 53;
        let number = |n: f64| (!n.is_nan()).then(|| IndexKey::Number((n + 0.0).to_bits()));
        match value {
            OverseerValue::String(_) => Some(IndexKey::Text(FormulaEvaluator::text_compared(value).into_owned())),
            OverseerValue::Integer(i) if (-EXACT..=EXACT).contains(i) => number(*i as f64),
            OverseerValue::Float(f) => number(*f),
            OverseerValue::Boolean(b) => Some(IndexKey::Truth(*b)),
            _ => None,
        }
    }
}

/// Where each entry of a list sits, by the value one of its fields holds.
///
/// Built once for a list and a field, then used by every `x/field == <value>` filter on it for
/// the rest of the pass. Only for a list whose entries all hold the same kind of `IndexKey`, and
/// only asked about a value of that kind: across kinds equality is not transitive - `5` equals
/// `"5"`, yet `5.0` does not equal `"5.0"` - and an index cannot stand in for a comparison that
/// is not.
#[derive(Default)]
pub(super) struct EqualityIndex {
    at: std::collections::HashMap<IndexKey, Vec<usize>>,
    kind: Option<std::mem::Discriminant<IndexKey>>,
}

impl EqualityIndex {
    /// Notes that the entry at `at` holds `value`. `None` when it cannot be indexed, which
    /// means the whole list cannot.
    fn add(&mut self, value: &OverseerValue, at: usize) -> Option<()> {
        let key = IndexKey::of(value)?;
        let kind = std::mem::discriminant(&key);
        if *self.kind.get_or_insert(kind) != kind {
            return None;
        }
        self.at.entry(key).or_default().push(at);
        Some(())
    }

    /// The entries holding a value equal to `wanted`, or `None` when the index cannot say.
    fn positions(&self, wanted: &OverseerValue) -> Option<Vec<usize>> {
        let key = IndexKey::of(wanted)?;
        if self.kind.is_some_and(|kind| kind != std::mem::discriminant(&key)) {
            return None;
        }
        Some(self.at.get(&key).cloned().unwrap_or_default())
    }
}

/// What an equality index groups a list's entries by: a field they hold, or a function of their
/// own fields, as a lambda over the entry - `|x| day(x/finished_at)`.
pub(super) enum IndexedBy {
    Field(String),
    Function(FormulaExpression),
}

impl IndexedBy {
    /// The name the index is kept under for its list during a pass.
    pub(super) fn name(&self) -> String {
        match self {
            IndexedBy::Field(field) => field.clone(),
            IndexedBy::Function(function) => format!("{:?}", function),
        }
    }
}

impl FormulaEvaluator {
    /// `node/field`, when it can be answered by reading rather than by evaluating.
    ///
    /// `None` means "ask the general path" - the field is not a child, or its value is a formula
    /// that has not been worked out yet. Both are handled there and neither is worth duplicating.
    /// Which entries of a list hold `wanted` in `field`, by position.
    ///
    /// `None` means "walk it yourself", never "nothing matched", so a list the index cannot
    /// describe is answered exactly as it was before this existed. `build` is only called the
    /// first time this list and field are asked about during a pass.
    pub(super) fn positions_holding(
        base: usize,
        field: &str,
        wanted: &OverseerValue,
        build: impl FnOnce() -> Option<EqualityIndex>,
    ) -> Option<Vec<usize>> {
        // A value no index could hold is never worth building one for.
        IndexKey::of(wanted)?;
        let key = (base, field.to_string());
        // Built outside the cache: building reads the entries' fields, working out on demand any
        // that are not yet, and what those read may ask for an index too. Until it is built this
        // one stands as one that cannot be, so a read that comes back round to it walks the list
        // rather than building it again.
        let wanted_built = Self::with_index_cache(|slot| {
            // No pass running: nothing is holding the document still, so nothing is indexed.
            let cache = slot.as_mut()?;
            if cache.contains_key(&key) {
                return Some(false);
            }
            cache.insert(key.clone(), None);
            Some(true)
        })?;
        if wanted_built {
            let built = build();
            Self::with_index_cache(|slot| {
                if let Some(cache) = slot.as_mut() {
                    cache.insert(key.clone(), built);
                }
            });
        }
        let answer = Self::with_index_cache(|slot| {
            slot.as_ref()?
                .get(&key)?
                .as_ref()
                .and_then(|index| index.positions(wanted))
        });
        if answer.is_some() {
            INDEX_ANSWERS.with(|n| n.set(n.get() + 1));
        }
        answer
    }

    /// Group nodes by the value held in one of their fields.
    ///
    /// Gives up on the whole list as soon as one entry holds nothing there yet, or a value of
    /// another kind than the rest - see `EqualityIndex`. Equality across kinds is not transitive,
    /// so an index built over a mixture would answer differently from the walk it stands in for,
    /// and a filter that quietly returns the wrong rows is worse than a slow one.
    pub(super) fn index_of_nodes(nodes: &[&OverseerNode], field: &str) -> Option<EqualityIndex> {
        let mut index = EqualityIndex::default();
        for (at, node) in nodes.iter().enumerate() {
            index.add(&Self::field_already_known(node, field)?, at)?;
        }
        Some(index)
    }

    /// The same, for a chain that carries plain values alongside nodes. A value has no fields, so
    /// one anywhere in the list means it cannot be indexed.
    pub(super) fn index_of_items(list: &[ListItem], field: &str) -> Option<EqualityIndex> {
        let mut index = EqualityIndex::default();
        for (at, item) in list.iter().enumerate() {
            let ListItem::Node(node) = item else {
                return None;
            };
            index.add(&Self::field_already_known(node, field)?, at)?;
        }
        Some(index)
    }

    /// The same, grouped by what a function of the entry gives for each - see `IndexedBy`. An
    /// entry the function cannot be worked out for is left out, as the walk leaves out an entry
    /// its predicate fails on; one it gives a value no index holds for means the list cannot be
    /// indexed, as for a field.
    pub(super) fn index_of_items_by(
        list: &[ListItem],
        by: &IndexedBy,
        entries: &Option<std::rc::Rc<[String]>>,
        context: &EvaluationContext,
    ) -> Option<EqualityIndex> {
        let function = match by {
            IndexedBy::Field(field) => return Self::index_of_items(list, field),
            IndexedBy::Function(function) => function,
        };
        let mut index = EqualityIndex::default();
        for (at, item) in list.iter().enumerate() {
            let ListItem::Node(node) = item else {
                return None;
            };
            if let Ok(held) = Self::eval_lambda_over(function, None, Some(*node), None, entries, context) {
                index.add(&held, at)?;
            }
        }
        Some(index)
    }

    /// A predicate of the shape `f(x) == <literal>`, once the hoist has made the other side a
    /// string, a number or a boolean: what to index the list by, and the value. `f` reads only its entry's own fields, through
    /// functions of nothing else - as a summary's key does, see `summarised` - so what it gives
    /// for an entry is the same for every reader during a pass. A bare field is
    /// `direct_field_comparison`'s.
    pub(super) fn entry_function_comparison(lambda: &FormulaExpression) -> Option<(IndexedBy, OverseerValue)> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        let [param] = params.as_slice() else { return None };
        let FormulaExpression::BinaryOp { left, operator: BinaryOperator::Equal, right } = body.as_ref() else {
            return None;
        };
        let literal = |e: &FormulaExpression| match e {
            FormulaExpression::StringLiteral(s) => Some(OverseerValue::String(s.clone())),
            FormulaExpression::Number(n) => Some(OverseerValue::Float(*n)),
            FormulaExpression::BooleanLiteral(b) => Some(OverseerValue::Boolean(*b)),
            _ => None,
        };
        let (side, wanted) = match (literal(left), literal(right)) {
            (None, Some(wanted)) => (left.as_ref(), wanted),
            (Some(wanted), None) => (right.as_ref(), wanted),
            _ => return None,
        };
        if matches!(side, FormulaExpression::PathReference(path) if path.len() == 2)
            || !Self::mentions_binding(side, param)
            || !Self::reads_only_its_entry(side, params, &mut Vec::new())
        {
            return None;
        }
        let function = FormulaExpression::Lambda { params: params.clone(), body: Box::new(side.clone()) };
        Some((IndexedBy::Function(function), wanted))
    }

    /// For a predicate of conditions joined by `&&`, one of them a field held equal to a value:
    /// the entries the index says hold it, and the predicate left to ask of them.
    ///
    /// The index answers `x/field == "..."` outright, but only when that is the whole predicate,
    /// and one that asks a second thing walked the list instead. The rules in tasks.os each ask
    /// the history `h/rule == ../trigger && h/failed == false` - once to count what was done, once
    /// more to find when it last was - and walked every record of it to answer either, which was
    /// most of what marking a task done spent on formulas.
    ///
    /// The answer is the walk's. An entry that fails one of the conditions fails them all, so the
    /// ones the index leaves out are ones the walk would have left out; and `positions_holding`
    /// answers only when every entry holds a value of the kind asked about there, as for the
    /// single comparison. Every condition an index answers is answered so, and the entries all
    /// of them hold are what is left to ask the rest of. `None` means walk it.
    ///
    /// With `functions`, a condition comparing a function of the entry's own fields with a value,
    /// `day(x/finished_at) == ../day_key`, is answered from an index of what that function gives.
    pub(super) fn narrowed_by_an_indexed_condition(
        base: usize,
        lambda: &FormulaExpression,
        context: &EvaluationContext,
        functions: bool,
        mut build: impl FnMut(&IndexedBy) -> Option<EqualityIndex>,
    ) -> Option<(Vec<usize>, FormulaExpression)> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        if params.len() != 1 {
            return None;
        }
        let mut conditions = Vec::new();
        Self::conditions_of(body, &mut conditions);
        // One condition is the single comparison, which the caller already asks the index about.
        if conditions.len() < 2 {
            return None;
        }
        let alone = |condition: &FormulaExpression| FormulaExpression::Lambda {
            params: params.clone(),
            body: Box::new(condition.clone()),
        };
        // Every condition an index answers narrows the list, each to the entries the others
        // left: a record's `day(y/time) == day(time) && y/eid == eid` is the few records of one
        // exercise on one day, where either alone is dozens.
        let mut at: Option<Vec<usize>> = None;
        let mut rest: Vec<&FormulaExpression> = Vec::new();
        for condition in &conditions {
            let alone = alone(condition);
            let alone = Self::same_day_as_day_equality(&alone).unwrap_or(alone);
            let hoisted = Self::with_invariant_side_resolved(&alone, context);
            let hoisted = hoisted.as_ref().unwrap_or(&alone);
            let indexed = match Self::direct_field_comparison(hoisted) {
                Some((field, BinaryOperator::Equal, wanted, _)) => Some((IndexedBy::Field(field), wanted)),
                Some(_) => None,
                None if functions => Self::entry_function_comparison(hoisted),
                None => None,
            };
            let found = indexed.and_then(|(by, wanted)| Self::positions_holding(base, &by.name(), &wanted, || build(&by)));
            match (found, &mut at) {
                (Some(found), None) => at = Some(found),
                // Both in the order of the list, so the entries in both are found in one walk.
                (Some(found), Some(so_far)) => {
                    let mut theirs = found.into_iter().peekable();
                    so_far.retain(|i| {
                        while theirs.next_if(|j| j < i).is_some() {}
                        theirs.peek() == Some(i)
                    });
                }
                (None, _) => rest.push(condition),
            }
        }
        let at = at?;
        // Every condition answered: what is left asks nothing more of the entries found.
        let rest = rest
            .into_iter()
            .cloned()
            .reduce(|left, right| FormulaExpression::BinaryOp {
                left: Box::new(left),
                operator: BinaryOperator::And,
                right: Box::new(right),
            })
            .unwrap_or(FormulaExpression::BooleanLiteral(true));
        Some((at, alone(&rest)))
    }

    /// `|x| same_day(a, b)` written as `|x| day(a) == day(b)`, which means the same: both read
    /// each side as a local date through `to_local_date`, and both fail when either side cannot
    /// be read as one. The second is a comparison, so its side that does not read the entry is
    /// worked out once and the other answered from an index of `day(..)` - see
    /// `entry_function_comparison`. A chart's plot asking for each of its points which records
    /// fall on the point's day walked every record for every point.
    pub(super) fn same_day_as_day_equality(lambda: &FormulaExpression) -> Option<FormulaExpression> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        let FormulaExpression::FunctionCall { name, args } = body.as_ref() else {
            return None;
        };
        let [a, b] = args.as_slice() else { return None };
        if name != "same_day" {
            return None;
        }
        let day = |of: &FormulaExpression| {
            Box::new(FormulaExpression::FunctionCall { name: "day".to_string(), args: vec![of.clone()] })
        };
        Some(FormulaExpression::Lambda {
            params: params.clone(),
            body: Box::new(FormulaExpression::BinaryOp { left: day(a), operator: BinaryOperator::Equal, right: day(b) }),
        })
    }

    /// The conditions an `&&` joins, however it is bracketed.
    pub(super) fn conditions_of<'e>(expr: &'e FormulaExpression, out: &mut Vec<&'e FormulaExpression>) {
        match expr {
            FormulaExpression::BinaryOp {
                left,
                operator: BinaryOperator::And,
                right,
            } => {
                Self::conditions_of(left, out);
                Self::conditions_of(right, out);
            }
            other => out.push(other),
        }
    }

    pub(super) fn field_already_known(node: &OverseerNode, field: &str) -> Option<OverseerValue> {
        let child = Self::accessible_child(node, field)?;
        Self::value_of_node(child)
    }

    /// A predicate of the shape `x/field <op> literal`, in the pieces needed to run it directly.
    ///
    /// Only reached after the invariant side has been hoisted, which is what turns the other half
    /// into a literal. The flag says which side the field was on, because `<` does not mean the
    /// same thing read backwards.
    pub(super) fn direct_field_comparison(
        lambda: &FormulaExpression,
    ) -> Option<(String, BinaryOperator, OverseerValue, bool)> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        if params.len() != 1 {
            return None;
        }
        let param = &params[0];
        let FormulaExpression::BinaryOp {
            left,
            operator,
            right,
        } = body.as_ref()
        else {
            return None;
        };

        let field_of = |e: &FormulaExpression| -> Option<String> {
            match e {
                FormulaExpression::PathReference(path)
                    if path.len() == 2 && &path[0] == param =>
                {
                    Some(path[1].clone())
                }
                _ => None,
            }
        };
        let literal_of = |e: &FormulaExpression| -> Option<OverseerValue> {
            match e {
                FormulaExpression::StringLiteral(s) => Some(OverseerValue::String(s.clone())),
                FormulaExpression::Number(n) => Some(OverseerValue::Float(*n)),
                FormulaExpression::BooleanLiteral(b) => Some(OverseerValue::Boolean(*b)),
                _ => None,
            }
        };

        if let (Some(field), Some(value)) = (field_of(left), literal_of(right)) {
            return Some((field, operator.clone(), value, true));
        }
        if let (Some(field), Some(value)) = (field_of(right), literal_of(left)) {
            return Some((field, operator.clone(), value, false));
        }
        None
    }

    /// Whether an expression reads a lambda's parameter anywhere inside it.
    ///
    /// Conservative on purpose: anything this cannot see into is assumed to mention it, so the
    /// optimisation that asks the question is skipped rather than applied wrongly. A new kind of
    /// expression therefore costs speed, never correctness.
    pub(super) fn mentions_binding(expr: &FormulaExpression, name: &str) -> bool {
        match expr {
            FormulaExpression::Number(_)
            | FormulaExpression::StringLiteral(_)
            | FormulaExpression::BooleanLiteral(_) => false,
            FormulaExpression::FieldReference(field) => field == name,
            FormulaExpression::PathReference(path) => path.first().is_some_and(|s| s == name),
            FormulaExpression::PathParam { path, .. } => path.first().is_some_and(|s| s == name),
            // A nested lambda that names the same parameter shadows this one, so anything under
            // it is talking about a different binding.
            FormulaExpression::Lambda { params, body } => {
                !params.iter().any(|p| p == name) && Self::mentions_binding(body, name)
            }
            FormulaExpression::MethodChain { base, calls } => {
                Self::mentions_binding(base, name)
                    || calls
                        .iter()
                        .any(|c| c.args.iter().any(|a| Self::mentions_binding(a, name)))
            }
            FormulaExpression::UnaryOp { expr, .. } => Self::mentions_binding(expr, name),
            FormulaExpression::BinaryOp { left, right, .. } => {
                Self::mentions_binding(left, name) || Self::mentions_binding(right, name)
            }
            FormulaExpression::FunctionCall { args, .. } => {
                args.iter().any(|a| Self::mentions_binding(a, name))
            }
            FormulaExpression::Conditional {
                condition,
                then_branch,
                else_branch,
            } => {
                Self::mentions_binding(condition, name)
                    || then_branch.as_ref().is_some_and(|then| Self::mentions_binding(then, name))
                    || Self::mentions_binding(else_branch, name)
            }
            FormulaExpression::PathFollow { base, .. } => Self::mentions_binding(base, name),
        }
    }

    /// The same value, written as an expression - so it can be put back into a predicate.
    ///
    /// Only the three kinds a literal can be. Anything else (a timestamp, a node) is left alone
    /// and the caller falls back to evaluating it per element, which is what it did before.
    fn as_literal(value: &OverseerValue) -> Option<FormulaExpression> {
        match value {
            OverseerValue::String(s) => Some(FormulaExpression::StringLiteral(s.clone())),
            OverseerValue::Integer(i) => Some(FormulaExpression::Number(*i as f64)),
            OverseerValue::Float(f) => Some(FormulaExpression::Number(*f)),
            OverseerValue::Boolean(b) => Some(FormulaExpression::BooleanLiteral(*b)),
            _ => None,
        }
    }

    /// A predicate with the part that cannot change already worked out.
    ///
    /// `|x| x/handle == ../../food` compares something about the element against something about
    /// the document, and only the first half differs from one element to the next. The second is
    /// evaluated once here and substituted, so a scan of a hundred and thirty-five foods costs
    /// one walk up the document instead of a hundred and thirty-five.
    ///
    /// Returns `None` when there is nothing to gain - either side mentioning the parameter, a
    /// value that has no literal form, or an expression that is not a comparison at all - and the
    /// caller evaluates the original, exactly as before.
    pub(super) fn with_invariant_side_resolved(
        lambda: &FormulaExpression,
        context: &EvaluationContext,
    ) -> Option<FormulaExpression> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        if params.len() != 1 {
            return None;
        }
        let param = &params[0];
        let FormulaExpression::BinaryOp {
            left,
            operator,
            right,
        } = body.as_ref()
        else {
            return None;
        };
        // Comparisons only. Arithmetic would be just as safe to fold, but a filter's predicate is
        // a comparison in every document written so far and the narrower rule is easier to trust.
        if !matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::LessThan
                | BinaryOperator::LessThanOrEqual
                | BinaryOperator::GreaterThan
                | BinaryOperator::GreaterThanOrEqual
        ) {
            return None;
        }

        let left_varies = Self::mentions_binding(left, param);
        let right_varies = Self::mentions_binding(right, param);
        // One side must vary and the other must not, or there is nothing to hoist.
        if left_varies == right_varies {
            return None;
        }

        let invariant = if left_varies { right } else { left };
        // A failure here is not an error: the predicate may be written so that this side only
        // makes sense for some elements. Left alone, it behaves as it always did.
        let resolved = Self::evaluate_expression(invariant, context).ok()?;
        let literal = Self::as_literal(&resolved)?;

        let (new_left, new_right) = if left_varies {
            (left.clone(), Box::new(literal))
        } else {
            (Box::new(literal), right.clone())
        };
        Some(FormulaExpression::Lambda {
            params: params.clone(),
            body: Box::new(FormulaExpression::BinaryOp {
                left: new_left,
                operator: operator.clone(),
                right: new_right,
            }),
        })
    }
}
