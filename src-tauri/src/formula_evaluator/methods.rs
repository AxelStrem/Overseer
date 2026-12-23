//! The methods of a list, and the lambdas they are given.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::{
    BinaryOperator, BoundValue, EvaluationContext, FormulaEvaluator, FormulaExpression, ListItem,
    MethodCall,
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
    pub(super) fn items_of(node: &OverseerNode) -> Vec<ListItem<'_>> {
        if node.kind() == "tags" {
            // Worked out if the pass has not got to it: a meal's tags come from its food's entry
            // in the catalogue, and read before that, every meal had none - so a day's calories
            // split by diet came out all "other" for a pass, and whatever read the split later.
            let text = match Self::value_of_node(node) {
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
                Ok(Self::items_of(node))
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
        // Which node this list is the children of, so a filter over it can be answered from an
        // index. Only meaningful for the first call in the chain - after that the list has been
        // reshaped and no longer matches what any index was built against.
        let mut came_from: Option<usize>;
        // The node the chain runs over, and the read of it, recorded when the chain is done.
        let base_node: Option<&OverseerNode>;
        let mut read = ListRead::default();
        let mut list: Vec<ListItem> = if let FormulaExpression::FunctionCall { .. } = base {
            let node = match Self::eval_expr_to_node(base, context) {
                Some(n) => n,
                None => {
                    // A function that gives no list is nothing to go through, but one that is not
                    // a function at all - a misspelling, `files(...)` - is a mistake to say.
                    Self::evaluate_expression(base, context)?;
                    return Ok(OverseerValue::Null);
                }
            };
            base_node = Some(node);
            came_from = Some(node as *const OverseerNode as usize);
            Self::items_of(node)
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
                if let Some((_, shown)) = crate::addressing::find(context.document_root, of).and_then(Self::path_in_pass) {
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
            base_node = Some(node);
            came_from = Some(node as *const OverseerNode as usize);
            Self::items_of(node)
        };
        // Handed to each lambda with the entry, so what it reads of one is recorded as read of
        // every entry's - see `BoundValue::Node`.
        let entries: Option<std::rc::Rc<[String]>> = read.entries_alone.then(|| read.path.clone());
        debug_evaluator!("[EVAL] Initial list size: {}", list.len());

        // A list that has not read all its parts: what the chain makes of the entries of the
        // rest, from their summaries, for its last step to add to what it makes of these - see
        // `partsums`. A chain no summary answers works the document out again with the list read
        // whole, as anything reaching past what it holds does.
        let mut from_parts: Option<(Option<FormulaExpression>, Vec<OverseerValue>)> = None;
        if let Some(parted) = base_node.filter(|node| crate::parts::leaves_parts_unread(node)) {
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
                        list.retain(|item| !matches!(item, ListItem::Node(n) if crate::resolver::not_worked_out(n)));
                        came_from = came_from.map(|at| at | 1);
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
            // The last step, given the entries of the parts not read as well: what the chain
            // made of the entries it holds is read as the summaries read them, by the step's own
            // lambda, and the step adds up the two together.
            let stripped;
            let call = match from_parts.take() {
                Some((projection, values)) if position + 1 == calls.len() => {
                    if let Some(projection) = &projection {
                        list = list
                            .into_iter()
                            .map(|item| {
                                let got = match &item {
                                    ListItem::Node(n) => {
                                        Self::eval_lambda_over(projection, None, Some(*n), None, &entries, context)
                                    }
                                    ListItem::Value(v) => Self::eval_lambda(projection, None, None, Some(v.clone()), context),
                                };
                                ListItem::Value(got.unwrap_or(OverseerValue::Null))
                            })
                            .collect();
                    }
                    list.extend(values.into_iter().map(ListItem::Value));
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
                if let Some(picked) = grid.and_then(|grid| Self::grid_pick(grid, call, context)) {
                    list = picked?.into_iter().map(ListItem::Node).collect();
                    // A cell stands for its value, as `first()` gives one.
                    if call.name == "at" && calls.len() == 1 {
                        // Read as which cells the grid holds and that one cell - see
                        // `one_cell_of_a_grid`.
                        let paths = grid
                            .and_then(Self::path_in_pass)
                            .zip(list.first().and_then(|item| match item {
                                ListItem::Node(cell) => Self::path_in_pass(cell),
                                ListItem::Value(_) => None,
                            }));
                        if let Some(((_, grid_path), (_, cell_path))) = paths {
                            crate::dependencies::note_read_of_entries(&grid_path);
                            read.path = cell_path.into();
                            read.entries_alone = false;
                        }
                        if list.is_empty() {
                            if let Some(empty) = Self::calendar_day_left_empty(grid, call, context.document_root) {
                                return Ok(empty);
                            }
                        }
                        return Ok(list
                            .first()
                            .and_then(|item| match item {
                                ListItem::Node(n) => Self::value_of_node(n),
                                ListItem::Value(v) => Some(v.clone()),
                            })
                            .unwrap_or(OverseerValue::Null));
                    }
                    came_from = None;
                    continue;
                }
            }
            match call.name.as_str() {
                "map" => {
                    let lambda = call.args.first().ok_or_else(|| {
                        OverseerError::FormulaError("map() requires 1 argument".to_string())
                    })?;
                    let mut out: Vec<ListItem> = Vec::with_capacity(list.len());
                    for item in list.into_iter() {
                        let v_res = match &item {
                            ListItem::Node(n) => {
                                Self::eval_lambda_over(lambda, None, Some(*n), None, &entries, context)
                            }
                            ListItem::Value(val) => {
                                Self::eval_lambda(lambda, None, None, Some(val.clone()), context)
                            }
                        };
                        match v_res {
                            Ok(v) => out.push(ListItem::Value(v)),
                            Err(_) => {
                                out.push(ListItem::Value(OverseerValue::Null))
                            }
                        }
                    }
                    list = out;
                    debug_evaluator!("[EVAL] After map: list size {}", list.len());
                }
                "find" => {
                    // find(keyValue) — requires current list base to be a container with parameter 'key'
                    let key_val_expr = call.args.first().ok_or_else(|| {
                        OverseerError::FormulaError("find() requires 1 argument".to_string())
                    })?;
                    let target_key_value = Self::evaluate_expression(key_val_expr, context)?;
                    // Determine key field name from base container
                    let key_field = if let Some(base_node) = base_node
                    {
                        if let Some(OverseerValue::String(k)) = base_node.parameters.get("key") {
                            k.clone()
                        } else {
                            return Err(OverseerError::ValidationError(
                                "find() base does not declare a key parameter".to_string(),
                            ));
                        }
                    } else {
                        return Err(OverseerError::ValidationError(
                            "find() base must be a node (list/container)".to_string(),
                        ));
                    };
                    // The first entry holding the key, from the index of it a filter on the key
                    // would use - see `positions_holding` - while the list is still the one the
                    // index was built from. A catalogue is looked up by its key constantly: a
                    // meal held up against its food reads seven of the food's fields, each
                    // through `find`, and walked the catalogue for every one.
                    let indexed: Option<Option<usize>> = came_from
                        .filter(|_| position == 0)
                        .and_then(|base| {
                            Self::positions_holding(base, &key_field, &target_key_value, || {
                                Self::index_of_items(&list, &key_field)
                            })
                        })
                        .map(|at| at.first().copied());
                    let mut found: Option<ListItem> = indexed.flatten().and_then(|i| list.get(i).cloned());
                    // Scan list for the first item whose child named key_field has value == target_key_value
                    for item in list.into_iter().filter(|_| indexed.is_none()) {
                        match &item {
                            ListItem::Node(n) => {
                                if let Some(child) = Self::key_of(n, &key_field)
                                {
                                    if let Some(v) = Self::value_of_node(child).as_ref()
                                    {
                                        // Relaxed equality: use compare_values to allow int<->string numeric equality, etc.
                                        if Self::compare_values(v, &target_key_value)
                                            .map(|ord| ord == std::cmp::Ordering::Equal)
                                            .unwrap_or(false)
                                        {
                                            found = Some(ListItem::Node(n));
                                            break;
                                        }
                                    }
                                }
                            }
                            ListItem::Value(_) => { /* skip values for find over nodes */ }
                        }
                    }
                    if let Some(ListItem::Node(n)) = &found {
                        crate::resolver::note_reached(n);
                    }
                    list = match found {
                        Some(x) => vec![x],
                        None => vec![],
                    };
                    debug_evaluator!("[EVAL] find => {}", list.len());
                }
                "filter" => {
                    let lambda = call.args.first().ok_or_else(|| {
                        OverseerError::FormulaError("filter() requires 1 argument".to_string())
                    })?;
                    // Several conditions, one of which the index can answer: the list narrowed to
                    // what it says, and only the rest asked of those - see
                    // `narrowed_by_an_indexed_condition`. The index describes the whole list, so
                    // nothing below may ask it again about what is left.
                    let mut may_index = position == 0;
                    let rest;
                    let lambda = match came_from.filter(|_| may_index).and_then(|base| {
                        Self::narrowed_by_an_indexed_condition(base, lambda, context, true, |by| {
                            Self::index_of_items_by(&list, by, &entries, context)
                        })
                    }) {
                        Some((at, remaining)) => {
                            // The index read a field of every entry, and which is not said here.
                            read.entries_alone = false;
                            list = at.into_iter().filter_map(|i| list.get(i).cloned()).collect();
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
                    let hoisted = Self::with_invariant_side_resolved(lambda, context);
                    let lambda = hoisted.as_ref().unwrap_or(lambda);
                    // `x/field == literal`, which is what the hoist leaves behind, can be
                    // answered by reading the field. Everything else goes the long way.
                    let direct = Self::direct_field_comparison(lambda);
                    // Answered by reading the field, or from an index of it: read of every entry.
                    if let Some((field, ..)) = &direct {
                        Self::note_read_through(&entries, std::slice::from_ref(field));
                    }
                    // Asking which entries hold a given string is a question an index answers
                    // outright. The food tracker asks it constantly: fourteen nutrients, each
                    // looked up through `Catalog.filter(|x| x/handle == ../food)`, for every
                    // entry on every pass - a hundred and thirty-six foods walked some two
                    // hundred thousand times to open one document.
                    if may_index {
                        if let (Some(base), Some((field, BinaryOperator::Equal, wanted, _))) =
                            (came_from, &direct)
                        {
                            if let Some(at) = Self::positions_holding(base, field, wanted, || {
                                Self::index_of_items(&list, field)
                            }) {
                                let found: Vec<ListItem> =
                                    at.into_iter().filter_map(|i| list.get(i).cloned()).collect();
                                debug_evaluator!("[EVAL] Indexed filter: {} of {}", found.len(), list.len());
                                list = found;
                                continue;
                            }
                        }
                        // The same for a function of the entry's own fields compared with a
                        // string, `day(x/finished_at) == ../day_key`.
                        if let (Some(base), None, Some((by, wanted))) =
                            (came_from, &direct, Self::entry_function_comparison(lambda))
                        {
                            if let Some(at) = Self::positions_holding(base, &by.name(), &wanted, || {
                                Self::index_of_items_by(&list, &by, &entries, context)
                            }) {
                                // The index read those fields of every entry, and which is not
                                // said here.
                                read.entries_alone = false;
                                list = at.into_iter().filter_map(|i| list.get(i).cloned()).collect();
                                continue;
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
                    for item in list.into_iter() {
                        if let (Some((field, operator, wanted, field_on_left)), ListItem::Node(n)) =
                            (&direct, &item)
                        {
                            if let Some(held) = Self::field_already_known(n, field) {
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
                        let keep_val = match &item {
                            ListItem::Node(n) => {
                                Self::eval_lambda_over(lambda, None, Some(*n), None, &entries, context)
                            }
                            ListItem::Value(val) => {
                                Self::eval_lambda(lambda, None, None, Some(val.clone()), context)
                            }
                        };
                        if keep_val
                            .ok()
                            .and_then(|v| Self::value_to_bool(&v).ok())
                            .unwrap_or(false)
                        {
                            out.push(item);
                        }
                    }
                    list = out;
                    debug_evaluator!("[EVAL] After filter: list size {}", list.len());
                }
                "reduce" => {
                    if call.args.len() != 2 {
                        return Err(OverseerError::FormulaError(
                            "reduce(init, lambda) requires 2 args".to_string(),
                        ));
                    }
                    let init = Self::evaluate_expression(&call.args[0], context)?;
                    let lambda = &call.args[1];
                    let mut acc = init;
                    for item in list.into_iter() {
                        acc = match item {
                            ListItem::Node(n) => {
                                Self::eval_lambda_over(lambda, Some(acc), Some(n), None, &entries, context)?
                            }
                            ListItem::Value(v) => {
                                Self::eval_lambda(lambda, Some(acc), None, Some(v), context)?
                            }
                        };
                    }
                    debug_evaluator!("[EVAL] After reduce: {:?}", acc);
                    return Ok(acc);
                }
                "sum" => {
                    // Optional projection: sum(expr) — evaluate expr in each item's context
                    if call.args.len() == 1 {
                        let proj = &call.args[0];
                        let mut total: f64 = 0.0;
                        for item in &list {
                            // If projection is a lambda, evaluate it with the item bound; otherwise, preserve existing behavior
                            let v_res = match proj {
                                FormulaExpression::Lambda { .. } => match item {
                                    ListItem::Node(n) => {
                                        Self::eval_lambda_over(proj, None, Some(*n), None, &entries, context)
                                    }
                                    ListItem::Value(val) => Self::eval_lambda(
                                        proj,
                                        None,
                                        None,
                                        Some(val.clone()),
                                        context,
                                    ),
                                },
                                _ => match item {
                                    ListItem::Node(n) => {
                                        // Evaluate expression with current node = item
                                        let ctx = EvaluationContext::new_with_current_and_parent(
                                            n,
                                            base_node,
                                            {
                                                // Best-effort path: start from current path, append base and item names
                                                let mut p = context.node_path.clone();
                                                // Append base name if resolvable
                                                if let Some(bn) = base_node
                                                {
                                                    p.push(bn.name.to_string());
                                                }
                                                p.push(n.name.to_string());
                                                p
                                            },
                                            context.document_root,
                                        );
                                        Self::evaluate_expression(proj, &ctx)
                                    }
                                    ListItem::Value(val) => {
                                        // Bind x to the value and evaluate
                                        let mut ctx = context.clone();
                                        ctx = ctx.with_var("x", BoundValue::Value(val.clone()));
                                        Self::evaluate_expression(proj, &ctx)
                                    }
                                },
                            };
                            if let Ok(v) = v_res {
                                if let Ok(n) = Self::value_to_number(&v) {
                                    if n.is_finite() {
                                        total += n;
                                    }
                                }
                            }
                        }
                        let res = Self::normalize_number(total);
                        debug_evaluator!("[EVAL] sum(arg) => {:?}", res);
                        return Ok(res);
                    } else {
                        // sum() without args: sum numeric items directly
                        let mut total: f64 = 0.0;
                        for item in &list {
                            if let Some(num) = Self::item_to_number(item) {
                                if num.is_finite() {
                                    total += num;
                                }
                            }
                        }
                        let res = Self::normalize_number(total);
                        debug_evaluator!("[EVAL] sum => {:?}", res);
                        return Ok(res);
                    }
                }
                "count" => {
                    // A condition belongs in `filter`; a lambda here was once taken and ignored,
                    // which gave the whole length as if it held for every entry.
                    if !call.args.is_empty() {
                        return Err(OverseerError::FormulaError(
                            "count() takes no argument; filter(...).count() counts those that match".to_string(),
                        ));
                    }
                    let res = OverseerValue::Integer(list.len() as i64);
                    debug_evaluator!("[EVAL] count => {:?}", res);
                    return Ok(res);
                }
                "max" => {
                    // Prefer generic comparison using compare_values so timestamps/dates/strings work.
                    // If items are numeric-only, result will still be numeric.
                    let mut best: Option<OverseerValue> = None;
                    for item in &list {
                        if let Some(v) = Self::item_to_value(item) {
                            best = Some(match best {
                                None => v,
                                Some(cur) => match Self::compare_values(&v, &cur) {
                                    Ok(std::cmp::Ordering::Greater) => v,
                                    _ => cur,
                                },
                            });
                        }
                    }
                    let res = best.unwrap_or(OverseerValue::Null);
                    debug_evaluator!("[EVAL] max => {:?}", res);
                    return Ok(res);
                }
                "min" => {
                    let mut best: Option<OverseerValue> = None;
                    for item in &list {
                        if let Some(v) = Self::item_to_value(item) {
                            best = Some(match best {
                                None => v,
                                Some(cur) => match Self::compare_values(&v, &cur) {
                                    Ok(std::cmp::Ordering::Less) => v,
                                    _ => cur,
                                },
                            });
                        }
                    }
                    let res = best.unwrap_or(OverseerValue::Null);
                    debug_evaluator!("[EVAL] min => {:?}", res);
                    return Ok(res);
                }
                "avg" | "average" => {
                    // Support optional projection arg: avg(expr)
                    if let Some(proj) = call.args.first() {
                        let mut sum: f64 = 0.0;
                        let mut cnt: usize = 0;
                        for item in &list {
                            // If projection is a lambda, evaluate it with the item bound; otherwise, preserve existing behavior
                            let v_res = match proj {
                                FormulaExpression::Lambda { .. } => match item {
                                    ListItem::Node(n) => {
                                        Self::eval_lambda_over(proj, None, Some(*n), None, &entries, context)
                                    }
                                    ListItem::Value(val) => Self::eval_lambda(
                                        proj,
                                        None,
                                        None,
                                        Some(val.clone()),
                                        context,
                                    ),
                                },
                                _ => match item {
                                    ListItem::Node(n) => {
                                        // Evaluate expression with current node = item
                                        let ctx = EvaluationContext::new_with_current_and_parent(
                                            n,
                                            base_node,
                                            {
                                                let mut p = context.node_path.clone();
                                                if let Some(bn) = base_node
                                                {
                                                    p.push(bn.name.to_string());
                                                }
                                                p.push(n.name.to_string());
                                                p
                                            },
                                            context.document_root,
                                        );
                                        Self::evaluate_expression(proj, &ctx)
                                    }
                                    ListItem::Value(val) => {
                                        let mut ctx = context.clone();
                                        ctx = ctx.with_var("x", BoundValue::Value(val.clone()));
                                        Self::evaluate_expression(proj, &ctx)
                                    }
                                },
                            };
                            if let Ok(v) = v_res {
                                if let Ok(n) = Self::value_to_number(&v) {
                                    if n.is_finite() {
                                        sum += n;
                                        cnt += 1;
                                    }
                                }
                            }
                        }
                        let res = if cnt == 0 {
                            OverseerValue::Null
                        } else {
                            OverseerValue::Float(sum / cnt as f64)
                        };
                        debug_evaluator!("[EVAL] avg(arg) => {:?}", res);
                        return Ok(res);
                    } else {
                        // No-arg: average numeric items directly
                        let mut sum: f64 = 0.0;
                        let mut cnt: usize = 0;
                        for item in &list {
                            if let Some(num) = Self::item_to_number(item) {
                                if num.is_finite() {
                                    sum += num;
                                    cnt += 1;
                                }
                            }
                        }
                        let res = if cnt == 0 {
                            OverseerValue::Null
                        } else {
                            OverseerValue::Float(sum / cnt as f64)
                        };
                        debug_evaluator!("[EVAL] avg => {:?}", res);
                        return Ok(res);
                    }
                }
                "first" => {
                    // Returns the first item in the list as a value; if Node, returns its effective value
                    // Optional arg first(default) to return default when list is empty
                    let default = if let Some(arg0) = call.args.first() {
                        Some(Self::evaluate_expression(arg0, context)?)
                    } else {
                        None
                    };
                    if let Some(item) = list.first() {
                        let v = match item {
                            ListItem::Value(v) => v.clone(),
                            ListItem::Node(n) => {
                                if let Some(v) = Self::value_of_node(n) {
                                    v
                                } else {
                                    OverseerValue::Null
                                }
                            }
                        };
                        debug_evaluator!("[EVAL] first => {:?}", v);
                        return Ok(v);
                    }
                    let out = default.unwrap_or(OverseerValue::Null);
                    debug_evaluator!("[EVAL] first(empty) => {:?}", out);
                    return Ok(out);
                }
                other => {
                    return Err(OverseerError::FormulaError(format!(
                        "Unknown method: {}",
                        other
                    )))
                }
            }
        }

        if let Some(gather) = gather {
            *gather = Some(list);
            return Ok(OverseerValue::Null);
        }
        Err(OverseerError::FormulaError(
            "Method chain must end with an aggregate or reduce".to_string(),
        ))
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
                "sum" | "avg" | "average" => return call.args.len() == 1 && lambda(call.args.first()),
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
