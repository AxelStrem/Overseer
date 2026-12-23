use crate::marks;
use crate::formula_evaluator::{BoundValue, EvaluationContext, FormulaEvaluator};
use crate::resolver;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use chrono::{Local, TimeDelta, Utc};

// Debug logging macro for actions
macro_rules! debug_actions {
    ($($arg:tt)*) => {
    #[cfg(feature = "debug-resolver")]
        println!($($arg)*);
    };
}

mod entries;
mod entry_calls;
mod finding;
mod mounts;
mod order;
mod overrides;
mod pressing;
mod report;
mod style;
mod typed_text;
#[cfg(test)]
mod unit_tests;
mod values;

pub use crate::marks::MOUNT_FILE;
pub use crate::marks::MOUNT_STAMP;
pub use crate::marks::MOUNT_WITHIN;
pub use crate::marks::MOUNT_PATH;

pub use entries::WhereItGoes;
pub use mounts::{
    MountWrite, let_go_of_idle_mounts, mount_stamp, mounted_held, mounts_held, mounts_held_in,
    mounts_written,
};
pub use pressing::{
    HeldStart, copy_of_the_start, holding_the_start, holds_a_start, restart_from, PRESS_DEPTH_LIMIT,
};
pub use report::{
    Call, Changed, FoldHow, Following, FollowingGuard, ReportingEnds, Shape, follow_against,
    reporting_ends_here, start_reporting, start_reporting_and_settling, take_emptied, take_report,
    wrote_the_document, OPERATIONS,
};
pub use typed_text::{TypedText, hold_typed_text, let_go_of_typed_text, put_typed_text};
pub use values::is_secret_box;
pub(crate) use mounts::split_mount_source;
pub(crate) use report::{
    keep_following, note_acted, note_shape_unknown, report_so_far, shapes_seen_to, stop_following,
    viewers_so_far,
};
pub(crate) use values::as_text;
use entries::refuse_writing_into_a_given_entry;
use mounts::RESOLVE_AFTER_MOUNT;
use pressing::{
    Binding, Bound, BoundItem, Deeper, PressState, Written, shape_moved, BOUND, PRESSED,
    PRESS_DEPTH, PRESS_RERUN_LIMIT, RESTART, SHAPE_MOVES, WHAT_A_NODE_IS_MADE_FROM,
};
use report::{
    caller_will_settle_it, note_call, note_field, note_fold, note_narrow, note_start_editing,
    note_structural, plain, REPORT,
};
use typed_text::ToPress;
use values::is_the_viewers;

pub struct ActionExecutor;

impl ActionExecutor {
    // Convert an OverseerValue into a boolean using common truthiness rules
    fn to_bool(v: &OverseerValue) -> bool {
        match v {
            OverseerValue::Boolean(b) => *b,
            OverseerValue::String(s) => s.eq_ignore_ascii_case("true") || s == "1",
            OverseerValue::Integer(i) => *i != 0,
            OverseerValue::Float(f) => *f != 0.0,
            OverseerValue::Date(_) | OverseerValue::Timestamp(_) => true,
            _ => false,
        }
    }

    /// The address of the node at `indices`, as a report names it.
    pub fn address_of(nodes: &[OverseerNode], indices: &[usize]) -> String {
        Self::build_disambiguated_path(nodes, indices).join("/")
    }

    /// The path of names to the node at `indices`, the way every other path is named: a wrapper
    /// is no step, at the top as anywhere, and a repeated name is numbered among everything its
    /// level holds with the wrappers looked through - see `addressing::Level`. This is what a
    /// write reports it changed and what an action's formulas are worked out against, so it has
    /// to say what the dependency graph and the resolver say, or an edit reaches nothing that
    /// reads it.
    fn build_disambiguated_path(nodes: &[OverseerNode], indices: &[usize]) -> Vec<String> {
        // Indices past the end stop the path there, as they always have.
        let mut level: &[OverseerNode] = nodes;
        let mut valid = 0;
        for idx in indices {
            let Some(node) = level.get(*idx) else { break };
            level = &node.children;
            valid += 1;
        }
        crate::addressing::path_at(nodes, &indices[..valid])
    }
    fn opposite_layout(layout: &str) -> String {
        match layout {
            "horizontal" => "vertical".to_string(),
            _ => "horizontal".to_string(), // default opposite of vertical
        }
    }
    /// Execute an on <eventName> block under the node at node_path, mutating the document.
    /// Transaction: apply actions in order, then run resolve_document once.
    /// Whether an action can add, remove or move nodes, as opposed to only writing values.
    fn action_changes_structure(action_type: &str) -> bool {
        matches!(
            action_type,
            "append"
                | "prepend"
                | "remove"
                | "clear"
                | "clear_list"
                | "move"
                | "sort"
                | "ensure_in_list"
                | "set_in_list"
                | "load"
                | "unload"
                | "load_mount"
                | "unload_mount"
                | "if"
                | "each"
                | "press"
        )
    }

    /// Run the actions an event names on a node.
    ///
    /// An action can reach an entry a list's window leaves unworked - a button writing to an old
    /// day, or reading one - and finds it as it was written, without the fields its template
    /// gives. Such a press is run again from where it started, with the document worked out
    /// holding what it reached - see `resolver::note_reached`. Only a document with such entries
    /// pays for keeping where it started.
    pub fn execute_event(
        nodes: &mut Vec<OverseerNode>,
        node_path: &[String],
        event_name: &str,
    ) -> Result<(), OverseerError> {
        let way_back = RESTART.with(|r| r.borrow_mut().take());
        if !resolver::leaves_anything_unworked(nodes) {
            return Self::execute_event_once(nodes, node_path, event_name);
        }
        let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
        // Kept only when the caller has no way back of its own - see `restart_from`.
        let before = match way_back {
            Some(way_back) => Err(way_back),
            None => {
                resolver::note_whole_walk();
                Ok(nodes.clone())
            }
        };
        let reported = REPORT.with(|r| r.borrow().clone());
        let reaching = resolver::Reaching::start();
        let mut outcome = resolver::reads_reach(|| Self::execute_event_once(nodes, node_path, event_name));
        let mut reached = reaching.take_new();
        let mut before = before;
        let mut held: Vec<(String, String)> = Vec::new();
        // Run again with what it reached worked out, until a run reaches nothing new. A run that
        // stops at the first entry it could not read reaches no further, so one that goes through
        // two such entries in turn - reading one, then writing another - takes a run for each.
        for _ in 0..PRESS_RERUN_LIMIT {
            if reached.is_empty() {
                break;
            }
            held.append(&mut reached);
            let start = match before {
                Ok(start) => start,
                Err(way_back) => way_back().ok_or_else(|| {
                    OverseerError::ValidationError("the press could not be run again from where it started".to_string())
                })?,
            };
            // Kept for a further run, which is rare: most presses reach all they need at once.
            before = Ok(start.clone());
            *nodes = start;
            // After the way back, which can write as the caller did before pressing: what the press
            // has reported so far is what it had when it began.
            REPORT.with(|r| *r.borrow_mut() = reported.clone());
            {
                let _held = resolver::holding(held.clone());
                resolver::resolve_document(nodes);
            }
            // Entries came into the document that nothing held for it knows about, so whoever
            // settles it afterwards has to work it out whole.
            note_structural();
            outcome = resolver::reads_reach(|| Self::execute_event_once(nodes, node_path, event_name));
            reached = reaching.take_new();
        }
        outcome
    }

