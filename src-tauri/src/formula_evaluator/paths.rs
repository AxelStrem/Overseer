//! Paths: the node or the value a formula's path leads to.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::indexes::IndexedBy;
use super::{
    BinaryOperator, BoundValue, EvaluationContext, FormulaEvaluator, FormulaExpression,
    PRESSED_ENTRY, step_name,
};

/// Where a formula's path led - see `FormulaEvaluator::walk`.
struct Walk<'a, 's> {
    /// The node the steps reached.
    node: &'a OverseerNode,
    /// The path walked to it, as the resolver and the dependency graph name nodes. For a name
    /// bound to an entry, `list/*/...` when the chain said which list, and empty when not - see
    /// `BoundValue::Node`.
    path: Vec<String>,
    /// The last step, when it names no child of `node`: a value read takes it as a parameter.
    last: Option<&'s str>,
    /// Whether the walk began at a name a lambda bound to an entry.
    bound: bool,
}

impl FormulaEvaluator {
    /// A bare name's value: what a lambda bound to it, or what `walk` finds by it.
    pub(super) fn resolve_field_reference(
        field_name: &String,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        if let Some(BoundValue::Value(v)) = context.var_bindings.get(field_name) {
            return Ok(v.clone());
        }
        Self::value_at_the_end_of(std::slice::from_ref(field_name), context)
    }

    /// A path's value: `../field`, `/a/x`, `x/field`, `box/size`.
    pub(super) fn resolve_path_reference(
        path: &[String],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        let names_nothing = match Self::steps_up(path) {
            Some((_, idx)) => idx == path.len(),
            None => path.len() < 2 && path.first().is_none_or(|first| first == "/"),
        };
        if names_nothing {
            return Err(OverseerError::FormulaError(format!(
                "Path names nothing to read: {}",
                path.join("/")
            )));
        }
        Self::value_at_the_end_of(path, context)
    }

    /// The value at the end of a path: the node's value, or a parameter of the node the steps
    /// before the last reached when the last names no child there.
    fn value_at_the_end_of(
        path: &[String],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        let Some(walk) = Self::walk(path, context, true) else {
            return Err(OverseerError::FormulaError(match path {
                [name] => format!("Unknown field '{}' in current scope", name),
                _ => format!("Path not found: {}", path.join("/")),
            }));
        };
        let unknown = |name: &str| {
            OverseerError::FormulaError(format!("Unknown field '{}' at target path", name))
        };
        let Some(name) = walk.last else {
            if !walk.bound {
                return Self::get_effective_value_for_node(walk.node, &walk.path, context.document_root);
            }
            crate::dependencies::note_read(&walk.path);
            if let Some(v) = Self::value_of_node(walk.node) {
                return Ok(v);
            }
            // Not worked out, and outside a pass, where there is no knowing where the entry is:
            // worked out as though it stood under the node asking.
            if let Some(OverseerValue::Formula(f)) = walk.node.parameters.get("value") {
                let mut at = context.node_path.clone();
                at.push(walk.node.name.to_string());
                let ctx = EvaluationContext::new_with_current(walk.node, at, context.document_root);
                return FormulaEvaluator::evaluate_formula(f, &ctx);
            }
            return Err(OverseerError::FormulaError(format!(
                "Bound node '{}' has no value",
                path.join("/")
            )));
        };
        // Where the last step was taken from, whether it finds the parameter there or nothing -
        // see `dependencies`. The node itself rather than the parameter: a change to a parameter
        // is a change to its node.
        crate::dependencies::note_read(&walk.path);
        let (root, at) = Self::where_formulas_run(&walk, context);
        match Self::get_effective_param(&walk.node.parameters, name) {
            Some(OverseerValue::Formula(f)) => {
                let ctx = EvaluationContext::new_with_current(walk.node, at, root);
                FormulaEvaluator::evaluate_formula(f, &ctx)
            }
            Some(v) => Ok(v.clone()),
            // A `value` written as a formula nobody has worked out yet: the node's value, worked
            // out where the node is.
            None if name == "value" && walk.node.parameters.get("value").is_some() => {
                Self::get_effective_value_for_node(walk.node, &at, root)
            }
            None => Err(unknown(name)),
        }
    }

