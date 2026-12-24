//! Chains answered from the summaries of parts not read.

use crate::types::{OverseerNode, OverseerValue};
use super::{
    BinaryOperator, EvaluationContext, FormulaEvaluator, FormulaExpression, ListItem, MethodCall,
};

// ================= Method chain evaluation helpers =================

/// A chain over a list that summaries of the parts the list has not read can answer - see
/// `FormulaEvaluator::summarised`.
pub(super) struct Summarised {
    /// What a filter compares with its reader: the entry's side, as a lambda over the entry -
    /// `|x| x/parent`, `|x| day(x/finished_at)` - the reader's side, whether the entry's side
    /// is on the left, and whether the entry's side holds several values of which one is to be
    /// the reader's - `x/labels.filter(|t| t == ../tag).count() > 0` - rather than being it.
    pub(super) keyed: Option<(FormulaExpression, FormulaExpression, bool, bool)>,
    /// The filters and maps each entry goes through, that comparison taken out.
    pub(super) steps: Vec<MethodCall>,
    /// What the last step reads of each item, as `sum(|x| x/points)` does.
    pub(super) projection: Option<FormulaExpression>,
    /// The fields of an entry the chain reads.
    pub(super) fields: Vec<String>,
    /// The chain, as its summaries are kept under.
    pub(super) name: String,
    /// A chart's plot: the `x` and `y` lambdas each entry the chain keeps is drawn at, kept in
    /// `Summary::points` - see `plot_from_summaries`.
    pub(super) plot: Option<(FormulaExpression, FormulaExpression)>,
}

impl FormulaEvaluator {
    /// Whether a chain over a list with parts can be answered from summaries of the parts the list
    /// has not read, and if so, what is made of each entry - see `partsums`.
    ///
    /// The chain filters and maps, and ends in `count`, `sum`, `min`, `max` or `avg`: what it makes
    /// of each entry is the same wherever the entry is, and the last step adds the entries up in
    /// any order. Each lambda reads only its entry - its fields, constants, and functions of them
    /// that read nothing else, no clock among them - so a part is summarised once for every reader.
    /// The one thing a filter may compare with its reader is a function of the entry's fields
    /// alone - `x/parent == ../handle`, `day(x/finished_at) == ../day` - joined to the rest by
    /// `&&`: a summary then keeps what each entry gave by what that function gives for it, and a
    /// reader looks its own value up in it. Or that condition asks whether such a function, a
    /// `tags` field or a list, holds the reader's value among its items -
    /// `x/labels.filter(|t| t == ../tag).count() > 0` - and the entry is kept under each of them.
    pub(super) fn summarised(calls: &[MethodCall]) -> Option<Summarised> {
        let (last, steps) = calls.split_last()?;
        let mapped = steps.iter().any(|c| c.name == "map");
        let projection = match (last.name.as_str(), last.args.as_slice()) {
            ("count", []) => None,
            ("sum" | "avg" | "average", []) | ("min" | "max", []) if mapped => None,
            ("sum" | "avg" | "average" | "min" | "max", [lambda @ FormulaExpression::Lambda { params, .. }])
                if params.len() == 1 =>
            {
                Some(lambda.clone())
            }
            _ => return None,
        };
        let mut fields = Vec::new();
        let mut keyed = None;
        let mut kept = Vec::new();
        for (position, step) in steps.iter().enumerate() {
            if !matches!(step.name.as_str(), "filter" | "map") {
                return None;
            }
            let [FormulaExpression::Lambda { params, body }] = step.args.as_slice() else { return None };
            if params.len() != 1 {
                return None;
            }
            if Self::reads_only_its_entry(body, params, &mut fields) {
                kept.push(step.clone());
                continue;
            }
            if position != 0 || step.name != "filter" {
                return None;
            }
            let mut conditions = Vec::new();
            Self::conditions_of(body, &mut conditions);
            let mut rest = Vec::new();
            for condition in conditions {
                if Self::reads_only_its_entry(condition, params, &mut fields) {
                    rest.push(condition.clone());
                    continue;
                }
                if keyed.is_some() {
                    return None;
                }
                if let Some((side, reader)) = Self::membership_of(condition, &params[0]) {
                    let mut read = Vec::new();
                    if !Self::reads_only_its_entry(side, params, &mut read) {
                        return None;
                    }
                    fields.extend(read);
                    let lambda = FormulaExpression::Lambda { params: params.clone(), body: Box::new(side.clone()) };
                    keyed = Some((lambda, reader.clone(), true, true));
                    continue;
                }
                let FormulaExpression::BinaryOp { left, operator: BinaryOperator::Equal, right } = condition else {
                    return None;
                };
                // The entry's side reads its entry and nothing else, the reader's side no entry
                // at all. Both reading only the entry would have kept the condition above.
                let of_entry = |e: &FormulaExpression| {
                    let mut read = Vec::new();
                    (Self::mentions_binding(e, &params[0]) && Self::reads_only_its_entry(e, params, &mut read))
                        .then_some(read)
                };
                let (side, reader, on_left) = if Self::mentions_binding(right, &params[0]) {
                    (right, left, false)
                } else {
                    (left, right, true)
                };
                if Self::mentions_binding(reader, &params[0]) {
                    return None;
                }
                let read = of_entry(side)?;
                fields.extend(read);
                let lambda = FormulaExpression::Lambda { params: params.clone(), body: side.clone() };
                keyed = Some((lambda, (**reader).clone(), on_left, false));
            }
            if let Some(rest) = rest.into_iter().reduce(|left, right| FormulaExpression::BinaryOp {
                left: Box::new(left),
                operator: BinaryOperator::And,
                right: Box::new(right),
            }) {
                kept.push(MethodCall {
                    name: "filter".to_string(),
                    args: vec![FormulaExpression::Lambda { params: params.clone(), body: Box::new(rest) }],
                });
            }
        }
        if let Some(FormulaExpression::Lambda { params, body }) = &projection {
            if !Self::reads_only_its_entry(body, params, &mut fields) {
                return None;
            }
        }
        fields.sort();
        fields.dedup();
        let name = format!(
            "{:?} | {:?} | {:?}",
            keyed.as_ref().map(|(side, _, on_left, holds)| (side, on_left, holds)),
            kept,
            projection
        );
        Some(Summarised { keyed, steps: kept, projection, fields, name, plot: None })
    }