    fn execute_event_once(
        nodes: &mut Vec<OverseerNode>,
        node_path: &[String],
        event_name: &str,
    ) -> Result<(), OverseerError> {
        // One reading of the clock for every action in the press and whatever it works out -
        // see `FormulaEvaluator::pin_the_clock`.
        let _clock = crate::formula_evaluator::FormulaEvaluator::pin_the_clock();
        // What an action of the press takes away of the entry its button is in is kept until the
        // press is over - see `keep_if_pressed`.
        let _press = crate::formula_evaluator::FormulaEvaluator::press_scope();
        debug_actions!(
            "[ACTIONS] execute_event at {:?} on '{}'",
            node_path,
            event_name
        );
        // 1) Locate the owning node by path
        let owner_indices = match Self::owner_indices_by_path(nodes, node_path) {
            Some(res) => res,
            None => {
                #[cfg(feature = "debug-resolver")]
                eprintln!("[ACTIONS] Owner node not found at path {:?}", node_path);
                return Err(OverseerError::ValidationError(format!(
                    "Owner node not found at path {:?}",
                    node_path
                )));
            }
        };

        let owner = Self::node_by_indices(nodes, &owner_indices).ok_or_else(|| {
            OverseerError::ValidationError(format!("Owner node not found at path {:?}", node_path))
        })?;
        // Build an internal, disambiguated path for evaluation contexts. Read from the document
        // itself: a copy of the whole of it, made only to read a path, was a fifth of what a press
        // on tasks.os cost once it no longer worked the document out again.
        let owner_eval_path = Self::build_disambiguated_path(nodes, &owner_indices);
        let _press_state = PressState::begin();
        // What was pressed by hand counts as pressed: a flood that comes back round to it stops.
        if event_name == "click" || event_name == "hold" || event_name == "dblclick" {
            PRESSED.with(|p| p.borrow_mut().insert(owner_eval_path.join("/")));
        }

        // 2) Find matching on block(s)
        #[cfg(feature = "debug-resolver")]
        eprintln!(
            "[ACTIONS] Owner: {} (type={}) children: {:?}",
            owner.name,
            owner.node_type,
            owner
                .children
                .iter()
                .map(|c| format!("{}/{}", c.node_type, c.name))
                .collect::<Vec<_>>()
        );
        // Default mount behavior: if a mount receives 'load'/'unload' and has no explicit on-block,
        // perform the corresponding action implicitly.
        // The handlers for this event, copied out of the owner because their actions write the
        // document the owner is in.
        let handlers: Vec<OverseerNode> = owner
            .children
            .iter()
            .filter(|c| c.node_type == "on" && c.name == event_name)
            .cloned()
            .collect();
        if owner.node_type == "mount"
            && (event_name == "load" || event_name == "unload")
            && handlers.is_empty()
        {
            // Loading or unloading changes what the document holds, whether or not anything
            // written says so - and its shape.
            note_structural();
            match event_name {
                "load" => {
                    // Perform load
                    Self::perform_load_mount_on_owner(
                        nodes,
                        &owner_indices,
                        &owner_eval_path,
                    )?;
                    if RESOLVE_AFTER_MOUNT.with(|flag| flag.get()) {
                        resolver::resolve_document(nodes);
                    }
                    return Ok(());
                }
                "unload" => {
                    Self::perform_unload_mount_on_owner(nodes, &owner_indices)?;
                    resolver::resolve_document(nodes);
                    return Ok(());
                }
                _ => {}
            }
        }
        // Whether anything has been written since the last resolve.
        let mut pending_changes = false;
        for child in handlers {
            // Execute each action child in order
            let in_order = child.children;
            let last = in_order.len().saturating_sub(1);
            for (at, action) in in_order.into_iter().enumerate() {
                #[cfg(feature = "debug-resolver")]
                eprintln!(
                    "[ACTIONS] Action node: type='{}' name='{}' params={:?}",
                    action.node_type, action.name, action.parameters
                );
                Self::execute_action(nodes, &owner_indices, &owner_eval_path, &action)?;
                // Re-resolve between actions only when the tree's shape may have moved,
                // and only when there is a later action to traverse it.
                //
                // A full resolve is expensive - templates, formulas, chart series, sort
                // keys, over every node - and running one after each action meant a
                // six-action button paid for seven of them. Actions that only write a
                // value cannot add or remove nodes, so template instantiation cannot
                // change and the final resolve below already recomputes everything that
                // depends on the values written. Structural actions genuinely do change
                // the tree that later actions traverse, so those resolve in place.
                //
                // Between actions, though - not after the last one. The Add buttons on a
                // day hold a single `append` each, so resolving in place settled a tree
                // nothing was going to read before the caller settled it again: two full
                // resolves of the document for one press, and on the food tracker that was
                // 800 ms of the 1,600 a logged meal cost. A structural action at the end
                // leaves the change pending like any other, and the resolve below or the
                // caller answers for it.
                //
                // And in place means what the change reaches, where the graph can follow it:
                // `done` on a task appends to the history and then removes the task, and the
                // resolve between the two was a third of the press.
                if Self::action_changes_structure(&action.node_type) && at < last {
                    Self::settle_for_what_comes_next(nodes);
                    pending_changes = false;
                } else {
                    pending_changes = true;
                }
            }
        }

        // Final resolve so computed values reflect the end-of-event state, avoiding a
        // one-step lag for formulas that depend on several actions in a block. Skipped when
        // the last action was structural and already resolved with nothing written since -
        // resolving twice over an unchanged document produces the same answer twice.
        if pending_changes && !caller_will_settle_it() {
            resolver::resolve_document(nodes);
        }

        // Note: do not run timers here; scheduling handles timer firing.
        Ok(())
    }

    /// Run a block of actions in order, as an `if`, an `each` round or a pressed node's handler.
    ///
    /// Settled between them by the rule the press itself follows - see `execute_event`: in place
    /// when the shape moved and another action is still to read it, and otherwise left to
    /// whatever settles the press. It used to work the whole document out after every one of
    /// them, and the tag form's one append paid that before the press was settled anyway.
    fn run_actions(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        actions: &[OverseerNode],
    ) -> Result<(), OverseerError> {
        let last = actions.len().saturating_sub(1);
        for (at, child) in actions.iter().enumerate() {
            Self::execute_action(nodes, owner_indices, owner_path, child)?;
            if Self::action_changes_structure(&child.node_type) {
                // What an `if`, `each` or `press` ran has said so already, action by action.
                if !matches!(child.node_type.as_str(), "if" | "each" | "press") {
                    shape_moved();
                }
                if at < last {
                    Self::settle_for_what_comes_next(nodes);
                }
            }
        }
        Ok(())
    }