    /// A parameter of the node a path names: `../field.color`.
    pub(super) fn resolve_path_param(
        path: &[String],
        param: &str,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        let Some(walk) = Self::walk(path, context, false).filter(|walk| walk.last.is_none()) else {
            return Err(OverseerError::FormulaError(format!(
                "Path not found: {}.{}",
                path.join("/"),
                param
            )));
        };
        crate::dependencies::note_read(&walk.path);
        let (root, at) = Self::where_formulas_run(&walk, context);
        match Self::get_effective_param(&walk.node.parameters, param) {
            Some(OverseerValue::Formula(f)) => {
                let ctx = EvaluationContext::new_with_current(walk.node, at, root);
                FormulaEvaluator::evaluate_formula(f, &ctx)
            }
            Some(v) => Ok(Self::value_for_param_extraction(v)),
            None => Err(OverseerError::FormulaError(format!(
                "Parameter '{}' not found on node",
                param
            ))),
        }
    }

    /// Where a formula of the node a walk reached is worked out: the path walked, or for a name
    /// bound to an entry - whose path is the list's, `list/*/...` - where the pass has the entry,
    /// and outside a pass the path of the node asking, the best there is.
    fn where_formulas_run<'r>(
        walk: &Walk,
        context: &EvaluationContext<'r>,
    ) -> (&'r [OverseerNode], Vec<String>) {
        if !walk.bound {
            return (context.document_root, walk.path.clone());
        }
        match Self::path_in_pass(walk.node) {
            Some((root, real)) => (root, real),
            None => (context.document_root, context.node_path.clone()),
        }
    }

    /// How far up a relative path starts, and where its names begin.
    ///
    /// `..` is one step up from the node the formula belongs to and each further `..` another; a
    /// leading `.` is none - the node itself. `None` for a path that is not relative that way.
    fn steps_up(path: &[String]) -> Option<(usize, usize)> {
        let mut hops = match path.first().map(|s| s.as_str()) {
            Some("..") => 1usize,
            Some(".") => 0usize,
            _ => return None,
        };
        let mut idx = 1usize;
        while idx < path.len() && path[idx] == ".." {
            hops += 1;
            idx += 1;
        }
        Some((hops, idx))
    }

    /// Where a `/` or `..` path that found nothing went into a copy of a context, and the steps
    /// from that context on: a copy holds only what its container changes, and the rest is the
    /// copy above's, which the same steps written bare find by climbing - see `contexts`.
    fn past_a_copy(path: &[String], context: &EvaluationContext) -> Option<(Vec<String>, Vec<String>)> {
        let reader = &context.node_path;
        let root = context.document_root;
        let (mut at, steps) = if path.first()? == "/" {
            let steps = &path[1..];
            let first = steps.first()?;
            let end = (1..=reader.len()).rev().find(|end| {
                Self::resolve_path_to_node(&reader[..*end], root)
                    .is_some_and(|node| Self::accessible_child(node, first).is_some())
            })?;
            (reader[..end].to_vec(), steps)
        } else {
            let (hops, idx) = Self::steps_up(path)?;
            (reader[..reader.len().checked_sub(hops)?].to_vec(), &path[idx..])
        };
        let mut node = Self::resolve_path_to_node(&at, root)?;
        for (i, step) in steps.iter().enumerate() {
            let next = Self::accessible_child(node, step)?;
            if crate::contexts::is_copy(next) {
                return Some((at, steps[i..].to_vec()));
            }
            at.push(next.name.to_string());
            node = next;
        }
        None
    }

    /// Helper: resolve a path like [root, child, grandchild] to a node reference in document_root
    pub(super) fn resolve_path_to_node<'a>(
        segments: &[String],
        root: &'a [OverseerNode],
    ) -> Option<&'a OverseerNode> {
        if segments.is_empty() {
            return None;
        }
        // A step at a time, looking through wrappers the way the path was built - see
        // `addressing::Level`. This followed raw children once, which is what made a wrapper a
        // step of every path and a `..` inside one land on it.
        let mut current = if segments[0] == PRESSED_ENTRY {
            Self::the_pressed_entry()?
        } else {
            crate::addressing::step_among(root, &segments[0])
                .or_else(|| crate::addressing::step_among(Self::copies_beside(root), &segments[0]))?
        };
        for seg in &segments[1..] {
            current = crate::addressing::step_among(&current.children, seg)?;
        }
        Some(current)
    }

    /// The trail of names from `node` down to `name`, as a path names them.
    ///
    /// `get_accessible_children` lifts a transparent child's children into its parent, and this
    /// walks the same way. A wrapper is looked through and adds no step - a path does not name one,
    /// see `addressing::Level` - while a transparent node with a name of its own keeps its step.
    fn trail_to_child(node: &OverseerNode, name: &str, trail: &mut Vec<String>) -> bool {
        for child in &node.children {
            let wrapper = crate::addressing::is_wrapper(child);
            if !wrapper {
                trail.push(child.name.to_string());
                if child.name == name {
                    return true;
                }
            }
            if child.is_hierarchy_transparent && Self::trail_to_child(child, name, trail) {
                return true;
            }
            if !wrapper {
                trail.pop();
            }
        }
        false
    }

    /// The one node an expression names, when it names exactly one.
    ///
    /// Kept as it was for every caller that only wants a node or nothing. What it cannot say is
    /// *why* there is nothing, and one caller needs to know - see `eval_expr_to_nodes`.
    pub(super) fn eval_expr_to_node<'a>(
        expr: &FormulaExpression,
        context: &'a EvaluationContext,
    ) -> Option<&'a OverseerNode> {
        match Self::eval_expr_to_nodes(expr, context, false) {
            Some(found) if found.len() == 1 => Some(found[0]),
            _ => None,
        }
    }

    /// The node a path or a name stands for, and the path it was found at - empty when there is
    /// none to record. Records nothing itself: `eval_expr_to_nodes` records the read, and a
    /// method chain records it as what the chain made of the list - see `evaluate_method_chain`.
    pub(super) fn named_node<'a>(
        expr: &FormulaExpression,
        context: &'a EvaluationContext,
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        match expr {
            FormulaExpression::PathReference(path) => Self::node_at_the_end_of(path, context),
            FormulaExpression::FieldReference(name) => {
                Self::node_at_the_end_of(std::slice::from_ref(name), context)
            }
            // `Days.at(day)/meals`: the one node the base names, and a step down from it for each
            // segment. The path is where the node really is, so a read of it is recorded there -
            // the day's own read is recorded by the `at` it went through. Outside a pass there is
            // no map of real paths, and nothing to record.
            FormulaExpression::PathFollow { base, segments } => {
                let found = Self::eval_expr_to_nodes(base, context, true)?;
                let [mut cur] = found.as_slice() else {
                    return None;
                };
                for seg in segments {
                    cur = Self::accessible_step(cur, seg)?;
                }
                let walked = Self::path_in_pass(cur).map(|(_, real)| real).unwrap_or_default();
                Some((walked, cur))
            }
            _ => None,
        }
    }

    /// Every node an expression names, or nothing when the expression makes no sense here.
    ///
    /// The distinction matters where a field is read through a lookup. `Shops.filter(...)/name`
    /// on a shop that is not in the list found nothing, and a field read from nothing used to be
    /// an error - so a record written before the shops existed read "invalid formula error" in
    /// its shop column for ever. An empty answer is not a broken formula; it is the answer.
    ///
    /// Several matches is different again, and still an error: which of them `/name` meant is a
    /// question the document has not answered.
    ///
    /// `followed` says the caller reads on below what this names, and records that read itself
    /// - see `one_cell_of_a_grid`.
    pub(super) fn eval_expr_to_nodes<'a>(
        expr: &FormulaExpression,
        context: &'a EvaluationContext,
        followed: bool,
    ) -> Option<Vec<&'a OverseerNode>> {
        match expr {
            FormulaExpression::PathReference(_)
            | FormulaExpression::FieldReference(_)
            | FormulaExpression::PathFollow { .. } => {
                let (walked, node) = Self::named_node(expr, context)?;
                // The list an aggregate runs over is reached through here. Recording it is what
                // makes a change to one entry reach whatever adds them up.
                crate::dependencies::note_read(&walked);
                Some(vec![node])
            }
            FormulaExpression::MethodChain { base, calls } => {
                // One cell of a grid, `Board.at(x, y)`, reads which cells the grid holds and that
                // cell, not the whole grid: a game of life's neighbour count read through eight of
                // these was reached by a toggle anywhere on the board, and every count on it was
                // worked out again for each step.
                if let Some(read) = Self::one_cell_of_a_grid(base, calls, context, followed) {
                    return read.map(|cell| vec![cell]);
                }
                // Resolve base container node
                let base_node = Self::eval_expr_to_node(base, context)?;
                // Start from base's accessible children, without its contexts, as `items_of` gives
                // them to a chain that produces a value: an index of the list is shared by both,
                // by position, so both must count its entries the same way.
                let mut nodes: Vec<&OverseerNode> = base_node
                    .get_accessible_children()
                    .into_iter()
                    .filter(|child| !crate::contexts::is_context(child))
                    .collect();
                let mut current_container = base_node;
                // Which node this list is the children of. Only the first call can be answered
                // from an index; after that the list has been narrowed and no longer matches
                // what the index was built against.
                let came_from = base_node as *const OverseerNode as usize;
                for (position, call) in calls.iter().enumerate() {
                    if position == 0 {
                        if let Some(picked) = Self::grid_pick(base_node, call, context) {
                            nodes = picked.ok()?;
                            if let [one] = nodes.as_slice() {
                                current_container = one;
                            }
                            continue;
                        }
                    }
                    match call.name.as_str() {
                        "find" => {
                            // Evaluate key value to match
                            let key_val_expr = call.args.first()?;
                            let target = Self::evaluate_expression(key_val_expr, context).ok()?;
                            // Determine key field name from the base container (or most recent container)
                            let key_field = if let Some(OverseerValue::String(k)) =
                                current_container.parameters.get("key")
                            {
                                k
                            } else {
                                return None;
                            };
                            // From the key's index while the list is the one it describes, as
                            // in the chain that produces a value above.
                            let indexed: Option<Option<usize>> = (position == 0)
                                .then_some(came_from)
                                .and_then(|base| {
                                    Self::positions_holding(base, key_field, &target, || {
                                        Self::index_of_nodes(&nodes, key_field)
                                    })
                                })
                                .map(|at| at.first().copied());
                            let mut found: Option<&OverseerNode> = indexed.flatten().and_then(|i| nodes.get(i).copied());
                            // Find first child whose key_field child value == target
                            for n in nodes.into_iter().filter(|_| indexed.is_none()) {
                                if let Some(ch) = Self::key_of(n, key_field)
                                {
                                    if let Some(v) = Self::value_of_node(ch).as_ref()
                                    {
                                        // Relaxed equality using compare_values
                                        if Self::compare_values(v, &target)
                                            .map(|ord| ord == std::cmp::Ordering::Equal)
                                            .unwrap_or(false)
                                        {
                                            found = Some(n);
                                            break;
                                        }
                                    }
                                }
                            }
                            if let Some(f) = found {
                                crate::resolver::note_reached(f);
                                // After find, treat result as a singleton list and container becomes the found node
                                nodes = vec![f];
                                current_container = f;
                            } else {
                                nodes = vec![]; // no match
                            }
                        }
                        "filter" => {
                            // Keep only nodes matching predicate; maintain current_container context
                            let lambda = call.args.first()?;
                            // Narrowed by the index first when it can answer one condition of
                            // several - as in the chain that produces a value above.
                            let mut may_index = position == 0;
                            let rest;
                            let lambda = match may_index.then_some(came_from).and_then(|base| {
                                Self::narrowed_by_an_indexed_condition(base, lambda, context, false, |by| match by {
                                    IndexedBy::Field(field) => Self::index_of_nodes(&nodes, field),
                                    IndexedBy::Function(_) => None,
                                })
                            }) {
                                Some((at, remaining)) => {
                                    nodes = at.into_iter().filter_map(|i| nodes.get(i).copied()).collect();
                                    may_index = false;
                                    rest = remaining;
                                    &rest
                                }
                                None => lambda,
                            };
                            // Whatever the predicate compares against does not change from one
                            // entry to the next, so it is worked out once rather than once per
                            // entry. `..` means the same here as in the per-item context below -
                            // both carry the outer node path - so hoisting cannot move it.
                            let hoisted = Self::with_invariant_side_resolved(lambda, context);
                            let lambda = hoisted.as_ref().unwrap_or(lambda);
                            // `x/field == literal`, which is what the hoist leaves behind.
                            let direct = Self::direct_field_comparison(lambda);

                            // Asking which entries hold a given string is a question an index
                            // answers outright. This is where the food tracker spends its time:
                            // fourteen nutrients, each reached through
                            // `Catalog.filter(|x| x/handle == ../food)`, for every entry on every
                            // pass - a hundred and thirty-six foods walked some two hundred
                            // thousand times to open one document.
                            if may_index {
                                if let Some((field, BinaryOperator::Equal, wanted, _)) = &direct {
                                    if let Some(at) =
                                        Self::positions_holding(came_from, field, wanted, || {
                                            Self::index_of_nodes(&nodes, field)
                                        })
                                    {
                                        nodes = at
                                            .into_iter()
                                            .filter_map(|i| nodes.get(i).copied())
                                            .collect();
                                        continue;
                                    }
                                }
                            }

                            let mut out: Vec<&OverseerNode> = Vec::new();
                            for n in nodes.into_iter() {
                                // The same comparison without building a context for the entry
                                // or evaluating the predicate, when the field is already known.
                                if let Some((field, operator, wanted, field_on_left)) = &direct {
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
                                            out.push(n);
                                        }
                                        continue;
                                    }
                                }
                                let item_ctx = EvaluationContext::new_with_current_and_parent(
                                    n,
                                    Some(current_container),
                                    context.node_path.clone(),
                                    context.document_root,
                                );
                                if let Ok(keep_v) =
                                    Self::eval_lambda(lambda, None, Some(n), None, &item_ctx)
                                {
                                    if Self::value_to_bool(&keep_v).unwrap_or(false) {
                                        out.push(n);
                                    }
                                }
                            }
                            nodes = out;
                        }
                        "first" => {
                            // Narrow to the first node if available (ignore default arg for node resolution)
                            if let Some(n) = nodes.first().cloned() {
                                nodes = vec![n];
                                current_container = n;
                            } else {
                                nodes = vec![];
                            }
                        }
                        _ => {
                            // Unsupported for node resolution; bail
                            return None;
                        }
                    }
                }
                // However many the chain narrowed to, including none.
                Some(nodes)
            }
            _ => None,
        }
    }

    /// The node a path names, and the path walked to reach it - empty for a name bound to a list
    /// element when the chain did not say which list, and `list/*/...` when it did: the read is
    /// then of every entry's - see `BoundValue::Node`.
    fn node_at_the_end_of<'a>(
        path: &[String],
        context: &'a EvaluationContext,
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        let walk = Self::walk(path, context, false)?;
        walk.last.is_none().then_some((walk.path, walk.node))
    }

    /// Where a formula's path leads. One walk, for a value and for a node:
    ///
    /// - `/a/...` from the nearest ancestor holding `a`, else from the top of the document;
    /// - `..` one step up from the node the formula belongs to, each further `..` another, and
    ///   `.` the node itself;
    /// - `x/...` from the node a lambda bound to `x`;
    /// - a bare name, or `a/b`, from the node itself, then from each ancestor, then from the top.
    ///
    /// Each step is a child - `name`, or `name#k` for the k-th of that name. The last may name
    /// none, and is then left in `last`, for a value read to take as a parameter of the node the
    /// steps before it reached: a child first, a parameter only where there is no such child.
    /// With `params`, a bare name or `a/b` is found on the nearest node where it is either; without,
    /// only where it is a child. A `/` or `..` path that found nothing there is tried once more
    /// past a copy of a context - see `past_a_copy`.
    fn walk<'a, 's>(
        path: &'s [String],
        context: &'a EvaluationContext,
        params: bool,
    ) -> Option<Walk<'a, 's>> {
        let here = Self::walk_here(path, context, params);
        let found = |walk: &Walk| walk.last.is_none_or(|name| params && Self::has_param(walk.node, name));
        if here.as_ref().is_some_and(found) {
            return here;
        }
        let past = Self::past_a_copy(path, context).and_then(|(at, rest)| {
            let rest = &path[path.len() - rest.len()..];
            Self::from_scope(&at, None, rest, context.document_root, params)
        });
        past.or(here)
    }

    fn walk_here<'a, 's>(
        path: &'s [String],
        context: &'a EvaluationContext,
        params: bool,
    ) -> Option<Walk<'a, 's>> {
        let (first, rest) = path.split_first()?;
        let root = context.document_root;
        let anywhere = |_: &OverseerNode, _: &str| true;
        if first == "/" {
            let (name, _) = rest.split_first()?;
            let anchored = Self::in_scope(&context.node_path, Some(context.current_node), root, |node, at| {
                Self::accessible_step(node, name)
                    .is_some()
                    .then(|| Self::steps_from(node, at, rest, anywhere))
            });
            if let Some(walk) = anchored {
                return walk;
            }
            let top = Self::at_the_top(root, name)?;
            return Self::steps_from(top, &[step_name(name)], &rest[1..], anywhere);
        }
        if let Some((hops, idx)) = Self::steps_up(path) {
            let at = &context.node_path[..context.node_path.len().checked_sub(hops)?];
            let node = Self::resolve_path_to_node(at, root)?;
            return Self::steps_from(node, at, &path[idx..], anywhere);
        }
        if let Some(BoundValue::Node(node, list)) = context.var_bindings.get(first) {
            let mut walk = Self::steps_from(node, &[], rest, anywhere)?;
            walk.bound = true;
            walk.path = match list {
                Some(list) => list
                    .iter()
                    .cloned()
                    .chain(std::iter::once(crate::dependencies::EVERY_ENTRY.to_string()))
                    .chain(walk.path)
                    .collect(),
                None => Vec::new(),
            };
            return Some(walk);
        }
        Self::from_scope(&context.node_path, Some(context.current_node), path, root, params)
    }

    /// A bare name or `a/b`, followed from the nearest node in scope it can be - see `in_scope` -
    /// and then from the top of the document.
    fn from_scope<'a, 's>(
        from: &[String],
        here: Option<&'a OverseerNode>,
        steps: &'s [String],
        root: &'a [OverseerNode],
        params: bool,
    ) -> Option<Walk<'a, 's>> {
        let first = steps.first()?;
        let param = |node: &OverseerNode, name: &str| params && Self::has_param(node, name);
        Self::in_scope(from, here, root, |node, at| Self::steps_from(node, at, steps, param)).or_else(|| {
            let top = Self::at_the_top(root, first)?;
            Self::steps_from(top, &[step_name(first)], &steps[1..], param)
        })
    }

    /// The first answer `look` gives on the nodes a name is in scope of, nearest first, each with
    /// its path: the node itself, at `from`, then each ancestor. A wrapper is no step of its path,
    /// which is its parent's already, so its parent is the whole of `from` - dropping a step there
    /// skipped the entry a wrapper sits in. Without `here`, the first is the node at `from`.
    fn in_scope<'a, T>(
        from: &[String],
        here: Option<&'a OverseerNode>,
        root: &'a [OverseerNode],
        mut look: impl FnMut(&'a OverseerNode, &[String]) -> Option<T>,
    ) -> Option<T> {
        let nearest = match here {
            Some(node) => {
                if let Some(found) = look(node, from) {
                    return Some(found);
                }
                if crate::addressing::is_wrapper(node) {
                    from.len()
                } else {
                    from.len().saturating_sub(1)
                }
            }
            None => from.len(),
        };
        // The ancestors found in one walk down from the root, each step taken as
        // `resolve_path_to_node` takes it. Resolving each again from the root made a read deep in
        // a document cost its depth squared, and a chart reads thousands. A step not found ends
        // the walk: no longer path can be found either.
        let mut ancestors: Vec<&'a OverseerNode> = Vec::with_capacity(nearest);
        if nearest > 0 {
            let first = if from[0] == PRESSED_ENTRY {
                Self::the_pressed_entry()
            } else {
                crate::addressing::step_among(root, &from[0])
                    .or_else(|| crate::addressing::step_among(Self::copies_beside(root), &from[0]))
            };
            if let Some(mut current) = first {
                ancestors.push(current);
                for seg in &from[1..nearest] {
                    match crate::addressing::step_among(&current.children, seg) {
                        Some(next) => current = next,
                        None => break,
                    }
                    ancestors.push(current);
                }
            }
        }
        (1..=ancestors.len()).rev().find_map(|end| look(ancestors[end - 1], &from[..end]))
    }

    /// The child a step names among the children `get_accessible_children` gives, without
    /// making the list of them. Every node that call would note as reached is noted here too,
    /// the whole of it and not only up to the child found, so what a read reaches is the same.
    fn accessible_step<'n>(node: &'n OverseerNode, segment: &str) -> Option<&'n OverseerNode> {
        fn walk<'n>(
            node: &'n OverseerNode,
            name: &str,
            which: usize,
            met: &mut usize,
            found: &mut Option<&'n OverseerNode>,
        ) {
            crate::resolver::note_reached(node);
            for child in &node.children {
                if child.is_hierarchy_transparent {
                    walk(child, name, which, met, found);
                } else if found.is_none() && child.name == name {
                    if *met == which {
                        *found = Some(child);
                    }
                    *met += 1;
                }
            }
        }
        let (name, which) = crate::addressing::split_step(segment);
        let mut found = None;
        walk(node, name, which, &mut 0, &mut found);
        found
    }

    /// What a first step names at the top of the document, which is no ancestor's child: a
    /// document's top-level nodes, a top-level wrapper looked through, and the copies of the
    /// contexts it sees there - its own and the environment's, `host/themes`. A copy before
    /// anything else so named, as a bare name finds it at the top, and never a declaration, which
    /// is worked out only in its copies.
    fn at_the_top<'a>(root: &'a [OverseerNode], step: &str) -> Option<&'a OverseerNode> {
        let (name, which) = crate::addressing::split_step(step);
        // Where a host's contexts are, for a mounted file: so what looks here may read otherwise
        // in a host - see `dependencies::AT_THE_TOP`.
        crate::dependencies::note_read_at_the_top(name);
        if which == 0 {
            if let Some(copy) =
                Self::top_level(root).find(|n| crate::contexts::is_copy(n) && n.name == name)
            {
                return Some(copy);
            }
        }
        fn among<'a>(
            nodes: &'a [OverseerNode],
            name: &str,
            which: usize,
            met: &mut usize,
        ) -> Option<&'a OverseerNode> {
            for node in nodes {
                if crate::addressing::is_wrapper(node) {
                    if let Some(found) = among(&node.children, name, which, met) {
                        return Some(found);
                    }
                } else if node.name == name && !crate::contexts::is_declaration(node) {
                    if *met == which {
                        return Some(node);
                    }
                    *met += 1;
                }
            }
            None
        }
        among(root, name, which, &mut 0)
    }

    /// `steps` followed down from `start`, which is at `base`. Every step but the last must name a
    /// child; the last may name none, and is then the walk's `last` if `last_may_be` takes it.
    fn steps_from<'a, 's>(
        start: &'a OverseerNode,
        base: &[String],
        steps: &'s [String],
        last_may_be: impl Fn(&OverseerNode, &str) -> bool,
    ) -> Option<Walk<'a, 's>> {
        let mut node = start;
        // Whether every step went to a child the node holds itself, when the path walked is the
        // steps as written; one lifted out of a transparent child is looked for again by its trail.
        let mut direct = true;
        let mut taken = 0;
        for step in steps {
            let Some(next) = Self::accessible_step(node, step) else {
                break;
            };
            direct &= node.children.iter().any(|c| std::ptr::eq(c, next));
            node = next;
            taken += 1;
        }
        let last = match &steps[taken..] {
            [] => None,
            [name] if last_may_be(node, name) => Some(name.as_str()),
            _ => return None,
        };
        let mut path = base.to_vec();
        if direct {
            path.extend(steps[..taken].iter().map(|step| step_name(step)));
        } else {
            Self::trail_down(start, &steps[..taken], &mut path);
        }
        Some(Walk { node, path, last, bound: false })
    }

    /// The path of `steps` taken down from `node`, as the resolver names it: a wrapper is looked
    /// through and adds no step, while a transparent node with a name of its own keeps its step -
    /// see `trail_to_child`.
    fn trail_down(mut node: &OverseerNode, steps: &[String], path: &mut Vec<String>) {
        for step in steps {
            let (name, which) = crate::addressing::split_step(step);
            let mut trail = Vec::new();
            if which == 0 && Self::trail_to_child(node, name, &mut trail) {
                path.extend(trail);
            } else {
                path.push(step_name(step));
            }
            match Self::accessible_step(node, step) {
                Some(next) => node = next,
                None => return,
            }
        }
    }

    /// Whether a node has a parameter of this name, worked out or not.
    fn has_param(node: &OverseerNode, name: &str) -> bool {
        node.parameters.get(name).is_some()
    }

    /// The child of this node reachable by name, without allocating a list of them all.
    ///
    /// The same rule `get_accessible_children` follows: a transparent child is not itself
    /// reachable, but everything under it is.
    pub(super) fn accessible_child<'n>(node: &'n OverseerNode, name: &str) -> Option<&'n OverseerNode> {
        for child in &node.children {
            if child.is_hierarchy_transparent {
                if let Some(found) = Self::accessible_child(child, name) {
                    return Some(found);
                }
            } else if child.name == name {
                return Some(child);
            }
        }
        None
    }

    /// The field of an entry a keyed lookup compares, read without counting as reaching the
    /// entry: a lookup reads every entry's key to find one, and only the one found is reached -
    /// see `resolver::note_reached`.
    pub(super) fn key_of<'n>(entry: &'n OverseerNode, key: &str) -> Option<&'n OverseerNode> {
        Self::accessible_child(entry, key)
    }
}
