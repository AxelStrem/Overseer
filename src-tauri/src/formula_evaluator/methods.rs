//! The methods of a list, each an entry of `METHODS`, and the lambdas they are given.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::functions::Takes;
use super::indexes::EqualityIndex;
use super::{
    BinaryOperator, BoundValue, EvaluationContext, FormulaEvaluator, FormulaExpression, ListItem,
    MethodCall, Reads,
};

/// The read of the list a method chain runs over, recorded once the chain is done, however it
/// ends: the list whole, or only which entries it holds when every entry was reached through a
/// lambda - see `FormulaEvaluator::reads_entries_one_by_one`.
#[derive(Default)]
struct ListRead {
    path: std::rc::Rc<[String]>,
    entries_alone: bool,
}

impl Drop for ListRead {
    fn drop(&mut self) {
        if self.entries_alone {
            crate::dependencies::note_read_of_entries(&self.path);
        } else {
            crate::dependencies::note_read(&self.path);
        }
    }
}

/// A method chain as it is worked out: the list the calls so far have made, and what is known of
/// where it came from.
pub(super) struct Chain<'c> {
    context: &'c EvaluationContext<'c>,
    list: Vec<ListItem<'c>>,
    /// Which node this list is the children of, so a filter over it can be answered from an
    /// index. Only meaningful for the first call in the chain - after that the list has been
    /// reshaped and no longer matches what any index was built against.
    came_from: Option<usize>,
    /// The node the chain runs over, and the read of it, recorded when the chain is done.
    base_node: &'c OverseerNode,
    read: ListRead,
    /// Handed to each lambda with the entry, so what it reads of one is recorded as read of
    /// every entry's - see `BoundValue::Node`. Settled as the chain begins: a filter answered from
    /// an index has the list recorded whole, and what the lambdas read is recorded as before.
    entries: Option<std::rc::Rc<[String]>>,
    /// The place of the call being worked out, from 0.
    position: usize,
}

/// A method of the language. Adding one is an entry in `METHODS`, the `fn` it names, and its row in
/// the specification and in the skill's reference, which a test asks for.
pub(super) struct Method {
    pub(super) names: &'static [&'static str],
    does: Does,
}

/// What a method does to the chain it is called in.
enum Does {
    /// Gives a new list for the next call.
    Narrows(Takes, for<'a, 'c> fn(&'a mut Chain<'c>, &MethodCall) -> Result<(), OverseerError>),
    /// Gives the chain's value.
    Ends(Takes, for<'a, 'c> fn(&'a mut Chain<'c>, &MethodCall) -> Result<OverseerValue, OverseerError>),
    /// Picks cells as the first call on a grid, an array or a calendar, each of which takes
    /// arguments of its own - see `grid_pick`. On anything else it is no method.
    OfAGrid,
}

const fn method(names: &'static [&'static str], does: Does) -> Method {
    Method { names, does }
}

/// Every method a list has in a formula.
pub(super) static METHODS: &[Method] = &[
    method(&["filter"], Does::Narrows(Takes::exactly("filter(lambda)", 1), FormulaEvaluator::filter)),
    method(&["map"], Does::Narrows(Takes::exactly("map(lambda)", 1), FormulaEvaluator::map)),
    method(&["find"], Does::Narrows(Takes::exactly("find(key)", 1), FormulaEvaluator::find)),
    method(&["first"], Does::Ends(Takes::between("first(default)", 0, 1), FormulaEvaluator::first)),
    // A condition belongs in `filter`; a lambda here was once taken and ignored, which gave the
    // whole length as if it held for every entry.
    method(
        &["count"],
        Does::Ends(
            Takes::exactly("count()", 0).hint("; filter(...).count() counts those that match"),
            FormulaEvaluator::count,
        ),
    ),
    method(&["sum"], Does::Ends(Takes::between("sum(lambda)", 0, 1), FormulaEvaluator::sum)),
    method(&["avg", "average"], Does::Ends(Takes::between("avg(lambda)", 0, 1), FormulaEvaluator::avg)),
    method(&["max"], Does::Ends(Takes::between("max(lambda)", 0, 1), FormulaEvaluator::max)),
    method(&["min"], Does::Ends(Takes::between("min(lambda)", 0, 1), FormulaEvaluator::min)),
    method(&["reduce"], Does::Ends(Takes::exactly("reduce(start, lambda)", 2), FormulaEvaluator::reduce)),
    method(&["cells"], Does::OfAGrid),
    method(&["row"], Does::OfAGrid),
    method(&["column"], Does::OfAGrid),
    method(&["at"], Does::OfAGrid),
];