    /// What an action's formulas are worked out in: the node the action belongs to, with every
    /// name the `each` blocks around it give.
    fn action_context<'a>(owner_path: &[String], nodes: &'a [OverseerNode]) -> EvaluationContext<'a> {
        let mut ctx = EvaluationContext::new(owner_path.to_vec(), nodes);
        Self::add_bindings(&mut ctx, nodes);
        ctx
    }

    /// An action's formula, worked out with the document it reads known to it - see
    /// `FormulaEvaluator::reading`.
    fn evaluate(formula: &str, ctx: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        FormulaEvaluator::reading(ctx.document_root, || FormulaEvaluator::evaluate_formula(formula, ctx))
    }

    fn add_bindings<'a>(ctx: &mut EvaluationContext<'a>, nodes: &'a [OverseerNode]) {
        let bound = BOUND.with(|b| b.borrow().clone());
        for Bound { name, item } in bound {
            let value = match item {
                BoundItem::Node { address, indices, seen_at } => {
                    match Self::found_again(nodes, address.as_deref(), &indices, seen_at)
                        .and_then(|at| Self::node_by_indices(nodes, &at))
                    {
                        Some(node) => BoundValue::Node(node, None),
                        None => continue,
                    }
                }
                BoundItem::Value(v) => BoundValue::Value(v),
            };
            ctx.var_bindings.insert(name, value);
        }
    }

    /// Where a bound node is now: where it was, unless the shape has moved since, and then
    /// wherever its address leads - or nowhere, once it has been taken away.
    fn found_again(
        nodes: &[OverseerNode],
        address: Option<&str>,
        indices: &[usize],
        seen_at: u64,
    ) -> Option<Vec<usize>> {
        if SHAPE_MOVES.with(|m| m.get()) == seen_at {
            return Some(indices.to_vec());
        }
        match address {
            Some(address) => crate::delta::indices_of(nodes, address),
            None => Self::node_by_indices(nodes, indices).map(|_| indices.to_vec()),
        }
    }

    /// The node a name an `each` gave stands for, when the first step of a path is that name.
    fn bound_node(nodes: &[OverseerNode], name: &str) -> Option<Vec<usize>> {
        let bound = BOUND.with(|b| b.borrow().iter().rev().find(|b| b.name == name).cloned())?;
        match bound.item {
            BoundItem::Node { address, indices, seen_at } => {
                Self::found_again(nodes, address.as_deref(), &indices, seen_at)
            }
            BoundItem::Value(_) => None,
        }
    }

    /// The items an `each` goes through, worked out once, each node held by where it is.
    fn items_to_go_through(
        nodes: &[OverseerNode],
        owner_path: &[String],
        formula: &str,
    ) -> Result<Vec<BoundItem>, OverseerError> {
        use crate::formula_evaluator::ListItem;
        use std::collections::{HashMap, HashSet};
        let ctx = Self::action_context(owner_path, nodes);
        let listed = FormulaEvaluator::reading(nodes, || FormulaEvaluator::evaluate_items(formula, &ctx))?;
        // Found by identity: the formula hands back the document's own nodes, and a name can be
        // shared by entries of a list without a key.
        let wanted: HashSet<usize> = listed
            .iter()
            .filter_map(|item| match item {
                ListItem::Node(n) => Some(*n as *const OverseerNode as usize),
                ListItem::Value(_) => None,
            })
            .collect();
        fn walk(
            nodes: &[OverseerNode],
            path: &mut Vec<usize>,
            wanted: &HashSet<usize>,
            found: &mut HashMap<usize, Vec<usize>>,
        ) {
            for (i, node) in nodes.iter().enumerate() {
                path.push(i);
                let at = node as *const OverseerNode as usize;
                if wanted.contains(&at) {
                    found.insert(at, path.clone());
                }
                walk(&node.children, path, wanted, found);
                path.pop();
            }
        }
        let mut found: HashMap<usize, Vec<usize>> = HashMap::new();
        if !wanted.is_empty() {
            walk(nodes, &mut Vec::new(), &wanted, &mut found);
        }
        let places: Vec<Vec<usize>> = found.values().cloned().collect();
        let addresses = crate::delta::addresses_at(nodes, &places);
        let now = SHAPE_MOVES.with(|m| m.get());
        listed
            .into_iter()
            .map(|item| match item {
                ListItem::Node(n) => {
                    let indices = found.get(&(n as *const OverseerNode as usize)).cloned().ok_or_else(|| {
                        OverseerError::ValidationError(format!(
                            "$({}) gave something this document does not hold",
                            formula
                        ))
                    })?;
                    Ok(BoundItem::Node { address: addresses.get(&indices).cloned(), indices, seen_at: now })
                }
                ListItem::Value(v) => Ok(BoundItem::Value(v)),
            })
            .collect()
    }

    /// Settle what the actions so far changed, for the ones still to come to read.
    ///
    /// Followed through the graph when the caller holds the document its graph was recorded
    /// against and will settle the rest itself - see `app_api::settle_so_far`. Worked out whole
    /// otherwise, which is what always happened here.
    pub(crate) fn settle_for_what_comes_next(nodes: &mut Vec<OverseerNode>) {
        if caller_will_settle_it() && crate::app_api::settle_so_far(nodes) {
            return;
        }
        resolver::resolve_document(nodes);
    }

    /// Run one action.
    ///
    /// The actions that hold others - `if`, `each`, `press` - are run from here, and every other
    /// one from `execute_leaf_action`, which is kept out of line. A press that presses another
    /// nests through this function once per press, and a flood across a board nests hundreds
    /// deep: with every action's locals in one frame each level cost nearly five kilobytes, and a
    /// press four hundred deep ran out of the two megabytes a server's request thread has.
    fn execute_action(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        debug_actions!(
            "[ACTIONS] Executing action {} with params {:?}",
            action.node_type,
            action.parameters
        );
        // Once an action before this one took away the entry the button is in, the button is read
        // where the press keeps it - see `keep_if_pressed`.
        let kept_at = FormulaEvaluator::pressed_address(owner_path);
        let owner_path: &[String] = kept_at.as_deref().unwrap_or(owner_path);
        // Everything but these may change the document. An `if`, an `each` and a `press` say so
        // through whatever they run, and opening a field changes nothing until somebody types.
        if !matches!(
            action.node_type.as_str(),
            "if" | "each" | "press" | "refuse" | "start_editing" | "fold" | "unfold" | "toggle_fold"
                | "narrow" | "call"
        ) {
            note_acted();
        }
        match action.node_type.as_str() {
            "if" => Self::run_if(nodes, owner_indices, owner_path, action),
            "each" => Self::run_each(nodes, owner_indices, owner_path, action),
            "press" => Self::run_press(nodes, owner_path, action),
            _ => Self::execute_leaf_action(nodes, owner_indices, owner_path, action),
        }
    }

    /// if (cond) { ... } - the actions inside, when the condition holds.
    fn run_if(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        // Read where it is - see the key of `remove`.
        let holds = Self::condition_holds(nodes, owner_path, action)?;
        if holds {
            Self::run_actions(nodes, owner_indices, owner_path, &action.children)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn condition_holds(
        nodes: &[OverseerNode],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<bool, OverseerError> {
        let cond_val = match action.parameters.get("cond") {
            Some(v) => Self::evaluate_in_context(v, owner_path, nodes)?,
            None => OverseerValue::Boolean(false),
        };
        Ok(Self::to_bool(&cond_val))
    }

    /// each (in=$(list), as="c") { ... } - the block once for each item of the list, in order,
    /// with `c` naming the item in its formulas and as the first step of its paths.
    ///
    /// The list is worked out once, before the first round, so a round that adds to it or
    /// reorders it does not change what is gone through. An entry a round before took away is
    /// passed over: it is found again by its address, which a keyed list keeps.
    fn run_each(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        let (name, items) = Self::each_items(nodes, owner_path, action)?;
        for item in items {
            let Some(item) = Self::still_there(nodes, item) else { continue };
            let _bound = Binding::bind(Bound { name: name.clone(), item });
            Self::run_actions(nodes, owner_indices, owner_path, &action.children)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn each_items(
        nodes: &[OverseerNode],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(String, Vec<BoundItem>), OverseerError> {
        let name = match action.parameters.get("as") {
            Some(OverseerValue::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            None => "item".to_string(),
            Some(_) => {
                return Err(OverseerError::ValidationError(
                    "each.as must name the item, as=\"c\"".to_string(),
                ))
            }
        };
        let formula = match action.parameters.get("in") {
            Some(OverseerValue::Formula(f)) => f.clone(),
            _ => {
                return Err(OverseerError::ValidationError(
                    "each needs the list to go through, in=$(...)".to_string(),
                ))
            }
        };
        Ok((name, Self::items_to_go_through(nodes, owner_path, &formula)?))
    }

    /// The item as it is now, or nothing once a round before took it away.
    #[inline(never)]
    fn still_there(nodes: &[OverseerNode], item: BoundItem) -> Option<BoundItem> {
        match item {
            BoundItem::Node { address, indices, seen_at } => {
                let indices = Self::found_again(nodes, address.as_deref(), &indices, seen_at)?;
                Some(BoundItem::Node { address, indices, seen_at: SHAPE_MOVES.with(|m| m.get()) })
            }
            value => Some(value),
        }
    }

    /// press (path) - runs that node's `on click` as part of this press: one change, and one undo
    /// takes it all back. A node already pressed in this press is passed over, which ends a press
    /// that comes back round to itself and keeps a flood to one press per node; past
    /// `PRESS_DEPTH_LIMIT` presses deep the press fails.
    fn run_press(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        let Some((indices, pressed_path, block)) = Self::what_to_press(nodes, owner_path, action)? else {
            return Ok(());
        };
        let _deeper = Deeper::enter();
        Self::run_actions(nodes, &indices, &pressed_path, &block.children)
    }

    /// The node a `press` names, where it is and its `on click` - or nothing, when it has been
    /// pressed already in this press.
    #[inline(never)]
    fn what_to_press(
        nodes: &Vec<OverseerNode>,
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<Option<ToPress>, OverseerError> {
        let target = Self::require_string(&action.parameters, "path")?;
        let indices = Self::target_at(nodes, owner_path, &target)?;
        let block = Self::node_by_indices(nodes, &indices)
            .and_then(|node| node.children.iter().find(|c| c.node_type == "on" && c.name == "click").cloned())
            .ok_or_else(|| OverseerError::ValidationError(format!("{} has no on click to press", target)))?;
        let pressed_path = Self::build_disambiguated_path(nodes, &indices);
        let first_time = PRESSED.with(|p| p.borrow_mut().insert(pressed_path.join("/")));
        if !first_time {
            return Ok(None);
        }
        if PRESS_DEPTH.with(|d| d.get()) >= PRESS_DEPTH_LIMIT {
            return Err(OverseerError::ValidationError(format!(
                "a press pressed more than {} nodes deep, at {}",
                PRESS_DEPTH_LIMIT, target
            )));
        }
        Ok(Some((indices, pressed_path, Box::new(block))))
    }

    /// Every action that holds no others - see `execute_action`. Each action's work is a function
    /// of its own below; this only says which.
    #[inline(never)]
    fn execute_leaf_action(
        nodes: &mut Vec<OverseerNode>,
        owner_indices: &[usize],
        owner_path: &[String],
        action: &OverseerNode,
    ) -> Result<(), OverseerError> {
        Self::make_days_named(nodes, owner_path, action);
        let path = || Self::require_string(&action.parameters, "path");
        match action.node_type.as_str() {
            "start_editing" => Self::run_start_editing(nodes, owner_path, action),
            "fold" | "unfold" | "toggle_fold" => Self::run_fold(nodes, owner_path, action),
            "narrow" => Self::run_narrow(nodes, owner_path, action),
            "call" => Self::run_call(nodes, owner_path, action),
            "refuse" => Self::run_refuse(nodes, owner_path, action),
            "load_mount" => {
                // What a mount brings in is part of the document's shape.
                note_structural();
                Self::execute_load_mount(nodes, owner_indices, owner_path, action)
            }
            "unload_mount" => {
                note_structural();
                Self::execute_unload_mount(nodes, owner_indices, owner_path, action)
            }
            "set" => Self::run_set(nodes, owner_path, action),
            "inc" => {
                let by = Self::step_of(nodes, owner_path, action, "inc")?;
                Self::inc_value(nodes, owner_path, &path()?, by)
            }
            "dec" => {
                let by = Self::step_of(nodes, owner_path, action, "dec")?;
                Self::inc_value(nodes, owner_path, &path()?, -by)
            }
            "toggle" => Self::toggle_value(nodes, owner_path, &path()?),
            "clear" => Self::clear_value(nodes, owner_path, &path()?),
            "clear_list" => Self::run_clear_list(nodes, owner_path, action),
            "set_now" => Self::set_value(nodes, owner_path, &path()?, Self::today_on(action)),
            // A trailing `.param` on the path sets that parameter, as `set_value` reads it.
            "set_now_ts" => Self::set_value(nodes, owner_path, &path()?, Self::now_with_offset(action)?),
            "ensure_in_list" => Self::run_ensure_in_list(nodes, owner_path, action),
            "remove_from_list" | "remove" => Self::run_remove(nodes, owner_path, action),
            "set_in_list" => Self::run_set_in_list(nodes, owner_path, action),
            "append" | "prepend" => Self::run_put(nodes, owner_path, action),
            "move" => Self::run_move(nodes, owner_path, action),
            "sort" => Self::run_sort(nodes, owner_path, action),
            // A misspelt `sett` would otherwise be a button that does nothing, and says nothing.
            other => Err(OverseerError::ValidationError(format!("no action called {}", other))),
        }
    }

    /// The address the page knows the node at `indices` by, for the actions that only ask the
    /// page to do something to it.
    fn shown_address(nodes: &[OverseerNode], indices: &[usize], target: &str) -> Result<String, OverseerError> {
        crate::delta::address_at(nodes, indices)
            .ok_or_else(|| OverseerError::ValidationError(format!("{} names nothing that can be shown", target)))
    }

    /// start_editing (path) - opens a field for editing, as though it had been double-tapped.
    ///
    /// For the field that is not there to tap: a comment that takes no room until it has
    /// something to say is hidden while it is empty, so a button beside it opens it. The page
    /// does the opening; this finds the field by the same rules as every other action's path,
    /// so `../comment` means here what it means to `set`, and names it in the answer. Nothing is
    /// written, and a field that is not there is refused like any other target.
    fn run_start_editing(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let target = Self::require_string(&action.parameters, "path")?;
        let indices = Self::target_at(nodes, owner_path, &target)?;
        note_start_editing(Self::shown_address(nodes, &indices, &target)?);
        Ok(())
    }

    /// fold, unfold, toggle_fold (path) - folds a div away, brings it back, or turns it over -
    /// see `foldable`.
    ///
    /// Found the way `start_editing` finds its field, and for the same reason left to the page:
    /// what is folded is how somebody is looking at the document, not something the document
    /// says, so nothing is written and nothing is worked out again. Only a div that says it can
    /// fold is a target; anything else is refused, so a mistyped path says so rather than doing
    /// nothing.
    fn run_fold(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let target = Self::require_string(&action.parameters, "path")?;
        let indices = Self::target_at(nodes, owner_path, &target)?;
        let foldable = Self::node_by_indices(nodes, &indices).is_some_and(|node| {
            node.node_type == "div" && node.parameters.get("foldable").is_some_and(Self::to_bool)
        });
        if !foldable {
            return Err(OverseerError::ValidationError(format!("{} is not a div that can fold", target)));
        }
        let address = Self::shown_address(nodes, &indices, &target)?;
        let how = match action.node_type.as_str() {
            "fold" => FoldHow::Fold,
            "unfold" => FoldHow::Unfold,
            _ => FoldHow::Toggle,
        };
        note_fold(address, how);
        Ok(())
    }

    /// narrow (path, value) - puts a value in a textbox that narrows a list - see "Narrowing a
    /// list". What such a box holds is a view, so like a fold this writes nothing and is the
    /// page's to do; the page empties the box instead when it holds that value already, which
    /// only it knows. Anything but such a box is refused, so a mistyped path says so.
    fn run_narrow(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let target = Self::require_string(&action.parameters, "path")?;
        let indices = Self::target_at(nodes, owner_path, &target)?;
        let narrows = Self::node_by_indices(nodes, &indices).is_some_and(|node| {
            node.kind() == "textbox" && node.parameters.contains_key("narrows")
        });
        if !narrows {
            return Err(OverseerError::ValidationError(format!("{} is not a box that narrows a list", target)));
        }
        let address = Self::shown_address(nodes, &indices, &target)?;
        let value = match action.parameters.get("value") {
            Some(OverseerValue::Formula(expr)) => {
                let ctx = Self::action_context(owner_path, nodes);
                Self::evaluate(expr, &ctx)?
            }
            Some(value) => value.clone(),
            None => OverseerValue::String(String::new()),
        };
        note_narrow(address, as_text(&value).unwrap_or_default());
        Ok(())
    }

    /// call (name, into?) { - argument = value } - asks whoever shows the document for one
    /// operation: `call (name="open") { - path = "tasks.os" }`. Opening a document, signing out,
    /// changing a password are the host's to do, never the document's, so like a fold the action
    /// only names the operation and the page runs it once the press is answered - nothing is
    /// written and nothing joins the undo. The host checks each request as it would one made by
    /// hand, so a document can ask for nothing its viewer could not already do.
    ///
    /// The arguments are worked out here, where the press is, so a formula reads the document as
    /// the actions before it left it. `into=` names a guarded field for the answer - a sentence,
    /// a key, a link - which belongs to whoever asked, never to the document.
    fn run_call(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let name = Self::require_string(&action.parameters, "name")?;
        if !OPERATIONS.contains(&name.as_str()) {
            return Err(OverseerError::ValidationError(format!("call: no operation \"{}\"", name)));
        }
        let mut args = std::collections::BTreeMap::new();
        for arg in &action.children {
            let Some(value) = arg.parameters.get("value") else { continue };
            // A secret textbox is passed by naming it, `- current = <../current>`: the page reads
            // what is typed into it and hands that to the operation itself, so a password never
            // reaches the server. The answer says which box.
            if let OverseerValue::Template(target) = value {
                let address = Self::secret_box_at(nodes, owner_path, target)?;
                args.insert(arg.name.to_string(), serde_json::json!({ "secret": address }));
                continue;
            }
            let value = Self::evaluate_in_context(value, owner_path, nodes)?;
            args.insert(arg.name.to_string(), plain(&value));
        }
        let into = match action.parameters.get("into") {
            None => None,
            Some(_) => {
                let target = Self::require_string(&action.parameters, "into")?;
                let indices = Self::target_at(nodes, owner_path, &target)?;
                if !is_the_viewers(nodes, &indices) {
                    return Err(OverseerError::ValidationError(format!(
                        "call: {} is not a guarded field, and what an operation answers is the viewer's",
                        target
                    )));
                }
                Some(Self::shown_address(nodes, &indices, &target)?)
            }
        };
        note_call(Call { name, args, into });
        Ok(())
    }

    /// refuse = sentence - says no to the press, with a sentence for whoever pressed: `refuse =
    /// "this id is taken, say another"`, usually inside an `if`. Nothing the press did is
    /// written, the actions before it included, since a press that fails is refused whole; the
    /// page shows the sentence beside what was pressed, and the bot is told it.
    fn run_refuse(nodes: &mut [OverseerNode], owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let said = match action.parameters.get("value") {
            Some(v) => FormulaEvaluator::value_to_string(&Self::evaluate_in_context(v, owner_path, nodes)?),
            None => String::new(),
        };
        let said = if said.trim().is_empty() { "refused".to_string() } else { said };
        Err(OverseerError::Refused(said))
    }

    /// set (path, value, mode?) - writes a value, or with `from-list=` or `from-path=` copies a
    /// whole node over the one the path names (see `set_from`).
    fn run_set(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let target = Self::require_string(&action.parameters, "path")?;
        // Copying a whole node in only applies when the path names a node, not `node.param`.
        let (_, explicit_param, _) = Self::split_path_and_param(&target);
        if explicit_param.is_none()
            && (crate::spellings::param(&action.parameters, "from-list", &["fromList"]).is_some()
                || crate::spellings::param(&action.parameters, "from-path", &["fromPath"]).is_some())
        {
            return Self::set_from(nodes, owner_path, action, &target);
        }
        // Optional mode: "value" (default) evaluates and writes the result; "formula" copies raw formula
        // Any other word refuses: a misspelt `formla` quietly writing the value instead
        // is a button that does something else than it says.
        let mode = match action.parameters.get("mode") {
            None => "value".to_string(),
            Some(OverseerValue::String(s))
                if s.eq_ignore_ascii_case("value") || s.eq_ignore_ascii_case("formula") =>
            {
                s.to_lowercase()
            }
            Some(other) => {
                let word = match other {
                    OverseerValue::String(s) => s.clone(),
                    other => format!("{:?}", other),
                };
                return Err(OverseerError::ValidationError(format!(
                    "set.mode must be value or formula, not {}",
                    word
                )))
            }
        };
        let value = if mode == "formula" {
            // Copy raw value exactly as provided
            Self::require_value(&action.parameters, "value")?
        } else {
            // Always evaluate a Formula now in the owner's context to avoid stale _computed_value
            if let Some(OverseerValue::Formula(expr)) = action.parameters.get("value") {
                // Read where it is: nothing is written while it is worked out, and a copy
                // of the whole document to read one value from was over twenty
                // milliseconds - `done` on a task paid it for the key of its `remove`.
                let ctx = Self::action_context(owner_path, nodes);
                Self::evaluate(expr, &ctx)?
            } else if let Some(v) = action.parameters.get("value") {
                v.clone()
            } else if let Some(v) = Self::get_effective(&action.parameters, "value") {
                // Fallback to any precomputed value if present
                v.clone()
            } else {
                return Err(OverseerError::ValidationError(
                    "Missing parameter 'value'".to_string(),
                ));
            }
        };
        Self::set_value(nodes, owner_path, &target, value)
    }

    /// set (path, from-list, key-field, key-value) or set (path, from-path) - copies a whole
    /// node over the one at `target`: the entry of a list holding a key, or the node at a path.
    fn set_from(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        action: &OverseerNode,
        target: &str,
    ) -> Result<(), OverseerError> {
        // Whole nodes copied in: a change of shape, not of a value.
        note_structural();
        let target_indices = Self::target_at(nodes, owner_path, target)?;
        refuse_writing_into_a_given_entry(nodes, &target_indices)?;
        let mut source_node = if let Some(from_list) =
            crate::spellings::param(&action.parameters, "from-list", &["fromList"])
        {
            let list_path = match Self::evaluate_in_context(from_list, owner_path, nodes)? {
                OverseerValue::String(s) => s,
                other => {
                    return Err(OverseerError::ValidationError(format!(
                        "from-list must evaluate to string path, got {:?}",
                        other
                    )))
                }
            };
            let key_field = match crate::spellings::param(&action.parameters, "key-field", &["keyField"]) {
                Some(OverseerValue::String(s)) => s.clone(),
                _ => return Err(OverseerError::ValidationError("Missing key-field".to_string())),
            };
            let key_value = crate::spellings::param(&action.parameters, "key-value", &["keyValue"])
                .ok_or_else(|| OverseerError::ValidationError("Missing key-value".to_string()))?;
            let key_value = Self::evaluate_in_context(key_value, owner_path, nodes)?;
            let list_indices = Self::list_at(nodes, owner_path, &list_path, "set(from-list)")?;
            let list_node = Self::get_node_ref_by_indices(nodes, &list_indices)
                .ok_or_else(|| Self::not_found("List", &list_path))?;
            // The first entry holding key-value in key-field.
            list_node
                .children
                .iter()
                .find(|it| {
                    Self::get_field_value(it, &key_field)
                        .is_some_and(|v| Self::value_equals_with_key_precision(list_node, v, &key_value))
                })
                .cloned()
        } else if let Some(from_path) = crate::spellings::param(&action.parameters, "from-path", &["fromPath"]) {
            let from_path = match Self::evaluate_in_context(from_path, owner_path, nodes)? {
                OverseerValue::String(s) => s,
                other => {
                    return Err(OverseerError::ValidationError(format!(
                        "from-path must evaluate to string path, got {:?}",
                        other
                    )))
                }
            };
            let (src_indices, _) = Self::found_at(nodes, owner_path, &from_path, "Source not found")?;
            Self::get_node_ref_by_indices(nodes, &src_indices).cloned()
        } else {
            None
        }
        .ok_or_else(|| OverseerError::ValidationError("Source item not found for set(from*)".to_string()))?;

        if let Some((at, list)) = target_indices.split_last() {
            if let Some(list_node) = Self::get_node_ref_by_indices(nodes, list).filter(|n| n.node_type == "list") {
                let named = Self::build_disambiguated_path(nodes, list).join("/");
                Self::refuse_a_key_already_held(list_node, &source_node, Some(*at), &named, "change")?;
            }
        }

        // Clear any computed shadows so values recompute in the new context
        Self::clear_computed_recursive(&mut source_node);
        let target_node = Self::get_node_mut_by_indices(nodes, &target_indices)
            .ok_or_else(|| Self::not_found("Target", target))?;
        // Clone parameters and children into the target, preserving target name/type and what it
        // was made from. Which of its children were written comes with the source,
        // `_explicit_overrides` and all.
        let own: Vec<(&str, Option<OverseerValue>)> = WHAT_A_NODE_IS_MADE_FROM
            .iter()
            .map(|k| (*k, target_node.parameters.get(k).cloned()))
            .collect();
        target_node.parameters = source_node.parameters;
        for (k, v) in own {
            match v {
                Some(v) => {
                    target_node.parameters.insert(k.to_string(), v);
                }
                None => {
                    target_node.parameters.remove(k);
                }
            }
        }
        target_node.children = source_node.children;
        // The children came with the source's text; it is not where they are now.
        Self::forget_where_the_template_came_from(target_node);
        // What the source wrote, the copy has written here.
        Self::mark_copied_values_written(target_node);
        Self::record_written(target_node, "value", Written::Holds);
        target_node.authored_dash = true;
        Self::invalidate_source_fingerprints(nodes, &target_indices);
        Self::name_on_the_instance_above(nodes, &target_indices);
        Ok(())
    }

    /// clear_list (list) - empties a list.
    fn run_clear_list(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let target = match crate::spellings::param(&action.parameters, "list", &["path"]) {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => return Err(OverseerError::ValidationError("clear_list.list required".to_string())),
        };
        let indices = Self::list_at(nodes, owner_path, &target, "clear_list")?;
        refuse_writing_into_a_given_entry(nodes, &indices)?;
        // What the template gave is the template's, and stays, as `remove` leaves it.
        let list = Self::get_node_ref_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", &target))?;
        let given = crate::resolver::given_entries(list);
        for at in given..list.children.len() {
            let entry: Vec<usize> = indices.iter().copied().chain([at]).collect();
            Self::keep_if_pressed(nodes, owner_path, &entry);
        }
        let node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", &target))?;
        node.children.truncate(given);
        // Shape, not value - see `note_structural`. Unsaid, what reached the resolver looked like a
        // change to values: the graph was asked about a document whose entries had moved, and the
        // survivors kept names their text no longer gives them.
        note_structural();
        // Mark explicit so serializer persists empty explicit list on template instance
        Self::mark_field_explicit_override(nodes, &indices);
        Ok(())
    }

    /// The day `set_now` writes: today by the local clock, or by UTC with `clock="utc"`.
    fn today_on(action: &OverseerNode) -> OverseerValue {
        let utc = matches!(action.parameters.get("clock"), Some(OverseerValue::String(s)) if s == "utc");
        let now = crate::formula_evaluator::FormulaEvaluator::get_time_override().unwrap_or_else(Utc::now);
        let day = if utc { now.date_naive() } else { chrono::DateTime::<Local>::from(now).date_naive() };
        OverseerValue::Date(day.to_string())
    }

    /// The moment `set_now_ts` writes: now, moved by `offset=` seconds.
    fn now_with_offset(action: &OverseerNode) -> Result<OverseerValue, OverseerError> {
        let offset_secs: i64 = match action.parameters.get("offset").or(action.parameters.get("offsetSeconds")) {
            Some(OverseerValue::Integer(i)) => *i,
            Some(OverseerValue::Float(f)) => *f as i64,
            Some(OverseerValue::String(s)) => s.parse::<i64>().unwrap_or(0),
            _ => 0,
        };
        let base = crate::formula_evaluator::FormulaEvaluator::get_time_override().unwrap_or_else(Utc::now);
        crate::formula_evaluator::FormulaEvaluator::moved(base, TimeDelta::try_seconds(offset_secs))
            .map(|at| OverseerValue::Timestamp(at.to_rfc3339()))
            .ok_or_else(|| OverseerError::ValidationError("set_now_ts: the result is out of range".to_string()))
    }

    /// The `key-field=` a list action names, or nothing for the list's own key.
    fn key_field_of(action: &OverseerNode) -> String {
        match crate::spellings::param(&action.parameters, "key-field", &["keyField"]) {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => String::new(),
        }
    }

    /// The `key-value=` a list action names, a formula worked out where the action is. Read
    /// where it is: nothing is written while it is worked out, and a copy of the whole document
    /// to read one value from was over twenty milliseconds - `done` on a task paid it for the key
    /// of its `remove`.
    fn key_value_of(
        nodes: &[OverseerNode],
        owner_path: &[String],
        action: &OverseerNode,
        doing: &str,
    ) -> Result<OverseerValue, OverseerError> {
        match crate::spellings::param(&action.parameters, "key-value", &["keyValue"]) {
            Some(OverseerValue::Formula(expr)) => {
                let ctx = Self::action_context(owner_path, nodes);
                Self::evaluate(expr, &ctx)
            }
            Some(
                v @ (OverseerValue::String(_)
                | OverseerValue::Integer(_)
                | OverseerValue::Float(_)
                | OverseerValue::Boolean(_)
                | OverseerValue::Date(_)
                | OverseerValue::Timestamp(_)),
            ) => Ok(v.clone()),
            _ => Err(OverseerError::ValidationError(format!("{}.key-value required", doing))),
        }
    }

    /// The template a list action names with `template=`, by its short name.
    fn template_named(action: &OverseerNode) -> Option<String> {
        match action.parameters.get("template") {
            Some(OverseerValue::Template(t)) | Some(OverseerValue::String(t)) => Some(crate::bases::short(t)),
            _ => None,
        }
    }

    /// ensure_in_list (list, key-field?, key-value, template?, position?) - see `ensure_in_list`.
    fn run_ensure_in_list(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let list_path = Self::require_string(&action.parameters, "list")?;
        let key_field = Self::key_field_of(action);
        let key_value = Self::key_value_of(nodes, owner_path, action, "ensure_in_list")?;
        // None named: the list's own, as `append` takes it.
        let template_name = Self::template_named(action).unwrap_or_default();
        let goes = WhereItGoes::from_said(match action.parameters.get("position") {
            Some(OverseerValue::String(s)) => Some(s.as_str()),
            _ => None,
        });
        Self::ensure_in_list(nodes, owner_path, &list_path, &template_name, &key_field, key_value, goes).map(|_| ())
    }

    /// remove (list, key-field?, key-value) - see `remove_from_list` - or remove (path) - see
    /// `remove_at`.
    fn run_remove(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let names_a_key = ["list", "from", "key-field", "keyField", "key-value", "keyValue"]
            .iter()
            .any(|name| action.parameters.contains_key(name));
        if let Some(path) = action.parameters.get("path") {
            if names_a_key {
                return Err(OverseerError::ValidationError(
                    "remove takes either a path or a list and key, not both".to_string(),
                ));
            }
            // Worked out where the press is, as `move`'s `to` is.
            return match Self::evaluate_in_context(path, owner_path, nodes)? {
                OverseerValue::String(path) => Self::remove_at(nodes, owner_path, &path),
                other => Err(OverseerError::ValidationError(format!("remove.path must name an entry, not {:?}", other))),
            };
        }
        let list_path = match crate::spellings::param(&action.parameters, "list", &["from"]) {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => return Err(OverseerError::ValidationError("remove.list required".to_string())),
        };
        let key_field = Self::key_field_of(action);
        let key_value = Self::key_value_of(nodes, owner_path, action, "remove")?;
        Self::remove_from_list(nodes, owner_path, &list_path, &key_field, &key_value)
    }

    /// set_in_list (list, key-field?, key-value, field, value) - writes one field of the entry
    /// holding a key.
    fn run_set_in_list(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let list_path = Self::require_string(&action.parameters, "list")?;
        let field_name = Self::require_string(&action.parameters, "field")?;
        // Evaluate key-value and value in the owner's context (if provided as formulas) - read
        // where they are, before anything is written; see the key of `remove`.
        let key_value = match crate::spellings::param(&action.parameters, "key-value", &["keyValue"]) {
            Some(v) => Self::evaluate_in_context(v, owner_path, nodes)?,
            None => return Err(OverseerError::ValidationError("set_in_list.key-value required".to_string())),
        };
        let new_value = match action.parameters.get("value") {
            Some(v) => Self::evaluate_in_context(v, owner_path, nodes)?,
            None => return Err(OverseerError::ValidationError("set_in_list.value required".to_string())),
        };
        let (indices, key_field) =
            Self::keyed_list_at(nodes, owner_path, &list_path, &Self::key_field_of(action), "set_in_list")?;
        let list_node = Self::get_node_mut_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", &list_path))?;
        let at = Self::the_entry_holding(list_node, &key_field, &key_value, &list_path, "change", |v| {
            Self::value_equals(v, &key_value)
        })?;
        let mut entry = indices.clone();
        entry.push(at);
        // Written as `set` writes it: a field that is the viewer's is not put in the file, and an
        // entry the template gives is not written into.
        if let Some(field) = Self::list_in_entry(nodes, &entry, &field_name) {
            Self::set_value_at(nodes, &field, &field_name, None, new_value)?;
            if let Some(field) = Self::get_node_mut_by_indices(nodes, &field) {
                field.authored_dash = true;
            }
            return Ok(());
        }
        refuse_writing_into_a_given_entry(nodes, &entry)?;
        if let Some(item) = Self::get_node_mut_by_indices(nodes, &entry) {
            Self::set_field_value_on_item(item, &field_name, new_value, Written::Value);
        }
        // Said, as every write of one field is: what follows the write - the graph, a list's
        // parts - goes by what the report names.
        let address = Self::build_disambiguated_path(nodes, &entry).join("/");
        note_field(format!("{}/{}", address, field_name));
        Ok(())
    }

    /// append, prepend (list, template?, with?, value?, from?) { overrides } - an entry made from
    /// the list's template, or a value for a list of plain values, at the end or the start - see
    /// `put_entry_in`.
    fn run_put(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let list_path = Self::require_string(&action.parameters, "list")
            .or_else(|_| Self::require_string(&action.parameters, "to"))?;
        let template_name = Self::with_what_is_stacked(Self::template_named(action), action, owner_path, nodes)?;
        let goes = if action.node_type == "prepend" { WhereItGoes::First } else { WhereItGoes::Last };
        // Worked out here, as a line of the block is: written as it stands, a formula would be read
        // from the list, where its paths lead somewhere else.
        let value = match action.parameters.get("value") {
            Some(value) => Some(Self::evaluate_in_context(value, owner_path, nodes)?),
            None => None,
        };
        Self::put_entry_in(
            nodes,
            owner_path,
            &list_path,
            template_name.as_deref(),
            value,
            &action.children,
            action.parameters.get("from"),
            goes,
        )
    }

    /// move (from, key-field?, key-value, to?, at?) - see `move_in_list`.
    fn run_move(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let from_path = Self::require_string(&action.parameters, "from")?;
        let to_path = match action.parameters.get("to") {
            None => from_path.clone(),
            Some(to) => match Self::evaluate_in_context(to, owner_path, nodes)? {
                OverseerValue::String(s) => s,
                other => {
                    return Err(OverseerError::ValidationError(format!("move.to must name a list, not {:?}", other)))
                }
            },
        };
        let key_field = Self::key_field_of(action);
        let key_value = Self::key_value_of(nodes, owner_path, action, "move")?;
        let at_index = match action.parameters.get("at") {
            None => None,
            Some(at) => match Self::evaluate_in_context(at, owner_path, nodes)? {
                OverseerValue::Integer(i) => Some(i),
                OverseerValue::Float(f) if f.fract() == 0.0 => Some(f as i64),
                other => {
                    return Err(OverseerError::ValidationError(format!(
                        "move.at must be a whole number, not {:?}",
                        other
                    )))
                }
            },
        };
        Self::move_in_list(nodes, owner_path, &from_path, &to_path, &key_field, &key_value, at_index)
    }

    /// sort (list, by, order?, stable?) - see `sort_list`.
    fn run_sort(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) -> Result<(), OverseerError> {
        let list_path = Self::require_string(&action.parameters, "list")?;
        let by_expr = match action.parameters.get("by").and_then(crate::entry_picker::lambda_of) {
            Some(by) => by.into_owned(),
            None => {
                return Err(OverseerError::ValidationError(
                    "sort: by= names a field of each entry, or is a lambda".to_string(),
                ))
            }
        };
        let order = match action.parameters.get("order") {
            Some(OverseerValue::String(s)) => s.to_lowercase(),
            _ => "asc".to_string(),
        };
        let stable = match action.parameters.get("stable") {
            Some(OverseerValue::Boolean(b)) => *b,
            _ => true,
        };
        Self::sort_list(nodes, owner_path, &list_path, &by_expr, &order, stable)
    }

    /// The address of the secret textbox a `call` argument names, `<../current>`, or why it
    /// cannot be passed that way. Only a secret box: anything else is read with `$(...)`.
    fn secret_box_at(nodes: &Vec<OverseerNode>, owner_path: &[String], target: &str) -> Result<String, OverseerError> {
        let indices = Self::target_at(nodes, owner_path, target)?;
        let mut level: &[OverseerNode] = nodes;
        let mut node = None;
        for &index in &indices {
            let here = level.get(index);
            node = here;
            level = here.map(|n| n.children.as_slice()).unwrap_or(&[]);
        }
        if !node.is_some_and(is_secret_box) {
            return Err(OverseerError::ValidationError(format!(
                "call: <{}> is not a secret textbox, and only one is passed by naming it - read anything else with $(...)",
                target
            )));
        }
        Self::shown_address(nodes, &indices, target)
    }

    fn require_string(
        map: &crate::types::Params,
        key: &str,
    ) -> Result<String, OverseerError> {
        match map.get(key) {
            Some(OverseerValue::String(s)) => Ok(s.clone()),
            Some(_) => Err(OverseerError::ValidationError(format!(
                "Parameter '{}' must be string",
                key
            ))),
            None => Err(OverseerError::ValidationError(format!(
                "Missing parameter '{}'",
                key
            ))),
        }
    }

    fn require_value(
        map: &crate::types::Params,
        key: &str,
    ) -> Result<OverseerValue, OverseerError> {
        match map.get(key) {
            Some(v) => Ok(v.clone()),
            None => Err(OverseerError::ValidationError(format!(
                "Missing parameter '{}'",
                key
            ))),
        }
    }

    fn get_effective<'a>(
        params: &'a crate::types::Params,
        key: &str,
    ) -> Option<&'a OverseerValue> {
        if key == "value" {
            if let Some(v) = params.get(marks::COMPUTED_VALUE) {
                return Some(v);
            }
        } else {
            let shadow = marks::computed_of(key);
            if let Some(v) = params.get(&shadow) {
                return Some(v);
            }
        }
        params.get(key)
    }
}