    /// The entry's tags field and the reader's side of a condition asking whether that field
    /// holds the reader's value - `x/labels.filter(|t| t == ../tag).count() > 0`, with the
    /// comparison either way round and the count `> 0`, `>= 1` or `!= 0`. The reader's side
    /// mentions neither the entry nor the tag.
    fn membership_of<'e>(
        condition: &'e FormulaExpression,
        entry: &str,
    ) -> Option<(&'e FormulaExpression, &'e FormulaExpression)> {
        let FormulaExpression::BinaryOp { left, operator, right } = condition else { return None };
        let zero = |e: &FormulaExpression, n: f64| matches!(e, FormulaExpression::Number(v) if *v == n);
        let counted = match operator {
            BinaryOperator::GreaterThan | BinaryOperator::NotEqual if zero(right, 0.0) => left,
            BinaryOperator::GreaterThanOrEqual if zero(right, 1.0) => left,
            BinaryOperator::LessThan | BinaryOperator::NotEqual if zero(left, 0.0) => right,
            BinaryOperator::LessThanOrEqual if zero(left, 1.0) => right,
            _ => return None,
        };
        let FormulaExpression::MethodChain { base, calls } = counted.as_ref() else { return None };
        let FormulaExpression::PathReference(path) = base.as_ref() else { return None };
        if path.len() != 2 || path[0] != entry || path[1] == ".." {
            return None;
        }
        let [filter, count] = calls.as_slice() else { return None };
        if filter.name != "filter" || count.name != "count" || !count.args.is_empty() {
            return None;
        }
        let [FormulaExpression::Lambda { params, body }] = filter.args.as_slice() else { return None };
        let [tag] = params.as_slice() else { return None };
        let FormulaExpression::BinaryOp { left, operator: BinaryOperator::Equal, right } = body.as_ref() else {
            return None;
        };
        let is_tag = |e: &FormulaExpression| matches!(e, FormulaExpression::FieldReference(n) if n == tag);
        let reader = if is_tag(left) {
            right
        } else if is_tag(right) {
            left
        } else {
            return None;
        };
        if Self::mentions_binding(reader, tag) || Self::mentions_binding(reader, entry) {
            return None;
        }
        Some((base, reader))
    }

    /// Whether an expression reads nothing but the entry bound to one of `params` - its fields,
    /// constants, and functions of them that read nothing else - noting the fields it reads.
    ///
    /// Conservative, as `mentions_binding` is: what this cannot see into is taken to read the
    /// document, and the list is read whole for it.
    pub(super) fn reads_only_its_entry(expr: &FormulaExpression, params: &[String], fields: &mut Vec<String>) -> bool {
        let path_ok = |path: &[String], fields: &mut Vec<String>| {
            let Some(first) = path.first() else { return false };
            if !params.contains(first) || path.iter().any(|s| s == "..") {
                return false;
            }
            if let Some(field) = path.get(1) {
                fields.push(field.clone());
            }
            true
        };
        match expr {
            FormulaExpression::Number(_) | FormulaExpression::StringLiteral(_) | FormulaExpression::BooleanLiteral(_) => true,
            FormulaExpression::FieldReference(name) => params.contains(name),
            FormulaExpression::PathReference(path) => path_ok(path, fields),
            FormulaExpression::PathParam { path, .. } => path_ok(path, fields),
            FormulaExpression::Lambda { params: inner, body } => {
                let all: Vec<String> = params.iter().chain(inner.iter()).cloned().collect();
                Self::reads_only_its_entry(body, &all, fields)
            }
            FormulaExpression::MethodChain { base, calls } => {
                Self::reads_only_its_entry(base, params, fields)
                    && calls.iter().all(|c| c.args.iter().all(|a| Self::reads_only_its_entry(a, params, fields)))
            }
            FormulaExpression::UnaryOp { expr, .. } => Self::reads_only_its_entry(expr, params, fields),
            FormulaExpression::BinaryOp { left, right, .. } => {
                Self::reads_only_its_entry(left, params, fields) && Self::reads_only_its_entry(right, params, fields)
            }
            FormulaExpression::FunctionCall { name, args } => {
                // `today`, `now`, `minutes_since` and the like read the clock, `depth` and `index`
                // the list around the entry, `random` a seed.
                Self::function_named(name).is_some_and(|f| f.reads_only_its_arguments)
                    && args.iter().all(|a| Self::reads_only_its_entry(a, params, fields))
            }
            FormulaExpression::Conditional { condition, then_branch, else_branch } => {
                Self::reads_only_its_entry(condition, params, fields)
                    && then_branch.as_ref().is_none_or(|then| Self::reads_only_its_entry(then, params, fields))
                    && Self::reads_only_its_entry(else_branch, params, fields)
            }
            FormulaExpression::PathFollow { base, segments } => {
                !segments.iter().any(|s| s == "..") && Self::reads_only_its_entry(base, params, fields)
            }
        }
    }

    /// What a chain makes of the entries of a list's parts it has not read, for its last step to
    /// add to what it makes of the entries the list holds - see `summarised`. An error says why
    /// they cannot be had from summaries, and the list is then read whole.
    ///
    /// `written` are entries the list holds that nothing has worked out - the rest of a part read
    /// for the window - which are answered the same way, from what they write and their template.
    /// Read in the tree, they hold only what they write, and reading one would have the document
    /// worked out again with it held.
    pub(super) fn unread_values(
        list: &OverseerNode,
        written: &[&OverseerNode],
        chain: &Summarised,
        context: &EvaluationContext,
    ) -> Result<Vec<OverseerValue>, String> {
        let summaries = Self::unread_summaries(list, written, chain, context)?;
        let reader = chain
            .keyed
            .as_ref()
            .map(|(_, side, ..)| Self::evaluate_expression(side, context).unwrap_or(OverseerValue::Null));
        let equal = |held: &OverseerValue, wanted: &OverseerValue, on_left: bool| {
            let verdict = if on_left {
                Self::apply_binary_operator(held, &BinaryOperator::Equal, wanted)
            } else {
                Self::apply_binary_operator(wanted, &BinaryOperator::Equal, held)
            };
            verdict.ok().and_then(|v| Self::value_to_bool(&v).ok()).unwrap_or(false)
        };
        let mut out = Vec::new();
        for summary in summaries {
            match (&chain.keyed, &reader) {
                (Some((_, _, on_left, _)), Some(wanted)) => {
                    if matches!(wanted, OverseerValue::String(_)) {
                        out.extend(summary.by_key.get(Self::text_compared(wanted).as_ref()).into_iter().flatten().cloned());
                    } else {
                        for (held, values) in &summary.by_key {
                            if equal(&OverseerValue::String(held.clone()), wanted, *on_left) {
                                out.extend(values.iter().cloned());
                            }
                        }
                    }
                    for (held, value) in &summary.odd {
                        if equal(held, wanted, *on_left) {
                            out.push(value.clone());
                        }
                    }
                }
                _ => out.extend(summary.values.iter().cloned()),
            }
        }
        Ok(out)
    }

    /// The summaries `unread_values` reads: one of the `written` entries, if there are any, then
    /// one for each part not read. An error says why one cannot be had.
    fn unread_summaries(
        list: &OverseerNode,
        written: &[&OverseerNode],
        chain: &Summarised,
        context: &EvaluationContext,
    ) -> Result<Vec<std::sync::Arc<crate::partsums::Summary>>, String> {
        let (template_key, template) =
            crate::partsums::template_of(list).ok_or_else(|| "its entries' template is not known".to_string())?;
        let kept_as = format!("{} | {}", template_key, chain.name);
        // The entries are made from the template once for every chain over them, and each chain's
        // summary is then only its steps - see `partsums::made_entries`.
        let made_as = template_key.to_string();
        let make = |entries: &mut dyn Iterator<Item = &OverseerNode>| {
            entries
                .map(|written| crate::partsums::made_whole(&template, written, context.document_root))
                .collect::<Vec<_>>()
        };
        let mut summaries = Vec::new();
        if !written.is_empty() {
            summaries.push(crate::partsums::summary_of_held(&kept_as, written, || {
                crate::partsums::timed_making(|| {
                    let mut fingerprints = String::new();
                    for entry in written {
                        match entry.source_fingerprint() {
                            Some(fingerprint) => fingerprints.push_str(&format!(" {:016x}", fingerprint)),
                            None => return Self::summary_of(&make(&mut written.iter().copied()), chain, context),
                        }
                    }
                    let made = crate::partsums::made_entries(format!("{} | held{}", made_as, fingerprints), None, || {
                        make(&mut written.iter().copied())
                    });
                    Self::summary_of(&made.entries, chain, context)
                })
            }));
        }
        for (file, stamp) in crate::parts::unread_stamps(list) {
            let summary = crate::partsums::summary(&kept_as, file, stamp, |read| {
                let key = format!("{} | {}\t{}", made_as, file, stamp);
                let made = match crate::partsums::entries_made_already(&key) {
                    Some(made) => made,
                    None => {
                        let read = read()?;
                        let entries = read.entries()?;
                        let made = crate::partsums::timed_making(|| {
                            crate::partsums::made_entries(key, Some(read.text), || make(&mut entries.iter()))
                        });
                        // Every chain still to come over the part reads the entries just made.
                        crate::parts::let_go_of_summary_read(std::path::Path::new(file));
                        made
                    }
                };
                let summary = crate::partsums::timed_making(|| Self::summary_of(&made.entries, chain, context));
                Some((summary, made.text?))
            })
            .ok_or_else(|| "one of its parts cannot be read".to_string())?;
            summaries.push(summary);
        }
        for summary in &summaries {
            if let Some(why) = &summary.cannot {
                return Err(why.clone());
            }
        }
        Ok(summaries)
    }

    /// The summary of one part's entries for a chain: each entry, made from its template, run
    /// through the chain's steps.
    fn summary_of(made: &[OverseerNode], chain: &Summarised, context: &EvaluationContext) -> crate::partsums::Summary {
        let mut summary = crate::partsums::Summary::default();
        for entry in made {
            for field in &chain.fields {
                if Self::accessible_child(entry, field).is_some_and(Self::worked_out) {
                    summary.cannot = Some(format!("its entries' field '{}' is worked out by a formula", field));
                    return summary;
                }
            }
            let Some(value) = Self::through_the_steps(entry, chain, context) else { continue };
            if let Some((x, y)) = &chain.plot {
                let at = |lambda| Self::eval_lambda(lambda, None, Some(entry), None, context).unwrap_or(OverseerValue::Null);
                summary.points.push((at(x), at(y)));
                continue;
            }
            match &chain.keyed {
                // A key that cannot be worked out leaves the entry out, as the walk's filter
                // would when its comparison fails.
                Some((side, _, _, false)) => match Self::eval_lambda(side, None, Some(entry), None, context) {
                    Ok(held @ OverseerValue::String(_)) => {
                        summary.by_key.entry(Self::text_compared(&held).into_owned()).or_default().push(value)
                    }
                    Ok(held) => summary.odd.push((held, value)),
                    Err(_) => {}
                },
                // Kept under each tag it holds, once however often it holds it: the walk's
                // `count() > 0` counts the entry once too. An entry without the field holds none.
                Some((FormulaExpression::Lambda { body, .. }, _, _, true)) => {
                    let FormulaExpression::PathReference(path) = body.as_ref() else { continue };
                    let Some(held) = Self::accessible_child(entry, &path[1]) else { continue };
                    if held.kind() != "tags" {
                        summary.cannot = Some(format!("its entries' field '{}' is not a tags field", path[1]));
                        return summary;
                    }
                    let mut tags: Vec<String> = Vec::new();
                    for item in Self::items_of(held, &context.reads) {
                        if let ListItem::Value(tag @ OverseerValue::String(_)) = item {
                            let tag = Self::text_compared(&tag).into_owned();
                            if !tags.contains(&tag) {
                                tags.push(tag);
                            }
                        }
                    }
                    for tag in tags {
                        summary.by_key.entry(tag).or_default().push(value.clone());
                    }
                }
                Some(_) => {}
                None => summary.values.push(value),
            }
        }
        summary
    }

    /// Whether a field's value, or that of a field under it, is worked out by a formula: its
    /// `value`, or the `fallback` or `default` an unset value reads - see `unworked`. A formula
    /// in how the field is shown, `hidden` or `font-color`, or in what its events do, leaves its
    /// value as written.
    pub(super) fn worked_out(node: &OverseerNode) -> bool {
        let formula = |key: &str| matches!(node.parameters.get(key), Some(OverseerValue::Formula(_)));
        let unset = matches!(node.parameters.get("value"), Some(OverseerValue::Null));
        formula("value")
            || (unset && (formula("fallback") || formula("default")))
            || node.children.iter().any(|c| c.node_type != "on" && Self::worked_out(c))
    }

    /// What a chain's steps make of one entry, as its walk over the list would: `None` when a
    /// filter leaves it out.
    fn through_the_steps(entry: &OverseerNode, chain: &Summarised, context: &EvaluationContext) -> Option<OverseerValue> {
        let mut item = ListItem::Node(entry);
        let run = |lambda: &FormulaExpression, item: &ListItem| match item {
            ListItem::Node(n) => Self::eval_lambda(lambda, None, Some(*n), None, context),
            ListItem::Value(v) => Self::eval_lambda(lambda, None, None, Some(v.clone()), context),
        };
        for step in &chain.steps {
            let got = run(&step.args[0], &item);
            if step.name == "filter" {
                if !got.ok().and_then(|v| Self::value_to_bool(&v).ok()).unwrap_or(false) {
                    return None;
                }
            } else {
                item = ListItem::Value(got.unwrap_or(OverseerValue::Null));
            }
        }
        Some(match (&chain.projection, item) {
            (Some(projection), item) => run(projection, &item).unwrap_or(OverseerValue::Null),
            (None, ListItem::Value(v)) => v,
            (None, ListItem::Node(_)) => OverseerValue::Null,
        })
    }

    /// The chain a chart's plot over a list with parts is drawn through from summaries: its
    /// source's steps are filters, and they and its `x` and `y` lambdas read only the entry - see
    /// `reads_only_its_entry`. `None` when the plot cannot be drawn so.
    fn plotted(calls: &[MethodCall], x: &str, y: &str) -> Option<Summarised> {
        let mut fields = Vec::new();
        for step in calls {
            let [FormulaExpression::Lambda { params, body }] = step.args.as_slice() else { return None };
            if step.name != "filter" || params.len() != 1 || !Self::reads_only_its_entry(body, params, &mut fields) {
                return None;
            }
        }
        let mut drawn = |text: &str| {
            let lambda = Self::parse_lambda(text).ok()?;
            let FormulaExpression::Lambda { params, body } = &lambda else { return None };
            (params.len() == 1 && Self::reads_only_its_entry(body, params, &mut fields)).then_some(())?;
            Some(lambda)
        };
        let (x, y) = (drawn(x)?, drawn(y)?);
        fields.sort();
        fields.dedup();
        Some(Summarised {
            keyed: None,
            name: format!("plot | {:?} | {:?} | {:?}", calls, x, y),
            steps: calls.to_vec(),
            projection: None,
            fields,
            plot: Some((x, y)),
        })
    }

    /// Whether a chart's plot, its source `source` and its `x` and `y` lambdas, names the list
    /// `name` other than as summaries of its parts can draw it - see `plot_from_summaries` and
    /// `resolver::parts_wanted`. A source that is a chain of filters over the list, which with
    /// the lambdas reads only each entry, does not.
    pub fn plot_names_a_list_beyond_summaries(source: &str, x: Option<&str>, y: Option<&str>, name: &str) -> bool {
        let Ok(expression) = Self::parse_expression(source.trim()) else { return true };
        let (FormulaExpression::MethodChain { base, calls }, Some(x), Some(y)) = (&expression, x, y) else {
            return Self::names_beyond_summaries(&expression, name);
        };
        let ends_in_it = match base.as_ref() {
            FormulaExpression::PathReference(path) => {
                path.last().is_some_and(|last| last == name)
                    && !path[..path.len() - 1].iter().any(|s| s == name)
            }
            FormulaExpression::FieldReference(field) => field == name,
            _ => false,
        };
        if ends_in_it && Self::plotted(calls, x, y).is_some() {
            return false;
        }
        Self::names_beyond_summaries(&expression, name)
    }

    /// A chart's plot over a list with parts it has not read, drawn without reading them: where
    /// the source is, the entries it holds that the source keeps, and the `x` and `y` of each
    /// entry it keeps from the rest, from the summaries of the parts - see `plotted`. `None` when
    /// the source is not a chain over such a list; an error says why it cannot be drawn so, and
    /// the list is then to be read whole.
    ///
    /// The entries the list holds that nothing has worked out - the rest of a part read for its
    /// window - are drawn from a summary too, as a total over the list draws them: reading one in
    /// the tree would have the document worked out again with it held.
    #[allow(clippy::type_complexity)]
    pub fn plot_from_summaries<'a>(
        source: &str,
        x: &str,
        y: &str,
        context: &'a EvaluationContext,
    ) -> Option<Result<(Vec<String>, Vec<&'a OverseerNode>, Vec<(OverseerValue, OverseerValue)>), (&'a OverseerNode, String)>>
    {
        let expression = Self::parse_expression(source.trim()).ok()?;
        let FormulaExpression::MethodChain { base, calls } = &expression else { return None };
        let (walked, list) = Self::named_node(base, context)?;
        if !crate::parts::leaves_parts_unread(list) {
            return None;
        }
        let Some(chain) = Self::plotted(calls, x, y) else {
            return Some(Err((list, "no summary draws the plot".to_string())));
        };
        // Any change to an entry reaches the series, as for a plot over the list itself.
        crate::dependencies::note_read(&walked);
        let (written, held): (Vec<&OverseerNode>, Vec<&OverseerNode>) = list
            .get_accessible_children()
            .into_iter()
            .filter(|entry| !crate::contexts::is_context(entry))
            .partition(|entry| crate::resolver::not_worked_out(entry));
        let summaries = match Self::unread_summaries(list, &written, &chain, context) {
            Ok(summaries) => summaries,
            Err(why) => return Some(Err((list, why))),
        };
        let held = held.into_iter().filter(|entry| Self::through_the_steps(entry, &chain, context).is_some()).collect();
        // In the list's order: the entries it holds come first, those nothing has worked out after
        // the rest, and then its parts not read, which `unread_summaries` gives oldest first and
        // the list reads newest first - see `parts::bring_in`.
        let (of_held, of_parts) = summaries.split_at(usize::from(!written.is_empty()));
        let points = of_held
            .iter()
            .chain(of_parts.iter().rev())
            .flat_map(|summary| summary.points.iter().cloned())
            .collect();
        Some(Ok((walked, held, points)))
    }

    /// The keys a list's parts not read hold, for `fresh_key`.
    pub(super) fn unread_keys(list: &OverseerNode, key: &str, context: &EvaluationContext) -> Result<Vec<String>, String> {
        let x = "x".to_string();
        let chain = Summarised {
            keyed: None,
            steps: vec![MethodCall {
                name: "map".to_string(),
                args: vec![FormulaExpression::Lambda {
                    params: vec![x.clone()],
                    body: Box::new(FormulaExpression::PathReference(vec![x, key.to_string()])),
                }],
            }],
            projection: None,
            fields: vec![key.to_string()],
            name: format!("keys | {}", key),
            plot: None,
        };
        Ok(Self::unread_values(list, &[], &chain, context)?.iter().map(Self::value_to_string).collect())
    }

    /// Whether a formula names a list - by its name, as a step of a path - other than through a
    /// chain that summaries of its parts answer, or `fresh_key`, which reads its keys. A formula
    /// that does reads the list whole - see `resolver::parts_wanted`.
    pub fn names_a_list_beyond_summaries(formula: &str, name: &str) -> bool {
        match Self::parse_expression(formula.trim()) {
            Ok(expression) => Self::names_beyond_summaries(&expression, name),
            Err(_) => true,
        }
    }

    fn names_beyond_summaries(expr: &FormulaExpression, name: &str) -> bool {
        let says = |text: &str| text.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|word| word == name);
        let ends_in_it = |e: &FormulaExpression| match e {
            FormulaExpression::PathReference(path) => {
                path.last().is_some_and(|last| last == name) && !path[..path.len() - 1].iter().any(|s| says(s))
            }
            FormulaExpression::FieldReference(field) => field == name,
            _ => false,
        };
        let any = |exprs: Vec<&FormulaExpression>| exprs.into_iter().any(|e| Self::names_beyond_summaries(e, name));
        match expr {
            FormulaExpression::Number(_) | FormulaExpression::BooleanLiteral(_) => false,
            FormulaExpression::StringLiteral(text) | FormulaExpression::FieldReference(text) => says(text),
            FormulaExpression::PathReference(path) => path.iter().any(|s| says(s)),
            FormulaExpression::PathParam { path, param } => path.iter().any(|s| says(s)) || says(param),
            FormulaExpression::Lambda { body, .. } => Self::names_beyond_summaries(body, name),
            FormulaExpression::MethodChain { base, calls } => {
                let args: Vec<&FormulaExpression> = calls.iter().flat_map(|c| c.args.iter()).collect();
                if ends_in_it(base) && Self::summarised(calls).is_some() {
                    any(args)
                } else {
                    Self::names_beyond_summaries(base, name) || any(args)
                }
            }
            FormulaExpression::FunctionCall { name: function, args } if function == "fresh_key" => {
                any(args.iter().filter(|a| !ends_in_it(a)).collect())
            }
            FormulaExpression::FunctionCall { args, .. } => any(args.iter().collect()),
            FormulaExpression::UnaryOp { expr, .. } => Self::names_beyond_summaries(expr, name),
            FormulaExpression::BinaryOp { left, right, .. } => any(vec![left.as_ref(), right.as_ref()]),
            FormulaExpression::Conditional { condition, then_branch, else_branch } => {
                any([Some(condition), then_branch.as_ref(), Some(else_branch)].into_iter().flatten().map(Box::as_ref).collect())
            }
            FormulaExpression::PathFollow { base, segments } => {
                segments.iter().any(|s| says(s)) || Self::names_beyond_summaries(base, name)
            }
        }
    }
}