impl FormulaEvaluator {
    /// The list a plot's `source=` names, as the path of the list and the entries it draws.
    ///
    /// A path or a name gives every entry of the list it names; a method chain on one - `filter`,
    /// `find`, `first` - gives what the chain narrows it to, worked out by `eval_expr_to_nodes` as
    /// in any other formula, so a lambda's `..` goes up from the chart the plot is in. The path is
    /// the list's own whatever the chain does, because the plot reads each entry it draws below it.
    pub fn evaluate_list_source_nodes<'a>(
        expr_src: &str,
        context: &'a EvaluationContext,
    ) -> Result<(Vec<String>, Vec<&'a OverseerNode>), OverseerError> {
        let expr = Self::parse_expression(expr_src)
            .map_err(|_| OverseerError::FormulaError("invalid formula error".to_string()))?;
        match &expr {
            FormulaExpression::PathReference(_) | FormulaExpression::FieldReference(_) => {
                let (walked, list) = Self::named_node(&expr, context)
                    .ok_or_else(|| OverseerError::FormulaError("Path not found".to_string()))?;
                // The list a plot runs over, recorded as a whole - a change to any entry has to
                // reach the series it draws. See `dependencies`.
                crate::dependencies::note_read(&walked);
                Ok((walked, list.get_accessible_children()))
            }
            FormulaExpression::MethodChain { base, .. } => {
                let (walked, _) = Self::named_node(base, context)
                    .ok_or_else(|| OverseerError::FormulaError("Base path not found".to_string()))?;
                let entries = Self::eval_expr_to_nodes(&expr, context, false).ok_or_else(|| {
                    OverseerError::FormulaError("Unsupported source expression".to_string())
                })?;
                Ok((walked, entries))
            }
            _ => Err(OverseerError::FormulaError(
                "Unsupported source expression".to_string(),
            )),
        }
    }
    /// Evaluate a lambda (or general expression) against a list item by binding the item as `x`.
    /// If `lambda_src` parses as a Lambda, it will be invoked; otherwise the expression is evaluated
    /// with implicit `x` bound to the item (consistent with map/filter implicit forms).
    pub fn evaluate_lambda_on_item(
        lambda_src: &str,
        context: &EvaluationContext,
        item_node: &OverseerNode,
    ) -> Result<OverseerValue, OverseerError> {
        let expr = Self::parse_lambda(lambda_src)?;
        Self::evaluate_parsed_lambda_on_item(&expr, context, item_node)
    }

    /// `evaluate_lambda_on_item`, for a lambda already parsed with `parse_lambda`.
    pub fn evaluate_parsed_lambda_on_item(
        expr: &FormulaExpression,
        context: &EvaluationContext,
        item_node: &OverseerNode,
    ) -> Result<OverseerValue, OverseerError> {
        Self::eval_lambda(expr, None, Some(item_node), None, context)
    }
    /// What a node offers to a method chain.
    ///
    /// Ordinarily its children - `intake.map(...)` walks the entries of a list. A `tags` node
    /// has no children: it holds `"lidl,edeka,ikea"`, and what it means is those three values.
    /// Handing them over here is what lets every method that already exists work on a set of
    /// tags, rather than each of them needing to learn what a tag is.
    pub(super) fn items_of<'n>(node: &'n OverseerNode, reads: &Reads) -> Vec<ListItem<'n>> {
        if node.kind() == "tags" {
            // Worked out if the pass has not got to it: a meal's tags come from its food's entry
            // in the catalogue, and read before that, every meal had none - so a day's calories
            // split by diet came out all "other" for a pass, and whatever read the split later.
            let text = match Self::value_of_node(node, reads) {
                Some(OverseerValue::String(s)) => s,
                _ => String::new(),
            };
            return text
                .split(',')
                .map(|tag| tag.trim())
                .filter(|tag| !tag.is_empty())
                .map(|tag| ListItem::Value(OverseerValue::String(tag.to_string())))
                .collect();
        }
        // Not its contexts: they are what the node sees, not what it holds.
        node.get_accessible_children()
            .into_iter()
            .filter(|child| !crate::contexts::is_context(child))
            .map(ListItem::Node)
            .collect()
    }

    /// The items a formula names, one by one, for an action to go through - see `each`.
    ///
    /// A formula's answer is one value, and a list has no value of its own: inside a method chain
    /// it is a run of entries or plain values that the last call reduces. Here the chain is left
    /// unreduced - `Items`, `Items.filter(|x| ...)`, `Values.map(...)` - and its items given back.
    /// A chain that does reduce, or a formula that names no list, is refused, so a mistyped list
    /// says so rather than going through nothing.
    pub(crate) fn evaluate_items<'c>(
        formula: &str,
        context: &'c EvaluationContext,
    ) -> Result<Vec<ListItem<'c>>, OverseerError> {
        let expression = Self::parse_expression(formula)
            .map_err(|_| OverseerError::FormulaError(format!("invalid formula: {}", formula)))?;
        let not_a_list = || OverseerError::ValidationError(format!("$({}) names no list", formula));
        match &expression {
            FormulaExpression::MethodChain { base, calls } => {
                Self::eval_expr_to_node(base, context).ok_or_else(not_a_list)?;
                let mut items = None;
                Self::evaluate_method_chain(base, calls, context, Some(&mut items))?;
                items.ok_or_else(|| {
                    OverseerError::ValidationError(format!(
                        "$({}) ends in a value, not a list to go through",
                        formula
                    ))
                })
            }
            other => {
                let node = Self::eval_expr_to_node(other, context).ok_or_else(not_a_list)?;
                Ok(Self::items_of(node, &context.reads))
            }
        }
    }

    /// `gather`, when given, is where a chain that ends without reducing its list leaves the list
    /// - see `evaluate_items`. Without it such a chain is an error, as it always was.
    pub(super) fn evaluate_method_chain<'c>(
        base: &FormulaExpression,
        calls: &[MethodCall],
        context: &'c EvaluationContext,
        gather: Option<&mut Option<Vec<ListItem<'c>>>>,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!(
            "[EVAL] evaluate_method_chain base {:?} calls {:?}",
            base,
            calls
        );
        let mut read = ListRead::default();
        let base_node: &OverseerNode = if let FormulaExpression::FunctionCall { .. } = base {
            match Self::eval_expr_to_node(base, context) {
                Some(node) => node,
                None => {
                    // A function that gives no list is nothing to go through, but one that is not
                    // a function at all - a misspelling, `files(...)` - is a mistake to say.
                    Self::evaluate_expression(base, context)?;
                    return Ok(OverseerValue::Null);
                }
            }
        } else {
            let found = match base {
                FormulaExpression::PathReference(_)
                | FormulaExpression::FieldReference(_)
                | FormulaExpression::PathFollow { .. } => Self::named_node(base, context),
                _ => Self::eval_expr_to_node(base, context).map(|node| (Vec::new(), node)),
            };
            let (mut walked, node) = match found {
                Some(found) => found,
                None => return Ok(OverseerValue::Null),
            };
            // What is read through a view is read of the calendar it shows, whose days a change
            // reaches - see `calendar_pick`.
            if let Some(OverseerValue::String(of)) = node.parameters.get(crate::resolver::VIEW_OF) {
                if let Some((_, shown)) = crate::addressing::find(context.document_root, of)
                    .and_then(|shown| Self::path_in_pass(shown, &context.reads)) {
                    walked = shown;
                }
            }
            // A list inside an entry is read whole, as `meals/*/parts`: which entries every
            // meal's parts hold is not something the graph can name.
            read.entries_alone = !walked.is_empty()
                && !walked.iter().any(|step| step == crate::dependencies::EVERY_ENTRY)
                && node.kind() != "tags"
                && Self::reads_entries_one_by_one(calls);
            read.path = walked.into();
            node
        };
        let mut chain = Chain {
            context,
            list: Self::items_of(base_node, &context.reads),
            came_from: Some(base_node as *const OverseerNode as usize),
            base_node,
            entries: read.entries_alone.then(|| read.path.clone()),
            read,
            position: 0,
        };
        debug_evaluator!("[EVAL] Initial list size: {}", chain.list.len());

        // A list that has not read all its parts: what the chain makes of the entries of the
        // rest, from their summaries, for its last step to add to what it makes of these - see
        // `partsums`. A chain no summary answers works the document out again with the list read
        // whole, as anything reaching past what it holds does.
        let mut from_parts: Option<(Option<FormulaExpression>, Vec<OverseerValue>)> = None;
        if crate::parts::leaves_parts_unread(base_node) {
            let parted = base_node;
            let answered = Self::summarised(calls)
                .ok_or_else(|| "no summary answers the chain".to_string())
                .and_then(|chain| {
                let written: Vec<&OverseerNode> = parted
                    .get_accessible_children()
                    .into_iter()
                    .filter(|entry| crate::resolver::not_worked_out(entry))
                    .collect();
                Ok((chain.projection.clone(), Self::unread_values(parted, &written, &chain, context)?, !written.is_empty()))
            });
            match answered {
                Ok((projection, values, took_some)) => {
                    // Answered with the rest: the list is no longer the one an index of the list
                    // node describes. What is left is the same for every reader during a pass -
                    // the entries it holds that are worked out - so it is indexed on its own,
                    // under the node's address with its lowest bit set, which is no node's
                    // address, nodes being aligned. A keyed chain's readers each filter it: a
                    // year's days, each asking for its own day of this week's finished items.
                    if took_some {
                        chain.list.retain(|item| !matches!(item, ListItem::Node(n) if crate::resolver::not_worked_out(n)));
                        chain.came_from = chain.came_from.map(|at| at | 1);
                    }
                    from_parts = Some((projection, values));
                }
                Err(why) => {
                    if crate::resolver::profile_enabled() {
                        eprintln!("[PARTS] {} read whole: {}", parted.name, why);
                    }
                    crate::resolver::note_missed_under(parted);
                }
            }
        }

        for (position, call) in calls.iter().enumerate() {
            chain.position = position;
            // The last step, given the entries of the parts not read as well: what the chain
            // made of the entries it holds is read as the summaries read them, by the step's own
            // lambda, and the step adds up the two together.
            let stripped;
            let call = match from_parts.take() {
                Some((projection, values)) if position + 1 == calls.len() => {
                    if let Some(projection) = &projection {
                        let list = std::mem::take(&mut chain.list);
                        chain.list = list
                            .iter()
                            .map(|item| {
                                ListItem::Value(Self::given(&chain, projection, item).unwrap_or(OverseerValue::Null))
                            })
                            .collect();
                    }
                    chain.list.extend(values.into_iter().map(ListItem::Value));
                    stripped = MethodCall { name: call.name.clone(), args: Vec::new() };
                    &stripped
                }
                kept => {
                    from_parts = kept;
                    call
                }
            };
            if position == 0 {
                let grid = base_node;
                if let Some(picked) = Self::grid_pick(grid, call, context) {
                    chain.list = picked?.into_iter().map(ListItem::Node).collect();
                    // A cell stands for its value, as `first()` gives one.
                    if call.name == "at" && calls.len() == 1 {
                        // Read as which cells the grid holds and that one cell - see
                        // `one_cell_of_a_grid`.
                        let cell_path = chain.list.first().and_then(|item| match item {
                            ListItem::Node(cell) => Self::path_in_pass(cell, &context.reads),
                            ListItem::Value(_) => None,
                        });
                        let paths = Self::path_in_pass(grid, &context.reads).zip(cell_path);
                        if let Some(((_, grid_path), (_, cell_path))) = paths {
                            crate::dependencies::note_read_of_entries(&grid_path);
                            chain.read.path = cell_path.into();
                            chain.read.entries_alone = false;
                        }
                        if chain.list.is_empty() {
                            if let Some(empty) = Self::calendar_day_left_empty(Some(grid), call, context) {
                                return Ok(empty);
                            }
                        }
                        return Ok(chain.list.first().and_then(|item| Self::item_to_value(item, &context.reads)).unwrap_or(OverseerValue::Null));
                    }
                    chain.came_from = None;
                    continue;
                }
            }
            let method = METHODS.iter().find(|method| method.names.contains(&call.name.as_str()));
            match method.map(|method| &method.does) {
                Some(Does::Narrows(takes, work)) => {
                    takes.check(call.args.len())?;
                    work(&mut chain, call)?;
                }
                Some(Does::Ends(takes, work)) => {
                    takes.check(call.args.len())?;
                    return work(&mut chain, call);
                }
                Some(Does::OfAGrid) | None => {
                    return Err(OverseerError::FormulaError(format!("Unknown method: {}", call.name)))
                }
            }
        }

        if let Some(gather) = gather {
            *gather = Some(std::mem::take(&mut chain.list));
            return Ok(OverseerValue::Null);
        }
        Err(OverseerError::FormulaError(
            "Method chain must end with an aggregate or reduce".to_string(),
        ))
    }

    /// Whether a call gives its method a number of arguments it takes. A name that is no method, or
    /// one of a grid's, which counts its own, is not this to say.
    pub(super) fn takes_as_many(call: &MethodCall) -> bool {
        let method = METHODS.iter().find(|method| method.names.contains(&call.name.as_str()));
        match method.map(|method| &method.does) {
            Some(Does::Narrows(takes, _) | Does::Ends(takes, _)) => takes.check(call.args.len()).is_ok(),
            Some(Does::OfAGrid) | None => true,
        }
    }

    /// What a lambda, or an expression of `x`, gives for one item of the chain's list.
    fn given(chain: &Chain<'_>, lambda: &FormulaExpression, item: &ListItem) -> Result<OverseerValue, OverseerError> {
        match item {
            ListItem::Node(n) => {
                Self::eval_lambda_over(lambda, None, Some(*n), None, &chain.entries, chain.context)
            }
            ListItem::Value(v) => Self::eval_lambda(lambda, None, None, Some(v.clone()), chain.context),
        }
    }

    fn map(chain: &mut Chain<'_>, call: &MethodCall) -> Result<(), OverseerError> {
        let list = std::mem::take(&mut chain.list);
        chain.list = list
            .iter()
            .map(|item| ListItem::Value(Self::given(chain, &call.args[0], item).unwrap_or(OverseerValue::Null)))
            .collect();
        debug_evaluator!("[EVAL] After map: list size {}", chain.list.len());
        Ok(())
    }

    /// Where the first entry holding a key is among `len` of them, `node_at` giving the entry at
    /// a place - `None` for a plain value, which holds no key.
    ///
    /// From the index of the key a filter on it would use - see `positions_holding` - when `base`
    /// says the entries are still the ones the index is built from by `build`. A catalogue is
    /// looked up by its key constantly: a meal held up against its food reads seven of the food's
    /// fields, each through `find`, and walked the catalogue for every one.
    pub(super) fn place_of_key<'n>(
        base: Option<usize>,
        key_field: &str,
        wanted: &OverseerValue,
        len: usize,
        reads: &Reads,
        node_at: impl Fn(usize) -> Option<&'n OverseerNode>,
        build: impl FnOnce() -> Option<EqualityIndex>,
    ) -> Option<usize> {
        if let Some(at) = base.and_then(|base| Self::positions_holding(base, key_field, wanted, reads, build)) {
            return at.first().copied();
        }
        (0..len).find(|at| {
            node_at(*at)
                .and_then(|n| Self::key_of(n, key_field))
                .and_then(|key| Self::value_of_node(key, reads))
                // Relaxed equality, so that an int is found by the string of it.
                .is_some_and(|held| matches!(Self::compare_values(&held, wanted), Ok(std::cmp::Ordering::Equal)))
        })
    }

    /// find(key): the entry of a keyed list that holds the key.
    fn find(chain: &mut Chain<'_>, call: &MethodCall) -> Result<(), OverseerError> {
        let target_key_value = Self::evaluate_expression(&call.args[0], chain.context)?;
        // The field its key is in is the list's to say.
        let Some(OverseerValue::String(key_field)) = chain.base_node.parameters.get("key") else {
            return Err(OverseerError::ValidationError(
                "find() base does not declare a key parameter".to_string(),
            ));
        };
        let list = std::mem::take(&mut chain.list);
        let found = Self::place_of_key(
            chain.came_from.filter(|_| chain.position == 0),
            key_field,
            &target_key_value,
            list.len(),
            &chain.context.reads,
            |at| match &list[at] {
                ListItem::Node(n) => Some(*n),
                ListItem::Value(_) => None,
            },
            || Self::index_of_items(&list, key_field, &chain.context.reads),
        );
        chain.list = found.and_then(|at| list.get(at).cloned()).into_iter().collect();
        if let Some(ListItem::Node(n)) = chain.list.first() {
            crate::resolver::note_reached(n);
        }
        debug_evaluator!("[EVAL] find => {}", chain.list.len());
        Ok(())
    }

    fn filter(chain: &mut Chain<'_>, call: &MethodCall) -> Result<(), OverseerError> {
        let lambda = &call.args[0];
        // Several conditions, one of which the index can answer: the list narrowed to
        // what it says, and only the rest asked of those - see
        // `narrowed_by_an_indexed_condition`. The index describes the whole list, so
        // nothing below may ask it again about what is left.
        let mut may_index = chain.position == 0;
        let rest;
        let lambda = match chain.came_from.filter(|_| may_index).and_then(|base| {
            Self::narrowed_by_an_indexed_condition(base, lambda, chain.context, true, |by| {
                Self::index_of_items_by(&chain.list, by, &chain.entries, chain.context)
            })
        }) {
            Some((at, remaining)) => {
                // The index read a field of every entry, and which is not said here.
                chain.read.entries_alone = false;
                chain.list = at.into_iter().filter_map(|i| chain.list.get(i).cloned()).collect();
                may_index = false;
                rest = remaining;
                &rest
            }
            None => lambda,
        };
        // `same_day(x/at, ..)` as the comparison of two days it is, which an index
        // answers - see `same_day_as_day_equality`.
        let as_days = Self::same_day_as_day_equality(lambda);
        let lambda = as_days.as_ref().unwrap_or(lambda);
        // Whatever the predicate compares against, worked out once rather than once
        // per element - see `with_invariant_side_resolved`. Falls back to the
        // predicate as written whenever there is nothing safe to hoist.
        let hoisted = Self::with_invariant_side_resolved(lambda, chain.context);
        let lambda = hoisted.as_ref().unwrap_or(lambda);
        // `x/field == literal`, which is what the hoist leaves behind, can be
        // answered by reading the field. Everything else goes the long way.
        let direct = Self::direct_field_comparison(lambda);
        // Answered by reading the field, or from an index of it: read of every entry.
        if let Some((field, ..)) = &direct {
            Self::note_read_through(&chain.entries, std::slice::from_ref(field));
        }
        // Asking which entries hold a given string is a question an index answers
        // outright. The food tracker asks it constantly: fourteen nutrients, each
        // looked up through `Catalog.filter(|x| x/handle == ../food)`, for every
        // entry on every pass - a hundred and thirty-six foods walked some two
        // hundred thousand times to open one document.
        if may_index {
            if let (Some(base), Some((field, BinaryOperator::Equal, wanted, _))) =
                (chain.came_from, &direct)
            {
                if let Some(at) = Self::positions_holding(base, field, wanted, &chain.context.reads, || {
                    Self::index_of_items(&chain.list, field, &chain.context.reads)
                }) {
                    let found: Vec<ListItem> =
                        at.into_iter().filter_map(|i| chain.list.get(i).cloned()).collect();
                    debug_evaluator!("[EVAL] Indexed filter: {} of {}", found.len(), chain.list.len());
                    chain.list = found;
                    return Ok(());
                }
            }
            // The same for a function of the entry's own fields compared with a
            // string, `day(x/finished_at) == ../day_key`.
            if let (Some(base), None, Some((by, wanted))) =
                (chain.came_from, &direct, Self::entry_function_comparison(lambda))
            {
                if let Some(at) = Self::positions_holding(base, &by.name(), &wanted, &chain.context.reads, || {
                    Self::index_of_items_by(&chain.list, &by, &chain.entries, chain.context)
                }) {
                    // The index read those fields of every entry, and which is not
                    // said here.
                    chain.read.entries_alone = false;
                    chain.list = at.into_iter().filter_map(|i| chain.list.get(i).cloned()).collect();
                    return Ok(());
                }
            }
        }
        // A row the predicate cannot answer for is a row that does not match, and
        // not a reason to lose the whole formula.
        //
        // The two filters used to disagree about this. Resolving a node skipped such
        // a row; producing a value propagated the failure, so a single entry with
        // nothing yet in the field it is asked about turned an entire sum into
        // "invalid formula error" - and one entry like that is ordinary, since a row
        // can be half-written, or written by a hand that left a field out.
        //
        // The cost of agreeing is that a predicate naming a field that does not exist
        // at all now reads as "nothing matched" rather than as an error. That was
        // already true of every filter that resolves a node, so this makes one
        // behaviour of two rather than a new one.
        let mut out: Vec<ListItem> = Vec::new();
        for item in std::mem::take(&mut chain.list) {
            if let (Some((field, operator, wanted, field_on_left)), ListItem::Node(n)) =
                (&direct, &item)
            {
                if let Some(held) = Self::field_already_known(n, field, &chain.context.reads) {
                    let verdict = if *field_on_left {
                        Self::apply_binary_operator(&held, operator, wanted)
                    } else {
                        Self::apply_binary_operator(wanted, operator, &held)
                    };
                    if verdict
                        .ok()
                        .and_then(|v| Self::value_to_bool(&v).ok())
                        .unwrap_or(false)
                    {
                        out.push(item);
                    }
                    continue;
                }
            }
            if Self::given(chain, lambda, &item)
                .ok()
                .and_then(|v| Self::value_to_bool(&v).ok())
                .unwrap_or(false)
            {
                out.push(item);
            }
        }
        chain.list = out;
        debug_evaluator!("[EVAL] After filter: list size {}", chain.list.len());
        Ok(())
    }

    fn reduce(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        let mut acc = Self::evaluate_expression(&call.args[0], chain.context)?;
        let lambda = &call.args[1];
        for item in std::mem::take(&mut chain.list) {
            acc = match item {
                ListItem::Node(n) => {
                    Self::eval_lambda_over(lambda, Some(acc), Some(n), None, &chain.entries, chain.context)?
                }
                ListItem::Value(v) => Self::eval_lambda(lambda, Some(acc), None, Some(v), chain.context)?,
            };
        }
        debug_evaluator!("[EVAL] After reduce: {:?}", acc);
        Ok(acc)
    }

    /// What the argument of `sum`, `avg`, `max` or `min` gives for one item: a lambda, or an
    /// expression that is none, `sum(pages)`, which is read from inside the entry, its fields by
    /// name. In one, `x` is the entry as in `map`, unless the entry has a field of that name -
    /// a bound name is found before a field, and `sum(x)` is then the sum of that field.
    fn projected(
        chain: &Chain<'_>,
        projection: &FormulaExpression,
        item: &ListItem,
    ) -> Result<OverseerValue, OverseerError> {
        let n = match (projection, item) {
            (FormulaExpression::Lambda { .. }, _) | (_, ListItem::Value(_)) => {
                return Self::given(chain, projection, item)
            }
            (_, ListItem::Node(n)) => *n,
        };
        let context = chain.context;
        let mut path = context.node_path.clone();
        path.push(chain.base_node.name.to_string());
        path.push(n.name.to_string());
        let inside =
            EvaluationContext::of_node(n, Some(chain.base_node), path, context.document_root, context.reads.clone());
        if Self::accessible_child(n, "x").is_some() {
            return Self::evaluate_expression(projection, &inside);
        }
        // Not with the list it is an entry of: the list is read whole for such an expression -
        // see `reads_entries_one_by_one`.
        Self::evaluate_expression(projection, &inside.with_var("x", BoundValue::Node(n, None)))
    }

    /// Hands `each` the numbers `sum` and `avg` add up: the items' own, or what `projection` gives
    /// for each. One that is no finite number is passed over.
    fn each_number(chain: &Chain<'_>, projection: Option<&FormulaExpression>, mut each: impl FnMut(f64)) {
        for item in &chain.list {
            let number = match projection {
                None => Self::item_to_number(item, &chain.context.reads),
                Some(projection) => {
                    Self::projected(chain, projection, item).and_then(|v| Self::value_to_number(&v)).ok()
                }
            };
            if let Some(number) = number.filter(|n| n.is_finite()) {
                each(number);
            }
        }
    }

    fn sum(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        let mut total: f64 = 0.0;
        Self::each_number(chain, call.args.first(), |n| total += n);
        let res = Self::normalize_number(total);
        debug_evaluator!("[EVAL] sum => {:?}", res);
        Ok(res)
    }

    fn avg(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        let mut sum: f64 = 0.0;
        let mut cnt: usize = 0;
        Self::each_number(chain, call.args.first(), |n| {
            sum += n;
            cnt += 1;
        });
        let res = if cnt == 0 {
            OverseerValue::Null
        } else {
            OverseerValue::Float(sum / cnt as f64)
        };
        debug_evaluator!("[EVAL] avg => {:?}", res);
        Ok(res)
    }

    fn count(chain: &mut Chain<'_>, _call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        let res = OverseerValue::Integer(chain.list.len() as i64);
        debug_evaluator!("[EVAL] count => {:?}", res);
        Ok(res)
    }

    /// The value that compares as `wanted` with every other: the largest or the smallest of the
    /// items' own, or of what `projection` gives for each - empty where it fails, as `map` has it.
    /// By `compare_values`, so that timestamps, dates and text work as numbers do.
    ///
    /// What is empty is passed over, as `sum` and `avg` pass over it: compared as text it comes
    /// before everything, and one entry without a date would be the earliest of them. It is the
    /// answer only when nothing else is there.
    fn extreme(
        chain: &Chain<'_>,
        projection: Option<&FormulaExpression>,
        wanted: std::cmp::Ordering,
    ) -> OverseerValue {
        let empty = |value: &OverseerValue| match value {
            OverseerValue::Null => true,
            OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => s.is_empty(),
            _ => false,
        };
        chain
            .list
            .iter()
            .filter_map(|item| match projection {
                None => Self::item_to_value(item, &chain.context.reads),
                Some(projection) => {
                    Some(Self::projected(chain, projection, item).unwrap_or(OverseerValue::Null))
                }
            })
            .reduce(|best, v| {
                if empty(&v) {
                    return best;
                }
                if empty(&best) {
                    return v;
                }
                match Self::compare_values(&v, &best) {
                    Ok(found) if found == wanted => v,
                    _ => best,
                }
            })
            .unwrap_or(OverseerValue::Null)
    }

    fn max(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        Ok(Self::extreme(chain, call.args.first(), std::cmp::Ordering::Greater))
    }

    fn min(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        Ok(Self::extreme(chain, call.args.first(), std::cmp::Ordering::Less))
    }

    /// first(default): the first item's value, or the default when there are none.
    fn first(chain: &mut Chain<'_>, call: &MethodCall) -> Result<OverseerValue, OverseerError> {
        let default = match call.args.first() {
            Some(default) => Self::evaluate_expression(default, chain.context)?,
            None => OverseerValue::Null,
        };
        let out = match chain.list.first() {
            Some(item) => Self::item_to_value(item, &chain.context.reads).unwrap_or(OverseerValue::Null),
            None => default,
        };
        debug_evaluator!("[EVAL] first => {:?}", out);
        Ok(out)
    }

    /// Whether a chain reaches the entries of its list only through what it hands a lambda, and
    /// ends in a value. The lambda records what it reads of each entry, so what the chain read of
    /// the list itself is which entries it holds - see `dependencies::ENTRIES`. One that reads an
    /// entry's own value, looks one up by its key, or hands the entries on reads the list whole.
    fn reads_entries_one_by_one(calls: &[MethodCall]) -> bool {
        let lambda = |arg: Option<&FormulaExpression>| matches!(arg, Some(FormulaExpression::Lambda { .. }));
        for (position, call) in calls.iter().enumerate() {
            match call.name.as_str() {
                "cells" | "row" | "column" if position == 0 => {}
                "filter" => {}
                // Values from here on, each worked out by the lambda from its entry.
                "map" | "count" => return true,
                "reduce" => return lambda(call.args.get(1)),
                "sum" | "avg" | "average" | "max" | "min" => return lambda(call.args.first()),
                _ => return false,
            }
        }
        false
    }

    /// Note a read made through a node bound to an entry, `below` it - see `BoundValue::Node`.
    fn note_read_through(list: &Option<std::rc::Rc<[String]>>, below: &[String]) {
        if let Some(list) = list {
            crate::dependencies::note_read_of_every_entry(list, below);
        }
    }

    pub(super) fn eval_lambda(
        lambda_expr: &FormulaExpression,
        acc_value: Option<OverseerValue>,
        item_node: Option<&OverseerNode>,
        item_value: Option<OverseerValue>,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        Self::eval_lambda_over(lambda_expr, acc_value, item_node, item_value, &None, context)
    }

    /// `eval_lambda`, for an entry of the list at `list` - see `BoundValue::Node`.
    pub(super) fn eval_lambda_over(
        lambda_expr: &FormulaExpression,
        acc_value: Option<OverseerValue>,
        item_node: Option<&OverseerNode>,
        item_value: Option<OverseerValue>,
        list: &Option<std::rc::Rc<[String]>>,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        match lambda_expr {
            FormulaExpression::Lambda { params, body } => {
                // `with_var` builds a fresh context from this one, so cloning first and then
                // calling it copied the bindings map and the path twice per element. Once each
                // way down a list of a hundred and thirty-five, on every one of twenty-three
                // lookups, on every meal.
                let mut ctx;
                if params.len() == 1 {
                    if let Some(n) = item_node {
                        ctx = context.with_var(&params[0], BoundValue::Node(n, list.clone()));
                    } else if let Some(v) = item_value.clone() {
                        ctx = context.with_var(&params[0], BoundValue::Value(v));
                    } else {
                        ctx = context.clone();
                    }
                } else if params.len() == 2 {
                    ctx = context.clone();
                    if let Some(acc) = acc_value.clone() {
                        ctx = ctx.with_var(&params[0], BoundValue::Value(acc));
                    }
                    if let Some(n) = item_node {
                        ctx = ctx.with_var(&params[1], BoundValue::Node(n, list.clone()));
                    } else if let Some(v) = item_value.clone() {
                        ctx = ctx.with_var(&params[1], BoundValue::Value(v));
                    }
                } else {
                    // No parameters to bind, so nothing to add to what is already here.
                    ctx = context.clone();
                }
                debug_evaluator!(
                    "[EVAL] eval_lambda with params {:?}, bindings {:?}",
                    params,
                    ctx.var_bindings.keys().collect::<Vec<_>>()
                );
                Self::evaluate_expression(body, &ctx)
            }
            other => {
                // Allow non-lambda expressions as trivial mappers/predicates with item bound to 'x'
                let mut ctx = context.clone();
                if let Some(n) = item_node {
                    ctx = ctx.with_var("x", BoundValue::Node(n, list.clone()));
                }
                if let Some(v) = item_value {
                    ctx = ctx.with_var("x", BoundValue::Value(v));
                }
                debug_evaluator!(
                    "[EVAL] eval_lambda (implicit) with x bound, expr {:?}",
                    other
                );
                Self::evaluate_expression(other, &ctx)
            }
        }
    }
}
